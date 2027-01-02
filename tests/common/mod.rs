//! Helpers shared by the tests that use a real browser.
#![allow(dead_code)] // Each test file uses only some of them.

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use std::collections::HashMap;
use std::io::{BufRead, BufReader, Write};
use std::net::{TcpListener, TcpStream};
use std::path::Path;
use std::process::Command;
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use saccade_browser::browser::find_browser;
use serde_json::Value;
use tempfile::TempDir;

/// True when the test should be skipped.
pub fn no_browser() -> bool {
    let missing = find_browser(None).is_err();
    assert!(
        !missing || std::env::var_os("CI").is_none(),
        "CI needs a browser"
    );
    if missing {
        eprintln!("skipped: no browser found");
    }
    missing
}

/// A folder that only the current user can open, for sessions.
pub fn private_folder() -> TempDir {
    #[cfg(unix)]
    return tempfile::Builder::new()
        .permissions(std::os::unix::fs::PermissionsExt::from_mode(0o700))
        .tempdir()
        .unwrap();
    #[cfg(not(unix))]
    tempfile::tempdir().unwrap()
}

/// Use another folder for temporary files.
pub fn temp_for<'a>(command: &'a mut Command, temp: &Path) -> &'a mut Command {
    command
        .env("TMPDIR", temp)
        .env("TEMP", temp)
        .env("TMP", temp)
}

/// Number and command line of every process that contains all these texts.
pub fn processes(parts: &[&str]) -> Vec<(String, String)> {
    let all = if cfg!(windows) {
        let script = "[Console]::OutputEncoding = [Text.Encoding]::UTF8; \
                      Get-CimInstance Win32_Process | % { \"$($_.ProcessId) $($_.CommandLine)\" }";
        Command::new("powershell")
            .args(["-NoProfile", "-Command", script])
            .output()
    } else {
        Command::new("ps").args(["-A", "-o", "pid=,args="]).output()
    };
    let all = String::from_utf8_lossy(&all.unwrap().stdout).into_owned();
    all.lines()
        .filter(|line| parts.iter().all(|part| line.contains(part)))
        .filter_map(|line| line.trim().split_once(' '))
        .map(|(number, line)| (number.to_owned(), line.to_owned()))
        .collect()
}

/// End a process at once, as a crash would.
pub fn kill(process: &str) -> bool {
    let done = if cfg!(windows) {
        Command::new("taskkill")
            .args(["/F", "/PID", process])
            .output()
    } else {
        Command::new("kill").args(["-KILL", process]).output()
    };
    done.unwrap().status.success()
}

/// Serve the test pages and a few difficult answers. Returns the port.
pub fn serve() -> u16 {
    listen(answer)
}

fn listen(answer: impl Fn(TcpStream) + Send + Sync + 'static) -> u16 {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let answer = Arc::new(answer);
    thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            let answer = answer.clone();
            thread::spawn(move || answer(stream));
        }
    });
    port
}

/// Bytes sent for each path.
pub type Sent = Arc<Mutex<HashMap<String, u64>>>;

