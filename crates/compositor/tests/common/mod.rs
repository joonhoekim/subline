#![allow(dead_code)]

pub mod bus;
pub mod calendar;
pub mod capture;
pub mod client;
pub mod clip;
pub mod dmabuf;
pub mod dnd;
pub mod gamma;
pub mod input_method;
pub mod keys;
pub mod media;
pub mod pen;
pub mod remote;
pub mod shell;

#[allow(unused_imports)]
pub use bus::Bus;

use std::{
    fs,
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    sync::atomic::{AtomicU32, Ordering},
    time::{Duration, Instant},
};

use subline_desktop::theme::{ROW, SPACE_S, SPACE_XS};
use subline_ipc::{Action, CellAt, Request, Response, ShellState, Socket};

/// The cell `x` columns right of the middle and `y` rows above it.
pub fn at(x: i32, y: i32) -> CellAt {
    CellAt::new(x, y)
}

/// The time every test compositor's clock stays at (2026-10-13 09:41 UTC): pictures taken a
/// minute apart draw the same clock.
pub const CLOCK: &str = "1791884460";
/// The overview of a grid at `overview.zoom` and the whole grid a stage beyond it.
pub const TWO_STAGES: &str = "version = 1\n[overview]\nfit = false\n";
/// What the shell's pictures and places were drawn against before the owner's own values became
/// the defaults, and the 60% keyboard of before the mobile one did: each holds unless a test's
/// settings name it. The defaults
/// themselves are subline-config's to check, the dots look `looks.rs`'s. The top bar's readings
/// come a sample or two after the start and widen its right zone, as the SSH mark with no login
/// there does: off unless a test reads them.
const BASE: &[(&str, &str, &str)] = &[
    ("appearance", "look", "\"default\""),
    ("empty", "follow_physical", "true"),
    ("overview", "gap", "0.04"),
    ("overview", "whole_fit", "false"),
    ("overview", "follow", "\"reveal\""),
    ("moves", "map_ms", "700"),
    ("top_bar", "monitor", "false"),
    ("top_bar", "ssh", "\"connected\""),
    ("overview", "empty_style", "\"hole\""),
    ("keyboard", "style_portrait", "\"full\""),
    ("keyboard", "style_landscape", "\"full\""),
    ("tutorial", "offer", "false"),
];

/// `config` with whatever of `BASE` it does not set itself, and of `SUBLINE_TEST_SET`
/// (`section.key=value,…`): a whole run with one setting another way, as the bench with
/// `display.late_latch=false`.
fn with_base(config: &str) -> String {
    let asked = std::env::var("SUBLINE_TEST_SET").unwrap_or_default();
    set_unless_set(config, BASE.iter().copied().chain(settings(&asked)))
}

/// `config` as `with_base` has it, with `keyboard.languages` where it does not set it.
fn with_languages(config: &str, languages: Option<&str>) -> String {
    let list = languages.map(|l| format!("{l:?}"));
    let set = list.iter().map(|l| ("keyboard", "languages", l.as_str()));
    with_base(&set_unless_set(config, set))
}

/// `config` with the settings `sets` names (`section.key=value,…`) that it does not set itself:
/// one side of a comparison of a setting.
#[allow(dead_code)]
pub fn with_settings(config: &str, sets: &str) -> String {
    set_unless_set(config, settings(sets))
}

fn settings(sets: &str) -> impl Iterator<Item = (&str, &str, &str)> {
    sets.split(',').filter_map(|set| {
        let (name, value) = set.split_once('=')?;
        let (section, key) = name.split_once('.')?;
        Some((section, key, value))
    })
}

fn set_unless_set<'a>(
    config: &str,
    sets: impl Iterator<Item = (&'a str, &'a str, &'a str)>,
) -> String {
    let mut lines: Vec<String> = config.lines().map(str::to_owned).collect();
    for (section, key, value) in sets {
        let header = format!("[{section}]");
        let start = lines.iter().position(|l| l.trim() == header);
        let end = |from: usize| {
            lines[from..]
                .iter()
                .position(|l| l.trim_start().starts_with('['))
                .map_or(lines.len(), |i| from + i)
        };
        match start {
            Some(at)
                if lines[at + 1..end(at + 1)]
                    .iter()
                    .any(|l| l.split('=').next().map(str::trim) == Some(key)) => {}
            Some(at) => lines.insert(at + 1, format!("{key} = {value}")),
            None => lines.extend([header, format!("{key} = {value}")]),
        }
    }
    lines.join("\n") + "\n"
}

/// A `subline --headless` process with its own XDG_RUNTIME_DIR. Nothing of the machine comes
/// into what it draws but its icon themes: its clock stays at CLOCK, it reads a /sys and /proc
/// that never change, and home lists 34 apps without icons (two on the last row, as there were
/// here).
/// With SUBLINE_TEST_GPU set it draws on the GPU's render node where there is one.
pub struct Compositor {
    child: Child,
    dir: PathBuf,
    languages: Option<&'static str>,
    pub wayland: PathBuf,
    pub ipc: PathBuf,
}

