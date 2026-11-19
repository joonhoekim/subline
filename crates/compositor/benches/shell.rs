//! The shell's frame cost, scenario by scenario, on a headless GPU in a release build: each
//! scenario starts its own `subline --headless --gpu`, warms up, then records `perf` while test
//! clients and IPC drive it, along with the process's CPU time and memory. Runs every scenario
//! `--runs` times, writes the runs to perf/runs/, and compares the medians with the committed
//! baseline perf/baseline/<host>.json (`--update` writes it). `tools/bench.sh` runs it.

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
    runs: usize,
    only: Vec<String>,
    update: bool,
    cpu: bool,
    pin: bool,
    dumps: Option<PathBuf>,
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
struct Setup {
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
        let mut envs: Vec<(&str, &Path)> = vec![("XDG_DATA_DIRS", &self.data), ("XDG_DATA_HOME", &self.data)];
        if let Some(address) = &address {
            envs.push(("DBUS_SESSION_BUS_ADDRESS", address));
        }
        // The child keeps the mask of the thread that starts it.
        let all_cpus = self.cpus.as_ref().map(|cpus| set_affinity(cpus));
        let c = Compositor::new(size).args(&all).envs(&envs).config(config.unwrap_or("version = 1\n")).start();
        if let Some(Some(before)) = all_cpus {
            set_affinity(&before);
        }
        Bench { c, epoch: Instant::now(), _bus: bus, pen: Default::default() }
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
            let j = events[i..].iter().position(|e| e.0 != t).map_or(events.len(), |k| i + k);
            if let Some(wait) = Duration::from_micros(t - first.0).checked_sub(start.elapsed()) {
                std::thread::sleep(wait);
            }
            let batch: Events = events[i..j].iter().map(|&(t, s, k, p)| (t - first.0 + shift, s, k, p)).collect();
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
                events.push((t, 0, "motion", (last.0 + (next.0 - last.0) * f, last.1 + (next.1 - last.1) * f)));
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
    let window: Box<dyn std::any::Any> = Box::new(TestWindow::open(&c.wayland, &app, 0xff3060c0u32 + 0x101010 * i as u32));
    wait_for(&app, || (c.focused_app()? == app).then_some(()));
    vec![window]
}

fn windows(c: &Compositor, n: usize) -> Vec<Box<dyn std::any::Any>> {
    let colors = [0xff3060c0u32, 0xffc06030, 0xff30a060, 0xffa03080, 0xff808020, 0xff2090a0];
    let mut open: Vec<Box<dyn std::any::Any>> = Vec::new();
    for i in 0..n {
        let app = format!("bench.{i}");
        open.push(Box::new(TestWindow::open(&c.wayland, &app, colors[i % colors.len()])));
        wait_for(&app, || (c.focused_app()? == app).then_some(()));
    }
    c.wait_still();
    open
}

/// The panel at 120 Hz with a window that inks: `framed` at its frame callbacks, as a toolkit
/// does, else as each sample comes.
fn pen_setup(s: &Setup, framed: bool) -> (Bench, Vec<Box<dyn std::any::Any>>) {
    let b = s.start(PANEL, None, &[], None);
    b.c.send(Request::OutputSet(vec![subline_ipc::OutputChange { name: "headless".into(), mode: Some("1904x3040@120".into()), ..Default::default() }]));
    let window = b.c.open_pen("bench.pen", PenSpec { framed, ..Default::default() });
    b.still();
    (b, vec![Box::new(window)])
}

/// A pen at the device's 133 samples a second, three seconds of ink.
fn pen_body(b: &Bench, open: &[Box<dyn std::any::Any>]) {
    let window = open[0].downcast_ref::<PenWindow>().unwrap();
    let took = common::pen::circle(&|kind, at, pressure| b.c.pen(kind, at, pressure), window, 133.0, 3.0);
    *b.pen.lock().unwrap() = took;
}

