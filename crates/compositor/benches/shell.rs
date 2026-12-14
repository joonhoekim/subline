//! The shell's frame cost, scenario by scenario, on a headless GPU in a release build: each
//! scenario starts its own `subline --headless --gpu`, warms up, then records `perf` while test
//! clients and IPC drive it, along with the process's CPU time and memory. Runs every scenario
//! `--runs` times, writes the runs to perf/runs/, and compares the medians with the committed
//! baseline perf/baseline/<host>.json (`--update` writes it), or with another compositor run
//! alternately with this one (`--against BIN`). `--record DIR` keeps a `perf record` of each
//! scenario's compositor. `tools/bench.sh` runs it.

#[path = "../tests/common/mod.rs"]
mod common;

use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
    process::Command,
    time::{Duration, Instant},
};

use common::{
    Bus, Compositor, Events,
    client::TestWindow,
    dmabuf::DmabufWindow,
    pen::{PenSpec, PenWindow},
    wait_for,
};
use serde_json::{Value, json};
use subline_ipc::{Action, PerfCommand, PerfStatus, Request, Response};

/// The device's panel: portrait, scale 2.
const PANEL: &str = "1904x3040@2";
const W: f64 = 952.0;
const H: f64 = 1520.0;

struct Options {
    runs: Option<usize>,
    only: Vec<String>,
    update: bool,
    cpu: bool,
    pin: bool,
    dumps: Option<PathBuf>,
    bin: Option<PathBuf>,
    against: Option<PathBuf>,
    against_rev: Option<String>,
    with: Option<String>,
    record: Option<PathBuf>,
}

/// What a scenario is given: its compositor, how to reach the baseline's world.
struct Bench {
    c: Compositor,
    epoch: Instant,
    _bus: Option<Bus>,
    /// Each pen sample's time from its stamp to the vblank that showed it [ms].
    pen: std::sync::Mutex<Vec<f64>>,
}

struct Scenario {
    name: &'static str,
    /// Starts the compositor and what stays open through the run.
    setup: fn(&Setup) -> (Bench, Vec<Box<dyn std::any::Any>>),
    /// What is measured; run once to warm up first.
    body: fn(&Bench, &[Box<dyn std::any::Any>]),
}

/// The world every scenario starts in: the same apps, no icons, no session to restore.
#[derive(Clone)]
struct Setup {
    /// The compositor measured.
    bin: PathBuf,
    /// Which of two compositors measured in turn this is, for the dumps' names.
    side: Option<&'static str>,
    /// Settings (`section.key=value,…`) this side starts with on top of each scenario's own.
    set: Option<String>,
    /// `perf record`'s event and call graph arguments, and where each scenario's recording goes.
    record: Option<(Vec<String>, PathBuf)>,
    data: PathBuf,
    gpu: bool,
    /// The CPUs the compositor runs on: the fastest cluster, so its time does not depend on
    /// which kind of core the scheduler picked.
    cpus: Option<Vec<usize>>,
    /// Where each run's frame dump is kept, as <scenario>-<n>.jsonl.
    dumps: Option<PathBuf>,
}

impl Setup {
    fn start(&self, size: &str, config: Option<&str>, args: &[&str], bus: Option<Bus>) -> Bench {
        let mut all: Vec<&str> = args.to_vec();
        if self.gpu {
            all.push("--gpu");
        }
        let address = bus.as_ref().map(|b| PathBuf::from(&b.address));
        let mut envs: Vec<(&str, &Path)> =
            vec![("XDG_DATA_DIRS", &self.data), ("XDG_DATA_HOME", &self.data)];
        if let Some(address) = &address {
            envs.push(("DBUS_SESSION_BUS_ADDRESS", address));
        }
        // The child keeps the mask of the thread that starts it.
        let all_cpus = self.cpus.as_ref().map(|cpus| set_affinity(cpus));
        let config = config.unwrap_or("version = 1\n");
        let config = match &self.set {
            Some(sets) => common::with_settings(config, sets),
            None => config.to_owned(),
        };
        let c = Compositor::new(size)
            .bin(&self.bin)
            .args(&all)
            .envs(&envs)
            .config(&config)
            .start();
        if let Some(Some(before)) = all_cpus {
            set_affinity(&before);
        }
        Bench {
            c,
            epoch: Instant::now(),
            _bus: bus,
            pen: Default::default(),
        }
    }
}

impl Bench {
    /// Plays touch events in real time, as a finger moves, starting now.
    fn play(&self, events: &Events) {
        let Some(first) = events.first() else { return };
        let start = Instant::now();
        let shift = self.epoch.elapsed().as_micros() as u64;
        let mut i = 0;
        while i < events.len() {
            let t = events[i].0;
            let j = events[i..]
                .iter()
                .position(|e| e.0 != t)
                .map_or(events.len(), |k| i + k);
            if let Some(wait) = Duration::from_micros(t - first.0).checked_sub(start.elapsed()) {
                std::thread::sleep(wait);
            }
            let batch: Events = events[i..j]
                .iter()
                .map(|&(t, s, k, p)| (t - first.0 + shift, s, k, p))
                .collect();
            self.c.replay_events(&batch);
            i = j;
        }
    }

    /// One finger from `from` through each of `to`, `ms` a leg, then lifted.
    fn finger(&self, from: (f64, f64), to: &[(f64, f64)], ms: u64) {
        let mut events: Events = vec![(0, 0, "down", from)];
        let mut last = from;
        let mut t = 0;
        for &next in to {
            let steps = (ms / 8).max(1);
            for i in 1..=steps {
                let f = i as f64 / steps as f64;
                t += 8_000;
                events.push((
                    t,
                    0,
                    "motion",
                    (
                        last.0 + (next.0 - last.0) * f,
                        last.1 + (next.1 - last.1) * f,
                    ),
                ));
            }
            last = next;
        }
        events.push((t + 8_000, 0, "up", last));
        self.play(&events);
    }

    fn tap(&self, at: (f64, f64)) {
        self.play(&vec![(0, 0, "down", at), (40_000, 0, "up", at)]);
    }

    fn action(&self, action: Action) {
        self.c.action(action);
    }

    fn still(&self) {
        self.c.wait_still();
    }

    fn keys(&self, codes: &[u32]) {
        for &code in codes {
            self.c.send(Request::KeyTap { code });
            std::thread::sleep(Duration::from_millis(60));
        }
    }
}

fn at(x: f64, y: f64) -> (f64, f64) {
    (x / W, y / H)
}

fn windows_named(c: &Compositor, i: usize) -> Vec<Box<dyn std::any::Any>> {
    let app = format!("bench.cell{i}");
    let window: Box<dyn std::any::Any> = Box::new(TestWindow::open(
        &c.wayland,
        &app,
        0xff3060c0u32 + 0x101010 * i as u32,
    ));
    wait_for(&app, || (c.focused_app()? == app).then_some(()));
    vec![window]
}

fn windows(c: &Compositor, n: usize) -> Vec<Box<dyn std::any::Any>> {
    let colors = [
        0xff3060c0u32,
        0xffc06030,
        0xff30a060,
        0xffa03080,
        0xff808020,
        0xff2090a0,
    ];
    let mut open: Vec<Box<dyn std::any::Any>> = Vec::new();
    for i in 0..n {
        let app = format!("bench.{i}");
        open.push(Box::new(TestWindow::open(
            &c.wayland,
            &app,
            colors[i % colors.len()],
        )));
        wait_for(&app, || (c.focused_app()? == app).then_some(()));
    }
    c.wait_still();
    open
}

