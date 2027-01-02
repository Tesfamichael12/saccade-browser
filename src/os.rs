//! Everything that Windows does in another way than Linux and macOS.

pub(crate) use system::{
    BROWSER_PLACES, Group, LOCK_NAME, Listener, Stream, background, listen, make_private,
    private_folder, private_temp, start_browser, version_of,
};

use std::io::{PipeReader, PipeWriter};
use std::process::Child;

/// A browser that was just started, and the private pipes to it.
pub(crate) struct Started {
    pub(crate) child: Child,
    pub(crate) group: Group,
    pub(crate) answers: PipeReader,
    pub(crate) commands: PipeWriter,
}

#[cfg(unix)]
mod system {
    use std::fs;
    use std::io;
    use std::os::fd::OwnedFd;
    use std::os::unix::fs::{DirBuilderExt as _, MetadataExt as _, PermissionsExt as _};
    pub(crate) use std::os::unix::net::{UnixListener as Listener, UnixStream as Stream};
    use std::os::unix::process::CommandExt as _;
    use std::path::{Path, PathBuf};
    use std::process::{Child, Command};

    use command_fds::{CommandFdExt as _, FdMapping};
    use nix::sys::signal::{Signal, killpg};
    use nix::unistd::Pid;
    use tempfile::TempDir;

    use super::Started;

    /// Where browsers are, when they are not in `PATH`: a variable with a folder, and the rest.
    pub(crate) const BROWSER_PLACES: [(&str, &str); 0] = [];
    /// Chrome keeps this in its profile as long as it runs.
    pub(crate) const LOCK_NAME: &str = "SingletonLock";
    /// Longest path in which Chrome can still make its socket of at most 108 characters.
    const MAX_TEMP_PATH: usize = 60;

    /// The browser and its helpers. The browser leads its own group of processes.
    pub(crate) struct Group(i32);

    impl Group {
        /// End everything that still runs, when the browser did not close by itself.
        pub(crate) fn kill(&self) {
            let _ = killpg(Pid::from_raw(self.0), Signal::SIGKILL);
        }

        /// The browser has closed by itself, and its helpers follow it.
        #[expect(clippy::unused_self, reason = "the Windows version needs it")]
        pub(crate) fn closed(&self) {}
    }

    /// Start a browser with a private pipe, which no other program can open.
    pub(crate) fn start_browser(mut command: Command, profile: &Path) -> io::Result<Started> {
        let (commands_out, commands) = io::pipe()?;
        let (answers, answers_in) = io::pipe()?;
        // Chrome keeps a folder there and leaves it behind when it is killed. Inside the profile, it is
        // deleted with the profile. It holds a socket, and the path of a socket must be short.
        if profile.as_os_str().len() <= MAX_TEMP_PATH {
            command.env("TMPDIR", profile);
        }
        let mapping = |parent_fd, child_fd| FdMapping {
            parent_fd,
            child_fd,
        };
        command
            .fd_mappings(vec![
                mapping(OwnedFd::from(commands_out), 3),
                mapping(OwnedFd::from(answers_in), 4),
            ])
            .map_err(|_| io::Error::other("the pipes could not be prepared"))?;
        // Ctrl+C in a terminal reaches the whole group. We want to close the browser ourselves.
        command.process_group(0);
        let child = command.spawn()?;
        drop(command); // Closes our copies of the browser's pipe ends.
        Ok(Started {
            group: Group(group_of(&child)?),
            child,
            answers,
            commands,
        })
    }

    fn group_of(child: &Child) -> io::Result<i32> {
        i32::try_from(child.id()).map_err(io::Error::other)
    }

    /// Prepare a program that stays when this one ends. Ctrl+C in the terminal must not reach it.
    pub(crate) fn background(command: &mut Command) -> io::Result<()> {
        command.process_group(0);
        Ok(())
    }

    /// The folder for sessions, when the user has not chosen one.
    pub(crate) fn private_folder() -> Option<PathBuf> {
        if let Some(runtime) = std::env::var_os("XDG_RUNTIME_DIR") {
            return Some(Path::new(&runtime).join("saccade"));
        }
        std::env::var_os("HOME").map(|home| Path::new(&home).join(".saccade/run"))
    }

    /// Make a folder for the current user. Returns false when others can open it.
    pub(crate) fn make_private(folder: &Path) -> io::Result<bool> {
        fs::DirBuilder::new()
            .recursive(true)
            .mode(0o700)
            .create(folder)?;
        Ok(fs::metadata(folder)?.mode() & 0o077 == 0)
    }

