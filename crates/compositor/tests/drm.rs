//! The DRM check: a real `subline --drm` on a virtual card (vkms) and a seat of its own, made by
//! tools/drm-check.sh, which sets the variables below. Without them every test here passes at
//! once. Each test starts the compositor anew with Virtual-1 (the "panel") plugged in and
//! Virtual-2 and -3 (monitors) out, and checks through IPC, Wayland clients, uinput devices on
//! the check seat and the kernel's own account of the atomic state (debugfs, through sudo).

mod common;

use std::{
    collections::BTreeMap,
    fs,
    io::{BufRead, BufReader, Write},
    path::{Path, PathBuf},
    process::{Child, ChildStdin, ChildStdout, Command, Stdio},
    sync::{
        Mutex,
        atomic::{AtomicU32, Ordering},
    },
    time::{Duration, Instant},
};

use common::{Bus, client::TestWindow, wait_for};
use subline_ipc::{
    InputDevice, OutputChange, OutputInfo, PerfCommand, PerfStatus, Request, Response, ShellState,
    Socket,
};

const SEAT: &str = "seat-subline-check";

/// One card: one test at a time.
static CARD: Mutex<()> = Mutex::new(());

struct Setup {
    card: PathBuf,
    configfs: PathBuf,
    out: Option<PathBuf>,
}

fn setup() -> Option<Setup> {
    let card = PathBuf::from(std::env::var_os("SUBLINE_DRM_CHECK_CARD")?);
    let configfs = PathBuf::from(std::env::var_os("SUBLINE_DRM_CHECK_CONFIGFS")?);
    let out = std::env::var_os("SUBLINE_DRM_CHECK_OUT").map(PathBuf::from);
    Some(Setup {
        card,
        configfs,
        out,
    })
}

/// Runs `test` with the card to itself, or passes when there is no card.
fn with_card(name: &str, test: impl FnOnce(&Setup)) {
    let Some(setup) = setup() else {
        common::skipped(&format!(
            "{name}: no SUBLINE_DRM_CHECK_CARD (tools/drm-check.sh gives one)"
        ));
        return;
    };
    let _card = CARD.lock().unwrap_or_else(|e| e.into_inner());
    for n in 1..=3 {
        plug(&setup, n, n == 1);
    }
    test(&setup);
}

/// A line for the report, under the test's name.
fn note(setup: &Setup, line: &str) {
    eprintln!("{line}");
    if let Some(out) = &setup.out {
        let mut file = fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(out.join("notes.md"))
            .unwrap();
        writeln!(file, "- {line}").unwrap();
    }
}

/// Connector `n` (Virtual-n) in or out, as a cable would.
fn plug(setup: &Setup, n: u32, connected: bool) {
    fs::write(
        setup.configfs.join(format!("connectors/n{n}/status")),
        if connected { "1" } else { "2" },
    )
    .unwrap();
}

fn subline_check() -> PathBuf {
    std::env::var_os("SUBLINE_CHECK_BIN")
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/debug/subline-check")
        })
}

struct Drm {
    child: Child,
    _bus: Bus,
    dir: PathBuf,
    keep: bool,
    pub wayland: PathBuf,
    pub ipc: PathBuf,
}

impl Drm {
    fn start(setup: &Setup) -> Self {
        Self::start_in(setup, None, None)
    }

    /// In `dir` (the settings and displays.toml of a run before), with `config` as the settings.
    fn start_in(setup: &Setup, dir: Option<PathBuf>, config: Option<&str>) -> Self {
        static N: AtomicU32 = AtomicU32::new(0);
        let keep = dir.is_some();
        let dir = dir.unwrap_or_else(|| {
            let dir = std::env::temp_dir().join(format!(
                "sl-drm-{}-{}",
                std::process::id(),
                N.fetch_add(1, Ordering::Relaxed)
            ));
            let _ = fs::remove_dir_all(&dir);
            fs::create_dir_all(dir.join("subline")).unwrap();
            dir
        });
        // A first run offers the tour in a banner, over the middle of the panel.
        if config.is_some() || !keep {
            fs::write(
                dir.join("subline/config.toml"),
                format!(
                    "{}[tutorial]\noffer = false\n",
                    config.unwrap_or("version = 1\n")
                ),
            )
            .unwrap();
        }
        // A run before leaves its sockets.
        for entry in fs::read_dir(&dir).unwrap().flatten() {
            let name = entry.file_name().to_string_lossy().into_owned();
            if name.starts_with("wayland-")
                || (name.starts_with("subline.") && name.ends_with(".sock"))
            {
                let _ = fs::remove_file(entry.path());
            }
        }
        let bus = Bus::start();
        let log = fs::File::create(dir.join("log.txt")).unwrap();
        let child = Command::new(env!("CARGO_BIN_EXE_subline"))
            .args(["--drm", "--no-session-env", "--scale=1"])
            .arg(format!("--drm-device={}", setup.card.display()))
            .arg(format!("--seat={SEAT}"))
            .env("LIBSEAT_BACKEND", "noop")
            .env("SUBLINE_BUILTIN_CONNECTOR", "Virtual-1")
            .env("SUBLINE_SOUND_CMD", "true")
            .env("SUBLINE_ACCELEROMETER", "off")
            // Screenshots taken from the shell go to $HOME/Pictures: the test's, not the owner's.
            .env("HOME", &dir)
            .env("XDG_STATE_HOME", &dir)
            .env("XDG_RUNTIME_DIR", &dir)
            .env("XDG_CONFIG_HOME", &dir)
            .env("GSETTINGS_BACKEND", "memory")
            .env("RUST_BACKTRACE", "1")
            .env("DBUS_SESSION_BUS_ADDRESS", &bus.address)
            .env_remove("WAYLAND_DISPLAY")
            .env_remove("DISPLAY")
            .env_remove(subline_ipc::SOCKET_ENV)
            .env(
                "RUST_LOG",
                std::env::var("SUBLINE_TEST_LOG")
                    .unwrap_or_else(|_| "info,subline::color::drm=debug".into()),
            )
            .stdout(log.try_clone().unwrap())
            .stderr(log)
            .spawn()
            .unwrap();
        let mut drm = Self {
            child,
            _bus: bus,
            dir,
            keep,
            wayland: PathBuf::new(),
            ipc: PathBuf::new(),
        };
        let (wayland, ipc) = wait_long("sockets", Duration::from_secs(20), || {
            assert!(drm.alive(), "subline --drm exited:\n{}", drm.log());
            common::sockets(&drm.dir)
        });
        drm.wayland = wayland;
        drm.ipc = ipc;
        wait_long("the panel on", Duration::from_secs(10), || {
            drm.outputs()
                .iter()
                .any(|o| o.name == "Virtual-1" && o.enabled)
                .then_some(())
        });
        drm
    }

    fn log(&self) -> String {
        fs::read_to_string(self.dir.join("log.txt")).unwrap_or_default()
    }

    fn alive(&mut self) -> bool {
        self.child.try_wait().ok().flatten().is_none()
    }

    fn pid(&self) -> u32 {
        self.child.id()
    }

    fn send(&self, request: Request) -> Response {
        Socket::connect_to(&self.ipc)
            .unwrap()
            .send(&request)
            .unwrap()
            .unwrap()
    }

    fn try_send(&self, request: Request) -> Result<Response, String> {
        Socket::connect_to(&self.ipc)
            .unwrap()
            .send(&request)
            .unwrap()
    }

    fn state(&self) -> ShellState {
        match self.send(Request::State) {
            Response::State(state) => state,
            other => panic!("unexpected {other:?}"),
        }
    }

    fn outputs(&self) -> Vec<OutputInfo> {
        match self.send(Request::Outputs) {
            Response::Outputs(outputs) => outputs.outputs,
            other => panic!("unexpected {other:?}"),
        }
    }

    fn output(&self, name: &str) -> Option<OutputInfo> {
        self.outputs().into_iter().find(|o| o.name == name)
    }

    fn set(&self, change: OutputChange) -> Vec<OutputInfo> {
        match self.try_send(Request::OutputSet(vec![change])) {
            Ok(Response::Outputs(o)) => o.outputs,
            other => panic!("output-set: {other:?}"),
        }
    }

    fn inputs(&self) -> Vec<InputDevice> {
        match self.send(Request::Inputs) {
            Response::Inputs(inputs) => inputs,
            other => panic!("unexpected {other:?}"),
        }
    }

    fn perf(&self, command: PerfCommand) -> Option<PerfStatus> {
        match self.send(Request::Perf(command)) {
            Response::Perf(status) => Some(status),
            _ => None,
        }
    }

