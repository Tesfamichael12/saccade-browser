//! Counting the data a session uses, and deciding what not to download.
//!
//! [`Ledger`] only reads browser events, so the same code measures every data mode and can be
//! tested with saved events.

use std::collections::{BTreeMap, HashMap};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::policy::{Sites, site};

/// How much of a page is downloaded.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum DataMode {
    /// Everything.
    Full,
    /// No images, video or fonts.
    #[default]
    Lite,
    /// Like `Lite`, and no well-known advertising and tracking sites.
    Text,
}

impl DataMode {
    /// Name used in settings, options and receipts.
    #[must_use]
    pub fn name(self) -> &'static str {
        match self {
            Self::Full => "full",
            Self::Lite => "lite",
            Self::Text => "text",
        }
    }
}

/// Advertising and tracking services blocked in `text` mode, including all names below them.
///
/// Written by hand from the services' own public documentation. It is short on purpose: a wrong
/// entry breaks pages, while a missing one only costs data.
const TRACKERS: [&str; 20] = [
    "2mdn.net",
    "adnxs.com",
    "adservice.google.com",
    "amazon-adsystem.com",
    "analytics.tiktok.com",
    "bat.bing.com",
    "clarity.ms",
    "connect.facebook.net",
    "criteo.com",
    "criteo.net",
    "doubleclick.net",
    "google-analytics.com",
    "googleadservices.com",
    "googlesyndication.com",
    "googletagmanager.com",
    "hotjar.com",
    "mc.yandex.ru",
    "outbrain.com",
    "scorecardresearch.com",
    "taboola.com",
];

/// What a session may download.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct DataRules {
    /// The chosen mode.
    pub mode: DataMode,
    /// Exceptions: a type (`image`, `media`, `font`) or a site such as `*.example.com`.
    pub allow: Vec<String>,
}

impl DataRules {
    /// Resource types, as named by the browser, that the browser must ask us about.
    pub(crate) fn asked_types(&self) -> Option<Vec<&'static str>> {
        match self.mode {
            DataMode::Full => Some(Vec::new()),
            DataMode::Lite => Some(vec!["Image", "Media", "Font"]),
            DataMode::Text => None, // A tracker can be any type.
        }
    }

    /// Decide about one request.
    #[must_use]
    pub fn block(&self, kind: &str, url: &str) -> bool {
        let heavy = matches!(kind, "Image" | "Media" | "Font");
        let tracker = || {
            let host = site(url);
            let host = host.split(':').next().unwrap_or_default();
            TRACKERS.iter().any(|tracker| {
                host.strip_suffix(tracker)
                    .is_some_and(|rest| rest.is_empty() || rest.ends_with('.'))
            })
        };
        let unwanted = match self.mode {
            DataMode::Full => false,
            DataMode::Lite => heavy,
            DataMode::Text => heavy || (kind != "Document" && tracker()),
        };
        // Data inside the page is already here. Blocking it saves nothing.
        unwanted
            && !url.starts_with("data:")
            && !url.starts_with("blob:")
            && !self.allow.iter().any(|allowed| {
                allowed.eq_ignore_ascii_case(kind) || Sites(vec![allowed.clone()]).allow(url)
            })
    }
}

/// How a request ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum End {
    Finished,
    Failed,
    Blocked,
    Cached,
}

#[derive(Debug, Clone, Default)]
struct Request {
    kind: String,
    site: String,
    /// Bytes of redirects before this answer, which the final total does not include.
    redirects: u64,
    running: u64,
    total: Option<u64>,
    end: Option<End>,
}

impl Request {
    fn bytes(&self) -> u64 {
        self.redirects + self.total.unwrap_or(self.running)
    }

    /// Long-lived connections and background messages never make a page "busy".
    fn keeps_page_busy(&self) -> bool {
        self.end.is_none()
            && !matches!(
                self.kind.as_str(),
                "WebSocket" | "EventSource" | "Ping" | "CSPViolationReport" | "Prefetch"
            )
    }
}

/// Network totals. Every started request is counted in exactly one of the other counts.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NetworkTotals {
    /// Bytes received from the network, as reported by the browser.
    pub bytes_used: u64,
    /// Requests the page made.
    pub requests_started: u64,
    /// Requests that completed.
    pub requests_finished: u64,
    /// Requests that failed or were cancelled.
    pub requests_failed: u64,
    /// Requests stopped by our rules. Their size is unknown.
    pub requests_blocked: u64,
    /// Answers that came from the browser's memory instead of the network.
    pub requests_cached: u64,
    /// Requests that have not ended yet.
    pub requests_open: u64,
}

/// One group of downloads in a receipt.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Download {
    /// Site, without any path.
    pub site: String,
    /// Kind of file, such as `script`.
    pub kind: String,
    /// Bytes received.
    pub bytes: u64,
}

