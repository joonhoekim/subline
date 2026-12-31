mod common;

use std::sync::atomic::Ordering;

use common::{Compositor, remote::Remote, wait_for};
use subline_ipc::Request;
use wayland_client::protocol::wl_pointer::ButtonState::{Pressed, Released};

const MIDDLE: u32 = 0x112;

#[test]
fn middle_pan_keeps_a_click_and_scrolls_a_drag_under_a_stationary_cursor() {
    let c = Compositor::start("1280x800");
    c.configure("version = 1\n[mouse]\nmiddle_pan = true\n");
    let window = c.open("test.pan", 0xffc02020);
    c.wait_still();
    let mut mouse = Remote::connect(&c.wayland, None);
    mouse.to((640, 400), (1280, 800));
    let p = &window.pointer;
    mouse.button(MIDDLE, Pressed);
    mouse.by(0.0, 4.0);
    window.caught_up();
    assert!(p.button_events.lock().unwrap().is_empty());
    assert_eq!(p.scrolls.load(Ordering::Relaxed), 0);
    mouse.button(MIDDLE, Released);
    window.caught_up();
    assert_eq!(
        *p.button_events.lock().unwrap(),
        [(MIDDLE, Pressed), (MIDDLE, Released)]
    );
    assert_eq!(p.scrolls.load(Ordering::Relaxed), 0);

    let start = c.outputs().pointer;
    mouse.button(MIDDLE, Pressed);
    mouse.by(0.0, 4.0);
    mouse.by(0.0, 1.0);
    window.caught_up();
    assert_eq!(c.outputs().pointer, start);
    assert_eq!(p.scrolled.load(Ordering::Relaxed), -5_000);
    assert_eq!(p.finger_scrolls.load(Ordering::Relaxed), 1);
    assert_eq!(p.scroll_stops.load(Ordering::Relaxed), 0);

    mouse.by(-8.0, 12.0);
    window.caught_up();
    assert_eq!(c.outputs().pointer, start);
    assert_eq!(p.scrolled.load(Ordering::Relaxed), -17_000);
    assert_eq!(*p.horizontal_scrolls.lock().unwrap(), [Some(8.0)]);
    assert_eq!(p.scroll_stops.load(Ordering::Relaxed), 0);
    assert_eq!(p.finger_scrolls.load(Ordering::Relaxed), 2);

    mouse.button(MIDDLE, Released);
    window.caught_up();
    assert_eq!(c.outputs().pointer, start);
    assert_eq!(p.button_events.lock().unwrap().len(), 2, "no second click");
    assert_eq!(p.scrolls.load(Ordering::Relaxed), 3);
    assert_eq!(*p.horizontal_scrolls.lock().unwrap(), [Some(8.0), None]);
    assert_eq!(p.scroll_stops.load(Ordering::Relaxed), 1);
    assert_eq!(p.finger_scrolls.load(Ordering::Relaxed), 3);
    mouse.by(10.0, 0.0);
    assert_eq!(c.outputs().pointer, [start[0] + 10.0, start[1]]);
}

#[test]
fn middle_pan_is_opt_in_per_mouse_and_an_explicit_button_mapping_wins() {
    let c = Compositor::start("1280x800");
    let window = c.open("test.pan", 0xffc02020);
    c.wait_still();
    let mut mouse = Remote::connect(&c.wayland, None);
    let p = &window.pointer;
    let device = "[[mouse.devices]]\nname = \"Virtual Pointer\"";
    for (config, button) in [
        (String::new(), MIDDLE),
        (
            format!("[mouse]\nmiddle_pan = true\n{device}\nmiddle_pan = false"),
            MIDDLE,
        ),
        (
            format!("{device}\nmiddle_pan = true\nbuttons = {{ middle = \"click:left\" }}"),
            0x110,
        ),
    ] {
        if !config.is_empty() {
            c.configure(&format!("version = 1\n{config}\n"));
        }
        mouse.to((640, 400), (1280, 800));
        mouse.button(MIDDLE, Pressed);
        window.caught_up();
        assert_eq!(
            *p.button_events.lock().unwrap(),
            [(button, Pressed)],
            "{config}"
        );
        mouse.by(0.0, 12.0);
        mouse.button(MIDDLE, Released);
        window.caught_up();
        assert_eq!(c.outputs().pointer, [640.0, 412.0], "{config}");
        assert_eq!(p.scrolls.load(Ordering::Relaxed), 0, "{config}");
        assert_eq!(
            *p.button_events.lock().unwrap(),
            [(button, Pressed), (button, Released)],
            "{config}"
        );
        p.button_events.lock().unwrap().clear();
    }

    c.configure(&format!("version = 1\n{device}\nmiddle_pan = true\n"));
    mouse.button(MIDDLE, Pressed);
    mouse.by(0.0, -12.0);
    mouse.button(MIDDLE, Released);
    window.caught_up();
    assert!(p.button_events.lock().unwrap().is_empty());
    assert_eq!(p.scrolled.load(Ordering::Relaxed), 12_000);
    assert_eq!(p.scroll_stops.load(Ordering::Relaxed), 1);
}

#[test]
fn middle_pan_tracks_absolute_motion_and_ends_when_another_mouse_moves() {
    let c = Compositor::start("1280x800");
    c.configure("version = 1\n[mouse]\nmiddle_pan = true\n");
    let window = c.open("test.pan", 0xffc02020);
    c.wait_still();
    let mut mouse = Remote::connect(&c.wayland, None);
    let mut other = Remote::connect(&c.wayland, None);
    let p = &window.pointer;
    mouse.to((640, 400), (1280, 800));
    mouse.button(MIDDLE, Pressed);
    mouse.to((640, 370), (1280, 800));
    mouse.to((640, 355), (1280, 800));
    window.caught_up();
    assert_eq!(p.scrolled.load(Ordering::Relaxed), 45_000);
    assert_eq!(c.outputs().pointer, [640.0, 400.0]);

    other.by(12.0, 0.0);
    mouse.button(MIDDLE, Released);
    window.caught_up();
    assert_eq!(c.outputs().pointer, [652.0, 400.0]);
    assert_eq!(p.scroll_stops.load(Ordering::Relaxed), 1);
    assert!(p.horizontal_scrolls.lock().unwrap().is_empty());
    assert!(p.button_events.lock().unwrap().is_empty());
}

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
