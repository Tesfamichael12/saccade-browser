//! Tests with a real browser and the pages in `bench/pages`.
//!
//! Without a browser they are skipped, except in CI, where that is a failure.

mod common;

use std::path::Path;
use std::process::{Command, Output, Stdio};
use std::thread;
use std::time::{Duration, Instant};

use saccade_browser::{Browser, BrowserOptions, IdTracker, View};
use serde_json::Value;

use common::{assert_clean, no_browser, serve};

fn saccade(temp: &Path) -> Command {
    let mut command = Command::new(env!("CARGO_BIN_EXE_saccade"));
    command.env("TMPDIR", temp);
    command
}

/// Run `look` and check that nothing is left behind.
fn look(port: u16, page: &str, more: &[&str]) -> Output {
    let temp = tempfile::tempdir().unwrap();
    let output = saccade(temp.path())
        .arg("look")
        .arg(format!("localhost:{port}/{page}"))
        .args(more)
        .output()
        .unwrap();
    assert_clean(temp.path());
    output
}

fn check_page(page: &str, expected: &str) {
    if no_browser() {
        return;
    }
    let output = look(serve(), page, &["--full"]);
    let text = String::from_utf8(output.stdout).unwrap();
    let errors = String::from_utf8(output.stderr).unwrap();
    assert!(output.status.success(), "{errors}");

    let expected = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("bench/pages")
        .join(expected);
    let expected: Value = serde_json::from_slice(&std::fs::read(expected).unwrap()).unwrap();
    for wanted in expected["contains"].as_array().unwrap() {
        let wanted = wanted.as_str().unwrap();
        assert!(text.contains(wanted), "missing {wanted:?} in\n{text}");
    }
    for forbidden in expected["never"].as_array().unwrap() {
        let forbidden = forbidden.as_str().unwrap();
        assert!(!text.contains(forbidden) && !errors.contains(forbidden));
    }
}

#[test]
fn shop_page_is_complete() {
    check_page("shop-en.html", "shop-en.expected.json");
}

#[test]
fn form_page_is_complete_and_hides_secrets() {
    check_page("form-en.html#all", "form-en.expected.json");
}

#[test]
fn frames_shadow_parts_and_gaps_are_shown() {
    check_page("frames.html", "frames.expected.json");
}

#[test]
fn an_open_dialog_hides_the_page_behind_it() {
    if no_browser() {
        return;
    }
    let output = look(serve(), "shop-en.html#confirm", &["--full"]);
    let text = String::from_utf8(output.stdout).unwrap();
    let items: Vec<&str> = text.lines().skip(1).collect();
    assert!(items[0].ends_with("dialog \"Place this order?\""), "{text}");
    assert!(text.contains("You will pay 50 birr."));
    assert!(
        !text.contains("\"Add\"") && !text.contains("clickable"),
        "{text}"
    );
}

#[test]
fn loading_problems_have_stable_names() {
    if no_browser() {
        return;
    }
    let port = serve();
    for (page, more, wanted) in [
        (
            "silent",
            &["--timeout", "1"][..],
            "error: navigation_timeout: ",
        ),
        ("download", &[], "error: navigation_failed: "),
        ("form-en.html", &["--at", "e999"], "error: stale_ref: "),
    ] {
        let output = look(port, page, more);
        let errors = String::from_utf8(output.stderr).unwrap();
        assert!(!output.status.success() && output.stdout.is_empty());
        assert!(errors.starts_with(wanted), "{page}: {errors}");
    }
}

#[test]
fn redirects_and_dialogs_do_not_stop_a_view() {
    if no_browser() {
        return;
    }
    let port = serve();
    let text = String::from_utf8(look(port, "redirect", &[]).stdout).unwrap();
    assert!(
        text.lines().next().unwrap().ends_with("/form-en.html"),
        "{text}"
    );

    let output = look(port, "alert", &[]);
    assert!(String::from_utf8(output.stdout).unwrap().contains("After"));
    assert!(String::from_utf8(output.stderr).unwrap().contains("note: "));
}

#[test]
fn a_rebuilt_list_keeps_its_identifiers() {
    if no_browser() {
        return;
    }
    let port = serve();
    let mut browser = Browser::start(&BrowserOptions::default()).unwrap();
    let (page, _) = browser
        .open(&format!("http://localhost:{port}/rebuild"))
        .unwrap();
    let mut tracker = IdTracker::new();
    let mut elements = Vec::new();
    let mut views = Vec::new();
    for wait in [0, 2_000] {
        thread::sleep(Duration::from_millis(wait));
        let captured = browser.capture(&page).unwrap().page;
        elements.push(
            captured.frames[0]
                .ax
                .iter()
                .filter(|node| node.name == "Add")
                .filter_map(|node| node.element)
                .collect::<Vec<_>>(),
        );
        views.push(View::new(&captured, &mut tracker).observation);
    }
    assert_ne!(
        elements[0], elements[1],
        "the page did not rebuild its list"
    );
    assert_eq!(views[0], views[1]);
}

