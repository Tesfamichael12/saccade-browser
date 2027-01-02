//! Saving the answers that a page receives, and giving the same answers again without a network.

use std::collections::{BTreeSet, HashMap, HashSet};

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

use crate::secrets::clean_address;

/// Typed in place of a removed secret, so that requests and pages stay consistent.
pub(crate) const REMOVED: &str = "saccade-removed-secret";
/// Largest saved answer.
pub(crate) const MAX_BODY: usize = 10 * 1024 * 1024;
/// Largest sum of all saved answers.
pub(crate) const MAX_BODIES: usize = 100 * 1024 * 1024;
const MAX_EXCHANGES: usize = 10_000;
/// The name under which our script reports. It is gone before the page can see it.
const TELL: &str = "__saccade_seen";

/// What to do with requests.
#[derive(Debug, Clone)]
pub struct Tape {
    /// Makes time and random values repeatable.
    pub clock: Clock,
    /// Save or answer.
    pub mode: Mode,
}

/// Whether requests are saved or answered.
#[derive(Debug, Clone)]
pub enum Mode {
    /// Save every answer.
    Record(Recorder),
    /// Give saved answers. Nothing reaches the network.
    Replay(Player),
}

/// Values that would otherwise be different in every run.
#[derive(Debug, Clone, Default)]
pub struct Clock {
    /// Start of the page's random numbers.
    pub seed: u32,
    /// Milliseconds added to the real time.
    pub shift_ms: i64,
    /// Time zone such as `Africa/Addis_Ababa`.
    pub timezone: Option<String>,
}

impl Clock {
    /// Commands that prepare a page before its first script runs.
    pub(crate) fn commands(&self) -> Vec<(&'static str, Value)> {
        let mut commands = vec![
            // Without this, the browser does not tell us about reports.
            ("Runtime.enable", json!({})),
            ("Runtime.addBinding", json!({"name": TELL})),
            (
                "Page.addScriptToEvaluateOnNewDocument",
                json!({"source": self.script()}),
            ),
        ];
        if let Some(zone) = &self.timezone {
            commands.push(("Emulation.setTimezoneOverride", json!({"timezoneId": zone})));
        }
        commands
    }

    fn script(&self) -> String {
        format!(
            "(() => {{
  const report = globalThis.{TELL}, told = new Set(), shift = {shift};
  delete globalThis.{TELL};
  const seen = what => {{ if (report && !told.has(what)) {{ told.add(what); report(what); }} }};
  const Real = Date, real = Date.now;
  const now = () => {{ seen('time'); return real() + shift; }};
  const Shifted = new Proxy(Real, {{
    construct: (_, given, target) =>
      Reflect.construct(Real, given.length ? given : [now()], target === Shifted ? Real : target),
    apply: () => new Real(now()).toString(),
  }});
  Real.now = now;
  Real.prototype.constructor = Shifted;
  globalThis.Date = Shifted;
  let state = {seed};
  Math.random = () => {{
    seen('random');
    state = (state + 0x6D2B79F5) | 0;
    let t = Math.imul(state ^ (state >>> 15), 1 | state);
    t = (t + Math.imul(t ^ (t >>> 7), 61 | t)) ^ t;
    return ((t ^ (t >>> 14)) >>> 0) / 4294967296;
  }};
  const watch = (owner, name, what) => {{
    const old = owner && owner[name];
    if (old) owner[name] = function (...given) {{ seen(what); return old.apply(this, given); }};
  }};
  watch(globalThis.Crypto?.prototype, 'getRandomValues', 'random');
  watch(globalThis.Crypto?.prototype, 'randomUUID', 'random');
  watch(globalThis.ServiceWorkerContainer?.prototype, 'register', 'service-worker');
}})()",
            shift = self.shift_ms,
            seed = self.seed,
        )
    }

    /// What a page used, when this event is a report of our script.
    pub(crate) fn seen(event: &Value) -> Option<&'static str> {
        if event["name"] != TELL {
            return None;
        }
        ["time", "random", "service-worker"]
            .into_iter()
            .find(|what| event["payload"] == *what)
    }
}