fn scenarios() -> Vec<Scenario> {
    vec![
        Scenario { name: "pen", setup: |s| pen_setup(s, true), body: pen_body },
        Scenario { name: "pen-direct", setup: |s| pen_setup(s, false), body: pen_body },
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
                for (i, cell) in [4, 7, 3, 5].into_iter().enumerate() {
                    b.c.send(Request::Workspace(cell));
                    open.extend(windows_named(&b.c, i));
                }
                b.still();
                (b, open)
            },
            body: |b, _| {
                for cell in [7, 3, 5, 4, 3, 7, 5, 4] {
                    b.c.send(Request::Workspace(cell));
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
                w.push(Box::new(TestWindow::open_typing(&b.c.wayland, "bench.typing", 0xff202020)));
                wait_for("keyboard up", || b.c.state().osk.then_some(()));
                b.c.wait_still();
                (b, w)
            },
            body: |b, _| type_on_keyboard(b),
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
                wait_for("the calendar read", || (b.c.state().calendar_events > 0).then_some(()));
                b.still();
                // The months slide under the finger, both ways, then a day, the arrows, today.
                for (from, to) in [(650.0, 300.0), (650.0, 300.0), (300.0, 650.0), (300.0, 650.0)] {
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
                wait_for("notification server", || notify(&address, "ready").then_some(()));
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
                    None => Box::new(TestWindow::open_framed(&b.c.wayland, "bench.video", 0xff102030)),
                };
                wait_for("the video", || (b.c.focused_app()? == "bench.video").then_some(()));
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
                let config = format!("version = 1\n[shaders]\nchain = [\"{}\"]\n", shader.display());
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
                let tile = state.workspaces[state.active_workspace].columns[0].tile.unwrap_or([0, 0, 476, 1520]);
                let center = if tile[2] < W as i32 {
                    at((tile[0] + tile[2] - 4) as f64, (tile[1] + tile[3] / 2) as f64)
                } else {
                    at((tile[0] + tile[2] / 2) as f64, (tile[1] + tile[3] - 4) as f64)
                };
                let mut events: Events = vec![(0, 0, "down", center)];
                let mut t = 700_000;
                let mut last = center;
                for next in [at(700.0, 400.0), at(700.0, 1200.0), at(200.0, 1200.0), center] {
                    for i in 1..=30 {
                        let f = i as f64 / 30.0;
                        t += 8_000;
                        events.push((t, 0, "motion", (last.0 + (next.0 - last.0) * f, last.1 + (next.1 - last.1) * f)));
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
                let video: Box<dyn std::any::Any> = match DmabufWindow::open(&b.c.wayland, "bench.video", 0xff102030, true) {
                    Some(v) => Box::new(v),
                    None => Box::new(TestWindow::open_framed(&b.c.wayland, "bench.video", 0xff102030)),
                };
                wait_for("the video", || (b.c.focused_app()? == "bench.video").then_some(()));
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
    use common::keys::{at as key, letter};
    let (shift, symbols, language, backspace) = (key(3, 1.0), key(2, 0.875), key(4, 3.875), key(0, 14.0));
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
    b.still();
}

fn notify(address: &str, summary: &str) -> bool {
    Command::new("gdbus")
        .args(["call", "--session", "--dest", "org.freedesktop.Notifications", "--object-path", "/org/freedesktop/Notifications"])
        .args(["--method", "org.freedesktop.Notifications.Notify", "bench", "0", "''", summary, "본문", "[]", "{}", "--", "-1"])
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
            let cpus: Vec<usize> = read(&p, "related_cpus")?.split_whitespace().filter_map(|c| c.parse().ok()).collect();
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
        Some((0..libc::CPU_SETSIZE as usize).filter(|&c| libc::CPU_ISSET(c, &old)).collect())
    }
}

/// The process's time on a CPU, its threads' summed, ns: the scheduler's own count where the
/// kernel keeps one per thread, else utime + stime in clock ticks (10 ms).
fn cpu_ns(pid: u32) -> u64 {
    let exec = |text: String| -> Option<u64> {
        let line = text.lines().find(|l| l.starts_with("se.sum_exec_runtime"))?;
        Some((line.split(':').nth(1)?.trim().parse::<f64>().ok()? * 1e6) as u64)
    };
    let tasks: Vec<u64> = std::fs::read_dir(format!("/proc/{pid}/task"))
        .into_iter()
        .flatten()
        .filter_map(|t| exec(std::fs::read_to_string(t.ok()?.path().join("sched")).ok()?))
        .collect();
    (!tasks.is_empty()).then(|| tasks.iter().sum()).unwrap_or_else(|| {
        let stat = std::fs::read_to_string(format!("/proc/{pid}/stat")).unwrap_or_default();
        let fields: Vec<&str> = stat.rsplit(')').next().unwrap_or("").split_whitespace().collect();
        let ticks: u64 = [11, 12].iter().filter_map(|&i| fields.get(i)?.parse::<u64>().ok()).sum();
        ticks * 10_000_000
    })
}

/// VmRSS and VmHWM, MB.
fn memory(pid: u32) -> (f64, f64) {
    let status = std::fs::read_to_string(format!("/proc/{pid}/status")).unwrap_or_default();
    let field = |name: &str| status.lines().find(|l| l.starts_with(name)).and_then(|l| l.split_whitespace().nth(1)?.parse::<f64>().ok()).unwrap_or(0.0) / 1024.0;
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
    let cpu = cpu_ns(pid);
    let started = Instant::now();
    (scenario.body)(&b, &open);
    b.still();
    let wall = started.elapsed();
    let cpu = cpu_ns(pid) - cpu;
    let status = perf(&b.c, PerfCommand::Status);
    let dump = b.c.dir().join("bench.jsonl");
    perf(&b.c, PerfCommand::Dump { path: dump.clone() });
    let (rss, hwm) = memory(pid);
    if let Some(dir) = &setup.dumps {
        let _ = std::fs::create_dir_all(dir);
        let _ = std::fs::copy(&dump, dir.join(format!("{}-{}.jsonl", scenario.name, round + 1)));
    }
    let frames: Vec<Value> = std::fs::read_to_string(&dump).unwrap_or_default().lines().filter_map(|l| serde_json::from_str(l).ok()).collect();
    drop(open);

    let ms = |f: &Value, key: &str| f[key].as_u64().map(|us| us as f64 / 1000.0);
    let drawn: Vec<&Value> = frames.iter().filter(|f| f["queued"] == true).collect();
    let mut m = BTreeMap::new();
    m.insert("frames".into(), status.frames as f64);
    m.insert("drawn".into(), drawn.len() as f64);
    m.insert("slow".into(), status.slow as f64);
    m.insert("late".into(), (status.gaps[2] + status.gaps[3]) as f64);
    spread(frames.iter().filter_map(|f| ms(f, "build_us")).collect(), "build", &mut m);
    spread(frames.iter().filter_map(|f| ms(f, "render_us")).collect(), "render", &mut m);
    spread(drawn.iter().filter_map(|f| ms(f, "submit_us")).collect(), "gpu", &mut m);
    spread(frames.iter().map(|f| ms(f, "build_us").unwrap_or(0.0) + ms(f, "render_us").unwrap_or(0.0) + ms(f, "submit_us").unwrap_or(0.0)).collect(), "work", &mut m);
    for other in status.outputs.iter().skip(1) {
        m.insert(format!("{}_frames", other.name), other.frames as f64);
        if let Some(render) = &other.render {
            m.insert(format!("{}_render_p90_ms", other.name), render.p90_us as f64 / 1000.0);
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
    m.insert("missed".into(), status.missed as f64);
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
            for (name, s) in [("in_read", &input.read), ("in_flush", &input.flush), ("in_commit", &input.commit), ("in_shown", &input.shown), ("in_total", &input.total)] {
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
    ("cpu_ms", "cpu ms"),
    ("cpu_pct", "cpu %"),
    ("rss_mb", "rss MB"),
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
            (name.clone(), json!({ "median": round(m), "min": round(v[0]), "max": round(v[v.len() - 1]) }))
        })
        .collect()
}

fn host() -> String {
    std::fs::read_to_string("/proc/sys/kernel/hostname").map(|h| h.trim().to_owned()).unwrap_or_else(|_| "unknown".into())
}

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).ancestors().nth(2).unwrap().to_owned()
}

fn revision() -> String {
    Command::new("git").args(["-C", &root().to_string_lossy(), "describe", "--always", "--dirty"]).output().ok().map(|o| String::from_utf8_lossy(&o.stdout).trim().to_owned()).unwrap_or_default()
}

fn parse() -> Result<Options, String> {
    let mut o = Options { runs: 1, only: Vec::new(), update: false, cpu: false, pin: true, dumps: None };
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--bench" => {}
            "--runs" => o.runs = args.next().and_then(|n| n.parse().ok()).filter(|&n| n > 0).ok_or("--runs N")?,
            "--only" => o.only = args.next().ok_or("--only a,b")?.split(',').map(str::to_owned).collect(),
            "--update" => o.update = true,
            "--cpu" => o.cpu = true,
            "--no-pin" => o.pin = false,
            "--dumps" => o.dumps = Some(args.next().ok_or("--dumps DIR")?.into()),
            "--list" => {
                for s in scenarios() {
                    println!("{}", s.name);
                }
                std::process::exit(0);
            }
            other => return Err(format!("unknown argument {other}; usage: bench [--runs N] [--only a,b] [--update] [--cpu] [--no-pin] [--dumps DIR] [--list]")),
        }
    }
    Ok(o)
}

