mod common;

use std::sync::atomic::Ordering;

use common::{Compositor, client::TestWindow, wait_for};
use subline_ipc::Action;

#[test]
fn replayed_taps_move_focus_between_tiles() {
    let compositor = Compositor::new("1520x952").rotation(90).start();
    let a = TestWindow::open(&compositor.wayland, "test.a", 0xffcc3333);
    wait_for("window a", || {
        (compositor.focused_app()? == "test.a").then_some(())
    });
    let b = TestWindow::open(&compositor.wayland, "test.b", 0xff3333cc);
    wait_for("window b", || {
        (compositor.focused_app()? == "test.b").then_some(())
    });

    // They share the cell, a on the left.
    compositor.action(Action::FocusLeft);
    for w in [&a, &b] {
        wait_for("half-width redraw", || {
            (w.drawn_width.load(Ordering::Relaxed) == 760).then_some(())
        });
    }
    assert_eq!(compositor.focused_app().as_deref(), Some("test.a"));
    compositor.wait_still();

    compositor.replay("tap-bottom-right.jsonl");
    assert_eq!(compositor.focused_app().as_deref(), Some("test.b"));
    compositor.replay("tap-top-left.jsonl");
    assert_eq!(compositor.focused_app().as_deref(), Some("test.a"));
}