/// One request with its answer.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Exchange {
    /// Method such as `GET`.
    pub method: String,
    /// Address. In a file it has no secrets and its parameters are in a fixed order.
    pub url: String,
    /// What the page used it for, such as `Script`.
    pub kind: String,
    /// The requested part of the file.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub range: Option<String>,
    /// Checksum of what the page sent. The content itself is never saved.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sent_sha256: Option<String>,
    /// Status such as 200. Zero when the request failed.
    #[serde(default)]
    pub status: u16,
    /// Names and values of the answer's headers.
    #[serde(default)]
    pub headers: Vec<(String, String)>,
    /// Checksum of the content, which is saved under this name.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub body_sha256: Option<String>,
    /// Why the request failed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub failed: Option<String>,
    /// Why the content was not saved.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub left_out: Option<String>,
    /// What the page sent, only while recording.
    #[serde(skip)]
    pub sent: Option<Vec<u8>>,
    /// Content, in memory.
    #[serde(skip)]
    pub body: Option<Vec<u8>>,
}

impl Exchange {
    /// The request of a browser event, without an answer.
    fn request(event: &Value) -> Self {
        let text = |value: &Value| value.as_str().unwrap_or_default().to_owned();
        let request = &event["request"];
        Self {
            method: text(&request["method"]),
            url: text(&request["url"]),
            kind: text(&event["resourceType"]),
            range: request["headers"]["Range"].as_str().map(str::to_owned),
            sent: request["postData"]
                .as_str()
                .map(|sent| sent.as_bytes().to_vec()),
            ..Self::default()
        }
    }

    pub(crate) fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(known, _)| known.eq_ignore_ascii_case(name))
            .map(|(_, value)| value.as_str())
    }

    /// Equal for requests that get the same answer.
    fn key(&self, url: &str) -> String {
        let part = self.range.as_deref().unwrap_or_default();
        let sent = self.sent_sha256.as_deref().unwrap_or_default();
        format!("{} {url} {part} {sent}", self.method)
    }

    /// Calculate the checksum of what was sent. Secrets must be replaced before.
    pub(crate) fn seal(&mut self) {
        self.sent_sha256 = self.sent.take().map(|sent| sha256(&without_boundary(sent)));
    }

    /// Short description without any parameters.
    pub(crate) fn describe(&self) -> String {
        let place = self.url.split('?').next().unwrap_or_default();
        format!("{} {place}", self.method)
    }
}

