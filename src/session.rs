//! A browser that stays open, and everything that can be asked of it.
//!
//! The command line, the background process and the MCP server all use [`Session::handle`], so the
//! same request gives the same answer everywhere.

use std::collections::{HashMap, HashSet};
use std::time::{Duration, Instant};

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::act::{Element, Obstacle};
use crate::browser::{Browser, BrowserOptions, Page, SETTLE_LIMIT, complete_url};
use crate::budget::{BudgetOptions, budget};
use crate::changes::Known;
use crate::config::Settings;
use crate::error::{Error, Result};
use crate::export::{self, Found};
use crate::identity::IdTracker;
use crate::look::{View, render_view};
use crate::net::{DataMode, DataRules};
use crate::observation::{Node, NodePriority, NodeState, Observation, REDACTED, escape_text};
use crate::policy::{Sites, approval_code, risky_word, site};
use crate::receipt::{Receipt, TokenCosts, price};
use crate::secrets::hide;
use crate::tape::Tape;
use crate::tokens::{O200kTokenCounter, TokenCounter};
use crate::workflow::{Action, Input, Scroll, Step, Target, has_words, parse_steps};

/// Longest wait for an expected result.
const EXPECT_LIMIT: Duration = Duration::from_secs(10);
/// How often a target that a page keeps rebuilding is looked up again.
const TARGET_TRIES: usize = 4;
const MAX_CANDIDATES: usize = 5;
/// Messages that came and went during a run.
const MAX_VANISHED: usize = 5;

/// A request to a session.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "do", rename_all = "snake_case", deny_unknown_fields)]
pub enum Command {
    /// Go to an address and show the page.
    Open {
        /// Address.
        url: String,
        /// What to show.
        #[serde(default)]
        show: Show,
    },
    /// Show the page.
    Look {
        /// What to show.
        #[serde(default)]
        show: Show,
    },
    /// Run checked steps.
    Run(Run),
    /// Show what the session cost.
    Receipt {
        /// Answer with JSON.
        #[serde(default)]
        json: bool,
    },
    /// Return a table or list of the page.
    Export {
        /// Number of the table. Needed when the page has several.
        number: Option<usize>,
        /// Answer with JSON instead of CSV.
        json: bool,
        /// The answer goes to a file, so no agent reads it.
        to_file: bool,
    },
    /// Close the browser.
    Close,
}

/// Steps to run.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Run {
    /// Steps as in a step file.
    pub steps: Value,
    /// Number of the first step to run, to continue a stopped run.
    pub from: Option<usize>,
    /// Code of the one risky step that a person approved.
    pub approve: Option<String>,
    /// Check the steps without doing anything.
    pub dry_run: bool,
    /// Values for `value_env`.
    pub secrets: HashMap<String, String>,
    /// Token limit of the answer.
    pub max_tokens: Option<usize>,
    /// Answer with JSON.
    pub json: bool,
}

/// How much of a page to show.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Show {
    /// Token limit. The settings decide when it is absent.
    pub max_tokens: Option<usize>,
    /// Show items that match this goal first.
    pub goal: Option<String>,
    /// No limit.
    pub full: bool,
    /// Only this item and what is inside it.
    pub at: Option<String>,
    /// Continue a partial view.
    pub cursor: Option<String>,
    /// Answer with JSON.
    pub json: bool,
}

/// The answer to a request.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Reply {
    /// False when the request failed or a run stopped.
    pub ok: bool,
    /// The result. A stopped run has one too.
    #[serde(default)]
    pub output: String,
    /// Warnings in plain words.
    #[serde(default)]
    pub notes: Vec<String>,
    /// Stable name of the problem.
    #[serde(default)]
    pub error: Option<String>,
    /// Explanation of the problem, when there is no output.
    #[serde(default)]
    pub message: String,
    /// Set when a step stopped because a person must approve it.
    #[serde(default)]
    pub approval: Option<Approval>,
}

/// A step that waits for a person. The code is for that person, so it is never part of the output
/// that an agent reads.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Approval {
    /// Number of the step in the run.
    pub step: usize,
    /// Approves exactly this step once.
    pub code: String,
}

impl From<Error> for Reply {
    fn from(error: Error) -> Self {
        Self {
            error: Some(error.code().to_owned()),
            message: error.to_string(),
            ..Self::default()
        }
    }
}

/// How a step ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Status {
    /// The action ran and the expected result appeared.
    Passed,
    /// Nothing was done to the page.
    NotAttempted,
    /// The action ran, but the result was wrong.
    Failed,
    /// The action was sent and then the browser or page was lost. It may or may not have worked.
    Unknown,
}

#[derive(Debug)]
struct Problem {
    status: Status,
    code: String,
    message: String,
    approval: Option<String>,
}

impl Problem {
    fn before(error: &Error) -> Self {
        Self::new(Status::NotAttempted, error)
    }

    /// A problem after input was sent. If the page was lost, nobody knows what happened.
    fn after(error: &Error) -> Self {
        let lost = matches!(
            error.code(),
            "browser_crashed"
                | "page_crashed"
                | "page_closed"
                | "browser_timeout"
                | "browser_refused"
                | "interrupted"
        );
        let status = if lost {
            Status::Unknown
        } else {
            Status::Failed
        };
        Self::new(status, error)
    }

    fn new(status: Status, error: &Error) -> Self {
        Self {
            status,
            code: error.code().to_owned(),
            message: error.to_string(),
            approval: None,
        }
    }
}

type Checked<T> = std::result::Result<T, Problem>;

/// A found item that is ready for an action.
struct Ready {
    element: Element,
    sensitive: bool,
    point: (f64, f64),
}

/// An open browser with its history.
pub struct Session {
    name: String,
    settings: Settings,
    browser: Browser,
    tracker: IdTracker,
    view: Option<View>,
    sessions: Vec<String>,
    /// Frame documents of the current view.
    frames: Vec<String>,
    /// What the caller was told, so that reports only contain what is new.
    known: Known,
    /// Items that were on the page before the current step.
    at_step_start: HashSet<String>,
    /// Short messages seen while waiting, in case they vanish again.
    messages: Vec<String>,
    notes: Vec<String>,
    secrets: Vec<String>,
    approvals: u32,
    started: Instant,
    tokens: u64,
    tool_tokens: Option<u64>,
    steps: u64,
    passed: u64,
    stopped_by: Option<String>,
}