    /// The displays with a place of their own, main first.
    fn placed(&self) -> Vec<String> {
        self.state()
            .displays
            .into_iter()
            .map(|d| d.output)
            .collect()
    }

    fn wait_still(&self) {
        wait_for("animations to settle", || {
            (!self.state().animating).then_some(())
        });
    }

    fn screenshot(&self, output: &str) -> Shot {
        static N: AtomicU32 = AtomicU32::new(0);
        let path = self
            .dir
            .join(format!("shot-{}.png", N.fetch_add(1, Ordering::Relaxed)));
        self.send(Request::Screenshot {
            path: path.clone(),
            output: Some(output.to_owned()),
            rendition: subline_ipc::Rendition::Clean { cursor: true },
        });
        Shot::read(&path)
    }

    /// The shell's own screenshot (capture mode, the display, saved): the frame as the GPU draws
    /// it, read back, in $HOME/Pictures/Screenshots.
    fn gles_shot(&self) -> Shot {
        let dir = self.dir.join("Pictures/Screenshots");
        let _ = fs::remove_dir_all(&dir);
        self.send(Request::Action(subline_ipc::Action::Screenshot));
        let mode = wait_long("capture mode", Duration::from_secs(10), || {
            self.state().capture
        });
        if !mode.save {
            self.send(Request::KeyTap { code: 31 });
        }
        self.send(Request::KeyTap { code: 28 });
        let path = wait_long("the shell's screenshot", Duration::from_secs(10), || {
            let path = fs::read_dir(&dir)
                .ok()?
                .flatten()
                .map(|e| e.path())
                .find(|p| p.extension().is_some_and(|e| e == "png"))?;
            // Written whole once the notification about it is posted.
            let name = path.file_name()?.to_string_lossy().into_owned();
            self.state()
                .notification_list
                .iter()
                .any(|n| n.body == name)
                .then_some(path)
        });
        Shot::read(&path)
    }

    /// A Wayland client of this instance.
    fn client(&self, program: impl AsRef<std::ffi::OsStr>) -> Command {
        let mut command = Command::new(program);
        command
            .env("XDG_RUNTIME_DIR", &self.dir)
            .env("WAYLAND_DISPLAY", self.wayland.file_name().unwrap())
            .env(subline_ipc::SOCKET_ENV, &self.ipc)
            .env_remove("DISPLAY");
        command
    }

    /// What the accelerometer says next, as iio-sensor-proxy would have it (the real one is
    /// the owner's and left alone).
    fn sensor(&mut self, orientation: &str) {
        assert_eq!(
            self.send(Request::Sensor(orientation.into())),
            Response::Handled
        );
    }

    /// Opens a window on the display the keyboard is on and waits for its first buffer.
    fn open(&self, app: &str, color: u32, framed: bool) -> TestWindow {
        let w = if framed {
            TestWindow::open_framed(&self.wayland, app, color)
        } else {
            TestWindow::open(&self.wayland, app, color)
        };
        wait_for(app, || (self.focused_app()? == app).then_some(()));
        wait_for("first buffer", || {
            (w.drawn_width.load(Ordering::Relaxed) > 0).then_some(())
        });
        w
    }

    fn focused_app(&self) -> Option<String> {
        let state = self.state();
        let id = state.focused_window?;
        state
            .cells
            .iter()
            .flat_map(|w| &w.tiles)
            .find(|c| c.window.id == id)?
            .window
            .app_id
            .clone()
    }

    /// Each grid's number and the display it belongs to.
    fn owners(&self) -> Vec<(usize, String)> {
        self.state()
            .grids
            .into_iter()
            .map(|g| (g.number, g.display.unwrap_or_default()))
            .collect()
    }

    /// Whoever else holds the card open, and input nodes this instance holds off its seat.
    fn trespasses(&self, setup: &Setup) -> Vec<String> {
        let mut found = Vec::new();
        let card = fs::canonicalize(&setup.card).unwrap();
        for proc_dir in fs::read_dir("/proc").unwrap().flatten() {
            let Ok(pid) = proc_dir.file_name().to_string_lossy().parse::<u32>() else {
                continue;
            };
            let Ok(fds) = fs::read_dir(proc_dir.path().join("fd")) else {
                continue;
            };
            for fd in fds.flatten() {
                let Ok(target) = fs::read_link(fd.path()) else {
                    continue;
                };
                let target_s = target.to_string_lossy().into_owned();
                if pid != self.pid() && target == card {
                    found.push(format!("pid {pid} holds {target_s}"));
                }
                if pid == self.pid() {
                    if target_s.starts_with("/dev/dri/card") && target != card {
                        found.push(format!("subline holds {target_s}"));
                    }
                    if target_s.starts_with("/dev/input/event") && seat_of(&target) != SEAT {
                        found.push(format!("subline holds {target_s} on {}", seat_of(&target)));
                    }
                }
            }
        }
        found
    }
}

impl Drop for Drm {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
        if std::thread::panicking()
            && let Some(out) = setup().and_then(|s| s.out)
        {
            let _ = fs::create_dir_all(out.join("logs"));
            let _ = fs::copy(
                self.dir.join("log.txt"),
                out.join("logs").join(format!(
                    "{}.txt",
                    self.dir.file_name().unwrap().to_string_lossy()
                )),
            );
        }
        if !self.keep {
            let _ = fs::remove_dir_all(&self.dir);
        }
    }
}

fn seat_of(node: &Path) -> String {
    let out = Command::new("udevadm")
        .args(["info", "-q", "property", "-n"])
        .arg(node)
        .output()
        .unwrap();
    String::from_utf8_lossy(&out.stdout)
        .lines()
        .find_map(|l| l.strip_prefix("ID_SEAT=").map(str::to_owned))
        .unwrap_or_else(|| "seat0".into())
}

fn wait_long<T>(what: &str, timeout: Duration, mut f: impl FnMut() -> Option<T>) -> T {
    let deadline = Instant::now() + timeout;
    loop {
        if let Some(v) = f() {
            return v;
        }
        assert!(Instant::now() < deadline, "timed out waiting for {what}");
        std::thread::sleep(Duration::from_millis(20));
    }
}

/// The kernel's account of the card's atomic state (/sys/kernel/debug/dri/N/state): which
/// connector each CRTC drives, whether it is active and in what mode. None without sudo.
#[derive(Debug, Default)]
struct Kms {
    /// Connector → CRTC.
    connectors: BTreeMap<String, Option<String>>,
    /// CRTC → (active, mode name).
    crtcs: BTreeMap<String, (bool, String)>,
    /// Planes with a CRTC to show on: a display's primary, and its cursor's while it has one.
    planes: usize,
}

impl Kms {
    fn read(setup: &Setup) -> Option<Self> {
        let name = setup.card.file_name()?.to_string_lossy().into_owned();
        // debugfs of the device's own DRM driver has files that reboot it when read (msm's DP
        // test entries): only vkms's state is ever read, a faux device where configfs makes it.
        let device = std::fs::canonicalize(format!("/sys/class/drm/{name}/device")).ok()?;
        if !device.starts_with("/sys/devices/faux") {
            return None;
        }
        let minor = name.trim_start_matches("card").to_owned();
        let out = Command::new("sudo")
            .args(["-n", "cat", &format!("/sys/kernel/debug/dri/{minor}/state")])
            .stderr(Stdio::null())
            .output()
            .ok()?;
        if !out.status.success() {
            return None;
        }
        Some(Self::parse(&String::from_utf8_lossy(&out.stdout)))
    }

    fn parse(text: &str) -> Self {
        let mut kms = Kms::default();
        let (mut crtc, mut connector) = (None::<String>, None::<String>);
        let mut plane = false;
        for line in text.lines() {
            if !line.starts_with('\t') {
                plane = line.starts_with("plane[");
            } else if plane
                && line
                    .strip_prefix("\tcrtc=")
                    .is_some_and(|crtc| crtc != "(null)")
            {
                kms.planes += 1;
            }
            if let Some(rest) = line.strip_prefix("crtc[") {
                crtc = rest.split_once("]: ").map(|(_, n)| n.to_owned());
                connector = None;
                kms.crtcs
                    .insert(crtc.clone().unwrap(), (false, String::new()));
            } else if let Some(rest) = line.strip_prefix("connector[") {
                connector = rest.split_once("]: ").map(|(_, n)| n.to_owned());
                crtc = None;
            } else if !line.starts_with('\t') {
                crtc = None;
                connector = None;
            } else if let Some(c) = &crtc {
                let entry = kms.crtcs.get_mut(c).unwrap();
                if let Some(active) = line.strip_prefix("\tactive=") {
                    entry.0 = active == "1";
                } else if let Some(mode) = line.strip_prefix("\tmode: \"") {
                    entry.1 = mode.split('"').next().unwrap_or_default().to_owned();
                }
            } else if let Some(c) = &connector
                && let Some(target) = line.strip_prefix("\tcrtc=")
            {
                kms.connectors
                    .insert(c.clone(), (target != "(null)").then(|| target.to_owned()));
            }
        }
        kms
    }

