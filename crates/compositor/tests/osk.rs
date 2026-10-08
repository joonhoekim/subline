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
