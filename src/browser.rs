//! Starting Chrome, opening a page and capturing what is on it.

use std::collections::HashMap;
use std::ffi::OsString;
use std::fs::{self, File};
use std::io;
use std::os::fd::OwnedFd;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::Arc;
use std::sync::atomic::AtomicBool;
use std::thread;
use std::time::{Duration, Instant};

use command_fds::{CommandFdExt, FdMapping};
use nix::sys::signal::{Signal, killpg};
use nix::unistd::Pid;
use serde_json::{Value, json};
use tempfile::TempDir;

use crate::cdp::{Connection, Target};
use crate::error::{Error, Result};
use crate::net::{DataMode, DataRules, Ledger};
use crate::observation::NodeState;
use crate::observe::{AxNode, DomNode, MIN_CANVAS_SIZE, RawFrame, RawPage};
use crate::policy::{Sites, site};
use crate::tape::{Mode, Tape};
use crate::tokens::O200kTokenCounter;

/// Longest path in which Chrome can still make its socket of at most 108 characters.
const MAX_TEMP_PATH: usize = 60;
const START_LIMIT: Duration = Duration::from_secs(30);
/// Longest wait for one answer while a page is read. A script that never ends blocks all answers.
const CAPTURE_LIMIT: Duration = Duration::from_secs(30);
const CLOSE_LIMIT: Duration = Duration::from_secs(3);
/// How often a capture is repeated when the page moves to another document meanwhile.
const CAPTURE_TRIES: usize = 3;
const MAX_FRAMES: usize = 200;

/// Name of the separate script world in which our own scripts run. The page cannot see it.
const WORLD: &str = "saccade";

/// Milliseconds since the page structure last changed, measured after two drawn frames.
const QUIET: &str = "(async () => {
  if (!globalThis.watch) {
    globalThis.changed = performance.now();
    globalThis.watch = new MutationObserver(() => { globalThis.changed = performance.now(); });
    // Many lists load more a moment after scrolling.
    addEventListener('scroll', () => { globalThis.changed = performance.now(); }, {capture: true, passive: true});
    watch.observe(document, {subtree: true, childList: true, attributes: true, characterData: true});
  }
  const frame = () => new Promise(done => {
    requestAnimationFrame(done);
    setTimeout(done, 100);
  });
  await frame();
  await frame();
  return performance.now() - changed;
})()";

/// How long the page structure must be unchanged.
const STRUCTURE_QUIET: Duration = Duration::from_millis(200);
/// How long no request may be in progress.
const NETWORK_QUIET: Duration = Duration::from_millis(500);
/// Longest wait for a quiet page when nothing else is expected.
pub const SETTLE_LIMIT: Duration = Duration::from_secs(5);

/// Styles requested for every element, in this order.
const STYLES: [&str; 4] = ["display", "visibility", "-webkit-text-security", "cursor"];

/// Features that make Chrome use the network for itself: the time, suggestions, whole AI models,
/// lists of dangerous sites and the fields of every form. The user pays for that data, and no receipt could show it.
/// `bench/experiments.py background` checks that nothing is left.
const OWN_TRAFFIC: [&str; 12] = [
    "AimEnabled",
    "AimServerEligibilityEnabled",
    "AutofillServerCommunication",
    "MediaRouter",
    "NetworkTimeServiceQuerying",
    "OptimizationGuideModelDownloading",
    "OptimizationHints",
    "OptimizationHintsFetching",
    "OptimizationTargetPrediction",
    "PreconnectToSearch",
    "SafeBrowsingHashPrefixRealTimeLookups",
    "Translate",
];

/// How to start the browser.
#[derive(Debug, Clone)]
pub struct BrowserOptions {
    /// Program to use. When absent, common names and places are searched.
    pub executable: Option<PathBuf>,
    /// Show the browser window.
    pub headed: bool,
    /// Longest time to wait for a page to load.
    pub load_limit: Duration,
    /// Websites that may be opened.
    pub sites: Sites,
    /// What may be downloaded.
    pub data: DataRules,
    /// Save all answers from the network, or answer from a recording without a network.
    pub tape: Option<Tape>,
    /// Set to true from another thread or a signal handler to stop and clean up.
    pub interrupted: Arc<AtomicBool>,
}

impl Default for BrowserOptions {
    fn default() -> Self {
        Self {
            executable: None,
            headed: false,
            load_limit: Duration::from_secs(30),
            sites: Sites::default(),
            data: DataRules {
                mode: DataMode::Full,
                allow: Vec::new(),
            },
            tape: None,
            interrupted: Arc::default(),
        }
    }
}

/// A running browser with a new, temporary profile. Dropping it closes the browser and deletes the
/// profile.
pub struct Browser {
    child: Child,
    connection: Option<Connection>,
    /// Open tabs. The last one is the one we look at.
    tabs: Vec<Page>,
    profile: Option<TempDir>,
    load_limit: Duration,
}

