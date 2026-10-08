mod common;

use std::sync::atomic::Ordering;

use common::{Compositor, client::TestWindow, wait_for};

/// Top of the keys on a 952x1520 portrait output: 5 rows of 50 px above the bottom-edge zone
/// (3.5 mm = 28.07 px, rounded up, plus 6 px).
const TOP: f64 = 1520.0 - 35.0 - 250.0;

/// A point on the keyboard by row and position in key units; every row is fifteen units.
fn at(row: usize, units: f64) -> (f64, f64) {
    (units * 952.0 / 15.0 / 952.0, (TOP + 50.0 * row as f64 + 25.0) / 1520.0)
}

/// Letter rows start after Tab (1.5 units), 123 (1.75) and Shift (2).
fn letter(c: char) -> (f64, f64) {
    for (row, (keys, offset)) in [("qwertyuiop", 1.5), ("asdfghjkl", 1.75), ("zxcvbnm", 2.0)].iter().enumerate() {
        if let Some(i) = keys.find(c) {
            return at(row + 1, offset + i as f64 + 0.5);
        }
    }
    panic!("no key {c}");
}

const BACKSPACE: (usize, f64) = (0, 14.0);
const SPACE: (usize, f64) = (4, 7.75);
const CTRL: (usize, f64) = (4, 0.625);
const SHIFT: (usize, f64) = (3, 1.0);
const LEFT_ARROW: (usize, f64) = (4, 12.5);
const SYMBOLS: (usize, f64) = (2, 0.875);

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
    // 한 is committed two keys before the last one lands in the preedit.
    wait_for("preedit 글", || (*w.text.preedit.lock().unwrap() == "글").then_some(()));

    // Backspace edits the composing syllable before anything else.
    tap(&compositor, at(BACKSPACE.0, BACKSPACE.1));
    wait_for("preedit 그", || (*w.text.preedit.lock().unwrap() == "그").then_some(()));

    // Space commits it.
    tap(&compositor, at(SPACE.0, SPACE.1));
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

/// Two fingers: `hold` stays down while `taps` are tapped one after another.
fn chord(compositor: &Compositor, hold: (f64, f64), taps: &[(f64, f64)]) {
    let mut events = vec![(0u64, 0u32, "down", hold)];
    for (i, &p) in taps.iter().enumerate() {
        let t = 200_000 * (i as u64 + 1);
        events.push((t, 1, "down", p));
        events.push((t + 60_000, 1, "up", p));
    }
    let end = 200_000 * (taps.len() as u64 + 1);
    events.push((end, 0, "up", hold));
    compositor.replay_events(&events);
}

#[test]
fn modifiers_arrows_and_numbers_are_on_the_keyboard() {
    const CTRL_KEY: u32 = 29;
    const C: u32 = 46;
    const LEFT: u32 = 105;
    let compositor = Compositor::start_rotated("952x1520", 0);
    let w = TestWindow::open_typing(&compositor.wayland, "test.typing", 0xff202020);
    wait_for("keyboard up", || compositor.state().osk.then_some(()));
    compositor.wait_still();
    let keys = || w.text.keys.lock().unwrap().clone();

    // ← goes down with the finger and up with it.
    let left = at(LEFT_ARROW.0, LEFT_ARROW.1);
    compositor.replay_finger(&[(0, left.0, left.1), (300_000, left.0, left.1)]);
    wait_for("← tapped", || (keys() == [(LEFT, true), (LEFT, false)]).then_some(()));

    // Ctrl latches; ㅊ sits on c.
    tap(&compositor, at(CTRL.0, CTRL.1));
    tap(&compositor, letter('c'));
    wait_for("Ctrl+C", || (keys().len() == 6).then_some(()));
    assert_eq!(keys()[2..], [(CTRL_KEY, true), (C, true), (C, false), (CTRL_KEY, false)]);
    assert_eq!(*w.text.committed.lock().unwrap(), "");

    // The latch is used up: the next ㅊ is Hangul again.
    tap(&compositor, letter('c'));
    wait_for("preedit ㅊ", || (*w.text.preedit.lock().unwrap() == "ㅊ").then_some(()));

    // The number row types digits; holding 123 turns q and w into 1 and 2 for as long as it is down.
    tap(&compositor, at(0, 3.5));
    chord(&compositor, at(SYMBOLS.0, SYMBOLS.1), &[letter('q'), letter('w')]);
    tap(&compositor, letter('q'));
    wait_for("ㅊ312 then ㅂ", || (*w.text.committed.lock().unwrap() == "ㅊ312").then_some(()));
    assert_eq!(*w.text.preedit.lock().unwrap(), "ㅂ");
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

#[test]
fn held_shift_selects_with_arrows_and_a_swipe_right_puts_the_keyboard_away() {
    const SHIFT_KEY: u32 = 42;
    const LEFT: u32 = 105;
    let compositor = Compositor::start_rotated("952x1520", 0);
    let w = TestWindow::open_typing(&compositor.wayland, "test.typing", 0xff202020);
    wait_for("keyboard up", || compositor.state().osk.then_some(()));
    compositor.wait_still();
    let keys = || w.text.keys.lock().unwrap().clone();

    // Shift held by one thumb lasts for every arrow the other taps, then lets go.
    let left = at(LEFT_ARROW.0, LEFT_ARROW.1);
    chord(&compositor, at(SHIFT.0, SHIFT.1), &[left, left]);
    let shifted_left = [(SHIFT_KEY, true), (LEFT, true), (LEFT, false), (SHIFT_KEY, false)];
    wait_for("Shift+← twice", || (keys().len() == 8).then_some(()));
    assert_eq!(keys()[..4], shifted_left);
    assert_eq!(keys()[4..], shifted_left);
    tap(&compositor, letter('r'));
    wait_for("ㄱ, not ㄲ", || (*w.text.preedit.lock().unwrap() == "ㄱ").then_some(()));

    // Tapped, Shift lasts one key.
    tap(&compositor, at(SHIFT.0, SHIFT.1));
    tap(&compositor, letter('r'));
    tap(&compositor, letter('r'));
    wait_for("ㄱㄲㄱ", || (format!("{}{}", w.text.committed.lock().unwrap(), w.text.preedit.lock().unwrap()) == "ㄱㄲㄱ").then_some(()));

    let from = at(2, 5.0);
    let swipe: Vec<_> = (0..8).map(|i| (i * 16_000, from.0 + 0.05 * i as f64, from.1)).collect();
    compositor.replay_finger(&swipe);
    assert!(!compositor.state().osk, "a swipe right pushes the keyboard back in");
}

#[test]
fn landscape_right_edge_calls_recorded_on_the_device() {
    // Five calls recorded raw (2026-10-08); the nested session missed most of them because
    // GNOME holds touches at that edge, so they are checked here without it.
    let compositor = Compositor::start_rotated("1520x952", 90);
    compositor.replay("edge-right-landscape.jsonl");
    assert!(compositor.state().osk, "five toggles leave the keyboard up");
}
