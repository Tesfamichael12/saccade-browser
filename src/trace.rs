//! Recording a run in one file, and repeating it without a network.
//!
//! A trace is a zip file. Secrets are replaced in memory, so they never reach the disk. A trace from
//! somebody else is untrusted: everything in it is checked, and nothing is unpacked to the disk.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::fmt::Write as _;
use std::fs::File;
use std::io::{Cursor, Read, Write};
use std::path::Path;
use std::time::{Instant, SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipArchive, ZipWriter};

use crate::browser::{BrowserOptions, browser_version, complete_url, find_browser};
use crate::config::{Limits, Settings};
use crate::error::{Error, Result};
use crate::observation::{REDACTED, escape_text};
use crate::secrets::{clean_address, hide_in_file, in_address, in_form, in_text};
use crate::session::{Command, Reply, Run, Session, Show};
use crate::tape::sha256;
use crate::tape::{Clock, Exchange, MAX_BODIES, MAX_BODY, Mode, Player, REMOVED, Recorder, Tape};
use crate::workflow::parse_steps;

/// Name of the picture inside a trace.
const PICTURE: &str = "failure.png";
/// Version of the file format.
pub const FORMAT: u32 = 1;
/// Largest trace file, and largest content of one.
const MAX_FILE: u64 = 200 * 1024 * 1024;
const MAX_FILES: usize = 20_000;
/// Pages larger than this are not searched for named secrets.
const MAX_SEARCHED: usize = 5 * 1024 * 1024;
/// Different lines shown for one view.
const MAX_LINES: usize = 6;

/// Headers that hold logins, or that describe the transfer instead of the content.
const DROPPED_HEADERS: [&str; 14] = [
    "set-cookie",
    "set-cookie2",
    "authorization",
    "authentication-info",
    "proxy-authenticate",
    "proxy-authentication-info",
    "www-authenticate",
    "content-encoding",
    "content-length",
    "transfer-encoding",
    "connection",
    "keep-alive",
    "report-to",
    "nel",
];

/// What a trace is about.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Manifest {
    /// Version of the file format.
    pub format: u32,
    /// Program that made the file.
    pub saccade: String,
    /// Browser that was used.
    pub browser: String,
    /// Address of the first page.
    pub url: String,
    /// Settings of the run.
    pub settings: Settings,
    /// Start of the recording, in milliseconds since 1970.
    pub started_ms: i64,
    /// Start of the page's random numbers.
    pub seed: u32,
    /// Time zone of the page.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub timezone: Option<String>,
    /// What the pages used that can be different in every run.
    pub seen: Vec<String>,
    /// What was removed for safety, and how often.
    pub removed: BTreeMap<String, u64>,
    /// Answers that were not saved, with the reason.
    pub left_out: Vec<String>,
    /// Every other file in the trace.
    pub files: Vec<Entry>,
}

/// A file inside a trace.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Entry {
    /// Name.
    pub name: String,
    /// Size in bytes.
    pub size: u64,
    /// Checksum. It finds damage, and does not prove who made the file.
    pub sha256: String,
}

/// One step and how it ended.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StepResult {
    /// Number, starting at 1.
    pub step: usize,
    /// The step as in a step file.
    pub action: Value,
    /// Name of the status, such as `passed`.
    pub status: String,
    /// Stable name of the problem.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    /// Explanation of the problem.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub message: String,
    /// How long the step took.
    pub duration_ms: u64,
}

/// A recorded run.
#[derive(Debug, Clone, PartialEq)]
pub struct Trace {
    /// What the trace is about.
    pub manifest: Manifest,
    /// Steps that were started.
    pub steps: Vec<StepResult>,
    /// The whole page after opening it and after each step.
    pub views: Vec<String>,
    /// Requests with their answers.
    pub requests: Vec<Exchange>,
    /// What the run cost.
    pub receipt: Value,
    /// The page where the run stopped, as PNG.
    pub picture: Option<Vec<u8>>,
}

/// How close a replay came to the recording.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Level {
    /// Every step and every view is the same.
    Exact,
    /// Every step ended in the same way, but a view has another text.
    SameOutcome,
    /// A step ended in another way.
    Different,
    /// A step ended in another way, and data for it is missing in the trace.
    NotPossible,
}

/// The result of a replay.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Replay {
    /// How close it came.
    pub level: Level,
    /// Steps in the recording.
    pub steps_recorded: usize,
    /// Steps that were replayed.
    pub steps_replayed: usize,
    /// First step that is different. Zero is opening the page.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub first_difference: Option<usize>,
    /// What is different there: `-` was recorded, `+` is new.
    pub difference: Vec<String>,
    /// Possible reasons of the difference.
    pub possible_causes: Vec<String>,
    /// What the pages used that can be different in every run.
    pub seen: Vec<String>,
    /// Requests without a saved answer.
    pub missing: Vec<String>,
    /// Requests that matched except for a time or a random value.
    pub similar: Vec<String>,
}