/// An open page.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Page {
    pub(crate) session: String,
    /// Identifier of the tab and of its main frame.
    pub(crate) id: String,
}

/// A captured page together with anything the user should know about the capture.
#[derive(Debug, Clone)]
pub struct Capture {
    /// The page, with secrets already removed.
    pub page: RawPage,
    /// Warnings in plain words.
    pub notes: Vec<String>,
    /// For each frame, the session that controls it.
    pub(crate) sessions: Vec<String>,
}

/// Find a browser program.
///
/// # Errors
///
/// Returns `browser_not_found` when there is none.
pub fn find_browser(chosen: Option<&Path>) -> Result<PathBuf> {
    let chosen = chosen
        .map(Path::to_path_buf)
        .or_else(|| std::env::var_os("SACCADE_BROWSER").map(PathBuf::from));
    if let Some(path) = chosen {
        return on_path(path.as_os_str().to_owned()).ok_or_else(|| {
            Error::browser(
                "browser_not_found",
                format!("there is no browser program at {}", path.display()),
            )
        });
    }
    [
        "google-chrome-stable",
        "google-chrome",
        "chromium",
        "chromium-browser",
        "chrome",
        "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome",
        "/Applications/Chromium.app/Contents/MacOS/Chromium",
    ]
    .into_iter()
    .find_map(|name| on_path(name.into()))
    .ok_or_else(|| {
        Error::browser(
            "browser_not_found",
            "Chrome or Chromium was not found; install one, or give its path with --browser or \
             SACCADE_BROWSER",
        )
    })
}

fn on_path(name: OsString) -> Option<PathBuf> {
    let direct = PathBuf::from(&name);
    if direct.components().count() > 1 {
        return direct.is_file().then_some(direct);
    }
    std::env::split_paths(&std::env::var_os("PATH")?)
        .map(|folder| folder.join(&name))
        .find(|path| path.is_file())
}

/// Ask a browser program for its version.
#[must_use]
pub fn browser_version(program: &Path) -> Option<String> {
    let output = Command::new(program).arg("--version").output().ok()?;
    let text = String::from_utf8(output.stdout).ok()?;
    output.status.success().then(|| text.trim().to_owned())
}

/// Complete an address typed by a person. `localhost` uses http and other names use https.
#[must_use]
pub fn complete_url(typed: &str) -> String {
    let typed = typed.trim();
    let has_scheme = typed.contains("://")
        || ["about:", "data:", "file:"]
            .iter()
            .any(|scheme| typed.starts_with(scheme));
    if has_scheme {
        return typed.to_owned();
    }
    let host = typed.split(['/', ':', '?']).next().unwrap_or_default();
    let local = matches!(host, "localhost" | "127.0.0.1") || typed.starts_with("[::1]");
    format!("{}://{typed}", if local { "http" } else { "https" })
}

