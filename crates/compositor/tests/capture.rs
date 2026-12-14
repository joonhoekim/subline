//! Screen capture clients (wlr-screencopy as grim and wf-recorder use it, ext-image-copy-capture
//! as newer grim and the portal do) see what `subline msg screenshot` sees.

mod common;

use std::{sync::atomic::Ordering, time::Duration};

use subline_ipc::Request;

use common::{
    Compositor, Shot,
    capture::{Capturer, Copy},
    shell::TestLock,
    wait_for,
};

/// How many pixels of the copy differ from the screenshot's `(x0, y0)`-based part by more
/// than rounding.
fn differing(copy: &Copy, shot: &Shot, (x0, y0): (usize, usize)) -> usize {
    let mut n = 0;
    for y in 0..copy.height {
        for x in 0..copy.width {
            let (a, b) = (copy.pixel((x, y)), shot.pixel((x0 + x, y0 + y)));
            if a.iter().zip(b).any(|(a, b)| a.abs_diff(b) > 2) {
                n += 1;
            }
        }
    }
    n
}

#[test]
fn screencopy_sees_what_the_screenshot_sees() {
    let compositor = Compositor::start("1280x800");
    let _w = compositor.open_still("test.copied", 0xff3366cc);
    let mut capturer = Capturer::connect(&compositor.wayland);
    assert!(capturer.has_wlr());

    let copy = capturer
        .screencopy("headless", None, false, Duration::from_secs(5))
        .expect("a copy");
    let shot = compositor.screenshot();
    assert_eq!((copy.width, copy.height), (shot.width, shot.height));
    assert_eq!(differing(&copy, &shot, (0, 0)), 0);
    assert_eq!(
        copy.pixel((640, 400)),
        [0x33, 0x66, 0xcc],
        "the window's color in the middle"
    );

    let part = capturer
        .screencopy(
            "headless",
            Some((100, 200, 64, 48)),
            false,
            Duration::from_secs(5),
        )
        .expect("a region");
    assert_eq!((part.width, part.height), (64, 48));
    assert_eq!(differing(&part, &shot, (100, 200)), 0);
}

#[test]
fn screencopy_with_damage_waits_for_a_change() {
    let compositor = Compositor::start("1280x800");
    let _a = compositor.open_still("test.first", 0xff3366cc);
    let mut capturer = Capturer::connect(&compositor.wayland);

    let first = capturer
        .screencopy("headless", None, true, Duration::from_secs(5))
        .expect("the first copy comes at once");
    assert!(
        first.damage.contains(&(0, 0, 1280, 800)),
        "all of it is new: {:?}",
        first.damage
    );
    assert!(
        capturer
            .screencopy("headless", None, true, Duration::from_millis(500))
            .is_none(),
        "nothing changed"
    );

    let _b = compositor.open_still("test.second", 0xffcc6633);
    let next = capturer
        .screencopy("headless", None, true, Duration::from_secs(5))
        .expect("a copy once something changed");
    assert!(!next.damage.is_empty());
    let shown = (0..next.height)
        .step_by(10)
        .flat_map(|y| (0..next.width).step_by(10).map(move |x| (x, y)))
        .filter(|&p| next.pixel(p) == [0xcc, 0x66, 0x33])
        .count();
    assert!(
        shown > 1000,
        "the new window is in the copy ({shown} samples)"
    );
}

#[test]
fn image_copy_capture_sees_what_the_screenshot_sees() {
    let compositor = Compositor::start("1280x800,800x600");
    let _w = compositor.open_still("test.copied", 0xff3366cc);
    let mut capturer = Capturer::connect(&compositor.wayland);

    let copies = capturer.image_copy("headless", 2, Duration::from_millis(500));
    let copy = copies[0]
        .as_ref()
        .expect("the session's first copy comes at once");
    let shot = compositor.screenshot();
    assert_eq!((copy.width, copy.height), (shot.width, shot.height));
    assert_eq!(differing(copy, &shot, (0, 0)), 0);
    assert!(copies[1].is_none(), "the next waits for a change");

    let other = capturer.image_copy("headless-2", 1, Duration::from_secs(5));
    let copy = other[0].as_ref().expect("the second display");
    let shot = compositor.screenshot_of(Some("headless-2"));
    assert_eq!((copy.width, copy.height), (800, 600));
    assert_eq!(differing(copy, &shot, (0, 0)), 0);
}

/// The pixels around `(x, y)` (32 square) that are not `color`.
fn not_color(
    pixel: impl Fn((usize, usize)) -> [u8; 3],
    (x, y): (usize, usize),
    color: [u8; 3],
) -> usize {
    (y..y + 32)
        .flat_map(|y| (x..x + 32).map(move |x| (x, y)))
        .filter(|&p| pixel(p) != color)
        .count()
}