/// The panel at 120 Hz with a window that inks: `framed` at its frame callbacks, as a toolkit
/// does, else as each sample comes.
fn pen_setup(s: &Setup, framed: bool) -> (Bench, Vec<Box<dyn std::any::Any>>) {
    let b = s.start(PANEL, None, &[], None);
    b.c.send(Request::OutputSet(vec![subline_ipc::OutputChange {
        name: "headless".into(),
        mode: Some("1904x3040@120".into()),
        ..Default::default()
    }]));
    let window = b.c.open_pen(
        "bench.pen",
        PenSpec {
            framed,
            ..Default::default()
        },
    );
    b.still();
    (b, vec![Box::new(window)])
}

/// A pen at the device's 133 samples a second, three seconds of ink.
fn pen_body(b: &Bench, open: &[Box<dyn std::any::Any>]) {
    let window = open[0].downcast_ref::<PenWindow>().unwrap();
    let took = common::pen::circle(
        &|kind, at, pressure| b.c.pen(kind, at, pressure),
        window,
        133.0,
        3.0,
    );
    *b.pen.lock().unwrap() = took;
}

fn scenarios() -> Vec<Scenario> {
    vec![
        Scenario {
            name: "pen",
            setup: |s| pen_setup(s, true),
            body: pen_body,
        },
        Scenario {
            name: "pen-direct",
            setup: |s| pen_setup(s, false),
            body: pen_body,
        },
        Scenario {
            name: "idle",
            setup: |s| {
                let b = s.start(PANEL, None, &[], None);
                let w = windows(&b.c, 4);
                (b, w)
            },
            body: |_, _| std::thread::sleep(Duration::from_secs(10)),
        },
        Scenario {
            name: "grid-cells",
            setup: |s| {
                let b = s.start(PANEL, None, &[], None);
                let mut open = Vec::new();
                for (i, (x, y)) in [(-1, 0), (-1, -1), (1, 1), (0, 0)].into_iter().enumerate() {
                    b.c.send(Request::cell(x, y));
                    open.extend(windows_named(&b.c, i));
                }
                b.still();
                (b, open)
            },
            body: |b, _| {
                for (x, y) in [
                    (-1, -1),
                    (1, 1),
                    (0, 0),
                    (-1, 0),
                    (1, 1),
                    (-1, -1),
                    (0, 0),
                    (-1, 0),
                ] {
                    b.c.send(Request::cell(x, y));
                    b.still();
                }
            },
        },
        Scenario {
            name: "overview",
            setup: |s| {
                let b = s.start(PANEL, None, &[], None);
                let w = windows(&b.c, 6);
                (b, w)
            },
            body: |b, _| {
                for _ in 0..4 {
                    b.action(Action::Overview);
                    b.still();
                    b.action(Action::Overview);
                    b.still();
                }
            },
        },
        Scenario {
            name: "dock",
            setup: |s| {
                let b = s.start(PANEL, None, &[], None);
                let w = windows(&b.c, 16);
                (b, w)
            },
            body: |b, _| {
                let row = 1520.0 - 54.0;
                for _ in 0..2 {
                    b.action(Action::ToggleDock);
                    b.still();
                    b.finger(at(800.0, row), &[at(150.0, row)], 400);
                    b.still();
                    b.finger(at(150.0, row), &[at(800.0, row)], 400);
                    b.still();
                    b.action(Action::ToggleDock);
                    b.still();
                }
            },
        },
        Scenario {
            name: "home",
            setup: |s| {
                let b = s.start(PANEL, None, &[], None);
                let w = windows(&b.c, 2);
                (b, w)
            },
            body: |b, _| {
                b.action(Action::Home);
                b.still();
                for _ in 0..2 {
                    b.finger(at(476.0, 1200.0), &[at(476.0, 500.0)], 300);
                    b.still();
                    b.finger(at(476.0, 500.0), &[at(476.0, 1200.0)], 300);
                    b.still();
                }
                b.tap(at(476.0, 176.0));
                b.still();
                // "app 1", then rubbed out.
                b.keys(&[30, 25, 25, 57, 2]);
                b.still();
                b.keys(&[14, 14, 14, 14, 14]);
                b.still();
                b.keys(&[1]);
                b.still();
                b.action(Action::Home);
                b.still();
            },
        },
        Scenario {
            name: "osk-home",
            setup: |s| {
                let b = s.start(PANEL, None, &[], None);
                let w = windows(&b.c, 2);
                (b, w)
            },
            body: |b, _| {
                b.action(Action::Home);
                b.still();
                b.tap(at(476.0, 176.0));
                b.still();
                type_on_keyboard(b);
                b.keys(&[1]);
                b.still();
                b.action(Action::Home);
                b.still();
            },
        },
        Scenario {
            name: "osk-window",
            setup: |s| {
                let b = s.start(PANEL, None, &[], None);
                let mut w = windows(&b.c, 1);
                w.push(Box::new(TestWindow::open_typing(
                    &b.c.wayland,
                    "bench.typing",
                    0xff202020,
                )));
                wait_for("keyboard up", || b.c.state().osk.then_some(()));
                b.c.wait_still();
                (b, w)
            },
            body: |b, _| type_on_keyboard(b),
        },
        Scenario {
            name: "osk-shader",
            setup: |s| {
                let b = s.start(PANEL, None, &[], None);
                let from =
                    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tools/osk-skins/ripple");
                let to = b.c.dir().join("subline/osk-skin/ripple");
                std::fs::create_dir_all(&to).unwrap();
                for file in ["aurora.glsl", "ripple.glsl"] {
                    std::fs::copy(from.join(file), to.join(file)).unwrap();
                }
                let skin = std::fs::read_to_string(from.join("skin.toml")).unwrap();
                let keys = "keys = \"ripple.glsl\"\n";
                assert!(skin.contains(keys), "the ripple skin's shader table");
                std::fs::write(
                    to.join("skin.toml"),
                    skin.replace(keys, &format!("{keys}animate = \"always\"\n")),
                )
                .unwrap();
                let mut w = windows(&b.c, 1);
                w.push(Box::new(TestWindow::open_typing(
                    &b.c.wayland,
                    "bench.typing",
                    0xff202020,
                )));
                wait_for("keyboard up", || b.c.state().osk.then_some(()));
                b.action(Action::ToggleKeyboard);
                wait_for("keyboard down", || (!b.c.state().osk).then_some(()));
                b.c.configure("version = 1\n[keyboard]\nskin = \"ripple\"\n");
                (b, w)
            },
            // The skin draws every frame while the keyboard is up, so it is put away at the end
            // for the stillness each run waits for.
            body: |b, _| {
                b.action(Action::ToggleKeyboard);
                wait_for("keyboard up", || b.c.state().osk.then_some(()));
                tap_keyboard(b);
                std::thread::sleep(Duration::from_secs(1));
                b.action(Action::ToggleKeyboard);
                wait_for("keyboard down", || (!b.c.state().osk).then_some(()));
            },
        },
        Scenario {
            name: "panel-tabs",
            setup: |s| {
                let b = s.start(PANEL, None, &[], None);
                let w = windows(&b.c, 2);
                (b, w)
            },
            body: |b, _| {
                b.action(Action::Notifications);
                b.still();
                b.tap(at(537.0, 64.0));
                b.still();
                // The monitor tab reads the system and draws its graphs as they come.
                std::thread::sleep(Duration::from_secs(3));
                b.tap(at(659.0, 64.0));
                b.still();
                b.tap(at(293.0, 64.0));
                b.still();
                b.action(Action::Notifications);
                b.still();
            },
        },
        Scenario {
            name: "calendar",
            setup: |s| {
                let b = s.start(PANEL, None, &[], None);
                let w = windows(&b.c, 2);
                (b, w)
            },
            body: |b, _| {
                b.action(Action::Notifications);
                b.still();
                b.tap(at(415.0, 64.0));
                wait_for("the calendar read", || {
                    (b.c.state().calendar_events > 0).then_some(())
                });
                b.still();
                // The months slide under the finger, both ways, then a day, the arrows, today.
                for (from, to) in [
                    (650.0, 300.0),
                    (650.0, 300.0),
                    (300.0, 650.0),
                    (300.0, 650.0),
                ] {
                    b.finger(at(from, 300.0), &[at(to, 300.0)], 250);
                    b.still();
                }
                b.tap(at(612.0, 268.0));
                b.still();
                b.tap(at(692.0, 112.0));
                b.still();
                b.tap(at(476.0, 112.0));
                b.still();
                b.action(Action::Notifications);
                b.still();
            },
        },
        Scenario {
            name: "notifications",
            setup: |s| {
                let bus = Bus::start();
                let address = bus.address.clone();
                let b = s.start(PANEL, None, &["--notifications"], Some(bus));
                wait_for("notification server", || {
                    notify(&address, "ready").then_some(())
                });
                let w = windows(&b.c, 2);
                let mut open: Vec<Box<dyn std::any::Any>> = w;
                open.push(Box::new(address));
                (b, open)
            },
            body: |b, open| {
                let address = open.last().unwrap().downcast_ref::<String>().unwrap();
                for i in 0..20 {
                    notify(address, &format!("메시지 {i}"));
                }
                std::thread::sleep(Duration::from_millis(500));
                b.still();
                b.action(Action::Notifications);
                b.still();
                b.finger(at(476.0, 1200.0), &[at(476.0, 400.0)], 300);
                b.still();
                b.finger(at(476.0, 400.0), &[at(476.0, 1200.0)], 300);
                b.still();
                b.action(Action::Notifications);
                b.still();
            },
        },
        Scenario {
            name: "open-close",
            setup: |s| {
                let b = s.start(PANEL, None, &[], None);
                let w = windows(&b.c, 2);
                (b, w)
            },
            body: |b, _| {
                // Each comes in fading and growing beside the others, which make room, and leaves
                // a fading ghost while they spring back.
                for i in 0..3 {
                    let app = format!("bench.new.{i}");
                    let window = TestWindow::open(&b.c.wayland, &app, 0xff6040a0);
                    wait_for(&app, || (b.c.focused_app()? == app).then_some(()));
                    b.still();
                    drop(window);
                    wait_for("closed", || (b.c.focused_app()? != app).then_some(()));
                    b.still();
                }
            },
        },
        Scenario {
            name: "fullscreen",
            setup: |s| {
                let b = s.start(PANEL, None, &[], None);
                let w = windows(&b.c, 3);
                (b, w)
            },
            body: |b, _| {
                for _ in 0..3 {
                    b.action(Action::ToggleFullscreen);
                    b.still();
                    std::thread::sleep(Duration::from_millis(200));
                    b.action(Action::ToggleFullscreen);
                    b.still();
                }
            },
        },
        Scenario {
            name: "two-displays",
            setup: |s| {
                let b = s.start(&format!("{PANEL},2560x1440"), None, &[], None);
                let mut w = windows(&b.c, 3);
                b.c.pointer_by(4000.0, 700.0);
                let video = DmabufWindow::open(&b.c.wayland, "bench.video", 0xff102030, true);
                let video: Box<dyn std::any::Any> = match video {
                    Some(v) => Box::new(v),
                    None => Box::new(TestWindow::open_framed(
                        &b.c.wayland,
                        "bench.video",
                        0xff102030,
                    )),
                };
                wait_for("the video", || {
                    (b.c.focused_app()? == "bench.video").then_some(())
                });
                w.push(video);
                b.c.pointer_by(-8000.0, 0.0);
                b.c.wait_still();
                (b, w)
            },
            body: |b, _| {
                for _ in 0..3 {
                    b.action(Action::Overview);
                    b.still();
                    b.action(Action::Overview);
                    b.still();
                }
                std::thread::sleep(Duration::from_secs(1));
            },
        },
        Scenario {
            name: "screen-shader",
            setup: |s| {
                let shader = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/shaders/crt.frag");
                let config = format!(
                    "version = 1\n[shaders]\nchain = [\"{}\"]\n",
                    shader.display()
                );
                let b = s.start(PANEL, Some(&config), &[], None);
                let w = windows(&b.c, 3);
                (b, w)
            },
            body: |b, _| {
                std::thread::sleep(Duration::from_secs(2));
                b.action(Action::Overview);
                std::thread::sleep(Duration::from_millis(600));
                b.action(Action::Overview);
                std::thread::sleep(Duration::from_millis(600));
            },
        },
        Scenario {
            name: "tile-drag",
            setup: |s| {
                let b = s.start(PANEL, None, &[], None);
                let w = windows(&b.c, 2);
                (b, w)
            },
            body: |b, _| {
                // A tile is held by its line with the other one.
                let state = b.c.state();
                let tile = state.current_cell().tiles[0]
                    .tile
                    .unwrap_or([0, 0, 476, 1520]);
                let center = if tile[2] < W as i32 {
                    at(
                        (tile[0] + tile[2] - 4) as f64,
                        (tile[1] + tile[3] / 2) as f64,
                    )
                } else {
                    at(
                        (tile[0] + tile[2] / 2) as f64,
                        (tile[1] + tile[3] - 4) as f64,
                    )
                };
                let mut events: Events = vec![(0, 0, "down", center)];
                let mut t = 700_000;
                let mut last = center;
                for next in [
                    at(700.0, 400.0),
                    at(700.0, 1200.0),
                    at(200.0, 1200.0),
                    center,
                ] {
                    for i in 1..=30 {
                        let f = i as f64 / 30.0;
                        t += 8_000;
                        events.push((
                            t,
                            0,
                            "motion",
                            (
                                last.0 + (next.0 - last.0) * f,
                                last.1 + (next.1 - last.1) * f,
                            ),
                        ));
                    }
                    last = next;
                }
                events.push((t + 8_000, 0, "up", center));
                b.play(&events);
                b.still();
            },
        },
        Scenario {
            name: "video",
            setup: |s| {
                let b = s.start(PANEL, None, &[], None);
                let mut w = windows(&b.c, 1);
                let video: Box<dyn std::any::Any> =
                    match DmabufWindow::open(&b.c.wayland, "bench.video", 0xff102030, true) {
                        Some(v) => Box::new(v),
                        None => Box::new(TestWindow::open_framed(
                            &b.c.wayland,
                            "bench.video",
                            0xff102030,
                        )),
                    };
                wait_for("the video", || {
                    (b.c.focused_app()? == "bench.video").then_some(())
                });
                b.c.wait_still();
                w.push(video);
                (b, w)
            },
            body: |_, _| std::thread::sleep(Duration::from_secs(3)),
        },
    ]
}

