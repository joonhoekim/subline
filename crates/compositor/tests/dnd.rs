//! Drag and drop between windows through wl_data_device, by the pointer and by a finger: the
//! data goes through the pipe and the source hears the drop and the finish; a drop on the shell,
//! Escape, a lock, the screen going off and the source going away cancel, and leave nothing
//! holding the pointer or the finger.

mod common;

use std::{sync::atomic::Ordering, time::Duration};

use common::{
    Compositor,
    dnd::{DndAsk, DndWindow, TEXT},
    shell::TestLock,
    wait_for,
};
use subline_ipc::{Action, Request};

const RED: u32 = 0xffc02020;
const BLUE: u32 = 0xff2040c0;
const GREEN: (u32, [u8; 3]) = (0xff20c040, [0x20, 0xc0, 0x40]);
const KEY_ESC: u32 = 1;

/// The icon's pixels on the main display: a 32 px square, under the cursor.
fn icon_shown(compositor: &Compositor) -> bool {
    let shot = compositor.screenshot();
    let green = (0..shot.height)
        .flat_map(|y| (0..shot.width).map(move |x| (x, y)))
        .filter(|&p| shot.pixel(p) == GREEN.1)
        .count();
    green >= 32 * 32 * 3 / 4
}

fn n(counter: &std::sync::atomic::AtomicU32) -> u32 {
    counter.load(Ordering::Relaxed)
}

fn open(compositor: &Compositor, app: &str, color: u32) -> DndWindow {
    let w = DndWindow::open(&compositor.wayland, app, color);
    wait_for(app, || (compositor.focused_app()? == app).then_some(()));
    wait_for("first buffer", || {
        (w.drawn.load(Ordering::Relaxed) > 0).then_some(())
    });
    w
}

/// A cell split in two, a on the left and b on the right, each 760 wide.
fn two(config: Option<&str>) -> (Compositor, DndWindow, DndWindow) {
    let compositor = match config {
        Some(config) => Compositor::new("1520x952").config(config).start(),
        None => Compositor::start("1520x952"),
    };
    let a = open(&compositor, "test.a", RED);
    let b = open(&compositor, "test.b", BLUE);
    if config.is_none() {
        wait_for("b at half the width", || {
            (b.drawn.load(Ordering::Relaxed) == 760).then_some(())
        });
    }
    compositor.wait_still();
    (compositor, a, b)
}

fn press(compositor: &Compositor, pressed: bool) {
    compositor.send(Request::PointerButton {
        pressed,
        secondary: false,
    });
}

/// The pointer pressed on `from`, which starts a drag; moved until the drag is over it.
fn pointer_drag(compositor: &Compositor, from: &DndWindow, icon: Option<u32>, payload: &str) {
    let (pressed, entered) = (n(&from.log.press), n(&from.log.enters));
    press(compositor, true);
    wait_for("the press", || {
        (n(&from.log.press) != pressed).then_some(())
    });
    from.drag(false, icon, payload);
    wait_for("the drag over where it started", || {
        compositor.pointer_by(1.0, 0.0);
        (n(&from.log.enters) > entered).then_some(())
    });
}

/// After the drag: a click reaches the window under the pointer, so nothing holds it.
fn clicks_through(compositor: &Compositor, window: &DndWindow) {
    let before = n(&window.log.press);
    compositor.click();
    wait_for("a click on the window", || {
        (n(&window.log.press) != before).then_some(())
    });
}

