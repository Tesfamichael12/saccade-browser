//! The background process, as the command line uses it.

mod common;

use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use std::process::{Command, Output};
use std::thread;
use std::time::{Duration, Instant};

use serde_json::{Value, json};
use tempfile::TempDir;

use common::{assert_clean, no_browser, serve, serve_pages};
use saccade_browser::{O200kTokenCounter, TokenCounter as _};

/// A private place for sessions. Everything in it is closed and checked at the end.
struct Place {
    temp: TempDir,
    run: TempDir,
}

impl Place {
    fn new() -> Self {
        Self {
            temp: tempfile::tempdir().unwrap(),
            run: tempfile::Builder::new()
                .permissions(PermissionsExt::from_mode(0o700))
                .tempdir()
                .unwrap(),
        }
    }

    fn command(&self, args: &[&str]) -> Command {
        let mut command = Command::new(env!("CARGO_BIN_EXE_saccade"));
        command
            .args(args)
            .current_dir(self.run.path())
            .env("TMPDIR", self.temp.path())
            .env("SACCADE_RUNTIME_DIR", self.run.path());
        command
    }

    fn run(&self, args: &[&str]) -> (bool, String) {
        text(&self.command(args).output().unwrap())
    }

    fn ok(&self, args: &[&str]) -> String {
        let (ok, text) = self.run(args);
        assert!(ok, "{args:?}: {text}");
        text
    }

    fn fails(&self, args: &[&str], name: &str) -> String {
        let (ok, text) = self.run(args);
        assert!(!ok && text.contains(name), "{args:?}: {text}");
        text
    }

    fn receipt(&self) -> Value {
        serde_json::from_str(&self.ok(&["receipt", "--format", "json"])).unwrap()
    }

    fn close(self) {
        self.ok(&["close"]);
        assert_clean(self.temp.path());
    }
}

/// Everything a command printed.
fn text(output: &Output) -> (bool, String) {
    let all = [output.stdout.as_slice(), &output.stderr].concat();
    (output.status.success(), String::from_utf8(all).unwrap())
}

const PAY: &str = "<title>Pay</title><p role=status id=s></p><label>Amount <input value=5></label>\
    <button onclick=\"s.textContent='paid '+(window.n=(window.n||0)+1)\">Pay now</button>";

#[test]
fn the_shop_task_runs_in_one_session() {
    if no_browser() {
        return;
    }
    let place = Place::new();
    let port = serve();
    place.fails(&["click", "e1"], "no_session");
    place.ok(&["open", &format!("localhost:{port}/shop-en.html")]);
    assert_eq!(place.ok(&["sessions"]).trim(), "default");

    let file = Path::new(env!("CARGO_MANIFEST_DIR")).join("examples/shop.json");
    let result = place.ok(&["run", file.to_str().unwrap()]);
    assert!(result.contains("passed 3 of 3 steps"), "{result}");
    assert!(result.contains("status \"Order placed\""), "{result}");

    let mode = |path: &Path| std::fs::metadata(path).unwrap().permissions().mode() & 0o777;
    assert_eq!(mode(&place.run.path().join("default.sock")), 0o600);
    for folder in std::fs::read_dir(place.temp.path()).unwrap().flatten() {
        assert_eq!(mode(&folder.path()), 0o700, "{folder:?}");
    }
    let receipt = place.receipt();
    assert_eq!(receipt["steps_passed"], 3);
    assert_eq!(receipt["network"]["requests_open"], 0);
    place.close();
}

#[test]
fn reports_cover_everything_since_the_last_answer() {
    if no_browser() {
        return;
    }
    let place = Place::new();
    let page = "<title>News</title><h1>News</h1><p id=p>old text</p><button onclick=\"d.showModal()\">\
        Ask</button><dialog id=d aria-label=Sure><button onclick=\"d.close()\">Yes</button></dialog>\
        <script>setTimeout(() => p.textContent = 'new text', 2500)</script>";
    let (port, _) = serve_pages(json!({"": page}));
    let view = place.ok(&["open", &format!("localhost:{port}/")]);
    assert!(view.contains("e2 text \"old text\""), "{view}");

    // The page changes while nobody looks at it.
    thread::sleep(Duration::from_secs(3));
    let report = place.ok(&["click", "button:Ask"]);
    assert!(report.contains("+ e5 dialog \"Sure\""), "{report}");
    assert!(report.contains("- e1-e3"), "{report}");
    let report = place.ok(&["click", "button:Yes"]);
    assert!(
        report.contains("^ e1\n+ e4 text \"new text\"\n^ e3"),
        "{report}"
    );
    place.close();
}