/// What to record.
#[derive(Debug, Clone)]
pub struct Recording {
    /// Address of the first page.
    pub url: String,
    /// Steps as in a step file.
    pub steps: Value,
    /// Values for `value_env`.
    pub secrets: HashMap<String, String>,
    /// Settings of the run.
    pub settings: Settings,
    /// Browser to use.
    pub browser: BrowserOptions,
    /// A person allowed every risky step of this run.
    pub allow_risky: bool,
    /// Save a picture of the page when a step fails.
    pub picture: bool,
}

/// A finished run, recorded or replayed.
struct Finished {
    session: Session,
    steps: Vec<StepResult>,
    views: Vec<String>,
}

/// Other steps that were tried on the recorded pages.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Trial {
    /// Steps that were started and how they ended.
    pub steps: Vec<StepResult>,
    /// Steps in the file.
    pub steps_total: usize,
    /// Requests without a saved answer.
    pub missing: Vec<String>,
}

fn now_ms() -> i64 {
    let time = SystemTime::now().duration_since(UNIX_EPOCH);
    time.map_or(0, |time| {
        i64::try_from(time.as_millis()).unwrap_or_default()
    })
}

fn invalid(problem: impl Into<String>) -> Error {
    Error::browser("invalid_trace", problem)
}

/// Run steps and keep everything that is needed to repeat them.
///
/// A run that stops at a problem is a good recording too.
///
/// # Errors
///
/// Returns an error for invalid steps, or when the browser or the first page does not open.
pub fn record(recording: Recording) -> Result<Trace> {
    parse_steps(&recording.steps)?;
    let program = find_browser(recording.browser.executable.as_deref())?;
    let started_ms = now_ms();
    let clock = Clock {
        seed: u32::from_str_radix(&sha256(&started_ms.to_le_bytes())[..8], 16).unwrap_or(1),
        ..Clock::default()
    };
    let seed = clock.seed;
    let mut settings = recording.settings;
    if recording.allow_risky {
        settings.confirm.clear();
    }
    let options = BrowserOptions {
        tape: Some(Tape {
            clock,
            mode: Mode::Record(Recorder::default()),
        }),
        ..recording.browser
    };
    let url = complete_url(&recording.url);
    let mut done = play(
        &url,
        &recording.steps,
        &recording.secrets,
        settings.clone(),
        options,
    )?;

    let recorder = match done.session.tape().map(|tape| &mut tape.mode) {
        Some(Mode::Record(recorder)) => std::mem::take(recorder),
        _ => Recorder::default(),
    };
    let receipt = done.session.handle(Command::Receipt { json: true });
    let failed = done.steps.iter().any(|step| step.error.is_some());
    let (picture, no_picture) = match (recording.picture && failed).then(|| done.session.picture())
    {
        Some(Ok(picture)) => (Some(picture), None),
        Some(Err(reason)) => (None, Some(format!("picture of the failure ({reason})"))),
        None => (None, None),
    };
    let trace = Trace {
        manifest: Manifest {
            format: FORMAT,
            saccade: env!("CARGO_PKG_VERSION").to_owned(),
            browser: browser_version(&program).unwrap_or_else(|| "unknown".to_owned()),
            url,
            settings,
            started_ms,
            seed,
            timezone: done.session.timezone(),
            seen: done.session.seen().into_iter().map(str::to_owned).collect(),
            removed: (recorder.cookies > 0)
                .then(|| ("cookies".to_owned(), recorder.cookies))
                .into_iter()
                .collect(),
            left_out: no_picture.into_iter().collect(),
            files: Vec::new(),
        },
        steps: done.steps,
        views: done.views,
        requests: recorder.exchanges,
        receipt: serde_json::from_str(&receipt.output).unwrap_or_default(),
        picture,
    };
    trace.clean(&[done.session.secrets(), &recorder.logins].concat())
}

/// Open the page and run the steps one by one, with the whole page after each.
fn play(
    url: &str,
    steps: &Value,
    secrets: &HashMap<String, String>,
    settings: Settings,
    options: BrowserOptions,
) -> Result<Finished> {
    let mut session = Session::start("trace", settings, options)?;
    let opened = session.handle(Command::Open {
        url: url.to_owned(),
        show: full(),
    });
    let opened = worked(opened)?;
    let mut views = vec![opened.output.replace(REMOVED, REDACTED)];
    let mut results = Vec::new();
    let empty = Vec::new();
    for (index, action) in steps.as_array().unwrap_or(&empty).iter().enumerate() {
        if let Some(Tape {
            mode: Mode::Replay(player),
            ..
        }) = session.tape()
        {
            player.step = index + 1;
        }
        let started = Instant::now();
        let reply = session.handle(Command::Run(Run {
            steps: json!([action]),
            secrets: secrets.clone(),
            json: true,
            ..Run::default()
        }));
        let duration_ms = u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX);
        let result: Value = serde_json::from_str(&reply.output).unwrap_or_default();
        let last = &result["steps"][0];
        let text = |value: &Value| value.as_str().map(str::to_owned);
        let passed = last["status"] == "passed";
        results.push(StepResult {
            step: index + 1,
            action: action.clone(),
            status: text(&last["status"]).unwrap_or_else(|| "not_attempted".to_owned()),
            error: text(&last["error"]["name"]).or(reply.error),
            message: text(&last["error"]["message"]).unwrap_or(reply.message),
            duration_ms,
        });
        // A removed secret is hidden in both, whether it was typed or only on the page.
        let view = session.handle(Command::Look { show: full() }).output;
        views.push(view.replace(REMOVED, REDACTED));
        if !passed {
            break;
        }
    }
    Ok(Finished {
        session,
        steps: results,
        views,
    })
}

