//! Restarting in place: the compositor execs its binary again in the same process, so the PID,
//! and with it the login session, its scope and greetd's child, stay. The new image gets the
//! command line and environment the first one started with, plus the Wayland display name to
//! take again, the display's and the IPC's sockets, still listening, and what is carried over
//! in memory (`Carried`). Clients lose their connection; session restore opens the apps again,
//! but for those that connect again by themselves.

use std::{
    ffi::OsString,
    io::{Read, Seek, Write},
    os::{
        fd::{AsRawFd, FromRawFd, IntoRawFd, OwnedFd},
        unix::{fs::MetadataExt, process::CommandExt},
    },
    path::{Path, PathBuf},
    process::{Child, Command},
    sync::{Mutex, OnceLock},
    time::{Duration, Instant},
};

use crate::listening::{Kept, Passed};

/// Set for the new image only: the Wayland display it takes again.
const RESTARTED: &str = "SUBLINE_RESTARTED";
/// Set for the new image only: the sockets passed on listening, the display's then the IPC's,
/// each `<descriptor>:<device>:<inode of its file>` or `-`.
const RESTARTED_SOCKETS: &str = "SUBLINE_RESTARTED_SOCKETS";
/// Set for the new image only: the descriptor of the memory `Carried` is written in.
const RESTARTED_CARRIED: &str = "SUBLINE_RESTARTED_CARRIED";
/// More than a history of the longest texts a clipboard keeps; a descriptor named by hand
/// may be anything.
const CARRIED_MOST: u64 = 256 << 20;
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
    /// The sockets the image before passed on, each until it is taken.
    display: Mutex<Option<Passed>>,
    ipc: Mutex<Option<Passed>>,
    carried: Mutex<Option<OwnedFd>>,
}

/// What the image after a restart is given of this one's state, in memory only.
#[derive(Default, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct Carried {
    pub clipboard: crate::clipboard::Carried,
    /// The windows there were, each with its client's process: one that connects again by
    /// itself brings its windows back, and is not started again.
    pub windows: Vec<CarriedWindow>,
}

#[derive(serde::Serialize, serde::Deserialize)]
pub struct CarriedWindow {
    pub app_id: String,
    pub title: Option<String>,
    pub pid: u32,
}

/// The sockets a restart passes on.
pub struct Sockets {
    pub display: Option<Kept>,
    pub ipc: Option<Kept>,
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
    let sockets = std::env::var(RESTARTED_SOCKETS).unwrap_or_default();
    let carried = std::env::var(RESTARTED_CARRIED).unwrap_or_default();
    unsafe {
        std::env::remove_var(RESTARTED);
        std::env::remove_var(RESTARTED_SOCKETS);
        std::env::remove_var(RESTARTED_CARRIED);
        std::env::remove_var(RESTARTED_LOCKED);
    }
    let mut told = sockets.split(',').filter(|_| restarted.is_some());
    let display = told.next().and_then(|socket| passed(socket, None));
    let ipc = told
        .next()
        .and_then(|socket| passed(socket, display.as_ref().map(|d| d.fd.as_raw_fd())));
    let sockets = [&display, &ipc].map(|p| p.as_ref().map(|p| p.fd.as_raw_fd()));
    let carried = restarted
        .as_ref()
        .and_then(|_| carried.parse().ok())
        .filter(|fd| !sockets.contains(&Some(*fd)))
        .and_then(|fd| owned(fd, libc::S_IFREG));
    let ours = [
        sockets[0],
        sockets[1],
        carried.as_ref().map(AsRawFd::as_raw_fd),
    ];
    let inherited = open_fds()
        .into_iter()
        .filter(|fd| !ours.contains(&Some(*fd)))
        .filter_map(|fd| Some((fd, identity(fd)?)))
        .map(|(fd, (dev, ino))| (fd, dev, ino))
        .collect();
    let start = Start {
        args: std::env::args_os().collect(),
        env: std::env::vars_os().collect(),
        restarted,
        locked,
        inherited,
        display: Mutex::new(display),
        ipc: Mutex::new(ipc),
        carried: Mutex::new(carried),
    };
    let _ = START.set(start);
}

/// One socket of `RESTARTED_SOCKETS`, owned from here on and closed on exec like any other;
/// not the descriptor `taken`, which is owned already.
fn passed(socket: &str, taken: Option<i32>) -> Option<Passed> {
    let mut parts = socket.split(':');
    let fd: i32 = parts.next()?.parse().ok()?;
    if taken == Some(fd) {
        return None;
    }
    let file = (parts.next()?.parse().ok()?, parts.next()?.parse().ok()?);
    Some(Passed {
        fd: owned(fd, libc::S_IFSOCK)?,
        file,
    })
}

/// Descriptor `fd` the image before passed on, if it is open and of `kind` (a file type of
/// `st_mode`): owned from here on and closed on exec like any other.
fn owned(fd: i32, kind: libc::mode_t) -> Option<OwnedFd> {
    let mut stat = std::mem::MaybeUninit::<libc::stat>::uninit();
    // Safety: `stat` is valid to write; a number that is no descriptor fails.
    let is = fd > 2
        && unsafe { libc::fstat(fd, stat.as_mut_ptr()) } == 0
        && unsafe { stat.assume_init() }.st_mode & libc::S_IFMT == kind;
    if !is {
        return None;
    }
    // Safety: an open descriptor nothing else in this image owns: it starts with none.
    Some(unsafe {
        libc::fcntl(fd, libc::F_SETFD, libc::FD_CLOEXEC);
        OwnedFd::from_raw_fd(fd)
    })
}