/// What keeps a subline started in `dir` off this machine: its own runtime, state and config
/// directories, a clock that stays at CLOCK, a /sys and /proc of `dir/machine`, and none of the
/// machine's sound, radios or recorder.
pub fn isolated(dir: &Path) -> Vec<(&'static str, std::ffi::OsString)> {
    let dir = dir.as_os_str();
    let under = |sub: &str| Path::new(dir).join(sub).into_os_string();
    vec![
        ("XDG_STATE_HOME", dir.into()),
        ("XDG_RUNTIME_DIR", dir.into()),
        ("XDG_CONFIG_HOME", dir.into()),
        ("GSETTINGS_BACKEND", "memory".into()),
        ("SUBLINE_CLOCK", CLOCK.into()),
        ("TZ", "UTC".into()),
        ("LANGUAGE", "ko".into()),
        // With the zone, what the input languages come from: US English alone.
        ("LC_ALL", "C.UTF-8".into()),
        ("XKB_DEFAULT_LAYOUT", "us".into()),
        ("XKB_DEFAULT_VARIANT", "".into()),
        ("SUBLINE_SYSINFO_ROOT", under("machine")),
        ("SUBLINE_RECORDER", "".into()),
        ("SUBLINE_WPCTL", "false".into()),
        ("SUBLINE_PW_DUMP", "false".into()),
        ("SUBLINE_RFKILL", under("rfkill")),
    ]
}

/// The compositor the tests run: `SUBLINE_BIN`, else the one cargo built with them.
pub fn binary() -> PathBuf {
    std::env::var_os("SUBLINE_BIN").map_or_else(
        || PathBuf::from(env!("CARGO_BIN_EXE_subline")),
        PathBuf::from,
    )
}

/// `subline-ime` beside `binary()`, where the compositor looks for it. Tests of this crate alone do
/// not build it.
pub fn with_ime() {
    let ime = binary().with_file_name("subline-ime");
    assert!(
        ime.exists(),
        "no {}: cargo build -p subline-ime",
        ime.display()
    );
}

/// The Wayland and IPC sockets a subline made in `dir`, once both are there.
pub fn sockets(dir: &Path) -> Option<(PathBuf, PathBuf)> {
    let names: Vec<_> = fs::read_dir(dir)
        .ok()?
        .filter_map(|e| Some(e.ok()?.path()))
        .collect();
    let find = |pred: &dyn Fn(&str) -> bool| {
        names
            .iter()
            .find(|p| p.file_name().and_then(|n| n.to_str()).is_some_and(pred))
            .cloned()
    };
    Some((
        find(&|n| n.starts_with("wayland-") && !n.ends_with(".lock"))?,
        find(&|n| n.starts_with("subline.") && n.ends_with(".sock"))?,
    ))
}

/// The tile of `app`'s window, in whichever cell it is.
/// A grid of a saved session: number `number` (from 1), belonging to the display `display`
/// (empty for the main one), of `size`, on cell `current`, its cells by number with the window it
/// shows (from 1) and each window's app and title, the tiles split evenly.
pub struct SavedGrid<'a> {
    pub number: usize,
    pub display: &'a str,
    pub size: [usize; 2],
    pub current: CellAt,
    /// Each cell with windows: where it is, its focused window from 1, and its windows.
    pub cells: Vec<(CellAt, usize, Vec<SavedWindow<'a>>)>,
}

/// A saved window's app and title.
pub type SavedWindow<'a> = (&'a str, Option<&'a str>);

/// The session file a login reads: `grids`, and each display by EDID with the grid it showed.
pub fn session_json(grids: &[SavedGrid], displays: &[(&str, usize)]) -> String {
    use subline_layout::{
        TileShape,
        arrangement::{ArrangedCell, ArrangedGrid, ArrangedWindow},
        bsp::Shape,
        session::{Saved, SavedDisplay, SavedHome},
    };
    fn even(n: usize) -> Shape {
        match n {
            0 | 1 => Shape::Leaf,
            n => Shape::Split {
                ratio: 1.0 / n as f64,
                flip: false,
                first: Box::new(Shape::Leaf),
                second: Box::new(even(n - 1)),
            },
        }
    }
    let mut saved = Saved::default();
    for g in grids {
        saved.homes.push(SavedHome {
            grid: g.number,
            display: g.display.to_owned(),
        });
        saved.arrangement.grids.push(ArrangedGrid {
            number: g.number,
            size: Some(g.size),
            current: Some(g.current),
            cells: g
                .cells
                .iter()
                .map(|(at, active, windows)| ArrangedCell {
                    at: *at,
                    active: Some(*active),
                    tiles: Some(TileShape::Bsp(even(windows.len()))),
                    windows: windows
                        .iter()
                        .map(|(app, title)| ArrangedWindow {
                            app_id: Some((*app).to_owned()),
                            title: title.map(str::to_owned),
                            ..ArrangedWindow::default()
                        })
                        .collect(),
                    ..ArrangedCell::default()
                })
                .collect(),
        });
    }
    saved.displays = displays
        .iter()
        .map(|(edid, grid)| SavedDisplay {
            edid: (*edid).to_owned(),
            grid: *grid,
        })
        .collect();
    serde_json::to_string(&saved).unwrap()
}

pub fn tile_of<'a>(state: &'a ShellState, app: &str) -> Option<&'a subline_ipc::TileState> {
    state
        .cells
        .iter()
        .flat_map(|w| &w.tiles)
        .find(|c| c.window.app_id.as_deref() == Some(app))
}

/// How a test's compositor starts: `Compositor::new(size)`, what differs, then `start()` (or
/// `gpu()`, on the render node).
pub struct Start<'a> {
    size: &'a str,
    rotation: u32,
    args: Vec<&'a str>,
    envs: Vec<(&'a str, &'a Path)>,
    config: Option<&'a str>,
    languages: Option<&'static str>,
    bin: Option<&'a Path>,
}

impl<'a> Start<'a> {
    /// How the touchscreen is held, as the traces to be replayed were (see each trace's note).
    pub fn rotation(mut self, rotation: u32) -> Self {
        self.rotation = rotation;
        self
    }

