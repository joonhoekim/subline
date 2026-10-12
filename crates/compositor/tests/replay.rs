mod common;

use std::sync::atomic::Ordering;

use common::{Compositor, client::TestWindow, wait_for};
use subline_ipc::Action;

#[test]
fn replayed_taps_move_focus_between_columns() {
    let compositor = Compositor::start_fixed("1520x952", 90);
    let a = TestWindow::open(&compositor.wayland, "test.a", 0xffcc3333);
    wait_for("window a", || (compositor.focused_app()? == "test.a").then_some(()));
    let b = TestWindow::open(&compositor.wayland, "test.b", 0xff3333cc);
    wait_for("window b", || (compositor.focused_app()? == "test.b").then_some(()));

    // Full -> 1/3 -> 1/2 on both columns: they now share the screen, a on the left.
    for action in [Action::CycleColumnWidth, Action::CycleColumnWidth, Action::FocusColumnLeft] {
        compositor.action(action);
    }
    compositor.action(Action::CycleColumnWidth);
    compositor.action(Action::CycleColumnWidth);
    for w in [&a, &b] {
        wait_for("half-width redraw", || (w.drawn_width.load(Ordering::Relaxed) == 760).then_some(()));
    }
    assert_eq!(compositor.focused_app().as_deref(), Some("test.a"));
    compositor.wait_still();

    compositor.replay("tap-bottom-right.jsonl");
    assert_eq!(compositor.focused_app().as_deref(), Some("test.b"));
    compositor.replay("tap-top-left.jsonl");
    assert_eq!(compositor.focused_app().as_deref(), Some("test.a"));
}

#[test]
fn a_neighbor_shadow_does_not_take_the_touch() {
    let compositor = Compositor::start_fixed("1520x952", 0);
    let a = TestWindow::open(&compositor.wayland, "test.a", 0xffcc3333);
    wait_for("window a", || (compositor.focused_app()? == "test.a").then_some(()));
    let b = TestWindow::open_with_shadow(&compositor.wayland, "test.b", 0xff3333cc, 32);
    wait_for("window b", || (compositor.focused_app()? == "test.b").then_some(()));
    for w in [&a, &b] {
        wait_for("first buffer", || (w.drawn_width.load(Ordering::Relaxed) > 0).then_some(()));
    }
    compositor.action(subline_ipc::Action::FocusColumnLeft);
    compositor.wait_still();

    // b's shadow reaches 32 px into a's column at its right edge.
    compositor.replay_finger(&[(0, 0.995, 0.5)]);
    assert_eq!(compositor.focused_app().as_deref(), Some("test.a"));
    assert_eq!(b.touch.downs.load(Ordering::Relaxed), 0, "b never saw the touch");
}