#[test]
fn a_pointer_drag_carries_the_data_to_the_other_window() {
    let (compositor, a, b) = two(None);
    compositor.pointer_by(380.0, 476.0);
    pointer_drag(&compositor, &a, Some(GREEN.0), "from a");
    compositor.pointer_by(760.0, 0.0);
    wait_for("the drag over b", || (n(&b.log.enters) == 1).then_some(()));
    wait_for("it left a", || (n(&a.log.leaves) >= 1).then_some(()));
    assert!(
        b.log.offered.lock().unwrap().iter().any(|k| k == TEXT),
        "{:?}",
        b.log.offered.lock().unwrap()
    );
    compositor.pointer_by(10.0, 10.0);
    wait_for("motion over b", || (n(&b.log.motions) > 0).then_some(()));

    compositor.keep("pointer-drag");
    assert!(icon_shown(&compositor), "the icon at the pointer");

    press(&compositor, false);
    wait_for("the data through the pipe", || b.received());
    assert_eq!(b.received().as_deref(), Some("from a"));
    wait_for("the source finished", || {
        (n(&a.log.finished) == 1).then_some(())
    });
    assert_eq!(n(&a.log.dropped), 1, "dnd_drop_performed");
    assert_eq!(n(&a.log.cancelled), 0);
    wait_for("the pointer enters b again", || {
        (n(&b.log.pointer_enters) >= 1).then_some(())
    });
    assert_eq!(
        compositor.focused_app().as_deref(),
        Some("test.a"),
        "the drop moves no keyboard"
    );
    assert!(!icon_shown(&compositor), "the icon is gone");
    clicks_through(&compositor, &b);
}

#[test]
fn a_drag_within_one_window_drops_on_itself() {
    let (compositor, a, _b) = two(None);
    compositor.pointer_by(200.0, 400.0);
    pointer_drag(&compositor, &a, None, "within");
    compositor.pointer_by(200.0, 100.0);
    wait_for("motion over a", || (n(&a.log.motions) > 0).then_some(()));
    press(&compositor, false);
    wait_for("the data", || a.received());
    assert_eq!(a.received().as_deref(), Some("within"));
    wait_for("finished", || (n(&a.log.finished) == 1).then_some(()));
}

#[test]
fn escape_cancels_a_drag() {
    let (compositor, a, b) = two(None);
    compositor.pointer_by(380.0, 476.0);
    pointer_drag(&compositor, &a, Some(GREEN.0), "esc");
    compositor.pointer_by(760.0, 0.0);
    wait_for("the drag over b", || (n(&b.log.enters) == 1).then_some(()));
    compositor.send(Request::KeyTap { code: KEY_ESC });
    wait_for("the source cancelled", || {
        (n(&a.log.cancelled) == 1).then_some(())
    });
    wait_for("b left", || (n(&b.log.leaves) >= 1).then_some(()));
    press(&compositor, false);
    assert_eq!(n(&b.log.drops), 0);
    assert!(!icon_shown(&compositor), "no icon");
    clicks_through(&compositor, &b);
}

#[test]
fn a_drop_on_the_top_bar_or_the_dock_is_cancelled() {
    let (compositor, a, b) = two(None);
    compositor.pointer_by(380.0, 476.0);
    pointer_drag(&compositor, &a, None, "top bar");
    compositor.pointer_by(0.0, -470.0);
    wait_for("the drag left a over the top bar", || {
        (n(&a.log.leaves) >= 1).then_some(())
    });
    press(&compositor, false);
    wait_for("cancelled on the top bar", || {
        (n(&a.log.cancelled) == 1).then_some(())
    });
    assert_eq!(n(&a.log.drops), 0);

    compositor.action(Action::ToggleDock);
    compositor.wait_still();
    compositor.pointer_by(0.0, 470.0);
    let leaves = n(&a.log.leaves);
    pointer_drag(&compositor, &a, None, "dock");
    compositor.pointer_by(380.0, 420.0);
    wait_for("the drag left a over the dock", || {
        (n(&a.log.leaves) > leaves).then_some(())
    });
    assert_eq!(n(&b.log.enters), 0, "not b, under the dock");
    press(&compositor, false);
    wait_for("cancelled on the dock", || {
        (n(&a.log.cancelled) == 2).then_some(())
    });
    assert_eq!(n(&b.log.drops), 0);
}