fn full() -> Show {
    Show {
        full: true,
        ..Show::default()
    }
}

fn worked(reply: Reply) -> Result<Reply> {
    if reply.ok {
        return Ok(reply);
    }
    Err(Error::Remote {
        name: reply.error.unwrap_or_default(),
        message: reply.message,
    })
}

impl Trace {
    /// Replace every secret we can recognize, and drop logins. The result is safe to write.
    fn clean(mut self, typed: &[String]) -> Result<Self> {
        let mut secrets: BTreeSet<String> = typed.iter().cloned().collect();
        secrets.extend(in_address(&self.manifest.url));
        for request in &self.requests {
            secrets.extend(in_address(&request.url));
            secrets.extend(
                request
                    .header("location")
                    .map(in_address)
                    .unwrap_or_default(),
            );
            for data in [&request.sent, &request.body].into_iter().flatten() {
                if data.len() <= MAX_SEARCHED
                    && let Ok(text) = std::str::from_utf8(data)
                {
                    secrets.extend(in_text(text));
                }
            }
            if let Some(Ok(form)) = request.sent.as_deref().map(std::str::from_utf8) {
                secrets.extend(in_form(form));
            }
        }
        // Long secrets first, because a short one can be a part of a long one.
        let mut secrets: Vec<String> = secrets.into_iter().filter(|s| s != REMOVED).collect();
        secrets.sort_by_key(|secret| std::cmp::Reverse(secret.len()));
        if !secrets.is_empty() {
            let removed = &mut self.manifest.removed;
            removed.insert("secret values".to_owned(), secrets.len() as u64);
        }

        for request in &mut self.requests {
            request.url = clean_text(&clean_address(&request.url, REMOVED), &secrets);
            for data in [&mut request.sent, &mut request.body].into_iter().flatten() {
                hide_in_file(data, &secrets, REMOVED);
            }
            request.headers.retain(|(name, _)| {
                !DROPPED_HEADERS
                    .iter()
                    .any(|dropped| name.eq_ignore_ascii_case(dropped))
            });
            for (name, value) in &mut request.headers {
                if name.eq_ignore_ascii_case("location") {
                    // Keep the part after '#', which the page may need.
                    let (address, part) = value.split_once('#').unwrap_or((value.as_str(), ""));
                    let mark = if part.is_empty() { "" } else { "#" };
                    *value = format!("{}{mark}{part}", clean_address(address, REMOVED));
                }
                *value = clean_text(value, &secrets);
            }
            request.seal();
            request.body_sha256 = request.body.as_deref().map(sha256);
            if let Some(reason) = &request.left_out {
                let left_out = format!("{} ({reason})", request.describe());
                self.manifest.left_out.push(left_out);
            }
        }
        self.manifest.url = clean_text(&self.manifest.url, &secrets);
        for view in &mut self.views {
            *view = clean_text(view, &secrets).replace(REMOVED, REDACTED);
        }
        // Steps and the receipt are JSON, where a secret can be written in another way.
        self.steps = clean_json(&self.steps, &secrets)?;
        self.receipt = clean_json(&self.receipt, &secrets)?;
        Ok(self)
    }

    /// Write the trace to a new file that only its owner can read.
    ///
    /// # Errors
    ///
    /// Returns an error when the file exists already or cannot be written.
    pub fn save(&self, path: &Path) -> Result<()> {
        let problem = |error: std::io::Error| {
            Error::browser(
                "trace_not_saved",
                format!("could not write {}: {error}", path.display()),
            )
        };
        if path.exists() {
            return Err(problem(std::io::ErrorKind::AlreadyExists.into()));
        }
        let data = self.to_bytes()?;
        let folder = match path.parent() {
            Some(folder) if !folder.as_os_str().is_empty() => folder,
            _ => Path::new("."),
        };
        // A new temporary file is private to its owner, and an interrupted write leaves no trace.
        let mut file = tempfile::NamedTempFile::new_in(folder).map_err(problem)?;
        file.write_all(&data).map_err(problem)?;
        file.as_file().sync_all().map_err(problem)?;
        file.persist_noclobber(path)
            .map_err(|failed| problem(failed.error))?;
        Ok(())
    }