impl Browser {
    /// Start a browser.
    ///
    /// # Errors
    ///
    /// Returns `browser_not_found` or `browser_crashed` when it cannot be started.
    pub fn start(options: &BrowserOptions) -> Result<Self> {
        let program = find_browser(options.executable.as_deref())?;
        O200kTokenCounter::prepare();
        let failed = |problem: io::Error| {
            Error::browser(
                "browser_crashed",
                format!("could not start {}: {problem}", program.display()),
            )
        };
        // It will hold cookies and logins, so only the current user may open it.
        let profile = tempfile::Builder::new()
            .prefix("saccade-profile-")
            .permissions(std::os::unix::fs::PermissionsExt::from_mode(0o700))
            .tempdir()
            .map_err(failed)?;
        let log = profile.path().join("saccade-browser.log");
        let (commands_out, commands_in) = io::pipe().map_err(failed)?;
        let (answers_out, answers_in) = io::pipe().map_err(failed)?;

        let mut command = Command::new(&program);
        command
            .arg("--remote-debugging-pipe")
            .arg(format!("--user-data-dir={}", profile.path().display()))
            .args([
                "--no-first-run",
                "--no-default-browser-check",
                "--disable-background-networking",
                "--disable-component-update",
                "--disable-default-apps",
                "--disable-extensions",
                "--disable-sync",
                "--metrics-recording-only",
                "--password-store=basic",
                "--use-mock-keychain",
                "--no-pings",
                "--disable-domain-reliability",
                "--window-size=1280,800",
                // Chrome asks here which accounts are signed in. Websites do not use this address.
                "--gaia-url=http://127.0.0.1:1",
            ])
            .arg(format!("--disable-features={}", OWN_TRAFFIC.join(",")))
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(File::create(&log).map_err(failed)?);
        // Chrome keeps a folder there and leaves it behind when it is killed. Inside the profile, it is
        // deleted with the profile. It holds a socket, and the path of a socket must be short.
        if profile.path().as_os_str().len() <= MAX_TEMP_PATH {
            command.env("TMPDIR", profile.path());
        }
        if !options.headed {
            command.arg("--headless=new");
        }
        if let Some(Tape {
            mode: Mode::Replay(_),
            ..
        }) = &options.tape
        {
            // Every request is answered before it gets here. This stops anything that is not a
            // normal request, such as live connections and calls.
            command.args([
                "--proxy-server=http://127.0.0.1:1",
                "--proxy-bypass-list=<-loopback>",
                "--host-resolver-rules=MAP * ~NOTFOUND",
                "--webrtc-ip-handling-policy=disable_non_proxied_udp",
            ]);
        }
        command.arg("about:blank");
        command
            .fd_mappings(vec![
                FdMapping {
                    parent_fd: OwnedFd::from(commands_out),
                    child_fd: 3,
                },
                FdMapping {
                    parent_fd: OwnedFd::from(answers_in),
                    child_fd: 4,
                },
            ])
            .map_err(|_| failed(io::Error::other("the pipes could not be prepared")))?;
        // Ctrl+C in a terminal reaches the whole group. We want to close the browser ourselves.
        std::os::unix::process::CommandExt::process_group(&mut command, 0);

        let child = command.spawn().map_err(failed)?;
        drop(command); // Closes our copies of the browser's pipe ends.
        let mut connection = Connection::new(answers_out, commands_in, options.interrupted.clone());
        connection.sites = options.sites.clone();
        connection.data = options.data.clone();
        connection.tape.clone_from(&options.tape);
        connection.fixed_size = !options.headed;
        let mut browser = Self {
            child,
            connection: Some(connection),
            tabs: Vec::new(),
            profile: Some(profile),
            load_limit: options.load_limit,
        };

        let started = browser.call(None, "Browser.getVersion", json!({}), START_LIMIT);
        if let Err(problem) = started {
            if problem.code() != "browser_crashed" {
                return Err(problem);
            }
            let log = fs::read_to_string(log).unwrap_or_default();
            let reason = log
                .lines()
                .find(|line| line.contains("sandbox"))
                .or_else(|| log.lines().rev().find(|line| !line.trim().is_empty()))
                .unwrap_or("it gave no reason");
            return Err(Error::browser(
                "browser_crashed",
                format!("the browser stopped while starting: {reason}"),
            ));
        }
        // Reading a page must never save files.
        browser.call(
            None,
            "Browser.setDownloadBehavior",
            json!({"behavior": "deny"}),
            START_LIMIT,
        )?;
        browser.call(
            None,
            "Target.setAutoAttach",
            json!({
                "autoAttach": true,
                "waitForDebuggerOnStart": true,
                "flatten": true,
                // Without this, the browser's own windows and extensions are reported too.
                "filter": [{"type": "page"}],
            }),
            START_LIMIT,
        )?;
        let deadline = Instant::now() + START_LIMIT;
        while browser.tab().is_none() {
            if Instant::now() > deadline {
                return Err(Error::browser(
                    "browser_crashed",
                    "the browser did not open a page",
                ));
            }
            browser.connection()?.pump_for(Duration::from_millis(20))?;
            browser.follow_tabs();
        }
        Ok(browser)
    }

    pub(crate) fn process(&self) -> u32 {
        self.child.id()
    }

    pub(crate) fn profile(&self) -> Option<&Path> {
        self.profile.as_ref().map(TempDir::path)
    }

    /// The tab we look at.
    #[must_use]
    pub fn tab(&self) -> Option<Page> {
        self.tabs.last().cloned()
    }

    pub(crate) fn has_tab(&self, page: &Page) -> bool {
        self.tabs.contains(page)
    }

    /// Notice opened and closed tabs. Returns an explanation when we now look at another tab.
    pub(crate) fn follow_tabs(&mut self) -> Option<String> {
        let targets: Vec<Target> = self
            .connection
            .as_ref()
            .map(|connection| connection.targets.clone())
            .unwrap_or_default();
        let before = self.tabs.last().cloned();
        self.tabs
            .retain(|tab| targets.iter().any(|target| target.session == tab.session));
        for target in targets.iter().filter(|target| target.kind == "page") {
            let known = self.tabs.iter().any(|tab| tab.session == target.session);
            if !known && (self.tabs.is_empty() || target.opener.is_some()) {
                self.tabs.push(Page {
                    session: target.session.clone(),
                    id: target.id.clone(),
                });
            }
        }
        let after = self.tabs.last();
        match before {
            Some(before) if after != Some(&before) => Some(if self.tabs.contains(&before) {
                "the page opened a new tab; now looking at it".to_owned()
            } else if after.is_some() {
                "the tab was closed; now looking at the previous one".to_owned()
            } else {
                "the last tab was closed".to_owned()
            }),
            _ => None,
        }
    }