#[test]
fn answers_stay_short_and_never_hide_what_was_done() {
    if no_browser() {
        return;
    }
    let place = Place::new();
    let long = "Save this very long name ".repeat(60);
    let (port, _) = serve_pages(json!({"": format!(
        "<title>Long</title><button onclick=\"for(let i=0;i<60;i++)alert(1)\">Ask</button>\
         <button onclick=\"s.textContent='Saved';\
         l.innerHTML='<p>a new row</p>'.repeat(200)\">Checkout</button>\
         <button>{long}1</button><button>{long}2</button><p role=status id=s></p><div id=l></div>"
    )}));
    let count = |text: &str| O200kTokenCounter.count(text);
    place.ok(&["open", &format!("localhost:{port}")]);

    // Each of these could fill an agent's memory.
    let text = place.ok(&["click", "button:Ask"]);
    assert!(text.contains("60 browser dialogs (alert)"), "{text}");
    assert!(count(&text) < 60, "{text}");
    let text = place.fails(&["click", "button:Save this"], "target_not_found");
    assert!(
        text.contains("similar items") && count(&text) < 150,
        "{text}"
    );
    let text = place.fails(&["click", "button:Chekout"], "target_not_found");
    assert!(text.contains("button \"Checkout\""), "{text}");

    // The caller must learn that the click happened, even when its result does not fit.
    let text = place.ok(&["click", "button:Checkout", "--max-tokens", "5"]);
    assert!(text.contains("ok: click button \"Checkout\""), "{text}");
    assert!(text.contains("this is not shown"), "{text}");
    // The next answer contains what was left out.
    let text = place.ok(&["scroll", "up", "--max-tokens", "300"]);
    assert!(text.contains("Saved"), "{text}");

    for limit in [60, 300, 800] {
        let text = place.ok(&["look", "--max-tokens", &limit.to_string()]);
        assert!(count(&text) <= limit, "{} of {limit}", count(&text));
    }
    place.close();
}

#[test]
fn typed_secrets_are_never_printed() {
    if no_browser() {
        return;
    }
    let secret = "S3cret & \"quoted\" ሚስጥር";
    let place = Place::new();
    // This page repeats what was typed in every place it can.
    let (port, _) = serve_pages(json!({
        "": "<title>Form</title><form action=next><label>Code <input name=q oninput=\"\
             document.title=this.value;b.textContent=this.value;h.textContent='is '+this.value\">\
             </label><button id=b>Send it</button><h1 id=h></h1></form>",
        "next": "<title>Next</title><script>document.write('<p>'+location.href+'</p><p>'+\
                 new URLSearchParams(location.search).get('q'))</script>"
    }));
    let mut all = place.ok(&["open", &format!("localhost:{port}")]);
    let mut run = |args: &[&str]| {
        let (_, text) = text(&place.command(args).env("CODE", secret).output().unwrap());
        all.push_str(&text);
    };
    run(&["fill", "textbox:Code", "--value-env", "CODE"]);
    run(&[
        "fill",
        "textbox:Code",
        "--value-env",
        "CODE",
        "--format",
        "json",
    ]);
    run(&["look"]);
    run(&["look", "--format", "json"]);
    run(&[
        "click",
        "textbox:S3cret",
        "--expect",
        "text:nothing",
        "--timeout-ms",
        "100",
    ]);
    run(&[
        "press",
        "Enter",
        "--on",
        "textbox:Code",
        "--timeout-ms",
        "3000",
    ]);
    run(&["look", "--full"]);
    run(&["receipt"]);
    assert!(all.contains("[redacted]"), "{all}");
    assert!(
        !all.contains("S3cret &") && !all.contains("quoted") && !all.contains("ሚስጥር"),
        "{all}"
    );
    assert!(!all.contains("%22") && !all.contains("%E1"), "{all}");

    place.fails(
        &["fill", "e1", "--value-env", "NOT_SET_ANYWHERE"],
        "secret_missing",
    );
    place.close();
}

#[test]
fn an_approval_fits_one_exact_step_once() {
    if no_browser() {
        return;
    }
    let place = Place::new();
    let (port, _) = serve_pages(json!({"": PAY}));
    place.ok(&["open", &format!("localhost:{port}")]);
    let pay = ["click", "button:Pay now"];
    let code = |text: &str| {
        let code = text.split("--approve ").nth(1).unwrap();
        code.split_whitespace().next().unwrap().to_owned()
    };
    let first = code(&place.fails(&pay, "confirmation_required"));

    // The amount changes after the person looked at the page.
    place.ok(&["fill", "textbox:Amount", "5000"]);
    let second = code(&place.fails(
        &["click", "button:Pay now", "--approve", &first],
        "confirmation_required",
    ));
    assert_ne!(first, second);
    let approved = ["click", "button:Pay now", "--approve", &second];
    assert!(place.ok(&approved).contains("paid 1"));
    place.fails(&approved, "confirmation_required");

    // The keyboard is not a way around the rule.
    place.fails(&["press", "Enter"], "confirmation_required");
    place.fails(
        &["press", "Space", "--on", "button:Pay now"],
        "confirmation_required",
    );
    assert!(place.ok(&["look"]).contains("paid 1"));
    place.close();
}