    fn to_bytes(&self) -> Result<Vec<u8>> {
        let mut files: Vec<(String, Vec<u8>)> = vec![
            ("steps.jsonl".to_owned(), to_lines(&self.steps)?),
            ("requests.jsonl".to_owned(), to_lines(&self.requests)?),
            (
                "receipt.json".to_owned(),
                serde_json::to_vec_pretty(&self.receipt)?,
            ),
        ];
        for (number, view) in self.views.iter().enumerate() {
            files.push((format!("views/{number:04}.txt"), view.clone().into_bytes()));
        }
        if let Some(picture) = &self.picture {
            files.push((PICTURE.to_owned(), picture.clone()));
        }
        let mut saved = HashSet::new();
        for request in &self.requests {
            if let (Some(name), Some(body)) = (&request.body_sha256, &request.body)
                && saved.insert(name)
            {
                files.push((format!("bodies/{name}"), body.clone()));
            }
        }
        let mut manifest = self.manifest.clone();
        manifest.files = files
            .iter()
            .map(|(name, data)| Entry {
                name: name.clone(),
                size: data.len() as u64,
                sha256: sha256(data),
            })
            .collect();
        files.insert(
            0,
            (
                "manifest.json".to_owned(),
                serde_json::to_vec_pretty(&manifest)?,
            ),
        );

        let broken = |error: zip::result::ZipError| {
            Error::browser(
                "trace_not_saved",
                format!("could not pack the trace: {error}"),
            )
        };
        let mut archive = ZipWriter::new(Cursor::new(Vec::new()));
        let options = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);
        for (name, data) in files {
            archive.start_file(name, options).map_err(broken)?;
            archive
                .write_all(&data)
                .map_err(|error| broken(error.into()))?;
        }
        Ok(archive.finish().map_err(broken)?.into_inner())
    }

    /// Read a trace and check everything in it.
    ///
    /// # Errors
    ///
    /// Returns `invalid_trace` for a damaged, oversized or harmful file.
    pub fn load(path: &Path) -> Result<Self> {
        let problem =
            |error: std::io::Error| invalid(format!("could not read {}: {error}", path.display()));
        let file = File::open(path).map_err(problem)?;
        let mut data = Vec::new();
        file.take(MAX_FILE + 1)
            .read_to_end(&mut data)
            .map_err(problem)?;
        if data.len() as u64 > MAX_FILE {
            return Err(invalid("the file is too large"));
        }
        Self::from_bytes(data)
    }

    fn from_bytes(data: Vec<u8>) -> Result<Self> {
        let damaged = |_| invalid("the file is damaged or not a trace");
        let mut archive = ZipArchive::new(Cursor::new(data)).map_err(damaged)?;
        if archive.len() > MAX_FILES {
            return Err(invalid("there are too many files in the trace"));
        }
        // Sizes written in a zip file can be wrong, so count what really comes out.
        let mut left = MAX_FILE;
        let mut files: HashMap<String, Vec<u8>> = HashMap::new();
        for index in 0..archive.len() {
            let file = archive.by_index(index).map_err(damaged)?;
            let name = file.name().map_err(damaged)?.into_owned();
            let mut content = Vec::new();
            file.take(left + 1)
                .read_to_end(&mut content)
                .map_err(|_| invalid("the file is damaged or not a trace"))?;
            left = left
                .checked_sub(content.len() as u64)
                .ok_or_else(|| invalid("the content of the trace is too large"))?;
            if files.insert(name, content).is_some() {
                return Err(invalid("a file is twice in the trace"));
            }
        }

        let manifest = files
            .remove("manifest.json")
            .ok_or_else(|| invalid("the trace has no manifest.json"))?;
        let version: Value =
            serde_json::from_slice(&manifest).map_err(|_| invalid("manifest.json is not JSON"))?;
        if version["format"] != FORMAT {
            let found = escape_text(&version["format"].to_string());
            return Err(invalid(format!(
                "the trace has format {found}, and this program reads format {FORMAT}"
            )));
        }
        let manifest: Manifest = serde_json::from_value(version)
            .map_err(|_| invalid("manifest.json has wrong fields"))?;
        if manifest.files.len() != files.len() {
            return Err(invalid(
                "the trace has files that its manifest does not list",
            ));
        }
        for entry in &manifest.files {
            let content = files.get(&entry.name);
            if content
                .is_none_or(|data| data.len() as u64 != entry.size || sha256(data) != entry.sha256)
            {
                let name = escape_text(&entry.name);
                return Err(invalid(format!("{name} is missing or damaged")));
            }
        }

        let mut text = |name: &str| {
            let data = files
                .remove(name)
                .ok_or_else(|| invalid(format!("the trace has no {name}")))?;
            String::from_utf8(data).map_err(|_| invalid(format!("{name} is not text")))
        };
        let steps: Vec<StepResult> = lines_of(&text("steps.jsonl")?, "steps.jsonl")?;
        let mut requests: Vec<Exchange> = lines_of(&text("requests.jsonl")?, "requests.jsonl")?;
        let receipt = serde_json::from_str(&text("receipt.json")?)
            .map_err(|_| invalid("receipt.json is not JSON"))?;
        let views = (0..=steps.len())
            .map(|number| text(&format!("views/{number:04}.txt")))
            .collect::<Result<Vec<_>>>()?;
        let mut total = 0;
        for request in &mut requests {
            if let Some(name) = &request.body_sha256 {
                let body = files
                    .get(&format!("bodies/{name}"))
                    .ok_or_else(|| invalid("the content of an answer is missing"))?;
                total += body.len();
                if body.len() > MAX_BODY || total > MAX_BODIES {
                    return Err(invalid("the answers in the trace are too large"));
                }
                request.body = Some(body.clone());
            }
            let status = request.status;
            if request.failed.is_none() && !(100..600).contains(&status) {
                return Err(invalid(format!(
                    "an answer has the impossible status {status}"
                )));
            }
        }
        let actions: Vec<&Value> = steps.iter().map(|step| &step.action).collect();
        if !actions.is_empty() {
            parse_steps(&json!(actions)).map_err(|_| invalid("the trace has an invalid step"))?;
        }
        let picture = files.remove(PICTURE);
        if picture
            .as_ref()
            .is_some_and(|picture| !picture.starts_with(b"\x89PNG\r\n"))
        {
            return Err(invalid(format!("{PICTURE} is not a PNG picture")));
        }
        Ok(Self {
            manifest,
            steps,
            views,
            requests,
            receipt,
            picture,
        })
    }

    /// Repeat the run without a network and compare it with the recording.
    ///
    /// # Errors
    ///
    /// Returns an error when the browser cannot be started.
    pub fn replay(&self, browser: &BrowserOptions) -> Result<Replay> {
        let first = self.replay_once(browser)?;
        if first.level == Level::Exact {
            return Ok(first);
        }
        // A second replay shows whether something still changes by itself.
        let second = self.replay_once(browser)?;
        let mut result = first;
        let stable = second.difference == result.difference
            && second.first_difference == result.first_difference;
        let causes = &mut result.possible_causes;
        if stable {
            causes.retain(|cause| cause != "time" && cause != "random");
        } else {
            causes.push("two replays were different from each other, so something on the page changes by itself".to_owned());
        }
        Ok(result)
    }

    /// Try other steps on the recorded pages, without a network. This helps to repair a step file.
    ///
    /// Only requests that were made during the recording have an answer.
    ///
    /// # Errors
    ///
    /// Returns `invalid_steps` for a wrong step file, and an error when the page cannot be opened.
    pub fn try_steps(&self, steps: &Value, browser: &BrowserOptions) -> Result<Trial> {
        let total = parse_steps(steps)?.len();
        let mut played = self.play_again(steps, browser, true)?;
        let missing = match played.session.tape().map(|tape| &tape.mode) {
            Some(Mode::Replay(player)) => player.missing.clone(),
            _ => BTreeSet::new(),
        };
        Ok(Trial {
            steps: played.steps,
            steps_total: total,
            missing: missing
                .iter()
                .map(|(step, request)| format!("{request} (step {step})"))
                .collect(),
        })
    }

    /// Run steps on the recorded answers.
    fn play_again(
        &self,
        steps: &Value,
        browser: &BrowserOptions,
        allow_risky: bool,
    ) -> Result<Finished> {
        // The names come from the trace, so no real environment variable is ever read.
        let secrets = names_of_secrets(steps)
            .into_iter()
            .map(|name| (name, REMOVED.to_owned()))
            .collect();
        let mut settings = Settings {
            // Nothing real can happen, and the recording shows what was allowed.
            limits: Limits::default(),
            ..self.manifest.settings.clone()
        };
        if allow_risky {
            settings.confirm.clear();
        }
        let options = BrowserOptions {
            tape: Some(Tape {
                clock: Clock {
                    seed: self.manifest.seed,
                    shift_ms: self.manifest.started_ms - now_ms(),
                    timezone: self.manifest.timezone.clone(),
                },
                mode: Mode::Replay(Player::new(self.requests.clone())),
            }),
            ..browser.clone()
        };
        play(&self.manifest.url, steps, &secrets, settings, options)
    }

    fn replay_once(&self, browser: &BrowserOptions) -> Result<Replay> {
        let steps: Vec<Value> = self.steps.iter().map(|step| step.action.clone()).collect();
        let mut played = match self.play_again(&json!(steps), browser, false) {
            Ok(played) => played,
            // The first page did not open, which is a difference and not a broken program.
            Err(error) if error.code() == "navigation_failed" => {
                return Ok(Replay {
                    level: Level::NotPossible,
                    steps_recorded: self.steps.len(),
                    steps_replayed: 0,
                    first_difference: Some(0),
                    difference: vec![format!("+ {error}")],
                    possible_causes: vec![
                        "the answer for the first page is missing in the trace".to_owned(),
                    ],
                    seen: self.manifest.seen.clone(),
                    missing: Vec::new(),
                    similar: Vec::new(),
                });
            }
            Err(error) => return Err(error),
        };
        let seen = played.session.seen();
        let (missing, similar) = match played.session.tape().map(|tape| &tape.mode) {
            Some(Mode::Replay(player)) => (player.missing.clone(), player.similar.clone()),
            _ => Default::default(),
        };
        Ok(self.compare(&played, &seen, &missing, similar))
    }

    fn compare(
        &self,
        played: &Finished,
        seen: &BTreeSet<&'static str>,
        missing: &BTreeSet<(usize, String)>,
        similar: BTreeSet<String>,
    ) -> Replay {
        let mut level = Level::Exact;
        let mut difference = None;
        if self.views[0] != played.views[0] {
            level = Level::SameOutcome;
            difference = Some((0, different_lines(&self.views[0], &played.views[0])));
        }
        for (index, old) in self.steps.iter().enumerate() {
            let end = |step: &StepResult| match &step.error {
                Some(error) => format!("step {}: {} ({error})", step.step, step.status),
                None => format!("step {}: {}", step.step, step.status),
            };
            let new = played.steps.get(index);
            if new.is_none_or(|new| end(new) != end(old)) {
                let mut lines = vec![format!("- {}", end(old))];
                if let Some(new) = new {
                    lines.push(format!("+ {}", end(new)));
                    lines.extend((!new.message.is_empty()).then(|| format!("  {}", new.message)));
                }
                level = Level::Different;
                difference = Some((index + 1, lines));
                break;
            }
            let (old, new) = (&self.views[index + 1], &played.views[index + 1]);
            if old != new && difference.is_none() {
                level = Level::SameOutcome;
                difference = Some((index + 1, different_lines(old, new)));
            }
        }

        let mut causes = Vec::new();
        if let Some((step, _)) = &difference {
            let needed = missing.iter().filter(|(at, _)| at <= step);
            causes.extend(
                needed.map(|(at, request)| format!("no saved answer for {request} (step {at})")),
            );
            causes.extend(seen.iter().map(|&what| what.to_owned()));
            if self.manifest.removed.contains_key("cookies") {
                causes
                    .push("cookies were removed, so the page may think you are signed out".into());
            }
        }
        let unfaithful = !causes.is_empty()
            && causes
                .iter()
                .any(|cause| cause != "time" && cause != "random");
        if level == Level::Different && unfaithful {
            level = Level::NotPossible;
        }
        let (first_difference, difference) = difference.unzip();
        Replay {
            level,
            steps_recorded: self.steps.len(),
            steps_replayed: played.steps.len(),
            first_difference,
            difference: difference.unwrap_or_default(),
            possible_causes: causes,
            seen: seen.iter().map(|&what| what.to_owned()).collect(),
            missing: missing.iter().map(|(_, request)| request.clone()).collect(),
            similar: similar.into_iter().collect(),
        }
    }

    /// Describe a trace for a person who wants to know what is in it.
    #[must_use]
    pub fn inspect(&self) -> String {
        let manifest = &self.manifest;
        let bytes: usize = self
            .requests
            .iter()
            .filter_map(|r| r.body.as_ref())
            .map(Vec::len)
            .sum();
        let mut text = format!(
            "trace format {}, made by Saccade {} with {}\npage: {}\nsteps: {}, requests: {} ({bytes} bytes of answers)\n",
            manifest.format,
            escape_text(&manifest.saccade),
            escape_text(&manifest.browser),
            escape_text(&manifest.url),
            self.steps.len(),
            self.requests.len(),
        );
        for step in &self.steps {
            let error = step
                .error
                .as_ref()
                .map(|name| format!(" ({})", escape_text(name)));
            let _ = writeln!(
                text,
                "  {}. {} {}{}",
                step.step,
                escape_text(&step.status),
                escape_text(&step.action.to_string()).replace("\\\"", "\""),
                error.unwrap_or_default()
            );
        }
        let mut sites: BTreeMap<String, usize> = BTreeMap::new();
        for request in &self.requests {
            *sites.entry(crate::policy::site(&request.url)).or_default() += 1;
        }
        for (site, count) in sites {
            let _ = writeln!(text, "  {count} requests to {}", escape_text(&site));
        }
        for (what, count) in &manifest.removed {
            let _ = writeln!(text, "removed: {count} {}", escape_text(what));
        }
        if let Some(picture) = &self.picture {
            let _ = writeln!(
                text,
                "picture of the failure: {PICTURE} ({} bytes)",
                picture.len()
            );
        }
        for left_out in &manifest.left_out {
            let _ = writeln!(text, "not saved: {}", escape_text(left_out));
        }
        if !manifest.seen.is_empty() {
            let seen = escape_text(&manifest.seen.join(", "));
            let _ = writeln!(text, "the page used: {seen}");
        }
        text.push_str(
            "Names, messages and account details are not recognized as private. Check the file before you share it.",
        );
        text
    }
}

