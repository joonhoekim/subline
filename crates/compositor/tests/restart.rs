//! `restart`: a headless subline started from a copy of the binary execs itself again, in the
//! same process, after the copy was replaced as an install replaces it.

mod common;

use std::{
    fs,
    path::{Path, PathBuf},
    process::{Child, Command},
    sync::atomic::Ordering,
    time::{Duration, Instant},
};

use common::{client::TestWindow, wait_for};
use subline_ipc::{Request, Response, ShellState, Socket};

struct Instance {
    child: Child,
    dir: PathBuf,
    bin: PathBuf,
    wayland: PathBuf,
    ipc: PathBuf,
}

impl Instance {
    fn start(dir: &Path) -> Self {
        let bin = dir.join("bin/subline");
        // Held until the child runs: see `WRITING`.
        let writing = WRITING.lock().unwrap_or_else(|e| e.into_inner());
        copy_in(&bin);
        let log = fs::File::create(dir.join("log.txt")).unwrap();
        let child = Command::new(&bin)
            .args(["--headless=952x1520,1280x720", "--session"])
            .envs(common::isolated(dir))
            .env("XDG_DATA_HOME", dir)
            .env_remove("WAYLAND_DISPLAY")
            .env_remove("DISPLAY")
            .env_remove(subline_ipc::SOCKET_ENV)
            .env(
                "RUST_LOG",
                std::env::var("SUBLINE_TEST_LOG").unwrap_or_else(|_| "info".into()),
            )
            .stdout(log.try_clone().unwrap())
            .stderr(log)
            .spawn()
            .unwrap();
        drop(writing);
        let mut instance = Self {
            child,
            dir: dir.to_owned(),
            bin,
            wayland: PathBuf::new(),
            ipc: PathBuf::new(),
        };
        (instance.wayland, instance.ipc) = instance.sockets();
        instance.answering();
        instance
    }

    /// Up to its first answer: a fresh start under load may take longer than one reply's wait.
    fn answering(&mut self) {
        let deadline = Instant::now() + Duration::from_secs(30);
        while !matches!(
            self.try_send(&Request::Version),
            Some(Response::Version { .. })
        ) {
            assert!(
                self.child.try_wait().unwrap().is_none(),
                "subline exited:\n{}",
                self.log()
            );
            assert!(
                Instant::now() < deadline,
                "no first answer:\n{}",
                self.log()
            );
            std::thread::sleep(Duration::from_millis(50));
        }
    }

    /// Its sockets, once both are there: a start among others under load may take long.
    fn sockets(&mut self) -> (PathBuf, PathBuf) {
        let deadline = Instant::now() + Duration::from_secs(60);
        loop {
            assert!(
                self.child.try_wait().unwrap().is_none(),
                "subline exited:\n{}",
                self.log()
            );
            if let Some(sockets) = common::sockets(&self.dir) {
                return sockets;
            }
            assert!(Instant::now() < deadline, "no sockets:\n{}", self.log());
            std::thread::sleep(Duration::from_millis(20));
        }
    }

    fn log(&self) -> String {
        fs::read_to_string(self.dir.join("log.txt")).unwrap_or_default()
    }

    fn try_send(&self, request: &Request) -> Option<Response> {
        Socket::connect_to(&self.ipc).ok()?.send(request).ok()?.ok()
    }

    fn state(&self) -> ShellState {
        match self.try_send(&Request::State) {
            Some(Response::State(state)) => state,
            other => panic!("unexpected {other:?}"),
        }
    }

    fn apps(&self) -> Vec<Vec<String>> {
        self.state()
            .cells
            .iter()
            .map(|w| {
                w.tiles
                    .iter()
                    .map(|c| c.window.app_id.clone().unwrap_or_default())
                    .collect::<Vec<_>>()
            })
            .filter(|w| !w.is_empty())
            .collect()
    }

    fn exe(&self) -> String {
        fs::read_link(format!("/proc/{}/exe", self.child.id()))
            .unwrap()
            .to_string_lossy()
            .into_owned()
    }