#[test]
fn stopping_early_closes_the_browser() {
    if no_browser() {
        return;
    }
    let port = serve();
    for signal in ["-INT", "-TERM"] {
        let temp = tempfile::tempdir().unwrap();
        let child = saccade(temp.path())
            .arg("look")
            .arg(format!("localhost:{port}/silent"))
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        let deadline = Instant::now() + Duration::from_secs(20);
        while std::fs::read_dir(temp.path()).unwrap().next().is_none() {
            assert!(Instant::now() < deadline, "the browser did not start");
            thread::sleep(Duration::from_millis(20));
        }
        thread::sleep(Duration::from_millis(500));
        let sent = Command::new("kill")
            .args([signal, &child.id().to_string()])
            .status()
            .unwrap();
        assert!(sent.success());
        let output = child.wait_with_output().unwrap();
        assert_eq!(output.status.code(), Some(130));
        assert_clean(temp.path());
    }
}

/// Process numbers of this test's browser. `part` chooses one kind, such as its page processes.
fn processes(temp: &std::path::Path, part: &str) -> Vec<String> {
    let all = Command::new("ps")
        .args(["-A", "-o", "pid=,args="])
        .output()
        .unwrap();
    let all = String::from_utf8_lossy(&all.stdout).into_owned();
    let ours = all
        .lines()
        .filter(|line| line.contains(temp.to_str().unwrap()) && line.contains(part));
    ours.filter_map(|line| line.split_whitespace().next().map(str::to_owned))
        .collect()
}

#[test]
fn a_frozen_or_killed_browser_leaves_nothing_behind() {
    if no_browser() {
        return;
    }
    let port = serve();
    for signal in ["-STOP", "-KILL"] {
        let temp = tempfile::tempdir().unwrap();
        let child = saccade(temp.path())
            .arg("look")
            .arg(format!("localhost:{port}/silent"))
            .args(["--timeout", "4"])
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        let deadline = Instant::now() + Duration::from_secs(20);
        while processes(temp.path(), "--type=renderer").is_empty() {
            assert!(Instant::now() < deadline, "the browser did not start");
            thread::sleep(Duration::from_millis(50));
        }
        let browser = processes(temp.path(), "--remote-debugging-pipe");
        let main = browser.iter().find(|pid| {
            let args = Command::new("ps")
                .args(["-o", "args=", "-p", pid])
                .output()
                .unwrap();
            !String::from_utf8_lossy(&args.stdout).contains("--type=")
        });
        let sent = Command::new("kill")
            .args([signal, main.unwrap()])
            .status()
            .unwrap();
        assert!(sent.success());
        let output = child.wait_with_output().unwrap();
        assert!(!output.status.success(), "{signal}");
        assert_clean(temp.path());
    }
}

#[test]
fn an_endless_script_does_not_block_for_long() {
    if no_browser() {
        return;
    }
    let (port, _) = common::serve_pages(serde_json::json!({
        "": "<title>Busy</title><p>Text</p><script>while (true) {}</script>",
    }));
    let temp = tempfile::tempdir().unwrap();
    let started = Instant::now();
    let output = saccade(temp.path())
        .args(["look", &format!("localhost:{port}/"), "--timeout", "3"])
        .output()
        .unwrap();
    assert!(!output.status.success());
    let error = String::from_utf8_lossy(&output.stderr);
    assert!(error.contains("navigation_timeout"), "{error}");
    // It was more than a minute before. A busy computer needs some seconds to start the browser.
    let taken = started.elapsed();
    assert!(taken < Duration::from_secs(40), "{taken:?}");
    assert_clean(temp.path());
}

#[test]
fn a_crashed_page_has_its_own_error() {
    if no_browser() {
        return;
    }
    let port = serve();
    let temp = tempfile::tempdir().unwrap();
    let run = tempfile::Builder::new()
        .permissions(std::os::unix::fs::PermissionsExt::from_mode(0o700))
        .tempdir()
        .unwrap();
    let call = |args: &[&str]| {
        let output = saccade(temp.path())
            .env("SACCADE_RUNTIME_DIR", run.path())
            .args(args)
            .output()
            .unwrap();
        String::from_utf8([output.stdout, output.stderr].concat()).unwrap()
    };
    let address = format!("localhost:{port}/form-en.html");
    assert!(call(&["open", &address]).contains("e1 "));
    for page in processes(temp.path(), "--type=renderer") {
        let _ = Command::new("kill").args(["-KILL", &page]).status();
    }
    thread::sleep(Duration::from_millis(300));
    let text = call(&["look"]);
    assert!(text.contains("page_crashed"), "{text}");
    // The session itself is still good.
    let text = call(&["open", &address]);
    assert!(text.contains("Full name"), "{text}");
    call(&["close"]);
    assert_clean(temp.path());
}