    /// The mode the connector is lit in, if it is.
    fn lit(&self, connector: &str) -> Option<String> {
        let crtc = self.connectors.get(connector)?.as_ref()?;
        let (active, mode) = self.crtcs.get(crtc)?;
        active.then(|| mode.clone())
    }
}

/// Waits for the kernel to show `want` on `connector` (None: dark); passes with a note without sudo.
fn kms_shows(setup: &Setup, connector: &str, want: Option<&str>) {
    if Kms::read(setup).is_none() {
        note(
            setup,
            &format!("KMS state unread (no sudo): {connector} not checked in the kernel"),
        );
        return;
    }
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        let kms = Kms::read(setup).unwrap();
        let lit = kms.lit(connector);
        if lit.as_deref() == want {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "KMS: {connector} lit in {lit:?}, want {want:?}; {kms:?}"
        );
        std::thread::sleep(Duration::from_millis(20));
    }
}

struct Shot {
    width: usize,
    height: usize,
    rgba: Vec<u8>,
}

impl Shot {
    fn read(path: &Path) -> Self {
        let mut reader = png::Decoder::new(BufReader::new(fs::File::open(path).unwrap()))
            .read_info()
            .unwrap();
        let mut rgba = vec![0; reader.output_buffer_size().unwrap()];
        let info = reader.next_frame(&mut rgba).unwrap();
        let channels = info.color_type.samples();
        let rgba = if channels == 3 {
            rgba.chunks(3)
                .flat_map(|p| [p[0], p[1], p[2], 255])
                .collect()
        } else {
            rgba
        };
        Self {
            width: info.width as usize,
            height: info.height as usize,
            rgba,
        }
    }

    fn pixel(&self, (x, y): (usize, usize)) -> [u8; 3] {
        let at = (y * self.width + x) * 4;
        [self.rgba[at], self.rgba[at + 1], self.rgba[at + 2]]
    }

    /// Mean difference per channel from another shot of the same size.
    fn diff(&self, other: &Shot) -> f64 {
        assert_eq!((self.width, self.height), (other.width, other.height));
        let total: u64 = self
            .rgba
            .chunks(4)
            .zip(other.rgba.chunks(4))
            .map(|(a, b)| (0..3).map(|i| a[i].abs_diff(b[i]) as u64).sum::<u64>())
            .sum();
        total as f64 / (self.width * self.height * 3) as f64
    }

    fn distinct_colors(&self) -> usize {
        let mut seen = std::collections::HashSet::new();
        for p in self.rgba.chunks(4).step_by(97) {
            seen.insert([p[0], p[1], p[2]]);
        }
        seen.len()
    }
}

fn save(setup: &Setup, drm: &Drm, output: &str, name: &str) -> Shot {
    let shot = drm.screenshot(output);
    if let Some(out) = &setup.out {
        fs::create_dir_all(out.join("shots")).unwrap();
        static N: AtomicU32 = AtomicU32::new(0);
        let path = out.join(format!(
            "shots/{:03}-{name}-{output}.png",
            N.fetch_add(1, Ordering::Relaxed)
        ));
        drm.send(Request::Screenshot {
            path,
            output: Some(output.to_owned()),
            rendition: subline_ipc::Rendition::Clean { cursor: true },
        });
    }
    shot
}

/// `subline-check inject [--isolated] [--usb] serve` on the check seat.
struct Injector {
    child: Child,
    stdin: ChildStdin,
    stdout: BufReader<ChildStdout>,
    touch: String,
    keyboard: String,
}

impl Injector {
    fn start(usb: bool) -> Self {
        let mut command = Command::new(subline_check());
        command.args(["inject", "--isolated"]);
        if usb {
            command.arg("--usb");
        }
        let mut child = command
            .arg("serve")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .expect("subline-check (cargo build -p subline-check)");
        let stdin = child.stdin.take().unwrap();
        let mut stdout = BufReader::new(child.stdout.take().unwrap());
        let mut line = String::new();
        stdout.read_line(&mut line).unwrap();
        let ready: serde_json::Value = serde_json::from_str(&line).unwrap_or_else(|_| {
            panic!("injector: {line:?} (no /dev/uinput access? tools/check/install.sh)")
        });
        let name = |k: &str| ready[k].as_str().unwrap().to_owned();
        Self {
            touch: name("touch"),
            keyboard: name("keyboard"),
            child,
            stdin,
            stdout,
        }
    }

    fn send(&mut self, command: serde_json::Value) {
        writeln!(self.stdin, "{command}").unwrap();
        let mut line = String::new();
        self.stdout.read_line(&mut line).unwrap();
        assert_eq!(line.trim(), "ok", "injector: {command}");
    }

