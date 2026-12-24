//! Windows, grids and displays changed at random, in seeded sequences: windows tiled, floating
//! (pip), with a dialog, fullscreen and in drawers. The compositor checks its own invariants after
//! each change in debug builds and dies when one breaks; the state it tells over IPC is checked
//! here. The pointer moves but never clicks: a click on home starts an app.

mod common;

use std::sync::atomic::Ordering;

use common::{
    Compositor,
    client::{Spec, TestWindow},
    wait_for,
};
use subline_ipc::{Action, OutputChange, Request, ShellState, Socket};

/// xorshift64*: each seed the same sequence on every run.
struct Rng(u64);

impl Rng {
    fn new(seed: u64) -> Self {
        Self(seed.wrapping_mul(0x9e37_79b9_7f4a_7c15) | 1)
    }

    fn below(&mut self, n: usize) -> usize {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        (self.0.wrapping_mul(0x2545_f491_4f6c_dd1d) % n.max(1) as u64) as usize
    }

    fn pick<'a, T>(&mut self, of: &'a [T]) -> &'a T {
        &of[self.below(of.len())]
    }
}

const ACTIONS: [Action; 21] = [
    Action::FocusLeft,
    Action::FocusRight,
    Action::FocusUp,
    Action::FocusDown,
    Action::MoveTileLeft,
    Action::MoveTileRight,
    Action::MoveTileUp,
    Action::MoveTileDown,
    Action::CycleSplit,
    Action::CycleTileMode,
    Action::MaximizeTile,
    Action::Overview,
    Action::Home,
    Action::MoveWindowToDisplayLeft,
    Action::MoveWindowToDisplayRight,
    Action::FocusDefaultCell,
    Action::GrowTile,
    Action::ToggleFullscreen,
    Action::SendToDrawer,
    Action::ToggleDrawer,
    Action::EdgeMode,
];

const DRAWER_BUTTONS: [&str; 4] = ["take-out", "maximize", "hide", "close"];

/// How a window opened at random is: a tile, a browser's floating video (the built-in pip
/// rule), or a tile with a dialog of its own.
#[derive(Debug, Clone, Copy)]
enum Opened {
    Tile,
    Pip,
    Dialog,
}

/// Windows first: they hang up before the compositor goes.
struct Run {
    windows: Vec<TestWindow>,
    compositor: Compositor,
    opened: usize,
    rng: Rng,
    log: Vec<String>,
}

impl Run {
    /// Sends `request`; a refusal (no such display, the last one turned off) is no failure.
    fn send(&mut self, request: Request) {
        self.log.push(format!("{request:?}"));
        let sent = Socket::connect_to(&self.compositor.ipc).and_then(|mut s| s.send(&request));
        if sent.is_err() {
            self.fail("the compositor stopped answering");
        }
    }

    fn fail(&mut self, what: &str) -> ! {
        let alive = self.compositor.alive();
        panic!(
            "{what} (alive: {alive}) after:\n  {}",
            self.log.join("\n  ")
        );
    }

    fn state(&mut self) -> ShellState {
        match Socket::connect_to(&self.compositor.ipc).and_then(|mut s| s.send(&Request::State)) {
            Ok(Ok(subline_ipc::Response::State(state))) => state,
            _ => self.fail("no state"),
        }
    }

    fn outputs(&mut self) -> Vec<String> {
        match Socket::connect_to(&self.compositor.ipc).and_then(|mut s| s.send(&Request::Outputs)) {
            Ok(Ok(subline_ipc::Response::Outputs(o))) => {
                o.outputs.into_iter().map(|o| o.name).collect()
            }
            _ => self.fail("no outputs"),
        }
    }

    /// Every window the state places: in the grids, floating and in drawers.
    fn placed(state: &ShellState) -> Vec<u64> {
        state
            .grids
            .iter()
            .flat_map(|g| g.windows.iter().copied())
            .chain(state.pip.iter().map(|p| p.window.id))
            .chain(
                state
                    .drawers
                    .iter()
                    .filter_map(|d| d.window.as_ref().map(|w| w.id)),
            )
            .collect()
    }