impl Trial {
    /// Exit code for automated tests: 0 passed, 1 stopped, 3 stopped while data is missing.
    #[must_use]
    pub fn exit_code(&self) -> u8 {
        let stopped = self.steps.iter().any(|step| step.error.is_some());
        match (stopped, self.missing.is_empty()) {
            (false, _) => 0,
            (true, true) => 1,
            (true, false) => 3,
        }
    }

    /// Describe the result for a person.
    #[must_use]
    pub fn render_text(&self) -> String {
        let passed = self
            .steps
            .iter()
            .filter(|step| step.error.is_none())
            .count();
        let mut text = format!("passed {passed} of {} steps", self.steps_total);
        for step in &self.steps {
            if let Some(error) = &step.error {
                let _ = write!(
                    text,
                    "\nstopped at step {}: {error}: {}",
                    step.step, step.message
                );
            }
        }
        for request in &self.missing {
            let _ = write!(text, "\nno saved answer for {request}");
        }
        text
    }
}

impl Replay {
    /// Exit code for automated tests.
    #[must_use]
    pub fn exit_code(&self, strict: bool) -> u8 {
        match self.level {
            Level::Exact => 0,
            Level::SameOutcome => u8::from(strict),
            Level::Different => 1,
            Level::NotPossible => 3,
        }
    }