#[test]
fn a_lock_cancels_a_drag_and_leaves_no_grab() {
    let (compositor, a, b) = two(None);
    compositor.pointer_by(380.0, 476.0);
    pointer_drag(&compositor, &a, Some(GREEN.0), "lock");
    compositor.pointer_by(760.0, 0.0);
    wait_for("the drag over b", || (n(&b.log.enters) == 1).then_some(()));
    let lock = TestLock::lock(&compositor.wayland, 0xff808080);
    wait_for("locked", || {
        lock.locked.load(Ordering::Relaxed).then_some(())
    });
    wait_for("the source cancelled", || {
        (n(&a.log.cancelled) == 1).then_some(())
    });
    press(&compositor, false);
    lock.unlock();
    wait_for("unlocked", || (!compositor.state().locked).then_some(()));
    assert_eq!(n(&b.log.drops), 0);
    clicks_through(&compositor, &b);
}

#[test]
fn the_screen_going_off_cancels_a_drag() {
    let (compositor, a, b) = two(None);
    compositor.pointer_by(380.0, 476.0);
    pointer_drag(&compositor, &a, None, "off");
    compositor.send(Request::ScreenPower(false));
    wait_for("the source cancelled", || {
        (n(&a.log.cancelled) == 1).then_some(())
    });
    compositor.send(Request::ScreenPower(true));
    press(&compositor, false);
    compositor.pointer_by(760.0, 0.0);
    clicks_through(&compositor, &b);
}

#[test]
fn a_source_that_goes_away_ends_its_drag() {
    let (compositor, a, b) = two(None);
    compositor.pointer_by(380.0, 476.0);
    pointer_drag(&compositor, &a, Some(GREEN.0), "gone");
    compositor.pointer_by(760.0, 0.0);
    wait_for("the drag over b", || (n(&b.log.enters) == 1).then_some(()));
    a.ask(DndAsk::DropSource);
    wait_for("b left", || (n(&b.log.leaves) >= 1).then_some(()));
    wait_for("no icon", || (!icon_shown(&compositor)).then_some(()));
    press(&compositor, false);
    assert_eq!(n(&b.log.drops), 0);
    clicks_through(&compositor, &b);
}

/// Touch events at `t` ms, each its own frame.
fn touch(compositor: &Compositor, events: &[(u64, u32, &str, (f64, f64))]) {
    let events: Vec<_> = events
        .iter()
        .map(|&(ms, slot, kind, at)| (ms * 1000, slot, kind, at))
        .collect();
    compositor.replay_events(&events);
}

#[test]
fn a_finger_drags_too_and_more_fingers_do_not_take_it() {
    let (compositor, a, b) = two(None);
    let cell = compositor.current_cell();
    touch(&compositor, &[(1000, 0, "down", (0.25, 0.5))]);
    wait_for("the touch", || (n(&a.log.touch) != 0).then_some(()));
    a.drag(true, Some(GREEN.0), "by finger");
    let mut t = 1600;
    let mut x = 0.25;
    wait_for("the drag over a", || {
        t += 20;
        x += 0.001;
        touch(&compositor, &[(t, 0, "motion", (x, 0.5))]);
        (n(&a.log.enters) > 0).then_some(())
    });
    for step in 1..=10 {
        touch(
            &compositor,
            &[(
                t + step * 20,
                0,
                "motion",
                (x + (0.75 - x) * step as f64 / 10.0, 0.5),
            )],
        );
    }
    t += 200;
    wait_for("the drag over b", || (n(&b.log.enters) == 1).then_some(()));
    compositor.keep("touch-drag");
    assert!(icon_shown(&compositor), "the icon at the finger");

    // Two more fingers come, well after the first, and move with it: a three-finger swipe if
    // they had come together, an app's touch now.
    touch(
        &compositor,
        &[
            (t + 20, 1, "down", (0.6, 0.4)),
            (t + 25, 2, "down", (0.6, 0.6)),
        ],
    );
    for step in 1..=10 {
        let dx = 0.01 * step as f64;
        let ms = t + 40 + step * 20;
        touch(
            &compositor,
            &[
                (ms, 0, "motion", (0.75 - dx, 0.5)),
                (ms, 1, "motion", (0.6 - dx, 0.4)),
                (ms, 2, "motion", (0.6 - dx, 0.6)),
            ],
        );
    }
    t += 300;
    assert_eq!(n(&a.log.cancelled), 0, "the drag holds");
    assert_eq!(compositor.current_cell(), cell, "no swipe");
    touch(&compositor, &[(t, 0, "up", (0.0, 0.0))]);
    wait_for("the data", || b.received());
    assert_eq!(b.received().as_deref(), Some("by finger"));
    wait_for("finished", || (n(&a.log.finished) == 1).then_some(()));
    touch(
        &compositor,
        &[(t + 20, 1, "up", (0.0, 0.0)), (t + 20, 2, "up", (0.0, 0.0))],
    );
    assert_eq!(n(&a.log.touch_cancels), 0);
}