/// Taps on the on-screen keyboard at a quick typist's pace: Hangul, Shift, the symbols locked
/// and let go, Latin, then everything rubbed out. Each layer change draws a new keyboard.
fn type_on_keyboard(b: &Bench) {
    tap_keyboard(b);
    b.still();
}

fn tap_keyboard(b: &Bench) {
    use common::keys::{at as key, letter};
    let (shift, symbols, language, backspace) =
        (key(3, 1.0), key(2, 0.875), key(4, 3.875), key(0, 14.0));
    let mut taps: Vec<(f64, f64)> = "gksrmf".chars().map(letter).collect();
    taps.push(shift);
    taps.extend("rt".chars().map(letter));
    taps.extend([symbols, letter('q'), letter('w'), symbols, language]);
    taps.extend("app".chars().map(letter));
    taps.push(language);
    taps.extend([backspace; 12]);
    for p in taps {
        b.tap(p);
        std::thread::sleep(Duration::from_millis(100));
    }
}

fn notify(address: &str, summary: &str) -> bool {
    Command::new("gdbus")
        .args([
            "call",
            "--session",
            "--dest",
            "org.freedesktop.Notifications",
            "--object-path",
            "/org/freedesktop/Notifications",
        ])
        .args([
            "--method",
            "org.freedesktop.Notifications.Notify",
            "bench",
            "0",
            "''",
            summary,
            "본문",
            "[]",
            "{}",
            "--",
            "-1",
        ])
        .env("DBUS_SESSION_BUS_ADDRESS", address)
        .output()
        .is_ok_and(|o| o.status.success())
}

