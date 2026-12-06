//! What another shell (DankMaterialShell, swaylock) needs of subline: layer surfaces with their
//! zones, layers and keyboard, a session lock, and the pointer following the keyboard.

mod common;

use std::{sync::atomic::Ordering, time::Duration};

use common::{
    Compositor,
    client::TestWindow,
    shell::{Anchor, KeyboardInteractivity, Layer, LayerSpec, TestLayer, TestLock},
    wait_for,
};
use subline_ipc::{Action, Request, Socket};

const RED: (u32, [u8; 3]) = (0xffc02020, [0xc0, 0x20, 0x20]);
const GREEN: (u32, [u8; 3]) = (0xff20a040, [0x20, 0xa0, 0x40]);
const BLUE: (u32, [u8; 3]) = (0xff2040c0, [0x20, 0x40, 0xc0]);

fn bar(color: u32, keyboard: KeyboardInteractivity) -> LayerSpec {
    LayerSpec {
        layer: Layer::Top,
        anchor: Anchor::TOP | Anchor::LEFT | Anchor::RIGHT,
        size: (0, 40),
        exclusive: 40,
        keyboard,
        color,
        popup: false,
    }
}

fn work_area(compositor: &Compositor) -> [i32; 4] {
    compositor.state().work_area
}

fn pressed(keys: &std::sync::Mutex<Vec<(u32, bool)>>, code: u32) -> bool {
    keys.lock().unwrap().contains(&(code, true))
}

#[test]
fn a_layer_bar_hangs_below_the_top_bar_and_keeps_its_zone_clear() {
    let compositor = Compositor::new("1520x952")
        .config(
            "version = 1
",
        )
        .start();
    let _a = compositor.open("test.a", RED.0);
    assert_eq!(
        work_area(&compositor),
        [0, 32, 1520, 920],
        "the top bar alone"
    );

    let layer = TestLayer::open(
        &compositor.wayland,
        bar(GREEN.0, KeyboardInteractivity::None),
    );
    wait_for("the bar configured across the display", || {
        (layer.size() == (1520, 40)).then_some(())
    });
    wait_for("the windows to make room", || {
        (work_area(&compositor) == [0, 72, 1520, 880]).then_some(())
    });
    compositor.wait_still();
    wait_for("a frame callback", || {
        (layer.frames.load(Ordering::Relaxed) > 0).then_some(())
    });
    let shot = compositor.screenshot();
    assert_eq!(shot.pixel((760, 50)), GREEN.1, "the bar under the top bar");
    assert_ne!(shot.pixel((760, 10)), GREEN.1, "the top bar over it");
    assert_eq!(shot.pixel((760, 500)), RED.1, "the window below");
    assert_eq!(shot.pixel((760, 73)), RED.1, "from the bar's edge");

    drop(layer);
    wait_for("the room back", || {
        (work_area(&compositor) == [0, 32, 1520, 920]).then_some(())
    });

    // Without the top bar the bar is at the top.
    compositor.configure("version = 1\n[shell]\ntop_bar = false\n");
    wait_for("no top bar", || {
        (work_area(&compositor) == [0, 0, 1520, 952]).then_some(())
    });
    let layer = TestLayer::open(
        &compositor.wayland,
        bar(GREEN.0, KeyboardInteractivity::None),
    );
    wait_for("the bar drawn", || {
        (layer.size() == (1520, 40)).then_some(())
    });
    wait_for("the bar alone", || {
        (work_area(&compositor) == [0, 40, 1520, 912]).then_some(())
    });
    compositor.wait_still();
    let shot = compositor.screenshot();
    assert_eq!(shot.pixel((760, 10)), GREEN.1, "the bar at the very top");
    assert_eq!(shot.pixel((760, 41)), RED.1);
}

