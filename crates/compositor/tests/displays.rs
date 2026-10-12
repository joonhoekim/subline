mod common;

use std::sync::atomic::Ordering;

use common::{Compositor, client::TestWindow, wait_for};
use subline_ipc::{PerfCommand, Request, Response, Socket};

const BACKDROP: [u8; 3] = [28, 30, 35];

fn open(compositor: &Compositor, app: &str) -> TestWindow {
    let w = TestWindow::open(&compositor.wayland, app, 0xff808080);
    wait_for(app, || (compositor.focused_app()? == app).then_some(()));
    wait_for("first buffer", || (w.drawn_width.load(Ordering::Relaxed) > 0).then_some(()));
    w
}

/// Each cell's windows and tiles, and the active cell.
fn cells(compositor: &Compositor) -> (Vec<Vec<(u64, Option<[i32; 4]>)>>, usize) {
    let state = compositor.state();
    (state.workspaces.iter().map(|w| w.columns.iter().map(|c| (c.window.id, c.tile)).collect()).collect(), state.active_workspace)
}

/// Each cell's windows.
fn ids(compositor: &Compositor) -> Vec<Vec<u64>> {
    compositor.state().workspaces.iter().map(|w| w.columns.iter().map(|c| c.window.id).collect()).collect()
}

/// Each display's cell, and which has the keyboard.
fn displays(compositor: &Compositor) -> (Vec<Option<usize>>, usize) {
    let displays = compositor.state().displays;
    (displays.iter().map(|d| d.cell).collect(), displays.iter().position(|d| d.focused).unwrap())
}

/// Pixels in the box at `(x, y)` that are not the plain backdrop.
fn drawn_near(shot: &common::Shot, (x, y): (usize, usize)) -> usize {
    (y..(y + 32).min(shot.height)).flat_map(|y| (x..(x + 32).min(shot.width)).map(move |x| (x, y))).filter(|&p| shot.pixel(p) != BACKDROP).count()
}

#[test]
fn a_monitor_lies_right_of_the_panel_and_draws_its_own() {
    let compositor = Compositor::start_rotated("1520x952,1280x720", 0);
    let outputs = compositor.outputs();
    let names: Vec<&str> = outputs.outputs.iter().map(|o| o.name.as_str()).collect();
    assert_eq!(names, ["headless", "headless-2"]);
    assert!(outputs.outputs[0].builtin && outputs.outputs[0].primary);
    assert!(!outputs.outputs[1].builtin && !outputs.outputs[1].primary);
    assert_eq!(outputs.outputs[0].logical, [0, 0, 1520, 952]);
    assert_eq!(outputs.outputs[1].logical, [1520, 0, 1280, 720]);

    let main = compositor.screenshot();
    let monitor = compositor.screenshot_of(Some("headless-2"));
    assert_eq!((main.width, main.height), (1520, 952));
    assert_eq!((monitor.width, monitor.height), (1280, 720));
    assert_eq!(monitor.pixel((640, 360)), BACKDROP, "an empty monitor shows the backdrop");
    assert_ne!(main.pixel((760, 10)), BACKDROP, "the panel still has its strip");
}

#[test]
fn the_pointer_crosses_and_stays_on_the_displays() {
    let compositor = Compositor::start_rotated("1520x952,1280x720", 0);
    let at = |c: &Compositor| {
        let o = c.outputs();
        (o.pointer, o.pointer_output)
    };
    compositor.pointer_by(100.0, 100.0);
    assert_eq!(at(&compositor), ([100.0, 100.0], Some("headless".into())));

    compositor.pointer_by(2000.0, 200.0);
    assert_eq!(at(&compositor), ([2100.0, 300.0], Some("headless-2".into())));
    let monitor = compositor.screenshot_of(Some("headless-2"));
    assert!(drawn_near(&monitor, (580, 300)) > 0, "the cursor is drawn where the pointer is");

    compositor.pointer_by(5000.0, 0.0);
    assert_eq!(at(&compositor).0, [2799.0, 300.0], "not past the right edge");
    compositor.pointer_by(0.0, 900.0);
    assert_eq!(at(&compositor).0, [2799.0, 719.0], "the monitor is shorter than the panel");
    compositor.pointer_by(-2000.0, 100.0);
    assert_eq!(at(&compositor), ([799.0, 819.0], Some("headless".into())), "back on the panel, which goes further down");
    assert_eq!(drawn_near(&compositor.screenshot_of(Some("headless-2")), (580, 300)), 0, "no cursor left behind");
    compositor.pointer_by(-5000.0, -5000.0);
    assert_eq!(at(&compositor).0, [0.0, 0.0]);
}