/// Serve pages from a test case: text, or an object with status, location, type, body, size, hang.
pub fn serve_pages(pages: Value) -> (u16, Sent) {
    let sent = Sent::default();
    let log = sent.clone();
    let port = listen(move |mut stream| {
        let port = stream.local_addr().unwrap().port();
        let Some(target) = read_request(&stream) else {
            return;
        };
        let path = target.trim_start_matches('/').split('?').next().unwrap();
        let page = &pages[path];
        if page["hang"] == true {
            let _ = write!(
                stream,
                "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\n\r\n"
            );
            thread::sleep(Duration::from_secs(60));
            return;
        }
        let body = page.as_str().or(page["body"].as_str()).unwrap_or_default();
        let mut body = body
            .replace("{other-site}", &format!("127.0.0.1:{port}"))
            .into_bytes();
        if let Some(size) = page["size"].as_u64() {
            body = vec![b'x'; usize::try_from(size).unwrap()];
            // The browser stops reading a broken image, so send a real one.
            if page["type"] == "image/svg+xml" {
                let (start, end) = (
                    b"<svg xmlns='http://www.w3.org/2000/svg'><!--",
                    b"--></svg>",
                );
                let tail = body.len() - end.len();
                body[..start.len()].copy_from_slice(start);
                body[tail..].copy_from_slice(end);
            }
        }
        if let Some(data) = page["base64"].as_str() {
            body = STANDARD.decode(data).unwrap();
        }
        let status = page["status"]
            .as_u64()
            .unwrap_or(if page.is_null() { 404 } else { 200 });
        let mut head = format!(
            "HTTP/1.1 {status} X\r\nContent-Type: {}\r\nContent-Length: {}\r\nConnection: close\r\n",
            page["type"].as_str().unwrap_or("text/html; charset=utf-8"),
            body.len()
        );
        if let Some(location) = page["location"].as_str() {
            let location = location.replace("{other-site}", &format!("127.0.0.1:{port}"));
            head.push_str(&format!("Location: {location}\r\n"));
        }
        if let Some(more) = page["headers"].as_str() {
            head.push_str(more);
        }
        head.push_str("\r\n");
        let all = [head.into_bytes(), body].concat();
        *log.lock().unwrap().entry(path.to_owned()).or_default() += all.len() as u64;
        let _ = stream.write_all(&all);
    });
    (port, sent)
}

/// Address of a request.
fn read_request(stream: &TcpStream) -> Option<String> {
    let mut lines = BufReader::new(stream.try_clone().ok()?).lines();
    let request = lines.next()?.ok()?;
    while lines
        .next()
        .is_some_and(|line| line.is_ok_and(|line| !line.is_empty()))
    {}
    request.split(' ').nth(1).map(str::to_owned)
}

fn answer(mut stream: TcpStream) {
    let Some(target) = read_request(&stream) else {
        return;
    };
    let name = target.trim_start_matches('/').split('?').next().unwrap();
    let (head, body) = match name {
        "redirect" => ("302 Found\r\nLocation: /form-en.html", Vec::new()),
        "silent" => {
            thread::sleep(Duration::from_secs(30));
            return;
        }
        "alert" => (
            "200 OK",
            b"<script>alert(1)</script><h1>After</h1>".to_vec(),
        ),
        "download" => (
            "200 OK\r\nContent-Disposition: attachment",
            b"data".to_vec(),
        ),
        // Every view sees new elements, like pages that rebuild a list after each change.
        "rebuild" => (
            "200 OK",
            b"<ul id=l></ul><button onclick='draw()'>Draw</button><script>function draw(){\
              l.innerHTML=['Pen','Bag'].map(n=>`<li>${n} <button>Add</button></li>`).join('')}\
              draw();setInterval(draw,1500)</script>"
                .to_vec(),
        ),
        name => {
            let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("bench/pages");
            match std::fs::read(folder.join(name)) {
                Ok(body) => ("200 OK", body),
                Err(_) => ("404 Not Found", Vec::new()),
            }
        }
    };
    let _ = write!(
        stream,
        "HTTP/1.1 {head}\r\nContent-Type: text/html\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
        body.len()
    );
    let _ = stream.write_all(&body);
}

pub fn assert_clean(temp: &Path) {
    let left: Vec<_> = std::fs::read_dir(temp).unwrap().flatten().collect();
    assert!(left.is_empty(), "left behind: {left:?}");
    // A helper notices a moment later that its browser has gone. On a busy computer we can see that.
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        let running = processes(&[temp.to_str().unwrap()]);
        if running.is_empty() {
            return;
        }
        assert!(Instant::now() < deadline, "still running: {running:?}");
        thread::sleep(Duration::from_millis(100));
    }
}