    /// Describe the result for a person.
    #[must_use]
    pub fn render_text(&self) -> String {
        let result = match self.level {
            Level::Exact => "exact: every step and view is the same",
            Level::SameOutcome => "same outcome: every step ended the same way, but a view differs",
            Level::Different => "different: a step ended in another way",
            Level::NotPossible => "not possible: data for the same result is missing",
        };
        let mut text = format!(
            "replayed {} of {} steps, network off\nresult: {result}\n",
            self.steps_replayed, self.steps_recorded
        );
        if let Some(step) = self.first_difference {
            let place = match step {
                0 => "after opening the page".to_owned(),
                step => format!("at step {step}"),
            };
            let _ = writeln!(text, "first difference {place} (- recorded, + now):");
            for line in &self.difference {
                let _ = writeln!(text, "  {line}");
            }
            for cause in &self.possible_causes {
                let _ = writeln!(text, "possible cause: {cause}");
            }
        } else {
            if !self.seen.is_empty() {
                let _ = writeln!(
                    text,
                    "used by the page, without effect: {}",
                    self.seen.join(", ")
                );
            }
            for request in &self.missing {
                let _ = writeln!(text, "no saved answer, without effect: {request}");
            }
        }
        for request in &self.similar {
            let _ = writeln!(text, "matched except for a time or random value: {request}");
        }
        text.trim_end().to_owned()
    }
}