#[test]
fn a_lock_cancels_a_finger_drag() {
    let (compositor, a, b) = two(None);
    touch(&compositor, &[(1000, 0, "down", (0.25, 0.5))]);
    wait_for("the touch", || (n(&a.log.touch) != 0).then_some(()));
    a.drag(true, None, "lock");
    let mut t = 1600;
    wait_for("the drag over a", || {
        t += 20;
        touch(
            &compositor,
            &[(t, 0, "motion", (0.25 + (t - 1600) as f64 / 1e5, 0.5))],
        );
        (n(&a.log.enters) > 0).then_some(())
    });
    touch(&compositor, &[(t + 20, 0, "motion", (0.75, 0.5))]);
    wait_for("the drag over b", || (n(&b.log.enters) == 1).then_some(()));
    let lock = TestLock::lock(&compositor.wayland, 0xff808080);
    wait_for("locked", || {
        lock.locked.load(Ordering::Relaxed).then_some(())
    });
    wait_for("the source cancelled", || {
        (n(&a.log.cancelled) == 1).then_some(())
    });
    touch(&compositor, &[(t + 40, 0, "up", (0.0, 0.0))]);
    lock.unlock();
    wait_for("unlocked", || (!compositor.state().locked).then_some(()));
    assert_eq!(n(&b.log.drops), 0);
    let before = n(&b.log.touch);
    compositor.tap((0.75, 0.5));
    wait_for("a tap on b", || (n(&b.log.touch) != before).then_some(()));
}

/// a in the middle cell, b alone in the one right of it, at hand.
fn two_cells(config: &str) -> (Compositor, DndWindow, DndWindow) {
    let compositor = Compositor::new("1520x952").config(config).start();
    let a = open(&compositor, "test.a", RED);
    compositor.send(Request::Cell(6));
    let b = open(&compositor, "test.b", BLUE);
    compositor.wait_still();
    (compositor, a, b)
}

/// With `dnd.edge_dwell`, a drag held at the left edge brings the cell on the left in, as a
/// swipe would, and drops there.
#[test]
fn held_at_an_edge_the_drag_moves_the_grid() {
    let (compositor, a, b) = two_cells("version = 1\n[dnd]\nedge_dwell = true\n");
    compositor.pointer_by(760.0, 476.0);
    pointer_drag(&compositor, &b, None, "across");
    let cell = compositor.current_cell();
    compositor.pointer_by(-2000.0, 0.0);
    wait_for("the grid moved", || {
        (compositor.current_cell() != cell).then_some(())
    });
    compositor.pointer_by(300.0, 0.0);
    wait_for("the drag over a", || (n(&a.log.enters) >= 1).then_some(()));
    std::thread::sleep(Duration::from_millis(50));
    press(&compositor, false);
    wait_for("the data", || a.received());
    assert_eq!(a.received().as_deref(), Some("across"));
}

/// Without it (the default) a drag can rest at an edge.
#[test]
fn by_default_an_edge_moves_nothing() {
    let (compositor, _a, b) = two_cells("version = 1\n");
    compositor.pointer_by(760.0, 476.0);
    pointer_drag(&compositor, &b, None, "stay");
    let cell = compositor.current_cell();
    compositor.pointer_by(-2000.0, 0.0);
    std::thread::sleep(Duration::from_millis(1200));
    assert_eq!(compositor.current_cell(), cell);
    press(&compositor, false);
}
