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
    let before = compositor.state();
    let main = compositor.screenshot();

    let outputs = match compositor.send(Request::OutputAdd { size: [2560, 1440], scale: Some(1.5) }) {
        Response::Outputs(o) => o,
        other => panic!("unexpected {other:?}"),
    };
    assert_eq!(outputs.outputs[1].logical, [1520, 0, 1707, 960], "logical size at its scale, right of the panel");
    compositor.wait_still();
    assert_eq!(compositor.state(), before);
    let with = compositor.screenshot();
    assert!((0..952).step_by(50).all(|y| (0..1520).step_by(50).all(|x| with.pixel((x, y)) == main.pixel((x, y)))), "the panel looks the same");

    compositor.pointer_by(2000.0, 500.0);
    assert_eq!(compositor.outputs().pointer_output.as_deref(), Some("headless-2"));
    compositor.send(Request::OutputRemove { name: "headless-2".into() });
    compositor.wait_still();
    assert_eq!(compositor.state(), before);
    let outputs = compositor.outputs();
    assert_eq!(outputs.outputs.len(), 1);
    assert_eq!((outputs.pointer, outputs.pointer_output.as_deref()), ([1519.0, 500.0], Some("headless")), "the pointer comes back to the nearest place");

    let reply = Socket::connect_to(&compositor.ipc).unwrap().send(&Request::OutputRemove { name: "headless".into() }).unwrap();
    assert!(reply.is_err(), "the panel cannot be unplugged");

    compositor.send(Request::OutputAdd { size: [1280, 720], scale: None });
    assert_eq!(compositor.outputs().outputs[1].name, "headless-2", "the name comes back");
    assert_eq!(compositor.state(), before);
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
