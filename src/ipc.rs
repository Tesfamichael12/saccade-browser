//! The background process that keeps a session open, and how commands talk to it.
//!
//! Messages are single lines of JSON over a local socket. The socket is in a folder that only the
//! current user can open.

use std::fs::{self, File, OpenOptions};
use std::io::{self, BufRead, BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command as Program, Stdio};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{RecvTimeoutError, channel};
use std::thread;
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};

use crate::browser::{BrowserOptions, delete_profile};
use crate::config::Settings;
use crate::error::{Error, Result};
use crate::os::{self, Listener, Stream};
use crate::session::{Command, Reply, Session};

/// A session closes by itself after this time without a command.
const IDLE_LIMIT: Duration = Duration::from_secs(30 * 60);
const MAX_MESSAGE: u64 = 64 * 1024 * 1024;
const VERSION: &str = concat!(env!("CARGO_PKG_VERSION"), "/0.2");

/// How to start a new session.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Start {
    /// Settings that stay the same for the whole session.
    pub settings: Settings,
    /// Browser program.
    pub browser: Option<PathBuf>,
    /// Show the browser window.
    pub headed: bool,
    /// Longest time to wait for a page, in seconds.
    pub timeout: u64,
    /// Tokens of tool descriptions, when the caller is an MCP server.
    pub tool_tokens: Option<u64>,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Request {
    version: String,
    command: Command,
    /// Settings the caller would like, to notice that the session has others.
    settings: Option<Settings>,
}

/// Files of one session.
struct Files {
    socket: PathBuf,
    lock: PathBuf,
    /// Holds the path of the browser profile, to delete it after a crash.
    profile: PathBuf,
}

fn folder() -> Result<PathBuf> {
    let problem = |text: String| Error::browser("session_failed", text);
    let folder = if let Some(chosen) = std::env::var_os("SACCADE_RUNTIME_DIR") {
        PathBuf::from(chosen)
    } else {
        os::private_folder().ok_or_else(|| {
            problem("there is no folder for sessions; set SACCADE_RUNTIME_DIR".to_owned())
        })?
    };
    match os::make_private(&folder) {
        Ok(true) => Ok(folder),
        Ok(false) => Err(problem(format!(
            "other users can open {}; remove their access with chmod 700",
            folder.display()
        ))),
        Err(error) => Err(problem(format!("{}: {error}", folder.display()))),
    }
}

fn files(name: &str) -> Result<Files> {
    let allowed = |byte: u8| byte.is_ascii_alphanumeric() || byte == b'-' || byte == b'_';
    if name.is_empty() || name.len() > 40 || !name.bytes().all(allowed) {
        return Err(Error::browser(
            "invalid_session",
            "a session name has 1 to 40 letters, digits, '-' or '_'",
        ));
    }
    let folder = folder()?;
    Ok(Files {
        socket: folder.join(format!("{name}.sock")),
        lock: folder.join(format!("{name}.lock")),
        profile: folder.join(format!("{name}.profile")),
    })
}

/// Names of the sessions that are open now.
///
/// # Errors
///
/// Returns an error when the folder for sessions cannot be used.
pub fn open_sessions() -> Result<Vec<String>> {
    let mut names: Vec<String> = fs::read_dir(folder()?)
        .map_err(|error| Error::browser("session_failed", error.to_string()))?
        .flatten()
        .filter_map(|entry| {
            let path = entry.path();
            (path.extension()? == "sock" && Stream::connect(&path).is_ok())
                .then(|| path.file_stem()?.to_str().map(str::to_owned))?
        })
        .collect();
    names.sort();
    Ok(names)
}

/// Send a command to a session. With `start`, a session that is not open is started first.
///
/// # Errors
///
/// Returns `no_session` when the session is not open and may not be started.
pub fn request(name: &str, command: Command, start: Option<&Start>) -> Result<Reply> {
    let files = files(name)?;
    let stream = match (Stream::connect(&files.socket), start) {
        (Ok(stream), _) => stream,
        (Err(_), Some(start)) => {
            launch(name, start)?;
            connect(&files.socket)?
        }
        (Err(_), None) => {
            return Err(Error::browser(
                "no_session",
                format!("session {name} is not open; start with: saccade open <address>"),
            ));
        }
    };
    let request = Request {
        version: VERSION.to_owned(),
        command,
        settings: start.map(|start| start.settings.clone()),
    };
    send(&stream, &request).map_err(|_| lost())?;
    let mut line = String::new();
    BufReader::new(stream)
        .take(MAX_MESSAGE)
        .read_line(&mut line)
        .map_err(|_| lost())?;
    if line.is_empty() {
        return Err(lost());
    }
    Ok(serde_json::from_str(&line)?)
}

