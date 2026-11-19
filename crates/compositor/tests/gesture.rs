mod common;

use std::sync::atomic::Ordering;

use common::{Compositor, client::TestWindow, wait_for};
use subline_ipc::Request;

/// a in the middle cell, b alone in the one right of it, at hand.
fn two_cells(compositor: &Compositor) -> (TestWindow, TestWindow) {
    let a = TestWindow::open(&compositor.wayland, "test.a", 0xffcc3333);
    wait_for("window a", || (compositor.focused_app()? == "test.a").then_some(()));
    compositor.send(Request::Workspace(6));
    let b = TestWindow::open(&compositor.wayland, "test.b", 0xff3333cc);
    wait_for("window b", || (compositor.focused_app()? == "test.b").then_some(()));
    for w in [&a, &b] {
        wait_for("first buffer", || (w.drawn_width.load(Ordering::Relaxed) > 0).then_some(()));
    }
    compositor.wait_still();
    (a, b)
}

#[test]
fn peeks_spring_back_without_moving() {
    let compositor = Compositor::new("1520x952").rotation(90).start();
    let _windows = two_cells(&compositor);
    compositor.action(subline_ipc::Action::FocusColumnLeft);
    compositor.wait_still();

    for trace in ["peek-left-hold.jsonl", "peek-left-reverse.jsonl", "peek-up-hold.jsonl"] {
        compositor.replay(trace);
        assert_eq!(compositor.focused_app().as_deref(), Some("test.a"), "{trace}");
        assert!(compositor.state().animating, "{trace}: springs back from where the fingers let go");
        compositor.wait_still();
    }
}

#[test]
fn the_app_under_a_swipe_gets_cancel_and_nothing_after() {
    let compositor = Compositor::new("1520x952").rotation(90).start();
    let (_a, b) = two_cells(&compositor);

    compositor.replay("three-finger-left.jsonl");
    let log = &b.touch;
    wait_for("cancel", || (log.cancels.load(Ordering::Relaxed) == 1).then_some(()));
    assert_eq!(log.downs.load(Ordering::Relaxed), 3);
    assert_eq!(log.ups.load(Ordering::Relaxed), 0, "lifts after the takeover belong to the shell");
    let motions = log.motions.load(Ordering::Relaxed);
    assert!(motions <= 1, "the app saw {motions} motions; at most the zero-length one that carries the cancel");

    compositor.send(Request::Workspace(6));
    compositor.wait_still();
    compositor.replay("tap-top-left.jsonl");
    wait_for("tap", || (log.ups.load(Ordering::Relaxed) == 1).then_some(()));
    assert_eq!(log.cancels.load(Ordering::Relaxed), 1);
    assert!(log.motions.load(Ordering::Relaxed) >= motions);
}
