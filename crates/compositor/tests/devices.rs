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

fn press(compositor: &Compositor, codes: &[u32]) {
    for &code in codes {
        compositor.send(Request::Key { code, pressed: true });
    }
    for &code in codes.iter().rev() {
        compositor.send(Request::Key { code, pressed: false });
    }
}

/// `keyboard.xkb_layout` makes a new keymap at once: bindings follow the keys' new symbols, and a
/// layout xkb does not know leaves the one before.
#[test]
fn the_keymap_follows_the_layout_knob() {
    const META: u32 = 125;
    const Y: u32 = 21;
    const Z: u32 = 44;
    let bind = "[keys.bind]\n\"Mod+Y\" = \"control-center\"\n";
    let compositor = Compositor::start_configured("952x1520", 0, &format!("version = 1\n{bind}"));
    compositor.wait_still();
    let open = || compositor.state().control_center;
    press(&compositor, &[META, Z]);
    assert!(!open(), "us: that key is z");
    compositor.configure(&format!("version = 1\n[keyboard]\nxkb_layout = \"de\"\n{bind}"));
    press(&compositor, &[META, Z]);
    wait_for("the German y", || open().then_some(()));
    compositor.configure(&format!("version = 1\n[keyboard]\nxkb_layout = \"no-such-layout\"\n{bind}"));
    press(&compositor, &[META, Z]);
    wait_for("still German", || (!open()).then_some(()));
    compositor.configure(&format!("version = 1\n{bind}"));
    press(&compositor, &[META, Y]);
    wait_for("back to us", || open().then_some(()));
}