/// Fake apps for home, the same everywhere: names only, no icons; and the tests' calendars.
fn data_dir() -> PathBuf {
    let dir = std::env::temp_dir().join(format!("subline-bench-data-{}", std::process::id()));
    let apps = dir.join("applications");
    std::fs::create_dir_all(&apps).unwrap();
    for i in 0..60 {
        std::fs::write(apps.join(format!("bench-app-{i:02}.desktop")), format!("[Desktop Entry]\nType=Application\nName=App {i:02}\nExec=true\n")).unwrap();
    }
    common::calendar::sample(&dir);
    dir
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
    let cpus = if options.pin { fastest_cpus() } else { None };
    let setup = Setup { data: data_dir(), gpu, cpus: cpus.clone(), dumps: options.dumps.clone() };
    let chosen: Vec<Scenario> = scenarios().into_iter().filter(|s| options.only.is_empty() || options.only.iter().any(|o| o == s.name)).collect();
    if chosen.is_empty() {
        eprintln!("no such scenario; --list names them");
        std::process::exit(2);
    }

    let flavor = if gpu { host() } else { format!("{}-cpu", host()) };
    let baseline_path = root().join("perf/baseline").join(format!("{flavor}.json"));
    let baseline: Option<Value> = std::fs::read_to_string(&baseline_path).ok().and_then(|t| serde_json::from_str(&t).ok());

    let mut results: BTreeMap<String, Vec<BTreeMap<String, f64>>> = BTreeMap::new();
    measure(&chosen.iter().collect::<Vec<_>>(), options.runs, &setup, &mut results);
    // The machine now and then runs a whole round in another state (clocks, power): a scenario
    // that fails is measured as many times again and judged on all its runs.
    if !options.update
        && let Some(baseline) = &baseline
    {
        let summary: BTreeMap<String, BTreeMap<String, Value>> = results.iter().map(|(name, runs)| (name.clone(), summarize(runs))).collect();
        let failed = table(&summary, Some(baseline), false);
        if !failed.is_empty() {
            eprintln!("confirming {}", failed.join(", "));
            let again: Vec<&Scenario> = chosen.iter().filter(|s| failed.iter().any(|f| f == s.name)).collect();
            measure(&again, options.runs, &setup, &mut results);
        }
    }
    let _ = std::fs::remove_dir_all(&setup.data);

    let summary: BTreeMap<String, BTreeMap<String, Value>> = results.iter().map(|(name, runs)| (name.clone(), summarize(runs))).collect();
    let meta = json!({
        "host": host(),
        "renderer": if gpu { "gles" } else { "pixman" },
        "revision": revision(),
        "runs": options.runs,
        "panel": PANEL,
        "cpus": cpus,
        "kernel": std::fs::read_to_string("/proc/sys/kernel/osrelease").unwrap_or_default().trim(),
    });
    let stamp = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
    let runs_dir = root().join("perf/runs");
    let _ = std::fs::create_dir_all(&runs_dir);
    let out = runs_dir.join(format!("{flavor}-{stamp}.json"));
    let raw: BTreeMap<&String, &Vec<BTreeMap<String, f64>>> = results.iter().collect();
    std::fs::write(&out, serde_json::to_string_pretty(&json!({ "meta": meta, "summary": summary, "runs": raw })).unwrap()).unwrap();
    eprintln!("runs written to {}", out.display());

    let regressions = table(&summary, baseline.as_ref(), true).len();

    if options.update {
        let mut scenarios: BTreeMap<String, Value> = baseline.as_ref().and_then(|b| b["scenarios"].as_object()).map(|o| o.iter().map(|(k, v)| (k.clone(), v.clone())).collect()).unwrap_or_default();
        for (name, metrics) in &summary {
            scenarios.insert(name.clone(), json!(metrics));
        }
        let _ = std::fs::create_dir_all(baseline_path.parent().unwrap());
        std::fs::write(&baseline_path, serde_json::to_string_pretty(&json!({ "meta": meta, "scenarios": scenarios })).unwrap() + "\n").unwrap();
        eprintln!("baseline written to {}", baseline_path.display());
        return;
    }
    match (baseline, regressions) {
        (None, _) => eprintln!("no baseline at {}: run with --update to make one", baseline_path.display()),
        (Some(_), 0) => eprintln!("no regression"),
        (Some(_), n) => {
            eprintln!("{n} regression(s)");
            std::process::exit(1);
        }
    }
}