#[test]
fn a_bar_menu_opens_below_the_bar_over_the_windows() {
    let compositor = Compositor::start("1520x952");
    let _a = compositor.open("test.a", RED.0);
    let layer = TestLayer::open(
        &compositor.wayland,
        LayerSpec {
            popup: true,
            ..bar(GREEN.0, KeyboardInteractivity::None)
        },
    );
    wait_for("the menu drawn", || {
        layer.popup_drawn.load(Ordering::Relaxed).then_some(())
    });
    compositor.wait_still();
    wait_for("the menu on screen", || {
        let shot = compositor.screenshot();
        (shot.pixel((760, 50)) == GREEN.1
            && shot.pixel((760, 100)) == [0xff, 0xff, 0xff]
            && shot.pixel((700, 100)) == RED.1)
            .then_some(())
    });
}

#[test]
fn an_overlay_is_over_the_windows_and_takes_the_tap() {
    let compositor = Compositor::start("1520x952");
    let a = compositor.open("test.a", RED.0);
    let spec = LayerSpec {
        layer: Layer::Overlay,
        anchor: Anchor::empty(),
        size: (200, 200),
        exclusive: 0,
        keyboard: KeyboardInteractivity::None,
        color: BLUE.0,
        popup: false,
    };
    let layer = TestLayer::open(&compositor.wayland, spec);
    wait_for("the overlay configured", || {
        (layer.size() == (200, 200)).then_some(())
    });
    compositor.wait_still();
    let shot = compositor.screenshot();
    assert_eq!(shot.pixel((760, 476)), BLUE.1, "over the window");
    assert_eq!(shot.pixel((300, 476)), RED.1);
    assert_eq!(work_area(&compositor), [0, 32, 1520, 920], "no zone");

    compositor.tap((0.5, 0.5));
    wait_for("the overlay touched", || {
        (layer.input.touches.load(Ordering::Relaxed) == 1).then_some(())
    });
    assert_eq!(
        a.touch.downs.load(Ordering::Relaxed),
        0,
        "not the window under it"
    );
    compositor.tap((0.2, 0.5));
    wait_for("the window touched beside it", || {
        (a.touch.downs.load(Ordering::Relaxed) == 1).then_some(())
    });
    assert_eq!(layer.input.touches.load(Ordering::Relaxed), 1);

    // In the overview too.
    compositor.action(Action::Overview);
    compositor.wait_still();
    compositor.tap((0.5, 0.5));
    wait_for("the overlay touched in the overview", || {
        (layer.input.touches.load(Ordering::Relaxed) == 2).then_some(())
    });
}

#[test]
fn an_exclusive_layer_takes_the_keys_until_it_goes() {
    let compositor = Compositor::start("1520x952");
    let a = compositor.open("test.a", RED.0);
    compositor.key(30);
    wait_for("the window typed into", || {
        pressed(&a.text.keys, 30).then_some(())
    });

    let spec = LayerSpec {
        layer: Layer::Top,
        anchor: Anchor::TOP,
        size: (300, 100),
        exclusive: 0,
        keyboard: KeyboardInteractivity::Exclusive,
        color: BLUE.0,
        popup: false,
    };
    let layer = TestLayer::open(&compositor.wayland, spec);
    wait_for("the keyboard on the layer", || {
        layer
            .input
            .keyboard_entered
            .load(Ordering::Relaxed)
            .then_some(())
    });
    compositor.key(31);
    wait_for("the layer typed into", || {
        pressed(&layer.input.keys, 31).then_some(())
    });
    assert!(!pressed(&a.text.keys, 31), "not the window");

    drop(layer);
    wait_for("the window again", || {
        compositor.key(32);
        pressed(&a.text.keys, 32).then_some(())
    });
}

