mod common;

use std::sync::atomic::Ordering;

use common::{Compositor, client::TestWindow, wait_for};

/// Top of the keys on a 952x1520 portrait output: 4 rows of 54 px above the bottom-edge zone
/// (3.5 mm = 28.07 px, rounded up, plus 6 px).
const TOP: f64 = 1520.0 - 35.0 - 216.0;

/// Center of a key on the full-width keyboard: ten key units of 95.2 px, the middle row offset by
/// half a key, the third after a 1.5-unit shift.
fn key(row: usize, index: f64) -> (f64, f64) {
    let x = match row {
        0 => 95.2 * (index + 0.5),
        1 => 47.6 + 95.2 * (index + 0.5),
        2 => 142.8 + 95.2 * (index + 0.5),
        _ => unreachable!(),
    };
    (x / 952.0, (TOP + 54.0 * row as f64 + 27.0) / 1520.0)
}

fn letter(c: char) -> (f64, f64) {
    for (row, keys) in ["qwertyuiop", "asdfghjkl", "zxcvbnm"].iter().enumerate() {
        if let Some(i) = keys.find(c) {
            return key(row, i as f64);
        }
    }
    panic!("no key {c}");
}

fn tap(compositor: &Compositor, at: (f64, f64)) {
    compositor.replay_finger(&[(0, at.0, at.1)]);
}

#[test]
fn typing_hangul_on_the_osk() {
    let compositor = Compositor::start_rotated("952x1520", 0);
    let w = TestWindow::open_typing(&compositor.wayland, "test.typing", 0xff202020);
    wait_for("text input entered", || w.text.entered.load(Ordering::Relaxed).then_some(()));
    wait_for("keyboard up", || compositor.state().osk.then_some(()));
    compositor.wait_still();

    for c in "gksrmf".chars() {
        tap(&compositor, letter(c));
    }
    wait_for("한 committed", || (*w.text.committed.lock().unwrap() == "한").then_some(()));
    assert_eq!(*w.text.preedit.lock().unwrap(), "글");

    // Backspace edits the composing syllable before anything else.
    tap(&compositor, (0.92, (TOP + 54.0 * 2.0 + 27.0) / 1520.0));
    wait_for("preedit 그", || (*w.text.preedit.lock().unwrap() == "그").then_some(()));

    // Space commits it.
    tap(&compositor, (0.5, (TOP + 54.0 * 3.0 + 27.0) / 1520.0));
    wait_for("한그 committed", || (*w.text.committed.lock().unwrap() == "한그 ").then_some(()));
    assert_eq!(*w.text.preedit.lock().unwrap(), "");
}

#[test]
fn right_edge_swipe_calls_the_keyboard_and_taps_stay_with_the_app() {
    let compositor = Compositor::start_rotated("952x1520", 0);
    let w = TestWindow::open(&compositor.wayland, "test.plain", 0xff202020);
    wait_for("first buffer", || (w.drawn_width.load(Ordering::Relaxed) > 0).then_some(()));
    compositor.wait_still();
    assert!(!compositor.state().osk);

    // A tap on the keyboard's part of the right edge is still the app's.
    tap(&compositor, (0.998, 0.8));
    wait_for("tap reaches the app", || (w.touch.ups.load(Ordering::Relaxed) == 1).then_some(()));
    assert!(!compositor.state().osk);

    let swipe: Vec<_> = (0..8).map(|i| (i * 16_000, 0.998 - i as f64 * 0.02, 0.8)).collect();
    compositor.replay_finger(&swipe);
    assert!(compositor.state().osk, "an inward swipe calls the keyboard up regardless of focus");
    compositor.wait_still();
    compositor.replay_finger(&swipe);
    assert!(!compositor.state().osk, "and the same swipe puts it away");
}

/// Center of a key on the extended layer, by row and position in key units.
fn ext(row: usize, units: f64) -> (f64, f64) {
    (95.2 * units / 952.0, (TOP + 54.0 * row as f64 + 27.0) / 1520.0)
}

fn swipe(compositor: &Compositor, from: (f64, f64), dy: f64) {
    let points: Vec<_> = (0..8).map(|i| (i * 16_000, from.0, from.1 + dy * i as f64 / 7.0)).collect();
    compositor.replay_finger(&points);
}

#[test]
fn extended_layer_sends_keys_with_latched_modifiers() {
    const CTRL: u32 = 29;
    const C: u32 = 46;
    const LEFT: u32 = 105;
    let compositor = Compositor::start_rotated("952x1520", 0);
    let w = TestWindow::open_typing(&compositor.wayland, "test.typing", 0xff202020);
    wait_for("keyboard up", || compositor.state().osk.then_some(()));
    compositor.wait_still();
    let keys = || w.text.keys.lock().unwrap().clone();

    // Swiping up opens the extended layer; ← goes down with the finger and up with it.
    swipe(&compositor, (0.5, (TOP + 100.0) / 1520.0), -0.1);
    compositor.replay_finger(&[(0, ext(2, 7.5).0, ext(2, 7.5).1), (300_000, ext(2, 7.5).0, ext(2, 7.5).1)]);
    wait_for("← tapped", || (keys() == [(LEFT, true), (LEFT, false)]).then_some(()));

    // Ctrl latches; swiping down returns to 한글, where ㅊ sits on c.
    tap(&compositor, ext(2, 0.75));
    swipe(&compositor, (0.5, (TOP + 60.0) / 1520.0), 0.1);
    assert!(compositor.state().osk, "the first swipe down leaves the extended layer, not the keyboard");
    tap(&compositor, letter('c'));
    wait_for("Ctrl+C", || (keys().len() == 6).then_some(()));
    assert_eq!(keys()[2..], [(CTRL, true), (C, true), (C, false), (CTRL, false)]);
    assert_eq!(*w.text.committed.lock().unwrap(), "");

    // The latch is used up: the next ㅊ is Hangul again.
    tap(&compositor, letter('c'));
    wait_for("preedit ㅊ", || (*w.text.preedit.lock().unwrap() == "ㅊ").then_some(()));
}

#[test]
fn a_character_is_the_key_under_the_lift() {
    let compositor = Compositor::start_rotated("952x1520", 0);
    let w = TestWindow::open_typing(&compositor.wayland, "test.typing", 0xff202020);
    wait_for("keyboard up", || compositor.state().osk.then_some(()));
    compositor.wait_still();

    let (from, to) = (letter('g'), letter('h'));
    compositor.replay_finger(&[(0, from.0, from.1), (50_000, to.0, to.1)]);
    wait_for("preedit ㅗ", || (*w.text.preedit.lock().unwrap() == "ㅗ").then_some(()));
}