    /// A new empty tab instead of one that crashed or was closed.
    fn replace_tab(&mut self, lost: Option<Page>) -> Result<Page> {
        let made = self.call(
            None,
            "Target.createTarget",
            json!({"url": "about:blank"}),
            START_LIMIT,
        )?;
        let id = text(&made["targetId"]);
        let deadline = Instant::now() + START_LIMIT;
        let session = loop {
            let targets = &self.connection()?.targets;
            if let Some(target) = targets.iter().find(|target| target.id == id) {
                break target.session.clone();
            }
            if Instant::now() > deadline {
                return Err(no_page());
            }
            self.connection()?.pump_for(Duration::from_millis(20))?;
        };
        let page = Page { session, id };
        self.tabs.push(page.clone());
        // Only now: a browser without any tab would close.
        if let Some(lost) = lost {
            self.tabs.retain(|tab| *tab != lost);
            self.call(
                None,
                "Target.closeTarget",
                json!({"targetId": lost.id}),
                START_LIMIT,
            )?;
        }
        Ok(page)
    }

    /// Open an address and wait until it has loaded and is briefly quiet.
    ///
    /// # Errors
    ///
    /// Returns `navigation_failed`, `navigation_timeout`, `site_not_allowed`, `page_crashed` or
    /// `browser_crashed`.
    pub fn open(&mut self, url: &str) -> Result<(Page, Vec<String>)> {
        self.connection()?.pump()?;
        self.follow_tabs();
        let page = match self.tab() {
            Some(page) if !self.connection()?.has_crashed(&page.session) => page,
            lost => self.replace_tab(lost)?,
        };
        let session = page.session.clone();
        let empty = self.main_frame(&session)?;
        let refused = |target: &str| {
            Error::browser(
                "site_not_allowed",
                format!("{target} is not in allowed_sites"),
            )
        };
        if self.connection()?.tape.is_some() && !url.starts_with("http") {
            return Err(Error::browser(
                "site_not_allowed",
                "only web pages can be recorded and replayed",
            ));
        }
        // The browser asks us about web pages only. Files and other addresses are checked here.
        if !url.starts_with("http") && !self.connection()?.sites.allow(url) {
            return Err(refused(&site(url)));
        }
        self.connection()?.refused_sites.clear();

        let deadline = Instant::now() + self.load_limit;
        let failed = |message: String| Error::browser("navigation_failed", message);
        let answer = self
            .call(
                Some(&session),
                "Page.navigate",
                json!({"url": url}),
                self.load_limit,
            )
            .map_err(|problem| match problem.code() {
                "browser_refused" => failed("the address is not valid".to_owned()),
                "browser_timeout" => load_timeout(self.load_limit),
                _ => problem,
            })?;
        if let Some(target) = self.connection()?.refused_sites.pop() {
            return Err(refused(&target));
        }
        if let Some(reason) = answer["errorText"].as_str().filter(|text| !text.is_empty()) {
            return Err(failed(explain_failure(
                reason,
                answer["isDownload"].as_bool() == Some(true),
            )));
        }
        // Without a loader only the part after '#' changed, and the document stays.
        if answer["loaderId"].as_str().is_none() {
            self.settle(&page, Instant::now() + SETTLE_LIMIT)?;
            return Ok((page, Vec::new()));
        }

        let mut notes = Vec::new();
        let mut before = empty;
        // A page can move on to another address by itself. Follow it a few times.
        for _ in 0..5 {
            if !self.wait_loaded(&session, &before, "load", deadline)? {
                // Slow pictures or a hanging request should not hide a page that is there. A page whose
                // script never ends does not even answer.
                let now = match self.main_frame(&session) {
                    Err(error) if error.code() == "browser_timeout" => {
                        return Err(load_timeout(self.load_limit));
                    }
                    now => now?,
                };
                if now.1 == before.1
                    || !self.wait_loaded(&session, &before, "DOMContentLoaded", Instant::now())?
                {
                    return Err(load_timeout(self.load_limit));
                }
                notes.push(format!(
                    "the page was still loading after {} seconds",
                    self.load_limit.as_secs_f32()
                ));
            }
            let loaded = self.main_frame(&session)?;
            if let Some(busy) = self.settle(&page, Instant::now() + SETTLE_LIMIT)? {
                notes.push(format!("the page did not become quiet: {busy}"));
            }
            if self.main_frame(&session)?.1 == loaded.1 {
                break;
            }
            before = loaded;
        }
        if let Some(target) = self.connection()?.refused_sites.pop() {
            return Err(refused(&target));
        }
        if let Some(status) = self.http_problem(&page)? {
            notes.push(format!("the server answered with error {status}"));
        }
        notes.extend(self.dialog_notes()?);
        Ok((page, notes))
    }

    /// Mention browser dialogs that were closed since the last call.
    pub(crate) fn dialog_notes(&mut self) -> Result<Vec<String>> {
        let accepted = self.connection()?.accept_dialogs;
        let answer = if accepted { "accepted" } else { "closed" };
        let dialogs = std::mem::take(&mut self.connection()?.closed_dialogs);
        // One note for each kind, so that a page cannot fill the answer with dialogs.
        let mut kinds: Vec<(String, usize)> = Vec::new();
        for kind in dialogs {
            match kinds.iter_mut().find(|(known, _)| *known == kind) {
                Some((_, count)) => *count += 1,
                None => kinds.push((kind, 1)),
            }
        }
        Ok(kinds
            .into_iter()
            .map(|(kind, count)| match count {
                1 => format!("the page opened a browser {kind}; it was {answer}"),
                _ => {
                    format!("the page opened {count} browser dialogs ({kind}); they were {answer}")
                }
            })
            .collect())
    }