fn different_lines(old: &str, new: &str) -> Vec<String> {
    let (before, after): (HashSet<&str>, HashSet<&str>) =
        (old.lines().collect(), new.lines().collect());
    let pick = |text: &str, other: &HashSet<&str>, mark: char| -> Vec<String> {
        text.lines()
            .filter(|line| !other.contains(line))
            .take(MAX_LINES)
            .map(|line| format!("{mark} {line}"))
            .collect()
    };
    let mut lines = pick(old, &after, '-');
    lines.extend(pick(new, &before, '+'));
    if lines.is_empty() {
        lines.push("~ the same lines in another order".to_owned());
    }
    lines
}

fn clean_text(text: &str, secrets: &[String]) -> String {
    let mut data = text.as_bytes().to_vec();
    hide_in_file(&mut data, secrets, REMOVED);
    String::from_utf8_lossy(&data).into_owned()
}

fn clean_json<T: Serialize + for<'a> Deserialize<'a>>(value: &T, secrets: &[String]) -> Result<T> {
    fn clean(value: &mut Value, secrets: &[String]) {
        match value {
            Value::String(text) => *text = clean_text(text, secrets),
            Value::Array(all) => all.iter_mut().for_each(|value| clean(value, secrets)),
            Value::Object(all) => all.values_mut().for_each(|value| clean(value, secrets)),
            _ => {}
        }
    }
    let mut value = serde_json::to_value(value)?;
    clean(&mut value, secrets);
    Ok(serde_json::from_value(value)?)
}

fn to_lines<T: Serialize>(values: &[T]) -> Result<Vec<u8>> {
    let mut text = Vec::new();
    for value in values {
        serde_json::to_writer(&mut text, value)?;
        text.push(b'\n');
    }
    Ok(text)
}

fn lines_of<T: for<'a> Deserialize<'a>>(text: &str, name: &str) -> Result<Vec<T>> {
    text.lines()
        .filter(|line| !line.is_empty())
        .map(|line| {
            serde_json::from_str(line).map_err(|_| invalid(format!("{name} has a wrong line")))
        })
        .collect()
}

