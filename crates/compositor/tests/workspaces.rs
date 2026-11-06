mod common;

use std::sync::atomic::Ordering;

use common::{Compositor, client::TestWindow, wait_for};
use subline_ipc::{Request, View};

fn open(compositor: &Compositor, app: &str) -> TestWindow {
    let w = TestWindow::open(&compositor.wayland, app, 0xff808080);
    wait_for(app, || (compositor.focused_app()? == app).then_some(()));
    wait_for("first buffer", || (w.drawn_width.load(Ordering::Relaxed) > 0).then_some(()));
    w
}

fn go(compositor: &Compositor, n: usize) {
    compositor.send(Request::Workspace(n));
}

/// A dock of one tile on a 1520x952 output: a point inside the tile clear of its letter.
const DOCK_TILE: (usize, usize) = ((1520 - 76) / 2 + 12 + 8, 952 - 80 + 8);

/// The tile of an app with no icon is its color, far from the greys around it.
fn colorful([r, g, b]: [u8; 3]) -> bool {
    r.max(g).max(b) - r.min(g).min(b) > 60
}

#[test]
fn home_has_the_dock_until_the_keyboard_comes_up() {
    let config = "version = 1\n[dock]\npinned = [\"test.p\"]\n";
    let compositor = Compositor::start_configured("1520x952", 0, config);
    compositor.wait_still();
    assert!(colorful(compositor.screenshot().pixel(DOCK_TILE)), "the dock is on home");

    let _a = open(&compositor, "test.a");
    wait_for("the ribbon", || (compositor.state().view == View::Ribbon).then_some(()));
    compositor.wait_still();
    assert_eq!(compositor.screenshot().pixel(DOCK_TILE), [0x80; 3], "not over the ribbon");

    go(&compositor, 1);
    compositor.wait_still();
    assert!(colorful(compositor.screenshot().pixel(DOCK_TILE)), "an empty cell's home has it too");

    // Home search brings the keyboard up over it.
    compositor.tap((0.5, 176.0 / 952.0));
    wait_for("the keyboard", || compositor.state().osk.then_some(()));
    compositor.wait_still();
    assert!(!colorful(compositor.screenshot().pixel(DOCK_TILE)), "the dock is behind the keyboard");
}