    fn fds(&self) -> usize {
        fs::read_dir(format!("/proc/{}/fd", self.child.id()))
            .unwrap()
            .count()
    }

    /// Restarts it and waits for the new image to answer.
    fn restart(&mut self) {
        assert_eq!(
            self.try_send(&Request::Restart),
            Some(Response::Handled),
            "answered before it goes"
        );
        let deadline = Instant::now() + Duration::from_secs(20);
        loop {
            assert!(
                self.child.try_wait().unwrap().is_none(),
                "subline exited on restart:\n{}",
                self.log()
            );
            if matches!(
                self.try_send(&Request::Version),
                Some(Response::Version { .. })
            ) {
                break;
            }
            assert!(
                Instant::now() < deadline,
                "no answer after the restart:\n{}",
                self.log()
            );
            std::thread::sleep(Duration::from_millis(50));
        }
    }
}

impl Drop for Instance {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
        if !std::thread::panicking() {
            let _ = fs::remove_dir_all(&self.dir);
        }
    }
}

/// One test writes a binary or starts one at a time: a child forked while another test's copy
/// is open for writing holds that file open until it execs, and the copy cannot be run then.
static WRITING: std::sync::Mutex<()> = std::sync::Mutex::new(());

/// A new file in place, as `install` puts one: the running image's link then reads "(deleted)".
fn install(bin: &Path) {
    let _writing = WRITING.lock().unwrap_or_else(|e| e.into_inner());
    copy_in(bin);
}

fn copy_in(bin: &Path) {
    fs::create_dir_all(bin.parent().unwrap()).unwrap();
    let _ = fs::remove_file(bin);
    fs::copy(env!("CARGO_BIN_EXE_subline"), bin).unwrap();
    // Whatever the umask: the restart refuses a binary or directory others may write.
    use std::os::unix::fs::PermissionsExt;
    fs::set_permissions(bin, fs::Permissions::from_mode(0o755)).unwrap();
    fs::set_permissions(bin.parent().unwrap(), fs::Permissions::from_mode(0o755)).unwrap();
}