/// A running account of every request in a session.
#[derive(Debug, Default)]
pub struct Ledger {
    requests: HashMap<String, Request>,
    last_change: Option<Instant>,
    /// Loaded document and status of each frame, by frame identifier.
    documents: HashMap<String, (String, u64)>,
    live_bytes: u64,
}

impl Ledger {
    /// Update the account with one browser event. Events about other things are ignored.
    pub fn record(&mut self, method: &str, event: &Value) {
        let Some(id) = event["requestId"].as_str() else {
            return;
        };
        let length = |value: &Value| {
            // The browser may report a fraction or -1 for "unknown".
            let bytes = value["encodedDataLength"].as_f64().unwrap_or_default();
            if bytes > 0.0 { bytes as u64 } else { 0 }
        };
        match method {
            "Network.requestWillBeSent" => {
                let url = event["request"]["url"].as_str().unwrap_or_default();
                if url.starts_with("data:") || url.starts_with("blob:") {
                    return;
                }
                let request = self.requests.entry(id.to_owned()).or_default();
                if event.get("redirectResponse").is_some() {
                    request.redirects += length(&event["redirectResponse"]);
                    request.running = 0;
                }
                request.kind = event["type"].as_str().unwrap_or("Other").to_owned();
                request.site = site(url);
            }
            "Network.webSocketCreated" => {
                let request = self.requests.entry(id.to_owned()).or_default();
                request.kind = "WebSocket".to_owned();
                request.site = site(event["url"].as_str().unwrap_or_default());
                return;
            }
            "Network.webSocketFrameReceived" => {
                let text = event["response"]["payloadData"].as_str();
                self.live_bytes += text.map_or(0, |text| text.len() as u64);
                return;
            }
            "Network.responseReceived" => {
                if event["type"] == "Document"
                    && let (Some(frame), Some(loader), Some(status)) = (
                        event["frameId"].as_str(),
                        event["loaderId"].as_str(),
                        event["response"]["status"].as_u64(),
                    )
                {
                    self.documents
                        .insert(frame.to_owned(), (loader.to_owned(), status));
                }
                let response = &event["response"];
                let cached = response["fromDiskCache"] == true
                    || response["fromPrefetchCache"] == true
                    || response["fromServiceWorker"] == true;
                if let Some(request) = self.requests.get_mut(id) {
                    if cached {
                        request.end = Some(End::Cached);
                    } else {
                        // Size of the headers. Chunks are added as they arrive.
                        request.running = request.running.max(length(response));
                    }
                }
            }
            "Network.requestServedFromCache" => {
                if let Some(request) = self.requests.get_mut(id) {
                    request.end = Some(End::Cached);
                }
            }
            "Network.dataReceived" => {
                if let Some(request) = self.requests.get_mut(id)
                    && request.end.is_none()
                {
                    request.running += length(event);
                }
            }
            "Network.loadingFinished" => {
                if let Some(request) = self.requests.get_mut(id)
                    && request.end.is_none()
                {
                    request.total = Some(length(event));
                    request.end = Some(End::Finished);
                }
            }
            "Network.loadingFailed" | "Network.webSocketClosed" => {
                if let Some(request) = self.requests.get_mut(id)
                    && request.end.is_none()
                {
                    request.end = Some(if method == "Network.webSocketClosed" {
                        End::Finished
                    } else {
                        End::Failed
                    });
                }
            }
            _ => return,
        }
        self.last_change = Some(Instant::now());
    }

    /// Count a request that our rules stopped.
    pub(crate) fn block(&mut self, id: &str, kind: &str, url: &str) {
        let request = self.requests.entry(id.to_owned()).or_default();
        kind.clone_into(&mut request.kind);
        request.site = site(url);
        request.end = Some(End::Blocked);
    }

    /// How long no request has been in progress. `None` while one is.
    pub(crate) fn quiet_for(&self) -> Option<Duration> {
        if self.requests.values().any(Request::keeps_page_busy) {
            return None;
        }
        Some(self.last_change.map_or(Duration::MAX, |at| at.elapsed()))
    }

    /// Status of the document loaded in a frame, such as 404.
    pub(crate) fn status(&self, frame: &str, loader: &str) -> Option<u64> {
        self.documents
            .get(frame)
            .filter(|(loaded, _)| loaded == loader)
            .map(|(_, status)| *status)
    }

