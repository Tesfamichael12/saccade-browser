//! A small Chrome DevTools Protocol client over Chrome's private pipe.
//!
//! The pipe is used instead of a debugging port so that no other program on the computer can take
//! control of the browser. Messages are JSON texts separated by a zero byte.

use std::collections::{BTreeSet, HashMap, HashSet, VecDeque};
use std::io::{BufRead, BufReader, PipeReader, PipeWriter, Read, Write};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError, sync_channel};
use std::thread;
use std::time::{Duration, Instant};

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use serde_json::{Value, json};

use crate::error::{Error, Result};
use crate::net::{DataRules, Ledger};
use crate::policy::{Sites, site};
use crate::tape::{Clock, Mode, Tape};

/// Largest message accepted from the browser. Protects memory from a hostile page.
const MAX_MESSAGE_BYTES: u64 = 256 * 1024 * 1024;
/// How often a wait checks whether the user asked to stop.
const INTERRUPT_CHECK: Duration = Duration::from_millis(100);
/// Events kept for a later wait. All others are dropped.
const WANTED_EVENTS: [&str; 1] = ["Page.lifecycleEvent"];
const MAX_EVENTS: usize = 10_000;

/// An event sent by the browser.
#[derive(Debug, Clone)]
pub(crate) struct Event {
    pub(crate) session: Option<String>,
    pub(crate) method: String,
    pub(crate) params: Value,
}

/// A page, embedded frame or worker that we can send commands to.
#[derive(Debug, Clone)]
pub(crate) struct Target {
    pub(crate) session: String,
    /// Session of the page or frame that contains this one.
    pub(crate) parent: Option<String>,
    pub(crate) kind: String,
    /// For a page this is also the identifier of its main frame.
    pub(crate) id: String,
    /// The page that opened this one.
    pub(crate) opener: Option<String>,
}

/// One open connection to a browser.
pub(crate) struct Connection {
    writer: PipeWriter,
    incoming: Receiver<Value>,
    interrupted: Arc<AtomicBool>,
    next_id: u64,
    events: VecDeque<Event>,
    crashed: HashSet<String>,
    /// Commands that must not fail, because a safety or data rule depends on them.
    required: HashSet<u64>,
    rule_failed: bool,
    /// Everything that is attached now, in the order it appeared.
    pub(crate) targets: Vec<Target>,
    /// Kinds of browser dialogs (alert, confirm, ...) that were closed automatically.
    pub(crate) closed_dialogs: Vec<String>,
    /// Answer "OK" instead of "Cancel" to the page's questions.
    pub(crate) accept_dialogs: bool,
    pub(crate) sites: Sites,
    pub(crate) data: DataRules,
    /// Sites a page tried to go to although they are not allowed.
    pub(crate) refused_sites: Vec<String>,
    pub(crate) ledger: Ledger,
    /// Saves or answers requests.
    pub(crate) tape: Option<Tape>,
    /// Give every page the same size, so that the same steps show the same things everywhere.
    pub(crate) fixed_size: bool,
    /// What the pages used that can be different in every run.
    pub(crate) seen: BTreeSet<&'static str>,
    /// Questions for the content of an answer: where it is saved, and the paused request.
    asked_bodies: HashMap<u64, (usize, Value)>,
}

impl Connection {
    pub(crate) fn new(
        reader: PipeReader,
        writer: PipeWriter,
        interrupted: Arc<AtomicBool>,
    ) -> Self {
        // Bounded, so a page that floods us with events slows down instead of filling memory.
        let (sender, incoming) = sync_channel(1_024);
        thread::spawn(move || {
            let mut reader = BufReader::with_capacity(1 << 16, reader);
            loop {
                let mut message = Vec::new();
                let read = (&mut reader)
                    .take(MAX_MESSAGE_BYTES)
                    .read_until(0, &mut message);
                // A missing zero byte means the browser closed or the message is too large.
                if read.is_err() || message.pop() != Some(0) {
                    return;
                }
                let Ok(value) = serde_json::from_slice(&message) else {
                    return;
                };
                if sender.send(value).is_err() {
                    return;
                }
            }
        });

        Self {
            writer,
            incoming,
            interrupted,
            next_id: 0,
            events: VecDeque::new(),
            crashed: HashSet::new(),
            required: HashSet::new(),
            rule_failed: false,
            targets: Vec::new(),
            closed_dialogs: Vec::new(),
            accept_dialogs: false,
            sites: Sites::default(),
            data: DataRules::default(),
            refused_sites: Vec::new(),
            ledger: Ledger::default(),
            tape: None,
            fixed_size: false,
            seen: BTreeSet::new(),
            asked_bodies: HashMap::new(),
        }
    }