    /// A socket that only the current user can use.
    pub(crate) fn listen(path: &Path) -> io::Result<Listener> {
        let listener = Listener::bind(path)?;
        fs::set_permissions(path, fs::Permissions::from_mode(0o600))?;
        Ok(listener)
    }

    /// A temporary folder that only the current user may open.
    pub(crate) fn private_temp(prefix: &str) -> io::Result<TempDir> {
        tempfile::Builder::new()
            .prefix(prefix)
            .permissions(fs::Permissions::from_mode(0o700))
            .tempdir()
    }

    /// The version that a browser program reports.
    pub(crate) fn version_of(program: &Path) -> Option<String> {
        let output = Command::new(program).arg("--version").output().ok()?;
        let text = String::from_utf8(output.stdout).ok()?;
        output.status.success().then(|| text.trim().to_owned())
    }
}

/// The only place with `unsafe` code. Rust has no safe way yet to choose what another program
/// inherits, or to end a program together with its helpers.
#[cfg(windows)]
#[allow(unsafe_code)]
mod system {
    use std::ffi::c_void;
    use std::fs;
    use std::io;
    use std::os::windows::io::{AsRawHandle, FromRawHandle as _, OwnedHandle};
    use std::os::windows::process::CommandExt as _;
    use std::path::{Path, PathBuf};
    use std::process::Command;
    use std::sync::{Mutex, PoisonError};

    use tempfile::TempDir;
    pub(crate) use uds_windows::{UnixListener as Listener, UnixStream as Stream};
    use windows_sys::Win32::Foundation::{HANDLE_FLAG_INHERIT, SetHandleInformation};
    use windows_sys::Win32::System::JobObjects::{
        AssignProcessToJobObject, CreateJobObjectW, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
        JOBOBJECT_EXTENDED_LIMIT_INFORMATION, JobObjectExtendedLimitInformation,
        SetInformationJobObject, TerminateJobObject,
    };
    use windows_sys::Win32::System::Threading::CREATE_NO_WINDOW;

    use super::Started;

    /// Where browsers are: a variable with a folder, and the rest. Edge is on every Windows computer.
    pub(crate) const BROWSER_PLACES: [(&str, &str); 7] = [
        ("ProgramFiles", r"Google\Chrome\Application\chrome.exe"),
        ("ProgramFiles(x86)", r"Google\Chrome\Application\chrome.exe"),
        ("LOCALAPPDATA", r"Google\Chrome\Application\chrome.exe"),
        ("LOCALAPPDATA", r"Chromium\Application\chrome.exe"),
        (
            "ProgramFiles(x86)",
            r"Microsoft\Edge\Application\msedge.exe",
        ),
        ("ProgramFiles", r"Microsoft\Edge\Application\msedge.exe"),
        ("LOCALAPPDATA", r"Microsoft\Edge\Application\msedge.exe"),
    ];
    /// Chrome keeps this in its profile as long as it runs.
    pub(crate) const LOCK_NAME: &str = "lockfile";

    /// The browser and its helpers. Windows ends all of them when this is closed, also when our own
    /// program crashes.
    pub(crate) struct Group(OwnedHandle);

    impl Group {
        fn new() -> io::Result<Self> {
            // SAFETY: both arguments may be null. The result is checked before it is used.
            let job = unsafe { CreateJobObjectW(std::ptr::null(), std::ptr::null()) };
            if job.is_null() {
                return Err(io::Error::last_os_error());
            }
            // SAFETY: the handle is valid, and nobody else owns it.
            let group = Self(unsafe { OwnedHandle::from_raw_handle(job) });
            let mut limits = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
            limits.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
            let size = u32::try_from(size_of_val(&limits)).map_err(io::Error::other)?;
            // SAFETY: the pointer and the size describe `limits`, which lives until after the call.
            checked(unsafe {
                SetInformationJobObject(
                    group.0.as_raw_handle(),
                    JobObjectExtendedLimitInformation,
                    (&raw const limits).cast::<c_void>(),
                    size,
                )
            })?;
            Ok(group)
        }

        fn add(&self, process: &impl AsRawHandle) -> io::Result<()> {
            // SAFETY: both handles are open as long as their owners are borrowed.
            checked(unsafe {
                AssignProcessToJobObject(self.0.as_raw_handle(), process.as_raw_handle())
            })
        }