    /// Status of the loaded document when it is an error, such as 404.
    pub(crate) fn http_problem(&mut self, page: &Page) -> Result<Option<u64>> {
        let (frame, loader) = self.main_frame(&page.session)?;
        let status = self.connection()?.ledger.status(&frame, &loader);
        Ok(status.filter(|&status| status >= 400))
    }

    /// The account of everything downloaded in this session.
    ///
    /// # Errors
    ///
    /// Returns `browser_crashed` when the browser is closed.
    pub fn ledger(&mut self) -> Result<&Ledger> {
        Ok(&self.connection()?.ledger)
    }

    /// Capture everything an observation needs. Secrets are removed before this returns.
    ///
    /// # Errors
    ///
    /// Returns a browser error when the page cannot be read.
    pub fn capture(&mut self, page: &Page) -> Result<Capture> {
        let mut notes = Vec::new();
        let mut tries = 1;
        loop {
            let before = self.main_frame(&page.session)?;
            let captured = self.capture_once(&page.session);
            let moved = self.main_frame(&page.session)?.1 != before.1;
            if !moved || tries == CAPTURE_TRIES {
                if moved {
                    notes.push("the page kept changing while it was read".to_owned());
                }
                return captured.map(|(page, sessions)| Capture {
                    page,
                    notes,
                    sessions,
                });
            }
            tries += 1;
            self.settle(page, Instant::now() + SETTLE_LIMIT)?;
        }
    }

    fn capture_once(&mut self, main: &str) -> Result<(RawPage, Vec<String>)> {
        self.connection()?.pump()?;
        let sessions = self.frame_sessions(main);
        let mut frames: Vec<RawFrame> = Vec::new();
        let mut controlled_by = Vec::new();
        let mut positions: HashMap<String, usize> = HashMap::new();
        let mut title = String::new();

        for (session, parent_session) in &sessions {
            let tree = match self.call(
                Some(session),
                "Page.getFrameTree",
                json!({}),
                self.capture_limit(),
            ) {
                Ok(mut answer) => answer["frameTree"].take(),
                // An embedded frame can disappear at any time. The main frame may not.
                Err(problem) if session == main => return Err(problem),
                Err(_) => continue,
            };
            let snapshot = self.call(
                Some(session),
                "DOMSnapshot.captureSnapshot",
                json!({"computedStyles": STYLES}),
                self.capture_limit(),
            );
            let mut structure = match snapshot {
                Ok(snapshot) => read_snapshot(&snapshot),
                Err(problem) if session == main => return Err(problem),
                Err(_) => HashMap::new(),
            };

            let mut waiting = vec![&tree];
            while let Some(branch) = waiting.pop() {
                let info = &branch["frame"];
                let id = text(&info["id"]);
                let parent = positions.get(&text(&info["parentId"])).copied();
                let is_main = frames.is_empty();
                // A frame from another site is listed by its own session.
                if frames.len() == MAX_FRAMES
                    || positions.contains_key(&id)
                    || (!is_main && parent.is_none())
                {
                    continue;
                }

                let owner = if is_main {
                    None
                } else {
                    let holder = if *info == tree["frame"] {
                        parent_session.as_deref().unwrap_or(session)
                    } else {
                        session
                    };
                    self.call(
                        Some(holder),
                        "DOM.getFrameOwner",
                        json!({"frameId": id}),
                        self.capture_limit(),
                    )
                    .ok()
                    .and_then(|answer| answer["backendNodeId"].as_i64())
                };
                let ax = self.call(
                    Some(session),
                    "Accessibility.getFullAXTree",
                    json!({"frameId": id}),
                    self.capture_limit(),
                );
                let ax = match ax {
                    Ok(answer) => read_ax(&answer["nodes"]),
                    Err(problem) if is_main => return Err(problem),
                    Err(_) => Vec::new(),
                };
                let dom = structure.remove(&id).unwrap_or_default();
                if is_main {
                    title = ax.first().map(|root| root.name.clone()).unwrap_or_default();
                }
                let mut frame = RawFrame {
                    document: format!("{id}:{}", text(&info["loaderId"])),
                    url: without_login(&format!(
                        "{}{}",
                        text(&info["url"]),
                        text(&info["urlFragment"])
                    )),
                    parent,
                    owner,
                    readable: !ax.is_empty() && !dom.is_empty(),
                    ax,
                    dom,
                };
                frame.remove_secrets();
                positions.insert(id, frames.len());
                frames.push(frame);
                controlled_by.push(session.clone());
                waiting.extend(branch["childFrames"].as_array().into_iter().flatten().rev());
            }
        }

        // A frame that runs elsewhere but could not be reached must still be mentioned. Its
        // element is in the parent's tree, and `clean` reports an element without a frame.
        let page = RawPage {
            url: frames
                .first()
                .map(|main| main.url.clone())
                .unwrap_or_default(),
            title,
            frames,
        };
        Ok((page, controlled_by))
    }