impl Session {
    /// Start a browser for a new session.
    ///
    /// # Errors
    ///
    /// Returns an error when the browser cannot be started.
    pub fn start(name: &str, settings: Settings, mut options: BrowserOptions) -> Result<Self> {
        options.sites = Sites(settings.allowed_sites.clone());
        options.data = DataRules {
            mode: settings.data,
            allow: settings.data_allow.clone(),
        };
        Ok(Self {
            name: name.to_owned(),
            browser: Browser::start(&options)?,
            settings,
            tracker: IdTracker::new(),
            view: None,
            sessions: Vec::new(),
            frames: Vec::new(),
            known: Known::default(),
            at_step_start: HashSet::new(),
            messages: Vec::new(),
            notes: Vec::new(),
            secrets: Vec::new(),
            approvals: 0,
            started: Instant::now(),
            tokens: 0,
            tool_tokens: None,
            steps: 0,
            passed: 0,
            stopped_by: None,
        })
    }

    /// Keep the browser connection moving while nobody asks for anything.
    ///
    /// # Errors
    ///
    /// Returns an error when the browser is gone.
    pub fn idle(&mut self) -> Result<()> {
        self.browser.connection()?.pump()
    }

    /// Temporary folder of the browser.
    pub(crate) fn profile(&self) -> Option<&std::path::Path> {
        self.browser.profile()
    }

    /// Process number of the browser that this session started.
    #[must_use]
    pub fn browser_process(&self) -> u32 {
        self.browser.process()
    }

    /// Add the tokens of tool descriptions to the receipt.
    pub fn set_tool_tokens(&mut self, tokens: u64) {
        self.tool_tokens = Some(tokens);
    }

    /// What was recorded or is being replayed.
    pub(crate) fn tape(&mut self) -> Option<&mut Tape> {
        self.browser.connection().ok()?.tape.as_mut()
    }

