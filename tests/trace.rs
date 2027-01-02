//! Recording and replaying with a real browser.

mod common;

use std::collections::HashMap;
use std::io::Read;
use std::path::Path;

use saccade_browser::BrowserOptions;
use saccade_browser::config::Settings;
use saccade_browser::net::DataMode;
use saccade_browser::trace::{Level, Recording, Replay, Trace, record};
use serde_json::{Map, Value, json};

use common::{no_browser, serve_pages};

fn recording(url: String, steps: Value) -> Recording {
    Recording {
        url,
        steps,
        secrets: HashMap::new(),
        settings: Settings {
            data: DataMode::Full,
            ..Settings::default()
        },
        browser: BrowserOptions::default(),
        allow_risky: true,
        picture: false,
    }
}

/// Save a trace, read it again and replay that.
fn replay(trace: &Trace) -> Replay {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("run.trace");
    trace.save(&path).unwrap();
    assert!(trace.save(&path).is_err(), "must not overwrite");
    let loaded = Trace::load(&path).unwrap();
    loaded.replay(&BrowserOptions::default()).unwrap()
}

fn read_json(path: &str) -> Value {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join(path);
    serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap()
}

/// A benchmark task as a step file.
fn steps_of(task: &Value) -> Value {
    let mut steps = Vec::new();
    for step in task["steps"].as_array().unwrap() {
        let action = step["do"].as_str().unwrap();
        if action == "scroll" {
            let times = step["times"].as_u64().unwrap();
            steps.extend((0..times).map(|_| json!({"scroll": "down"})));
        } else if action != "read" {
            let mut target = json!({"role": step["role"], "name": step["name"]});
            if let Some(near) = ["row", "item", "frame"]
                .iter()
                .find_map(|kind| step[kind].as_str())
            {
                target["in"] = near.into();
            }
            let mut made = Map::from_iter([(action.to_owned(), target)]);
            for field in ["value", "option"] {
                if !step[field].is_null() {
                    made.insert(field.to_owned(), step[field].clone());
                }
            }
            if !step["then"].is_null() {
                made.insert("expect".to_owned(), json!({"contains": step["then"]}));
            }
            steps.push(made.into());
        }
    }
    steps.into()
}

#[test]
fn every_benchmark_task_replays_without_the_network() {
    if no_browser() {
        return;
    }
    let mut pages = Map::new();
    let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("bench/pages");
    for file in std::fs::read_dir(folder).unwrap().flatten() {
        let name = file.file_name().into_string().unwrap();
        if name.ends_with(".html") {
            pages.insert(name, std::fs::read_to_string(file.path()).unwrap().into());
        }
    }
    let (port, sent) = serve_pages(pages.into());
    let tasks = read_json("bench/tasks.json");
    let tasks = tasks["tasks"].as_array().unwrap();
    assert_eq!(tasks.len(), 10);
    for half in tasks.chunks(5) {
        std::thread::scope(|scope| {
            for task in half {
                let sent = &sent;
                scope.spawn(move || {
                    let name = task["page"].as_str().unwrap();
                    let trace = record(recording(
                        format!("localhost:{port}/{name}"),
                        steps_of(task),
                    ))
                    .unwrap();
                    let failed = trace.steps.iter().find(|step| step.error.is_some());
                    assert_eq!(failed, None, "{name}");
                    let before = sent.lock().unwrap().get(name).copied();
                    let result = replay(&trace);
                    assert_eq!(result.level, Level::Exact, "{name}: {result:#?}");
                    assert_eq!(result.steps_replayed, trace.steps.len());
                    assert_eq!(sent.lock().unwrap().get(name).copied(), before, "{name}");
                });
            }
        });
    }
}

/// Everything in a trace file, unpacked.
fn unpacked(trace: &Trace) -> Vec<(String, Vec<u8>)> {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("run.trace");
    trace.save(&path).unwrap();
    #[cfg(unix)]
    {
        let mode = std::os::unix::fs::PermissionsExt::mode(&path.metadata().unwrap().permissions());
        assert_eq!(mode & 0o777, 0o600);
    }
    let mut archive = zip::ZipArchive::new(std::fs::File::open(path).unwrap()).unwrap();
    (0..archive.len())
        .map(|index| {
            let mut file = archive.by_index(index).unwrap();
            let mut data = Vec::new();
            file.read_to_end(&mut data).unwrap();
            (file.name().unwrap().into_owned(), data)
        })
        .collect()
}

