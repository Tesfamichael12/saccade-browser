//! Data modes and byte counting, compared with what a local server really sent.

mod common;

use saccade_browser::BrowserOptions;
use saccade_browser::config::Settings;
use saccade_browser::net::DataMode;
use saccade_browser::receipt::Receipt;
use saccade_browser::session::{Command, Run, Session, Show};
use serde_json::{Value, json};

use common::{Sent, no_browser, serve_pages};

/// A page with every kind of download that we count: files, a redirect, frames from this and another
/// site, a worker, a cached file and a file that fails.
fn site() -> Value {
    json!({
        "": "<title>Data</title><link rel=icon href=data:,><link rel=stylesheet href=style.css>\
             <style>@font-face{font-family:f;src:url(font.woff2)} p{font-family:f}</style>\
             <p>Text</p><img src=one.svg><img src=moved.svg><img src=one.svg>\
             <video src=film.mp4 autoplay muted></video><img src=missing.svg>\
             <iframe src=inner></iframe><iframe src='http://{other-site}/inner'></iframe>\
             <script src=big.js></script>\
             <script>new Worker('worker.js');fetch('data.json')</script>",
        "style.css": {"type": "text/css", "size": 20_000},
        "font.woff2": {"type": "font/woff2", "size": 30_000},
        "one.svg": {"type": "image/svg+xml", "size": 150_000, "headers": "Cache-Control: max-age=600\r\n"},
        "moved.svg": {"status": 302, "location": "/two.svg"},
        "two.svg": {"type": "image/svg+xml", "size": 90_000},
        "film.mp4": {"type": "video/mp4", "size": 200_000},
        "big.js": {"type": "text/javascript", "body": format!("//{}", "x".repeat(60_000))},
        "worker.js": {"type": "text/javascript", "body": "fetch('/from-worker.bin')"},
        "from-worker.bin": {"type": "application/octet-stream", "size": 40_000},
        "data.json": {"type": "application/json", "body": "{}"},
        "inner": "<link rel=icon href=data:,><p>Inner</p><img src=small.svg>",
        "small.svg": {"type": "image/svg+xml", "size": 10_000},
    })
}

fn visit(mode: DataMode) -> (Receipt, Sent) {
    let (port, sent) = serve_pages(site());
    let settings = Settings {
        data: mode,
        ..Settings::default()
    };
    let mut session = Session::start("data", settings, BrowserOptions::default()).unwrap();
    let reply = session.handle(Command::Open {
        url: format!("localhost:{port}"),
        show: Show::default(),
    });
    assert!(reply.ok && reply.output.contains("Inner"), "{reply:?}");
    let receipt = session.handle(Command::Receipt { json: true });
    (serde_json::from_str(&receipt.output).unwrap(), sent)
}

#[test]
fn counted_bytes_match_the_server() {
    if no_browser() {
        return;
    }
    for mode in [DataMode::Full, DataMode::Lite] {
        let (receipt, sent) = visit(mode);
        let sent = sent.lock().unwrap();
        let real: u64 = sent.values().sum();
        let counted = receipt.network.bytes_used;
        assert!(
            counted.abs_diff(real) * 100 <= real * 5,
            "{mode:?}: counted {counted}, sent {real}\n{sent:#?}\n{receipt:#?}"
        );
        let net = &receipt.network;
        assert_eq!(
            net.requests_finished
                + net.requests_failed
                + net.requests_blocked
                + net.requests_cached
                + net.requests_open,
            net.requests_started
        );
        assert_eq!(net.requests_open, 0, "{receipt:#?}");
    }
}

#[test]
fn lite_mode_never_asks_for_heavy_files() {
    if no_browser() {
        return;
    }
    let (receipt, sent) = visit(DataMode::Lite);
    let sent = sent.lock().unwrap();
    for heavy in [
        "one.svg",
        "moved.svg",
        "two.svg",
        "film.mp4",
        "font.woff2",
        "small.svg",
    ] {
        assert!(!sent.contains_key(heavy), "{heavy} was downloaded");
    }
    for needed in [
        "style.css",
        "big.js",
        "from-worker.bin",
        "data.json",
        "inner",
    ] {
        assert!(sent.contains_key(needed), "{needed} is missing");
    }
    assert!(receipt.network.requests_blocked >= 6, "{receipt:#?}");
}

