mod common;

use std::sync::atomic::Ordering;

use common::{Compositor, client::TestWindow, wait_for};

fn two_full_columns(compositor: &Compositor) -> (TestWindow, TestWindow) {
    let a = TestWindow::open(&compositor.wayland, "test.a", 0xffcc3333);
    wait_for("window a", || (compositor.focused_app()? == "test.a").then_some(()));
    let b = TestWindow::open(&compositor.wayland, "test.b", 0xff3333cc);
    wait_for("window b", || (compositor.focused_app()? == "test.b").then_some(()));
    for w in [&a, &b] {
        wait_for("first buffer", || (w.drawn_width.load(Ordering::Relaxed) > 0).then_some(()));
    }
    compositor.wait_still();
    (a, b)
}

#[test]
fn three_finger_swipes_move_between_columns() {
    let compositor = Compositor::start_fixed("1520x952", 90);
    let _windows = two_full_columns(&compositor);

    compositor.replay("three-finger-right.jsonl");
    assert_eq!(compositor.focused_app().as_deref(), Some("test.a"), "content follows the fingers right: previous column");
    compositor.replay("three-finger-right.jsonl");
    assert_eq!(compositor.focused_app().as_deref(), Some("test.a"), "no column left of a: rubber band, stays");
    compositor.replay("three-finger-left.jsonl");
    assert_eq!(compositor.focused_app().as_deref(), Some("test.b"));
    compositor.replay("three-finger-right-release.jsonl");
    assert_eq!(compositor.focused_app().as_deref(), Some("test.a"));
    compositor.replay("three-finger-flick-left.jsonl");
    assert_eq!(compositor.focused_app().as_deref(), Some("test.b"), "a short fast flick commits");
}

#[test]
fn peeks_spring_back_without_moving() {
    let compositor = Compositor::start_fixed("1520x952", 90);
    let _windows = two_full_columns(&compositor);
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
fn three_finger_swipes_move_between_workspaces() {
    let compositor = Compositor::start_dynamic("1520x952", 90);
    let _windows = two_full_columns(&compositor);

    compositor.replay("three-finger-down.jsonl");
    assert_eq!(compositor.active_workspace(), 0, "nothing above the first workspace");
    compositor.replay("three-finger-up.jsonl");
    assert_eq!(compositor.active_workspace(), 1, "content follows the fingers up: the workspace below");
    compositor.replay("three-finger-down.jsonl");
    assert_eq!(compositor.active_workspace(), 0);
    assert_eq!(compositor.focused_app().as_deref(), Some("test.b"));
}

#[test]
fn the_app_under_a_swipe_gets_cancel_and_nothing_after() {
    let compositor = Compositor::start_fixed("1520x952", 90);
    let (_a, b) = two_full_columns(&compositor);

    compositor.replay("three-finger-left.jsonl");
    let log = &b.touch;
    wait_for("cancel", || (log.cancels.load(Ordering::Relaxed) == 1).then_some(()));
    assert_eq!(log.downs.load(Ordering::Relaxed), 3);
    assert_eq!(log.ups.load(Ordering::Relaxed), 0, "lifts after the takeover belong to the shell");
    let motions = log.motions.load(Ordering::Relaxed);
    assert!(motions <= 1, "the app saw {motions} motions; at most the zero-length one that carries the cancel");

    compositor.replay("tap-top-left.jsonl");
    wait_for("tap", || (log.ups.load(Ordering::Relaxed) == 1).then_some(()));
    assert_eq!(log.cancels.load(Ordering::Relaxed), 1);
    assert!(log.motions.load(Ordering::Relaxed) >= motions);
}