    /// What the pages used that can be different in every run.
    pub(crate) fn seen(&mut self) -> std::collections::BTreeSet<&'static str> {
        self.browser
            .connection()
            .map(|connection| connection.seen.clone())
            .unwrap_or_default()
    }

    /// Secrets that were typed.
    pub(crate) fn secrets(&self) -> &[String] {
        &self.secrets
    }

    /// Time zone of the page.
    pub(crate) fn timezone(&mut self) -> Option<String> {
        let page = self.page().ok()?;
        let answer = self.browser.call(
            Some(&page.session),
            "Runtime.evaluate",
            json!({"expression": "Intl.DateTimeFormat().resolvedOptions().timeZone"}),
            Duration::from_secs(5),
        );
        answer.ok()?["result"]["value"].as_str().map(str::to_owned)
    }

    /// Answer one request. This is the only way text leaves a session, so secrets are hidden and
    /// tokens are counted here.
    pub fn handle(&mut self, command: Command) -> Reply {
        let counts = !matches!(
            command,
            Command::Receipt { .. } | Command::Close | Command::Export { to_file: true, .. }
        );
        let over = match command {
            Command::Open { .. } | Command::Look { .. } | Command::Export { .. } => {
                self.over_limit()
            }
            _ => None,
        };
        let result = match (over, command) {
            (Some(problem), _) => Err(problem),
            (None, Command::Open { url, show }) => self.open(&url, &show),
            (None, Command::Look { show }) => self.look(&show),
            (None, Command::Run(run)) => self.run(run),
            (None, Command::Export { number, json, .. }) => self.export(number, json),
            (None, Command::Receipt { json }) => self.receipt(json),
            (None, Command::Close) => Ok(Reply {
                ok: true,
                output: "closed".to_owned(),
                ..Reply::default()
            }),
        };
        let mut reply = result.unwrap_or_else(Reply::from);
        reply.notes.splice(0..0, std::mem::take(&mut self.notes));
        for text in [&mut reply.output, &mut reply.message]
            .into_iter()
            .chain(&mut reply.notes)
        {
            hide(text, &self.secrets, REDACTED);
        }
        if counts {
            let notes: String = (reply.notes.iter())
                .map(|note| format!("\nnote: {note}"))
                .collect();
            let all = format!("{}{}{notes}", reply.output, reply.message);
            self.tokens += O200kTokenCounter.count(&all) as u64;
        }
        reply
    }

    /// Add a note to the next answer, inside its limit.
    pub(crate) fn note(&mut self, note: &str) {
        self.notes.push(note.to_owned());
    }

    fn page(&self) -> Result<Page> {
        self.browser
            .tab()
            .ok_or_else(|| Error::browser("page_closed", "no tab is open"))
    }

    /// Read the page again and give its items identifiers.
    fn refresh(&mut self) -> Result<()> {
        self.browser.connection()?.pump()?;
        if let Some(note) = self.browser.follow_tabs() {
            self.notes.push(note);
        }
        let page = self.page()?;
        let capture = self.browser.capture(&page)?;
        for note in capture.notes {
            if !self.notes.contains(&note) {
                self.notes.push(note);
            }
        }
        let mut view = View::new(&capture.page, &mut self.tracker);
        if !self.secrets.is_empty() {
            view.rewrite(|text| hide(text, &self.secrets, REDACTED));
        }
        for node in &view.observation.nodes {
            let short_lived = matches!(node.role.as_str(), "alert" | "status");
            if short_lived && !node.name.is_empty() {
                let message = format!("{} \"{}\"", node.role, escape_text(&node.name));
                if !self.messages.contains(&message) {
                    self.messages.push(message);
                }
            }
        }
        self.frames = capture
            .page
            .frames
            .into_iter()
            .map(|frame| frame.document)
            .collect();
        self.sessions = capture.sessions;
        self.view = Some(view);
        Ok(())
    }

    /// The caller knows the current page from now on.
    fn remember(&mut self) {
        if let Some(view) = &self.view {
            self.known.learn(&view.observation);
        }
    }

    fn view(&self) -> Result<&View> {
        self.view
            .as_ref()
            .ok_or_else(|| Error::browser("page_closed", "no page is open"))
    }

    fn open(&mut self, url: &str, show: &Show) -> Result<Reply> {
        let (_, notes) = self.browser.open(&complete_url(url))?;
        self.notes.extend(notes);
        self.look(show)
    }

    fn look(&mut self, show: &Show) -> Result<Reply> {
        self.refresh()?;
        let view = self.view()?;
        let observation = match &show.at {
            Some(id) => view.part(id)?,
            None => view.observation.clone(),
        };
        let options = BudgetOptions {
            max_tokens: if show.full {
                u32::MAX as usize
            } else {
                show.max_tokens.unwrap_or(self.settings.max_tokens)
            },
            goal: show.goal.clone(),
            cursor: show.cursor.clone(),
        };
        let output = if show.json {
            serde_json::to_string_pretty(&budget(&observation, &options, &O200kTokenCounter)?)?
        } else {
            render_view(&observation, &options, &self.notes, &O200kTokenCounter)?
        };
        // One item or a later part says nothing about changes in the rest of the page.
        if show.at.is_none() && show.cursor.is_none() {
            self.remember();
        }
        Ok(Reply {
            ok: true,
            output,
            ..Reply::default()
        })
    }

    fn export(&mut self, number: Option<usize>, json: bool) -> Result<Reply> {
        let page = self.page()?;
        let (frame, _) = self.browser.main_frame(&page.session)?;
        let world = self.browser.world(&page.session, &frame)?;
        let answer = self.browser.in_world(&page, &world, &export::script())?;
        let Found { found, cut } = serde_json::from_value(answer)?;
        if cut {
            self.notes
                .push("the page is very large; not all of it was read".to_owned());
        }
        let table = export::choose(&found, number)?;
        Ok(Reply {
            ok: true,
            output: if json {
                serde_json::to_string_pretty(&table.to_json())?
            } else {
                table.to_csv()
            },
            ..Reply::default()
        })
    }

    /// A picture of the page as PNG, or the reason why there is none. Nothing can be removed from a
    /// picture, so none is taken when it could show a secret.
    pub(crate) fn picture(&mut self) -> std::result::Result<Vec<u8>, String> {
        let filled =
            |node: &Node| node.sensitive && node.value.as_ref().is_some_and(|v| !v.is_empty());
        let view = self.view.as_ref();
        if !self.secrets.is_empty()
            || view.is_none_or(|view| view.observation.nodes.iter().any(filled))
        {
            return Err("it could show a secret".to_owned());
        }
        let page = self.page().map_err(|error| error.to_string())?;
        let answer = self
            .browser
            .call(
                Some(&page.session),
                "Page.captureScreenshot",
                json!({"format": "png"}),
                Duration::from_secs(10),
            )
            .map_err(|error| error.to_string())?;
        let data = answer["data"].as_str().unwrap_or_default();
        STANDARD
            .decode(data)
            .map_err(|_| "the browser returned a damaged picture".to_owned())
    }

    // ---- Running steps ----------------------------------------------------------------------

    fn run(&mut self, run: Run) -> Result<Reply> {
        let steps = parse_steps(&run.steps)?;
        let first = run.from.unwrap_or(1);
        if first == 0 || first > steps.len() {
            return Err(Error::browser(
                "invalid_steps",
                format!("there is no step {first} of {}", steps.len()),
            ));
        }
        for name in steps.iter().flat_map(secret_names) {
            if !run.secrets.contains_key(name) {
                return Err(Error::browser(
                    "secret_missing",
                    format!("the environment variable {name} is not set"),
                ));
            }
        }
        for secret in run.secrets.values() {
            if !self.secrets.contains(secret) {
                self.secrets.push(secret.clone());
            }
        }
        self.messages.clear();
        self.refresh()?;
        if run.dry_run {
            return self.dry_run(&steps, first);
        }

        let shown_before = self.messages.len();
        let mut approval = run.approve;
        let mut done = Vec::new();
        let mut problem = None;
        for (index, step) in steps.iter().enumerate().skip(first - 1) {
            if let Some(reached) = self.over_limit() {
                problem = Some((index, Problem::before(&reached)));
                break;
            }
            self.steps += 1;
            match self.run_step(step, &run.secrets, &mut approval) {
                Ok(()) => {
                    self.passed += 1;
                    done.push(index);
                }
                Err(found) => {
                    problem = Some((index, found));
                    break;
                }
            }
        }
        self.stopped_by = problem.as_ref().map(|(_, problem)| problem.code.clone());
        if approval.is_some() {
            self.notes
                .push("the approval code was not used; it fits no step of this run".to_owned());
        }

        // After a crash there is no page to describe.
        let after = self.view()?.observation.clone();
        let vanished = self.vanished(shown_before, &after);
        let limit = run.max_tokens.unwrap_or(self.settings.max_tokens);
        // The steps are done. A report that does not fit must not hide that.
        let changes = match self.changes(&after, limit) {
            Ok(changes) => {
                self.remember();
                changes
            }
            Err(problem) => format!("the page changed, but this is not shown: {problem}"),
        };
        Ok(report(&Report {
            steps: &steps,
            first,
            passed: done.len(),
            problem: problem.as_ref(),
            vanished: &vanished,
            changes: &changes,
            after: &after,
            json: run.json,
        }))
    }

    fn dry_run(&mut self, steps: &[Step], first: usize) -> Result<Reply> {
        let mut lines = Vec::new();
        for (index, step) in steps.iter().enumerate().skip(first - 1) {
            let check = if index + 1 == first {
                match step.action.target().map(|target| self.find(target)) {
                    Some(Err(problem)) => format!("would stop: {}: {problem}", problem.code()),
                    _ => "ready".to_owned(),
                }
            } else {
                "checked when it is reached".to_owned()
            };
            lines.push(format!(
                "{}. {} ({check})",
                index + 1,
                step.action.describe()
            ));
            for expect in &step.expect {
                lines.push(format!("   expect {}", expect.describe()));
            }
        }
        lines.push("nothing was done".to_owned());
        Ok(Reply {
            ok: true,
            output: lines.join("\n"),
            ..Reply::default()
        })
    }

    /// One step with its recovery.
    fn run_step(
        &mut self,
        step: &Step,
        secrets: &HashMap<String, String>,
        approval: &mut Option<String>,
    ) -> Checked<()> {
        let Err(problem) = self.attempt(step, secrets, approval) else {
            return Ok(());
        };
        let may_recover = problem.status != Status::Unknown
            && !matches!(
                problem.code.as_str(),
                "confirmation_required" | "site_not_allowed"
            );
        if step.on_fail.is_empty() || !may_recover {
            return Err(problem);
        }
        for recovery in &step.on_fail {
            if let Err(second) = self.attempt(recovery, secrets, approval) {
                self.notes.push(format!(
                    "recovery also failed at {}: {}",
                    recovery.action.describe(),
                    second.message
                ));
                return Err(problem);
            }
        }
        self.notes.push(format!(
            "recovered from {}: {}",
            problem.code, problem.message
        ));
        if problem.status == Status::NotAttempted {
            self.attempt(step, secrets, approval)
        } else {
            // The action already ran once. Doing it again could pay or send twice.
            self.await_result(step, None)
        }
    }

    fn attempt(
        &mut self,
        step: &Step,
        secrets: &HashMap<String, String>,
        approval: &mut Option<String>,
    ) -> Checked<()> {
        let before = |error: Error| Problem::before(&error);
        self.refresh().map_err(before)?;
        let view = self.view().map_err(before)?;
        let old_document = view.observation.document.clone();
        let ids = view.observation.nodes.iter().map(|node| node.id.clone());
        let ids = ids.collect();
        if !step.expect.is_empty() && step.expect.iter().all(|expect| expect.holds(view)) {
            let action = step.action.describe();
            self.notes.push(format!(
                "the result expected from {action} was already there before it"
            ));
        }

        self.at_step_start = ids;
        let ready = match step.action.target() {
            Some(target) => Some(self.prepare(&step.action, target, secrets, approval)?),
            None => {
                self.approve_keys(&step.action, approval)?;
                None
            }
        };
        let connection = self.browser.connection().map_err(before)?;
        connection.accept_dialogs = step.accept_dialog;
        connection.refused_sites.clear();
        connection.closed_dialogs.clear();

        self.perform(&step.action, ready.as_ref(), secrets)?;
        self.await_result(step, Some(&old_document))
    }

    /// Find the item and make sure that it can be used. Nothing is pressed or typed yet.
    fn prepare(
        &mut self,
        action: &Action,
        target: &Target,
        secrets: &HashMap<String, String>,
        approval: &mut Option<String>,
    ) -> Checked<Ready> {
        let before = |error: Error| Problem::before(&error);
        for _ in 0..TARGET_TRIES {
            let index = self.find(target).map_err(before)?;
            let element = self.element(index).map_err(before)?;
            let node = self.view().map_err(before)?.observation.nodes[index].clone();
            let scrolls = matches!(action, Action::Scroll(_));
            if node.states.contains(&NodeState::Disabled) && !scrolls {
                return Err(before(Error::browser(
                    "disabled",
                    format!("{} cannot be used now", short(&node)),
                )));
            }
            let types = matches!(action, Action::Fill { .. } | Action::Select { .. });
            if node.states.contains(&NodeState::Readonly) && types {
                return Err(before(Error::browser(
                    "disabled",
                    format!("{} can only be read", short(&node)),
                )));
            }
            self.check_rules(action, index, &element, secrets, approval)?;

            let page = self.page().map_err(before)?;
            let reached = if scrolls {
                self.browser.scroll_to(&element).map(|()| (0.0, 0.0))
            } else {
                self.browser.point_at(&page, &element)
            };
            let problem = match reached {
                Ok(point) => {
                    return Ok(Ready {
                        element,
                        sensitive: node.sensitive,
                        point,
                    });
                }
                // Rebuilt between looking and acting: look again. Its identifier may be the same.
                Err(Obstacle::Replaced) => {
                    self.refresh().map_err(before)?;
                    continue;
                }
                // An element that is gone has no size either.
                Err(Obstacle::NotVisible) if !self.browser.exists(&element).map_err(before)? => {
                    self.refresh().map_err(before)?;
                    continue;
                }
                Err(Obstacle::NotVisible) => Error::browser(
                    "not_visible",
                    format!("{} is not visible on the page", short(&node)),
                ),
                Err(Obstacle::Covered(by)) => Error::browser(
                    "covered_by",
                    format!("{} is covered by {}", short(&node), self.name_of(by, index)),
                ),
                Err(Obstacle::Problem(error)) => error,
            };
            return Err(before(problem));
        }
        Err(before(Error::browser(
            "stale_ref",
            format!("the page keeps replacing {}", target.describe()),
        )))
    }

    fn perform(
        &mut self,
        action: &Action,
        ready: Option<&Ready>,
        secrets: &HashMap<String, String>,
    ) -> Checked<()> {
        let page = self.page().map_err(|error| Problem::before(&error))?;
        let after = |error: Error| Problem::after(&error);
        let lost = |obstacle: Obstacle| match obstacle {
            Obstacle::Problem(error) => Problem::before(&error),
            _ => Problem::before(&Error::browser(
                "stale_ref",
                "the page replaced the item just before it was used",
            )),
        };
        match (action, ready) {
            (Action::Click(_), Some(ready)) => {
                self.browser.click_at(&page, ready.point).map_err(after)
            }
            (Action::Fill { target, value }, Some(ready)) => {
                let value = match value {
                    Input::Plain(value) => value,
                    Input::Secret(name) => &secrets[name],
                };
                // What goes into a password field is a secret, also when it was written in the steps.
                if ready.sensitive && !self.secrets.contains(value) {
                    self.secrets.push(value.clone());
                }
                self.browser.focus(&ready.element).map_err(lost)?;
                match self.browser.type_into(&page, &ready.element, value) {
                    Ok(true) => Ok(()),
                    Ok(false) => Err(after(Error::browser(
                        "value_rejected",
                        format!("{} did not keep the typed value", target.describe()),
                    ))),
                    Err(error) if error.code() == "wrong_action" => Err(Problem::before(&error)),
                    Err(error) => Err(after(error)),
                }
            }
            (Action::Select { option, .. }, Some(ready)) => self
                .browser
                .choose(&ready.element, option)
                .map_err(|error| match error.code() {
                    "wrong_action" | "disabled" | "target_not_found" => Problem::before(&error),
                    _ => after(error),
                }),
            (Action::Press { key, .. }, ready) => {
                if let Some(ready) = ready {
                    self.browser.focus(&ready.element).map_err(lost)?;
                }
                self.browser.key(&page, key).map_err(|error| {
                    if error.code() == "invalid_key" {
                        Problem::before(&error)
                    } else {
                        after(error)
                    }
                })
            }
            (Action::Scroll(Scroll::Down), _) => {
                self.browser.scroll_page(&page, true).map_err(after)
            }
            (Action::Scroll(Scroll::Up), _) => {
                self.browser.scroll_page(&page, false).map_err(after)
            }
            (Action::Open(url), _) => {
                let (_, notes) = self.browser.open(&complete_url(url)).map_err(|error| {
                    if error.code() == "site_not_allowed" {
                        Problem::before(&error)
                    } else {
                        after(error)
                    }
                })?;
                self.notes.extend(notes);
                Ok(())
            }
            // The target was already brought onto the screen.
            (Action::Scroll(Scroll::To(_)) | Action::Click(_), _)
            | (Action::Fill { .. } | Action::Select { .. }, None) => Ok(()),
        }
    }

    /// Wait for the expected result, or for a quiet page when nothing is expected.
    fn await_result(&mut self, step: &Step, old_document: Option<&str>) -> Checked<()> {
        let after = |error: Error| Problem::after(&error);
        let used = self.page().ok();
        let chosen = step.timeout_ms.map(Duration::from_millis);
        let started = Instant::now();
        let mut busy = None;
        if step.expect.is_empty() {
            let deadline = started + chosen.unwrap_or(SETTLE_LIMIT);
            self.notice_tabs().map_err(after)?;
            let page = self.page().map_err(after)?;
            busy = match self.browser.settle_after(&page, started, deadline) {
                Ok(busy) => busy,
                // The tab closed itself. If another one is left, that is the page now.
                Err(error) if error.code() == "page_closed" => None,
                Err(error) => return Err(after(error)),
            };
            self.refresh().map_err(after)?;
        } else {
            let deadline = started + chosen.unwrap_or(EXPECT_LIMIT);
            loop {
                match self.holds_steadily(step, started, deadline) {
                    Ok(true) => {
                        let notes = self.browser.dialog_notes().map_err(after)?;
                        self.notes.extend(notes);
                        return Ok(());
                    }
                    Ok(false) => {}
                    // The page is being replaced. Keep waiting for the next one.
                    Err(error)
                        if matches!(error.code(), "browser_refused" | "browser_timeout")
                            && Instant::now() < deadline => {}
                    Err(error) => return Err(after(error)),
                }
                let refused = !self
                    .browser
                    .connection()
                    .map_err(after)?
                    .refused_sites
                    .is_empty();
                if refused || Instant::now() >= deadline {
                    break;
                }
                let pause = Duration::from_millis(50);
                let connection = self.browser.connection().map_err(after)?;
                connection.pump_for(pause).map_err(after)?;
            }
        }
        let notes = self.browser.dialog_notes().map_err(after)?;
        self.notes.extend(notes);
        self.explain_result(step, used.as_ref(), old_document, busy)
    }

    fn notice_tabs(&mut self) -> Result<()> {
        self.browser
            .connection()?
            .pump_for(Duration::from_millis(30))?;
        if let Some(note) = self.browser.follow_tabs() {
            self.notes.push(note);
        }
        Ok(())
    }

    /// True when everything expected is there and stays there while the page becomes quiet.
    fn holds_steadily(&mut self, step: &Step, acted: Instant, deadline: Instant) -> Result<bool> {
        self.refresh()?;
        let holds = |session: &Self| {
            session
                .view()
                .map(|view| step.expect.iter().all(|expect| expect.holds(view)))
        };
        if !holds(self)? {
            return Ok(false);
        }
        let page = self.page()?;
        let soon = Instant::now() + Duration::from_secs(1);
        self.browser
            .settle_after(&page, acted, soon.min(deadline))?;
        self.refresh()?;
        holds(self)
    }

    /// Decide whether the result is good, and name what is wrong with it.
    fn explain_result(
        &mut self,
        step: &Step,
        used: Option<&Page>,
        old_document: Option<&str>,
        busy: Option<&str>,
    ) -> Checked<()> {
        let after = |error: Error| Problem::after(&error);
        let failed = |code, message: String| {
            Err(Problem::new(Status::Failed, &Error::browser(code, message)))
        };
        let refused = self
            .browser
            .connection()
            .map_err(after)?
            .refused_sites
            .pop();
        if let Some(target) = refused {
            return failed(
                "site_not_allowed",
                format!("the page tried to go to {target}, which is not in allowed_sites"),
            );
        }
        let page = self.page().map_err(after)?;
        let view = self.view().map_err(after)?;
        let document = view.observation.document.clone();
        let new_document = old_document.is_some_and(|old| old != document);
        let missing: Vec<String> = step
            .expect
            .iter()
            .filter(|expect| !expect.holds(view))
            .map(crate::workflow::Expect::describe)
            .collect();
        let found = self.notable(new_document);
        if new_document {
            if let Some(status) = self.browser.http_problem(&page).map_err(after)? {
                return failed(
                    "http_error",
                    format!("the server answered with error {status}"),
                );
            }
            let nodes = &self.view().map_err(after)?.observation.nodes;
            let asks_password = nodes
                .iter()
                .any(|node| node.sensitive && node.name.to_lowercase().contains("password"));
            if asks_password && !missing.is_empty() {
                return failed(
                    "authentication_required",
                    format!(
                        "the site asks to sign in; expected {}",
                        missing.join(" and ")
                    ),
                );
            }
        }
        if !missing.is_empty() && used.is_some_and(|used| !self.browser.has_tab(used)) {
            return Err(Problem::after(&Error::browser(
                "page_closed",
                format!(
                    "the tab closed before its result was seen; expected {}",
                    missing.join(" and ")
                ),
            )));
        }
        if !missing.is_empty() {
            let mut message = format!("expected {}", missing.join(" and "));
            message.push_str(&format!("\nfound: {found}"));
            let blocked = self
                .browser
                .ledger()
                .map_err(after)?
                .totals()
                .requests_blocked;
            if blocked > 0 && self.settings.data != DataMode::Full {
                message.push_str(&format!(
                    "\n{blocked} requests were blocked in {} mode; if the page needs them, use full",
                    self.settings.data.name()
                ));
            }
            return failed("unexpected_result", message);
        }
        if let Some(busy) = busy {
            return failed(
                "not_settled",
                format!("{busy}; add an expected result to continue without waiting for quiet"),
            );
        }
        Ok(())
    }

    /// The most telling items on the page now, for an error message.
    fn notable(&self, new_document: bool) -> String {
        let Some(view) = &self.view else {
            return "nothing".to_owned();
        };
        let nodes = &view.observation.nodes;
        let fresh = |node: &&Node| new_document || !self.at_step_start.contains(&node.id);
        let urgent = |node: &&Node| node.effective_priority() == NodePriority::Dialog;
        let mut found: Vec<&Node> = nodes.iter().filter(urgent).filter(fresh).collect();
        found.extend(nodes.iter().filter(urgent).filter(|node| !fresh(node)));
        found.extend(nodes.iter().filter(fresh).filter(|node| !urgent(node)));
        found.extend(nodes.iter().filter(|node| node.role == "heading"));
        let mut lines: Vec<String> = Vec::new();
        for line in found.into_iter().map(short) {
            if lines.len() < 3 && !lines.contains(&line) {
                lines.push(line);
            }
        }
        if lines.is_empty() {
            "nothing new".to_owned()
        } else {
            lines.join(", ")
        }
    }

    // ---- Finding items -----------------------------------------------------------------------

    fn find(&mut self, target: &Target) -> Result<usize> {
        match target {
            Target::Id(id) => {
                let nodes = &self.view()?.observation.nodes;
                if let Some(index) = nodes.iter().position(|node| node.id == *id) {
                    return Ok(index);
                }
                self.explain_missing(id)
            }
            Target::Named { role, name, within } => {
                self.find_named(target, role, name, within.as_deref())
            }
        }
    }

    fn explain_missing(&mut self, id: &str) -> Result<usize> {
        let known = self
            .tracker
            .element_of(id)
            .map(|(frame, element)| (frame.to_owned(), element));
        if let Some((frame, node)) = known {
            let Some(index) = self.frames.iter().position(|known| *known == frame) else {
                return Err(Error::browser(
                    "frame_detached",
                    format!("the frame that contained {id} is gone"),
                ));
            };
            let element = Element {
                session: self.sessions[index].clone(),
                frame: frame_id(&frame).to_owned(),
                node,
            };
            if self.browser.exists(&element)? {
                return Err(Error::browser("not_visible", format!("{id} is hidden now")));
            }
        }
        Err(Error::StaleRef(id.to_owned()))
    }

    fn find_named(
        &self,
        wanted: &Target,
        role: &str,
        name: &str,
        within: Option<&str>,
    ) -> Result<usize> {
        let view = self.view()?;
        let nodes = &view.observation.nodes;
        let fits = |index: &usize| within.is_none_or(|text| has_words(view.context(*index), text));
        let named: Vec<usize> = (0..nodes.len())
            .filter(|&index| nodes[index].role == role && nodes[index].name == name)
            .collect();
        let found: Vec<usize> = named.iter().copied().filter(fits).collect();
        let list = |indices: &[usize]| {
            let shown: Vec<String> = indices
                .iter()
                .take(MAX_CANDIDATES)
                .map(|&index| brief(&nodes[index]))
                .collect();
            let more = indices.len().saturating_sub(MAX_CANDIDATES);
            let more = if more > 0 {
                format!("\n... {more} more")
            } else {
                String::new()
            };
            format!("\n{}{more}", shown.join("\n"))
        };
        match found.as_slice() {
            [only] => Ok(*only),
            [] => {
                let close = if named.is_empty() {
                    similar(nodes, role, name)
                } else {
                    named
                };
                let hint = if close.is_empty() {
                    String::new()
                } else {
                    format!("; similar items:{}", list(&close))
                };
                Err(Error::browser(
                    "target_not_found",
                    format!("nothing visible matches {}{hint}", wanted.describe()),
                ))
            }
            several => Err(Error::browser(
                "ambiguous_target",
                format!(
                    "{} items match {}; use an identifier or 'in':{}",
                    several.len(),
                    wanted.describe(),
                    list(several)
                ),
            )),
        }
    }

    fn element(&self, index: usize) -> Result<Element> {
        let place = self.view()?.place(index);
        let node = place.element.ok_or_else(|| {
            Error::browser("wrong_action", "this item has no element that can be used")
        })?;
        Ok(Element {
            session: self.sessions[place.frame].clone(),
            frame: frame_id(&self.frames[place.frame]).to_owned(),
            node,
        })
    }

    /// Name of the item that covers another one.
    fn name_of(&mut self, element: Option<i64>, target: usize) -> String {
        let something = "something else on the page".to_owned();
        let (Some(element), Ok(covered)) = (element, self.element(target)) else {
            return something;
        };
        let covering = Element {
            node: element,
            ..covered
        };
        let Ok(parents) = self.browser.with_parents(&covering) else {
            return something;
        };
        let Some(view) = &self.view else {
            return something;
        };
        let nodes = &view.observation.nodes;
        let at = |element: i64| {
            (0..nodes.len())
                .find(|&index| view.place(index).element == Some(element) && index != target)
        };
        // A dialog says more than the paragraph inside it.
        let items: Vec<usize> = parents.iter().filter_map(|&parent| at(parent)).collect();
        let best = items
            .iter()
            .find(|&&index| nodes[index].effective_priority() == NodePriority::Dialog)
            .or(items.first());
        if let Some(&index) = best {
            return format!("{} {}", nodes[index].id, short(&nodes[index]));
        }
        match self.browser.text_of(&covering) {
            Ok(text) if !text.is_empty() => format!("\"{}\"", escape_text(&text)),
            _ => something,
        }
    }

    // ---- Rules ---------------------------------------------------------------------------------

    /// Stop before risky actions, unless a person approved exactly this one.
    fn check_rules(
        &mut self,
        action: &Action,
        index: usize,
        element: &Element,
        secrets: &HashMap<String, String>,
        approval: &mut Option<String>,
    ) -> Checked<()> {
        let before = |error: Error| Problem::before(&error);
        let enter = match action {
            Action::Click(_) => false,
            Action::Press { key, .. } => {
                let key = key.trim().to_ascii_lowercase();
                if key != "enter" && key != "space" {
                    return Ok(());
                }
                key == "enter"
            }
            _ => return Ok(()),
        };
        let view = self.view().map_err(before)?;
        let node = view.observation.nodes[index].clone();
        let context = view.context(index).to_owned();
        let document = view.observation.document.clone();
        let address = view.observation.url.clone().unwrap_or_default();

        let submit = match self.browser.would_submit(element, enter) {
            Ok(submit) => submit,
            // Replaced just now. The caller looks again and checks again.
            Err(error) if error.code() == "browser_refused" => return Ok(()),
            Err(error) => return Err(before(error)),
        };
        let words = &self.settings.confirm;
        let reason = if let Some(word) =
            risky_word(&node.name, words).or_else(|| risky_word(&submit.button, words))
        {
            format!("its name contains \"{word}\"")
        } else if submit.address.starts_with("http") && site(&submit.address) != site(&address) {
            format!(
                "it sends the form to another site, {}",
                site(&submit.address)
            )
        } else {
            return Ok(());
        };

        // Everything that must still be the same when the approval is used.
        let values: String = self
            .view()
            .map_err(before)?
            .observation
            .nodes
            .iter()
            .filter(|node| node.interactive)
            .map(|node| format!("{}={:?}{:?}", node.id, node.visible_value(), node.states))
            .collect();
        let typed: String = secrets.keys().map(String::as_str).collect();
        let code = approval_code(&[
            &self.approvals.to_string(),
            &document,
            &address,
            &action.describe(),
            &node.id,
            &node.name,
            &context,
            &submit.address,
            &values,
            &typed,
        ]);
        if approval.as_deref() == Some(code.as_str()) {
            *approval = None;
            self.approvals += 1;
            return Ok(());
        }
        let changed = if approval.is_some() {
            "; the given code belongs to another step or an earlier state of the page"
        } else {
            ""
        };
        let mut problem = before(Error::browser(
            "confirmation_required",
            format!(
                "{} {} needs a person's approval, because {reason}{changed}",
                node.id,
                short(&node)
            ),
        ));
        problem.approval = Some(code);
        Err(problem)
    }

    /// Enter and Space also press the button that has the focus.
    fn approve_keys(&mut self, action: &Action, approval: &mut Option<String>) -> Checked<()> {
        let before = |error: Error| Problem::before(&error);
        if !matches!(action, Action::Press { .. }) {
            return Ok(());
        }
        let page = self.page().map_err(before)?;
        let Some((session, node)) = self.browser.focused(&page).map_err(before)? else {
            return Ok(());
        };
        let view = self.view().map_err(before)?;
        let found = (0..view.observation.nodes.len()).find(|&index| {
            let place = view.place(index);
            place.element == Some(node) && self.sessions[place.frame] == session
        });
        let Some(index) = found else {
            return Ok(());
        };
        let element = self.element(index).map_err(before)?;
        self.check_rules(action, index, &element, &HashMap::new(), approval)
    }

    fn over_limit(&mut self) -> Option<Error> {
        let limits = self.settings.limits.clone();
        let used = self.browser.ledger().ok()?.totals().bytes_used;
        let spent = price(self.tokens, self.settings.price_per_million_tokens);
        let reached = if limits.tokens.is_some_and(|limit| self.tokens >= limit) {
            "token"
        } else if limits.bytes.is_some_and(|limit| used >= limit) {
            "data"
        } else if limits
            .seconds
            .is_some_and(|limit| self.started.elapsed().as_secs() >= limit)
        {
            "time"
        } else if limits
            .price
            .is_some_and(|limit| spent.is_some_and(|spent| spent >= limit))
        {
            "price"
        } else {
            return None;
        };
        Some(Error::browser(
            "budget_exhausted",
            format!("the {reached} limit of this session is reached; see its receipt"),
        ))
    }

    // ---- Reports -------------------------------------------------------------------------------

    /// Messages that appeared and disappeared again during a run.
    fn vanished(&self, known: usize, after: &Observation) -> Vec<String> {
        let still = |message: &String| {
            after
                .nodes
                .iter()
                .any(|node| format!("{} \"{}\"", node.role, escape_text(&node.name)) == *message)
        };
        self.messages
            .iter()
            .skip(known)
            .filter(|message| !still(message))
            .take(MAX_VANISHED)
            .map(|message| cut(message))
            .collect()
    }

    /// What changed, or the whole view when that is shorter.
    fn changes(&self, after: &Observation, limit: usize) -> Result<String> {
        let options = BudgetOptions::new(limit);
        let counter = &O200kTokenCounter;
        let Some(mut lines) = self.known.describe(after) else {
            return render_view(after, &options, &[], counter);
        };
        if self.known.last().is_some_and(|last| last.url != after.url) {
            let url = after.url.as_deref().unwrap_or_default();
            lines.insert(0, format!("address {}", escape_text(url)));
        }
        if lines.is_empty() {
            return Ok("no changes".to_owned());
        }
        let report = lines.join("\n");
        // A short report cannot be worth replacing, and skipping the view saves time.
        if lines.len() < 8 && counter.fits(&report, limit) {
            return Ok(report);
        }
        let view = render_view(after, &options, &[], counter)?;
        Ok(if counter.fits(&report, counter.count(&view).min(limit)) {
            report
        } else {
            view
        })
    }

    fn receipt(&mut self, json: bool) -> Result<Reply> {
        let ledger = self.browser.ledger()?;
        let receipt = Receipt {
            protocol: crate::PROTOCOL_VERSION.to_owned(),
            task: Some(self.name.clone()),
            success: self.stopped_by.is_none(),
            steps: self.steps,
            steps_passed: self.passed,
            stopped_by: self.stopped_by.clone(),
            tokens: TokenCosts {
                output_estimated: self.tokens,
                tool_descriptions_estimated: self.tool_tokens,
                counter: O200kTokenCounter.name().to_owned(),
            },
            network: ledger.totals(),
            duration_ms: u64::try_from(self.started.elapsed().as_millis()).unwrap_or(u64::MAX),
            data_mode: self.settings.data,
            estimated_price: price(self.tokens, self.settings.price_per_million_tokens),
            largest: ledger.largest(5),
        };
        Ok(Reply {
            ok: true,
            output: if json {
                serde_json::to_string_pretty(&receipt)?
            } else {
                receipt.render_text()
            },
            ..Reply::default()
        })
    }
}

