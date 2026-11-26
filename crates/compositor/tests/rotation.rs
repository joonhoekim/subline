//! When the built-in panel follows the accelerometer: held as a tablet, unlocked, as
//! `display.auto_rotate` has it. The sensor's readings come over IPC, in iio-sensor-proxy's names.

mod common;

use common::Compositor;
use subline_ipc::{Request, SwitchKind};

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