#[test]
fn a_lock_holds_every_display_until_unlocked() {
    let compositor = Compositor::start("1520x952,800x600");
    let a = compositor.open("test.a", RED.0);
    let lock = TestLock::lock(&compositor.wayland, GREEN.0);
    wait_for("locked", || {
        lock.locked.load(Ordering::Relaxed).then_some(())
    });
    wait_for("both displays covered", || {
        (lock.drawn.load(Ordering::Relaxed) >= 2).then_some(())
    });
    assert!(compositor.state().locked);
    wait_for("the lock surfaces drawn", || {
        let (main, other) = (
            compositor.screenshot(),
            compositor.screenshot_of(Some("headless-2")),
        );
        (main.pixel((760, 476)) == GREEN.1
            && main.pixel((760, 10)) == GREEN.1
            && other.pixel((400, 300)) == GREEN.1)
            .then_some(())
    });

    compositor.tap((0.5, 0.5));
    wait_for("the lock touched", || {
        (lock.input.touches.load(Ordering::Relaxed) == 1).then_some(())
    });
    assert_eq!(
        a.touch.downs.load(Ordering::Relaxed),
        0,
        "nothing under the lock"
    );
    compositor.key(30);
    wait_for("the lock typed into", || {
        pressed(&lock.input.keys, 30).then_some(())
    });
    assert!(!pressed(&a.text.keys, 30), "nothing typed past the lock");
    let refused = Socket::connect_to(&compositor.ipc)
        .unwrap()
        .send(&Request::action(Action::Overview))
        .unwrap();
    assert!(
        refused.is_err(),
        "no shell actions from outside while locked"
    );
    assert_eq!(compositor.state().view, subline_ipc::View::Cell);

    lock.unlock();
    wait_for("unlocked", || (!compositor.state().locked).then_some(()));
    compositor.wait_still();
    assert_eq!(
        compositor.screenshot().pixel((760, 476)),
        RED.1,
        "the window back"
    );
    compositor.key(31);
    wait_for("the window typed into again", || {
        pressed(&a.text.keys, 31).then_some(())
    });
}

#[test]
fn a_lock_outlives_its_client_until_another_takes_it() {
    let compositor = Compositor::start("1520x952");
    let _a = compositor.open("test.a", RED.0);
    let lock = TestLock::lock(&compositor.wayland, GREEN.0);
    wait_for("locked", || {
        lock.locked.load(Ordering::Relaxed).then_some(())
    });
    lock.crash();
    std::thread::sleep(Duration::from_millis(200));
    assert!(compositor.state().locked, "still locked");
    wait_for("the own lock standing in", || {
        (compositor.state().power.holder.as_deref() == Some("standing-in")).then_some(())
    });
    assert_ne!(
        compositor.screenshot().pixel((760, 476)),
        GREEN.1,
        "the dead client's surface is gone"
    );

    let again = TestLock::lock(&compositor.wayland, BLUE.0);
    wait_for("locked again", || {
        again.locked.load(Ordering::Relaxed).then_some(())
    });
    wait_for("the new lock drawn", || {
        (compositor.screenshot().pixel((760, 476)) == BLUE.1).then_some(())
    });
    let refused = TestLock::lock(&compositor.wayland, GREEN.0);
    wait_for("a third refused", || {
        refused.finished.load(Ordering::Relaxed).then_some(())
    });
    again.unlock();
    wait_for("unlocked", || (!compositor.state().locked).then_some(()));
}

/// Each of `a` and `b` alone in a cell, `b` in the one right of `a`'s, at hand.
fn side_by_side(compositor: &Compositor) -> (TestWindow, TestWindow) {
    let a = compositor.open("test.a", RED.0);
    compositor.send(Request::cell(1, 0));
    let b = compositor.open("test.b", BLUE.0);
    (a, b)
}