/// Names of the environment variables in some steps.
#[must_use]
pub fn names_of_secrets(steps: &Value) -> Vec<String> {
    let mut found = Vec::new();
    let mut waiting = vec![steps];
    while let Some(value) = waiting.pop() {
        match value {
            Value::Array(all) => waiting.extend(all),
            Value::Object(fields) => {
                found.extend(
                    fields
                        .get("value_env")
                        .and_then(Value::as_str)
                        .map(str::to_owned),
                );
                waiting.extend(fields.values());
            }
            _ => {}
        }
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    fn small() -> Trace {
        let step = StepResult {
            step: 1,
            action: json!({"click": "button:Save"}),
            status: "passed".to_owned(),
            error: None,
            message: String::new(),
            duration_ms: 5,
        };
        let request = Exchange {
            method: "GET".to_owned(),
            url: "http://a.test/".to_owned(),
            kind: "Document".to_owned(),
            status: 200,
            body_sha256: Some(sha256(b"<p>Hi")),
            body: Some(b"<p>Hi".to_vec()),
            ..Exchange::default()
        };
        Trace {
            manifest: Manifest {
                format: FORMAT,
                saccade: "1".to_owned(),
                browser: "b".to_owned(),
                url: "http://a.test/".to_owned(),
                settings: Settings::default(),
                started_ms: 1,
                seed: 1,
                timezone: None,
                seen: Vec::new(),
                removed: BTreeMap::new(),
                left_out: Vec::new(),
                files: Vec::new(),
            },
            steps: vec![step],
            views: vec!["before".to_owned(), "after".to_owned()],
            requests: vec![request],
            picture: Some(b"\x89PNG\r\n\x1a\n".to_vec()),
            receipt: json!({"steps": 1}),
        }
    }

    type Files = Vec<(String, Vec<u8>)>;

    /// Unpack a trace, change its files and pack it again.
    fn changed(change: impl Fn(&mut Files)) -> Result<Trace> {
        let mut archive = ZipArchive::new(Cursor::new(small().to_bytes().unwrap())).unwrap();
        let mut files: Files = (0..archive.len())
            .map(|index| {
                let mut file = archive.by_index(index).unwrap();
                let mut data = Vec::new();
                file.read_to_end(&mut data).unwrap();
                (file.name().unwrap().into_owned(), data)
            })
            .collect();
        change(&mut files);
        let mut writer = ZipWriter::new(Cursor::new(Vec::new()));
        for (name, data) in files {
            writer
                .start_file(name, SimpleFileOptions::default())
                .unwrap();
            writer.write_all(&data).unwrap();
        }
        Trace::from_bytes(writer.finish().unwrap().into_inner())
    }

    #[test]
    fn a_trace_survives_saving() {
        let mut loaded = changed(|_| {}).unwrap();
        assert_eq!(loaded.manifest.files.len(), 7);
        loaded.manifest.files.clear();
        assert_eq!(loaded, small());
    }

    #[test]
    fn damaged_and_harmful_files_are_refused() {
        let refused = |change: fn(&mut Files), why: &str| {
            let error = changed(change).unwrap_err();
            assert_eq!(error.code(), "invalid_trace");
            assert!(error.to_string().contains(why), "{error}");
        };
        refused(
            |files| files.push(("../../evil".to_owned(), Vec::new())),
            "does not list",
        );
        refused(
            |files| files[1].1.push(b' '),
            "steps.jsonl is missing or damaged",
        );
        refused(|files| files.truncate(3), "does not list");
        refused(|files| files[0].1 = b"{".to_vec(), "not JSON");
        refused(
            |files| {
                let text = String::from_utf8(files[0].1.clone()).unwrap();
                files[0].1 = text.replace("\"format\": 1", "\"format\": 2").into();
            },
            "has format 2",
        );
        // 300 MB of zeros pack into a very small file.
        refused(|files| files[1].1 = vec![0; 300 * 1024 * 1024], "too large");

        let whole = small().to_bytes().unwrap();
        for length in (0..whole.len()).step_by(7) {
            assert!(Trace::from_bytes(whole[..length].to_vec()).is_err());
        }
        for place in (0..whole.len()).step_by(5) {
            let mut broken = whole.clone();
            broken[place] ^= 0x55;
            // Must not crash. A change in an unused field of the zip file may go unnoticed.
            if let Ok(mut trace) = Trace::from_bytes(broken) {
                trace.manifest.files.clear();
                assert_eq!(trace, small());
            }
        }
    }

    #[test]
    fn exit_codes_follow_the_level() {
        let mut replay = Replay {
            level: Level::Exact,
            steps_recorded: 0,
            steps_replayed: 0,
            first_difference: None,
            difference: Vec::new(),
            possible_causes: Vec::new(),
            seen: Vec::new(),
            missing: Vec::new(),
            similar: Vec::new(),
        };
        for (level, normal, strict) in [
            (Level::Exact, 0, 0),
            (Level::SameOutcome, 0, 1),
            (Level::Different, 1, 1),
            (Level::NotPossible, 3, 3),
        ] {
            replay.level = level;
            assert_eq!(replay.exit_code(false), normal);
            assert_eq!(replay.exit_code(true), strict);
        }
    }
}