    /// Totals so far.
    #[must_use]
    pub fn totals(&self) -> NetworkTotals {
        let mut totals = NetworkTotals {
            bytes_used: self.live_bytes,
            requests_started: self.requests.len() as u64,
            ..NetworkTotals::default()
        };
        for request in self.requests.values() {
            match request.end {
                Some(End::Finished) => totals.requests_finished += 1,
                Some(End::Failed) => totals.requests_failed += 1,
                Some(End::Blocked) => totals.requests_blocked += 1,
                Some(End::Cached) => totals.requests_cached += 1,
                None => totals.requests_open += 1,
            }
            if matches!(request.end, Some(End::Blocked | End::Cached)) {
                totals.bytes_used += request.redirects;
            } else {
                totals.bytes_used += request.bytes();
            }
        }
        totals
    }

    /// The sites and kinds that used the most data, largest first.
    #[must_use]
    pub fn largest(&self, count: usize) -> Vec<Download> {
        let mut groups: BTreeMap<(&str, String), u64> = BTreeMap::new();
        for request in self.requests.values() {
            if !matches!(request.end, Some(End::Blocked | End::Cached)) {
                let key = (request.site.as_str(), request.kind.to_ascii_lowercase());
                *groups.entry(key).or_default() += request.bytes();
            }
        }
        let mut groups: Vec<Download> = groups
            .into_iter()
            .filter(|(_, bytes)| *bytes > 0)
            .map(|((site, kind), bytes)| Download {
                site: site.to_owned(),
                kind,
                bytes,
            })
            .collect();
        groups.sort_by_key(|group| std::cmp::Reverse(group.bytes));
        groups.truncate(count);
        groups
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn start(ledger: &mut Ledger, id: &str, kind: &str) {
        ledger.record(
            "Network.requestWillBeSent",
            &json!({"requestId": id, "type": kind, "request": {"url": "https://a.test/secret?x"}}),
        );
    }

    #[test]
    fn every_request_is_counted_once() {
        let mut ledger = Ledger::default();
        for id in ["done", "cut", "cached", "open"] {
            start(&mut ledger, id, "Script");
        }
        ledger.record(
            "Network.requestWillBeSent",
            &json!({"requestId": "done", "type": "Script", "request": {"url": "https://b.test/"},
                    "redirectResponse": {"encodedDataLength": 100}}),
        );
        for id in ["done", "cut", "open"] {
            ledger.record(
                "Network.dataReceived",
                &json!({"requestId": id, "encodedDataLength": 40}),
            );
        }
        ledger.record(
            "Network.loadingFinished",
            &json!({"requestId": "done", "encodedDataLength": 1_000}),
        );
        ledger.record("Network.loadingFailed", &json!({"requestId": "cut"}));
        ledger.record(
            "Network.requestServedFromCache",
            &json!({"requestId": "cached"}),
        );
        // A cached answer still reports a size when it finishes. It used no network.
        ledger.record(
            "Network.loadingFinished",
            &json!({"requestId": "cached", "encodedDataLength": 9_999}),
        );
        ledger.block("stopped", "Image", "https://a.test/i.png");

        let totals = ledger.totals();
        assert_eq!(totals.bytes_used, 100 + 1_000 + 40 + 40);
        assert_eq!(totals.requests_started, 5);
        assert_eq!(
            totals.requests_finished
                + totals.requests_failed
                + totals.requests_blocked
                + totals.requests_cached
                + totals.requests_open,
            totals.requests_started
        );
        assert!(ledger.quiet_for().is_none());
        assert!(!format!("{:?}", ledger.largest(9)).contains("secret"));
    }

    #[test]
    fn live_connections_do_not_keep_a_page_busy() {
        let mut ledger = Ledger::default();
        start(&mut ledger, "events", "EventSource");
        assert!(ledger.quiet_for().is_some());
        start(&mut ledger, "data", "Fetch");
        assert!(ledger.quiet_for().is_none());
    }

    #[test]
    fn modes_and_exceptions() {
        let rules = |mode, allow: &[&str]| DataRules {
            mode,
            allow: allow.iter().map(|&text| text.to_owned()).collect(),
        };
        let image = "https://pics.shop.test/a.png";
        assert!(!rules(DataMode::Full, &[]).block("Image", image));
        assert!(rules(DataMode::Lite, &[]).block("Image", image));
        assert!(!rules(DataMode::Lite, &[]).block("Stylesheet", image));
        assert!(!rules(DataMode::Lite, &["image"]).block("Image", image));
        assert!(!rules(DataMode::Lite, &["*.shop.test"]).block("Image", image));
        assert!(!rules(DataMode::Lite, &[]).block("Image", "data:image/png;base64,AA"));

        let tracker = "https://www.google-analytics.com/a.js";
        assert!(!rules(DataMode::Lite, &[]).block("Script", tracker));
        assert!(rules(DataMode::Text, &[]).block("Script", tracker));
        assert!(!rules(DataMode::Text, &[]).block("Script", "https://notgoogle-analytics.com/"));
        assert!(!rules(DataMode::Text, &[]).block("Document", tracker));
    }
}