/// The keyboard moves the cells under a still cursor; a click without moving goes to what is
/// under the cursor now, not to the window the pointer last entered.
#[test]
fn a_click_after_the_keyboard_moved_focus_goes_to_the_window_under_the_cursor() {
    let compositor = Compositor::start("1520x952");
    let (a, b) = side_by_side(&compositor);
    compositor.wait_still();
    compositor.pointer_by(760.0, 476.0);
    compositor.click();
    wait_for("b clicked", || {
        (b.pointer.buttons.load(Ordering::Relaxed) == 1).then_some(())
    });

    compositor.action(Action::FocusLeft);
    wait_for("a focused", || {
        (compositor.focused_app()? == "test.a").then_some(())
    });
    compositor.wait_still();
    assert_eq!(
        compositor.screenshot().pixel((700, 476)),
        RED.1,
        "a under the cursor"
    );
    compositor.click();
    wait_for("the click on a", || {
        (a.pointer.buttons.load(Ordering::Relaxed) == 1).then_some(())
    });
    assert_eq!(b.pointer.buttons.load(Ordering::Relaxed), 1, "none on b");
    assert_eq!(compositor.focused_app().as_deref(), Some("test.a"));
}

/// A touch hides the cursor and leaves the pointer where it was; the keyboard moves another
/// window under it. A click or the wheel without moving goes to what is under the cursor now.
#[test]
fn a_click_and_the_wheel_after_a_touch_go_to_the_window_under_the_cursor() {
    let compositor = Compositor::start("1520x952");
    let (a, b) = side_by_side(&compositor);
    compositor.wait_still();
    compositor.pointer_by(760.0, 476.0);
    compositor.click();
    wait_for("b clicked", || {
        (b.pointer.buttons.load(Ordering::Relaxed) == 1).then_some(())
    });
    compositor.tap((0.5, 0.5));

    compositor.action(Action::FocusLeft);
    wait_for("a focused", || {
        (compositor.focused_app()? == "test.a").then_some(())
    });
    compositor.wait_still();
    compositor.click();
    wait_for("the click on a", || {
        (a.pointer.buttons.load(Ordering::Relaxed) == 1).then_some(())
    });
    assert_eq!(b.pointer.buttons.load(Ordering::Relaxed), 1, "none on b");

    compositor.tap((0.5, 0.5));
    compositor.action(Action::FocusRight);
    wait_for("b focused", || {
        (compositor.focused_app()? == "test.b").then_some(())
    });
    compositor.wait_still();
    compositor.send(Request::PointerAxis { dx: 0.0, dy: 30.0 });
    wait_for("the wheel on b", || {
        (b.pointer.scrolls.load(Ordering::Relaxed) > 0).then_some(())
    });
    assert_eq!(a.pointer.scrolls.load(Ordering::Relaxed), 0, "none on a");
}

/// A touch hides the cursor over a window, then the session locks: a click or the wheel without
/// moving goes to the lock surface, never to the window under it.
#[test]
fn a_click_and_the_wheel_under_a_lock_reach_only_the_lock() {
    let compositor = Compositor::start("1520x952");
    let a = compositor.open("test.a", RED.0);
    compositor.wait_still();
    compositor.pointer_by(760.0, 476.0);
    compositor.click();
    wait_for("a clicked", || {
        (a.pointer.buttons.load(Ordering::Relaxed) == 1).then_some(())
    });
    compositor.tap((0.5, 0.5));

    let lock = TestLock::lock(&compositor.wayland, GREEN.0);
    wait_for("locked", || {
        lock.locked.load(Ordering::Relaxed).then_some(())
    });
    wait_for("the lock surface drawn", || {
        (compositor.screenshot().pixel((760, 476)) == GREEN.1).then_some(())
    });
    compositor.click();
    wait_for("the lock clicked", || {
        (lock.input.buttons.load(Ordering::Relaxed) == 1).then_some(())
    });
    compositor.send(Request::PointerAxis { dx: 0.0, dy: 30.0 });
    std::thread::sleep(Duration::from_millis(200));
    assert_eq!(
        a.pointer.buttons.load(Ordering::Relaxed),
        1,
        "no click past the lock"
    );
    assert_eq!(
        a.pointer.scrolls.load(Ordering::Relaxed),
        0,
        "no wheel past the lock"
    );
}

