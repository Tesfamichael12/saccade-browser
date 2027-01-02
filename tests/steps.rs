//! Checked steps in a real browser: planted failures must stop, and correct runs must pass.

mod common;

use std::path::Path;
use std::process::Command as Program;
use std::thread;
use std::time::{Duration, Instant};

use saccade_browser::BrowserOptions;
use saccade_browser::config::Settings;
use saccade_browser::session::{Command, Reply, Run, Session, Show};
use serde_json::{Value, json};

use common::{no_browser, serve_pages};

fn cases(kind: &str) -> Vec<Value> {
    let file = Path::new(env!("CARGO_MANIFEST_DIR")).join("bench/steps.json");
    let all: Value = serde_json::from_slice(&std::fs::read(file).unwrap()).unwrap();
    all[kind].as_array().unwrap().clone()
}

fn open(case: &Value) -> Session {
    let (port, _) = serve_pages(case["pages"].clone());
    let settings = Settings {
        allowed_sites: serde_json::from_value(case["allowed_sites"].clone()).unwrap_or_default(),
        ..Settings::default()
    };
    let mut session = Session::start("test", settings, BrowserOptions::default()).unwrap();
    let reply = session.handle(Command::Open {
        url: format!("localhost:{port}"),
        show: Show::default(),
    });
    assert!(reply.ok, "{}: {reply:?}", case["name"]);
    session
}

fn run(session: &mut Session, steps: &Value) -> Reply {
    session.handle(Command::Run(Run {
        steps: steps.clone(),
        json: true,
        ..Run::default()
    }))
}

/// Kill the browser during the run when the case asks for it.
fn crash_later(case: &Value, session: &Session) {
    if let Some(wait) = case["kill_browser_after_ms"].as_u64() {
        let pid = session.browser_process();
        thread::spawn(move || {
            thread::sleep(Duration::from_millis(wait));
            Program::new("kill")
                .args(["-9", &pid.to_string()])
                .status()
                .unwrap();
        });
    }
}

fn check_failure(case: &Value) -> Result<(), String> {
    let mut session = open(case);
    crash_later(case, &session);
    let reply = run(&mut session, &case["steps"]);
    let result: Value =
        serde_json::from_str(&reply.output).map_err(|_| format!("no result: {reply:?}"))?;
    let last = result["steps"]
        .as_array()
        .and_then(|steps| steps.last())
        .cloned();
    let last = last.unwrap_or_default();
    let found = json!([last["step"], last["status"], last["error"]["name"]]);
    let wanted = json!([case["stops_at"], case["status"], case["error"]]);
    if found != wanted || reply.ok {
        return Err(format!("wanted {wanted}, found {found}\n{}", reply.output));
    }
    let message = last["error"]["message"].as_str().unwrap_or_default();
    if let Some(part) = case["message"]
        .as_str()
        .filter(|part| !message.contains(part))
    {
        return Err(format!("the message should mention {part}: {message}"));
    }
    if let Some(never) = case["never"].as_str() {
        let look = session.handle(Command::Look {
            show: Show::default(),
        });
        if look.output.contains(&format!("\"{never}\"")) {
            return Err(format!("the action ran anyway: {}", look.output));
        }
    }
    Ok(())
}

fn check_correct(case: &Value) -> Result<(), String> {
    let mut session = open(case);
    let started = Instant::now();
    let reply = run(&mut session, &case["steps"]);
    if !reply.ok {
        return Err(format!("{}\n{:?}", reply.output, reply.notes));
    }
    if started.elapsed() > Duration::from_secs(9) {
        return Err("passed, but only after waiting for a limit".to_owned());
    }
    Ok(())
}

/// Run cases a few at a time, each in its own browser.
fn check_all(cases: &[Value], check: fn(&Value) -> Result<(), String>) {
    if no_browser() {
        return;
    }
    let mut problems = Vec::new();
    for group in cases.chunks(4) {
        thread::scope(|scope| {
            let running: Vec<_> = group
                .iter()
                .map(|case| (case, scope.spawn(move || check(case))))
                .collect();
            for (case, result) in running {
                match result.join() {
                    Ok(Ok(())) => {}
                    Ok(Err(problem)) => problems.push(format!("{}: {problem}", case["name"])),
                    Err(_) => problems.push(format!("{}: panicked", case["name"])),
                }
            }
        });
    }
    assert!(
        problems.is_empty(),
        "{} of {} cases failed:\n{}",
        problems.len(),
        cases.len(),
        problems.join("\n")
    );
}

#[test]
fn planted_failures_stop_at_the_right_step() {
    let cases = cases("failures");
    assert_eq!(cases.len(), 20);
    check_all(&cases, check_failure);
}

#[test]
fn correct_runs_are_not_stopped() {
    check_all(&cases("correct"), check_correct);
}

/// Research question 3: what happens to the planted failures when nothing is expected?
///
/// Run with `cargo test --test steps -- --ignored --nocapture`.
#[test]
#[ignore = "an experiment that prints a table"]
fn planted_failures_without_expected_results() {
    if no_browser() {
        return;
    }
    println!("| Failure | With expected result | Without |\n|---|---|---|");
    let mut counts = [0; 4];
    for case in cases("failures") {
        let mut bare = case.clone();
        for step in bare["steps"].as_array_mut().unwrap() {
            step.as_object_mut().unwrap().remove("expect");
        }
        let wanted = case["stops_at"].as_u64().unwrap();
        let problem = check_failure(&case).err();
        assert_eq!(problem, None);
        let mut session = open(&bare);
        crash_later(&bare, &session);
        let reply = run(&mut session, &bare["steps"]);
        let result: Value = serde_json::from_str(&reply.output).unwrap_or_default();
        let last = result["steps"].as_array().and_then(|steps| steps.last());
        let at = last.and_then(|last| last["step"].as_u64()).unwrap_or(1);
        let error = reply.error.as_deref().unwrap_or_default();
        let (kind, text) = if reply.ok && !case["kill_browser_after_ms"].is_null() {
            (
                3,
                "not comparable: the run ended before the crash".to_owned(),
            )
        } else if reply.ok {
            (2, "**not noticed**".to_owned())
        } else if at > wanted {
            (1, format!("noticed later, at step {at}: {error}"))
        } else {
            (0, format!("stopped at step {at}: {error}"))
        };
        counts[kind] += 1;
        println!(
            "| {} | stopped at step {wanted}: {} | {text} |",
            case["name"].as_str().unwrap(),
            case["error"].as_str().unwrap()
        );
    }
    println!(
        "\nstopped in time {}, noticed later {}, not noticed {}, not comparable {}",
        counts[0], counts[1], counts[2], counts[3]
    );
}