#[test]
fn touch_stays_on_the_panel() {
    let compositor = Compositor::start_rotated("1520x952,1920x1080", 0);
    let _a = open(&compositor, "test.a");
    let _b = open(&compositor, "test.b");
    compositor.wait_still();
    compositor.tap((0.25, 0.5));
    assert_eq!(compositor.focused_app().as_deref(), Some("test.a"));
    compositor.tap((0.75, 0.5));
    assert_eq!(compositor.focused_app().as_deref(), Some("test.b"), "the right half of the panel, not of both displays");
}

#[test]
fn plugging_and_unplugging_moves_no_window() {
    let compositor = Compositor::start_rotated("1520x952", 0);
    let _a = open(&compositor, "test.a");
    let _b = open(&compositor, "test.b");
    compositor.wait_still();
    let cells_before = cells(&compositor);
    let main = compositor.screenshot();

    let outputs = match compositor.send(Request::OutputAdd { size: [2560, 1440], scale: Some(1.5) }) {
        Response::Outputs(o) => o,
        other => panic!("unexpected {other:?}"),
    };
    assert_eq!(outputs.outputs[1].logical, [1520, 0, 1707, 960], "logical size at its scale, right of the panel");
    compositor.wait_still();
    assert_eq!(cells(&compositor), cells_before);
    let with = compositor.screenshot();
    assert!((0..952).step_by(50).all(|y| (0..1520).step_by(50).all(|x| with.pixel((x, y)) == main.pixel((x, y)))), "the panel looks the same");

    compositor.pointer_by(2000.0, 500.0);
    assert_eq!(compositor.outputs().pointer_output.as_deref(), Some("headless-2"));
    compositor.send(Request::OutputRemove { name: "headless-2".into() });
    compositor.wait_still();
    assert_eq!(cells(&compositor), cells_before);
    let outputs = compositor.outputs();
    assert_eq!(outputs.outputs.len(), 1);
    assert_eq!((outputs.pointer, outputs.pointer_output.as_deref()), ([1519.0, 500.0], Some("headless")), "the pointer comes back to the nearest place");

    let reply = Socket::connect_to(&compositor.ipc).unwrap().send(&Request::OutputRemove { name: "headless".into() }).unwrap();
    assert!(reply.is_err(), "the panel cannot be unplugged");

    compositor.send(Request::OutputAdd { size: [1280, 720], scale: None });
    assert_eq!(compositor.outputs().outputs[1].name, "headless-2", "the name comes back");
    assert_eq!(cells(&compositor), cells_before);
}

#[test]
fn frames_are_timed_per_display() {
    let compositor = Compositor::start_rotated("1520x952,1280x720", 0);
    let perf = |command| match compositor.send(Request::Perf(command)) {
        Response::Perf(status) => status,
        other => panic!("unexpected {other:?}"),
    };
    perf(PerfCommand::On);
    let status = wait_for("frames on both", || Some(perf(PerfCommand::Status)).filter(|s| s.outputs.len() == 2 && s.outputs.iter().all(|o| o.frames >= 5)));
    assert_eq!(status.outputs[0].name, "headless");
    assert_eq!(status.outputs[0].frames, status.frames, "the summary is the panel's");
    assert_eq!(status.outputs[1].name, "headless-2");
    assert!(status.outputs[1].render.is_some());
}

#[test]
fn a_monitor_shows_a_cell_of_the_same_grid() {
    let compositor = Compositor::start_rotated("1520x952,1280x720", 0);
    let a = open(&compositor, "test.a");
    assert_eq!(displays(&compositor), (vec![Some(4), Some(5)], 0), "the panel on the middle cell, the monitor on the next");

    compositor.send(Request::Workspace(6));
    assert_eq!(displays(&compositor), (vec![Some(4), Some(5)], 1), "the cell the monitor shows: the keyboard goes there");
    assert_eq!(compositor.active_workspace(), 5);
    let b = open(&compositor, "test.b");
    compositor.wait_still();
    let state = compositor.state();
    assert_eq!(state.workspaces[5].columns[0].tile, Some([0, 0, 1280, 720]), "laid out for the monitor");
    assert_eq!(state.workspaces[4].columns.len(), 1, "a stays on the panel");
    wait_for("b at the monitor's size", || (b.drawn_width.load(Ordering::Relaxed) == 1280).then_some(()));
    assert_eq!(a.drawn_width.load(Ordering::Relaxed), 1520);
    wait_for("b drawn on the monitor", || (compositor.screenshot_of(Some("headless-2")).pixel((640, 360)) == [128, 128, 128]).then_some(()));

    compositor.send(Request::Workspace(5));
    assert_eq!(displays(&compositor), (vec![Some(4), Some(5)], 0), "the panel's cell: the keyboard comes back");
    assert_eq!(compositor.focused_app().as_deref(), Some("test.a"));

    compositor.send(Request::Workspace(1));
    compositor.wait_still();
    assert_eq!(displays(&compositor), (vec![Some(0), Some(5)], 0), "a cell nobody shows comes to the focused display");
    compositor.send(Request::Workspace(6));
    compositor.send(Request::Workspace(9));
    assert_eq!(displays(&compositor), (vec![Some(0), Some(8)], 1), "the monitor moves when it has the keyboard");
    compositor.send(Request::Workspace(1));
    assert_eq!(displays(&compositor), (vec![Some(0), Some(8)], 0));
}