/// 104,002 bytes of script that are about 300 bytes when compressed.
const COMPRESSED: &str = "H4sIAAAAAAAC/+3JMQ3AMAwAMCphUDBDUKU5dkyrmvHXiNivx7hm5lwV+T77VHet6Dz3/sIYY4wxxhhjjDHGGGOMMcYYY4wxxhhjjDHGGGOMMcYYY4wxxhhjjDHGGGOMMcYYY4wxxhhjjDHGGGOMMcYYY4wxxhhjjDHGGGOMMcYYY4wxxhhjjDHGGGOMMcYYY4wxxhhjjDHGGGOMMcYYY4wxxhhjjDHGGGOMMcYYY4wxxhhjjDHGGGOMMcYYY4wxxhhjjDHGGGOMMcYYY4wxxhhjjDHGGGOMMcYYY4wxxhhjjDHGGGOMMcYYY4wxxhhjjDHGGGOMMcYYY4wxxhhjjDHGGGOMMcYYY4wxxhhjjDHGGGOMMcYYY4wxxhhjjDHGGGOMMcYYY4wxxhhjjDHGGPMD29A+M0KWAQA=";

#[test]
fn compressed_files_count_as_they_were_sent() {
    if no_browser() {
        return;
    }
    let (port, sent) = serve_pages(json!({
        "": "<link rel=icon href=data:,><p>Inner</p><script src=big.js></script>",
        "big.js": {"type": "text/javascript", "base64": COMPRESSED,
                   "headers": "Content-Encoding: gzip\r\n"},
    }));
    let options = BrowserOptions::default();
    let mut session = Session::start("data", Settings::default(), options).unwrap();
    let url = format!("localhost:{port}");
    let show = Show::default();
    assert!(session.handle(Command::Open { url, show }).ok);
    let receipt = session.handle(Command::Receipt { json: true }).output;
    let receipt: Receipt = serde_json::from_str(&receipt).unwrap();
    let real: u64 = sent.lock().unwrap().values().sum();
    let counted = receipt.network.bytes_used;
    assert!(
        real < 5_000 && counted.abs_diff(real) * 100 <= real * 5,
        "{counted} {real}"
    );
}

#[test]
fn the_data_mode_also_covers_frames_and_new_tabs() {
    if no_browser() {
        return;
    }
    let page = |file: &str| format!("<link rel=icon href=data:,><p>Inner</p><img src={file}>");
    for (mode, downloaded) in [
        (DataMode::Full, true),
        (DataMode::Lite, false),
        (DataMode::Text, false),
    ] {
        let image = json!({"type": "image/svg+xml", "size": 10_000});
        let (port, sent) = serve_pages(json!({
            "": "<link rel=icon href=data:,><a href=tab target=_blank>Open</a>\
                 <iframe src='http://{other-site}/frame'></iframe>",
            "frame": page("frame.svg"),
            "tab": page("tab.svg"),
            "frame.svg": image,
            "tab.svg": image,
        }));
        let settings = Settings {
            data: mode,
            ..Settings::default()
        };
        let mut session = Session::start("data", settings, BrowserOptions::default()).unwrap();
        let url = format!("localhost:{port}");
        let show = Show::default();
        let reply = session.handle(Command::Open { url, show });
        assert!(reply.output.contains("Inner"), "{reply:?}");
        let steps = json!([{"click": "link:Open", "expect": {"url": "/tab"}}]);
        let reply = session.handle(Command::Run(Run {
            steps,
            ..Run::default()
        }));
        assert!(reply.ok, "{reply:?}");
        let sent = sent.lock().unwrap();
        for file in ["frame.svg", "tab.svg"] {
            assert_eq!(sent.contains_key(file), downloaded, "{mode:?} {file}");
        }
    }
}
