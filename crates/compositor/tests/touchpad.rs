mod common;

use std::sync::atomic::Ordering;

use common::{Compositor, client::TestWindow, wait_for};
use subline_ipc::{PadGesture, Request, View};

fn open(compositor: &Compositor, app: &str, color: u32) -> TestWindow {
    let w = TestWindow::open(&compositor.wayland, app, color);
    wait_for(app, || (compositor.focused_app()? == app).then_some(()));
    wait_for("first buffer", || (w.drawn_width.load(Ordering::Relaxed) > 0).then_some(()));
    w
}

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
    let compositor = Compositor::start_rotated("1520x952", 0);
    let _a = open(&compositor, "test.a", 0xffcc3333);
    compositor.send(Request::Workspace(6));
    let _b = open(&compositor, "test.b", 0xff3333cc);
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
    let compositor = Compositor::start_rotated("1520x952", 0);
    let _a = open(&compositor, "test.a", 0xffcc3333);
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
    let compositor = Compositor::start_rotated("1520x952", 0);
    let a = open(&compositor, "test.a", 0xffcc3333);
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