    pub fn args(mut self, args: &[&'a str]) -> Self {
        self.args.extend_from_slice(args);
        self
    }

    pub fn envs(mut self, envs: &[(&'a str, &'a Path)]) -> Self {
        self.envs.extend_from_slice(envs);
        self
    }

    /// The settings file it starts with.
    pub fn config(mut self, config: &'a str) -> Self {
        self.config = Some(config);
        self
    }

    /// `keyboard.languages`, there in every settings file that does not set it itself.
    pub fn languages(mut self, languages: &'static str) -> Self {
        self.languages = Some(languages);
        self
    }

    /// The compositor binary to run instead of `binary()`.
    pub fn bin(mut self, bin: &'a Path) -> Self {
        self.bin = Some(bin);
        self
    }

    pub fn start(self) -> Compositor {
        let bin = self.bin.map_or_else(binary, Path::to_owned);
        Compositor::launch(
            &bin,
            self.size,
            self.rotation,
            &self.args,
            &self.envs,
            self.config,
            self.languages,
        )
    }

    /// Drawn on the GPU's render node (`--gpu`); None where there is none.
    pub fn gpu(mut self) -> Option<Compositor> {
        let Some(_) = dmabuf::render_node() else {
            skipped("no render node");
            return None;
        };
        self.args.insert(0, "--gpu");
        Some(self.start())
    }
}

impl Compositor {
    // The builder of a compositor to start; renaming it would touch every test file.
    #[allow(clippy::new_ret_no_self)]
    pub fn new(size: &str) -> Start<'_> {
        Start {
            size,
            rotation: 0,
            args: Vec::new(),
            envs: Vec::new(),
            config: None,
            languages: None,
            bin: None,
        }
    }

    pub fn start(size: &str) -> Self {
        Self::new(size).start()
    }