/// What the image before carried over, once; nothing at a start that is no restart.
pub fn carried() -> Carried {
    let fd = START
        .get()
        .and_then(|start| start.carried.lock().ok()?.take());
    let Some(fd) = fd else {
        return Carried::default();
    };
    let mut file = std::fs::File::from(fd);
    let mut text = String::new();
    let read = file
        .rewind()
        .and_then(|()| file.take(CARRIED_MOST).read_to_string(&mut text))
        .map_err(|err| err.to_string())
        .and_then(|_| serde_json::from_str(&text).map_err(|err| err.to_string()));
    read.unwrap_or_else(|err| {
        tracing::warn!(err, "restart: what was carried over is not read");
        Carried::default()
    })
}

/// `carried` in memory no file names, for the image after this one.
fn carry(carried: &Carried) -> Option<OwnedFd> {
    // Safety: a valid name; the descriptor is this function's.
    let fd = unsafe { libc::memfd_create(c"subline-restart".as_ptr(), libc::MFD_CLOEXEC) };
    if fd < 0 {
        return None;
    }
    // Safety: just made, owned by nothing else.
    let mut file = std::fs::File::from(unsafe { OwnedFd::from_raw_fd(fd) });
    let text = serde_json::to_string(carried).ok()?;
    file.write_all(text.as_bytes()).ok()?;
    Some(file.into())
}

/// The Wayland display's socket the image before passed on, once.
pub fn passed_display() -> Option<Passed> {
    START.get()?.display.lock().ok()?.take()
}

/// The IPC socket the image before passed on, once.
pub fn passed_ipc() -> Option<Passed> {
    START.get()?.ipc.lock().ok()?.take()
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
        (stat.st_dev, stat.st_ino)
    })
}

/// Every descriptor of this image closes on exec (the seat, DRM, input, sockets, pipes); stdio,
/// what the starter passed and the sockets on their way (`passing`) stay as they came.
fn close_on_exec(inherited: &[(i32, u64, u64)], passing: &[i32]) {
    for fd in open_fds() {
        if passing.contains(&fd) {
            continue;
        }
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

/// Sockets on their way through an exec: their descriptors and what tells the new image of them.
#[derive(Clone)]
struct Passing {
    fds: Vec<i32>,
    paths: Vec<PathBuf>,
    told: String,
    /// The descriptor `Carried` is written in.
    carried: Option<i32>,
    /// The Wayland display's lock, let go by the exec.
    _lock: Option<std::sync::Arc<std::fs::File>>,
}

impl Passing {
    fn new(sockets: Sockets, carried: &Carried) -> Self {
        let carried = carry(carried).map(IntoRawFd::into_raw_fd);
        let mut passing = Self {
            fds: carried.into_iter().collect(),
            paths: Vec::new(),
            told: String::new(),
            carried,
            _lock: None,
        };
        let told: Vec<String> = [sockets.display, sockets.ipc]
            .into_iter()
            .map(|kept| match kept {
                Some(kept) => {
                    if let Some(lock) = kept.lock {
                        passing.paths.push(kept.path.with_extension("lock"));
                        passing._lock = Some(std::sync::Arc::new(lock));
                    }
                    let fd = kept.fd.into_raw_fd();
                    passing.fds.push(fd);
                    passing.paths.push(kept.path);
                    format!("{fd}:{}:{}", kept.file.0, kept.file.1)
                }
                None => "-".into(),
            })
            .collect();
        passing.told = told.join(",");
        passing
    }
}

fn exec(socket: &OsString, locked: bool, passing: &Passing) -> ! {
    let Some(start) = START.get() else {
        tracing::error!("restart: the start was not remembered");
        crate::log::flush();
        std::process::exit(1);
    };
    close_on_exec(&start.inherited, &passing.fds);
    for &fd in &passing.fds {
        // Safety: a descriptor this owns; only its close-on-exec flag changes.
        unsafe { libc::fcntl(fd, libc::F_SETFD, 0) };
    }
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
        .env(RESTARTED, socket)
        .env(RESTARTED_SOCKETS, &passing.told);
    if let Some(carried) = passing.carried {
        command.env(RESTARTED_CARRIED, carried.to_string());
    }
    if locked {
        command.env(RESTARTED_LOCKED, "1");
    }
    crate::log::flush();
    let err = command.exec();
    tracing::error!(%err, binary = %binary.display(), "restart: exec failed");
    for path in &passing.paths {
        let _ = std::fs::remove_file(path);
    }
    crate::log::flush();
    std::process::exit(1);
}

/// After the loop stopped for a restart: helpers stop, everything else is dropped as at logout
/// (the seat is released, DRM master dropped), then the binary execs again with `sockets` and
/// `carried`.
pub fn run<T>(socket: OsString, locked: bool, sockets: Sockets, carried: &Carried, teardown: T) -> !
where
    T: FnOnce(),
{
    stop_helpers();
    let passing = Passing::new(sockets, carried);
    let late = (socket.clone(), passing.clone());
    std::thread::spawn(move || {
        std::thread::sleep(TEARDOWN_WAIT);
        tracing::error!("restart: teardown hangs; exec anyway");
        exec(&late.0, locked, &late.1);
    });
    teardown();
    exec(&socket, locked, &passing);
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
    /// What the image after a restart is given of this one.
    pub fn carried(&self) -> Carried {
        Carried {
            clipboard: self.clipboard_carry(),
            windows: self
                .grids
                .windows()
                .filter_map(|window| {
                    Some(CarriedWindow {
                        app_id: crate::state::window_app_id(window)?,
                        title: crate::state::window_title(window),
                        pid: self.window_pid(window)?,
                    })
                })
                .collect(),
        }
    }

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