/// A client's copy has the cursor in it when it asks for it (wlr's overlay_cursor, ext's
/// paint_cursors), and not when it does not; `subline msg shot` leaves it out.
#[test]
fn a_copy_has_the_cursor_when_it_asks() {
    let compositor = Compositor::start("1280x800");
    let _w = compositor.open_still("test.copied", 0xff3366cc);
    compositor.pointer_by(600.0, 380.0);
    compositor.wait_still();
    let blue = [0x33, 0x66, 0xcc];
    let at = (600, 380);
    let screen = compositor.screenshot();
    assert!(
        not_color(|p| screen.pixel(p), at, blue) > 0,
        "the cursor is on the screen"
    );
    let mut capturer = Capturer::connect(&compositor.wayland);
    for cursor in [false, true] {
        capturer.cursor = cursor;
        let copy = capturer
            .screencopy("headless", None, false, Duration::from_secs(5))
            .expect("a copy");
        assert_eq!(
            not_color(|p| copy.pixel(p), at, blue) > 0,
            cursor,
            "screencopy, cursor asked: {cursor}"
        );
        let copies = capturer.image_copy("headless", 1, Duration::from_secs(5));
        let copy = copies[0].as_ref().expect("an ext copy");
        assert_eq!(
            not_color(|p| copy.pixel(p), at, blue) > 0,
            cursor,
            "image copy, cursor asked: {cursor}"
        );
    }
    let shot = compositor
        .shot(subline_ipc::ShotTarget::Display(None))
        .unwrap();
    assert_eq!(not_color(|p| shot.pixel(p), at, blue), 0, "shot");
}

/// A window's copies come blank while the session is locked, as its display does.
#[test]
fn a_window_copy_shows_nothing_while_locked() {
    let compositor = Compositor::start("1280x800");
    let _w = compositor.open_still("test.copied", 0xff3366cc);
    let mut capturer = Capturer::connect(&compositor.wayland);
    let copy = capturer
        .window_copy("test.copied", 1, Duration::from_secs(5))
        .remove(0)
        .expect("a copy of the window");
    assert_eq!(
        copy.pixel((copy.width / 2, copy.height / 2)),
        [0x33, 0x66, 0xcc]
    );

    let lock = TestLock::lock(&compositor.wayland, 0xff20a040);
    wait_for("locked", || {
        lock.locked.load(Ordering::Relaxed).then_some(())
    });
    let copy = capturer
        .window_copy("test.copied", 1, Duration::from_secs(5))
        .remove(0)
        .expect("a copy, blank");
    assert_ne!(
        copy.pixel((copy.width / 2, copy.height / 2)),
        [0x33, 0x66, 0xcc],
        "the window is not seen past the lock"
    );
}

#[test]
fn screencopy_with_damage_sees_a_display_plugged_in_again() {
    let compositor = Compositor::start("1280x800,800x600");
    let mut capturer = Capturer::connect(&compositor.wayland);
    assert!(
        capturer
            .screencopy("headless-2", None, true, Duration::from_secs(5))
            .is_some(),
        "the first copy"
    );

    compositor.send(Request::OutputRemove {
        name: "headless-2".into(),
    });
    compositor.send(Request::OutputAdd {
        size: [1024, 768],
        scale: None,
    });
    capturer.bind_outputs();
    let copy = capturer
        .screencopy("headless-2", None, true, Duration::from_secs(5))
        .expect("the display back under the same name is copied");
    assert!(
        copy.damage.contains(&(0, 0, 1024, 768)),
        "all of it is new: {:?}",
        copy.damage
    );
}

#[test]
fn a_copy_fails_while_the_screen_is_off() {
    let compositor = Compositor::start("1280x800");
    let _w = compositor.open_still("test.copied", 0xff3366cc);
    let mut capturer = Capturer::connect(&compositor.wayland);
    compositor.send(Request::ScreenPower(false));
    assert!(
        capturer
            .screencopy("headless", None, false, Duration::from_secs(30))
            .is_none()
    );
    assert!(
        capturer.failed(),
        "refused, not left waiting for a frame that never comes"
    );

    compositor.send(Request::ScreenPower(true));
    assert!(
        capturer
            .screencopy("headless", None, false, Duration::from_secs(5))
            .is_some(),
        "on again, copies come"
    );
}

/// How many pixels of two copies of the same thing differ by more than rounding.
fn copies_differ(a: &Copy, b: &Copy) -> usize {
    assert_eq!((a.width, a.height), (b.width, b.height));
    (0..a.height)
        .flat_map(|y| (0..a.width).map(move |x| (x, y)))
        .filter(|&p| {
            a.pixel(p)
                .iter()
                .zip(b.pixel(p))
                .any(|(a, b)| a.abs_diff(b) > 2)
        })
        .count()
}