/// The result of a run, before it becomes text or JSON.
struct Report<'a> {
    steps: &'a [Step],
    first: usize,
    passed: usize,
    problem: Option<&'a (usize, Problem)>,
    vanished: &'a [String],
    changes: &'a str,
    after: &'a Observation,
    json: bool,
}

fn report(report: &Report) -> Reply {
    let total = report.steps.len();
    let asked = total - report.first + 1;
    let rest: Vec<String> = report.problem.map_or_else(Vec::new, |(index, _)| {
        let rest = &report.steps[index + 1..];
        rest.iter().map(|step| step.action.describe()).collect()
    });
    let output = if report.json {
        let mut steps: Vec<Value> = (report.first..report.first + report.passed)
            .map(|number| json!({"step": number, "status": Status::Passed}))
            .collect();
        if let Some((index, problem)) = report.problem {
            steps.push(json!({
                "step": index + 1, "status": problem.status,
                "error": {"name": problem.code, "message": problem.message},
            }));
        }
        let result = json!({
            "protocol": crate::PROTOCOL_VERSION,
            "ok": report.problem.is_none(),
            "steps_total": total,
            "steps_passed": report.passed,
            "steps": steps,
            "not_attempted": rest,
            "messages": report.vanished,
            "document": report.after.document,
            "url": report.after.url,
            "changes": report.changes,
        });
        format!("{result:#}")
    } else {
        let mut lines = Vec::new();
        match report.problem {
            None if total == 1 => {
                lines.push(format!("ok: {}", report.steps[0].action.describe()));
            }
            None => lines.push(format!("passed {} of {asked} steps", report.passed)),
            Some((index, problem)) => {
                let status = match problem.status {
                    Status::Unknown => {
                        "unknown: the action was sent, so check the result before repeating it"
                    }
                    Status::NotAttempted => "not attempted: nothing was done in this step",
                    _ => "failed: the action was done, but the result is wrong",
                };
                lines.push(format!(
                    "stopped at step {} of {total}: {}: {}",
                    index + 1,
                    problem.code,
                    problem.message
                ));
                lines.push(status.to_owned());
                if !rest.is_empty() {
                    lines.push(format!("steps left: {}", rest.join("; ")));
                }
            }
        }
        for message in report.vanished {
            lines.push(format!("shown for a moment: {message}"));
        }
        lines.push(report.changes.to_owned());
        lines.join("\n")
    };
    Reply {
        ok: report.problem.is_none(),
        output,
        error: report.problem.map(|(_, problem)| problem.code.clone()),
        approval: report.problem.and_then(|(index, problem)| {
            Some(Approval {
                step: index + 1,
                code: problem.approval.clone()?,
            })
        }),
        ..Reply::default()
    }
}