    /// One typing Korean, with English as the other language.
    pub fn korean(size: &str) -> Start<'_> {
        Self::new(size).languages("ko, en")
    }

    /// Whether this suite runs on the GPU (SUBLINE_TEST_GPU, and a render node is there).
    pub fn on_gpu() -> bool {
        std::env::var_os("SUBLINE_TEST_GPU").is_some() && dmabuf::render_node().is_some()
    }

    /// Its `XDG_DATA_HOME`.
    pub fn data_home(&self) -> PathBuf {
        self.dir.join("data")
    }

    /// The settings file as it is now.
    pub fn config_text(&self) -> String {
        fs::read_to_string(self.dir.join("subline/config.toml")).unwrap_or_default()
    }

    /// Writes the settings file anew without waiting for it to be read; whether it changed.
    pub fn settings_write(&self, config: &str) -> bool {
        let path = self.dir.join("subline/config.toml");
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        let config = with_languages(config, self.languages);
        let changed = fs::read_to_string(&path).ok().as_deref() != Some(config.as_str());
        fs::write(&path, config).unwrap();
        changed
    }

    /// Writes the settings file as it is told, with the defaults an owner has.
    pub fn settings_write_bare(&self, config: &str) {
        let path = self.dir.join("subline/config.toml");
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, config).unwrap();
    }

    /// Writes the settings file anew, as the settings app would, and waits for the compositor to
    /// read it.
    pub fn configure(&self, config: &str) {
        let reads = self.state().settings_reads;
        if self.settings_write(config) {
            wait_for("the settings read", || {
                (self.state().settings_reads > reads).then_some(())
            });
        }
    }

    /// Where `path` of the machine it reads is, its parent made.
    pub fn machine(&self, path: &str) -> PathBuf {
        let path = self.dir.join("machine").join(path.trim_start_matches('/'));
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        path
    }

    /// Waits, a finger down, until every long press armed has come due: held for as long as the
    /// compositor takes a hold to be, however slowly it runs.
    pub fn wait_held(&self) {
        wait_for("the long press", || {
            (self.state().long_presses_waiting == 0).then_some(())
        });
    }

    fn launch(
        bin: &Path,
        size: &str,
        rotation: u32,
        args: &[&str],
        envs: &[(&str, &Path)],
        config: Option<&str>,
        languages: Option<&'static str>,
    ) -> Self {
        static N: AtomicU32 = AtomicU32::new(0);
        let dir = std::env::temp_dir().join(format!(
            "subline-test-{}-{}",
            std::process::id(),
            N.fetch_add(1, Ordering::Relaxed)
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        fs::create_dir_all(dir.join("subline")).unwrap();
        fs::write(
            dir.join("subline/config.toml"),
            with_languages(config.unwrap_or("version = 1\n"), languages),
        )
        .unwrap();
        // Screenshots and recordings stay in the test directory or its own HOME.
        if !envs.iter().any(|(k, _)| *k == "HOME") {
            let dirs = [("PICTURES", "Pictures"), ("VIDEOS", "Videos")]
                .map(|(name, sub)| format!("XDG_{name}_DIR=\"{}\"\n", dir.join(sub).display()));
            fs::write(dir.join("user-dirs.dirs"), dirs.concat()).unwrap();
        }
        let data = dir.join("data");
        fs::create_dir_all(data.join("applications")).unwrap();
        for i in 0..34 {
            fs::write(
                data.join(format!("applications/app-{i:02}.desktop")),
                format!("[Desktop Entry]\nType=Application\nName=App {i:02}\nExec=true\n"),
            )
            .unwrap();
        }
        // A machine that stays as it is: a battery at 80 % and Wi-Fi up, as the top bar has here,
        // and something for each of the monitor's rows.
        let machine = dir.join("machine");
        for (path, text) in [
            (
                "proc/stat",
                "cpu  100 0 100 700 100 0 0 0 0 0\ncpu0 50 0 50 350 50 0 0 0 0 0\ncpu1 50 0 50 350 50 0 0 0 0 0\n",
            ),
            (
                "proc/meminfo",
                "MemTotal: 15498212 kB\nMemFree: 1000 kB\nMemAvailable: 8000000 kB\nSwapTotal: 0 kB\nSwapFree: 0 kB\n",
            ),
            (
                "proc/diskstats",
                " 259 0 nvme0n1 100 0 2000 10 50 0 4000 20 0 30 30 0 0 0 0 0 0\n",
            ),
            ("sys/class/hwmon/hwmon0/name", "cpu\n"),
            ("sys/class/hwmon/hwmon0/temp1_input", "45000\n"),
            ("sys/class/devfreq/gpu/cur_freq", "300000000\n"),
            ("sys/class/devfreq/gpu/max_freq", "900000000\n"),
            ("sys/class/power_supply/BAT0/type", "Battery\n"),
            ("sys/class/power_supply/BAT0/capacity", "80\n"),
            ("sys/class/power_supply/BAT0/status", "Discharging\n"),
            ("sys/class/net/wlan0/operstate", "up\n"),
            (
                "proc/net/dev",
                "Inter-|   Receive\n face |bytes\n wlan0: 0 0 0 0 0 0 0 0 0 0 0 0 0 0 0 0\n",
            ),
        ] {
            fs::create_dir_all(machine.join(path).parent().unwrap()).unwrap();
            fs::write(machine.join(path), text).unwrap();
        }
        // The machine's icon themes (the cursor, symbolic icons) without its apps.
        let system = std::env::var("XDG_DATA_DIRS")
            .ok()
            .filter(|d| !d.is_empty())
            .unwrap_or_else(|| "/usr/local/share:/usr/share".into());
        let mut data_dirs = vec![data.clone()];
        for (i, share) in system.split(':').enumerate() {
            let icons = Path::new(share).join("icons");
            if icons.is_dir() {
                let shadow = dir.join(format!("share-{i}"));
                fs::create_dir_all(&shadow).unwrap();
                std::os::unix::fs::symlink(&icons, shadow.join("icons")).unwrap();
                data_dirs.push(shadow);
            }
        }
        let data_dirs = std::env::join_paths(data_dirs).unwrap();
        let gpu = Self::on_gpu() && !args.contains(&"--gpu");
        let child = Command::new(bin)
            .arg(format!("--headless={size}"))
            .args(gpu.then_some("--gpu"))
            .arg(format!("--touch-rotation={rotation}"))
            .args(args)
            .envs(isolated(&dir))
            .env("XDG_DATA_HOME", &data)
            .env("XDG_DATA_DIRS", &data_dirs)
            .envs(envs.iter().copied())
            .env_remove("WAYLAND_DISPLAY")
            .env_remove(subline_ipc::SOCKET_ENV)
            .env(
                "RUST_LOG",
                std::env::var("SUBLINE_TEST_LOG").unwrap_or_else(|_| "warn".into()),
            )
            .stdout(if std::env::var_os("SUBLINE_TEST_LOG").is_some() {
                Stdio::inherit()
            } else {
                Stdio::null()
            })
            .spawn()
            .unwrap();
        let mut compositor = Self {
            child,
            dir,
            languages,
            wayland: PathBuf::new(),
            ipc: PathBuf::new(),
        };
        let (wayland, ipc) = wait_for("sockets", || sockets(&compositor.dir));
        compositor.wayland = wayland;
        compositor.ipc = ipc;
        compositor
    }

    pub fn send(&self, request: Request) -> Response {
        self.reply(request).unwrap()
    }

    /// The answer, or the error the compositor gave.
    pub fn reply(&self, request: Request) -> Result<Response, String> {
        Socket::connect_to(&self.ipc)
            .unwrap()
            .send(&request)
            .unwrap()
    }

    pub fn state(&self) -> ShellState {
        match self.send(Request::State) {
            Response::State(state) => state,
            other => panic!("unexpected {other:?}"),
        }
    }

    /// The id of `app`'s window.
    pub fn window_id(&self, app: &str) -> u64 {
        tile_of(&self.state(), app)
            .unwrap_or_else(|| panic!("no window of {app}"))
            .window
            .id
    }

    /// With SUBLINE_CHECK_SHOTS set, the screen as it is now kept there as `name`.png.
    pub fn keep(&self, name: &str) {
        if let Some(dir) = std::env::var_os("SUBLINE_CHECK_SHOTS") {
            let dir = PathBuf::from(dir);
            fs::create_dir_all(&dir).unwrap();
            self.send(Request::Screenshot {
                path: dir.join(format!("{name}.png")),
                output: None,
                rendition: subline_ipc::Rendition::Clean { cursor: true },
            });
        }
    }

    /// As `keep`, once nothing moves.
    pub fn keep_still(&self, name: &str) {
        if std::env::var_os("SUBLINE_CHECK_SHOTS").is_some() {
            self.wait_still();
            self.keep(name);
        }
    }

    /// A key (evdev code) pressed or let go.
    pub fn key_set(&self, code: u32, pressed: bool) {
        self.send(Request::Key { code, pressed });
    }

    /// A key pressed, then let go, as two events.
    pub fn key_once(&self, code: u32) {
        self.key_set(code, true);
        self.key_set(code, false);
    }

    pub fn perf(&self, command: subline_ipc::PerfCommand) -> subline_ipc::PerfStatus {
        match self.send(Request::Perf(command)) {
            Response::Perf(status) => status,
            other => panic!("unexpected {other:?}"),
        }
    }

    /// The displays changed as `output-set` does: what they are after, or why not.
    pub fn output_set(
        &self,
        changes: Vec<subline_ipc::OutputChange>,
    ) -> Result<Vec<subline_ipc::OutputInfo>, String> {
        match Socket::connect_to(&self.ipc)
            .unwrap()
            .send(&Request::OutputSet(changes))
            .unwrap()
        {
            Ok(Response::Outputs(o)) => Ok(o.outputs),
            Ok(other) => panic!("unexpected {other:?}"),
            Err(err) => Err(err),
        }
    }

    /// The arrangements of displays remembered, as the file has them.
    pub fn remembered_displays(&self) -> String {
        fs::read_to_string(self.dir().join("subline/displays.toml")).unwrap_or_default()
    }

    /// The power policy's clock moved on.
    pub fn advance(&self, seconds: f64) {
        self.send(Request::Power(subline_ipc::PowerHook::Advance {
            ms: (seconds * 1000.0) as u64,
        }));
    }

    /// The view and whether it is of the whole grid.
    pub fn level(&self) -> (subline_ipc::View, bool) {
        let state = self.state();
        (state.view, state.whole)
    }

    /// A tap in the middle of a rectangle in logical px.
    pub fn tap_rect(&self, [x, y, w, h]: [i32; 4]) {
        self.tap(self.at_px(((x + w / 2) as f64, (y + h / 2) as f64)));
    }

    /// With the notification server and the portal, on `bus`.
    pub fn on_bus(bus: &Bus) -> Compositor {
        Compositor::new("952x1520")
            .args(&["--notifications"])
            .envs(&[("DBUS_SESSION_BUS_ADDRESS", Path::new(&bus.address))])
            .start()
    }

    /// A grey window of `app`, focused and drawn.
    pub fn window(&self, app: &str) -> client::TestWindow {
        self.open(app, 0xff808080)
    }

    /// A window of `app`, once nothing moves.
    pub fn open_still(&self, app: &str, color: u32) -> client::TestWindow {
        let w = self.open(app, color);
        self.wait_still();
        w
    }

    /// A key (evdev code) pressed and let go at once, so no repeat comes between.
    pub fn key(&self, code: u32) {
        self.send(Request::KeyTap { code });
    }

    /// Keys pressed in order and let go in reverse: a shortcut.
    pub fn keys(&self, codes: &[u32]) {
        for &code in codes {
            self.send(Request::Key {
                code,
                pressed: true,
            });
        }
        for &code in codes.iter().rev() {
            self.send(Request::Key {
                code,
                pressed: false,
            });
        }
    }

    pub fn tap(&self, at: (f64, f64)) {
        self.replay_finger(&[(0, at.0, at.1)]);
    }

    /// Taps the notification center's tab `name` ("calendar", "monitor", …), once the open
    /// panel shows it.
    pub fn tap_tab(&self, name: &str) {
        self.tap(self.at_px(self.tab_middle(name)));
    }

    /// The middle of the open notification center's tab `name`, in logical pixels.
    pub fn tab_middle(&self, name: &str) -> (f64, f64) {
        let [x, y, w, h] = wait_for(name, || {
            self.state().panel_tabs.into_iter().find(|t| t.name == name)
        })
        .rect;
        ((x + w / 2) as f64, (y + h / 2) as f64)
    }

    /// Where the open notification center's strip has `name` ("timer:3", "timer:3:pause", "more"),
    /// once it does.
    pub fn strip_rect(&self, name: &str) -> [i32; 4] {
        wait_for(name, || {
            self.state()
                .panel_ongoing
                .into_iter()
                .find(|t| t.name == name)
        })
        .rect
    }

    /// A timer for `ms` that sounds and alerts as it ends, started over IPC: its id.
    pub fn timer(&self, ms: u64) -> u32 {
        let command = subline_ipc::CountdownCommand::Timer {
            ms,
            sound: true,
            notify: true,
        };
        match self.send(Request::Countdown(command)) {
            subline_ipc::Response::Timer(id) => id,
            other => panic!("unexpected {other:?}"),
        }
    }

    /// Where the timer tab has `name` ("set:300", "plus:m", "start"), once it does.
    pub fn timer_rect(&self, name: &str) -> [i32; 4] {
        wait_for(name, || {
            self.state()
                .panel_timer
                .into_iter()
                .find(|t| t.name == name)
        })
        .rect
    }

    /// A point in the main display's logical pixels as a touch takes it.
    pub fn at_px(&self, (x, y): (f64, f64)) -> (f64, f64) {
        let o = &self.outputs().outputs[0];
        let (w, h) = (o.mode[0] as f64 / o.scale, o.mode[1] as f64 / o.scale);
        (x / w, y / h)
    }

    /// Control center as it is out on the focused display.
    pub fn cc(&self) -> subline_ipc::ControlState {
        wait_for("control center", || self.state().control)
    }

    /// The page of the tiles `name` (a tile) is on turned to, by its dot. Looked at anew each
    /// time: a tile that comes late moves the others on.
    fn cc_turn_to(&self, name: &str) {
        let Some(tile) = name.strip_prefix("tile:") else {
            return;
        };
        wait_for(name, || {
            let state = self.state().control?;
            let place = state.tiles.iter().position(|t| t.name == tile)?;
            let page = place / state.page[2].max(1);
            if state.detail.is_some() || state.page[1] < 2 || state.page[0] == page {
                return Some(());
            }
            let dot = format!("page:{page}");
            let r = state.hits.into_iter().find(|h| h.name == dot)?.rect;
            self.tap(self.at_px((
                r[0] as f64 + r[2] as f64 / 2.0,
                r[1] as f64 + r[3] as f64 / 2.0,
            )));
            self.wait_still();
            None
        });
    }

    /// The middle of what is called `name` in control center, waited for.
    pub fn cc_at(&self, name: &str) -> (f64, f64) {
        self.cc_turn_to(name);
        let r = wait_for(name, || {
            self.state()
                .control?
                .hits
                .into_iter()
                .find(|h| h.name == name)
                .map(|h| h.rect)
        });
        self.at_px((
            r[0] as f64 + r[2] as f64 / 2.0,
            r[1] as f64 + r[3] as f64 / 2.0,
        ))
    }

    pub fn cc_tap(&self, name: &str) {
        self.tap(self.cc_at(name));
    }

    /// Taps what is called `name` on the card that joins a Wi-Fi network, waited for.
    pub fn join_tap(&self, name: &str) {
        let rect = || {
            self.state()
                .join?
                .hits
                .into_iter()
                .find(|h| h.name == name)
                .map(|h| h.rect)
        };
        let mut seen = None;
        let r = wait_for(name, || {
            let now = rect()?;
            (seen.replace(now) == Some(now)).then_some(now)
        });
        self.tap(self.at_px((
            r[0] as f64 + r[2] as f64 / 2.0,
            r[1] as f64 + r[3] as f64 / 2.0,
        )));
    }

    /// Held until its long press comes, then let go.
    pub fn cc_hold(&self, name: &str) {
        let at = self.cc_at(name);
        self.replay_events(&[(0, 0, "down", at)]);
        self.wait_held();
        self.replay_events(&[(700_000, 0, "up", at)]);
    }

    pub fn action(&self, action: Action) {
        self.send(Request::action(action));
    }

    /// A window of `app` filled with `color`, once it has the focus and its first buffer is in.
    pub fn open(&self, app: &str, color: u32) -> client::TestWindow {
        let w = client::TestWindow::open(&self.wayland, app, color);
        wait_for(app, || (self.focused_app()? == app).then_some(()));
        wait_for("first buffer", || {
            (w.drawn_width.load(Ordering::Relaxed) > 0).then_some(())
        });
        w
    }

    /// A pen's event at `at` (0..1 of the built-in display), stamped now; the stamp [us].
    pub fn pen(&self, kind: subline_ipc::PenKind, at: (f64, f64), pressure: f64) -> u64 {
        self.pen_with(subline_ipc::PenInput {
            kind,
            at: [at.0, at.1],
            pressure,
            tilt: [0.0; 2],
            eraser: false,
            time_us: None,
        })
    }

    pub fn pen_with(&self, mut input: subline_ipc::PenInput) -> u64 {
        let stamp = pen::monotonic().as_micros() as u64;
        input.time_us = Some(stamp);
        self.send(Request::Pen(input));
        stamp
    }

    /// A window that takes the pen, once it has the focus.
    pub fn open_pen(&self, app: &str, spec: pen::PenSpec) -> pen::PenWindow {
        let w = pen::PenWindow::open(&self.wayland, app, 0xffffffff, spec);
        wait_for(app, || (self.focused_app()? == app).then_some(()));
        w
    }

    pub fn wait_still(&self) {
        wait_for("animations to settle", || {
            (!self.state().animating).then_some(())
        });
    }

    /// Replays a one-finger trace given in screen-normalized points, (t_us, x, y), down to up.
    pub fn replay_finger(&self, points: &[(u64, f64, f64)]) {
        static N: AtomicU32 = AtomicU32::new(0);
        let path = self.dir.join(format!(
            "finger-{}.jsonl",
            N.fetch_add(1, Ordering::Relaxed)
        ));
        let mut lines = vec![r#"{"subline_trace":1,"device":"test","size_mm":null}"#.to_owned()];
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
        self.send(Request::Replay { path });
    }

    /// Replays touch events given as (t_us, slot, "down" | "motion" | "up", (x, y)), each in its own frame.
    pub fn replay_events(&self, events: &[(u64, u32, &str, (f64, f64))]) {
        static N: AtomicU32 = AtomicU32::new(0);
        let path = self.dir.join(format!(
            "events-{}.jsonl",
            N.fetch_add(1, Ordering::Relaxed)
        ));
        let mut lines = vec![r#"{"subline_trace":1,"device":"test","size_mm":null}"#.to_owned()];
        for &(t, slot, kind, (x, y)) in events {
            lines.push(match kind {
                "up" => format!(r#"{{"t_us":{t},"type":"up","slot":{slot}}}"#),
                _ => format!(r#"{{"t_us":{t},"type":"{kind}","slot":{slot},"x":{x},"y":{y}}}"#),
            });
            lines.push(format!(r#"{{"t_us":{t},"type":"frame"}}"#));
        }
        fs::write(&path, lines.join("\n") + "\n").unwrap();
        self.send(Request::Replay { path });
    }

    /// The main display as it is drawn now.
    pub fn screenshot(&self) -> Shot {
        self.screenshot_of(None)
    }

    /// The display named, or the main one, as it is drawn now.
    pub fn screenshot_of(&self, output: Option<&str>) -> Shot {
        self.take(output, subline_ipc::Rendition::Clean { cursor: true })
    }

    /// The main display as its buffer holds it: the frames drawn so far, damage by damage,
    /// after the screen shader.
    pub fn shown(&self) -> Shot {
        self.take(None, subline_ipc::Rendition::AsShown)
    }

    fn take(&self, output: Option<&str>, rendition: subline_ipc::Rendition) -> Shot {
        let path = self.shot_path();
        self.send(Request::Screenshot {
            path: path.clone(),
            output: output.map(str::to_owned),
            rendition,
        });
        Shot::read(&path)
    }

    fn shot_path(&self) -> std::path::PathBuf {
        static N: AtomicU32 = AtomicU32::new(0);
        self.dir
            .join(format!("shot-{}.png", N.fetch_add(1, Ordering::Relaxed)))
    }

    /// `subline msg shot`: a picture of `target`, its size as answered.
    pub fn shot(&self, target: subline_ipc::ShotTarget) -> Result<Shot, String> {
        let path = self.shot_path();
        match Socket::connect_to(&self.ipc)
            .unwrap()
            .send(&Request::Shot {
                target,
                path: Some(path.clone()),
            })
            .unwrap()
        {
            Ok(Response::Shot {
                path: written,
                size,
            }) => {
                assert_eq!(written, path);
                let shot = Shot::read(&path);
                assert_eq!(
                    [shot.width as u32, shot.height as u32],
                    size,
                    "the size answered"
                );
                Ok(shot)
            }
            Ok(other) => panic!("unexpected {other:?}"),
            Err(err) => Err(err),
        }
    }

    pub fn outputs(&self) -> subline_ipc::Outputs {
        match self.send(Request::Outputs) {
            Response::Outputs(outputs) => outputs,
            other => panic!("unexpected {other:?}"),
        }
    }

    /// Moves the pointer as a mouse would.
    pub fn pointer_by(&self, dx: f64, dy: f64) {
        self.send(Request::PointerMotion { dx, dy });
    }

    /// Clicks the left button where the pointer is.
    pub fn click(&self) {
        self.send(Request::PointerButton {
            pressed: true,
            secondary: false,
        });
        self.send(Request::PointerButton {
            pressed: false,
            secondary: false,
        });
    }

    /// Clicks the right button where the pointer is.
    pub fn click_secondary(&self) {
        self.send(Request::PointerButton {
            pressed: true,
            secondary: true,
        });
        self.send(Request::PointerButton {
            pressed: false,
            secondary: true,
        });
    }

    /// Puts the pointer at `at`, a fraction of the display as `tap` takes it, as a mouse moves.
    pub fn pointer_to(&self, at: (f64, f64)) {
        let outputs = self.outputs();
        let [x, y] = outputs.pointer;
        let o = &outputs.outputs[0];
        let (w, h) = (o.mode[0] as f64 / o.scale, o.mode[1] as f64 / o.scale);
        self.pointer_by(at.0 * w - x, at.1 * h - y);
    }

    /// Waits for the compositor to exit by itself (the greeter does once a session starts).
    pub fn wait_exit(&mut self) -> bool {
        let deadline = Instant::now() + Duration::from_secs(10);
        while Instant::now() < deadline {
            if self.child.try_wait().ok().flatten().is_some() {
                return true;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        false
    }

    /// Still running: a debug build panics as soon as one of its invariants breaks.
    pub fn alive(&mut self) -> bool {
        self.child.try_wait().ok().flatten().is_none()
    }

    pub fn pid(&self) -> u32 {
        self.child.id()
    }

    pub fn dir(&self) -> &Path {
        &self.dir
    }

    pub fn replay(&self, trace: &str) {
        let path = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../traces")
            .join(trace);
        self.send(Request::Replay { path });
    }

    /// Where the current cell is.
    pub fn cell(&self) -> CellAt {
        self.state().cell
    }

    pub fn focused_app(&self) -> Option<String> {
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
}

impl Drop for Compositor {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
        let _ = fs::remove_dir_all(&self.dir);
    }
}

pub struct Shot {
    pub width: usize,
    pub height: usize,
    /// Row by row, four bytes a pixel.
    pub rgba: Vec<u8>,
}

impl Shot {
    pub fn read(path: &Path) -> Self {
        Self::decode(&fs::read(path).unwrap())
    }

    pub fn decode(png: &[u8]) -> Self {
        let mut reader = png::Decoder::new(std::io::Cursor::new(png))
            .read_info()
            .unwrap();
        let mut rgba = vec![0; reader.output_buffer_size().unwrap()];
        let info = reader.next_frame(&mut rgba).unwrap();
        Shot {
            width: info.width as usize,
            height: info.height as usize,
            rgba,
        }
    }

    /// The opacity of one pixel.
    pub fn alpha(&self, (x, y): (usize, usize)) -> u8 {
        self.rgba[(y * self.width + x) * 4 + 3]
    }

    /// The color of one logical pixel of a 1:1 output.
    pub fn pixel(&self, (x, y): (usize, usize)) -> [u8; 3] {
        let at = (y * self.width + x) * 4;
        [self.rgba[at], self.rgba[at + 1], self.rgba[at + 2]]
    }

    /// The box around every pixel of `color`: x, y, width, height.
    pub fn bounds(&self, color: [u8; 3]) -> Option<[usize; 4]> {
        let mut found: Option<[usize; 4]> = None;
        for y in 0..self.height {
            for x in 0..self.width {
                if self.pixel((x, y)) == color {
                    let [l, t, r, b] = found.unwrap_or([x, y, x, y]);
                    found = Some([l.min(x), t.min(y), r.max(x), b.max(y)]);
                }
            }
        }
        found.map(|[l, t, r, b]| [l, t, r - l + 1, b - t + 1])
    }

    pub fn same(&self, other: &Shot) -> bool {
        (self.width, self.height) == (other.width, other.height) && self.rgba == other.rgba
    }
}

/// Says the test running is skipped for lack of `what`. Straight to stderr: libtest keeps what a
/// passing test prints with `eprintln!` to itself.
pub fn skipped(what: &str) {
    use std::io::Write;
    let test = std::thread::current().name().unwrap_or("a test").to_owned();
    let _ = writeln!(std::io::stderr(), "{test}: skipped, {what}");
}

pub fn wait_for<T>(what: &str, mut f: impl FnMut() -> Option<T>) -> T {
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        if let Some(v) = f() {
            return v;
        }
        assert!(Instant::now() < deadline, "timed out waiting for {what}");
        std::thread::sleep(Duration::from_millis(10));
    }
}

pub fn drag(from: (f64, f64), to: (f64, f64), ms: u64) -> Vec<(u64, f64, f64)> {
    let n = (ms / 16).max(1);
    (0..=n)
        .map(|i| {
            let f = i as f64 / n as f64;
            (
                i * 16_000,
                from.0 + (to.0 - from.0) * f,
                from.1 + (to.1 - from.1) * f,
            )
        })
        .collect()
}

pub type Events = Vec<(u64, u32, &'static str, (f64, f64))>;

/// One finger from the top bar's left corner of a 1520x952 display (118.4 mm tall) down through
/// each of `mm` from the top in turn, 2 mm a frame, then held there; not lifted.
pub fn left_pull(mm: &[f64]) -> Events {
    let at = |mm: f64| (0.01, mm / 118.4);
    let (mut t, mut from) = (0, 0.5);
    let mut events: Events = vec![(t, 0, "down", at(from))];
    for &to in mm {
        let steps = ((to - from).abs() / 2.0).ceil().max(1.0) as u64;
        for i in 1..=steps {
            t += 16_000;
            events.push((
                t,
                0,
                "motion",
                at(from + (to - from) * i as f64 / steps as f64),
            ));
        }
        from = to;
    }
    for _ in 0..10 {
        t += 16_000;
        events.push((t, 0, "motion", at(from)));
    }
    events
}

/// Four fingers landing together at `from`, moving to `to` over `ms`, then held there for `hold_ms`.
pub fn four_fingers(t0: u64, from: (f64, f64), to: (f64, f64), ms: u64, hold_ms: u64) -> Events {
    let offsets = [-0.15, -0.05, 0.05, 0.15];
    let at = |s: usize, f: f64| {
        (
            from.0 + offsets[s] + (to.0 - from.0) * f,
            from.1 + (to.1 - from.1) * f,
        )
    };
    let mut events: Events = (0..4)
        .map(|s| (t0 + s as u64 * 8_000, s as u32, "down", at(s, 0.0)))
        .collect();
    let steps = ms / 8;
    for i in 1..=steps + hold_ms / 8 {
        let f = i.min(steps) as f64 / steps as f64;
        events.extend((0..4).map(|s| (t0 + 100_000 + i * 8_000, s as u32, "motion", at(s, f))));
    }
    events
}

pub fn lift(events: &Events) -> Events {
    let t = events.last().unwrap().0 + 8_000;
    let fingers = events.iter().filter(|e| e.2 == "down").count() as u32;
    (0..fingers).map(|s| (t, s, "up", (0.0, 0.0))).collect()
}

pub fn swipe(compositor: &Compositor, events: Events) {
    compositor.replay_events(&events);
    compositor.replay_events(&lift(&events));
}

/// Three fingers landing together at `from` and moving to `to` over `ms`.
pub fn three_fingers(t0: u64, from: (f64, f64), to: (f64, f64), ms: u64) -> Events {
    four_fingers(t0, from, to, ms, 0)
        .into_iter()
        .filter(|e| e.1 < 3)
        .collect()
}

/// Four fingers around `center` whose distance from it goes from `from` to `to` times the
/// starting one over `ms`, then held for `hold_ms`.
pub fn four_pinch(
    t0: u64,
    center: (f64, f64),
    from: f64,
    to: f64,
    ms: u64,
    hold_ms: u64,
) -> Events {
    let offsets = [(-0.2, -0.2), (0.2, -0.2), (0.2, 0.2), (-0.2, 0.2)];
    let at = |s: usize, k: f64| (center.0 + offsets[s].0 * k, center.1 + offsets[s].1 * k);
    let mut events: Events = (0..4)
        .map(|s| (t0 + s as u64 * 8_000, s as u32, "down", at(s, from)))
        .collect();
    let steps = ms / 8;
    for i in 1..=steps + hold_ms / 8 {
        let k = from + (to - from) * i.min(steps) as f64 / steps as f64;
        events.extend((0..4).map(|s| (t0 + 100_000 + i * 8_000, s as u32, "motion", at(s, k))));
    }
    events
}

/// Whether two colours are within `tolerance` in every channel.
pub fn near(a: [u8; 3], b: [u8; 3], tolerance: u8) -> bool {
    a.iter().zip(b).all(|(a, b)| a.abs_diff(b) <= tolerance)
}

/// Three fingers moved and held at the end.
pub fn three_held(from: (f64, f64), to: (f64, f64)) -> Events {
    four_fingers(0, from, to, 160, 200)
        .into_iter()
        .filter(|e| e.1 < 3)
        .collect()
}

/// The middle of the `n`th grid button (from 0) in the `row`th display's row of the overview on
/// the 1520x952 panel, the rows under the cells' rows and the settings row; `named` when the rows
/// begin with their display's name, as they do with two displays.
pub fn grid_button(row: usize, n: usize, named: bool) -> (f64, f64) {
    const ROWS_TOP: i32 = 782;
    const DISPLAY_W: i32 = 84;
    let step = ROW + SPACE_XS;
    let left = SPACE_S + if named { DISPLAY_W + SPACE_XS } else { 0 };
    (
        (left + n as i32 * step + ROW / 2) as f64 / 1520.0,
        (ROWS_TOP + row as i32 * step + ROW / 2) as f64 / 952.0,
    )
}
