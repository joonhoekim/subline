mod common;

use std::sync::atomic::Ordering;

use common::{Compositor, client::TestWindow, wait_for};
use subline_ipc::Request;

/// The wheel scrolls as far as `mouse.scroll_factor` says, read again when it changes.
#[test]
fn the_wheel_scrolls_by_the_mouse_factor() {
    let compositor = Compositor::start_rotated("1520x952", 0);
    let window = TestWindow::open(&compositor.wayland, "test.a", 0xffc02020);
    wait_for("test.a", || (compositor.focused_app()? == "test.a").then_some(()));
    wait_for("first buffer", || (window.drawn_width.load(Ordering::Relaxed) > 0).then_some(()));
    compositor.wait_still();
    compositor.pointer_by(760.0, 476.0);
    let scrolled = || window.pointer.scrolled.load(Ordering::Relaxed);
    compositor.send(Request::PointerAxis { dx: 0.0, dy: 30.0 });
    wait_for("the wheel", || (scrolled() == 30_000).then_some(()));
    compositor.configure("version = 1\n[mouse]\nscroll_factor = 2.0\n[touchpad]\nscroll_factor = 0.5\n");
    compositor.send(Request::PointerAxis { dx: 0.0, dy: 30.0 });
    wait_for("twice as far", || (scrolled() == 90_000).then_some(()));
}
