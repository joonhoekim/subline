mod common;

use std::sync::atomic::Ordering;

use common::{Compositor, wait_for};
use subline_ipc::{PadGesture, Request, View};

fn pad(compositor: &Compositor, gesture: PadGesture, time_us: u64) {
    compositor.send(Request::Touchpad { gesture, time_us: Some(time_us) });
}

/// A touchpad swipe of `fingers` going (dx, dy) in all, in ten steps over `ms`.
fn swipe(compositor: &Compositor, fingers: u32, (dx, dy): (f64, f64), ms: u64) {
    let step = ms * 100;
    pad(compositor, PadGesture::SwipeBegin { fingers }, 0);
    for i in 1..=10 {
        pad(compositor, PadGesture::SwipeUpdate { dx: dx / 10.0, dy: dy / 10.0 }, i * step);
    }
    pad(compositor, PadGesture::SwipeEnd { cancelled: false }, 10 * step);
}

/// A pinch of `fingers` from scale 1 to `to`, in ten steps over 200 ms.
fn pinch(compositor: &Compositor, fingers: u32, to: f64) {
    pad(compositor, PadGesture::PinchBegin { fingers }, 0);
    for i in 1..=10u64 {
        let scale = 1.0 + (to - 1.0) * i as f64 / 10.0;
        pad(compositor, PadGesture::PinchUpdate { dx: 0.0, dy: 0.0, scale, rotation: 0.0 }, i * 20_000);
    }
    pad(compositor, PadGesture::PinchEnd { cancelled: false }, 200_000);
}

/// Three fingers on the touchpad are three fingers on the screen: the content follows them to
/// the next cell, and a slow short swipe only peeks.
#[test]
fn three_fingers_on_the_touchpad_move_between_cells() {
    let compositor = Compositor::start("1520x952");
    let _a = compositor.open("test.a", 0xffcc3333);
    compositor.send(Request::Workspace(6));
    let _b = compositor.open("test.b", 0xff3333cc);
    compositor.wait_still();

    swipe(&compositor, 3, (300.0, 0.0), 200);
    assert_eq!(compositor.focused_app().as_deref(), Some("test.a"), "right: the cell to the left");
    compositor.wait_still();
    swipe(&compositor, 4, (-300.0, 10.0), 200);
    assert_eq!(compositor.focused_app().as_deref(), Some("test.b"), "four fingers sideways do what three do");
    compositor.wait_still();
    swipe(&compositor, 3, (-60.0, 0.0), 600);
    assert_eq!(compositor.focused_app().as_deref(), Some("test.b"), "a slow short swipe springs back");
    assert!(compositor.state().animating);
    compositor.wait_still();

    pad(&compositor, PadGesture::SwipeBegin { fingers: 3 }, 0);
    pad(&compositor, PadGesture::SwipeUpdate { dx: 300.0, dy: 0.0 }, 50_000);
    pad(&compositor, PadGesture::SwipeEnd { cancelled: true }, 100_000);
    assert_eq!(compositor.focused_app().as_deref(), Some("test.b"), "a cancelled swipe goes back");
}

/// Four fingers gathering open the overview and spreading close it, as on the screen.
#[test]
fn four_fingers_pinching_on_the_touchpad_zoom_the_overview() {
    let compositor = Compositor::start("1520x952");
    let _a = compositor.open("test.a", 0xffcc3333);
    compositor.wait_still();
    pinch(&compositor, 4, 0.5);
    wait_for("the overview", || (compositor.state().view == View::Overview).then_some(()));
    compositor.wait_still();
    pinch(&compositor, 4, 2.0);
    wait_for("back to work", || (compositor.state().view == View::Ribbon).then_some(()));
}

