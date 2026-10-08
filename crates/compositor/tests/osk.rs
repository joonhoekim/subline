mod common;

use std::sync::atomic::Ordering;

use common::{
    Compositor,
    client::TestWindow,
    keys::{at, cell, letter},
    wait_for,
};

const BACKSPACE: (usize, f64) = (0, 14.0);
const SPACE: (usize, f64) = (4, 7.75);
const CTRL: (usize, f64) = (4, 0.625);
const SHIFT: (usize, f64) = (3, 1.0);
const LEFT_ARROW: (usize, f64) = (4, 12.5);
const SYMBOLS: (usize, f64) = (2, 0.875);

const KEY: [u8; 3] = [56, 59, 66];
const KEY_PRESSED: [u8; 3] = [88, 92, 103];
const PREVIEW: [u8; 3] = [100, 105, 117];

fn near(a: [u8; 3], b: [u8; 3]) -> bool {
    a.iter().zip(b).all(|(&a, b)| a.abs_diff(b) <= 2)
}

fn typing_compositor() -> (Compositor, TestWindow) {
    let compositor = Compositor::start_rotated("952x1520", 0);
    let w = TestWindow::open_typing(&compositor.wayland, "test.typing", 0xff202020);
    wait_for("keyboard up", || compositor.state().osk.then_some(()));
    compositor.wait_still();
    (compositor, w)
}