    fn open(&mut self, how: Opened) {
        self.opened += 1;
        let app = match how {
            Opened::Pip => format!("firefox-random-{}", self.opened),
            Opened::Tile | Opened::Dialog => format!("random-{}", self.opened),
        };
        self.log.push(format!("open {app} ({how:?})"));
        let wayland = &self.compositor.wayland;
        let window = match how {
            Opened::Tile => TestWindow::open(wayland, &app, 0xff808080),
            Opened::Pip => TestWindow::open_spec(
                wayland,
                &app,
                0xff808080,
                Spec {
                    title: Some("Picture-in-Picture".into()),
                    ..Default::default()
                },
            ),
            Opened::Dialog => TestWindow::open_with_dialog(wayland, &app, 0xff808080),
        };
        wait_for("the window drawn", || {
            (window.drawn_width.load(Ordering::Relaxed) > 0).then_some(())
        });
        self.windows.push(window);
    }

    fn step(&mut self) {
        let outputs = self.outputs();
        match self.rng.below(22) {
            0..=2 if self.windows.len() < 6 => {
                let how =
                    *self
                        .rng
                        .pick(&[Opened::Tile, Opened::Tile, Opened::Pip, Opened::Dialog]);
                self.open(how);
            }
            16 => {
                let drawers = self.state().drawers.len();
                let n = 1 + self.rng.below(drawers + 1);
                self.send(Request::Drawer(n));
            }
            17 => {
                let drawers = self.state().drawers;
                if !drawers.is_empty() {
                    let drawer = self.rng.pick(&drawers).drawer;
                    let button = self.rng.pick(&DRAWER_BUTTONS).to_string();
                    self.send(Request::DrawerButton { drawer, button });
                }
            }
            18 => {
                let ids = Self::placed(&self.state());
                if !ids.is_empty() {
                    let id = *self.rng.pick(&ids);
                    self.send(Request::CloseWindow(id));
                }
            }
            19 => {
                let ids = Self::placed(&self.state());
                if !ids.is_empty() {
                    let id = *self.rng.pick(&ids);
                    self.send(Request::FocusWindow(id));
                }
            }
            3 => self.send(Request::action(Action::CloseWindow)),
            4 => {
                let n = 1 + self.rng.below(9);
                self.send(Request::grid(n));
            }
            5 => {
                let n = 1 + self.rng.below(9);
                self.send(Request::send_to_grid(n));
            }
            6 => {
                let x = self.rng.below(5) as i32 - 2;
                let y = self.rng.below(5) as i32 - 2;
                self.send(Request::cell(x, y));
            }
            7..=9 => {
                let action = *self.rng.pick(&ACTIONS);
                self.send(Request::action(action));
            }
            10 if outputs.len() < 3 => {
                let size = *self.rng.pick(&[[1280, 720], [1920, 1080], [800, 1280]]);
                self.send(Request::OutputAdd { size, scale: None });
            }
            11 if outputs.len() > 1 => {
                let name = self.rng.pick(&outputs[1..]).clone();
                self.send(Request::OutputRemove { name });
            }
            12 => {
                let name = self.rng.pick(&outputs).clone();
                let enabled = self.rng.below(2) == 0;
                self.send(Request::OutputSet(vec![OutputChange {
                    name,
                    enabled: Some(enabled),
                    ..Default::default()
                }]));
            }
            13 if outputs.len() > 1 => {
                let name = self.rng.pick(&outputs).clone();
                let source = match self.rng.below(3) {
                    0 => String::new(),
                    _ => self.rng.pick(&outputs).clone(),
                };
                self.send(Request::OutputSet(vec![OutputChange {
                    name,
                    mirror: Some(source),
                    ..Default::default()
                }]));
            }
            15 => {
                let name = self.rng.pick(&outputs).clone();
                let transform = Some(self.rng.pick(&["normal", "90", "180", "270"]).to_string());
                let scale = Some(*self.rng.pick(&[1.0, 1.25, 2.0]));
                self.send(Request::OutputSet(vec![OutputChange {
                    name,
                    transform,
                    scale,
                    ..Default::default()
                }]));
            }
            14 => {
                let (dx, dy) = (
                    self.rng.below(4001) as f64 - 2000.0,
                    self.rng.below(2001) as f64 - 1000.0,
                );
                self.send(Request::PointerMotion { dx, dy });
            }
            _ => {
                let action = *self.rng.pick(&ACTIONS);
                self.send(Request::action(action));
            }
        }
    }