    /// Send a command and wait for its result.
    pub(crate) fn call(
        &mut self,
        session: Option<&str>,
        method: &str,
        params: Value,
        deadline: Instant,
    ) -> Result<Value> {
        let id = self.send(session, method, params)?;
        loop {
            self.check(session)?;
            let Some(mut message) = self.receive(deadline)? else {
                return Err(Error::browser(
                    "browser_timeout",
                    format!("the browser did not answer {method} in time"),
                ));
            };
            if message["id"].as_u64() != Some(id) {
                self.handle(message)?;
            } else if let Some(problem) = message.get("error") {
                let text = problem["message"].as_str().unwrap_or("unknown problem");
                return Err(Error::browser(
                    "browser_refused",
                    format!("{method}: {text}"),
                ));
            } else {
                return Ok(message["result"].take());
            }
        }
    }

    /// Wait for the first event accepted by `wanted`. Returns `None` when time runs out.
    pub(crate) fn wait_event(
        &mut self,
        session: Option<&str>,
        deadline: Instant,
        wanted: impl Fn(&Event) -> bool,
    ) -> Result<Option<Event>> {
        loop {
            if let Some(position) = self.events.iter().position(&wanted) {
                return Ok(self.events.remove(position));
            }
            self.check(session)?;
            match self.receive(deadline)? {
                Some(message) => self.handle(message)?,
                None => return Ok(None),
            }
        }
    }

    /// Handle everything the browser has sent, without waiting for more.
    pub(crate) fn pump(&mut self) -> Result<()> {
        while let Some(message) = self.receive(Instant::now())? {
            self.handle(message)?;
        }
        Ok(())
    }

    /// Handle what the browser sends during a short time.
    pub(crate) fn pump_for(&mut self, time: Duration) -> Result<()> {
        let deadline = Instant::now() + time;
        while let Some(message) = self.receive(deadline)? {
            self.handle(message)?;
        }
        Ok(())
    }

    fn check(&self, session: Option<&str>) -> Result<()> {
        if self.rule_failed {
            return Err(Error::browser(
                "browser_refused",
                "the browser did not accept the site and data rules, so it is not safe to continue",
            ));
        }
        let Some(session) = session else {
            return Ok(());
        };
        if self.crashed.contains(session) {
            return Err(Error::browser("page_crashed", "the page crashed"));
        }
        if !self.targets.iter().any(|target| target.session == session) {
            return Err(Error::browser(
                "page_closed",
                "the page or frame was closed",
            ));
        }
        Ok(())
    }

    pub(crate) fn has_crashed(&self, session: &str) -> bool {
        self.crashed.contains(session)
    }

    /// Prepare a new page, frame or worker. It is paused, so nothing loads before the rules apply.
    fn attach(&mut self, parent: Option<String>, event: &Value) -> Result<()> {
        let text = |value: &Value| value.as_str().map(str::to_owned);
        let info = &event["targetInfo"];
        let Some(session) = text(&event["sessionId"]) else {
            return Ok(());
        };
        let kind = text(&info["type"]).unwrap_or_default();
        let shows_page = kind == "page" || kind == "iframe";
        let fixed_size = self.fixed_size && kind == "page";
        self.targets.push(Target {
            session: session.clone(),
            parent,
            kind,
            id: text(&info["targetId"]).unwrap_or_default(),
            opener: text(&info["openerId"]),
        });

        let session = Some(session.as_str());
        if fixed_size {
            // Without this, a warning bar of the browser makes the page smaller.
            let size =
                json!({"width": 1280, "height": 720, "deviceScaleFactor": 1, "mobile": false});
            self.send(session, "Emulation.setDeviceMetricsOverride", size)?;
        }
        if shows_page {
            for method in [
                "Inspector.enable",
                "Page.enable",
                "DOM.enable",
                "Accessibility.enable",
            ] {
                self.send(session, method, json!({}))?;
            }
            let on = json!({"enabled": true});
            self.send(session, "Page.setLifecycleEventsEnabled", on)?;
            // Work done by a service worker would escape counting and blocking.
            let bypass = json!({"bypass": true});
            self.send(session, "Network.setBypassServiceWorker", bypass)?;
            let prepare = self.tape.as_ref().map(|tape| tape.clock.commands());
            for (method, params) in prepare.into_iter().flatten() {
                self.send(session, method, params)?;
            }
            if let Some(patterns) = self.patterns() {
                let id = self.send(session, "Fetch.enable", json!({"patterns": patterns}))?;
                self.required.insert(id);
            }
            self.send(
                session,
                "Target.setAutoAttach",
                json!({"autoAttach": true, "waitForDebuggerOnStart": true, "flatten": true}),
            )?;
        }
        if !shows_page && self.tape.is_some() {
            // Workers ask for files themselves. Where that is not supported, replay has no network.
            let patterns = self.patterns();
            self.send(session, "Fetch.enable", json!({"patterns": patterns}))?;
        }
        self.send(session, "Network.enable", json!({}))?;
        self.send(session, "Runtime.runIfWaitingForDebugger", json!({}))?;
        Ok(())
    }