        /// End everything that still runs.
        pub(crate) fn kill(&self) {
            // SAFETY: the handle is open as long as `self` lives.
            let _ = unsafe { TerminateJobObject(self.0.as_raw_handle(), 1) };
        }

        /// The browser has closed by itself. A helper that stays would keep files of the profile open,
        /// and Windows cannot delete open files.
        pub(crate) fn closed(&self) {
            self.kill();
        }
    }

    fn checked(result: i32) -> io::Result<()> {
        if result == 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(())
    }

    /// Choose whether programs that we start receive this handle.
    fn share(handle: &impl AsRawHandle, yes: bool) -> io::Result<()> {
        let flag = if yes { HANDLE_FLAG_INHERIT } else { 0 };
        // SAFETY: the handle is open as long as its owner is borrowed.
        checked(unsafe { SetHandleInformation(handle.as_raw_handle(), HANDLE_FLAG_INHERIT, flag) })
    }

    /// Our own input and output must not reach programs that live longer than we do. Otherwise, whoever
    /// reads our output would wait for them.
    fn keep_own_output() {
        // A program without input or output has nothing to keep.
        let _ = share(&io::stdin(), false);
        let _ = share(&io::stdout(), false);
        let _ = share(&io::stderr(), false);
    }

    /// Start a browser with a private pipe, which no other program can open.
    pub(crate) fn start_browser(mut command: Command, profile: &Path) -> io::Result<Started> {
        // Another browser that starts at the same time would also receive these pipe ends.
        static ONE_AT_A_TIME: Mutex<()> = Mutex::new(());
        let _turn = ONE_AT_A_TIME.lock().unwrap_or_else(PoisonError::into_inner);
        keep_own_output();
        let (commands_out, commands) = io::pipe()?;
        let (answers, answers_in) = io::pipe()?;
        share(&commands_out, true)?;
        share(&answers_in, true)?;
        command.arg(format!(
            "--remote-debugging-io-pipes={},{}",
            commands_out.as_raw_handle().addr(),
            answers_in.as_raw_handle().addr()
        ));
        // Edge would start a second time and lose the pipes.
        command.arg("--edge-skip-compat-layer-relaunch");
        command.env("TEMP", profile).env("TMP", profile);
        let group = Group::new()?;
        let mut child = command.spawn()?;
        if let Err(problem) = group.add(&child) {
            let _ = child.kill();
            return Err(problem);
        }
        Ok(Started {
            child,
            group,
            answers,
            commands,
        })
    }

    /// Prepare a program that stays when this one ends. Closing the terminal must not end it.
    pub(crate) fn background(command: &mut Command) -> io::Result<()> {
        keep_own_output();
        command.creation_flags(CREATE_NO_WINDOW);
        Ok(())
    }

    /// The folder for sessions, when the user has not chosen one.
    pub(crate) fn private_folder() -> Option<PathBuf> {
        std::env::var_os("LOCALAPPDATA").map(|data| Path::new(&data).join(r"saccade\run"))
    }

    /// Make a folder. In the user's own folders, Windows keeps other users out by itself.
    pub(crate) fn make_private(folder: &Path) -> io::Result<bool> {
        fs::create_dir_all(folder)?;
        Ok(true)
    }

    /// A socket. Whoever cannot write to its folder cannot use it.
    pub(crate) fn listen(path: &Path) -> io::Result<Listener> {
        Listener::bind(path)
    }

    /// A temporary folder. It is inside the user's own folder.
    pub(crate) fn private_temp(prefix: &str) -> io::Result<TempDir> {
        tempfile::Builder::new().prefix(prefix).tempdir()
    }

    /// The version of a browser. On Windows it does not print one. Its files are in a folder with the
    /// version as its name.
    pub(crate) fn version_of(program: &Path) -> Option<String> {
        let parts = |name: &str| -> Option<Vec<u32>> {
            let parts: Vec<u32> = name
                .split('.')
                .map(|part| part.parse().ok())
                .collect::<Option<_>>()?;
            (parts.len() == 4).then_some(parts)
        };
        let newest = fs::read_dir(program.parent()?)
            .ok()?
            .flatten()
            .filter_map(|entry| entry.file_name().to_str().and_then(parts))
            .max()?;
        let name = match program.file_stem()?.to_str()? {
            "msedge" => "Microsoft Edge",
            _ => "Google Chrome",
        };
        let version: Vec<String> = newest.iter().map(u32::to_string).collect();
        Some(format!("{name} {}", version.join(".")))
    }
}