/// The fastest cluster's CPUs, by cpufreq policy.
fn fastest_cpus() -> Option<Vec<usize>> {
    let policies = std::fs::read_dir("/sys/devices/system/cpu/cpufreq").ok()?;
    let read = |p: &Path, f: &str| std::fs::read_to_string(p.join(f)).ok();
    let best = policies
        .filter_map(|e| {
            let p = e.ok()?.path();
            let max: u64 = read(&p, "cpuinfo_max_freq")?.trim().parse().ok()?;
            let cpus: Vec<usize> = read(&p, "related_cpus")?
                .split_whitespace()
                .filter_map(|c| c.parse().ok())
                .collect();
            Some((max, cpus))
        })
        .max_by_key(|(max, _)| *max)?;
    Some(best.1)
}

/// Pins the calling thread to `cpus`; the mask it had before.
fn set_affinity(cpus: &[usize]) -> Option<Vec<usize>> {
    // Safety: plain cpu_set_t calls on a zeroed set for this thread.
    unsafe {
        let mut old: libc::cpu_set_t = std::mem::zeroed();
        if libc::sched_getaffinity(0, std::mem::size_of::<libc::cpu_set_t>(), &mut old) != 0 {
            return None;
        }
        let mut set: libc::cpu_set_t = std::mem::zeroed();
        for &c in cpus {
            libc::CPU_SET(c, &mut set);
        }
        libc::sched_setaffinity(0, std::mem::size_of::<libc::cpu_set_t>(), &set);
        Some(
            (0..libc::CPU_SETSIZE as usize)
                .filter(|&c| libc::CPU_ISSET(c, &old))
                .collect(),
        )
    }
}

/// The process's time on a CPU, its threads' summed, ns: the scheduler's own count where the
/// kernel keeps one per thread, else utime + stime in clock ticks (10 ms).
fn cpu_ns(pid: u32) -> u64 {
    let exec = |text: String| -> Option<u64> {
        let line = text
            .lines()
            .find(|l| l.starts_with("se.sum_exec_runtime"))?;
        Some((line.split(':').nth(1)?.trim().parse::<f64>().ok()? * 1e6) as u64)
    };
    let tasks: Vec<u64> = std::fs::read_dir(format!("/proc/{pid}/task"))
        .into_iter()
        .flatten()
        .filter_map(|t| exec(std::fs::read_to_string(t.ok()?.path().join("sched")).ok()?))
        .collect();
    (!tasks.is_empty())
        .then(|| tasks.iter().sum())
        .unwrap_or_else(|| {
            let stat = std::fs::read_to_string(format!("/proc/{pid}/stat")).unwrap_or_default();
            let fields: Vec<&str> = stat
                .rsplit(')')
                .next()
                .unwrap_or("")
                .split_whitespace()
                .collect();
            let ticks: u64 = [11, 12]
                .iter()
                .filter_map(|&i| fields.get(i)?.parse::<u64>().ok())
                .sum();
            ticks * 10_000_000
        })
}

/// VmRSS and VmHWM, MB.
fn memory(pid: u32) -> (f64, f64) {
    let status = std::fs::read_to_string(format!("/proc/{pid}/status")).unwrap_or_default();
    let field = |name: &str| {
        status
            .lines()
            .find(|l| l.starts_with(name))
            .and_then(|l| l.split_whitespace().nth(1)?.parse::<f64>().ok())
            .unwrap_or(0.0)
            / 1024.0
    };
    (field("VmRSS:"), field("VmHWM:"))
}

fn perf(c: &Compositor, command: PerfCommand) -> PerfStatus {
    match c.send(Request::Perf(command)) {
        Response::Perf(status) => status,
        other => panic!("unexpected {other:?}"),
    }
}

/// The value at quantile `q` of `v`, sorted.
fn quantile(v: &[f64], q: f64) -> f64 {
    if v.is_empty() {
        return 0.0;
    }
    v[((v.len() - 1) as f64 * q).round() as usize]
}

fn spread(mut v: Vec<f64>, name: &str, into: &mut BTreeMap<String, f64>) {
    v.sort_by(f64::total_cmp);
    for (q, suffix) in [(0.5, "p50"), (0.9, "p90"), (0.99, "p99"), (1.0, "max")] {
        into.insert(format!("{name}_{suffix}_ms"), quantile(&v, q));
    }
}

