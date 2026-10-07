mod common;

use std::sync::atomic::Ordering;

use common::{Compositor, client::TestWindow, wait_for};
use subline_ipc::Action;

#[test]
fn replayed_taps_move_focus_between_columns() {
    let compositor = Compositor::start("1520x952");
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

    // The device-to-output rotation lands in P5; until then native axes are output axes,
    // so this tap (native x 0.07) hits the left column and the other (native x 0.97) the right.
    compositor.replay("tap-bottom-right.jsonl");
    assert_eq!(compositor.focused_app().as_deref(), Some("test.b"));
    compositor.replay("tap-top-left.jsonl");
    assert_eq!(compositor.focused_app().as_deref(), Some("test.a"));
}