#[test]
fn commands_at_the_same_moment_run_one_after_another() {
    if no_browser() {
        return;
    }
    let place = Place::new();
    let (port, _) = serve_pages(json!({
        "": "<p role=status id=s>0</p><button onclick='s.textContent=+s.textContent+1'>Add</button>"
    }));
    let address = format!("localhost:{port}");
    // Starting twice at once must give one browser.
    thread::scope(|scope| {
        for _ in 0..3 {
            scope.spawn(|| place.ok(&["open", &address]));
        }
    });
    assert_eq!(place.ok(&["sessions"]).trim(), "default");
    place.ok(&["open", &address]);
    thread::scope(|scope| {
        for _ in 0..6 {
            scope.spawn(|| place.ok(&["click", "button:Add"]));
        }
    });
    assert!(place.ok(&["look"]).contains("status \"6\""));
    place.close();
}

#[test]
fn a_crashed_session_is_cleaned_up_by_the_next_one() {
    if no_browser() {
        return;
    }
    let place = Place::new();
    let address = format!("localhost:{}/form-en.html", serve());
    place.ok(&["open", &address]);
    let pid = {
        let list = Command::new("ps")
            .args(["-A", "-o", "pid=,args="])
            .output()
            .unwrap();
        let list = String::from_utf8_lossy(&list.stdout).into_owned();
        // Only the process of this test: its program path and our private folder are checked.
        let ours = format!("{} serve", env!("CARGO_BIN_EXE_saccade"));
        list.lines()
            .filter(|line| line.contains(&ours))
            .filter_map(|line| line.split_whitespace().next().map(str::to_owned))
            .find(|pid| {
                std::fs::read(format!("/proc/{pid}/environ")).is_ok_and(|environment| {
                    let folder = place.run.path().to_str().unwrap();
                    String::from_utf8_lossy(&environment).contains(folder)
                })
            })
    };
    // Reading another process's environment works only on Linux.
    let Some(pid) = pid else {
        return place.close();
    };
    assert!(
        Command::new("kill")
            .args(["-9", &pid])
            .status()
            .unwrap()
            .success()
    );
    let deadline = Instant::now() + Duration::from_secs(10);
    while place.run(&["look"]).0 {
        assert!(Instant::now() < deadline);
        thread::sleep(Duration::from_millis(20));
    }
    place.fails(&["look"], "no_session");
    place.ok(&["open", &address]);
    place.close();
}

#[test]
fn limits_and_settings_are_respected() {
    if no_browser() {
        return;
    }
    let place = Place::new();
    let port = serve();
    let settings = place.run.path().join("saccade.toml");
    std::fs::write(&settings, "max_tokns = 5").unwrap();
    let address = format!("localhost:{port}/shop-en.html");
    place.fails(&["open", &address], "invalid_settings");

    std::fs::write(
        &settings,
        "max_tokens = 120\nprice_per_million_tokens = 2.0\nallowed_sites = ['localhost']\n\
         [limits]\ntokens = 200",
    )
    .unwrap();
    place.fails(
        &["open", &format!("127.0.0.1:{port}/form-en.html")],
        "site_not_allowed",
    );
    place.fails(&["open", "file:///etc/hostname"], "site_not_allowed");
    place.ok(&["open", &address]);
    place.ok(&["look"]);
    place.fails(&["look"], "budget_exhausted");
    let stopped = place.fails(&["click", "link:Help"], "budget_exhausted");
    assert!(stopped.contains("not attempted"), "{stopped}");

    let receipt = place.receipt();
    let tokens = receipt["tokens"]["output_estimated"].as_f64().unwrap();
    let price = receipt["estimated_price"].as_f64().unwrap();
    assert!((price - tokens * 2.0 / 1e6).abs() < 1e-12);
    assert_eq!(receipt["stopped_by"], "budget_exhausted");
    place.close();
}