/// One run of a scenario: its numbers by name.
fn run(scenario: &Scenario, setup: &Setup, round: usize) -> BTreeMap<String, f64> {
    let (b, open) = (scenario.setup)(setup);
    (scenario.body)(&b, &open);
    b.still();
    std::thread::sleep(Duration::from_millis(300));
    let pid = b.c.pid();
    perf(&b.c, PerfCommand::On);
    perf(&b.c, PerfCommand::Reset);
    let recording = setup
        .record
        .as_ref()
        .map(|(args, dir)| record(args, &dir.join(format!("{}.data", scenario.name)), pid));
    let cpu = cpu_ns(pid);
    let started = Instant::now();
    (scenario.body)(&b, &open);
    b.still();
    let wall = started.elapsed();
    let cpu = cpu_ns(pid) - cpu;
    if let Some(recording) = recording {
        stop_recording(recording);
    }
    let status = perf(&b.c, PerfCommand::Status);
    let dump = b.c.dir().join("bench.jsonl");
    perf(&b.c, PerfCommand::Dump { path: dump.clone() });
    let (rss, hwm) = memory(pid);
    if let Some(dir) = &setup.dumps {
        let _ = std::fs::create_dir_all(dir);
        let side = setup.side.map_or(String::new(), |s| format!("-{s}"));
        let _ = std::fs::copy(
            &dump,
            dir.join(format!("{}{side}-{}.jsonl", scenario.name, round + 1)),
        );
    }
    let frames: Vec<Value> = std::fs::read_to_string(&dump)
        .unwrap_or_default()
        .lines()
        .filter_map(|l| serde_json::from_str(l).ok())
        .collect();
    drop(open);

    let ms = |f: &Value, key: &str| f[key].as_u64().map(|us| us as f64 / 1000.0);
    let drawn: Vec<&Value> = frames.iter().filter(|f| f["queued"] == true).collect();
    let mut m = BTreeMap::new();
    m.insert("frames".into(), status.frames as f64);
    m.insert("drawn".into(), drawn.len() as f64);
    m.insert("slow".into(), status.slow as f64);
    m.insert("late".into(), (status.gaps[2] + status.gaps[3]) as f64);
    spread(
        frames.iter().filter_map(|f| ms(f, "build_us")).collect(),
        "build",
        &mut m,
    );
    spread(
        frames.iter().filter_map(|f| ms(f, "render_us")).collect(),
        "render",
        &mut m,
    );
    spread(
        drawn.iter().filter_map(|f| ms(f, "submit_us")).collect(),
        "gpu",
        &mut m,
    );
    spread(
        frames
            .iter()
            .map(|f| {
                ms(f, "build_us").unwrap_or(0.0)
                    + ms(f, "render_us").unwrap_or(0.0)
                    + ms(f, "submit_us").unwrap_or(0.0)
            })
            .collect(),
        "work",
        &mut m,
    );
    for other in status.outputs.iter().skip(1) {
        m.insert(format!("{}_frames", other.name), other.frames as f64);
        if let Some(render) = &other.render {
            m.insert(
                format!("{}_render_p90_ms", other.name),
                render.p90_us as f64 / 1000.0,
            );
        }
    }
    let mut parts: BTreeMap<String, f64> = BTreeMap::new();
    for f in &frames {
        for (name, us) in f["parts"].as_object().into_iter().flatten() {
            *parts.entry(name.clone()).or_default() += us.as_u64().unwrap_or(0) as f64 / 1000.0;
        }
    }
    let n = frames.len().max(1) as f64;
    for (name, total) in parts {
        m.insert(format!("part_{name}_ms"), total / n);
    }
    let mut rasters: BTreeMap<String, f64> = BTreeMap::new();
    for f in &frames {
        for (kind, made) in f["rasters"].as_object().into_iter().flatten() {
            *rasters.entry(kind.clone()).or_default() += made.as_u64().unwrap_or(0) as f64;
        }
    }
    if frames.iter().any(|f| f["rasters"].is_object()) {
        m.insert("rasters".into(), rasters.values().sum());
        m.insert(
            "raster_frames".into(),
            frames
                .iter()
                .filter(|f| {
                    f["rasters"]
                        .as_object()
                        .is_some_and(|r| r.values().any(|v| v.as_u64() > Some(0)))
                })
                .count() as f64,
        );
        for (kind, made) in rasters {
            m.insert(format!("rasters_{kind}"), made);
        }
    }
    m.insert("missed".into(), status.missed as f64);
    if let Some(content) = &status.content {
        m.insert("content_shown".into(), content.shown as f64);
        m.insert("content_replaced".into(), content.replaced as f64);
        for (suffix, us) in [
            ("p50", content.age.p50_us),
            ("p90", content.age.p90_us),
            ("p99", content.age.p99_us),
            ("max", content.age.max_us),
        ] {
            m.insert(format!("content_{suffix}_ms"), us as f64 / 1000.0);
        }
    }
    if let Some((lead, margin)) = status.lead_us {
        m.insert("lead_ms".into(), lead as f64 / 1000.0);
        m.insert("margin_ms".into(), margin as f64 / 1000.0);
    }
    let pen = std::mem::take(&mut *b.pen.lock().unwrap());
    if !pen.is_empty() {
        let refresh = status.refresh_us as f64 / 1000.0;
        spread(pen.clone(), "pen", &mut m);
        let mut frames: Vec<f64> = pen.iter().map(|ms| ms / refresh).collect();
        frames.sort_by(f64::total_cmp);
        for (q, suffix) in [(0.5, "p50"), (0.9, "p90"), (0.99, "p99")] {
            m.insert(format!("pen_{suffix}_frames"), quantile(&frames, q));
        }
        if let Some(input) = &status.input {
            for (name, s) in [
                ("in_read", &input.read),
                ("in_flush", &input.flush),
                ("in_commit", &input.commit),
                ("in_shown", &input.shown),
                ("in_total", &input.total),
            ] {
                m.insert(format!("{name}_p50_ms"), s.p50_us as f64 / 1000.0);
                m.insert(format!("{name}_p90_ms"), s.p90_us as f64 / 1000.0);
                m.insert(format!("{name}_p99_ms"), s.p99_us as f64 / 1000.0);
            }
        }
    }
    m.insert("wall_s".into(), wall.as_secs_f64());
    m.insert("cpu_ms".into(), cpu as f64 / 1e6);
    m.insert("cpu_pct".into(), cpu as f64 / 1e7 / wall.as_secs_f64());
    m.insert("rss_mb".into(), rss);
    m.insert("hwm_mb".into(), hwm);
    m
}

/// Which numbers a regression is judged by, and how far they may move: a relative and an
/// absolute allowance, the larger counting.
const GATES: &[(&str, f64, f64)] = &[
    ("work_p90_ms", 0.15, 0.5),
    ("build_p90_ms", 0.15, 0.5),
    ("render_p90_ms", 0.15, 0.5),
    ("gpu_p90_ms", 0.15, 0.5),
    ("frames", 0.25, 10.0),
    ("slow", 0.5, 3.0),
    ("cpu_ms", 0.15, 30.0),
    ("rss_mb", 0.10, 8.0),
    ("pen_p90_ms", 0.15, 1.5),
    ("missed", 0.5, 3.0),
];

/// Fewer frames than this and the percentiles are not judged.
const MIN_FRAMES: f64 = 30.0;

/// The table's columns: metric and heading.
const COLUMNS: &[(&str, &str)] = &[
    ("frames", "frames"),
    ("work_p50_ms", "work50"),
    ("work_p90_ms", "work90"),
    ("work_p99_ms", "work99"),
    ("build_p90_ms", "build90"),
    ("render_p90_ms", "render90"),
    ("gpu_p90_ms", "gpu90"),
    ("slow", "slow"),
    ("rasters", "rasters"),
    ("cpu_ms", "cpu ms"),
    ("cpu_pct", "cpu %"),
    ("rss_mb", "rss MB"),
];

/// Shown beside those where two sides are compared and a scenario has them: how old what is
/// seen is. Not judged.
const AGES: &[(&str, &str)] = &[
    ("pen_p50_ms", "pen p50"),
    ("pen_p99_ms", "pen p99"),
    ("content_p50_ms", "content p50"),
    ("content_p90_ms", "content p90"),
    ("content_p99_ms", "content p99"),
    ("content_shown", "content n"),
    ("content_replaced", "replaced"),
];

fn median(v: &mut [f64]) -> f64 {
    v.sort_by(f64::total_cmp);
    if v.is_empty() { 0.0 } else { v[v.len() / 2] }
}

/// Each metric's median, smallest and largest over the runs.
fn summarize(runs: &[BTreeMap<String, f64>]) -> BTreeMap<String, Value> {
    let mut names: Vec<&String> = runs.iter().flat_map(|r| r.keys()).collect();
    names.sort();
    names.dedup();
    names
        .into_iter()
        .map(|name| {
            let mut v: Vec<f64> = runs.iter().filter_map(|r| r.get(name).copied()).collect();
            let m = median(&mut v);
            let round = |x: f64| (x * 1000.0).round() / 1000.0;
            (
                name.clone(),
                json!({ "median": round(m), "min": round(v[0]), "max": round(v[v.len() - 1]) }),
            )
        })
        .collect()
}

fn host() -> String {
    std::fs::read_to_string("/proc/sys/kernel/hostname")
        .map(|h| h.trim().to_owned())
        .unwrap_or_else(|_| "unknown".into())
}

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .ancestors()
        .nth(2)
        .unwrap()
        .to_owned()
}

fn revision() -> String {
    Command::new("git")
        .args([
            "-C",
            &root().to_string_lossy(),
            "describe",
            "--always",
            "--dirty",
        ])
        .output()
        .ok()
        .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_owned())
        .unwrap_or_default()
}