/// A lock that comes while a finger pulls the bottom edge ends the pull: once unlocked the
/// cell view is back as it was, not held half zoomed out.
#[test]
fn a_lock_mid_gesture_leaves_nothing_half_done() {
    let compositor = Compositor::start("1520x952");
    let _a = compositor.open("test.a", RED.0);
    compositor.wait_still();
    let before = compositor.screenshot();
    let pull: Vec<(u64, u32, &str, (f64, f64))> = (0..12)
        .map(|i| {
            (
                i * 16_000,
                0,
                if i == 0 { "down" } else { "motion" },
                (0.5, 0.998 - i as f64 * 0.03),
            )
        })
        .collect();
    compositor.replay_events(&pull);
    assert!(
        compositor.state().animating
            || compositor.screenshot().pixel((20, 476)) != before.pixel((20, 476)),
        "the cell view follows the pull"
    );

    let lock = TestLock::lock(&compositor.wayland, GREEN.0);
    wait_for("locked", || {
        lock.locked.load(Ordering::Relaxed).then_some(())
    });
    compositor.replay_events(&[(300_000, 0, "up", (0.0, 0.0))]);
    lock.unlock();
    wait_for("unlocked", || (!compositor.state().locked).then_some(()));
    compositor.wait_still();
    let after = compositor.screenshot();
    for y in (100..900).step_by(200) {
        for x in (20..1500).step_by(300) {
            assert_eq!(
                after.pixel((x, y)),
                before.pixel((x, y)),
                "({x}, {y}) as before the pull"
            );
        }
    }
}

/// Ctrl+Alt+Backspace does not end a locked session; once the lock's client is gone (the own
/// lock standing in), it does.
#[test]
fn the_session_ends_past_a_lock_only_when_its_client_is_gone() {
    let mut compositor = Compositor::start("1520x952");
    let lock = TestLock::lock(&compositor.wayland, GREEN.0);
    wait_for("locked", || {
        lock.locked.load(Ordering::Relaxed).then_some(())
    });
    let end = |c: &Compositor| {
        for code in [29, 56, 14] {
            c.send(Request::Key {
                code,
                pressed: true,
            });
        }
        for code in [14, 56, 29] {
            c.send(Request::Key {
                code,
                pressed: false,
            });
        }
    };
    end(&compositor);
    wait_for("the keys at the lock", || {
        pressed(&lock.input.keys, 14).then_some(())
    });
    assert!(compositor.alive(), "the session goes on under the lock");

    lock.crash();
    std::thread::sleep(Duration::from_millis(200));
    assert!(compositor.state().locked);
    for code in [29, 56, 14] {
        let _ = Socket::connect_to(&compositor.ipc).map(|mut s| {
            s.send(&Request::Key {
                code,
                pressed: true,
            })
        });
    }
    assert!(compositor.wait_exit(), "the way out of a dead lock");
}

#[test]
fn a_side_bar_keeps_the_tiles_beside_it() {
    let compositor = Compositor::start("1520x952");
    let spec = LayerSpec {
        layer: Layer::Bottom,
        anchor: Anchor::LEFT | Anchor::TOP | Anchor::BOTTOM,
        size: (200, 0),
        exclusive: 200,
        keyboard: KeyboardInteractivity::None,
        color: GREEN.0,
        popup: false,
    };
    let _bar = TestLayer::open(&compositor.wayland, spec);
    wait_for("the windows to make room", || {
        (work_area(&compositor) == [200, 32, 1320, 920]).then_some(())
    });
    let _a = compositor.open("test.a", RED.0);
    let _b = compositor.open("test.b", BLUE.0);
    compositor.wait_still();
    let shot = compositor.screenshot();
    assert_eq!(shot.pixel((199, 500)), GREEN.1);
    assert_eq!(shot.pixel((210, 500)), RED.1, "a from the bar's edge");
    assert_eq!(shot.pixel((850, 500)), RED.1, "the area halved");
    assert_eq!(shot.pixel((870, 500)), BLUE.1);
    assert_eq!(shot.pixel((1510, 500)), BLUE.1);
}