#[test]
fn tables_and_lists_are_exported() {
    if no_browser() {
        return;
    }
    let page = "<title>T</title><h2>Prices</h2><table><tr><th>Item<th>Price</tr>\
        <tr><td>Pen, blue<td>5</tr><tr><td rowspan=2>ዳቦ<td>10</tr><tr><td>12</tr></table>\
        <table style='display:none'><tr><td>hidden</table>\
        <ul aria-label=Cities><li>Adama<li style='display:none'>no<li>Bahir Dar</ul>";
    let (port, _) = serve_pages(json!({"": page, "none": "<p>Nothing"}));
    let place = Place::new();
    place.fails(&["export"], "no_session");
    place.ok(&["open", &format!("localhost:{port}/")]);
    let several = place.fails(&["export"], "table_not_found");
    assert!(
        several.contains("1. table \"Prices\", 4 rows, 2 columns"),
        "{several}"
    );
    assert!(
        several.contains("2. list \"Cities\", 2 rows, 1 columns"),
        "{several}"
    );
    let csv = place.ok(&["export", "--table", "1"]);
    assert_eq!(csv, "Item,Price\n\"Pen, blue\",5\nዳቦ,10\n,12\n");
    assert_eq!(place.ok(&["export", "--table", "2"]), "Adama\nBahir Dar\n");

    // What goes to a file is not read by an agent, so it costs no tokens.
    let before = place.receipt()["tokens"]["output_estimated"].clone();
    place.ok(&[
        "export", "--table", "1", "--format", "json", "--output", "t.json",
    ]);
    assert_eq!(place.receipt()["tokens"]["output_estimated"], before);
    let saved = std::fs::read_to_string(place.run.path().join("t.json")).unwrap();
    let saved: Value = serde_json::from_str(&saved).unwrap();
    assert_eq!(saved[1], json!({"Item": "ዳቦ", "Price": "10"}));
    place.fails(
        &["export", "--table", "1", "--output", "t.json"],
        "file_not_written",
    );

    place.ok(&["open", &format!("localhost:{port}/none")]);
    place.fails(&["export"], "there is no visible table");
    place.close();
}

#[test]
fn every_limit_stops_a_session() {
    if no_browser() {
        return;
    }
    let (port, _) = serve_pages(json!({"": "<button>Go</button>"}));
    for (limit, name) in [
        ("tokens = 1", "token"),
        ("bytes = 10", "data"),
        ("seconds = 1", "time"),
        ("price = 0.000001", "price"),
    ] {
        let place = Place::new();
        let settings = format!("price_per_million_tokens = 3\n[limits]\n{limit}\n");
        std::fs::write(place.run.path().join("saccade.toml"), settings).unwrap();
        place.ok(&["open", &format!("localhost:{port}/")]);
        thread::sleep(Duration::from_millis(1_050));
        let reached = place.fails(&["click", "button:Go"], "budget_exhausted");
        assert!(reached.contains(&format!("the {name} limit")), "{reached}");
        let receipt = place.receipt();
        assert_eq!(receipt["stopped_by"], "budget_exhausted");

        // The same receipt fails an automated check.
        let file = place.run.path().join("receipt.json");
        std::fs::write(&file, receipt.to_string()).unwrap();
        place.fails(&["check", "receipt.json"], "the run did not succeed");
        place.close();
    }
}

#[test]
fn files_and_receipts_have_clear_problems() {
    let place = Place::new();
    place.fails(&["run", "missing.json"], "file_not_read");
    place.fails(&["check", "missing.json"], "file_not_read");
    place.fails(&["manual", "missing"], "file_not_written");
    place.ok(&["manual", "."]);
    assert!(place.run.path().join("saccade-trace-replay.1").exists());
    assert!(place.ok(&["completions", "bash"]).contains("saccade"));

    let good = json!({
        "protocol": "0.2", "success": true, "steps": 1, "steps_passed": 1,
        "tokens": {"output_estimated": 500, "counter": "o200k_base"},
        "network": {"bytes_used": 2_000, "requests_started": 1, "requests_finished": 1,
                    "requests_failed": 0, "requests_blocked": 0, "requests_cached": 0,
                    "requests_open": 0},
        "duration_ms": 1_500, "data_mode": "lite",
    });
    std::fs::write(place.run.path().join("r.json"), good.to_string()).unwrap();
    place.ok(&[
        "check",
        "r.json",
        "--max-tokens",
        "500",
        "--max-bytes",
        "2000",
        "--max-seconds",
        "1.5",
    ]);
    place.fails(
        &["check", "r.json", "--max-tokens", "499"],
        "tokens: 500 is more than 499",
    );
    place.fails(&["check", "r.json", "--max-bytes", "1999"], "bytes");
    place.fails(&["check", "r.json", "--max-seconds", "1"], "seconds");
    place.fails(&["check", "r.json", "--max-price", "1"], "no price");
}