fn parse() -> Result<Options, String> {
    let mut o = Options {
        runs: None,
        only: Vec::new(),
        update: false,
        cpu: false,
        pin: true,
        dumps: None,
        bin: None,
        against: None,
        against_rev: None,
        with: None,
        record: None,
    };
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--bench" => {}
            "--runs" => {
                o.runs = Some(
                    args.next()
                        .and_then(|n| n.parse().ok())
                        .filter(|&n| n > 0)
                        .ok_or("--runs N")?,
                )
            }
            "--only" => {
                o.only = args
                    .next()
                    .ok_or("--only a,b")?
                    .split(',')
                    .map(str::to_owned)
                    .collect()
            }
            "--update" => o.update = true,
            "--cpu" => o.cpu = true,
            "--no-pin" => o.pin = false,
            "--dumps" => o.dumps = Some(args.next().ok_or("--dumps DIR")?.into()),
            "--bin" => o.bin = Some(args.next().ok_or("--bin PATH")?.into()),
            "--against" => o.against = Some(args.next().ok_or("--against BIN")?.into()),
            "--against-rev" => o.against_rev = Some(args.next().ok_or("--against-rev NAME")?),
            "--with" => o.with = Some(args.next().ok_or("--with section.key=value,…")?),
            "--record" => o.record = Some(args.next().ok_or("--record DIR")?.into()),
            "--list" => {
                for s in scenarios() {
                    println!("{}", s.name);
                }
                std::process::exit(0);
            }
            other => {
                return Err(format!(
                    "unknown argument {other}; usage: bench [--runs N] [--only a,b] [--update] [--cpu] [--no-pin] [--dumps DIR] [--bin PATH] [--against BIN [--against-rev NAME]] [--with section.key=value,…] [--record DIR] [--list]"
                ));
            }
        }
    }
    if o.update && (o.against.is_some() || o.with.is_some() || o.record.is_some()) {
        return Err("--update measures this compositor alone, as it is, unrecorded".into());
    }
    if [o.against.is_some(), o.with.is_some(), o.record.is_some()]
        .iter()
        .filter(|on| **on)
        .count()
        > 1
    {
        return Err("--against, --with and --record go one at a time".into());
    }
    Ok(o)
}

/// Fake apps for home, the same everywhere: names only, no icons; and the tests' calendars.
fn data_dir() -> PathBuf {
    let dir = std::env::temp_dir().join(format!("subline-bench-data-{}", std::process::id()));
    let apps = dir.join("applications");
    std::fs::create_dir_all(&apps).unwrap();
    for i in 0..60 {
        std::fs::write(
            apps.join(format!("bench-app-{i:02}.desktop")),
            format!("[Desktop Entry]\nType=Application\nName=App {i:02}\nExec=true\n"),
        )
        .unwrap();
    }
    common::calendar::sample(&dir);
    dir
}

type Results = BTreeMap<String, Vec<BTreeMap<String, f64>>>;
type Summary = BTreeMap<String, BTreeMap<String, Value>>;

fn summaries(results: &Results) -> Summary {
    results
        .iter()
        .map(|(name, runs)| (name.clone(), summarize(runs)))
        .collect()
}

fn main() {
    let options = match parse() {
        Ok(o) => o,
        Err(err) => {
            eprintln!("{err}");
            std::process::exit(2);
        }
    };
    let gpu = !options.cpu;
    if gpu && common::dmabuf::render_node().is_none() {
        eprintln!("no render node: run with --cpu");
        std::process::exit(2);
    }
    if cfg!(debug_assertions) {
        eprintln!("note: a debug build; use tools/bench.sh (cargo bench) for numbers to compare");
    }
    let record = options
        .record
        .as_ref()
        .map(|dir| match recorder(options.pin) {
            Ok(args) => (args, dir.clone()),
            Err(err) => {
                eprintln!("{err}");
                std::process::exit(2);
            }
        });
    let paired_sides = options.against.is_some() || options.with.is_some();
    let runs = options.runs.unwrap_or(if paired_sides { 3 } else { 1 });
    let cpus = if options.pin { fastest_cpus() } else { None };
    let bin = options.bin.clone().unwrap_or_else(common::binary);
    let setup = Setup {
        bin,
        side: None,
        set: None,
        record,
        data: data_dir(),
        gpu,
        cpus: cpus.clone(),
        dumps: options.dumps.clone(),
    };
    let chosen: Vec<Scenario> = scenarios()
        .into_iter()
        .filter(|s| options.only.is_empty() || options.only.iter().any(|o| o == s.name))
        .collect();
    if chosen.is_empty() {
        eprintln!("no such scenario; --list names them");
        std::process::exit(2);
    }
    let chosen: Vec<&Scenario> = chosen.iter().collect();

    let flavor = if gpu {
        host()
    } else {
        format!("{}-cpu", host())
    };
    let meta = json!({
        "host": host(),
        "renderer": if gpu { "gles" } else { "pixman" },
        "revision": revision(),
        "runs": runs,
        "panel": PANEL,
        "cpus": cpus,
        "kernel": std::fs::read_to_string("/proc/sys/kernel/osrelease").unwrap_or_default().trim(),
    });
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let runs_dir = root().join("perf/runs");
    let _ = std::fs::create_dir_all(&runs_dir);

    // Two sides taking turns: another compositor and this one, or this one without and with
    // some settings.
    let sides = match (&options.against, &options.with) {
        (Some(old_bin), _) => Some((
            Setup {
                bin: old_bin.clone(),
                ..setup.clone()
            },
            setup.clone(),
            options
                .against_rev
                .clone()
                .unwrap_or_else(|| old_bin.display().to_string()),
            revision(),
            "against",
        )),
        (None, Some(sets)) => Some((
            setup.clone(),
            Setup {
                set: Some(sets.clone()),
                ..setup.clone()
            },
            "without".to_owned(),
            format!("with {sets}"),
            "with",
        )),
        (None, None) => None,
    };
    if let Some((old, new, old_rev, new_rev, kind)) = sides {
        let old = Setup {
            side: Some("old"),
            ..old
        };
        let new = Setup {
            side: Some("new"),
            ..new
        };
        let mut results = [Results::new(), Results::new()];
        measure(&chosen, runs, &[&old, &new], &mut results);
        let _ = std::fs::remove_dir_all(&setup.data);
        let [old_summary, new_summary] = [summaries(&results[0]), summaries(&results[1])];
        let meta = json!({ "against": old_rev, "against_bin": old.bin, "bin": new.bin, "with": new.set, "meta": meta });
        let out = runs_dir.join(format!("{flavor}-{stamp}-{kind}.json"));
        let side = |s: &Summary, r: &Results| json!({ "summary": s, "runs": r });
        std::fs::write(&out, serde_json::to_string_pretty(&json!({ "meta": meta, "old": side(&old_summary, &results[0]), "new": side(&new_summary, &results[1]) })).unwrap()).unwrap();
        eprintln!("runs written to {}", out.display());
        let worse = paired(&old_summary, &new_summary, &old_rev, &new_rev, runs);
        if worse.is_empty() {
            eprintln!("no regression against {old_rev}");
        } else {
            eprintln!("worse than {old_rev}: {}", worse.join(", "));
            std::process::exit(1);
        }
        return;
    }

    let baseline_path = root().join("perf/baseline").join(format!("{flavor}.json"));
    let baseline: Option<Value> = std::fs::read_to_string(&baseline_path)
        .ok()
        .and_then(|t| serde_json::from_str(&t).ok());

    let mut results = [Results::new()];
    measure(&chosen, runs, &[&setup], &mut results);
    let [mut results] = results;
    if let Some((_, dir)) = &setup.record {
        let _ = std::fs::remove_dir_all(&setup.data);
        // Numbers measured under perf, of another build: shown, not judged nor kept.
        table(&summaries(&results), None, true);
        profiles(dir, &chosen);
        return;
    }
    // The machine now and then runs a whole round in another state (clocks, power): a scenario
    // that fails is measured as many times again and judged on all its runs.
    if !options.update
        && let Some(baseline) = &baseline
    {
        let failed = table(&summaries(&results), Some(baseline), false);
        if !failed.is_empty() {
            eprintln!("confirming {}", failed.join(", "));
            let again: Vec<&Scenario> = chosen
                .iter()
                .copied()
                .filter(|s| failed.iter().any(|f| f == s.name))
                .collect();
            let mut more = [std::mem::take(&mut results)];
            measure(&again, runs, &[&setup], &mut more);
            [results] = more;
        }
    }
    let _ = std::fs::remove_dir_all(&setup.data);

    let summary = summaries(&results);
    let out = runs_dir.join(format!("{flavor}-{stamp}.json"));
    std::fs::write(
        &out,
        serde_json::to_string_pretty(&json!({ "meta": meta, "summary": summary, "runs": results }))
            .unwrap(),
    )
    .unwrap();
    eprintln!("runs written to {}", out.display());

    let regressions = table(&summary, baseline.as_ref(), true).len();

    if options.update {
        let mut scenarios: BTreeMap<String, Value> = baseline
            .as_ref()
            .and_then(|b| b["scenarios"].as_object())
            .map(|o| o.iter().map(|(k, v)| (k.clone(), v.clone())).collect())
            .unwrap_or_default();
        for (name, metrics) in &summary {
            scenarios.insert(name.clone(), json!(metrics));
        }
        let _ = std::fs::create_dir_all(baseline_path.parent().unwrap());
        std::fs::write(
            &baseline_path,
            serde_json::to_string_pretty(&json!({ "meta": meta, "scenarios": scenarios })).unwrap()
                + "\n",
        )
        .unwrap();
        eprintln!("baseline written to {}", baseline_path.display());
        return;
    }
    match (baseline, regressions) {
        (None, _) => eprintln!(
            "no baseline at {}: run with --update to make one",
            baseline_path.display()
        ),
        (Some(_), 0) => eprintln!("no regression"),
        (Some(_), n) => {
            eprintln!("{n} regression(s)");
            std::process::exit(1);
        }
    }
}