    /// One finger, in the touchscreen's own 0..1 coordinates, (t_us, x, y), down to up.
    fn finger(&mut self, dir: &Path, points: &[(u64, f64, f64)]) {
        static N: AtomicU32 = AtomicU32::new(0);
        let path = dir.join(format!(
            "finger-{}.jsonl",
            N.fetch_add(1, Ordering::Relaxed)
        ));
        let mut lines =
            vec![r#"{"subline_trace":1,"device":"drm-check","size_mm":null}"#.to_owned()];
        for (i, &(t, x, y)) in points.iter().enumerate() {
            let kind = if i == 0 { "down" } else { "motion" };
            lines.push(format!(
                r#"{{"t_us":{t},"type":"{kind}","slot":0,"x":{x},"y":{y}}}"#
            ));
            lines.push(format!(r#"{{"t_us":{t},"type":"frame"}}"#));
        }
        let t = points.last().unwrap().0 + 8000;
        lines.push(format!(r#"{{"t_us":{t},"type":"up","slot":0}}"#));
        lines.push(format!(r#"{{"t_us":{t},"type":"frame"}}"#));
        fs::write(&path, lines.join("\n") + "\n").unwrap();
        self.send(serde_json::json!({ "play": path }));
    }
}

impl Drop for Injector {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

/// A drag from the top edge down the middle of the touchscreen, slow enough to open the panel.
fn top_edge_drag() -> Vec<(u64, f64, f64)> {
    (0..=30)
        .map(|i| (i * 12_000, 0.5, 0.002 + 0.5 * i as f64 / 30.0))
        .collect()
}

fn connected(names: &[OutputInfo]) -> Vec<&str> {
    names.iter().map(|o| o.name.as_str()).collect()
}

#[test]
fn the_instance_keeps_to_its_card_and_seat() {
    with_card("card and seat", |setup| {
        let mut drm = Drm::start(setup);
        let panel = drm.output("Virtual-1").unwrap();
        assert!(panel.builtin && panel.primary && panel.enabled, "{panel:?}");
        assert_eq!(panel.mode, [1024, 768]);
        assert!(
            (59_000..61_000).contains(&panel.refresh_mhz),
            "{}",
            panel.refresh_mhz
        );
        assert_eq!(
            connected(&drm.outputs()),
            ["Virtual-1"],
            "the monitors are unplugged"
        );
        kms_shows(setup, "Virtual-1", Some("1024x768"));
        kms_shows(setup, "Virtual-2", None);
        assert_eq!(drm.trespasses(setup), Vec::<String>::new());
        let log = drm.log();
        let renderer = log.lines().find(|l| l.contains("GL Renderer")).map(|l| {
            l.rsplit("GL Renderer: ")
                .next()
                .unwrap_or_default()
                .to_owned()
        });
        note(
            setup,
            &format!(
                "the vkms instance draws with {}",
                renderer.as_deref().unwrap_or("an unknown renderer")
            ),
        );
        assert!(drm.alive());
    });
}

/// The card opened for reading what its CRTCs hold.
struct Card(fs::File);

impl std::os::fd::AsFd for Card {
    fn as_fd(&self) -> std::os::fd::BorrowedFd<'_> {
        self.0.as_fd()
    }
}

impl smithay::reexports::drm::Device for Card {}
impl smithay::reexports::drm::control::Device for Card {}

/// The gamma LUTs of the CRTCs that light something, red, green, blue each; empty where none is set.
fn gamma_luts(setup: &Setup) -> Vec<Vec<[u16; 3]>> {
    use smithay::reexports::drm::control::Device;
    let card = Card(fs::File::open(&setup.card).unwrap());
    let mut out = Vec::new();
    for crtc in card.resource_handles().unwrap().crtcs() {
        if card.get_crtc(*crtc).ok().and_then(|c| c.mode()).is_none() {
            continue;
        }
        let props = card.get_properties(*crtc).unwrap();
        let (handles, values) = props.as_props_and_values();
        let blob = handles
            .iter()
            .zip(values)
            .find_map(|(h, v)| {
                (card.get_property(*h).ok()?.name().to_bytes() == b"GAMMA_LUT").then_some(*v)
            })
            .unwrap_or(0);
        let data = if blob == 0 {
            Vec::new()
        } else {
            card.get_property_blob(blob).unwrap()
        };
        out.push(
            data.chunks(8)
                .map(|e| [0, 2, 4].map(|i| u16::from_ne_bytes([e[i], e[i + 1]])))
                .collect(),
        );
    }
    out
}

#[test]
fn colour_goes_to_the_gamma_lut_and_a_client_shares_it() {
    with_card("gamma", |setup| {
        let mut drm = Drm::start_in(setup, None, Some("version = 1\n[color]\nfade = 0\n"));
        let _window = drm.open("test.colour", 0xff3060c0, false);
        drm.wait_still();
        let shown = |s: &ShellState| {
            s.color
                .displays
                .iter()
                .find(|d| d.name == "Virtual-1")
                .cloned()
                .unwrap()
        };
        let d = shown(&drm.state());
        assert!(!d.ctm && d.lut == 256, "vkms: a gamma LUT, no CTM: {d:?}");
        assert_eq!(
            gamma_luts(setup),
            vec![Vec::<[u16; 3]>::new()],
            "nothing set at start"
        );

        let path = drm.dir.join("subline/config.toml");
        fs::write(
            &path,
            "version = 1\n[night]\nenabled = true\ntemperature = 3000\n[color]\nfade = 0\n",
        )
        .unwrap();
        let gains = subline_color::temperature(3000.0);
        let want = |i: usize, g: f64| (i as f64 / 255.0 * 65535.0 * g).round() as u16;
        wait_for("night light in the LUT", || {
            let luts = gamma_luts(setup);
            (luts[0].len() == 256
                && luts[0][255] == [0, 1, 2].map(|c| want(255, gains[c]))
                && luts[0][128][2] == want(128, gains[2]))
            .then_some(())
        });
        assert_eq!(shown(&drm.state()).path, "lut");
        note(
            setup,
            &format!(
                "night light 3000 K in vkms's GAMMA_LUT: white is {:?}",
                gamma_luts(setup)[0][255]
            ),
        );

        // Grayscale is no LUT: the shader takes the matrix, and the LUT is let go.
        fs::write(&path, "version = 1\n[night]\nenabled = true\ntemperature = 3000\n[color]\ngrayscale = true\nfade = 0\n").unwrap();
        wait_for("the shader", || {
            (shown(&drm.state()).path == "shader" && gamma_luts(setup)[0].is_empty()).then_some(())
        });

        // A client's ramp goes to the LUT, under night light's gains when that is on the LUT.
        fs::write(&path, "version = 1\n[color]\nfade = 0\n").unwrap();
        wait_for("plain", || {
            (shown(&drm.state()).path == "none").then_some(())
        });
        let mut gamma = common::gamma::Gamma::connect(&drm.wayland);
        assert_eq!(gamma.take("Virtual-1"), Some(256));
        let mut second = common::gamma::Gamma::connect(&drm.wayland);
        assert_eq!(second.take("Virtual-1"), None, "one client a display");
        let ramp: Vec<u16> = (0..3)
            .flat_map(|c| (0..256u32).map(move |i| ((255 - i) * 257 / (c + 1)) as u16))
            .collect();
        gamma.set(&ramp);
        wait_for("the client's ramp", || {
            let luts = gamma_luts(setup);
            (luts[0].len() == 256
                && luts[0][0] == [65535, 32767, 21845]
                && luts[0][255] == [0, 0, 0])
            .then_some(())
        });
        assert!(shown(&drm.state()).ramp);
        fs::write(
            &path,
            "version = 1\n[night]\nenabled = true\ntemperature = 3000\n[color]\nfade = 0\n",
        )
        .unwrap();
        let first: [u16; 3] =
            std::array::from_fn(|c| ([65535.0, 32767.0, 21845.0][c] * gains[c]).round() as u16);
        wait_for("both", || {
            (gamma_luts(setup)[0].first() == Some(&first)).then_some(())
        });
        gamma.release();
        fs::write(&path, "version = 1\n[color]\nfade = 0\n").unwrap();
        wait_for("let go", || gamma_luts(setup)[0].is_empty().then_some(()));
        assert!(!shown(&drm.state()).ramp);

        // The white point's curve is baked into the LUT before night light's gains; with the
        // matrix in the shader the curve is the shader's too.
        fs::write(&path, "version = 1\n[night]\nenabled = true\ntemperature = 3000\n[white_point]\nenabled = true\nlevel = 0.7\n[color]\nfade = 0\n").unwrap();
        let curved = |i: usize| {
            [0, 1, 2].map(|c| subline_color::white(i as f64 / 255.0, 0.7) * 65535.0 * gains[c])
        };
        let close = |got: [u16; 3], want: [f64; 3]| {
            got.iter()
                .zip(want)
                .all(|(g, w)| (*g as f64 - w).abs() <= 1.0)
        };
        wait_for("the curve in the LUT", || {
            let luts = gamma_luts(setup);
            (luts[0].len() == 256
                && [20, 128, 255]
                    .into_iter()
                    .all(|i| close(luts[0][i], curved(i))))
            .then_some(())
        });
        let d = shown(&drm.state());
        assert_eq!(
            (d.path.as_str(), d.curve.as_str(), d.degamma),
            ("lut", "lut", 0)
        );
        note(
            setup,
            &format!(
                "white point 0.7 under night light in vkms's GAMMA_LUT: white is {:?}",
                gamma_luts(setup)[0][255]
            ),
        );
        fs::write(&path, "version = 1\n[white_point]\nenabled = true\nlevel = 0.7\n[color]\ngrayscale = true\nfade = 0\n").unwrap();
        wait_for("both in the shader", || {
            let d = shown(&drm.state());
            (d.path == "shader" && d.curve == "shader" && gamma_luts(setup)[0].is_empty())
                .then_some(())
        });
        fs::write(&path, "version = 1\n[color]\nfade = 0\n").unwrap();
        wait_for("plain again", || {
            (shown(&drm.state()).curve == "none").then_some(())
        });
        let log = fs::read_to_string(drm.dir.join("log.txt")).unwrap_or_default();
        let digits = |l: &str| {
            l.rsplit("took_us").next().map(|t| {
                t.chars()
                    .rev()
                    .take_while(char::is_ascii_digit)
                    .collect::<Vec<_>>()
                    .into_iter()
                    .rev()
                    .collect::<String>()
            })
        };
        let took: Vec<String> = log
            .lines()
            .filter(|l| l.contains("colour set"))
            .filter_map(digits)
            .collect();
        if !took.is_empty() {
            note(
                setup,
                &format!("colour property commits took {} µs", took.join(", ")),
            );
        }
        assert!(drm.alive());
    });
}

#[test]
fn frames_come_at_each_displays_vblank() {
    with_card("vblank", |setup| {
        let drm = Drm::start(setup);
        plug(setup, 2, true);
        wait_for("the monitor", || {
            drm.output("Virtual-2").filter(|o| o.enabled).map(|_| ())
        });
        // A window that commits nothing new each frame is paced without a flip.
        let panel = drm.open("test.panel", 0xff406080, true);
        drm.send(Request::PointerMotion {
            dx: 2000.0,
            dy: 300.0,
        });
        drm.send(Request::Grid(2));
        let monitor = drm.open("test.monitor", 0xff806040, true);
        drm.wait_still();
        let before = [
            panel.frames.load(Ordering::Relaxed),
            monitor.frames.load(Ordering::Relaxed),
        ];
        std::thread::sleep(Duration::from_secs(2));
        let heard = [
            panel.frames.load(Ordering::Relaxed) - before[0],
            monitor.frames.load(Ordering::Relaxed) - before[1],
        ];
        note(
            setup,
            &format!(
                "frame callbacks in 2 s for windows with nothing new: panel {}, monitor {}",
                heard[0], heard[1]
            ),
        );
        for (name, n) in [("panel", heard[0]), ("monitor", heard[1])] {
            assert!(
                (90..=130).contains(&n),
                "{name} heard {n} frame callbacks in 2 s, not about 120"
            );
        }
        drop((panel, monitor));

        // A GL client drawing every frame (dmabufs from the GPU) makes a page flip at each vblank.
        if Command::new("es2gears_wayland")
            .env("WAYLAND_DISPLAY", "none")
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .is_err()
        {
            note(
                setup,
                "es2gears_wayland not installed (mesa-utils): page flips per vblank not checked",
            );
            return;
        }
        let windows = |drm: &Drm| {
            drm.state()
                .grids
                .iter()
                .map(|g| g.windows.len())
                .sum::<usize>()
        };
        let base = windows(&drm);
        let mut gears = Vec::new();
        for (i, dx) in [-4000.0, 4000.0].into_iter().enumerate() {
            drm.send(Request::PointerMotion { dx, dy: 0.0 });
            drm.send(Request::Grid(i + 1));
            gears.push(
                drm.client("es2gears_wayland")
                    .stdout(Stdio::null())
                    .stderr(Stdio::null())
                    .spawn()
                    .unwrap(),
            );
            wait_long("gears", Duration::from_secs(10), || {
                (windows(&drm) > base + i).then_some(())
            });
        }
        drm.wait_still();
        std::thread::sleep(Duration::from_millis(500));
        drm.perf(PerfCommand::On);
        drm.perf(PerfCommand::Reset);
        std::thread::sleep(Duration::from_secs(2));
        let status = drm.perf(PerfCommand::Status).unwrap();
        for mut g in gears {
            let _ = g.kill();
            let _ = g.wait();
        }
        assert_eq!(status.outputs.len(), 2, "{status:?}");
        for output in &status.outputs {
            note(
                setup,
                &format!(
                    "{} with gears: {} frames in 2 s, gaps {:?} (<=8.4, <=16.7, <=33.4, longer ms), render p50 {} us",
                    output.name,
                    output.frames,
                    output.gaps,
                    output.render.map_or(0, |r| r.p50_us)
                ),
            );
            assert!(
                output.frames >= 110,
                "{}: {} flips in 2 s at 60 Hz",
                output.name,
                output.frames
            );
            assert!(
                output.gaps[0] == 0 && output.gaps[3] <= 2,
                "{}: flips not a vblank apart: {:?}",
                output.name,
                output.gaps
            );
        }
    });
}

#[test]
fn monitors_come_and_go_through_kms() {
    with_card("hotplug", |setup| {
        let drm = Drm::start(setup);
        let _a = drm.open("test.a", 0xff808080, false);
        plug(setup, 2, true);
        wait_for("the monitor", || {
            drm.output("Virtual-2").filter(|o| o.enabled).map(|_| ())
        });
        kms_shows(setup, "Virtual-2", Some("1024x768"));
        let placed = drm.outputs();
        let (p, m) = (
            placed.iter().find(|o| o.name == "Virtual-1").unwrap(),
            placed.iter().find(|o| o.name == "Virtual-2").unwrap(),
        );
        assert_eq!(
            m.logical[0],
            p.logical[0] + p.logical[2],
            "the monitor lies right of the panel"
        );
        drm.send(Request::PointerMotion {
            dx: 3000.0,
            dy: 300.0,
        });
        drm.send(Request::Grid(2));
        let _b = drm.open("test.b", 0xff808080, false);
        drm.wait_still();
        let monitor_grids: Vec<usize> = drm
            .owners()
            .into_iter()
            .filter(|(_, d)| d == "Virtual-2")
            .map(|(n, _)| n)
            .collect();
        assert!(
            !monitor_grids.is_empty(),
            "the monitor has a grid: {:?}",
            drm.owners()
        );
        save(setup, &drm, "Virtual-2", "plugged");

        plug(setup, 2, false);
        wait_for("the monitor gone", || {
            drm.output("Virtual-2").is_none().then_some(())
        });
        drm.wait_still();
        kms_shows(setup, "Virtual-2", None);
        assert_eq!(drm.placed(), ["Virtual-1"]);
        assert!(
            drm.owners().iter().all(|(_, d)| d == "Virtual-1"),
            "the monitor's grids wait on the panel: {:?}",
            drm.owners()
        );
        assert_eq!(drm.focused_app().as_deref(), Some("test.a"));

        plug(setup, 2, true);
        wait_for("the monitor back", || {
            drm.output("Virtual-2").filter(|o| o.enabled).map(|_| ())
        });
        drm.wait_still();
        kms_shows(setup, "Virtual-2", Some("1024x768"));
        let back: Vec<usize> = drm
            .owners()
            .into_iter()
            .filter(|(_, d)| d == "Virtual-2")
            .map(|(n, _)| n)
            .collect();
        assert_eq!(back, monitor_grids, "given back");

        plug(setup, 3, true);
        wait_for("a second monitor", || {
            drm.output("Virtual-3").filter(|o| o.enabled).map(|_| ())
        });
        kms_shows(setup, "Virtual-3", Some("1024x768"));
        assert_eq!(drm.placed().len(), 3);
        let kms = Kms::read(setup);
        if let Some(kms) = kms {
            assert_eq!(
                kms.crtcs.values().filter(|(active, _)| *active).count(),
                3,
                "three CRTCs lit: {kms:?}"
            );
        }
        plug(setup, 3, false);
        wait_for("the second monitor gone", || {
            drm.output("Virtual-3").is_none().then_some(())
        });
        kms_shows(setup, "Virtual-3", None);
        assert_eq!(drm.trespasses(setup), Vec::<String>::new());
    });
}

#[test]
fn a_monitor_mirrors_and_stands_alone() {
    with_card("mirror", |setup| {
        let drm = Drm::start(setup);
        plug(setup, 2, true);
        wait_for("the monitor", || {
            drm.output("Virtual-2").filter(|o| o.enabled).map(|_| ())
        });
        drm.wait_still();

        let outputs = drm.set(OutputChange {
            name: "Virtual-2".into(),
            mirror: Some("Virtual-1".into()),
            ..Default::default()
        });
        assert_eq!(
            outputs
                .iter()
                .find(|o| o.name == "Virtual-2")
                .unwrap()
                .mirror
                .as_deref(),
            Some("Virtual-1")
        );
        assert_eq!(
            drm.placed(),
            ["Virtual-1"],
            "a mirror has no place of its own"
        );
        kms_shows(setup, "Virtual-2", Some("1024x768"));
        drm.wait_still();
        std::thread::sleep(Duration::from_millis(300));
        let (main, mirror) = (
            save(setup, &drm, "Virtual-1", "mirrored"),
            save(setup, &drm, "Virtual-2", "mirror"),
        );
        let diff = main.diff(&mirror);
        note(
            setup,
            &format!("mirror against the panel: mean difference {diff:.2} per channel"),
        );
        assert!(diff < 4.0, "the mirror shows the panel: {diff}");

        drm.set(OutputChange {
            name: "Virtual-2".into(),
            mirror: Some(String::new()),
            ..Default::default()
        });
        wait_for("a place of its own", || {
            (drm.placed().len() == 2).then_some(())
        });

        drm.set(OutputChange {
            name: "Virtual-1".into(),
            enabled: Some(false),
            ..Default::default()
        });
        kms_shows(setup, "Virtual-1", None);
        kms_shows(setup, "Virtual-2", Some("1024x768"));
        assert_eq!(drm.placed(), ["Virtual-2"], "the monitor alone");
        assert!(!drm.output("Virtual-1").unwrap().enabled);
        let alone = save(setup, &drm, "Virtual-2", "alone");
        assert!(
            alone.distinct_colors() > 3,
            "the monitor alone draws a shell"
        );

        drm.set(OutputChange {
            name: "Virtual-1".into(),
            enabled: Some(true),
            ..Default::default()
        });
        kms_shows(setup, "Virtual-1", Some("1024x768"));
        wait_for("both placed", || (drm.placed().len() == 2).then_some(()));
    });
}

#[test]
fn modes_are_set_in_kms_and_remembered() {
    with_card("modes", |setup| {
        let dir = std::env::temp_dir().join(format!("sl-drm-modes-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join("subline")).unwrap();
        {
            let drm = Drm::start_in(setup, Some(dir.clone()), None);
            plug(setup, 2, true);
            wait_for("the monitor", || {
                drm.output("Virtual-2").filter(|o| o.enabled).map(|_| ())
            });
            let monitor = drm.output("Virtual-2").unwrap();
            let offered: Vec<[i32; 2]> = monitor.modes.iter().map(|m| m.size).collect();
            assert!(
                offered.contains(&[1920, 1080]) && offered.contains(&[1280, 720]),
                "vkms's modes: {offered:?}"
            );

            drm.set(OutputChange {
                name: "Virtual-2".into(),
                mode: Some("1920x1080".into()),
                ..Default::default()
            });
            kms_shows(setup, "Virtual-2", Some("1920x1080"));
            assert_eq!(drm.output("Virtual-2").unwrap().mode, [1920, 1080]);
            drm.wait_still();
            let shot = save(setup, &drm, "Virtual-2", "1920x1080");
            assert_eq!((shot.width, shot.height), (1920, 1080));

            drm.set(OutputChange {
                name: "Virtual-1".into(),
                mode: Some("800x600".into()),
                ..Default::default()
            });
            kms_shows(setup, "Virtual-1", Some("800x600"));
            kms_shows(setup, "Virtual-2", Some("1920x1080"));

            wait_for("displays.toml", || {
                fs::read_to_string(dir.join("subline/displays.toml"))
                    .ok()
                    .filter(|t| t.contains("1920"))
                    .map(|_| ())
            });
            plug(setup, 2, false);
            wait_for("the monitor gone", || {
                drm.output("Virtual-2").is_none().then_some(())
            });
            plug(setup, 2, true);
            wait_for("the monitor back", || {
                drm.output("Virtual-2").filter(|o| o.enabled).map(|_| ())
            });
            kms_shows(setup, "Virtual-2", Some("1920x1080"));
            assert_eq!(
                drm.output("Virtual-2").unwrap().mode,
                [1920, 1080],
                "remembered across a replug"
            );
        }
        // A new session: the card comes up from nothing, the modes from displays.toml.
        let drm = Drm::start_in(setup, Some(dir.clone()), None);
        wait_for("the monitor", || {
            drm.output("Virtual-2").filter(|o| o.enabled).map(|_| ())
        });
        assert_eq!(
            drm.output("Virtual-2").unwrap().mode,
            [1920, 1080],
            "remembered across sessions"
        );
        assert_eq!(drm.output("Virtual-1").unwrap().mode, [800, 600]);
        kms_shows(setup, "Virtual-2", Some("1920x1080"));
        kms_shows(setup, "Virtual-1", Some("800x600"));
        drop(drm);
        let _ = fs::remove_dir_all(&dir);
    });
}

#[test]
fn the_screen_goes_dark_in_kms_and_comes_back() {
    with_card("dpms", |setup| {
        let drm = Drm::start(setup);
        let window = drm.open("test.video", 0xff204060, true);
        drm.send(Request::ScreenPower(false));
        wait_for("screen off", || drm.state().screen_off.then_some(()));
        kms_shows(setup, "Virtual-1", None);
        std::thread::sleep(Duration::from_millis(300));
        drm.perf(PerfCommand::On);
        drm.perf(PerfCommand::Reset);
        std::thread::sleep(Duration::from_secs(1));
        let dark = drm.perf(PerfCommand::Status).unwrap();
        assert!(dark.frames <= 1, "frames while dark: {}", dark.frames);
        let before = window.frames.load(Ordering::Relaxed);

        drm.send(Request::ScreenPower(true));
        wait_for("screen on", || (!drm.state().screen_off).then_some(()));
        kms_shows(setup, "Virtual-1", Some("1024x768"));
        wait_for("frames again", || {
            (window.frames.load(Ordering::Relaxed) > before + 30).then_some(())
        });
        let shot = save(setup, &drm, "Virtual-1", "after-dpms");
        assert!(shot.distinct_colors() > 3);
    });
}

#[test]
fn screenshots_and_screencopy_read_what_was_drawn() {
    with_card("readback", |setup| {
        let drm = Drm::start(setup);
        let _w = drm.open("test.blue", 0xff3366cc, false);
        drm.wait_still();
        let tile = drm.state().cells[drm.state().current_cell].tiles[0].tile;
        let shot = save(setup, &drm, "Virtual-1", "window");
        assert_eq!((shot.width, shot.height), (1024, 768));
        let scale = drm.output("Virtual-1").unwrap().scale;
        let center = match tile {
            Some([x, y, w, h]) => (
                ((x + w / 2) as f64 * scale) as usize,
                ((y + h / 2) as f64 * scale) as usize,
            ),
            None => (512, 400),
        };
        let blue = |px: [u8; 3]| {
            px.iter()
                .zip([0x33, 0x66, 0xcc])
                .all(|(a, b)| a.abs_diff(b) <= 2)
        };
        assert!(
            blue(shot.pixel(center)),
            "the window's color in the IPC screenshot at {center:?}: {:?}",
            shot.pixel(center)
        );
        // grim first: the shell's screenshot posts a banner.
        if Command::new("grim").arg("-h").output().is_ok() {
            let path = drm.dir.join("grim.png");
            let status = drm
                .client("grim")
                .args(["-o", "Virtual-1"])
                .arg(&path)
                .status()
                .unwrap();
            assert!(status.success(), "grim");
            let grim = Shot::read(&path);
            let ipc = drm.screenshot("Virtual-1");
            let diff = grim.diff(&ipc);
            note(
                setup,
                &format!(
                    "grim (wlr-screencopy) against the IPC screenshot: mean difference {diff:.2}"
                ),
            );
            assert!(diff <= 8.0, "{diff}");
        } else {
            note(setup, "grim not installed: screencopy not checked");
        }

        let gles = drm.gles_shot();
        assert_eq!((gles.width, gles.height), (1024, 768));
        assert!(
            blue(gles.pixel(center)),
            "the window's color read back from the GPU at {center:?}: {:?}",
            gles.pixel(center)
        );
        let diff = gles.diff(&shot);
        note(
            setup,
            &format!(
                "the shell's screenshot against the IPC one (both GLES readbacks): mean difference {diff:.2}"
            ),
        );
        assert!(diff <= 8.0, "{diff}");
    });
}

#[test]
fn the_sensor_turns_the_panel_through_kms() {
    with_card("sensor", |setup| {
        let mut drm = Drm::start(setup);
        drm.wait_still();
        drm.sensor("left-up");
        wait_for("the panel turned", || {
            (drm.output("Virtual-1")?.transform == "90").then_some(())
        });
        drm.wait_still();
        let shot = save(setup, &drm, "Virtual-1", "left-up");
        assert_eq!(
            (shot.width, shot.height),
            (768, 1024),
            "drawn upright for the turned panel"
        );
        let gles = drm.gles_shot();
        assert_eq!(
            (gles.width, gles.height),
            (768, 1024),
            "read back upright from the GPU"
        );
        let diff = gles.diff(&shot);
        note(
            setup,
            &format!(
                "turned panel: the shell's screenshot against the IPC one, mean difference {diff:.2}"
            ),
        );
        assert!(diff <= 8.0, "{diff}");
        kms_shows(setup, "Virtual-1", Some("1024x768"));
        assert!(
            drm.log()
                .lines()
                .all(|l| !l.contains("rotation capture") && !l.contains("rotation layers")),
            "the turn's capture and layers ran clean"
        );
        drm.sensor("normal");
        wait_for("the panel back", || {
            (drm.output("Virtual-1")?.transform == "normal").then_some(())
        });
        drm.wait_still();
        let shot = save(setup, &drm, "Virtual-1", "normal");
        assert_eq!((shot.width, shot.height), (1024, 768));
    });
}

/// The switch as libinput tells it, from a uinput device: there from the start turned on, then
/// turned. The readings are the hook's.
#[test]
fn a_tablet_mode_switch_decides_whether_the_sensor_is_followed() {
    with_card("tablet-mode", |setup| {
        let mut drm = Drm::start(setup);
        let turn = |drm: &Drm| drm.output("Virtual-1").map(|o| o.transform);
        assert!(drm.state().auto_rotate, "no switch: a tablet");
        let mut injector = Injector::start(false);
        injector.send(serde_json::json!({ "tablet-mode": true }));
        wait_for("the switch among the inputs", || {
            drm.inputs()
                .iter()
                .any(|d| d.name.ends_with("tablet mode switch"))
                .then_some(())
        });
        assert!(
            drm.state().auto_rotate,
            "a switch that is on when it comes: still a tablet"
        );
        drm.sensor("left-up");
        wait_for("the panel turned", || (turn(&drm)? == "90").then_some(()));

        injector.send(serde_json::json!({ "tablet-mode": false }));
        wait_for("upright with the keyboard unfolded", || {
            (!drm.state().auto_rotate && turn(&drm)? == "normal").then_some(())
        });
        drm.sensor("left-up");
        drm.wait_still();
        assert_eq!(turn(&drm).as_deref(), Some("normal"));

        injector.send(serde_json::json!({ "tablet-mode": true }));
        wait_for("followed again", || drm.state().auto_rotate.then_some(()));
        drm.sensor("left-up");
        wait_for("the panel turned again", || {
            (turn(&drm)? == "90").then_some(())
        });
        drm.sensor("normal");
        wait_for("the panel back", || (turn(&drm)? == "normal").then_some(()));
    });
}

#[test]
fn uinput_touch_and_keys_on_its_seat_reach_it() {
    with_card("uinput", |setup| {
        let drm = Drm::start(setup);
        let mut injector = Injector::start(false);
        let (touch, keyboard) = (injector.touch.clone(), injector.keyboard.clone());
        let inputs = wait_for("the injected devices", || {
            let inputs = drm.inputs();
            (inputs.iter().any(|d| d.name == touch)
                && inputs.iter().any(|d| d.name == keyboard && d.keyboard))
            .then_some(inputs)
        });
        assert_eq!(
            inputs
                .iter()
                .find(|d| d.name == touch)
                .unwrap()
                .display
                .as_deref(),
            Some("Virtual-1"),
            "a touchscreen not on USB is the panel's"
        );
        assert_eq!(drm.trespasses(setup), Vec::<String>::new());

        injector.finger(&drm.dir, &top_edge_drag());
        wait_for("the panel opened by touch", || {
            let s = drm.state();
            (s.notifications || s.control_center).then_some(())
        });
        drm.send(Request::Action(subline_ipc::Action::Notifications));
        wait_for("closed", || (!drm.state().notifications).then_some(()));

        let apps = |drm: &Drm| match drm.send(Request::HomeApps) {
            Response::HomeApps(apps) => apps.len(),
            other => panic!("unexpected {other:?}"),
        };
        drm.send(Request::Action(subline_ipc::Action::Home));
        drm.wait_still();
        let all = apps(&drm);
        injector.send(serde_json::json!({ "text": "zqxj" }));
        wait_for("the search typed", || (apps(&drm) < all).then_some(()));
    });
}

/// A circle about the panel's middle, `n` points.
fn pen_circle(n: usize) -> Vec<(f64, f64)> {
    (0..n)
        .map(|i| i as f64 / 133.0 * std::f64::consts::TAU)
        .map(|a| (0.5 + 0.12 * a.cos(), 0.5 + 0.12 * a.sin()))
        .collect()
}

#[test]
fn a_uinput_pen_inks_and_is_followed_to_the_vblank() {
    use common::pen::{PenSpec, PenWindow, Told};
    with_card("pen", |setup| {
        let drm = Drm::start(setup);
        let mut injector = Injector::start(false);
        for framed in [true, false] {
            let app = if framed { "pen.framed" } else { "pen.direct" };
            let window = PenWindow::open(
                &drm.wayland,
                app,
                0xffffffff,
                PenSpec {
                    framed,
                    ..Default::default()
                },
            );
            wait_for(app, || (drm.focused_app()? == app).then_some(()));
            drm.wait_still();
            injector.send(serde_json::json!({ "pen-device": true }));
            wait_for("the pen's tablet told", || {
                window
                    .told()
                    .iter()
                    .any(|t| matches!(t, Told::TabletAdded(name) if name.ends_with("pen")))
                    .then_some(())
            });
            drm.perf(PerfCommand::On);
            drm.perf(PerfCommand::Reset);
            injector.send(
                serde_json::json!({ "pen-stroke": { "points": pen_circle(400), "hz": 133.0 } }),
            );
            let samples = wait_for("every sample shown", || {
                Some(window.samples())
                    .filter(|s| s.len() >= 399 && s.iter().all(|s| s.shown.is_some()))
            });
            let told = wait_for("the pen out of range", || {
                Some(window.told()).filter(|t| t.iter().any(|t| matches!(t, Told::Out(_))))
            });
            assert!(
                told.iter().any(|t| matches!(t, Told::Down(_))),
                "{:?}",
                &told[..told.len().min(12)]
            );
            let status = drm.perf(PerfCommand::Status).expect("perf");
            let input = status.input.clone().expect("the samples followed");
            let refresh = status.refresh_us as f64;
            let mut heard: Vec<f64> = samples
                .iter()
                .map(|s| (s.shown.unwrap() - s.heard).as_micros() as f64)
                .collect();
            heard.sort_by(f64::total_cmp);
            let ms = |us: u64| us as f64 / 1000.0;
            note(
                setup,
                &format!(
                    "pen ({}): {} samples at 133 Hz, refresh {:.2} ms; kernel stamp to vblank p50 {:.2} p90 {:.2} p99 {:.2} ms ({:.2} / {:.2} / {:.2} frames); event>read {:.2}, read>flush {:.2}, flush>commit {:.2}, commit>shown {:.2} ms at p50; the client's heard>shown p50 {:.2} p90 {:.2} ms; missed frames {}",
                    if framed {
                        "inks at frame callbacks"
                    } else {
                        "inks at each sample"
                    },
                    input.samples,
                    refresh / 1000.0,
                    ms(input.total.p50_us),
                    ms(input.total.p90_us),
                    ms(input.total.p99_us),
                    input.total.p50_us as f64 / refresh,
                    input.total.p90_us as f64 / refresh,
                    input.total.p99_us as f64 / refresh,
                    ms(input.read.p50_us),
                    ms(input.flush.p50_us),
                    ms(input.commit.p50_us),
                    ms(input.shown.p50_us),
                    heard[heard.len() / 2] / 1000.0,
                    heard[heard.len() * 9 / 10] / 1000.0,
                    status.missed
                ),
            );
            assert!(input.samples >= 300, "{input:?}");
            assert!(
                input.total.p90_us as f64 <= 5.0 * refresh,
                "a sample waits no five frames: {input:?}"
            );
            drm.perf(PerfCommand::Off);
            drop(window);
            wait_for("the window gone", || {
                (drm.focused_app().as_deref() != Some(app)).then_some(())
            });
        }
    });
}

/// An app's cursor for the pen is put on the display's cursor plane, as the pointer's is: it
/// moves without the frame being drawn again.
#[test]
fn a_tools_cursor_rides_the_cursor_plane() {
    use common::pen::{PenSpec, PenWindow, Told};
    with_card("tool cursor", |setup| {
        let drm = Drm::start_in(
            setup,
            None,
            Some("version = 1\n[pen]\nhide_cursor = false\n"),
        );
        let mut injector = Injector::start(false);
        let window = PenWindow::open(
            &drm.wayland,
            "pen.cursor",
            0xffffffff,
            PenSpec {
                cursor: Some((0xffff0000, 16)),
                ..Default::default()
            },
        );
        wait_for("pen.cursor", || {
            (drm.focused_app()? == "pen.cursor").then_some(())
        });
        drm.wait_still();
        let Some(before) = Kms::read(setup).map(|kms| kms.planes) else {
            note(
                setup,
                "KMS state unread (no sudo): the tool's cursor plane not checked",
            );
            return;
        };
        injector.send(serde_json::json!({ "pen-stroke": { "points": pen_circle(30), "hz": 133.0, "stays": true } }));
        wait_for("the stroke done", || {
            window
                .told()
                .iter()
                .any(|t| matches!(t, Told::Up(_)))
                .then_some(())
        });
        let hovering = wait_for("a plane more while the tool hovers", || {
            Kms::read(setup)
                .map(|kms| kms.planes)
                .filter(|planes| *planes == before + 1)
        });
        injector
            .send(serde_json::json!({ "pen-stroke": { "points": pen_circle(3), "hz": 133.0 } }));
        wait_for("out of range", || {
            window
                .told()
                .iter()
                .any(|t| matches!(t, Told::Out(_)))
                .then_some(())
        });
        wait_for("the plane given back", || {
            Kms::read(setup)
                .map(|kms| kms.planes)
                .filter(|planes| *planes == before)
        });
        note(
            setup,
            &format!(
                "tool cursor: planes lit {before} without it, {hovering} while the tool hovers over its app"
            ),
        );
    });
}

#[test]
fn devices_there_at_start_are_taken() {
    with_card("inputs at start", |setup| {
        let injector = Injector::start(false);
        let drm = Drm::start(setup);
        drm.wait_still();
        let inputs = drm.inputs();
        assert!(
            inputs.iter().any(|d| d.name == injector.touch),
            "{inputs:?}"
        );
        assert!(
            inputs
                .iter()
                .any(|d| d.name == injector.keyboard && d.keyboard),
            "{inputs:?}"
        );
    });
}

#[test]
fn a_usb_touchscreen_lands_on_the_monitor_it_is_set_to() {
    with_card("usb touch", |setup| {
        plug(setup, 2, true);
        plug(setup, 3, true);
        let drm = Drm::start_in(
            setup,
            None,
            Some("version = 1\n[touch]\noutput = \"Virtual-3\"\n"),
        );
        wait_for("the monitors", || (drm.placed().len() == 3).then_some(()));
        let mut injector = Injector::start(true);
        let touch = injector.touch.clone();
        let device = wait_for("the injected touchscreen", || {
            drm.inputs().into_iter().find(|d| d.name == touch)
        });
        assert_eq!(
            device.display.as_deref(),
            Some("Virtual-3"),
            "`[touch] output` puts it there"
        );
        injector.finger(&drm.dir, &top_edge_drag());
        wait_for("the panel opened on the monitor", || {
            let s = drm.state();
            let on = s.displays.iter().find(|d| d.focused)?.output.clone();
            ((s.notifications || s.control_center) && on == "Virtual-3").then_some(())
        });
        save(setup, &drm, "Virtual-3", "usb-touch");
    });
}

#[test]
fn a_locker_locks_it() {
    with_card("lock", |setup| {
        let drm = Drm::start(setup);
        let mut locker = drm
            .client(subline_check())
            .args(["lock", "--seconds", "3"])
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        wait_long("locked", Duration::from_secs(5), || {
            drm.state().locked.then_some(())
        });
        wait_for("the lock surface on the panel", || {
            (drm.screenshot("Virtual-1").pixel((512, 384)) == [0x0b, 0x4f, 0x4f]).then_some(())
        });
        save(setup, &drm, "Virtual-1", "locked");
        kms_shows(setup, "Virtual-1", Some("1024x768"));
        assert!(
            locker.wait().unwrap().success(),
            "the locker unlocked by itself"
        );
        wait_for("unlocked", || (!drm.state().locked).then_some(()));
    });
}

#[test]
fn a_session_pause_and_resume() {
    with_card("pause", |setup| {
        // libseat's noop backend never disables the session, and a seat other than seat0 has
        // no VTs to switch; seatd and logind manage seat0 only here. The live check's `vt` step
        // covers it on the device's own session.
        note(
            setup,
            "session pause/resume: skipped (libseat noop on a seat without VTs); the live check's `vt` step covers it",
        );
    });
}

#[test]
fn the_live_runner_drives_it() {
    with_card("live", |setup| {
        if std::env::var_os("SUBLINE_DRM_CHECK_LIVE").is_none_or(|v| v.is_empty()) {
            note(
                setup,
                "live runner on vkms: not asked (SUBLINE_DRM_CHECK_LIVE)",
            );
            return;
        }
        let drm = Drm::start(setup);
        // The gestures are measured in millimetres for a tablet's panel; vkms gives no size, and
        // 1024x768 at scale 2 is too short for a 70 mm pull. A big mode stands in for the panel.
        drm.set(OutputChange {
            name: "Virtual-1".into(),
            mode: Some("2560x1600".into()),
            ..Default::default()
        });
        kms_shows(setup, "Virtual-1", Some("2560x1600"));
        drm.wait_still();
        let out = setup
            .out
            .clone()
            .unwrap_or_else(|| drm.dir.clone())
            .join("live");
        // vt: a VT switch takes seat0's screen, the owner's. journal, session: the owner's session log
        // and units.
        // traces: recorded on the tablet's portrait panel, which no vkms mode is (replay.rs plays
        // them headless).
        // perf: where no GPU draws for vkms (kmsro does on the tablet) the times are a software
        // renderer's, and say nothing of the compositor.
        let software = drm.log().lines().any(|l| {
            l.contains("GL Renderer") && (l.contains("llvmpipe") || l.contains("softpipe"))
        });
        let skip = if software {
            "vt,journal,session,traces,idle-perf,perf"
        } else {
            "vt,journal,session,traces"
        };
        if software {
            note(
                setup,
                "live runner on vkms: idle-perf and perf skipped (a software renderer)",
            );
        }
        let status = drm
            .client(subline_check())
            .env("DBUS_SESSION_BUS_ADDRESS", &drm._bus.address)
            .args(["live", "--intrusive", "--isolated", "--skip", skip, "--out"])
            .arg(&out)
            .stdout(Stdio::null())
            .status()
            .unwrap();
        note(
            setup,
            &format!(
                "live runner on vkms: {} (report {})",
                if status.success() { "passed" } else { "failed" },
                out.join("report.md").display()
            ),
        );
        assert!(status.success(), "see {}", out.join("report.md").display());
    });
}

/// Descriptors `pid` holds on `card`.
fn card_fds(pid: u32, card: &Path) -> usize {
    let card = fs::canonicalize(card).unwrap();
    fs::read_dir(format!("/proc/{pid}/fd"))
        .unwrap()
        .flatten()
        .filter(|fd| fs::read_link(fd.path()).is_ok_and(|t| t == card))
        .count()
}

#[test]
fn a_restart_takes_the_card_again() {
    with_card("restart", |setup| {
        // libseat's noop backend: the new image opens the card itself and becomes DRM master
        // only once every descriptor of the old one closed. logind's TakeControl and
        // ReleaseControl are not exercised here (docs/testing.md).
        let mut drm = Drm::start(setup);
        let pid = drm.pid();
        let _window = drm.open("test.before", 0xff406080, true);
        let card = card_fds(pid, &setup.card);
        assert_eq!(drm.send(Request::Restart), Response::Handled);
        wait_long("the new image", Duration::from_secs(20), || {
            assert!(drm.alive(), "subline exited on restart:\n{}", drm.log());
            matches!(
                Socket::connect_to(&drm.ipc).and_then(|mut s| s.send(&Request::Version)),
                Ok(Ok(Response::Version { .. }))
            )
            .then_some(())
        });
        assert_eq!(drm.pid(), pid);
        assert!(drm.alive());
        wait_long("the panel on again", Duration::from_secs(10), || {
            drm.outputs()
                .iter()
                .any(|o| o.name == "Virtual-1" && o.enabled)
                .then_some(())
        });
        kms_shows(setup, "Virtual-1", Some("1024x768"));
        assert_eq!(drm.trespasses(setup), Vec::<String>::new());
        assert_eq!(
            card_fds(pid, &setup.card),
            card,
            "the old image's card descriptors closed"
        );

        // Frames come at the vblank again, and the new image turns the panel as the sensor says.
        let window = drm.open("test.after", 0xff806040, true);
        let before = window.frames.load(Ordering::Relaxed);
        let start = Instant::now();
        // The pace itself is the vblank test's; here frames only have to keep coming.
        wait_long("frames after the restart", Duration::from_secs(10), || {
            (window.frames.load(Ordering::Relaxed) > before + 60).then_some(())
        });
        note(
            setup,
            &format!(
                "after a restart: 60 frame callbacks in {:.2} s, card descriptors {card} before and after",
                start.elapsed().as_secs_f64()
            ),
        );
        let shot = save(setup, &drm, "Virtual-1", "after-restart");
        assert!(shot.distinct_colors() > 3);
        drm.sensor("left-up");
        wait_for("the panel turned", || {
            (drm.output("Virtual-1")?.transform == "90").then_some(())
        });
        let log = drm.log();
        assert!(log.contains("restarted"), "{log}");
        let restart = &log[log.find("restart requested").unwrap()..];
        let plain = |l: &str| {
            l.split('\x1b')
                .map(|p| p.split_once('m').map_or(p, |(_, r)| r))
                .collect::<String>()
        };
        let warned: Vec<String> = restart
            .lines()
            .filter(|l| l.contains("WARN") || l.contains("ERROR"))
            .map(|l| plain(l).chars().skip(28).collect())
            .collect();
        note(setup, &format!("warnings from the restart on: {warned:?}"));
        assert_eq!(
            log.matches("notification server").count(),
            2,
            "the bus name taken again:\n{log}"
        );
    });
}

#[test]
fn kms_state_is_read() {
    let text = "plane[35]: plane-0\n\tcrtc=crtc-0\ncrtc[65]: crtc-0\n\tenable=1\n\tactive=1\n\tmode: \"1024x768\": 60 65000\ncrtc[66]: crtc-1\n\tenable=0\n\tactive=0\n\tmode: \"\": 0 0\nconnector[71]: Virtual-1\n\tcrtc=crtc-0\nconnector[72]: Virtual-2\n\tcrtc=(null)\n";
    let kms = Kms::parse(text);
    assert_eq!(kms.lit("Virtual-1").as_deref(), Some("1024x768"));
    assert_eq!(kms.lit("Virtual-2"), None);
    assert_eq!(kms.lit("Virtual-3"), None);
}