    /// Requests that the browser must ask us about, or `None` when there are no rules.
    fn patterns(&self) -> Option<Vec<Value>> {
        let everything = json!({"urlPattern": "*"});
        match self.tape.as_ref().map(|tape| &tape.mode) {
            Some(Mode::Replay(_)) => return Some(vec![everything]),
            Some(Mode::Record(_)) => {
                let answers = json!({"urlPattern": "*", "requestStage": "Response"});
                return Some(vec![everything, answers]);
            }
            None => {}
        }
        let Some(mut kinds) = self.data.asked_types() else {
            return Some(vec![json!({"urlPattern": "*"})]);
        };
        if !self.sites.0.is_empty() {
            kinds.push("Document");
        }
        let pattern = |kind| json!({"urlPattern": "*", "resourceType": kind});
        (!kinds.is_empty()).then(|| kinds.into_iter().map(pattern).collect())
    }

    /// Answer the browser's question whether a request may go out.
    fn decide(&mut self, session: Option<&str>, event: &Value) -> Result<()> {
        let answered =
            !event["responseStatusCode"].is_null() || !event["responseErrorReason"].is_null();
        if answered {
            return self.save(session, event);
        }
        let url = event["request"]["url"].as_str().unwrap_or_default();
        let kind = event["resourceType"].as_str().unwrap_or_default();
        let main_frame = self
            .targets
            .iter()
            .any(|target| target.kind == "page" && event["frameId"] == target.id.as_str());

        let reason = if kind == "Document" && main_frame && !self.sites.allow(url) {
            self.refused_sites.push(site(url));
            // Cancels the step to the other site and keeps the current page.
            Some("Aborted")
        } else if self.data.block(kind, url) {
            if let Some(id) = event["networkId"].as_str() {
                self.ledger.block(id, kind, url);
            }
            Some("BlockedByClient")
        } else {
            None
        };
        let request = &event["requestId"];
        if let (
            None,
            true,
            Some(Tape {
                mode: Mode::Replay(player),
                ..
            }),
        ) = (reason, url.starts_with("http"), &mut self.tape)
        {
            let answer = player.answer(event);
            let (method, params) = match answer {
                Some(answer) if answer.failed.is_none() => {
                    let headers = answer.headers.iter();
                    let headers: Vec<Value> = headers
                        .map(|(name, value)| json!({"name": name, "value": value}))
                        .collect();
                    let body = answer.body.as_deref().unwrap_or_default();
                    let params = json!({
                        "requestId": request,
                        "responseCode": answer.status,
                        "responseHeaders": headers,
                        "body": STANDARD.encode(body),
                    });
                    ("Fetch.fulfillRequest", params)
                }
                answer => {
                    let failed = answer.and_then(|answer| answer.failed.as_deref());
                    let why = failed.unwrap_or("InternetDisconnected");
                    let params = json!({"requestId": request, "errorReason": why});
                    ("Fetch.failRequest", params)
                }
            };
            self.send(session, method, params)?;
            return Ok(());
        }
        match reason {
            Some(reason) => self.send(
                session,
                "Fetch.failRequest",
                json!({"requestId": request, "errorReason": reason}),
            )?,
            None => self.send(
                session,
                "Fetch.continueRequest",
                json!({"requestId": request}),
            )?,
        };
        Ok(())
    }

    /// Save an answer before the page gets it.
    fn save(&mut self, session: Option<&str>, event: &Value) -> Result<()> {
        let request = json!({"requestId": event["requestId"]});
        let wanted = match &mut self.tape {
            Some(Tape {
                mode: Mode::Record(recorder),
                ..
            }) => recorder.save(event),
            _ => None,
        };
        if let Some(index) = wanted {
            let id = self.send(session, "Fetch.getResponseBody", request.clone())?;
            self.asked_bodies.insert(id, (index, request));
        } else {
            self.send(session, "Fetch.continueRequest", request)?;
        }
        Ok(())
    }

