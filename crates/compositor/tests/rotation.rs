//! When the built-in panel follows the accelerometer: held as a tablet, unlocked, as
//! `display.auto_rotate` has it. The sensor's readings come over IPC, in iio-sensor-proxy's names.

mod common;

use std::sync::atomic::Ordering;

use common::{Compositor, wait_for};
use subline_ipc::{OutputChange, PenKind, Request, SwitchKind};

fn transform(compositor: &Compositor) -> String {
    compositor.outputs().outputs[0].transform.clone()
}

fn sensor(compositor: &Compositor, orientation: &str) {
    compositor.send(Request::Sensor(orientation.into()));
}

fn tablet_mode(compositor: &Compositor, on: bool) {
    compositor.send(Request::Switch {
        switch: SwitchKind::TabletMode,
        on,
    });
}

#[test]
fn a_device_that_cannot_tell_is_a_tablet() {
    let compositor = Compositor::start("1520x952");
    assert!(compositor.state().auto_rotate);
    sensor(&compositor, "right-up");
    assert_eq!(transform(&compositor), "270");
}

#[test]
fn a_keyboard_to_type_on_holds_the_panel_upright() {
    let compositor = Compositor::start("1520x952");
    tablet_mode(&compositor, true);
    assert!(compositor.state().auto_rotate);
    sensor(&compositor, "left-up");
    assert_eq!(transform(&compositor), "90");

    tablet_mode(&compositor, false);
    assert_eq!(
        transform(&compositor),
        "normal",
        "the keyboard unfolded, the panel is upright"
    );
    assert!(!compositor.state().auto_rotate);
    sensor(&compositor, "left-up");
    assert_eq!(
        transform(&compositor),
        "normal",
        "and stays so whatever the sensor says"
    );

    tablet_mode(&compositor, true);
    assert!(compositor.state().auto_rotate);
    assert_eq!(
        transform(&compositor),
        "normal",
        "what the sensor said meanwhile is not kept: its next reading turns"
    );
    sensor(&compositor, "bottom-up");
    assert_eq!(transform(&compositor), "180");
}

#[test]
fn laptop_posture_from_the_start_holds_too() {
    let compositor = Compositor::start("1520x952");
    tablet_mode(&compositor, false);
    assert!(
        !compositor.state().auto_rotate,
        "a switch that says no keyboard is folded away"
    );
    sensor(&compositor, "left-up");
    assert_eq!(transform(&compositor), "normal");
}

#[test]
fn always_follows_with_a_keyboard_and_never_does_not() {
    let always = Compositor::new("1520x952")
        .config("version = 1\n[display]\nauto_rotate = \"always\"\n")
        .start();
    tablet_mode(&always, false);
    assert!(always.state().auto_rotate);
    sensor(&always, "left-up");
    assert_eq!(transform(&always), "90");

    let never = Compositor::new("1520x952")
        .config("version = 1\n[display]\nauto_rotate = \"never\"\n")
        .start();
    assert!(!never.state().auto_rotate);
    tablet_mode(&never, true);
    sensor(&never, "left-up");
    assert_eq!(transform(&never), "normal");
}

#[test]
fn the_lock_keeps_the_turn_and_is_set_over_ipc() {
    let compositor = Compositor::start("1520x952");
    sensor(&compositor, "left-up");
    compositor.send(Request::RotationLock(Some(true)));
    let state = compositor.state();
    assert!(state.rotation_lock && !state.auto_rotate);
    sensor(&compositor, "normal");
    assert_eq!(
        transform(&compositor),
        "90",
        "locked, the panel keeps its turn"
    );
    compositor.send(Request::RotationLock(Some(true)));
    assert!(compositor.state().rotation_lock, "on again is still on");

    compositor.send(Request::RotationLock(None));
    assert!(!compositor.state().rotation_lock, "none flips it");
    assert_eq!(
        transform(&compositor),
        "90",
        "what the sensor said under the lock was not heard"
    );
    sensor(&compositor, "normal");
    assert_eq!(
        transform(&compositor),
        "normal",
        "unlocked, its next reading turns the panel"
    );

    // Locked turned, then a keyboard unfolded: the lock holds the turn; unlocking lets go of it.
    tablet_mode(&compositor, true);
    sensor(&compositor, "left-up");
    compositor.send(Request::RotationLock(Some(true)));
    tablet_mode(&compositor, false);
    assert_eq!(transform(&compositor), "90");
    compositor.send(Request::RotationLock(Some(false)));
    assert_eq!(transform(&compositor), "normal");
}