/// Two-finger pinches and holds are the app's, over pointer-gestures; three-finger swipes never
/// reach it.
#[test]
fn two_finger_pinches_and_holds_go_to_the_app() {
    let compositor = Compositor::start("1520x952");
    let a = compositor.open("test.a", 0xffcc3333);
    compositor.wait_still();
    compositor.pointer_by(760.0, 476.0);
    pinch(&compositor, 2, 1.5);
    wait_for("the pinch", || (a.pointer.pinches.load(Ordering::Relaxed) == 1 && a.pointer.pinch_scale.load(Ordering::Relaxed) == 1500).then_some(()));
    pad(&compositor, PadGesture::HoldBegin { fingers: 3 }, 0);
    pad(&compositor, PadGesture::HoldEnd { cancelled: true }, 100_000);
    wait_for("the hold", || (a.pointer.holds.load(Ordering::Relaxed) == 1).then_some(()));
    swipe(&compositor, 3, (0.0, -20.0), 200);
    a.caught_up();
    assert_eq!(a.pointer.swipes.load(Ordering::Relaxed), 0, "the shell's");
    assert_eq!(compositor.state().view, View::Ribbon, "and the shell did not zoom");
}

/// The Type Cover's touchpad [mm].
const PAD: [f64; 2] = [96.2, 52.4];

fn fingers(compositor: &Compositor, at: &[[f64; 2]]) {
    compositor.send(Request::PadContacts { size: PAD, at: at.to_vec() });
}

/// Two fingers going ten steps along the pad's height to `to` mm from its top and resting
/// there, libinput scrolling `dy` a step.
fn scroll_to(compositor: &Compositor, to: f64, step: f64, dy: f64) {
    for i in 0..=10 {
        let y = to - step * f64::from(10 - i);
        fingers(compositor, &[[40.0, y], [55.0, y]]);
        if i > 0 {
            compositor.send(Request::PadScroll { dx: 0.0, dy });
        }
    }
    fingers(compositor, &[[40.0, to], [55.0, to]]);
}

fn lift(compositor: &Compositor) {
    fingers(compositor, &[]);
    compositor.send(Request::PadScroll { dx: 0.0, dy: 0.0 });
}

/// A two-finger scroll that rests at the touchpad's edge goes on in the app under the pointer
/// as the finger scroll it was, the way libinput scrolled, until the fingers lift.
#[test]
fn a_scroll_resting_at_the_touchpads_edge_goes_on() {
    let compositor = Compositor::new("1520x952").config("version = 1\n[touchpad]\nedge_continue = true\nscroll_factor = 2.0\n").start();
    let a = compositor.open("test.a", 0xffcc3333);
    compositor.wait_still();
    compositor.pointer_by(760.0, 476.0);
    let scrolled = || a.pointer.scrolled.load(Ordering::Relaxed);
    let stops = || a.pointer.scroll_stops.load(Ordering::Relaxed);

    scroll_to(&compositor, 51.9, 2.0, 3.0);
    wait_for("the scroll going on", || (scrolled() > 60_000 + 300_000).then_some(()));
    assert_eq!(stops(), 0, "the fingers are still down");
    lift(&compositor);
    wait_for("the stop", || (stops() == 1).then_some(()));
    let rested = scrolled();
    a.caught_up();
    assert_eq!(scrolled(), rested, "nothing after the fingers lift");
    assert_eq!(a.pointer.finger_scrolls.load(Ordering::Relaxed), a.pointer.scrolls.load(Ordering::Relaxed) + 1, "every frame a finger's, the stop's too");

    scroll_to(&compositor, 0.5, -2.0, 3.0);
    wait_for("up at the top edge, natural scrolling off", || (scrolled() > rested + 60_000 + 300_000).then_some(()));
    lift(&compositor);
    wait_for("the stop", || (stops() == 2).then_some(()));
    let rested = scrolled();

    scroll_to(&compositor, 51.9, 2.0, -3.0);
    wait_for("down at the bottom edge, natural scrolling on", || (scrolled() < rested - 60_000 - 300_000).then_some(()));
    compositor.send(Request::PointerButton { pressed: true, secondary: false });
    compositor.send(Request::PointerButton { pressed: false, secondary: false });
    let pressed = scrolled();
    a.caught_up();
    assert_eq!(scrolled(), pressed, "a press ends it");
}