/// Runs each of `scenarios` `runs` times, round by round, on each of `sides` in turn, adding to
/// that side's `results`. The sides take turns going first (old, new, new, old, …), so a machine
/// that drifts over the run weighs on both alike.
fn measure<const N: usize>(
    scenarios: &[&Scenario],
    runs: usize,
    sides: &[&Setup; N],
    results: &mut [Results; N],
) {
    for round in 0..runs {
        for s in scenarios {
            for k in 0..N {
                let i = if round % 2 == 0 { k } else { N - 1 - k };
                let setup = sides[i];
                let started = Instant::now();
                let m = run(s, setup, round);
                let side = setup.side.map_or(String::new(), |s| format!(" {s}"));
                eprintln!(
                    "run {}/{} {:<14}{side} {:>5} frames  work p90 {:>6.2} ms  cpu {:>6.0} ms  ({:.1} s)",
                    round + 1,
                    runs,
                    s.name,
                    m["frames"],
                    m["work_p90_ms"],
                    m["cpu_ms"],
                    started.elapsed().as_secs_f64()
                );
                if let Some(p90) = m.get("pen_p90_ms") {
                    let ms = |name: &str| m.get(name).copied().unwrap_or(0.0);
                    eprintln!(
                        "    pen to screen p50 {:.2} p90 {:.2} p99 {:.2} ms ({:.2} / {:.2} / {:.2} frames); read>flush {:.2}, flush>commit {:.2}, commit>shown {:.2} ms at p50; missed {}",
                        ms("pen_p50_ms"),
                        p90,
                        ms("pen_p99_ms"),
                        ms("pen_p50_frames"),
                        ms("pen_p90_frames"),
                        ms("pen_p99_frames"),
                        ms("in_flush_p50_ms"),
                        ms("in_commit_p50_ms"),
                        ms("in_shown_p50_ms"),
                        ms("missed")
                    );
                    eprintln!(
                        "    a frame is begun {:.2} ms before its vblank (margin {:.2} ms)",
                        ms("lead_ms"),
                        ms("margin_ms")
                    );
                }
                if let Some(shown) = m.get("content_shown") {
                    let ms = |name: &str| m.get(name).copied().unwrap_or(0.0);
                    eprintln!(
                        "    content age (commit to shown) p50 {:.2} p90 {:.2} p99 {:.2} max {:.2} ms; {shown} commits shown, {} replaced",
                        ms("content_p50_ms"),
                        ms("content_p90_ms"),
                        ms("content_p99_ms"),
                        ms("content_max_ms"),
                        ms("content_replaced")
                    );
                }
                results[i].entry(s.name.to_owned()).or_default().push(m);
            }
        }
    }
}

/// Each scenario's medians on the old compositor and the new, each side's range over its runs,
/// and the change; a gated metric past its allowance from the old marked `!`, one better by as
/// much `+`. Returns the scenarios that got worse.
fn paired(old: &Summary, new: &Summary, old_rev: &str, new_rev: &str, runs: usize) -> Vec<String> {
    let mut worse = Vec::new();
    println!("old {old_rev} -> new {new_rev}, {runs} runs each, taking turns; median [min-max]");
    for (scenario, before) in old {
        let Some(after) = new.get(scenario) else {
            continue;
        };
        let get = |m: &BTreeMap<String, Value>, name: &str, key: &str| {
            m.get(name).and_then(|v| v[key].as_f64())
        };
        let few = get(before, "frames", "median").is_none_or(|f| f < MIN_FRAMES);
        let mut rows: Vec<(&str, String)> =
            COLUMNS.iter().map(|(n, h)| (*n, h.to_string())).collect();
        rows.extend(
            GATES
                .iter()
                .filter(|g| !COLUMNS.iter().any(|c| c.0 == g.0))
                .map(|g| (g.0, g.0.trim_end_matches("_ms").to_owned())),
        );
        rows.extend(AGES.iter().map(|(n, h)| (*n, h.to_string())));
        let kinds: Vec<&String> = before
            .keys()
            .chain(after.keys())
            .filter(|k| k.starts_with("rasters_"))
            .collect::<std::collections::BTreeSet<_>>()
            .into_iter()
            .collect();
        rows.extend(
            kinds
                .into_iter()
                .map(|k| (k.as_str(), k.replacen("rasters_", "  ", 1))),
        );
        println!(
            "\n{scenario:<14} {:>24} {:>24} {:>9}",
            "old", "new", "change"
        );
        let mut moved = Vec::new();
        for (name, heading) in rows {
            let side = |m: &BTreeMap<String, Value>| -> Option<(f64, String)> {
                let median = get(m, name, "median")?;
                Some((
                    median,
                    format!(
                        "{median:.2} [{:.2}-{:.2}]",
                        get(m, name, "min")?,
                        get(m, name, "max")?
                    ),
                ))
            };
            let (Some((was, a)), Some((now, b))) = (side(before), side(after)) else {
                continue;
            };
            let change = if was.abs() > 0.005 {
                format!("{:+.0}%", (now - was) / was * 100.0)
            } else {
                "-".into()
            };
            let mark = match GATES.iter().find(|g| g.0 == name) {
                Some(&(_, rel, abs)) if !(few && name.contains("_p")) => {
                    let allowed = (was * (1.0 + rel)).max(was + abs);
                    if now > allowed {
                        moved.push(format!(
                            "  WORSE  {name}: {was:.2} -> {now:.2} (allowed {allowed:.2})"
                        ));
                        "!"
                    } else if now < (was * (1.0 - rel)).min(was - abs) {
                        "+"
                    } else {
                        " "
                    }
                }
                _ => " ",
            };
            println!("  {heading:<12} {a:>24} {b:>24} {change:>8}{mark}");
        }
        if !moved.is_empty() {
            worse.push(scenario.clone());
        }
        for line in moved {
            println!("{line}");
        }
    }
    worse
}