/// Runs each of `scenarios` `runs` times, round by round, adding to `results`.
fn measure(scenarios: &[&Scenario], runs: usize, setup: &Setup, results: &mut BTreeMap<String, Vec<BTreeMap<String, f64>>>) {
    for round in 0..runs {
        for s in scenarios {
            let started = Instant::now();
            let m = run(s, setup, round);
            eprintln!("run {}/{} {:<14} {:>5} frames  work p90 {:>6.2} ms  cpu {:>6.0} ms  ({:.1} s)", round + 1, runs, s.name, m["frames"], m["work_p90_ms"], m["cpu_ms"], started.elapsed().as_secs_f64());
            if let Some(p90) = m.get("pen_p90_ms") {
                let ms = |name: &str| m.get(name).copied().unwrap_or(0.0);
                eprintln!(
                    "    pen to screen p50 {:.2} p90 {:.2} p99 {:.2} ms ({:.2} / {:.2} / {:.2} frames); read>flush {:.2}, flush>commit {:.2}, commit>shown {:.2} ms at p50; missed {}",
                    ms("pen_p50_ms"), p90, ms("pen_p99_ms"), ms("pen_p50_frames"), ms("pen_p90_frames"), ms("pen_p99_frames"), ms("in_flush_p50_ms"), ms("in_commit_p50_ms"), ms("in_shown_p50_ms"), ms("missed")
                );
                eprintln!("    a frame is begun {:.2} ms before its vblank (margin {:.2} ms)", ms("lead_ms"), ms("margin_ms"));
            }
            results.entry(s.name.to_owned()).or_default().push(m);
        }
    }
}