/// The command may have reached the page, so its result is not known.
fn lost() -> Error {
    Error::browser(
        "session_lost",
        "the session ended during the command; check its result before repeating it",
    )
}

fn connect(socket: &Path) -> Result<Stream> {
    let deadline = Instant::now() + Duration::from_secs(30);
    loop {
        match Stream::connect(socket) {
            Ok(stream) => return Ok(stream),
            Err(_) if Instant::now() < deadline => thread::sleep(Duration::from_millis(20)),
            Err(error) => return Err(Error::browser("session_failed", error.to_string())),
        }
    }
}

fn send(mut stream: &Stream, message: &impl Serialize) -> io::Result<()> {
    let mut line = serde_json::to_vec(message)?;
    line.push(b'\n');
    stream.write_all(&line)
}

/// Start the background process and wait until it is ready.
fn launch(name: &str, start: &Start) -> Result<()> {
    let failed = |error: io::Error| Error::browser("session_failed", error.to_string());
    let program = std::env::current_exe().map_err(failed)?;
    let mut command = Program::new(program);
    command
        .args(["serve", "--session", name])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    os::background(&mut command).map_err(failed)?;
    let mut child = command.spawn().map_err(failed)?;
    if let Some(mut input) = child.stdin.take() {
        input
            .write_all(&serde_json::to_vec(start)?)
            .map_err(failed)?;
    }
    let mut answer = String::new();
    if let Some(output) = child.stdout.take() {
        BufReader::new(output)
            .read_line(&mut answer)
            .map_err(failed)?;
    }
    let reply: Reply = serde_json::from_str(&answer)
        .map_err(|_| Error::browser("session_failed", "the background process did not start"))?;
    match reply.error {
        None => Ok(()),
        Some(name) => Err(Error::Remote {
            name,
            message: reply.message,
        }),
    }
}

/// Run the background process until the session is closed.
///
/// Reads [`Start`] from standard input, and prints one reply when it is ready or has failed.
///
/// # Errors
///
/// Returns an error when the answer cannot be written.
pub fn serve(name: &str, interrupted: Arc<AtomicBool>) -> Result<()> {
    let mut input = String::new();
    let ready = io::stdin()
        .read_to_string(&mut input)
        .map_err(|error| Error::browser("session_failed", error.to_string()))
        .and_then(|_| Ok(serde_json::from_str::<Start>(&input)?))
        .and_then(|start| prepare(name, &start, interrupted.clone()));
    let answer = |reply: &Reply| -> Result<()> {
        println!("{}", serde_json::to_string(reply)?);
        Ok(())
    };
    match ready {
        Ok(Some(mut server)) => {
            answer(&Reply {
                ok: true,
                ..Reply::default()
            })?;
            server.run(&interrupted);
            Ok(())
        }
        // Another process was faster. The caller will connect to that one.
        Ok(None) => answer(&Reply {
            ok: true,
            ..Reply::default()
        }),
        Err(error) => answer(&error.into()),
    }
}

struct Server {
    session: Option<Session>,
    settings: Settings,
    listener: Option<Listener>,
    files: Files,
    /// Held as long as the process lives, also when it crashes.
    _lock: File,
}

fn prepare(name: &str, start: &Start, interrupted: Arc<AtomicBool>) -> Result<Option<Server>> {
    let failed = |error: io::Error| Error::browser("session_failed", error.to_string());
    let files = files(name)?;
    let lock = OpenOptions::new()
        .create(true)
        .truncate(false)
        .write(true)
        .open(&files.lock)
        .map_err(failed)?;
    if lock.try_lock().is_err() {
        return Ok(None);
    }
    // We have the lock, so whatever is left belongs to a process that is gone.
    let _ = fs::remove_file(&files.socket);
    delete_old_profile(&files.profile);

    let options = BrowserOptions {
        executable: start.browser.clone(),
        headed: start.headed,
        load_limit: Duration::from_secs(start.timeout.max(1)),
        interrupted,
        ..BrowserOptions::default()
    };
    let mut session = Session::start(name, start.settings.clone(), options)?;
    if let Some(tokens) = start.tool_tokens {
        session.set_tool_tokens(tokens);
    }
    if let Some(profile) = session.profile() {
        fs::write(&files.profile, profile.as_os_str().as_encoded_bytes()).map_err(failed)?;
    }
    let listener = os::listen(&files.socket).map_err(failed)?;
    Ok(Some(Server {
        session: Some(session),
        settings: start.settings.clone(),
        listener: Some(listener),
        files,
        _lock: lock,
    }))
}