#[test]
fn the_keyboard_follows_the_pointer_and_touch() {
    let compositor = Compositor::start_rotated("1520x952,1280x720", 0);
    let _a = open(&compositor, "test.a");
    compositor.send(Request::Workspace(6));
    let _b = open(&compositor, "test.b");
    compositor.send(Request::Workspace(5));
    assert_eq!(compositor.focused_app().as_deref(), Some("test.a"));

    compositor.pointer_by(2000.0, 300.0);
    assert_eq!(displays(&compositor).1, 1);
    assert_eq!(compositor.focused_app().as_deref(), Some("test.b"));
    compositor.pointer_by(-1000.0, 0.0);
    assert_eq!(displays(&compositor).1, 0);
    assert_eq!(compositor.focused_app().as_deref(), Some("test.a"));

    compositor.pointer_by(1000.0, 0.0);
    assert_eq!(compositor.focused_app().as_deref(), Some("test.b"));
    compositor.tap((0.5, 0.5));
    assert_eq!(displays(&compositor).1, 0, "a touch is on the panel");
    assert_eq!(compositor.focused_app().as_deref(), Some("test.a"));
}

#[test]
fn a_monitor_unplugged_and_back_shows_its_cell_again() {
    let compositor = Compositor::start_rotated("1520x952,1280x720", 0);
    let _a = open(&compositor, "test.a");
    compositor.send(Request::Workspace(6));
    let _b = open(&compositor, "test.b");
    compositor.wait_still();
    let before = ids(&compositor);

    compositor.send(Request::OutputRemove { name: "headless-2".into() });
    compositor.wait_still();
    assert_eq!(displays(&compositor), (vec![Some(4)], 0), "the keyboard back on the panel");
    assert_eq!((ids(&compositor), compositor.active_workspace()), (before.clone(), 4), "b stays in its cell");
    assert_eq!(compositor.state().workspaces[5].columns[0].tile, Some([0, 0, 1520, 920]), "laid out as on the panel");
    assert_eq!(compositor.focused_app().as_deref(), Some("test.a"));

    compositor.send(Request::Workspace(2));
    compositor.send(Request::OutputAdd { size: [1280, 720], scale: None });
    compositor.wait_still();
    assert_eq!(displays(&compositor), (vec![Some(1), Some(5)], 0), "the cell it showed");
    assert_eq!(ids(&compositor), before);

    compositor.send(Request::OutputRemove { name: "headless-2".into() });
    compositor.send(Request::Workspace(6));
    compositor.send(Request::OutputAdd { size: [1280, 720], scale: None });
    assert_eq!(displays(&compositor).0, vec![Some(5), Some(6)], "its cell is on the panel now: the next free one");
}

#[test]
fn swiping_to_the_monitors_cell_hands_it_the_keyboard() {
    let compositor = Compositor::start_rotated("1520x952,1280x720", 0);
    let _a = open(&compositor, "test.a");
    compositor.send(Request::Workspace(6));
    let _b = open(&compositor, "test.b");
    compositor.send(Request::Workspace(5));
    compositor.wait_still();

    common::swipe(&compositor, common::three_fingers(1_000_000, (0.6, 0.5), (0.2, 0.5), 160));
    compositor.wait_still();
    assert_eq!(displays(&compositor), (vec![Some(4), Some(5)], 1), "the panel stays on its cell");
    assert_eq!(compositor.focused_app().as_deref(), Some("test.b"));

    common::swipe(&compositor, common::three_fingers(2_000_000, (0.4, 0.5), (0.8, 0.5), 160));
    compositor.wait_still();
    assert_eq!(displays(&compositor), (vec![Some(3), Some(5)], 0), "a touch brings the keyboard back first, then the panel moves");
}