/// Prints each scenario's medians, a gated one that regressed marked `!` and one that got
/// better `+`, the widest spread among the gated ones over the runs, and the gates that moved;
/// returns the scenarios that failed. With `print` false it only judges.
fn table(summary: &BTreeMap<String, BTreeMap<String, Value>>, baseline: Option<&Value>, print: bool) -> Vec<String> {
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
            let few = baseline.and_then(|b| b["scenarios"][scenario]["frames"]["median"].as_f64()).is_none_or(|f| f < MIN_FRAMES) && name.contains("_p");
            let mark = match (base, GATES.iter().find(|g| g.0 == *name)) {
                (Some(base), Some(&(_, rel, abs))) if !few => {
                    let allowed = (base * (1.0 + rel)).max(base + abs);
                    if now > allowed {
                        moved.push(format!("REGRESSED {scenario} {name}: {base:.2} -> {now:.2} (allowed {allowed:.2})"));
                        "!"
                    } else if now < (base * (1.0 - rel)).min(base - abs) {
                        moved.push(format!("better    {scenario} {name}: {base:.2} -> {now:.2}"));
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
            .filter(|g| !g.0.contains("_p") || get("frames", "median").is_some_and(|f| f >= MIN_FRAMES))
            .filter_map(|g| Some((get(g.0, "max")? - get(g.0, "min")?) / get(g.0, "median").filter(|m| *m > 0.05)?))
            .fold(0.0, f64::max);
        out += &format!(" {:>6.0}%", widest * 100.0);
        out.push('\n');
    }
    let mut failed: Vec<String> = Vec::new();
    for line in moved {
        if line.starts_with("REGRESSED") {
            let scenario = line.split_whitespace().nth(1).unwrap_or_default().to_owned();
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