pub(crate) fn sha256(data: &[u8]) -> String {
    Sha256::digest(data)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

/// The browser invents a new separator for every form with files.
fn without_boundary(mut sent: Vec<u8>) -> Vec<u8> {
    const START: &[u8] = b"----WebKitFormBoundary";
    let mut index = 0;
    while index + START.len() + 16 <= sent.len() {
        if sent[index..].starts_with(START) {
            index += START.len();
            sent[index..index + 16].fill(b'-');
        }
        index += 1;
    }
    sent
}

/// Saves answers while a page runs.
#[derive(Debug, Clone, Default)]
pub struct Recorder {
    /// Everything so far, in the order of the answers.
    pub exchanges: Vec<Exchange>,
    /// Logins that were sent or received. They are removed wherever they appear.
    pub logins: Vec<String>,
    /// Number of cookies that were received.
    pub cookies: u64,
    bytes: usize,
}

impl Recorder {
    /// Note the login in the headers of a request, or the cookies of an answer.
    pub(crate) fn note_logins(&mut self, headers: &Value) {
        for (name, value) in headers.as_object().into_iter().flatten() {
            let Some(value) = value.as_str() else {
                continue;
            };
            let name = name.to_ascii_lowercase();
            match name.as_str() {
                "set-cookie" => {
                    for cookie in value.lines() {
                        self.cookies += 1;
                        self.add_cookie(cookie.split(';').next().unwrap_or_default());
                    }
                }
                "cookie" => value.split(';').for_each(|cookie| self.add_cookie(cookie)),
                "authorization" => {
                    let login = value.split_once(' ').map_or(value, |(_, login)| login);
                    self.logins.push(login.to_owned());
                    if let Ok(pair) = STANDARD.decode(login)
                        && let Ok(pair) = String::from_utf8(pair)
                        && let Some((_, password)) = pair.split_once(':')
                    {
                        self.logins.push(password.to_owned());
                    }
                }
                _ => {}
            }
        }
    }

    /// Cookies also hold ordinary words such as a language. Removing those would break pages.
    fn add_cookie(&mut self, cookie: &str) {
        let value = cookie.split_once('=').map(|(_, value)| value.trim());
        if let Some(value) = value
            && value.len() >= 12
            && value.bytes().any(|byte| byte.is_ascii_digit())
        {
            self.logins.push(value.to_owned());
        }
    }

    /// Save an answer. Returns its position when the browser should send us the content too.
    pub(crate) fn save(&mut self, event: &Value) -> Option<usize> {
        if self.exchanges.len() >= MAX_EXCHANGES {
            return None;
        }
        let mut exchange = Exchange::request(event);
        exchange.status = event["responseStatusCode"]
            .as_u64()
            .and_then(|status| u16::try_from(status).ok())
            .unwrap_or_default();
        exchange.failed = event["responseErrorReason"].as_str().map(str::to_owned);
        exchange.headers = event["responseHeaders"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|header| {
                Some((
                    header["name"].as_str()?.to_owned(),
                    header["value"].as_str()?.to_owned(),
                ))
            })
            .collect();

        let size = exchange
            .header("content-length")
            .and_then(|size| size.parse::<usize>().ok())
            .unwrap_or_default();
        let live = exchange
            .header("content-type")
            .is_some_and(|kind| kind.starts_with("text/event-stream"));
        let moved = (300..400).contains(&exchange.status) && exchange.header("location").is_some();
        let empty = moved || matches!(exchange.status, 0 | 204 | 205 | 304);
        // Waiting for the end of a live stream would stop the page.
        exchange.left_out = if live {
            Some("live stream".to_owned())
        } else if size > MAX_BODY || self.bytes + size > MAX_BODIES {
            Some("too large".to_owned())
        } else if !empty && exchange.method != "HEAD" {
            Some("still loading at the end".to_owned())
        } else {
            None
        };
        let wanted = !live && exchange.left_out.as_deref() == Some("still loading at the end");
        self.exchanges.push(exchange);
        wanted.then(|| self.exchanges.len() - 1)
    }

    /// Add the content of a saved answer.
    pub(crate) fn add_body(&mut self, index: usize, body: Option<Vec<u8>>) {
        let Some(exchange) = self.exchanges.get_mut(index) else {
            return;
        };
        exchange.left_out = match &body {
            None => Some("could not be read".to_owned()),
            Some(body) if body.len() > MAX_BODY || self.bytes + body.len() > MAX_BODIES => {
                Some("too large".to_owned())
            }
            Some(body) => {
                self.bytes += body.len();
                None
            }
        };
        if exchange.left_out.is_none() {
            exchange.body = body;
        }
    }
}

/// Answers requests from saved answers.
#[derive(Debug, Clone, Default)]
pub struct Player {
    answers: Vec<Exchange>,
    used: HashSet<usize>,
    exact: HashMap<String, Queue>,
    close: HashMap<String, Queue>,
    /// The step that runs now. Zero is opening the page.
    pub step: usize,
    /// Requests without a saved answer, with the step that made them.
    pub missing: BTreeSet<(usize, String)>,
    /// Requests that matched except for a time or a random value.
    pub similar: BTreeSet<String>,
}

#[derive(Debug, Clone, Default)]
struct Queue {
    answers: Vec<usize>,
}

impl Player {
    /// Prepare the answers of a recording.
    #[must_use]
    pub fn new(answers: Vec<Exchange>) -> Self {
        let mut player = Self::default();
        for (index, answer) in answers.iter().enumerate() {
            for (map, key) in [
                (&mut player.exact, answer.key(&answer.url)),
                (
                    &mut player.close,
                    answer.key(&without_changing(&answer.url)),
                ),
            ] {
                map.entry(key).or_default().answers.push(index);
            }
        }
        player.answers = answers;
        player
    }

    /// The next unused answer. Only a download may get its last answer again: anything else may have
    /// bought something, and must never seem to happen twice.
    fn take(&self, map: &HashMap<String, Queue>, request: &Exchange, url: &str) -> Option<usize> {
        let answers = &map.get(&request.key(url))?.answers;
        let next = answers.iter().find(|index| !self.used.contains(index));
        let last = answers.last().filter(|_| request.method == "GET");
        next.or(last).copied()
    }

    /// The saved answer for a request. Equal requests get their answers in the recorded order, and
    /// a repeated download gets the last one again.
    pub(crate) fn answer(&mut self, event: &Value) -> Option<&Exchange> {
        let mut request = Exchange::request(event);
        request.url = clean_address(&request.url, REMOVED);
        request.seal();
        let similar = without_changing(&request.url);
        let mut found = self.take(&self.exact, &request, &request.url);
        if found.is_none() {
            found = self.take(&self.close, &request, &similar);
            if found.is_some() {
                self.similar.insert(request.describe());
            }
        }
        self.used.extend(found);
        let found = found
            .map(|index| &self.answers[index])
            .filter(|answer| answer.left_out.is_none());
        if found.is_none() {
            self.missing.insert((self.step, request.describe()));
        }
        found
    }
}

/// An address without parameters that only prevent caching or hold the current time.
fn without_changing(url: &str) -> String {
    let Some((place, query)) = url.split_once('?') else {
        return url.to_owned();
    };
    let changing = |part: &&str| {
        let (name, value) = part.split_once('=').unwrap_or((part, ""));
        let name = name.to_ascii_lowercase();
        let time = matches!(value.len(), 10 | 13)
            && value.starts_with('1')
            && value.bytes().all(|byte| byte.is_ascii_digit());
        time || matches!(
            name.as_str(),
            "_" | "t"
                | "ts"
                | "time"
                | "timestamp"
                | "cb"
                | "cachebust"
                | "nocache"
                | "rand"
                | "random"
        )
    };
    let kept: Vec<&str> = query.split('&').filter(|part| !changing(part)).collect();
    format!("{place}?{}", kept.join("&"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn asked(method: &str, url: &str, sent: Option<&str>) -> Value {
        json!({"request": {"method": method, "url": url, "postData": sent, "headers": {}}})
    }

    fn saved(method: &str, url: &str, sent: Option<&str>, body: &str) -> Exchange {
        let mut exchange = Exchange::request(&asked(method, url, sent));
        exchange.url = clean_address(url, REMOVED);
        exchange.seal();
        exchange.body = Some(body.into());
        exchange
    }

    #[test]
    fn answers_come_in_the_recorded_order() {
        let mut player = Player::new(vec![
            saved("GET", "http://a.test/n?b=2&a=1", None, "one"),
            saved("GET", "http://a.test/n?a=1&b=2", None, "two"),
            saved("POST", "http://a.test/n", Some("x=1"), "posted"),
            saved("GET", "http://a.test/c?_=1700000000000", None, "cached"),
        ]);
        let mut ask = |method: &str, url: &str, sent: Option<&str>| {
            let answer = player.answer(&asked(method, url, sent));
            answer.map(|answer| String::from_utf8(answer.body.clone().unwrap()).unwrap())
        };
        let list = "http://a.test/n?a=1&b=2#top";
        assert_eq!(ask("GET", list, None).as_deref(), Some("one"));
        assert_eq!(ask("GET", list, None).as_deref(), Some("two"));
        assert_eq!(ask("GET", list, None).as_deref(), Some("two"));
        let form = "http://a.test/n";
        assert_eq!(ask("POST", form, Some("x=2")), None);
        assert_eq!(ask("POST", form, Some("x=1")).as_deref(), Some("posted"));
        // Something may have been bought. Never pretend that it happened twice.
        assert_eq!(ask("POST", form, Some("x=1")), None);
        let changing = "http://a.test/c?_=1800000000000";
        assert_eq!(ask("GET", changing, None).as_deref(), Some("cached"));
        assert_eq!(ask("GET", "http://a.test/n?a=1", None), None);
        assert_eq!(player.similar.len(), 1);
        assert_eq!(player.missing.len(), 2);
    }

    #[test]
    fn separators_of_forms_do_not_matter() {
        let form = |mark: &str| {
            format!("------WebKitFormBoundary{mark}\r\nx\r\n------WebKitFormBoundary{mark}--")
        };
        let first = without_boundary(form("abcdefghijklmnop").into_bytes());
        assert_eq!(
            first,
            without_boundary(form("ABCDEFGHIJKLMNOP").into_bytes())
        );
        assert_ne!(first, without_boundary(b"other".to_vec()));
    }

    #[test]
    fn live_and_large_answers_are_left_out() {
        let mut recorder = Recorder::default();
        let mut event = asked("GET", "http://a.test/", None);
        event["responseStatusCode"] = 200.into();
        event["responseHeaders"] = json!([{"name": "Content-Type", "value": "text/event-stream"}]);
        assert_eq!(recorder.save(&event), None);
        event["responseHeaders"] = json!([{"name": "content-length", "value": "99999999"}]);
        assert_eq!(recorder.save(&event), None);
        event["responseHeaders"] = json!([]);
        assert_eq!(recorder.save(&event), Some(2));
        recorder.add_body(2, Some(b"ok".to_vec()));
        let reasons: Vec<_> = recorder
            .exchanges
            .iter()
            .map(|e| e.left_out.as_deref())
            .collect();
        assert_eq!(reasons, [Some("live stream"), Some("too large"), None]);
    }
}
