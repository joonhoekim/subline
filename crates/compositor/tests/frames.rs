mod common;

use std::sync::atomic::Ordering;

use common::{Compositor, client::TestWindow, wait_for};
use subline_ipc::{Action, OutputChange, PerfCommand, PerfStatus, Request};

fn open(compositor: &Compositor, app: &str) -> TestWindow {
    let w = TestWindow::open_framed(&compositor.wayland, app, 0xff808080);
    wait_for(app, || (compositor.focused_app()? == app).then_some(()));
    wait_for("frames", || {
        (w.frames.load(Ordering::Relaxed) > 0).then_some(())
    });
    w
}

#[test]
fn each_display_paces_the_windows_on_it() {
    let compositor = Compositor::start("1520x952,1280x720");
    let panel = open(&compositor, "test.panel");
    compositor.pointer_by(2000.0, 300.0);
    compositor.click();
    let monitor = open(&compositor, "test.monitor");
    let slow = OutputChange {
        name: "headless-2".into(),
        mode: Some("1280x720@30".into()),
        ..Default::default()
    };
    compositor.send(Request::OutputSet(vec![slow]));
    compositor.wait_still();

    // Each window commits nothing new as soon as it hears: it hears no faster than its display,
    // however long forty of the monitor's take, and the panel's twice as often or near it.
    let before = [&panel, &monitor].map(|w| w.frames.load(Ordering::Relaxed));
    let start = std::time::Instant::now();
    wait_for("forty on the monitor", || {
        (monitor.frames.load(Ordering::Relaxed) >= before[1] + 40).then_some(())
    });
    let seconds = start.elapsed().as_secs_f64();
    let [p, m] = [&panel, &monitor]
        .map(|w| w.frames.load(Ordering::Relaxed))
        .map(|n| n as f64);
    let (p, m) = (p - before[0] as f64, m - before[1] as f64);
    assert!(
        p <= seconds * 63.0 + 2.0,
        "the panel's window at 60 Hz heard {p} in {seconds:.2} s"
    );
    assert!(
        m <= seconds * 31.5 + 2.0,
        "the monitor's window at 30 Hz heard {m} in {seconds:.2} s"
    );
    assert!(
        p >= m * 1.5,
        "the panel's window heard {p} to the monitor's {m}"
    );
}

fn frames_of(status: &PerfStatus, name: &str) -> u64 {
    status
        .outputs
        .iter()
        .find(|o| o.name == name)
        .map_or(0, |o| o.frames)
}

#[test]
fn a_screenshot_is_taken_of_the_display_with_the_keyboard() {
    let home = std::env::temp_dir().join(format!("subline-test-home-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&home);
    std::fs::create_dir_all(&home).unwrap();
    let compositor = Compositor::new("1520x952,1280x720")
        .envs(&[("HOME", &home)])
        .start();
    compositor.send(Request::Grid(2));
    assert!(
        compositor.state().displays[1].focused,
        "grid 2 is the monitor's: the keyboard goes there"
    );
    compositor.wait_still();
    compositor.action(Action::Screenshot);
    let mode = wait_for("capture mode", || compositor.state().capture);
    assert_eq!(
        mode.output, "headless-2",
        "on the display with the keyboard"
    );
    compositor.send(Request::KeyTap { code: 28 });
    let png = wait_for("the picture", || {
        common::clip::read(&compositor.wayland, "image/png")
    });
    let shot = common::Shot::decode(&png);
    let size = (shot.width as u32, shot.height as u32);
    assert_eq!(size, (1280, 720), "the monitor's frame, not the panel's");
    let _ = std::fs::remove_dir_all(&home);
}

#[test]
fn a_window_hears_when_its_buffer_was_shown() {
    let compositor = Compositor::start("1520x952");
    let window = TestWindow::open_spec(
        &compositor.wayland,
        "test.shown",
        0xff808080,
        common::client::Spec {
            feedback: true,
            ..Default::default()
        },
    );
    wait_for("presented", || {
        (window.presented.load(Ordering::Relaxed) > 0).then_some(())
    });
}

#[test]
fn a_window_redrawing_on_one_display_leaves_the_other_still() {
    let compositor = Compositor::start("1520x952,1280x720");
    let window = TestWindow::open_framed(&compositor.wayland, "test.framed", 0xff808080);
    wait_for("frames", || {
        (window.frames.load(Ordering::Relaxed) > 5).then_some(())
    });
    compositor.wait_still();
    compositor.perf(PerfCommand::On);
    let before = compositor.perf(PerfCommand::Status);
    // However long thirty of the window's frames take, the monitor draws none of them.
    let after = wait_for("the window's display drawing as it commits", || {
        let status = compositor.perf(PerfCommand::Status);
        (frames_of(&status, "headless") >= frames_of(&before, "headless") + 30).then_some(status)
    });
    let monitor = frames_of(&after, "headless-2") - frames_of(&before, "headless-2");
    assert!(monitor <= 3, "the monitor has nothing new: {monitor}");
}

/// A bar polling the state or a tool reading perf changes nothing on screen: no display draws for it.
#[test]
fn questions_draw_nothing() {
    let compositor = Compositor::start("1520x952,1280x720");
    compositor.wait_still();
    compositor.perf(PerfCommand::On);
    let before = compositor.perf(PerfCommand::Status);
    for _ in 0..50 {
        compositor.state();
        compositor.outputs();
        compositor.perf(PerfCommand::Status);
    }
    let after = compositor.perf(PerfCommand::Status);
    for name in ["headless", "headless-2"] {
        let drawn = frames_of(&after, name) - frames_of(&before, name);
        assert!(drawn <= 1, "{name} drew {drawn} frames for questions");
    }
}

/// With the screen off no display draws, whatever asks it to, as on the device; on again, they
/// draw. Each request is answered on a later turn of the loop than the one before, and a turn
/// draws what it was asked before it waits: the action's frame would be in the count.
#[test]
fn nothing_is_drawn_while_the_screen_is_off() {
    let compositor = Compositor::start("1520x952,1280x720");
    compositor.wait_still();
    compositor.advance(300.0);
    assert!(compositor.state().screen_off);
    compositor.perf(PerfCommand::On);
    let before = compositor.perf(PerfCommand::Status);
    compositor.action(Action::Home);
    compositor.state();
    let off = compositor.perf(PerfCommand::Status);
    for name in ["headless", "headless-2"] {
        assert_eq!(
            frames_of(&off, name),
            frames_of(&before, name),
            "{name} drew with the screen off"
        );
    }
    compositor.pointer_by(4.0, 4.0);
    assert!(!compositor.state().screen_off);
    wait_for("a frame once the screen is on", || {
        let status = compositor.perf(PerfCommand::Status);
        (frames_of(&status, "headless") > frames_of(&off, "headless")).then_some(())
    });
}