#[test]
fn typing_hangul_on_the_osk() {
    let compositor = Compositor::start_rotated("952x1520", 0);
    let w = TestWindow::open_typing(&compositor.wayland, "test.typing", 0xff202020);
    wait_for("text input entered", || w.text.entered.load(Ordering::Relaxed).then_some(()));
    wait_for("keyboard up", || compositor.state().osk.then_some(()));
    compositor.wait_still();

    for c in "gksrmf".chars() {
        compositor.tap(letter(c));
    }
    wait_for("한 committed", || (*w.text.committed.lock().unwrap() == "한").then_some(()));
    // 한 is committed two keys before the last one lands in the preedit.
    wait_for("preedit 글", || (*w.text.preedit.lock().unwrap() == "글").then_some(()));

    // Backspace edits the composing syllable before anything else.
    compositor.tap(at(BACKSPACE.0, BACKSPACE.1));
    wait_for("preedit 그", || (*w.text.preedit.lock().unwrap() == "그").then_some(()));

    compositor.tap(at(SPACE.0, SPACE.1));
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
    compositor.tap((0.998, 0.8));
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

    let left = at(LEFT_ARROW.0, LEFT_ARROW.1);
    compositor.replay_finger(&[(0, left.0, left.1), (300_000, left.0, left.1)]);
    wait_for("← tapped", || (keys() == [(LEFT, true), (LEFT, false)]).then_some(()));

    // Ctrl latches; ㅊ sits on c.
    compositor.tap(at(CTRL.0, CTRL.1));
    compositor.tap(letter('c'));
    wait_for("Ctrl+C", || (keys().len() == 6).then_some(()));
    assert_eq!(keys()[2..], [(CTRL_KEY, true), (C, true), (C, false), (CTRL_KEY, false)]);
    assert_eq!(*w.text.committed.lock().unwrap(), "");

    // The latch is used up: the next ㅊ is Hangul again.
    compositor.tap(letter('c'));
    wait_for("preedit ㅊ", || (*w.text.preedit.lock().unwrap() == "ㅊ").then_some(()));

    // The number row types digits; holding 123 turns q and w into · and … for as long as it is down.
    compositor.tap(at(0, 3.5));
    chord(&compositor, at(SYMBOLS.0, SYMBOLS.1), &[letter('q'), letter('w')]);
    compositor.tap(letter('q'));
    wait_for("ㅊ3·… then ㅂ", || (*w.text.committed.lock().unwrap() == "ㅊ3·…").then_some(()));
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
    compositor.tap(letter('r'));
    wait_for("ㄱ, not ㄲ", || (*w.text.preedit.lock().unwrap() == "ㄱ").then_some(()));

    // Tapped, Shift lasts one key.
    compositor.tap(at(SHIFT.0, SHIFT.1));
    compositor.tap(letter('r'));
    compositor.tap(letter('r'));
    let text = || format!("{}{}", w.text.committed.lock().unwrap(), w.text.preedit.lock().unwrap());
    wait_for("ㄱㄲㄱ", || (text() == "ㄱㄲㄱ").then_some(()));

    // Tapped twice, it locks; a third tap lets go.
    compositor.tap(at(SHIFT.0, SHIFT.1));
    compositor.tap(at(SHIFT.0, SHIFT.1));
    compositor.tap(letter('r'));
    compositor.tap(letter('r'));
    compositor.tap(at(SHIFT.0, SHIFT.1));
    compositor.tap(letter('r'));
    wait_for("ㄱㄲㄱㄲㄲㄱ", || (text() == "ㄱㄲㄱㄲㄲㄱ").then_some(()));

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

#[test]
fn a_pressed_key_lights_up_and_its_preview_follows_the_finger() {
    let (compositor, w) = typing_compositor();
    // Previews are off unless asked for.
    std::fs::create_dir_all(compositor.dir().join("subline")).unwrap();
    std::fs::write(compositor.dir().join("subline/config.toml"), "[keyboard]\npreview = true\n").unwrap();
    std::thread::sleep(std::time::Duration::from_millis(1500));
    let (g, h) = (letter('g'), letter('h'));
    // g's cell starts 5.75 units into the second letter row, h's a unit further; a preview stands
    // above its key, a little wider.
    let (g_cell, h_cell) = (cell(2, 5.75), cell(2, 6.75));
    let body = |c: (f64, f64)| ((c.0 + 12.0) as usize, (c.1 + 8.0) as usize);
    let preview = |c: (f64, f64)| ((c.0 - 1.0) as usize, (c.1 - 60.0) as usize);

    // Checked as soon as the finger is on h, before a long press could take it.
    compositor.replay_events(&[(0, 0, "down", g), (100_000, 0, "motion", h)]);
    let shot = compositor.screenshot();
    assert!(near(shot.pixel(body(g_cell)), KEY), "g is let go");
    assert!(!near(shot.pixel(preview(g_cell)), PREVIEW), "and has no preview");
    assert!(near(shot.pixel(body(h_cell)), KEY_PRESSED), "h looks pressed");
    assert!(near(shot.pixel(preview(h_cell)), PREVIEW), "h's preview is up");

    compositor.replay_events(&[(250_000, 0, "up", h)]);
    wait_for("preedit ㅗ", || (*w.text.preedit.lock().unwrap() == "ㅗ").then_some(()));
    compositor.wait_still();
    let shot = compositor.screenshot();
    assert!(near(shot.pixel(body(h_cell)), KEY), "h fades back");
    assert!(!near(shot.pixel(preview(h_cell)), PREVIEW), "and so does its preview");
}

#[test]
fn a_long_press_offers_the_shifted_key_and_the_symbol() {
    let (compositor, w) = typing_compositor();
    let text = || format!("{}{}", w.text.committed.lock().unwrap(), w.text.preedit.lock().unwrap());
    let (r, t) = (letter('r'), letter('t'));
    let hold = |events: &[(u64, u32, &str, (f64, f64))]| {
        compositor.replay_events(&events[..1]);
        std::thread::sleep(std::time::Duration::from_millis(700));
        compositor.replay_events(&events[1..]);
    };

    // ㄱ held offers ㄲ, then ₩; let go where it landed, the first.
    hold(&[(0, 0, "down", r), (700_000, 0, "up", r)]);
    wait_for("ㄲ", || (text() == "ㄲ").then_some(()));
    // Slid one cell along, the second.
    hold(&[(0, 0, "down", r), (700_000, 0, "motion", t), (750_000, 0, "up", t)]);
    wait_for("ㄲ₩", || (text() == "ㄲ₩").then_some(()));
    // A quick tap is the key itself.
    compositor.tap(r);
    wait_for("ㄲ₩ㄱ", || (text() == "ㄲ₩ㄱ").then_some(()));
}

#[test]
fn backspace_held_takes_the_syllable_apart_and_keeps_deleting() {
    const BACKSPACE_KEY: u32 = 14;
    let (compositor, w) = typing_compositor();
    for c in "gks".chars() {
        compositor.tap(letter(c));
    }
    wait_for("preedit 한", || (*w.text.preedit.lock().unwrap() == "한").then_some(()));

    let bs = at(BACKSPACE.0, BACKSPACE.1);
    compositor.replay_events(&[(0, 0, "down", bs)]);
    wait_for("preedit 하", || (*w.text.preedit.lock().unwrap() == "하").then_some(()));
    // After the repeat delay: ㅎ, nothing, then ⌫ to the app.
    wait_for("⌫ sent", || w.text.keys.lock().unwrap().contains(&(BACKSPACE_KEY, false)).then_some(()));
    compositor.replay_events(&[(2_000_000, 0, "up", bs)]);
    assert_eq!(*w.text.preedit.lock().unwrap(), "");
    assert_eq!(*w.text.committed.lock().unwrap(), "");
}