/// Delete the browser profile of a crashed session. Only a folder with our own name is touched.
fn delete_old_profile(note: &Path) {
    let Ok(path) = fs::read_to_string(note) else {
        return;
    };
    let path = PathBuf::from(path);
    let ours = path
        .file_name()
        .and_then(|name| name.to_str())
        .is_some_and(|name| name.starts_with("saccade-profile-"));
    if ours && path.parent() == Some(&std::env::temp_dir()) && path.is_dir() {
        // The browser of the crashed session ends by itself, and saves its settings while it does.
        // It keeps this file as long as it runs.
        let running = path.join(os::LOCK_NAME);
        let deadline = Instant::now() + Duration::from_secs(5);
        while fs::symlink_metadata(&running).is_ok() && Instant::now() < deadline {
            thread::sleep(Duration::from_millis(20));
        }
        // Its last writes come after that and create the folder again, so it must stay away.
        let mut gone_since = Instant::now();
        while gone_since.elapsed() < Duration::from_millis(500) && Instant::now() < deadline {
            if path.exists() {
                delete_profile(&path);
                gone_since = Instant::now();
            }
            thread::sleep(Duration::from_millis(20));
        }
    }
    let _ = fs::remove_file(note);
}

impl Server {
    fn run(&mut self, interrupted: &AtomicBool) {
        let Some(listener) = self.listener.take() else {
            return;
        };
        let (sender, incoming) = channel();
        // Ends with the process. Waiting commands queue here and run one at a time.
        thread::spawn(move || {
            for stream in listener.incoming().flatten() {
                if sender.send(stream).is_err() {
                    return;
                }
            }
        });
        let mut last_used = Instant::now();
        while last_used.elapsed() < IDLE_LIMIT && !interrupted.load(Ordering::Relaxed) {
            match incoming.recv_timeout(Duration::from_millis(100)) {
                Ok(stream) => {
                    if self.answer(&stream) {
                        return;
                    }
                    last_used = Instant::now();
                }
                Err(RecvTimeoutError::Timeout) => {
                    // Errors are reported to the next command.
                    if let Some(session) = &mut self.session {
                        let _ = session.idle();
                    }
                }
                Err(RecvTimeoutError::Disconnected) => return,
            }
        }
    }

    /// Answer one command. Returns true when the session is closed.
    fn answer(&mut self, stream: &Stream) -> bool {
        // A caller that connects and says nothing must not block the others.
        let _ = stream.set_read_timeout(Some(Duration::from_secs(5)));
        let mut line = String::new();
        let read = BufReader::new(stream)
            .take(MAX_MESSAGE)
            .read_line(&mut line);
        if read.is_err() || line.is_empty() {
            return false;
        }
        let request: Request = match serde_json::from_str(&line) {
            Ok(request) => request,
            Err(_) => {
                let _ = send(stream, &Reply::from(other_version("another")));
                return false;
            }
        };
        let close = matches!(request.command, Command::Close);
        if request.version != VERSION && !close {
            let _ = send(stream, &Reply::from(other_version(&request.version)));
            return false;
        }
        let other_settings = request
            .settings
            .is_some_and(|wanted| wanted != self.settings);
        let reply = self.session.as_mut().map_or_else(
            || Error::browser("browser_crashed", "the browser is closed").into(),
            |session| {
                if other_settings {
                    session.note(
                        "this session keeps the settings it started with; close it to change them",
                    );
                }
                session.handle(request.command)
            },
        );
        if close {
            // Answer only after everything is cleaned up.
            self.session = None;
            self.forget();
        }
        let _ = send(stream, &reply);
        close
    }

    fn forget(&self) {
        let _ = fs::remove_file(&self.files.socket);
        let _ = fs::remove_file(&self.files.profile);
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        self.session = None;
        self.forget();
    }
}

fn other_version(theirs: &str) -> Error {
    Error::browser(
        "version_mismatch",
        format!(
            "this session was started by saccade {VERSION}, but the command comes from {theirs} \
             version; close the session and open it again"
        ),
    )
}