/// On the GPU, a client's dmabuf is drawn into straight away: the same picture as shm gets,
/// upright, for the whole display or a part of it, turned or not.
#[test]
fn a_screencopy_into_a_dmabuf_is_what_shm_gets() {
    let Some(compositor) = Compositor::new("1280x800").gpu() else {
        return;
    };
    let w = compositor.open_still("test.copied", 0xff3366cc);
    let mut shm = Capturer::connect(&compositor.wayland);
    let mut dma = Capturer::connect(&compositor.wayland);
    dma.use_dmabuf();

    let copy = dma
        .screencopy("headless", None, false, Duration::from_secs(5))
        .expect("a copy");
    assert!(copy.dmabuf, "a dmabuf was offered and taken");
    assert_eq!(
        differing(&copy, &compositor.screenshot(), (0, 0)),
        0,
        "upright, as the screenshot"
    );
    assert_eq!(copy.pixel((640, 400)), [0x33, 0x66, 0xcc]);
    let part = dma
        .screencopy(
            "headless",
            Some((100, 200, 64, 48)),
            false,
            Duration::from_secs(5),
        )
        .expect("a region");
    assert!(part.dmabuf);
    assert_eq!(
        differing(&part, &compositor.screenshot(), (100, 200)),
        0,
        "the region's own part"
    );

    compositor.send(Request::Sensor("left-up".into()));
    wait_for("turned", || {
        (compositor.outputs().outputs[0].transform == "90").then_some(())
    });
    wait_for("the window drawn at the turned width", || {
        (w.drawn_width.load(Ordering::Relaxed) == 800).then_some(())
    });
    compositor.wait_still();
    for region in [None, Some((100, 300, 200, 64))] {
        let a = shm
            .screencopy("headless", region, false, Duration::from_secs(5))
            .expect("shm");
        let b = dma
            .screencopy("headless", region, false, Duration::from_secs(5))
            .expect("dmabuf");
        assert!(!a.dmabuf && b.dmabuf);
        assert_eq!(copies_differ(&a, &b), 0, "turned, {region:?}");
    }
}

#[test]
fn a_screencopy_with_damage_into_a_dmabuf_waits_for_a_change() {
    let Some(compositor) = Compositor::new("1280x800").gpu() else {
        return;
    };
    let _a = compositor.open_still("test.first", 0xff3366cc);
    let mut capturer = Capturer::connect(&compositor.wayland);
    capturer.use_dmabuf();
    let first = capturer
        .screencopy("headless", None, true, Duration::from_secs(5))
        .expect("the first copy comes at once");
    assert!(
        first.dmabuf && first.damage.contains(&(0, 0, 1280, 800)),
        "all of it is new: {:?}",
        first.damage
    );
    assert!(
        capturer
            .screencopy("headless", None, true, Duration::from_millis(500))
            .is_none(),
        "nothing changed"
    );
    let _b = compositor.open_still("test.second", 0xffcc6633);
    let next = capturer
        .screencopy("headless", None, true, Duration::from_secs(5))
        .expect("a copy once something changed");
    let shown = (0..next.height)
        .step_by(10)
        .flat_map(|y| (0..next.width).step_by(10).map(move |x| (x, y)))
        .filter(|&p| next.pixel(p) == [0xcc, 0x66, 0x33])
        .count();
    assert!(
        shown > 1000,
        "the new window is in the copy ({shown} samples)"
    );
}

#[test]
fn image_copy_capture_into_a_dmabuf_shows_the_display_and_a_window() {
    let Some(compositor) = Compositor::new("1280x800").gpu() else {
        return;
    };
    let _w = compositor.open_still("test.copied", 0xff3366cc);
    let mut shm = Capturer::connect(&compositor.wayland);
    let mut dma = Capturer::connect(&compositor.wayland);
    dma.use_dmabuf();

    let copies = dma.image_copy("headless", 2, Duration::from_millis(500));
    let copy = copies[0]
        .as_ref()
        .expect("the session's first copy comes at once");
    assert!(copy.dmabuf, "the session offered the render node's dmabufs");
    assert_eq!(
        differing(copy, &compositor.screenshot(), (0, 0)),
        0,
        "upright, as the screenshot"
    );
    assert!(copies[1].is_none(), "the next waits for a change");

    let a = shm
        .window_copy("test.copied", 1, Duration::from_secs(5))
        .remove(0)
        .expect("the window in shm");
    let b = dma
        .window_copy("test.copied", 1, Duration::from_secs(5))
        .remove(0)
        .expect("the window in a dmabuf");
    assert!(b.dmabuf);
    assert_eq!(b.pixel((b.width / 2, b.height / 2)), [0x33, 0x66, 0xcc]);
    assert_eq!(copies_differ(&a, &b), 0);
}