    /// The page's own session and those of embedded frames from other sites, parents first.
    pub(crate) fn frame_sessions(&self, main: &str) -> Vec<(String, Option<String>)> {
        let mut sessions = vec![(main.to_owned(), None)];
        let targets = self.connection.iter().flat_map(|open| &open.targets);
        // A frame is attached after its parent, so one pass finds them all.
        for target in targets.filter(|target| target.kind == "iframe") {
            let Some(parent) = &target.parent else {
                continue;
            };
            if sessions.iter().any(|(session, _)| session == parent) {
                sessions.push((target.session.clone(), Some(parent.clone())));
            }
        }
        sessions
    }

    /// Identifiers of the main frame and of the document loaded in it.
    pub(crate) fn main_frame(&mut self, session: &str) -> Result<(String, String)> {
        let answer = self.call(
            Some(session),
            "Page.getFrameTree",
            json!({}),
            self.capture_limit(),
        )?;
        let frame = &answer["frameTree"]["frame"];
        Ok((text(&frame["id"]), text(&frame["loaderId"])))
    }

    /// A caller who does not want to wait long for a page does not want to wait long to read it.
    fn capture_limit(&self) -> Duration {
        self.load_limit.clamp(Duration::from_secs(5), CAPTURE_LIMIT)
    }

    /// Wait for a loading stage of any document after `before`.
    fn wait_loaded(
        &mut self,
        session: &str,
        before: &(String, String),
        stage: &str,
        deadline: Instant,
    ) -> Result<bool> {
        let event = self
            .connection()?
            .wait_event(Some(session), deadline, |event| {
                event.method == "Page.lifecycleEvent"
                    && event.session.as_deref() == Some(session)
                    && event.params["name"] == stage
                    && event.params["frameId"] == before.0.as_str()
                    && event.params["loaderId"] != before.1.as_str()
            })?;
        Ok(event.is_some())
    }

    /// Wait until the page is quiet. Returns what was still active when time runs out.
    ///
    /// Quiet means: no request for 500 ms, no change of the structure for 200 ms and two drawn
    /// frames. Live connections and background messages do not count as requests.
    pub(crate) fn settle(
        &mut self,
        page: &Page,
        deadline: Instant,
    ) -> Result<Option<&'static str>> {
        loop {
            let busy = self.busy_with(page)?;
            if busy.is_none() || Instant::now() >= deadline {
                return Ok(busy);
            }
            self.connection()?.pump_for(Duration::from_millis(30))?;
        }
    }

    /// Like [`Self::settle`], for a page that had an action at `acted`. Without the first wait, a
    /// page that was quiet before the action would count as quiet before it can even react.
    pub(crate) fn settle_after(
        &mut self,
        page: &Page,
        acted: Instant,
        deadline: Instant,
    ) -> Result<Option<&'static str>> {
        let first = (acted + STRUCTURE_QUIET).min(deadline);
        self.connection()?
            .pump_for(first.saturating_duration_since(Instant::now()))?;
        self.settle(page, deadline)
    }

    fn busy_with(&mut self, page: &Page) -> Result<Option<&'static str>> {
        for (session, _) in self.frame_sessions(&page.session) {
            let changed = self.main_frame(&session).and_then(|(frame, _)| {
                let world = self.world(&session, &frame)?;
                self.call(
                    Some(&session),
                    "Runtime.evaluate",
                    json!({
                        "expression": QUIET,
                        "contextId": world,
                        "awaitPromise": true,
                        "returnByValue": true,
                    }),
                    Duration::from_secs(2),
                )
            });
            match changed {
                Ok(answer) => {
                    let quiet = answer["result"]["value"].as_f64().unwrap_or_default();
                    if quiet < STRUCTURE_QUIET.as_secs_f64() * 1000.0 {
                        return Ok(Some("the page structure keeps changing"));
                    }
                }
                // The document was replaced meanwhile.
                Err(problem) if problem.code() == "browser_refused" => {
                    return Ok(Some("another page is loading"));
                }
                Err(problem) if problem.code() == "browser_timeout" => {
                    return Ok(Some("a script keeps running"));
                }
                // An embedded frame may disappear. The page itself may not.
                Err(problem) if problem.code() == "page_closed" && session != page.session => {}
                Err(problem) => return Err(problem),
            }
        }
        let quiet = self.connection()?.ledger.quiet_for();
        Ok(quiet
            .is_none_or(|quiet| quiet < NETWORK_QUIET)
            .then_some("requests are still running"))
    }

    /// Our own script world in a frame. The page can neither see nor change what runs there.
    pub(crate) fn world(&mut self, session: &str, frame: &str) -> Result<Value> {
        let mut world = self.call(
            Some(session),
            "Page.createIsolatedWorld",
            json!({"frameId": frame, "worldName": WORLD}),
            self.capture_limit(),
        )?;
        Ok(world["executionContextId"].take())
    }

    pub(crate) fn connection(&mut self) -> Result<&mut Connection> {
        self.connection
            .as_mut()
            .ok_or_else(|| Error::browser("browser_crashed", "the browser is closed"))
    }

    pub(crate) fn call(
        &mut self,
        session: Option<&str>,
        method: &str,
        params: Value,
        limit: Duration,
    ) -> Result<Value> {
        self.connection()?
            .call(session, method, params, Instant::now() + limit)
    }
}