    /// What the compositor tells holds together, once the windows closed have gone.
    fn check(&mut self) {
        let open = |run: &mut Run| {
            run.windows.retain(|w| !w.closed.load(Ordering::Relaxed));
            run.windows.len()
        };
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
        let state = loop {
            let state = self.state();
            let held = Self::placed(&state).len();
            if held == open(self) {
                break state;
            }
            if std::time::Instant::now() > deadline {
                let grids: Vec<_> = state
                    .grids
                    .iter()
                    .map(|g| (g.number, g.windows.clone()))
                    .collect();
                self.fail(&format!(
                    "{held} windows placed (grids {grids:?}, {} floating, drawers {:?}), {} open",
                    state.pip.len(),
                    state
                        .drawers
                        .iter()
                        .map(|d| d.window.as_ref().map(|w| w.id))
                        .collect::<Vec<_>>(),
                    self.windows.len()
                ));
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        };
        let mut problems = Vec::new();
        let mut ids = Self::placed(&state);
        ids.sort_unstable();
        if ids.windows(2).any(|w| w[0] == w[1]) {
            problems.push("a window in two places".to_owned());
        }
        if !state.displays.is_empty() && state.displays.iter().filter(|d| d.focused).count() != 1 {
            problems.push("not one display focused".to_owned());
        }
        for (i, d) in state.displays.iter().enumerate() {
            if state.displays[..i].iter().any(|o| o.grid == d.grid) {
                problems.push(format!("grid {} on two displays", d.grid));
            }
            match state.grids.iter().find(|g| g.number == d.grid) {
                Some(g) if g.shown && g.display.as_deref() == Some(d.output.as_str()) => {}
                other => problems.push(format!("{} shows {:?}", d.output, other)),
            }
        }
        for g in &state.grids {
            if g.shown != state.displays.iter().any(|d| d.grid == g.number) {
                problems.push(format!("grid {} shown: {}", g.number, g.shown));
            }
        }
        if !problems.is_empty() {
            self.fail(&problems.join(", "));
        }
        if !self.compositor.alive() {
            self.fail("the compositor died");
        }
    }
}

const GRID: &str = "version = 1\n";
const ROW: &str = "version = 1\n[grid]\nrows = 1\ncolumns = 5\n";
const TALL: &str = "version = 1\n[grid]\nrows = 5\ncolumns = 3\n";
const ONE: &str = "version = 1\n[grid]\nrows = 1\ncolumns = 1\n";

/// Each seed on a compositor of its own; halfway the grids change size under the windows.
fn run(size: &str, configs: [&str; 2], seeds: std::ops::Range<u64>, steps: usize) {
    for seed in seeds {
        let compositor = Compositor::new(size).config(configs[0]).start();
        let mut run = Run {
            windows: Vec::new(),
            compositor,
            opened: 0,
            rng: Rng::new(seed),
            log: vec![format!("seed {seed}")],
        };
        for step in 0..steps {
            if step == steps / 2 {
                run.log.push(format!("configure {:?}", configs[1]));
                run.compositor.configure(configs[1]);
            }
            run.step();
            run.check();
        }
    }
}

#[test]
fn grids_and_displays_at_random() {
    run("1520x952", [GRID, ROW], 0..6, 200);
}

#[test]
fn grids_on_two_displays_at_random() {
    run("1520x952,1280x720", [TALL, GRID], 10..16, 200);
}

#[test]
fn grids_on_a_turned_display_at_random() {
    run("952x1520", [ONE, GRID], 20..26, 200);
}