/// An item without its identifier, for messages.
fn short(node: &Node) -> String {
    format!("{} \"{}\"", node.role, escape_text(&cut(&node.name)))
}

/// A complete line for an item to choose from, with long texts cut.
fn brief(node: &Node) -> String {
    Node {
        name: cut(&node.name),
        value: node.value.as_deref().map(cut),
        context: node.context.as_deref().map(cut),
        ..node.clone()
    }
    .render_line()
}

fn cut(text: &str) -> String {
    let mut short: String = text.chars().take(80).collect();
    if short.len() < text.len() {
        short.push('…');
    }
    short
}

fn frame_id(document: &str) -> &str {
    document.split(':').next().unwrap_or_default()
}

fn secret_names(step: &Step) -> Vec<&String> {
    let own = match &step.action {
        Action::Fill {
            value: Input::Secret(name),
            ..
        } => Some(name),
        _ => None,
    };
    let recovery = step.on_fail.iter().flat_map(secret_names);
    own.into_iter().chain(recovery).collect()
}

/// Up to three items that the caller may have meant.
fn similar(nodes: &[Node], role: &str, name: &str) -> Vec<usize> {
    let wanted = name.to_lowercase();
    let mut scored: Vec<(usize, usize)> = nodes
        .iter()
        .enumerate()
        .filter_map(|(index, node)| {
            let has = node.name.to_lowercase();
            let words = wanted.split_whitespace().filter(|word| has.contains(word));
            let same = usize::from(has == wanted) * 10;
            let misspelled = strsim::jaro_winkler(&has, &wanted) > 0.85;
            let close = same + words.count() * 2 + usize::from(misspelled);
            let score = close + usize::from(node.role == role && node.interactive);
            (close > 0).then_some((score, index))
        })
        .collect();
    scored.sort_by_key(|&(score, index)| (std::cmp::Reverse(score), index));
    scored.into_iter().take(3).map(|(_, index)| index).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn secrets_are_hidden_in_every_shape() {
        let secrets = ["pa ss&\"1".to_owned(), "abc".to_owned()];
        let mut text = "x=pa+ss%26%221 y=pa%20ss%26%221 \"pa ss&\\\"1\" pa ss&\"1 abc".to_owned();
        hide(&mut text, &secrets, REDACTED);
        assert_eq!(
            text,
            "x=[redacted] y=[redacted] \"[redacted]\" [redacted] abc"
        );
    }

    #[test]
    fn unknown_fields_are_refused() {
        let good = json!({"do": "run", "steps": [{"click": "e1"}]});
        assert!(serde_json::from_value::<Command>(good).is_ok());
        for bad in [
            json!({"do": "run", "steps": [], "aprove": "x"}),
            json!({"do": "look", "show": {"max": 5}}),
            json!({"do": "delete"}),
        ] {
            assert!(
                serde_json::from_value::<Command>(bad.clone()).is_err(),
                "{bad}"
            );
        }
    }
}