#[test]
fn a_restart_keeps_the_process_and_brings_the_windows_back() {
    let dir = PathBuf::from(format!("/tmp/sl-restart-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(dir.join("subline")).unwrap();
    fs::create_dir_all(dir.join("applications")).unwrap();
    fs::write(dir.join("subline/config.toml"), "version = 1\n").unwrap();
    for app in ["a", "b"] {
        fs::write(
            dir.join(format!("applications/test.{app}.desktop")),
            "[Desktop Entry]\nType=Application\nName=T\nExec=true\n",
        )
        .unwrap();
    }
    let mut sl = Instance::start(&dir);
    let pid = sl.child.id();
    let (wayland, ipc) = (sl.wayland.clone(), sl.ipc.clone());
    let fds = {
        sl.state();
        sl.fds()
    };

    // Away from the default (middle) cells: the panel's top left, the monitor's bottom right.
    sl.try_send(&Request::action(subline_ipc::Action::FocusDisplayRight));
    sl.try_send(&Request::cell(1, -1));
    sl.try_send(&Request::action(subline_ipc::Action::FocusDisplayLeft));
    sl.try_send(&Request::cell(-1, 1));
    let cells = |sl: &Instance| {
        sl.state()
            .displays
            .iter()
            .map(|d| d.cell)
            .collect::<Vec<_>>()
    };
    assert_eq!(cells(&sl), [common::at(-1, 1), common::at(1, -1)]);
    let mut windows = Vec::new();
    for (n, app) in ["test.a", "test.b"].into_iter().enumerate() {
        windows.push(TestWindow::open(&sl.wayland, app, 0xff303030));
        wait_for(app, || (sl.apps().concat().len() == n + 1).then_some(()));
    }
    let before = sl.apps();

    install(&sl.bin);
    assert!(sl.exe().ends_with(" (deleted)"), "{}", sl.exe());
    sl.restart();
    // Saved at once, not a second later as a change is.
    let saved = fs::read_to_string(dir.join("subline/session.json")).unwrap();
    assert!(
        saved.contains("test.a") && saved.contains("test.b"),
        "{saved}"
    );
    assert_eq!(sl.child.id(), pid);
    assert_eq!(sl.exe(), sl.bin.to_string_lossy(), "the replaced file runs");
    assert_eq!(
        sl.sockets(),
        (wayland.clone(), ipc.clone()),
        "the same display and IPC socket"
    );
    let log = sl.log();
    assert!(log.contains("restarted"), "{log}");
    assert!(
        sl.fds() <= fds + 3,
        "descriptors leaked across exec: {} before, {} after",
        fds,
        sl.fds()
    );
    drop(windows);

    // A tile waits at once where each window was, and its app is started again; the windows
    // go back into them, whatever the order.
    let coming = |sl: &Instance| {
        sl.state()
            .cells
            .iter()
            .flat_map(|c| &c.tiles)
            .filter(|t| t.coming)
            .count()
    };
    assert_eq!(sl.apps(), before);
    assert_eq!(coming(&sl), 2);
    let windows: Vec<TestWindow> = ["test.b", "test.a"]
        .into_iter()
        .map(|app| TestWindow::open(&wayland, app, 0xff303030))
        .collect();
    for w in &windows {
        wait_for("drawn again", || {
            (w.drawn_width.load(Ordering::Relaxed) > 0).then_some(())
        });
    }
    wait_for("the arrangement back", || {
        (sl.apps() == before && coming(&sl) == 0).then_some(())
    });
    assert_eq!(
        cells(&sl),
        [common::at(-1, 1), common::at(1, -1)],
        "each display on the cell it was on, whatever grid.start says"
    );
    drop(windows);

    // Again: the new image restarts as the first did.
    sl.restart();
    assert_eq!(sl.sockets(), (wayland, ipc));
    assert!(
        sl.fds() <= fds + 3,
        "descriptors leaked across two execs: {} before, {} after",
        fds,
        sl.fds()
    );
}

/// The file a path names.
fn file(path: &Path) -> (u64, u64) {
    use std::os::unix::fs::MetadataExt;
    let meta = fs::symlink_metadata(path).unwrap();
    (meta.dev(), meta.ino())
}

#[test]
fn a_restart_passes_its_sockets_on_listening() {
    use std::{
        io::{BufRead, BufReader, ErrorKind, Write},
        os::{
            fd::AsRawFd,
            unix::{fs::OpenOptionsExt, net::UnixStream},
        },
    };

    let dir = PathBuf::from(format!("/tmp/sl-restart-sockets-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(dir.join("subline")).unwrap();
    fs::write(dir.join("subline/config.toml"), "version = 1\n").unwrap();
    let mut sl = Instance::start(&dir);
    let (wayland, ipc) = (sl.wayland.clone(), sl.ipc.clone());
    let files = [file(&wayland), file(&ipc)];
    // What a container that mounted the socket has: the file, whatever its name comes to mean.
    let held = fs::File::options()
        .read(true)
        .custom_flags(libc::O_PATH)
        .open(&wayland)
        .unwrap();
    // Held too, so that a socket bound again could not come to the same inode.
    let _ipc_held = fs::File::options()
        .read(true)
        .custom_flags(libc::O_PATH)
        .open(&ipc)
        .unwrap();
    let mounted = PathBuf::from(format!(
        "/proc/{}/fd/{}",
        std::process::id(),
        held.as_raw_fd()
    ));

    assert_eq!(
        sl.try_send(&Request::Restart),
        Some(Response::Handled),
        "answered before it goes"
    );
    // Whoever connects from here on waits for the new image: nobody is refused, and nobody is
    // taken by the image that goes.
    let early = TestWindow::open(&wayland, "test.early", 0xff303030);
    let mut asked = UnixStream::connect(&ipc).expect("the IPC socket listens through the restart");
    let mut line = serde_json::to_string(&Request::Version).unwrap();
    line.push('\n');
    asked.write_all(line.as_bytes()).unwrap();
    asked
        .set_read_timeout(Some(Duration::from_millis(200)))
        .unwrap();
    let mut answers = BufReader::new(asked);
    let mut answer = String::new();
    let deadline = Instant::now() + Duration::from_secs(60);
    loop {
        assert!(
            Instant::now() < deadline,
            "no answer after the restart:\n{}",
            sl.log()
        );
        match answers.read_line(&mut answer) {
            Ok(0) => panic!(
                "the first connection after the restart was dropped:\n{}",
                sl.log()
            ),
            Ok(_) => break,
            Err(err) if matches!(err.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut) => {
                assert!(
                    sl.child.try_wait().unwrap().is_none(),
                    "subline exited on restart:\n{}",
                    sl.log()
                );
            }
            Err(err) => panic!("{err}:\n{}", sl.log()),
        }
    }
    assert!(answer.contains("compositor"), "{answer}");
    wait_for("the window that came during the restart", || {
        (early.drawn_width.load(Ordering::Relaxed) > 0).then_some(())
    });

    assert_eq!([file(&wayland), file(&ipc)], files, "the same files");
    let through = TestWindow::open(&mounted, "test.mounted", 0xff303030);
    wait_for("a window through the file held since before", || {
        (through.drawn_width.load(Ordering::Relaxed) > 0).then_some(())
    });

    // Again: the new image passes on what it was passed.
    sl.restart();
    assert_eq!([file(&wayland), file(&ipc)], files, "the same files twice");
    let again = TestWindow::open(&mounted, "test.again", 0xff303030);
    wait_for("a window through the held file after two restarts", || {
        (again.drawn_width.load(Ordering::Relaxed) > 0).then_some(())
    });
}

#[test]
fn a_process_that_connects_again_brings_its_window_back_and_is_not_started() {
    let dir = PathBuf::from(format!("/tmp/sl-restart-back-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(dir.join("subline")).unwrap();
    fs::create_dir_all(dir.join("applications")).unwrap();
    fs::write(dir.join("subline/config.toml"), "version = 1\n").unwrap();
    let started = dir.join("started");
    fs::write(
        dir.join("applications/test.a.desktop"),
        format!(
            "[Desktop Entry]\nType=Application\nName=T\nExec=touch {}\n",
            started.display()
        ),
    )
    .unwrap();
    let mut sl = Instance::start(&dir);
    let wayland = sl.wayland.clone();
    let before = TestWindow::open(&wayland, "test.a", 0xff303030);
    wait_for("test.a", || (sl.apps().concat().len() == 1).then_some(()));

    assert_eq!(
        sl.try_send(&Request::Restart),
        Some(Response::Handled),
        "answered before it goes"
    );
    // This process had the window and connects again before the new image lets anyone in, as
    // an app that reconnects does: its window is waited for, and its command is not run.
    let again = TestWindow::open(&wayland, "test.a", 0xff303030);
    wait_for("the window back in its tile", || {
        sl.child.try_wait().unwrap().is_none().then_some(())?;
        let state = sl.try_send(&Request::State)?;
        let Response::State(state) = state else {
            return None;
        };
        let tiles: Vec<_> = state.cells.iter().flat_map(|c| &c.tiles).collect();
        (tiles.len() == 1 && !tiles[0].coming).then_some(())
    });
    wait_for("drawn again", || {
        (again.drawn_width.load(Ordering::Relaxed) > 0).then_some(())
    });
    let log = sl.log();
    assert!(log.contains("restore: its process came back"), "{log}");
    assert!(!started.exists(), "the app was started again:\n{log}");
    drop(before);
}

#[test]
fn a_process_that_connects_again_and_ends_before_its_window_is_started() {
    let dir = PathBuf::from(format!("/tmp/sl-restart-ended-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(dir.join("subline")).unwrap();
    fs::create_dir_all(dir.join("applications")).unwrap();
    fs::write(dir.join("subline/config.toml"), "version = 1\n").unwrap();
    let started = dir.join("started");
    fs::write(
        dir.join("applications/test.a.desktop"),
        format!(
            "[Desktop Entry]\nType=Application\nName=T\nExec=touch {}\n",
            started.display()
        ),
    )
    .unwrap();
    let sl = Instance::start(&dir);
    let mut client = Returning::start(&sl.wayland);
    wait_for("test.a", || (sl.apps().concat().len() == 1).then_some(()));

    assert_eq!(
        sl.try_send(&Request::Restart),
        Some(Response::Handled),
        "answered before it goes"
    );
    // It connects again before the new image lets anyone in, then ends with no window, as an
    // Electron app does: its window is started as at login.
    client.connect();
    wait_for("its process taken as back", || {
        sl.log()
            .contains("restore: its process came back")
            .then_some(())
    });
    assert!(!started.exists(), "started while its process lives");
    client.end();
    wait_for("the app started", || started.exists().then_some(()));
    let log = sl.log();
    assert!(
        log.contains("restore: its process ended before its windows came"),
        "{log}"
    );
}

/// A client in a process of its own (`returning_client`): a process connecting again is told
/// by its pid, which the test's own windows share.
struct Returning(Child);

impl Returning {
    /// With its window of `test.a` drawn.
    fn start(wayland: &Path) -> Self {
        let child = Command::new(std::env::current_exe().unwrap())
            .args(["returning_client", "--exact", "--ignored", "--nocapture"])
            .env(RETURNING_WAYLAND, wayland)
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::null())
            .spawn()
            .unwrap();
        let mut client = Self(child);
        client.told("drawn");
        client
    }

    fn told(&mut self, what: &str) {
        use std::io::BufRead;
        let out = self.0.stdout.as_mut().unwrap();
        let mut lines = std::io::BufReader::new(out).lines();
        assert!(
            lines.any(|l| l.is_ok_and(|l| l == what)),
            "the client ended before {what}"
        );
    }

    /// Connects once more, with no window.
    fn connect(&mut self) {
        use std::io::Write;
        writeln!(self.0.stdin.as_mut().unwrap(), "connect").unwrap();
        self.told("connected");
    }

    fn end(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

impl Drop for Returning {
    fn drop(&mut self) {
        self.end();
    }
}

const RETURNING_WAYLAND: &str = "SUBLINE_TEST_RETURNING_WAYLAND";

/// `Returning`'s process: run by that test, it does nothing on its own.
#[test]
#[ignore = "a client that another test runs"]
fn returning_client() {
    use std::io::BufRead;
    let Some(wayland) = std::env::var_os(RETURNING_WAYLAND) else {
        return;
    };
    let wayland = PathBuf::from(wayland);
    let window = TestWindow::open(&wayland, "test.a", 0xff303030);
    wait_for("drawn", || {
        (window.drawn_width.load(Ordering::Relaxed) > 0).then_some(())
    });
    println!("drawn");
    let mut line = String::new();
    std::io::stdin().lock().read_line(&mut line).unwrap();
    let _again = std::os::unix::net::UnixStream::connect(&wayland).unwrap();
    println!("connected");
    loop {
        std::thread::park();
    }
}

#[test]
fn the_clipboard_and_its_history_go_through_a_restart() {
    let on_path = |tool: &str| {
        std::env::var_os("PATH")
            .is_some_and(|path| std::env::split_paths(&path).any(|dir| dir.join(tool).is_file()))
    };
    if !on_path("wl-copy") || !on_path("wl-paste") {
        common::skipped("no wl-copy and wl-paste");
        return;
    }
    let dir = PathBuf::from(format!("/tmp/sl-restart-clip-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(dir.join("subline")).unwrap();
    fs::write(dir.join("subline/config.toml"), "version = 1\n").unwrap();
    let mut sl = Instance::start(&dir);
    let texts = |sl: &Instance| match sl.try_send(&Request::ClipboardList) {
        Some(Response::Clipboard(entries)) => {
            Some(entries.into_iter().map(|e| e.text).collect::<Vec<_>>())
        }
        _ => None,
    };
    let copy = |text: &str| {
        let status = Command::new("wl-copy")
            .arg(text)
            .env("WAYLAND_DISPLAY", &sl.wayland)
            .status()
            .unwrap();
        assert!(status.success());
    };
    copy("older");
    wait_for("older", || (texts(&sl)? == ["older"]).then_some(()));
    copy("newer");
    wait_for("newer", || {
        (texts(&sl)? == ["newer", "older"]).then_some(())
    });

    sl.restart();
    assert_eq!(texts(&sl).unwrap(), ["newer", "older"]);
    // wl-copy, which held it, went with the restart: the shell holds it now.
    let pasted = Command::new("wl-paste")
        .arg("--no-newline")
        .env("WAYLAND_DISPLAY", &sl.wayland)
        .output()
        .unwrap();
    assert_eq!(String::from_utf8_lossy(&pasted.stdout), "newer");
}

#[test]
fn a_locked_session_comes_back_locked() {
    let dir = PathBuf::from(format!("/tmp/sl-restart-lock-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(dir.join("subline")).unwrap();
    let mut sl = Instance::start(&dir);
    assert_eq!(
        sl.try_send(&Request::action(subline_ipc::Action::Lock)),
        Some(Response::Handled)
    );
    wait_for("locked", || sl.state().locked.then_some(()));
    sl.restart();
    sl.sockets();
    let s = wait_for("locked again", || {
        Some(sl.state()).filter(|s| s.locked && s.power.lock == "locked")
    });
    assert_eq!(s.power.holder.as_deref(), Some("own"));

    // Unlocked, the next restart comes back unlocked (the lock is taken before the first answer).
    assert_eq!(
        sl.try_send(&Request::Power(subline_ipc::PowerHook::Unlock)),
        Some(Response::Handled)
    );
    wait_for("unlocked", || (!sl.state().locked).then_some(()));
    sl.restart();
    sl.sockets();
    assert!(!sl.state().locked);
}

/// A binary elsewhere runs instead, for good; one that others could have written, or that is
/// not there, is refused and nothing happens.
#[test]
fn a_restart_goes_into_another_binary_that_fits() {
    use std::os::unix::fs::PermissionsExt;

    let dir = PathBuf::from(format!("/tmp/sl-restart-into-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(dir.join("subline")).unwrap();
    let mut sl = Instance::start(&dir);
    let pid = sl.child.id();
    let send = |sl: &Instance, binary: &Path| {
        Socket::connect_to(&sl.ipc)
            .unwrap()
            .send(&Request::RestartInto {
                binary: binary.to_owned(),
            })
            .unwrap()
    };

    let loose = dir.join("loose/subline");
    install(&loose);
    fs::set_permissions(&loose, fs::Permissions::from_mode(0o777)).unwrap();
    for refused in [
        loose.as_path(),
        Path::new("relative/subline"),
        &dir.join("missing"),
    ] {
        let answer = send(&sl, refused);
        assert!(answer.is_err(), "{} was taken", refused.display());
    }
    sl.state();
    assert_eq!(sl.exe(), sl.bin.to_string_lossy(), "nothing happened");

    let other = dir.join("dev/subline");
    install(&other);
    assert_eq!(
        send(&sl, &other),
        Ok(Response::Handled),
        "answered before it goes"
    );
    wait_for("the new image", || {
        assert!(
            sl.child.try_wait().unwrap().is_none(),
            "subline exited on restart:\n{}",
            sl.log()
        );
        matches!(
            sl.try_send(&Request::Version),
            Some(Response::Version { .. })
        )
        .then_some(())
    });
    assert_eq!(sl.child.id(), pid);
    assert_eq!(sl.exe(), other.to_string_lossy());

    // A restart without a binary keeps the one it went into.
    sl.restart();
    assert_eq!(sl.exe(), other.to_string_lossy());
}