impl Drop for Browser {
    fn drop(&mut self) {
        // Closing the pipe asks the browser to quit, also when it no longer answers commands.
        drop(self.connection.take());
        let deadline = Instant::now() + CLOSE_LIMIT;
        while matches!(self.child.try_wait(), Ok(None)) {
            if Instant::now() > deadline {
                // The browser leads its own group, so this ends its helpers too. A helper that stays
                // would write to the profile while it is deleted.
                if let Ok(group) = i32::try_from(self.child.id()) {
                    let _ = killpg(Pid::from_raw(group), Signal::SIGKILL);
                }
                let _ = self.child.kill();
                let _ = self.child.wait();
                break;
            }
            thread::sleep(Duration::from_millis(10));
        }

        if let Some(profile) = self.profile.take() {
            let path = profile.keep();
            if !delete_profile(&path) {
                eprintln!(
                    "warning: could not delete the temporary browser profile {}",
                    path.display()
                );
            }
        }
    }
}

/// Delete a browser profile. Helper processes may still write to it for a moment after the browser
/// has gone, so this tries for up to two seconds.
pub(crate) fn delete_profile(path: &Path) -> bool {
    for _ in 0..100 {
        match fs::remove_dir_all(path) {
            Err(problem) if problem.kind() != io::ErrorKind::NotFound => {
                thread::sleep(Duration::from_millis(20));
            }
            _ => return true,
        }
    }
    false
}

fn no_page() -> Error {
    Error::browser("page_closed", "no tab is open")
}

fn load_timeout(limit: Duration) -> Error {
    Error::browser(
        "navigation_timeout",
        format!(
            "the page did not load within {} seconds",
            limit.as_secs_f32()
        ),
    )
}

fn explain_failure(reason: &str, download: bool) -> String {
    let meaning = match reason {
        _ if download => "the address is a file download, not a page",
        "net::ERR_NAME_NOT_RESOLVED" => "no website has this name",
        "net::ERR_INTERNET_DISCONNECTED" => "there is no internet connection",
        "net::ERR_CONNECTION_REFUSED" => "nothing answers at this address",
        "net::ERR_FILE_NOT_FOUND" => "the file does not exist",
        "net::ERR_ABORTED" => "the address did not return a page",
        reason if reason.starts_with("net::ERR_CERT") || reason.starts_with("net::ERR_SSL") => {
            "the website's security certificate has a problem"
        }
        _ => "the page could not be loaded",
    };
    format!("{meaning} ({reason})")
}

fn text(value: &Value) -> String {
    value.as_str().unwrap_or_default().to_owned()
}

/// Remove a user name and password from an address.
fn without_login(url: &str) -> String {
    let Some((scheme, rest)) = url.split_once("://") else {
        return url.to_owned();
    };
    let end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    match rest[..end].rfind('@') {
        Some(at) => format!("{scheme}://{}", &rest[at + 1..]),
        None => url.to_owned(),
    }
}