#[test]
fn planted_secrets_never_reach_the_file() {
    if no_browser() {
        return;
    }
    let page = r#"<title>Sign in</title><meta name="csrf-token" content="PLANTED-meta-1">
        <form id=f><label>User <input id=u></label><label>Password <input id=p type=password></label>
        <label>Note <input id=n></label><input type=hidden name=token value="PLANTED-hidden-2">
        <button>Sign in</button></form><p role=status id=s></p>
        <script>
        const secret = {"api_key": "PLANTED-script-3"};
        document.cookie = "js=PLANTED-never-sent";
        f.onsubmit = event => { event.preventDefault(); (async () => {
          await fetch('login', {method: 'POST', body: JSON.stringify({user: u.value, password: p.value})});
          await fetch('login?key=1&access_token=PLANTED-query-4&who=' + encodeURIComponent(n.value));
          await fetch('login', {headers: {Authorization: 'Basic ' + btoa('me:' + p.value)}});
          const answer = await (await fetch('profile')).text();
          // Not its length: that changes when a secret in it is replaced.
          s.textContent = 'Hello ' + n.value + ' ' + answer.slice(0, 14);
        })(); };
        </script>"#;
    let (port, _) = serve_pages(json!({
        "": {"body": page, "headers": "Set-Cookie: id=PLANTED-cookie-5\r\n"},
        "login": {"type": "application/json", "body": "{\"session_token\": \"PLANTED-answer-6\", \"ok\": true}",
                  "headers": "Set-Cookie: login=PLANTED-cookie-7; HttpOnly\r\n"},
        "profile": {"status": 302, "location": "/end?sid=PLANTED-moved-8"},
        "end": "The typed note is PLANTED note \"9\"",
    }));
    let steps = json!([
        {"fill": "textbox:User", "value": "abebe"},
        {"fill": "textbox:Password", "value": "PLANTED pa\u{df}-10"},
        {"fill": "textbox:Note", "value_env": "NOTE"},
        {"click": "button:Sign in", "expect": {"contains": "Hello"}},
    ]);
    let mut wanted = recording(format!("localhost:{port}/?token=PLANTED-first-11"), steps);
    wanted
        .secrets
        .insert("NOTE".to_owned(), "PLANTED note \"9\"".to_owned());
    let trace = record(wanted).unwrap();
    assert_eq!(trace.steps.last().unwrap().error, None, "{trace:#?}");
    assert!(trace.manifest.removed["cookies"] >= 2);

    for (name, data) in unpacked(&trace) {
        let text = String::from_utf8_lossy(&data);
        // The page writes this one itself and never sends it. Nothing says that it is a secret.
        let text = text.replace("PLANTED-never-sent", "");
        assert!(!text.contains("PLANTED"), "{name}: {text}");
        assert!(
            !text.contains("UExBTlRFR"),
            "{name} has it as Base64: {text}"
        );
    }
    let result = replay(&trace);
    assert_eq!(result.level, Level::Exact, "{result:#?}");
}

#[test]
fn differences_are_explained() {
    if no_browser() {
        return;
    }
    let page = "<title>Change</title><p id=t></p><p id=r></p><p id=live>waiting</p>\
        <button onclick=\"load()\">Load</button><p role=status id=s></p><script>\
        const now = new Date(); t.textContent = now.getFullYear() + '-' + now.getMonth();\
        r.textContent = Math.random();\
        new EventSource('events').onmessage = event => live.textContent = event.data;\
        const load = async () => { s.textContent = (await fetch('data.json')).ok ? 'Loaded' : 'Broken'; };\
        </script>";
    let (port, _) = serve_pages(json!({
        "": page,
        "events": {"hang": true},
        "data.json": {"type": "application/json", "body": "{}"},
    }));
    let steps = json!([{"click": "button:Load", "expect": {"role": "status", "name": "Loaded"},
                        "timeout_ms": 3000}]);
    let trace = record(recording(format!("localhost:{port}/"), steps)).unwrap();
    assert_eq!(trace.steps[0].error, None, "{trace:#?}");
    for what in ["time", "random", "live-network"] {
        assert!(
            trace.manifest.seen.contains(&what.to_owned()),
            "{:?}",
            trace.manifest
        );
    }
    assert!(trace.manifest.left_out[0].contains("live stream"));

    // Time and random values are repeated, so they make no difference.
    let result = replay(&trace);
    assert_eq!(result.level, Level::Exact, "{result:#?}");
    assert!(
        result
            .render_text()
            .contains("without effect: live-network, random, time")
    );

    // A missing answer is named, with the step that needed it.
    let mut incomplete = trace.clone();
    incomplete
        .requests
        .retain(|request| !request.url.ends_with("data.json"));
    let result = replay(&incomplete);
    assert_eq!(result.level, Level::NotPossible, "{result:#?}");
    assert_eq!(result.first_difference, Some(1));
    let causes = result.possible_causes.join("\n");
    assert!(
        causes.contains(&format!(
            "no saved answer for GET http://localhost:{port}/data.json (step 1)"
        )),
        "{causes}"
    );
    assert_eq!(result.exit_code(false), 3);

    // The same steps with another view.
    let mut other = trace.clone();
    other.views[0] = other.views[0].replace("waiting", "ready");
    let result = replay(&other);
    assert_eq!(result.level, Level::SameOutcome);
    assert!(result.difference.iter().any(|line| line.contains("ready")));

    // Another result without missing data.
    let mut wrong = trace;
    wrong.steps[0].status = "failed".to_owned();
    wrong
        .requests
        .retain(|request| !request.url.ends_with("events"));
    let result = replay(&wrong);
    assert_ne!(result.exit_code(false), 0);
}