#[test]
fn a_monitor_left_alone_takes_touches_unturned() {
    let compositor = Compositor::start("1520x952,1280x720");
    sensor(&compositor, "bottom-up");
    assert_eq!(transform(&compositor), "180");
    compositor
        .output_set(vec![OutputChange {
            name: "headless".into(),
            enabled: Some(false),
            ..Default::default()
        }])
        .unwrap();
    let _a = compositor.open("test.a", 0xffc02020);
    let b = compositor.open("test.b", 0xff2040c0);
    wait_for("b at half the monitor's width", || {
        (b.drawn_width.load(Ordering::Relaxed) == 640).then_some(())
    });
    compositor.wait_still();
    compositor.tap((0.25, 0.5));
    assert_eq!(
        compositor.focused_app().as_deref(),
        Some("test.a"),
        "the panel's turn is not the monitor's"
    );
}

#[test]
fn a_pen_on_the_glass_holds_the_turn_until_it_lifts() {
    let compositor = Compositor::start("1520x952");
    compositor.pen(PenKind::In, (0.5, 0.5), 0.0);
    compositor.pen(PenKind::Down, (0.5, 0.5), 0.4);
    sensor(&compositor, "right-up");
    assert_eq!(
        transform(&compositor),
        "normal",
        "not in the middle of a stroke"
    );
    compositor.pen(PenKind::Up, (0.5, 0.5), 0.0);
    wait_for("turned once the pen lifted", || {
        (transform(&compositor) == "270").then_some(())
    });
}

#[test]
fn a_pen_that_leaves_range_with_its_tip_down_holds_the_turn_no_more() {
    let compositor = Compositor::start("1520x952");
    compositor.pen(PenKind::In, (0.5, 0.5), 0.0);
    compositor.pen(PenKind::Down, (0.5, 0.5), 0.4);
    compositor.pen(PenKind::Out, (0.5, 0.5), 0.0);
    sensor(&compositor, "right-up");
    wait_for("turned with no pen near", || {
        (transform(&compositor) == "270").then_some(())
    });
}

#[test]
fn a_tip_down_from_a_pen_out_of_range_holds_nothing() {
    let compositor = Compositor::start("1520x952");
    compositor.pen(PenKind::Down, (0.5, 0.5), 0.4);
    sensor(&compositor, "right-up");
    wait_for("turned with no pen near", || {
        (transform(&compositor) == "270").then_some(())
    });
}

#[test]
fn a_touch_on_the_panels_far_edge_stays_in_the_cell() {
    let compositor = Compositor::start("1920x1080");
    let _a = compositor.open("test.a", 0xffc02020);
    compositor.send(Request::cell(1, 0));
    let _b = compositor.open("test.b", 0xff2040c0);
    let cell = |c: &Compositor| {
        let s = c.state();
        (s.cell.x, s.cell.y)
    };
    for (orientation, far_right) in [("normal", (1.0, 0.5)), ("left-up", (0.5, 0.0))] {
        sensor(&compositor, orientation);
        compositor.send(Request::cell(0, 0));
        compositor.wait_still();
        compositor.tap(far_right);
        compositor.wait_still();
        assert_eq!(
            (cell(&compositor), compositor.focused_app().as_deref()),
            ((0, 0), Some("test.a")),
            "{orientation}: the screen's right edge is this cell's, not the next one's"
        );
    }
}
