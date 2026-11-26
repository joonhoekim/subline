//! Restarting in place: the compositor execs its binary again in the same process, so the PID,
//! and with it the login session, its scope and greetd's child, stay. The new image gets the
//! command line and environment the first one started with, plus the Wayland display name to
//! take again. Clients lose their connection; session restore opens the apps again.

use std::{
    ffi::OsString,
    os::unix::{fs::MetadataExt, process::CommandExt},
    path::{Path, PathBuf},
    process::{Child, Command},
    sync::{Mutex, OnceLock},
    time::{Duration, Instant},
};

/// Set for the new image only: the Wayland display it takes again.
const RESTARTED: &str = "SUBLINE_RESTARTED";
/// Set for the new image only: the one before was locked, so this one starts locked.
const RESTARTED_LOCKED: &str = "SUBLINE_RESTARTED_LOCKED";
/// A drop that hangs must not keep the screen black: exec anyway past this.
const TEARDOWN_WAIT: Duration = Duration::from_secs(5);
const HELPERS_WAIT: Duration = Duration::from_secs(1);

struct Start {
    args: Vec<OsString>,
    env: Vec<(OsString, OsString)>,
    restarted: Option<OsString>,
    locked: bool,
    /// Descriptors the starter passed on, by number, device and inode: passed on again.
    inherited: Vec<(i32, u64, u64)>,
}

static START: OnceLock<Start> = OnceLock::new();
/// Processes that belong to this compositor (xwayland-satellite). They die with
/// it, but an exec is no death.
static HELPERS: Mutex<Vec<u32>> = Mutex::new(Vec::new());
/// A restart into another binary: exec'd instead of the one this image came from.
static INTO: Mutex<Option<PathBuf>> = Mutex::new(None);

/// Before anything changes the environment. Safety: while single-threaded.
pub unsafe fn remember() {
    let restarted = std::env::var_os(RESTARTED);
    let locked = std::env::var_os(RESTARTED_LOCKED).is_some();
    unsafe {
        std::env::remove_var(RESTARTED);
        std::env::remove_var(RESTARTED_LOCKED);
    }
    let inherited = open_fds()
        .into_iter()
        .filter_map(|fd| Some((fd, identity(fd)?)))
        .map(|(fd, (dev, ino))| (fd, dev, ino))
        .collect();
    let start = Start {
        args: std::env::args_os().collect(),
        env: std::env::vars_os().collect(),
        restarted,
        locked,
        inherited,
    };
    let _ = START.set(start);
}

/// The Wayland display the image before had, when this one is a restart.
pub fn restarted() -> Option<String> {
    START
        .get()?
        .restarted
        .as_ref()
        .map(|s| s.to_string_lossy().into_owned())
}

/// The image before was locked when it restarted.
pub fn restarted_locked() -> bool {
    START
        .get()
        .is_some_and(|s| s.restarted.is_some() && s.locked)
}

/// Spawns a helper that goes when the compositor does, restarts included.
pub fn helper(command: &mut Command) -> std::io::Result<Child> {
    let child = crate::launch::dies_with_us(command).spawn()?;
    HELPERS
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .push(child.id());
    Ok(child)
}

fn stop_helpers() {
    let pids = std::mem::take(&mut *HELPERS.lock().unwrap_or_else(|e| e.into_inner()));
    for &pid in &pids {
        unsafe { libc::kill(pid as i32, libc::SIGTERM) };
    }
    let deadline = Instant::now() + HELPERS_WAIT;
    let mut left = pids;
    while !left.is_empty() && Instant::now() < deadline {
        left.retain(
            |&pid| unsafe { libc::waitpid(pid as i32, std::ptr::null_mut(), libc::WNOHANG) } == 0,
        );
        std::thread::sleep(Duration::from_millis(10));
    }
    for pid in left {
        tracing::warn!(pid, "helper did not stop; killed");
        unsafe {
            libc::kill(pid as i32, libc::SIGKILL);
            libc::waitpid(pid as i32, std::ptr::null_mut(), 0);
        }
    }
}

/// A binary the session may restart into: an executable file at an absolute path, this user's or
/// root's, in a directory of theirs, neither writable by anyone else.
pub fn fitting(path: &Path) -> Result<PathBuf, String> {
    if !path.is_absolute() {
        return Err(format!("{}: not an absolute path", path.display()));
    }
    let file = path
        .canonicalize()
        .map_err(|e| format!("{}: {e}", path.display()))?;
    let me = unsafe { libc::geteuid() };
    let owned = |p: &Path, what: &str| -> Result<std::fs::Metadata, String> {
        let meta = std::fs::metadata(p).map_err(|e| format!("{}: {e}", p.display()))?;
        if meta.uid() != me && meta.uid() != 0 {
            return Err(format!("{}: the {what} is another user's", p.display()));
        }
        if meta.mode() & 0o022 != 0 {
            return Err(format!("{}: others may write the {what}", p.display()));
        }
        Ok(meta)
    };
    let meta = owned(&file, "file")?;
    if !meta.is_file() || meta.mode() & 0o111 == 0 {
        return Err(format!("{}: not an executable file", file.display()));
    }
    owned(file.parent().unwrap_or(Path::new("/")), "directory")?;
    Ok(file)
}