#[test]
fn a_failed_run_fails_in_the_same_way_every_time() {
    if no_browser() {
        return;
    }
    let (port, _) = serve_pages(json!({"": "<title>Shop</title>\
        <button onclick=\"s.textContent='Sold out'\">Buy</button><p role=status id=s></p>"}));
    let steps = json!([
        {"click": "button:Buy", "expect": {"role": "status", "name": "Bought"}, "timeout_ms": 800},
        {"click": "button:Buy"},
    ]);
    let trace = record(recording(format!("localhost:{port}/"), steps)).unwrap();
    assert_eq!(trace.steps.len(), 1);
    assert_eq!(trace.steps[0].error.as_deref(), Some("unexpected_result"));
    for _ in 0..3 {
        let result = replay(&trace);
        assert_eq!(result.level, Level::Exact, "{result:#?}");
    }
}

#[test]
fn a_failure_can_have_a_picture_unless_a_secret_was_typed() {
    if no_browser() {
        return;
    }
    let (port, _) = serve_pages(json!({
        "": "<title>P</title><label>Code <input></label><button>Go</button>",
    }));
    let stops = json!({"click": "button:Gone"});
    let run = |steps: Value| {
        let mut wanted = recording(format!("localhost:{port}/"), steps);
        wanted.picture = true;
        if wanted.steps.to_string().contains("CODE") {
            let secret = ("CODE".to_owned(), "secret-77".to_owned());
            wanted.secrets.extend([secret]);
        }
        record(wanted).unwrap()
    };
    let trace = run(json!([stops]));
    let files = unpacked(&trace);
    let picture = files
        .iter()
        .find(|(name, _)| name == "failure.png")
        .unwrap();
    assert!(picture.1.starts_with(b"\x89PNG"));
    assert!(trace.inspect().contains("failure.png"));
    assert_eq!(replay(&trace).level, Level::Exact);

    let trace = run(json!([{"fill": "textbox:Code", "value_env": "CODE"}, stops]));
    assert_eq!(trace.picture, None);
    assert!(
        trace.inspect().contains("it could show a secret"),
        "{}",
        trace.inspect()
    );
    assert_eq!(run(json!([{"click": "button:Go"}])).picture, None);
}

#[test]
fn other_steps_can_be_tried_on_a_recording() {
    if no_browser() {
        return;
    }
    let page = "<title>Try</title><p role=status id=s></p>\
        <button onclick=\"fetch('a').then(() => s.textContent = 'A done')\">A</button>\
        <button onclick=\"fetch('b').then(() => s.textContent = 'B done',\
            () => s.textContent = 'B broken')\">B</button>";
    let (port, sent) = serve_pages(json!({"": page, "a": "1", "b": "2"}));
    let wrong =
        json!([{"click": "button:A", "expect": {"name": "A finished"}, "timeout_ms": 1500}]);
    let trace = record(recording(format!("localhost:{port}/"), wrong)).unwrap();
    assert!(trace.steps[0].error.is_some());
    let before = sent.lock().unwrap().clone();

    let options = BrowserOptions::default();
    let fixed = json!([{"click": "button:A", "expect": {"name": "A done"}}]);
    let result = trace.try_steps(&fixed, &options).unwrap();
    assert_eq!(result.exit_code(), 0, "{result:#?}");
    assert_eq!(result.render_text(), "passed 1 of 1 steps");

    let other = json!([{"click": "button:B", "expect": {"name": "B done"}, "timeout_ms": 1500}]);
    let result = trace.try_steps(&other, &options).unwrap();
    assert_eq!(result.exit_code(), 3, "{result:#?}");
    assert!(result.render_text().contains("no saved answer for GET"));
    let none = json!([{"click": "button:C"}]);
    assert_eq!(trace.try_steps(&none, &options).unwrap().exit_code(), 1);
    assert!(trace.try_steps(&json!([]), &options).is_err());
    assert_eq!(*sent.lock().unwrap(), before, "the network was used");
}
