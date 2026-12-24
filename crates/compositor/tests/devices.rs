mod common;

use std::sync::atomic::Ordering;

use common::{Compositor, wait_for};
use subline_ipc::Request;

/// The wheel scrolls as far as `mouse.scroll_factor` says, read again when it changes.
#[test]
fn the_wheel_scrolls_by_the_mouse_factor() {
    let compositor = Compositor::start("1520x952");
    let window = compositor.open("test.a", 0xffc02020);
    compositor.wait_still();
    compositor.pointer_by(760.0, 476.0);
    let scrolled = || window.pointer.scrolled.load(Ordering::Relaxed);
    compositor.send(Request::PointerAxis { dx: 0.0, dy: 30.0 });
    wait_for("the wheel", || (scrolled() == 30_000).then_some(()));
    compositor
        .configure("version = 1\n[mouse]\nscroll_factor = 2.0\n[touchpad]\nscroll_factor = 0.5\n");
    compositor.send(Request::PointerAxis { dx: 0.0, dy: 30.0 });
    wait_for("twice as far", || (scrolled() == 90_000).then_some(()));
}

/// Now on the monotonic clock, in milliseconds as wl_pointer's times wrap.
fn monotonic_ms() -> u32 {
    let mut now = libc::timespec {
        tv_sec: 0,
        tv_nsec: 0,
    };
    // Safety: `now` is a timespec the call writes and nothing else holds.
    assert_eq!(
        unsafe { libc::clock_gettime(libc::CLOCK_MONOTONIC, &mut now) },
        0
    );
    (now.tv_sec as u64 * 1000 + now.tv_nsec as u64 / 1_000_000) as u32
}

/// Input made up through IPC carries libinput's clock, as a device's events beside it do: an
/// app hears it at about the monotonic now.
#[test]
fn made_up_input_is_on_the_devices_clock() {
    let compositor = Compositor::start("1520x952");
    let window = compositor.open("test.a", 0xffc02020);
    compositor.wait_still();
    compositor.pointer_by(760.0, 476.0);
    let before = monotonic_ms();
    compositor.send(Request::PointerAxis { dx: 0.0, dy: 30.0 });
    let (time, ..) = wait_for("the wheel", || {
        window
            .pointer
            .scroll_frames
            .lock()
            .unwrap()
            .first()
            .copied()
    });
    let after = monotonic_ms();
    assert!(
        (before..=after).contains(&time),
        "the wheel at {time} ms, the monotonic clock {before}..{after} ms"
    );
}

/// The layouts of `keyboard.languages` make a new keymap at once: bindings follow the keys' new symbols, and a
/// layout xkb does not know leaves the one before.
#[test]
fn the_keymap_follows_the_languages() {
    const META: u32 = 125;
    const Y: u32 = 21;
    const Z: u32 = 44;
    let bind = "[keys.bind]\n\"Mod+Y\" = \"control-center\"\n";
    let compositor = Compositor::new("952x1520")
        .config(&format!("version = 1\n{bind}"))
        .start();
    compositor.wait_still();
    let open = || compositor.state().control_center;
    compositor.keys(&[META, Z]);
    assert!(!open(), "us: that key is z");
    compositor.configure(&format!(
        "version = 1\n[keyboard]\nlanguages = \"de\"\n{bind}"
    ));
    compositor.keys(&[META, Z]);
    wait_for("the German y", || open().then_some(()));
    compositor.configure(&format!(
        "version = 1\n[keyboard]\nlanguages = \"de@no-such-layout\"\n{bind}"
    ));
    compositor.keys(&[META, Z]);
    wait_for("still German", || (!open()).then_some(()));
    compositor.configure(&format!("version = 1\n{bind}"));
    compositor.keys(&[META, Y]);
    wait_for("back to us", || open().then_some(()));
}