/// The installed binary: the file this process was started from, even when it has since been
/// replaced (the link then reads "… (deleted)"); the old image itself if nothing is there now.
/// A restart into another binary takes that one.
fn binary() -> PathBuf {
    if let Some(into) = INTO.lock().unwrap().clone() {
        return into;
    }
    let exe = PathBuf::from("/proc/self/exe");
    let Ok(link) = std::fs::read_link(&exe) else {
        return exe;
    };
    let path = PathBuf::from(
        link.to_string_lossy()
            .strip_suffix(" (deleted)")
            .map(OsString::from)
            .unwrap_or_else(|| link.clone().into_os_string()),
    );
    if path.is_file() { path } else { exe }
}

fn open_fds() -> Vec<i32> {
    std::fs::read_dir("/proc/self/fd")
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| e.file_name().to_str()?.parse().ok())
        .filter(|&fd| fd > 2)
        .collect()
}

fn identity(fd: i32) -> Option<(u64, u64)> {
    let mut stat = std::mem::MaybeUninit::<libc::stat>::uninit();
    (unsafe { libc::fstat(fd, stat.as_mut_ptr()) } == 0).then(|| {
        let stat = unsafe { stat.assume_init() };
        (stat.st_dev as u64, stat.st_ino as u64)
    })
}

/// Every descriptor of this image closes on exec (the seat, DRM, input, sockets, pipes); stdio
/// and what the starter passed stay as they came.
fn close_on_exec(inherited: &[(i32, u64, u64)]) {
    for fd in open_fds() {
        if identity(fd).is_some_and(|(dev, ino)| inherited.contains(&(fd, dev, ino))) {
            continue;
        }
        unsafe {
            let flags = libc::fcntl(fd, libc::F_GETFD);
            if flags >= 0 {
                libc::fcntl(fd, libc::F_SETFD, flags | libc::FD_CLOEXEC);
            }
        }
    }
}

fn exec(socket: &OsString, locked: bool) -> ! {
    let Some(start) = START.get() else {
        tracing::error!("restart: the start was not remembered");
        crate::log::flush();
        std::process::exit(1);
    };
    close_on_exec(&start.inherited);
    let binary = binary();
    tracing::info!(binary = %binary.display(), "restart: exec");
    let mut command = Command::new(&binary);
    if let Some(arg0) = start.args.first() {
        command.arg0(arg0);
    }
    command
        .args(start.args.iter().skip(1))
        .env_clear()
        .envs(start.env.iter().cloned())
        .env(RESTARTED, socket);
    if locked {
        command.env(RESTARTED_LOCKED, "1");
    }
    crate::log::flush();
    let err = command.exec();
    tracing::error!(%err, binary = %binary.display(), "restart: exec failed");
    crate::log::flush();
    std::process::exit(1);
}

/// After the loop stopped for a restart: helpers stop, everything else is dropped as at logout
/// (the seat is released, DRM master dropped, sockets removed), then the binary execs again.
pub fn run<T>(socket: OsString, locked: bool, teardown: T) -> !
where
    T: FnOnce(),
{
    stop_helpers();
    let late = socket.clone();
    std::thread::spawn(move || {
        std::thread::sleep(TEARDOWN_WAIT);
        tracing::error!("restart: teardown hangs; exec anyway");
        exec(&late, locked);
    });
    teardown();
    exec(&socket, locked);
}

/// Children of the image before (apps it launched) are this one's now, with nobody waiting on
/// them: reaped as they end.
pub fn adopt() {
    let me = std::process::id();
    let children: Vec<i32> = std::fs::read_dir("/proc")
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| e.file_name().to_str()?.parse::<i32>().ok())
        .filter(|&pid| {
            let stat = std::fs::read_to_string(format!("/proc/{pid}/stat")).unwrap_or_default();
            // The command name may hold spaces and parentheses; the fields follow the last ')'.
            stat.rsplit_once(')')
                .and_then(|(_, rest)| rest.split_whitespace().nth(1)?.parse::<u32>().ok())
                == Some(me)
        })
        .collect();
    if children.is_empty() {
        return;
    }
    tracing::info!(?children, "restart: adopted");
    let _ = std::thread::Builder::new()
        .name("adopted".into())
        .spawn(move || {
            let mut left = children;
            while !left.is_empty() {
                left.retain(
                    |&pid| unsafe { libc::waitpid(pid, std::ptr::null_mut(), libc::WNOHANG) } == 0,
                );
                std::thread::sleep(Duration::from_secs(1));
            }
        });
}

impl crate::state::Subline {
    /// The loop stops; main restarts once it has returned. The IPC reply goes out first.
    pub fn restart(&mut self) {
        tracing::info!("restart requested");
        self.session_save_now();
        self.power_undim();
        self.restart_requested = true;
        self.loop_signal.stop();
    }

    /// As `restart`, into `binary` if it fits (see `fitting`); otherwise nothing happens.
    pub fn restart_into(&mut self, binary: &Path) -> Result<(), String> {
        let binary = fitting(binary)?;
        tracing::info!(binary = %binary.display(), "restart into another binary");
        *INTO.lock().unwrap() = Some(binary);
        self.restart();
        Ok(())
    }
}
