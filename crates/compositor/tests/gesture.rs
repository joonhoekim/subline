mod common;

use common::{Compositor, client::TestWindow, wait_for};

fn two_full_columns(compositor: &Compositor) -> (TestWindow, TestWindow) {
    let a = TestWindow::open(&compositor.wayland, "test.a", 0xffcc3333);
    wait_for("window a", || (compositor.focused_app()? == "test.a").then_some(()));
    let b = TestWindow::open(&compositor.wayland, "test.b", 0xff3333cc);
    wait_for("window b", || (compositor.focused_app()? == "test.b").then_some(()));
    (a, b)
}

#[test]
fn three_finger_swipes_move_between_columns() {
    let compositor = Compositor::start("1520x952");
    let _windows = two_full_columns(&compositor);

    compositor.replay("three-finger-right.jsonl");
    assert_eq!(compositor.focused_app().as_deref(), Some("test.a"), "content follows the fingers right: previous column");
    compositor.replay("three-finger-right.jsonl");
    assert_eq!(compositor.focused_app().as_deref(), Some("test.a"), "no column left of a: rubber band, stays");
    compositor.replay("three-finger-left.jsonl");
    assert_eq!(compositor.focused_app().as_deref(), Some("test.b"));
}

#[test]
fn three_finger_swipes_move_between_workspaces() {
    let compositor = Compositor::start("1520x952");
    let _windows = two_full_columns(&compositor);

    compositor.replay("three-finger-down.jsonl");
    assert_eq!(compositor.active_workspace(), 0, "nothing above the first workspace");
    compositor.replay("three-finger-up.jsonl");
    assert_eq!(compositor.active_workspace(), 1, "content follows the fingers up: the workspace below");
    compositor.replay("three-finger-down.jsonl");
    assert_eq!(compositor.active_workspace(), 0);
    assert_eq!(compositor.focused_app().as_deref(), Some("test.b"));
}