/// `perf record`'s arguments for user-space cycles with call chains here: on a hybrid Intel CPU
/// only the big cores' counter (where the compositor is pinned) and their branch records give
/// user call chains; elsewhere DWARF unwinding. Tried once, so a missing or forbidden perf
/// fails before anything is measured.
fn recorder(pinned: bool) -> Result<Vec<String>, String> {
    let hybrid = Path::new("/sys/bus/event_source/devices/cpu_core").exists();
    let chains: &[&str] = if hybrid {
        &["-e", "cpu_core/cycles/u", "--call-graph", "lbr"]
    } else {
        &["-e", "cycles:u", "--call-graph", "dwarf"]
    };
    let args: Vec<String> = chains
        .iter()
        .chain(&["--user-callchains", "-F", "3999", "-N", "-q"])
        .map(|a| a.to_string())
        .collect();
    if hybrid && !pinned {
        eprintln!("note: unpinned on a hybrid CPU: what runs on the small cores is not sampled");
    }
    let probe =
        std::env::temp_dir().join(format!("subline-bench-probe-{}.data", std::process::id()));
    let out = Command::new("perf")
        .arg("record")
        .args(&args)
        .arg("-o")
        .arg(&probe)
        .args(["--", "true"])
        .output();
    let _ = std::fs::remove_file(&probe);
    let paranoid =
        std::fs::read_to_string("/proc/sys/kernel/perf_event_paranoid").unwrap_or_default();
    match out {
        Err(err) => Err(format!(
            "perf: {err}; --profile needs perf on PATH (linux-perf, linuxPackages.perf)"
        )),
        Ok(out) if !out.status.success() => Err(format!(
            "perf record {} failed (perf_event_paranoid {}): {}",
            args.join(" "),
            paranoid.trim(),
            String::from_utf8_lossy(&out.stderr).trim()
        )),
        Ok(_) => Ok(args),
    }
}

/// `perf record` attached to `pid`'s threads, writing `out`; begun once perf is attached.
fn record(args: &[String], out: &Path, pid: u32) -> std::process::Child {
    let _ = std::fs::create_dir_all(out.parent().unwrap());
    let _ = std::fs::remove_file(out);
    let child = Command::new("perf")
        .arg("record")
        .args(args)
        .arg("-o")
        .arg(out)
        .arg("-p")
        .arg(pid.to_string())
        .stdout(std::process::Stdio::null())
        .spawn()
        .expect("perf record");
    // perf writes the file's header once it has opened its events.
    let since = Instant::now();
    while !out.metadata().is_ok_and(|m| m.len() > 0) && since.elapsed() < Duration::from_secs(5) {
        std::thread::sleep(Duration::from_millis(20));
    }
    std::thread::sleep(Duration::from_millis(100));
    child
}

fn stop_recording(mut perf: std::process::Child) {
    // Safety: a signal to the child we started.
    unsafe { libc::kill(perf.id() as i32, libc::SIGINT) };
    // perf ends by raising the signal it was stopped with, once it has written the file.
    match perf.wait() {
        Ok(status)
            if status.success()
                || std::os::unix::process::ExitStatusExt::signal(&status) == Some(libc::SIGINT) => {
        }
        other => eprintln!("perf record ended with {other:?}"),
    }
}

/// Each scenario's recording: its functions by their own share of the compositor's cycles, and
/// with what they called.
fn profiles(dir: &Path, scenarios: &[&Scenario]) {
    for s in scenarios {
        let data = dir.join(format!("{}.data", s.name));
        println!("\n{} ({})", s.name, data.display());
        for (flag, title) in [
            ("--no-children", "self"),
            ("--children", "with callees (children, self)"),
        ] {
            let out = Command::new("perf")
                .args([
                    "report",
                    "--stdio",
                    "-q",
                    "-g",
                    "none",
                    "--no-inline",
                    "--sort",
                    "symbol",
                    "--percent-limit",
                    "0.2",
                    flag,
                    "-i",
                ])
                .arg(&data)
                .stderr(std::process::Stdio::null())
                .output();
            let text = out
                .map(|o| String::from_utf8_lossy(&o.stdout).into_owned())
                .unwrap_or_default();
            println!("  by {title}:");
            for line in text
                .lines()
                .map(str::trim)
                .filter(|l| !l.is_empty() && !l.starts_with('#'))
                .take(15)
            {
                let shares: Vec<&str> = line
                    .split_whitespace()
                    .take_while(|w| w.ends_with('%'))
                    .collect();
                // With call chains from branch records perf ends the line with empty columns ("-").
                let symbol = line
                    .split_once("] ")
                    .map_or(line, |(_, s)| s)
                    .trim_end_matches([' ', '-']);
                println!("    {:<16} {}", shares.join(" "), short(symbol));
            }
        }
    }
}

/// A symbol without its hash, cut to a line.
fn short(symbol: &str) -> String {
    let symbol = symbol.trim();
    let symbol = match symbol.rfind("::h") {
        Some(i)
            if symbol.len() - i == 19 && symbol[i + 3..].chars().all(|c| c.is_ascii_hexdigit()) =>
        {
            &symbol[..i]
        }
        _ => symbol,
    };
    if symbol.chars().count() > 120 {
        format!("{}…", symbol.chars().take(119).collect::<String>())
    } else {
        symbol.to_owned()
    }
}

/// Prints each scenario's medians, a gated one that regressed marked `!` and one that got
/// better `+`, the widest spread among the gated ones over the runs, and the gates that moved;
/// returns the scenarios that failed. With `print` false it only judges.
fn table(
    summary: &BTreeMap<String, BTreeMap<String, Value>>,
    baseline: Option<&Value>,
    print: bool,
) -> Vec<String> {
    let mut moved = Vec::new();
    let mut out = String::new();
    out += &format!("{:<14}", "scenario");
    for (_, heading) in COLUMNS {
        out += &format!(" {heading:>9}");
    }
    out += &format!(" {:>7}", "spread");
    out.push('\n');
    for (scenario, metrics) in summary {
        let get = |name: &str, key: &str| metrics.get(name).and_then(|m| m[key].as_f64());
        out += &format!("{scenario:<14}");
        for (name, _) in COLUMNS {
            let Some(now) = get(name, "median") else {
                out += &format!(" {:>9}", "-");
                continue;
            };
            let base = baseline.and_then(|b| b["scenarios"][scenario][name]["median"].as_f64());
            // A spread over a handful of frames says nothing.
            let few = baseline
                .and_then(|b| b["scenarios"][scenario]["frames"]["median"].as_f64())
                .is_none_or(|f| f < MIN_FRAMES)
                && name.contains("_p");
            let mark = match (base, GATES.iter().find(|g| g.0 == *name)) {
                (Some(base), Some(&(_, rel, abs))) if !few => {
                    let allowed = (base * (1.0 + rel)).max(base + abs);
                    if now > allowed {
                        moved.push(format!("REGRESSED {scenario} {name}: {base:.2} -> {now:.2} (allowed {allowed:.2})"));
                        "!"
                    } else if now < (base * (1.0 - rel)).min(base - abs) {
                        moved.push(format!(
                            "better    {scenario} {name}: {base:.2} -> {now:.2}"
                        ));
                        "+"
                    } else {
                        " "
                    }
                }
                _ => " ",
            };
            out += &format!(" {:>8}{mark}", format!("{now:.2}"));
        }
        // Counts of a few frames swing by whole numbers; the spread is of the measured ones.
        let widest = GATES
            .iter()
            .filter(|g| g.0.ends_with("_ms") || g.0.ends_with("_mb"))
            .filter(|g| {
                !g.0.contains("_p") || get("frames", "median").is_some_and(|f| f >= MIN_FRAMES)
            })
            .filter_map(|g| {
                Some(
                    (get(g.0, "max")? - get(g.0, "min")?)
                        / get(g.0, "median").filter(|m| *m > 0.05)?,
                )
            })
            .fold(0.0, f64::max);
        out += &format!(" {:>6.0}%", widest * 100.0);
        out.push('\n');
    }
    let mut failed: Vec<String> = Vec::new();
    for line in moved {
        if line.starts_with("REGRESSED") {
            let scenario = line
                .split_whitespace()
                .nth(1)
                .unwrap_or_default()
                .to_owned();
            if !failed.contains(&scenario) {
                failed.push(scenario);
            }
        }
        out += &format!("{line}\n");
    }
    if print {
        print!("{out}");
    }
    failed
}