/// Convert the browser's accessibility nodes.
fn read_ax(nodes: &Value) -> Vec<AxNode> {
    let nodes = nodes.as_array().map(Vec::as_slice).unwrap_or_default();
    let places: HashMap<&str, usize> = nodes
        .iter()
        .enumerate()
        .filter_map(|(index, node)| Some((node["nodeId"].as_str()?, index)))
        .collect();
    nodes
        .iter()
        .map(|node| {
            let mut read = AxNode {
                children: node["childIds"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(|id| places.get(id.as_str()?).copied())
                    .collect(),
                element: node["backendDOMNodeId"].as_i64(),
                ignored: node["ignored"].as_bool() == Some(true),
                role: text(&node["role"]["value"]),
                name: text(&node["name"]["value"]),
                value: match &node["value"]["value"] {
                    Value::String(value) => Some(value.clone()),
                    Value::Number(value) => Some(value.to_string()),
                    _ => None,
                },
                ..AxNode::default()
            };
            for property in node["properties"].as_array().into_iter().flatten() {
                let value = &property["value"]["value"];
                let yes = value.as_bool() == Some(true) || value == "true";
                let state = match property["name"].as_str().unwrap_or_default() {
                    "focusable" => {
                        read.focusable = yes;
                        None
                    }
                    "editable" => {
                        read.editable = value.as_str().is_some_and(|kind| !kind.is_empty());
                        None
                    }
                    "modal" => {
                        read.modal = yes;
                        None
                    }
                    "checked" if value == "mixed" => Some(NodeState::Mixed),
                    "pressed" if value == "mixed" => Some(NodeState::Mixed),
                    "checked" if yes => Some(NodeState::Checked),
                    "pressed" if yes => Some(NodeState::Pressed),
                    "selected" if yes => Some(NodeState::Selected),
                    "expanded" if yes => Some(NodeState::Expanded),
                    "expanded" => Some(NodeState::Collapsed),
                    "disabled" if yes => Some(NodeState::Disabled),
                    "readonly" if yes => Some(NodeState::Readonly),
                    "required" if yes => Some(NodeState::Required),
                    "invalid" if value != "false" && !value.is_null() => Some(NodeState::Invalid),
                    _ => None,
                };
                read.states.extend(state);
            }
            read
        })
        .collect()
}

/// Convert a page snapshot into the structure of each frame, by frame identifier.
///
/// The snapshot also contains what was typed into fields, including passwords. Only the parts used
/// below are copied, and typed values are never among them.
fn read_snapshot(snapshot: &Value) -> HashMap<String, Vec<DomNode>> {
    let strings = &snapshot["strings"];
    let string = |index: &Value| {
        index
            .as_u64()
            .and_then(|index| strings[usize::try_from(index).ok()?].as_str())
            .unwrap_or_default()
    };
    let documents = snapshot["documents"].as_array();
    documents
        .into_iter()
        .flatten()
        .map(|document| {
            let nodes = &document["nodes"];
            let count = nodes["backendNodeId"].as_array().map_or(0, Vec::len);
            let mut dom: Vec<DomNode> = (0..count)
                .map(|index| {
                    let mut node = DomNode {
                        element: nodes["backendNodeId"][index].as_i64().unwrap_or_default(),
                        parent: nodes["parentIndex"][index]
                            .as_u64()
                            .and_then(|parent| usize::try_from(parent).ok())
                            .filter(|&parent| parent < index),
                        tag: string(&nodes["nodeName"][index]).to_ascii_uppercase(),
                        ..DomNode::default()
                    };
                    if node.tag == "#TEXT" || node.tag == "#DOCUMENT" {
                        node.tag.make_ascii_lowercase();
                    }
                    let attributes = nodes["attributes"][index].as_array();
                    for pair in attributes
                        .into_iter()
                        .flat_map(|all| all.as_chunks::<2>().0)
                    {
                        let value = || string(&pair[1]).trim().to_ascii_lowercase();
                        match string(&pair[0]) {
                            "inert" => node.inert = true,
                            "required" => node.required = true,
                            "type" if node.tag == "INPUT" => {
                                node.sensitive |= value() == "password"
                            }
                            "autocomplete" => node.sensitive |= is_secret_autocomplete(&value()),
                            _ => {}
                        }
                    }
                    node
                })
                .collect();
            for index in nodes["isClickable"]["index"]
                .as_array()
                .into_iter()
                .flatten()
            {
                if let Some(node) = index
                    .as_u64()
                    .and_then(|i| dom.get_mut(usize::try_from(i).ok()?))
                {
                    node.clickable = true;
                }
            }

            let layout = &document["layout"];
            let mut pointer = vec![false; dom.len()];
            let rows = layout["nodeIndex"].as_array().map(Vec::as_slice);
            for (row, index) in rows.unwrap_or_default().iter().enumerate() {
                let Some(index) = index.as_u64().and_then(|index| usize::try_from(index).ok())
                else {
                    continue;
                };
                let Some(node) = dom.get_mut(index) else {
                    continue;
                };
                let size = |side: usize| layout["bounds"][row][side].as_f64().unwrap_or_default();
                let style = |number: usize| string(&layout["styles"][row][number]);
                let smallest = if node.tag == "CANVAS" {
                    MIN_CANVAS_SIZE
                } else {
                    1.0
                };
                node.visible |= style(1) == "visible" && size(2) >= smallest && size(3) >= smallest;
                node.inline = style(0) == "inline" || style(0) == "contents";
                // Dots instead of letters: the page treats this field as a password.
                node.sensitive |= !matches!(style(2), "" | "none");
                pointer[index] = style(3) == "pointer";
                if node.tag == "#text" && node.visible {
                    node.text.push_str(string(&layout["text"][row]));
                }
            }
            for index in 0..dom.len() {
                // The hand cursor is inherited, so only its outermost element is the control.
                let inherited = dom[index].parent.is_some_and(|parent| pointer[parent]);
                dom[index].clickable |= pointer[index] && !inherited;
            }
            (string(&document["frameId"]).to_owned(), dom)
        })
        .collect()
}

fn is_secret_autocomplete(value: &str) -> bool {
    value.split_ascii_whitespace().any(|token| {
        matches!(token, "current-password" | "new-password" | "one-time-code")
            || (token.starts_with("cc-") && token != "cc-type")
    })
}