    fn send(&mut self, session: Option<&str>, method: &str, params: Value) -> Result<u64> {
        self.next_id += 1;
        let mut message = json!({"id": self.next_id, "method": method, "params": params});
        if let Some(session) = session {
            message["sessionId"] = session.into();
        }
        let mut bytes = serde_json::to_vec(&message)?;
        bytes.push(0);
        self.writer.write_all(&bytes).map_err(|_| closed())?;
        Ok(self.next_id)
    }

    fn receive(&mut self, deadline: Instant) -> Result<Option<Value>> {
        loop {
            if self.interrupted.load(Ordering::Relaxed) {
                return Err(Error::browser("interrupted", "stopped by the user"));
            }
            let left = deadline.saturating_duration_since(Instant::now());
            match self.incoming.recv_timeout(left.min(INTERRUPT_CHECK)) {
                Ok(message) => return Ok(Some(message)),
                Err(RecvTimeoutError::Disconnected) => return Err(closed()),
                Err(RecvTimeoutError::Timeout) if left <= INTERRUPT_CHECK => return Ok(None),
                Err(RecvTimeoutError::Timeout) => {}
            }
        }
    }

    fn handle(&mut self, mut message: Value) -> Result<()> {
        let Some(method) = message["method"].as_str().map(str::to_owned) else {
            // An answer to a command nobody is waiting for. Only failed rules matter.
            let id = message["id"].as_u64().unwrap_or_default();
            if let Some((index, request)) = self.asked_bodies.remove(&id) {
                let answer = &message["result"];
                let body = answer["body"].as_str().and_then(|body| {
                    if answer["base64Encoded"] == true {
                        STANDARD.decode(body).ok()
                    } else {
                        Some(body.as_bytes().to_vec())
                    }
                });
                if let Some(Tape {
                    mode: Mode::Record(recorder),
                    ..
                }) = &mut self.tape
                {
                    recorder.add_body(index, body);
                }
                let session = message["sessionId"].as_str().map(str::to_owned);
                self.send(session.as_deref(), "Fetch.continueRequest", request)?;
                return Ok(());
            }
            if self.required.remove(&id) && message.get("error").is_some() {
                let session = message["sessionId"].as_str();
                let gone = !self
                    .targets
                    .iter()
                    .any(|target| Some(target.session.as_str()) == session);
                self.rule_failed |= !gone;
            }
            return Ok(());
        };
        let session = message["sessionId"].as_str().map(str::to_owned);

        match method.as_str() {
            // A page cannot run while its dialog is open, so every later command would hang.
            "Page.javascriptDialogOpening" => {
                let kind = message["params"]["type"].as_str().unwrap_or("unknown");
                let accept = kind == "beforeunload" || self.accept_dialogs;
                self.closed_dialogs.push(kind.to_owned());
                self.send(
                    session.as_deref(),
                    "Page.handleJavaScriptDialog",
                    json!({"accept": accept}),
                )?;
            }
            "Inspector.targetCrashed" => self.crashed.extend(session),
            "Target.attachedToTarget" => self.attach(session, &message["params"])?,
            "Target.detachedFromTarget" => {
                let gone = message["params"]["sessionId"].as_str();
                self.targets
                    .retain(|target| Some(target.session.as_str()) != gone);
            }
            "Fetch.requestPaused" => self.decide(session.as_deref(), &message["params"])?,
            "Runtime.bindingCalled" => self.seen.extend(Clock::seen(&message["params"])),
            method if method.starts_with("Network.") => {
                let live = method == "Network.webSocketCreated"
                    || message["params"]["type"] == "EventSource";
                self.seen.extend(live.then_some("live-network"));
                if let (
                    true,
                    Some(Tape {
                        mode: Mode::Record(recorder),
                        ..
                    }),
                ) = (method.ends_with("ExtraInfo"), &mut self.tape)
                {
                    recorder.note_logins(&message["params"]["headers"]);
                }
                self.ledger.record(method, &message["params"]);
            }
            method if WANTED_EVENTS.contains(&method) => {
                if self.events.len() == MAX_EVENTS {
                    self.events.pop_front();
                }
                self.events.push_back(Event {
                    session,
                    method: method.to_owned(),
                    params: message["params"].take(),
                });
            }
            _ => {}
        }
        Ok(())
    }
}

fn closed() -> Error {
    Error::browser("browser_crashed", "the browser closed unexpectedly")
}
