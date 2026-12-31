mod common;

use std::sync::atomic::Ordering;

use common::{
    Compositor,
    client::{Ask, ContentHint, ContentPurpose, Moment, TestWindow},
    keys::{self, at, cell, letter},
    shell::{Anchor, KeyboardInteractivity, Layer, LayerSpec, TestLayer},
    wait_for,
};
use subline_ipc::{Action, Event, FeedbackKind, Request, Response, Socket, View};
use subline_osk_layout::code;

const BACKSPACE: (usize, f64) = (0, 14.0);
const SPACE: (usize, f64) = (4, 7.75);
const CTRL: (usize, f64) = (4, 0.625);
const SHIFT: (usize, f64) = (3, 1.0);
const LEFT_ARROW: (usize, f64) = (4, 12.5);
const SYMBOLS: (usize, f64) = (2, 0.875);

const KEY: [u8; 3] = [56, 59, 66];
const KEY_PRESSED: [u8; 3] = [88, 92, 103];
const PREVIEW: [u8; 3] = [100, 105, 117];

fn typing_compositor() -> (Compositor, TestWindow) {
    let compositor = Compositor::korean("952x1520").start();
    let w = TestWindow::open_typing(&compositor.wayland, "test.typing", 0xff202020);
    wait_for("keyboard up", || compositor.state().osk.then_some(()));
    compositor.wait_still();
    (compositor, w)
}

#[test]
fn typing_hangul_on_the_osk() {
    let compositor = Compositor::korean("952x1520").start();
    let w = TestWindow::open_typing(&compositor.wayland, "test.typing", 0xff202020);
    wait_for("text input entered", || {
        w.text.entered.load(Ordering::Relaxed).then_some(())
    });
    wait_for("keyboard up", || compositor.state().osk.then_some(()));
    compositor.wait_still();

    for c in "gksrmf".chars() {
        compositor.tap(letter(c));
    }
    wait_for("한 committed", || {
        (*w.text.committed.lock().unwrap() == "한").then_some(())
    });
    // 한 is committed two keys before the last one lands in the preedit.
    wait_for("preedit 글", || {
        (*w.text.preedit.lock().unwrap() == "글").then_some(())
    });

    // Backspace edits the composing syllable before anything else.
    compositor.tap(at(BACKSPACE.0, BACKSPACE.1));
    wait_for("preedit 그", || {
        (*w.text.preedit.lock().unwrap() == "그").then_some(())
    });

    compositor.tap(at(SPACE.0, SPACE.1));
    wait_for("한그 committed", || {
        (*w.text.committed.lock().unwrap() == "한그 ").then_some(())
    });
    assert_eq!(*w.text.preedit.lock().unwrap(), "");
}

#[test]
fn right_edge_swipe_calls_the_keyboard_and_taps_stay_with_the_app() {
    let compositor = Compositor::korean("952x1520").start();
    let w = TestWindow::open(&compositor.wayland, "test.plain", 0xff202020);
    wait_for("first buffer", || {
        (w.drawn_width.load(Ordering::Relaxed) > 0).then_some(())
    });
    compositor.wait_still();
    assert!(!compositor.state().osk);

    // A tap on the keyboard's part of the right edge is still the app's.
    compositor.tap((0.998, 0.8));
    wait_for("tap reaches the app", || {
        (w.touch.ups.load(Ordering::Relaxed) == 1).then_some(())
    });
    assert!(!compositor.state().osk);

    let swipe: Vec<_> = (0..8)
        .map(|i| (i * 16_000, 0.998 - i as f64 * 0.02, 0.8))
        .collect();
    compositor.replay_finger(&swipe);
    assert!(
        compositor.state().osk,
        "an inward swipe calls the keyboard up regardless of focus"
    );
    compositor.wait_still();
    compositor.replay_finger(&swipe);
    assert!(!compositor.state().osk, "and the same swipe puts it away");
}

/// One finger from `from` through `xs` along x at y 0.8, a frame each, then held there; not lifted.
fn right_pull(from: f64, xs: &[f64]) -> Vec<(u64, u32, &'static str, (f64, f64))> {
    let mut events = vec![(0, 0, "down", (from, 0.8))];
    let held = xs.last().copied().unwrap_or(from);
    for (i, &x) in xs.iter().chain([held; 10].iter()).enumerate() {
        events.push((16_000 * (i as u64 + 1), 0, "motion", (x, 0.8)));
    }
    events
}

#[test]
fn the_right_edge_pulls_the_keyboard_in_with_the_finger_and_a_flick_carries_it() {
    let compositor = Compositor::korean("952x1520").start();
    let w = TestWindow::open(&compositor.wayland, "test.plain", 0xff202020);
    wait_for("first buffer", || {
        (w.drawn_width.load(Ordering::Relaxed) > 0).then_some(())
    });
    compositor.wait_still();

    // Pulled slowly 6% of the way in (7.1 mm) and held: in that far, not yet called.
    let xs: Vec<f64> = (1..=3).map(|i| 0.998 - 0.02 * i as f64).collect();
    let pull = right_pull(0.998, &xs);
    compositor.replay_events(&pull);
    let state = compositor.state();
    assert!(
        (40..80).contains(&state.osk_reveal),
        "in with the finger: {}",
        state.osk_reveal
    );
    assert!(!state.osk);

    // Let go of short of gesture.keyboard_mm (10 mm) without speed: back out.
    compositor.replay_events(&[(pull.last().unwrap().0 + 8_000, 0, "up", (0.0, 0.0))]);
    compositor.wait_still();
    assert_eq!(
        (compositor.state().osk, compositor.state().osk_reveal),
        (false, 0),
        "a slow pull short of half goes back"
    );

    // As far, quickly, it carries on in.
    let flick: Vec<_> = (0..4)
        .map(|i| (i * 16_000, 0.998 - i as f64 * 0.02, 0.8))
        .collect();
    compositor.replay_finger(&flick);
    compositor.wait_still();
    assert_eq!(
        (compositor.state().osk, compositor.state().osk_reveal),
        (true, 1000),
        "a flick calls it"
    );
}

#[test]
fn a_swipe_down_on_the_keys_moves_the_keyboard_and_back_up_keeps_it() {
    let (compositor, w) = typing_compositor();
    let from = letter('g');
    let ys: Vec<f64> = (1..=8)
        .map(|i| from.1 + 0.01 * i as f64)
        .chain((0..8).rev().map(|i| from.1 + 0.01 * i as f64))
        .collect();
    let mut events = vec![(0, 0, "down", from)];
    let mut t = 0;
    for (i, &y) in ys.iter().enumerate() {
        t = 16_000 * (i as u64 + 1);
        events.push((t, 0, "motion", (from.0, y)));
        if i == 7 {
            compositor.replay_events(&events);
            events.clear();
            let reveal = compositor.state().osk_reveal;
            assert!(
                (100..950).contains(&reveal),
                "down with the finger: {reveal}"
            );
        }
    }
    for _ in 0..10 {
        t += 16_000;
        events.push((t, 0, "motion", from));
    }
    events.push((t + 8_000, 0, "up", from));
    compositor.replay_events(&events);
    compositor.wait_still();
    assert_eq!(
        (compositor.state().osk, compositor.state().osk_reveal),
        (true, 1000),
        "brought back, it stays"
    );
    assert_eq!(*w.text.preedit.lock().unwrap(), "", "a swipe types nothing");
    assert_eq!(*w.text.committed.lock().unwrap(), "");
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
    let compositor = Compositor::korean("952x1520").start();
    let w = TestWindow::open_typing(&compositor.wayland, "test.typing", 0xff202020);
    wait_for("keyboard up", || compositor.state().osk.then_some(()));
    compositor.wait_still();
    let keys = || w.text.keys.lock().unwrap().clone();

    let left = at(LEFT_ARROW.0, LEFT_ARROW.1);
    compositor.replay_finger(&[(0, left.0, left.1), (300_000, left.0, left.1)]);
    wait_for("← tapped", || {
        (keys() == [(LEFT, true), (LEFT, false)]).then_some(())
    });

    // Ctrl latches; ㅊ sits on c.
    compositor.tap(at(CTRL.0, CTRL.1));
    compositor.tap(letter('c'));
    wait_for("Ctrl+C", || (keys().len() == 6).then_some(()));
    assert_eq!(
        keys()[2..],
        [(CTRL_KEY, true), (C, true), (C, false), (CTRL_KEY, false)]
    );
    assert_eq!(*w.text.committed.lock().unwrap(), "");

    // The latch is used up: the next ㅊ is Hangul again.
    compositor.tap(letter('c'));
    wait_for("preedit ㅊ", || {
        (*w.text.preedit.lock().unwrap() == "ㅊ").then_some(())
    });

    // The number row types digits; holding 123 turns q and w into · and … for as long as it is down.
    compositor.tap(at(0, 3.5));
    chord(
        &compositor,
        at(SYMBOLS.0, SYMBOLS.1),
        &[letter('q'), letter('w')],
    );
    compositor.tap(letter('q'));
    wait_for("ㅊ3·… then ㅂ", || {
        (*w.text.committed.lock().unwrap() == "ㅊ3·…" && *w.text.preedit.lock().unwrap() == "ㅂ")
            .then_some(())
    });
}

#[test]
fn only_a_quick_space_types_a_space() {
    let (compositor, w) = typing_compositor();
    let space = at(SPACE.0, SPACE.1);
    hold_space(&compositor, space);
    compositor.replay_events(&[(700_000, 0, "up", space)]);
    assert_cursor_input(&w, &[], "");
    compositor.tap(space);
    assert_cursor_input(&w, &[], " ");
}

fn hold_space(compositor: &Compositor, space: (f64, f64)) {
    compositor.replay_events(&[(0, 0, "down", space)]);
    compositor.wait_held();
}

fn assert_cursor_input(w: &TestWindow, keys: &[(u32, bool)], text: &str) {
    w.caught_up();
    assert_eq!(*w.text.keys.lock().unwrap(), keys);
    assert_eq!(*w.text.committed.lock().unwrap(), text);
    assert_eq!(*w.text.preedit.lock().unwrap(), "");
}

fn wide_keyboard() -> (Compositor, TestWindow) {
    let compositor = Compositor::korean("1520x952")
        .config("version = 1\n[keyboard]\nstyle_landscape = \"wide\"\n")
        .start();
    let w = TestWindow::open_typing(&compositor.wayland, "test.typing", 0xff202020);
    wait_for("keyboard up", || compositor.state().osk.then_some(()));
    compositor.wait_still();
    (compositor, w)
}

// The left home row is widest: 123 and six letters. Negative positions count from the right.
fn wide_at(row: usize, units: f64) -> (f64, f64) {
    let x = units * 0.36 / (1.75 + 6.0 * 1.2);
    let y = 952.0 - 35.0 - 250.0 + 50.0 * (row as f64 + 0.5);
    (if x < 0.0 { 1.0 + x } else { x }, y / 952.0)
}

#[test]
fn the_portrait_board_can_widen_the_right_keys_independently() {
    let (compositor, w) = typing_compositor();
    compositor.configure("[keyboard]\nstyle_portrait = \"wide\"\nstyle_landscape = \"full\"\n");
    compositor.wait_still();
    check_wide_letters(&compositor, &w, |row, x| at(row, x.rem_euclid(15.0)));
    chord(&compositor, at(2, 0.875), &[at(1, 12.0), at(3, 12.5)]);
    typed(&w, "쇼호퓨9ㅛㅕㅑㅐㅔㅗㅓㅏㅣㅠㅜㅡ./ㅖ>?tpglv./[/");
    compositor.configure("[keyboard]\nstyle_portrait = \"full\"\nstyle_landscape = \"wide\"\n");
    compositor.wait_still();
    compositor.tap(at(1, 12.0));
    typed(&w, "쇼호퓨9ㅛㅕㅑㅐㅔㅗㅓㅏㅣㅠㅜㅡ./ㅖ>?tpglv./[/[");
}

#[test]
fn both_thumbs_get_wide_letters_on_the_split_board() {
    let (compositor, w) = wide_keyboard();
    check_wide_letters(&compositor, &w, wide_at);
}

fn check_wide_letters(
    compositor: &Compositor,
    w: &TestWindow,
    wide_at: impl Fn(usize, f64) -> (f64, f64),
) {
    for (row, vowel) in [(1, 8.1), (2, 8.35), (3, 7.6)] {
        compositor.tap(wide_at(row, vowel - 1.2));
        compositor.tap(wide_at(row, vowel));
    }
    compositor.tap(wide_at(0, -5.5));
    // Tap just inside each letter's right edge, counting back from the fixed keys.
    for (row, trailing, count) in [(1, 1.5, 5), (2, 2.45, 4), (3, 2.0, 5)] {
        for i in (0..count).rev() {
            compositor.tap(wide_at(row, -trailing - 1.2 * f64::from(i) - 0.2));
        }
    }
    typed(w, "쇼호퓨9ㅛㅕㅑㅐㅔㅗㅓㅏㅣㅠㅜㅡ./");
    chord(
        compositor,
        wide_at(3, 1.0),
        &[wide_at(1, -2.0), wide_at(3, -3.8), wide_at(3, -2.6)],
    );
    typed(w, "쇼호퓨9ㅛㅕㅑㅐㅔㅗㅓㅏㅣㅠㅜㅡ./ㅖ>?");
    chord(
        compositor,
        wide_at(4, -3.5),
        &[
            wide_at(1, 6.9),
            wide_at(1, -2.0),
            wide_at(2, 7.25),
            wide_at(2, -2.8),
            wide_at(3, 6.375),
            wide_at(3, -3.5),
            wide_at(3, -2.6),
        ],
    );
    typed(w, "쇼호퓨9ㅛㅕㅑㅐㅔㅗㅓㅏㅣㅠㅜㅡ./ㅖ>?tpglv./");
}

#[test]
fn fn_and_123_latch_lock_and_release_on_both_wide_boards() {
    for split in [false, true] {
        let (c, w) = if split {
            wide_keyboard()
        } else {
            let (c, w) = typing_compositor();
            c.configure("[keyboard]\nstyle_portrait = \"wide\"\n");
            c.wait_still();
            (c, w)
        };
        let pos = |row, x: f64| {
            if split {
                wide_at(row, x)
            } else {
                at(row, x.rem_euclid(15.0))
            }
        };
        let q = pos(1, 2.1);
        let one = pos(0, 1.5);
        let mut expected = String::new();
        for (mode, ch) in [(pos(4, -3.5), 'q'), (pos(2, 0.875), '·')] {
            for key in [mode, q, q, one, mode, mode, q, q, mode, q, one] {
                c.tap(key);
            }
            expected.push_str(&format!("{ch}ㅂ1{ch}{ch}ㅂ1"));
            typed(&w, &expected);
        }
        // A key sent on landing, rather than on lift, also consumes the latch.
        for key in [pos(4, -3.5), one, one] {
            c.tap(key);
        }
        expected.push('1');
        typed(&w, &expected);
        assert_cursor_input(&w, &[(59, true), (59, false)], &expected);
    }
}

#[test]
fn hold_only_releases_taps_and_keeps_modifiers_for_the_whole_chord() {
    let (c, w) = wide_keyboard();
    let function = wide_at(4, -3.5);
    let symbols = wide_at(2, 0.875);
    let shift = wide_at(3, 1.0);
    let ctrl = wide_at(4, 0.625);
    let q = wide_at(1, 2.1);
    let slash = wide_at(3, -2.6);
    c.tap(function);
    c.tap(function);
    c.configure("[keyboard]\nstyle_landscape = \"wide\"\nhold_modifiers = true\n");
    c.wait_still();
    for mode in [function, symbols, shift, ctrl] {
        c.tap(mode);
        c.tap(mode);
    }
    c.tap(q);
    c.tap(wide_at(0, 1.5));
    typed(&w, "ㅂ1");
    chord(&c, function, &[q, q]);
    chord(&c, symbols, &[q, q]);
    chord(&c, shift, &[slash, slash]);
    chord(&c, ctrl, &[q, q]);
    c.tap(slash);
    typed(&w, "ㅂ1qq··??/");
    let ctrl_q = [
        (subline_osk_layout::Modifier::Ctrl.evdev(), true),
        (16, true),
        (16, false),
        (subline_osk_layout::Modifier::Ctrl.evdev(), false),
    ];
    assert_cursor_input(&w, &ctrl_q.repeat(2), "ㅂ1qq··??/");
}

#[test]
fn the_wide_board_keeps_punctuation_on_symbols_and_under_the_period() {
    let (compositor, w) = wide_keyboard();
    let punctuation = [
        wide_at(1, -3.0),
        wide_at(1, -2.0),
        wide_at(2, -3.75),
        wide_at(2, -2.75),
        wide_at(3, -5.5),
        wide_at(3, -2.5),
    ];
    chord(&compositor, wide_at(2, 0.875), &punctuation);
    typed(&w, "[];',/");

    let dot = wide_at(3, -3.75);
    let hold_dot = |dx: f64| {
        let pick = (dot.0 + dx / 1520.0, dot.1);
        compositor.replay_events(&[(0, 0, "down", dot)]);
        compositor.wait_held();
        compositor.replay_events(&[(700_000, 0, "motion", pick), (750_000, 0, "up", pick)]);
    };
    for dx in [0.0, 80.0, 160.0] {
        hold_dot(dx);
    }
    typed(&w, "[];',/>,/");
    compositor.configure("[keyboard]\nstyle_landscape = \"wide\"\nlong_press = false\n");
    compositor.wait_still();
    hold_dot(0.0);
    typed(&w, "[];',/>,/.");
}

#[test]
fn the_wide_period_selects_while_the_other_thumb_drags_space() {
    let (compositor, w) = wide_keyboard();
    let space = wide_at(4, 6.0);
    let right = (space.0 + 3.0 / 189.5, space.1);
    let dot = wide_at(3, -3.5);
    hold_space(&compositor, space);
    compositor.replay_events(&[
        (700_000, 1, "down", dot),
        (720_000, 0, "motion", right),
        (740_000, 1, "up", dot),
        (760_000, 0, "up", right),
    ]);
    compositor.tap(dot);
    assert_cursor_input(
        &w,
        &[
            (code::LEFTSHIFT, true),
            (code::RIGHT, true),
            (code::RIGHT, false),
            (code::LEFTSHIFT, false),
        ],
        ".",
    );
}

#[test]
fn held_space_counts_relative_motion_in_columns_and_lines() {
    let (compositor, w) = typing_compositor();
    let space = at(SPACE.0, SPACE.1);
    let offset = |x: f64, y: f64| (space.0 + x / 118.4, space.1 + y / 189.5);
    hold_space(&compositor, space);
    compositor.replay_events(&[(700_000, 0, "motion", offset(2.0, -3.0))]);
    assert_cursor_input(&w, &[], "");
    compositor.replay_events(&[
        (720_000, 0, "motion", offset(3.0, -3.0)),
        (740_000, 0, "motion", offset(3.0, -5.0)),
        (760_000, 0, "motion", offset(-3.0, -5.0)),
        (780_000, 0, "motion", offset(-3.0, 1.0)),
        (800_000, 0, "up", offset(-3.0, 1.0)),
    ]);
    assert_cursor_input(
        &w,
        &[
            (code::RIGHT, true),
            (code::RIGHT, false),
            (code::UP, true),
            (code::UP, false),
            (code::LEFT, true),
            (code::LEFT, false),
            (code::LEFT, true),
            (code::LEFT, false),
            (code::DOWN, true),
            (code::DOWN, false),
        ],
        "",
    );
}

#[test]
fn the_other_thumb_on_the_split_mobile_keyboard_selects_until_space_lifts() {
    let compositor = Compositor::korean("1520x952")
        .config("version = 1\n[keyboard]\nstyle_landscape = \"mobile\"\nlong_press = false\n")
        .start();
    let w = TestWindow::open_typing(&compositor.wayland, "test.typing", 0xff202020);
    wait_for("keyboard up", || compositor.state().osk.then_some(()));
    compositor.wait_still();
    let space = (0.28, 0.93);
    let right = |mm: f64| (space.0 + mm / 189.5, space.1);
    let backspace = (0.96, 0.865);
    hold_space(&compositor, space);
    compositor.replay_events(&[
        (700_000, 0, "motion", right(3.0)),
        (720_000, 1, "down", backspace),
        (740_000, 0, "motion", right(6.0)),
        (760_000, 1, "up", backspace),
        (780_000, 0, "motion", right(9.0)),
        (800_000, 0, "up", right(9.0)),
    ]);
    hold_space(&compositor, (0.78, space.1));
    let left = (0.762, space.1);
    compositor.replay_events(&[(700_000, 0, "motion", left), (720_000, 0, "up", left)]);
    assert_cursor_input(
        &w,
        &[
            (code::RIGHT, true),
            (code::RIGHT, false),
            (code::LEFTSHIFT, true),
            (code::RIGHT, true),
            (code::RIGHT, false),
            (code::LEFTSHIFT, false),
            (code::LEFTSHIFT, true),
            (code::RIGHT, true),
            (code::RIGHT, false),
            (code::LEFTSHIFT, false),
            (code::LEFT, true),
            (code::LEFT, false),
        ],
        "",
    );
}

#[test]
fn holding_at_the_bottom_repeats_down_only_for_that_drag() {
    let (compositor, w) = typing_compositor();
    let space = at(SPACE.0, SPACE.1);
    let bottom = (space.0, 0.999);
    hold_space(&compositor, space);
    compositor.replay_events(&[(700_000, 0, "motion", bottom)]);
    wait_for("down repeated at the bottom", || {
        let keys = w.text.keys.lock().unwrap();
        (keys.iter().filter(|&&k| k == (code::DOWN, false)).count() >= 3).then_some(())
    });
    compositor.replay_events(&[(800_000, 0, "up", bottom)]);
    w.caught_up();
    let keys = w.text.keys.lock().unwrap().clone();
    assert!(
        keys.chunks(2)
            .all(|chunk| chunk == [(code::DOWN, true), (code::DOWN, false)])
    );
    hold_space(&compositor, space);
    compositor.replay_events(&[(700_000, 0, "up", space)]);
    assert_cursor_input(&w, &keys, "");
}

#[test]
fn a_terminal_space_drag_moves_along_the_command_without_recalling_history() {
    let (compositor, w) = typing_compositor();
    w.ask_now(Ask::Field(
        Moment::Now,
        (ContentHint::None, ContentPurpose::Terminal),
    ));
    w.caught_up();
    let space = at(SPACE.0, SPACE.1);
    hold_space(&compositor, space);
    let above = (space.0 - 0.03, space.1 - 0.1);
    compositor.replay_events(&[(700_000, 0, "motion", above), (720_000, 0, "up", above)]);
    assert_cursor_input(&w, &[(code::LEFT, true), (code::LEFT, false)], "");
}

#[test]
fn a_space_drag_commits_the_syllable_before_the_first_arrow() {
    let (compositor, w) = typing_compositor();
    for c in "gks".chars() {
        compositor.tap(letter(c));
    }
    let space = at(SPACE.0, SPACE.1);
    hold_space(&compositor, space);
    w.caught_up();
    assert_eq!(*w.text.preedit.lock().unwrap(), "한");
    let left = (space.0 - 0.03, space.1);
    compositor.replay_events(&[(700_000, 0, "motion", left), (720_000, 0, "up", left)]);
    assert_cursor_input(&w, &[(code::LEFT, true), (code::LEFT, false)], "한");
}

#[test]
fn cancelling_a_space_drag_frees_both_fingers_for_typing() {
    let (compositor, w) = typing_compositor();
    let space = at(SPACE.0, SPACE.1);
    hold_space(&compositor, space);
    compositor.replay_events(&[
        (700_000, 1, "down", letter('r')),
        (720_000, 0, "cancel", space),
        (740_000, 1, "down", letter('r')),
        (760_000, 1, "up", letter('r')),
    ]);
    compositor.tap(space);
    assert_cursor_input(&w, &[], "ㄱ ");
}

#[test]
fn a_space_drag_does_not_follow_focus_to_another_window() {
    let (compositor, w) = typing_compositor();
    let space = at(SPACE.0, SPACE.1);
    hold_space(&compositor, space);
    let other = TestWindow::open_typing(&compositor.wayland, "test.other", 0xff202020);
    wait_for("other text input entered", || {
        other.text.entered.load(Ordering::Relaxed).then_some(())
    });
    other.caught_up();
    compositor.wait_still();
    let left = (space.0 - 0.03, space.1);
    compositor.replay_events(&[(700_000, 0, "motion", left), (720_000, 0, "up", left)]);
    compositor.tap(space);
    assert_cursor_input(&w, &[], "");
    assert_cursor_input(&other, &[], " ");
}

#[test]
fn hiding_the_keyboard_ends_a_space_drag_even_if_it_returns_before_lift() {
    let (compositor, w) = typing_compositor();
    let space = at(SPACE.0, SPACE.1);
    hold_space(&compositor, space);
    compositor.action(Action::ToggleKeyboard);
    compositor.wait_still();
    assert!(!compositor.state().osk);
    compositor.action(Action::ToggleKeyboard);
    compositor.wait_still();
    assert!(compositor.state().osk);
    let left = (space.0 - 0.03, space.1);
    compositor.replay_events(&[(700_000, 0, "motion", left), (720_000, 0, "up", left)]);
    compositor.tap(space);
    assert_cursor_input(&w, &[], " ");
}

#[test]
fn a_character_is_the_key_under_the_lift() {
    let compositor = Compositor::korean("952x1520").start();
    let w = TestWindow::open_typing(&compositor.wayland, "test.typing", 0xff202020);
    wait_for("keyboard up", || compositor.state().osk.then_some(()));
    compositor.wait_still();

    let (from, to) = (letter('g'), letter('h'));
    compositor.replay_finger(&[(0, from.0, from.1), (50_000, to.0, to.1)]);
    wait_for("preedit ㅗ", || {
        (*w.text.preedit.lock().unwrap() == "ㅗ").then_some(())
    });
}

#[test]
fn held_shift_selects_with_arrows_and_a_swipe_right_puts_the_keyboard_away() {
    const SHIFT_KEY: u32 = 42;
    const LEFT: u32 = 105;
    let compositor = Compositor::korean("952x1520").start();
    let w = TestWindow::open_typing(&compositor.wayland, "test.typing", 0xff202020);
    wait_for("keyboard up", || compositor.state().osk.then_some(()));
    compositor.wait_still();
    let keys = || w.text.keys.lock().unwrap().clone();

    // Shift held by one thumb lasts for every arrow the other taps, then lets go.
    let left = at(LEFT_ARROW.0, LEFT_ARROW.1);
    chord(&compositor, at(SHIFT.0, SHIFT.1), &[left, left]);
    let shifted_left = [
        (SHIFT_KEY, true),
        (LEFT, true),
        (LEFT, false),
        (SHIFT_KEY, false),
    ];
    wait_for("Shift+← twice", || (keys().len() == 8).then_some(()));
    assert_eq!(keys()[..4], shifted_left);
    assert_eq!(keys()[4..], shifted_left);
    compositor.tap(letter('r'));
    wait_for("ㄱ, not ㄲ", || {
        (*w.text.preedit.lock().unwrap() == "ㄱ").then_some(())
    });

    // Tapped, Shift lasts one key.
    compositor.tap(at(SHIFT.0, SHIFT.1));
    compositor.tap(letter('r'));
    compositor.tap(letter('r'));
    let text = || {
        format!(
            "{}{}",
            w.text.committed.lock().unwrap(),
            w.text.preedit.lock().unwrap()
        )
    };
    wait_for("ㄱㄲㄱ", || (text() == "ㄱㄲㄱ").then_some(()));

    // Tapped twice, it locks; a third tap lets go.
    compositor.tap(at(SHIFT.0, SHIFT.1));
    compositor.tap(at(SHIFT.0, SHIFT.1));
    compositor.tap(letter('r'));
    compositor.tap(letter('r'));
    compositor.tap(at(SHIFT.0, SHIFT.1));
    compositor.tap(letter('r'));
    wait_for("ㄱㄲㄱㄲㄲㄱ", || {
        (text() == "ㄱㄲㄱㄲㄲㄱ").then_some(())
    });

    let from = at(2, 5.0);
    let swipe: Vec<_> = (0..8)
        .map(|i| (i * 16_000, from.0 + 0.05 * i as f64, from.1))
        .collect();
    compositor.replay_finger(&swipe);
    assert!(
        !compositor.state().osk,
        "a swipe right pushes the keyboard back in"
    );
}

#[test]
fn landscape_right_edge_calls_recorded_on_the_device() {
    // Five calls recorded raw (2026-10-08); the nested session missed most of them because
    // GNOME holds touches at that edge, so they are checked here without it.
    let compositor = Compositor::korean("1520x952").rotation(90).start();
    compositor.replay("edge-right-landscape.jsonl");
    assert!(compositor.state().osk, "five toggles leave the keyboard up");
}

#[test]
fn a_pressed_key_lights_up_and_its_preview_follows_the_finger() {
    let (compositor, w) = typing_compositor();
    // Previews are off unless asked for.
    compositor.configure("[keyboard]\npreview = true\n");
    let (g, h) = (letter('g'), letter('h'));
    // g's cell starts 5.75 units into the second letter row, h's a unit further; a preview stands
    // above its key, a little wider.
    let (g_cell, h_cell) = (cell(2, 5.75), cell(2, 6.75));
    let body = |c: (f64, f64)| ((c.0 + 12.0) as usize, (c.1 + 8.0) as usize);
    let preview = |c: (f64, f64)| ((c.0 - 1.0) as usize, (c.1 - 60.0) as usize);

    // Checked as soon as the finger is on h, before a long press could take it.
    compositor.replay_events(&[(0, 0, "down", g), (100_000, 0, "motion", h)]);
    let shot = compositor.screenshot();
    assert!(
        common::near(shot.pixel(body(g_cell)), KEY, 2),
        "g is let go"
    );
    assert!(
        !common::near(shot.pixel(preview(g_cell)), PREVIEW, 2),
        "and has no preview"
    );
    assert!(
        common::near(shot.pixel(body(h_cell)), KEY_PRESSED, 2),
        "h looks pressed"
    );
    assert!(
        common::near(shot.pixel(preview(h_cell)), PREVIEW, 2),
        "h's preview is up"
    );

    compositor.replay_events(&[(250_000, 0, "up", h)]);
    wait_for("preedit ㅗ", || {
        (*w.text.preedit.lock().unwrap() == "ㅗ").then_some(())
    });
    compositor.wait_still();
    let shot = compositor.screenshot();
    assert!(
        common::near(shot.pixel(body(h_cell)), KEY, 2),
        "h fades back"
    );
    assert!(
        !common::near(shot.pixel(preview(h_cell)), PREVIEW, 2),
        "and so does its preview"
    );
}

#[test]
fn a_long_press_offers_the_shifted_key_and_the_symbol() {
    let (compositor, w) = typing_compositor();
    let text = || {
        format!(
            "{}{}",
            w.text.committed.lock().unwrap(),
            w.text.preedit.lock().unwrap()
        )
    };
    let (r, t) = (letter('r'), letter('t'));
    let hold = |events: &[(u64, u32, &str, (f64, f64))]| {
        compositor.replay_events(&events[..1]);
        compositor.wait_held();
        compositor.replay_events(&events[1..]);
    };

    // ㄱ held offers ㄲ, then ₩; let go where it landed, the first.
    hold(&[(0, 0, "down", r), (700_000, 0, "up", r)]);
    wait_for("ㄲ", || (text() == "ㄲ").then_some(()));
    // Slid one cell along, the second.
    hold(&[
        (0, 0, "down", r),
        (700_000, 0, "motion", t),
        (750_000, 0, "up", t),
    ]);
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
    wait_for("preedit 한", || {
        (*w.text.preedit.lock().unwrap() == "한").then_some(())
    });

    let bs = at(BACKSPACE.0, BACKSPACE.1);
    compositor.replay_events(&[(0, 0, "down", bs)]);
    wait_for("preedit 하", || {
        (*w.text.preedit.lock().unwrap() == "하").then_some(())
    });
    // After the repeat delay: ㅎ, nothing, then ⌫ to the app.
    wait_for("⌫ sent", || {
        w.text
            .keys
            .lock()
            .unwrap()
            .contains(&(BACKSPACE_KEY, false))
            .then_some(())
    });
    compositor.replay_events(&[(2_000_000, 0, "up", bs)]);
    assert_eq!(*w.text.preedit.lock().unwrap(), "");
    assert_eq!(*w.text.committed.lock().unwrap(), "");
}

fn write_config(compositor: &Compositor, text: &str) {
    compositor.configure(text);
}

fn config(compositor: &Compositor) -> String {
    std::fs::read_to_string(compositor.dir().join("subline/config.toml")).unwrap_or_default()
}

/// Home's search box on a 952x1520 output.
const SEARCH: (f64, f64) = (476.0 / 952.0, 176.0 / 1520.0);

#[test]
fn shown_manually_the_keyboard_comes_only_when_called() {
    let compositor = Compositor::korean("952x1520").start();
    compositor.tap(SEARCH);
    assert!(
        compositor.state().osk,
        "home's search brings the keyboard up by default"
    );
    compositor.tap((0.5, 0.5));
    compositor.wait_still();
    assert!(!compositor.state().osk);

    write_config(&compositor, "[keyboard]\nshow = \"manual\"\n");
    compositor.tap(SEARCH);
    compositor.wait_still();
    assert!(
        !compositor.state().osk,
        "the shell's own field follows the setting too"
    );
    compositor.tap((0.5, 0.5));

    let w = TestWindow::open_typing(&compositor.wayland, "test.typing", 0xff202020);
    wait_for("text input entered", || {
        w.text.entered.load(Ordering::Relaxed).then_some(())
    });
    compositor.wait_still();
    assert!(
        !compositor.state().osk,
        "an app's text input leaves it down"
    );

    let swipe: Vec<_> = (0..8)
        .map(|i| (i * 16_000, 0.998 - i as f64 * 0.02, 0.8))
        .collect();
    compositor.replay_finger(&swipe);
    assert!(compositor.state().osk, "the right edge still calls it");
}

fn control_center(compositor: &Compositor) {
    compositor.action(subline_ipc::Action::ControlCenter);
    compositor.wait_still();
    assert!(compositor.state().control_center);
}

#[test]
fn the_keyboard_tile_brings_the_keyboard_up_and_down() {
    let compositor = Compositor::korean("952x1520")
        .args(&["--physical-keyboard"])
        .start();
    let w = TestWindow::open_typing(&compositor.wayland, "test.typing", 0xff202020);
    wait_for("text input entered", || {
        w.text.entered.load(Ordering::Relaxed).then_some(())
    });
    compositor.wait_still();
    assert!(
        !compositor.state().osk,
        "a physical keyboard is there: no keyboard by itself"
    );

    control_center(&compositor);
    let tile = |c: &Compositor| {
        c.cc()
            .tiles
            .into_iter()
            .find(|t| t.name == "keyboard")
            .map(|t| t.on)
            .unwrap()
    };
    assert_eq!(tile(&compositor), Some(false));
    compositor.cc_tap("tile:keyboard");
    wait_for("keyboard up", || compositor.state().osk.then_some(()));
    assert!(
        compositor.state().control_center,
        "a tile like the others: the panel stays"
    );
    wait_for("lit", || (tile(&compositor) == Some(true)).then_some(()));
    assert!(
        !config(&compositor).contains("show"),
        "nothing is chosen for later"
    );

    compositor.cc_tap("tile:keyboard");
    wait_for("keyboard down", || (!compositor.state().osk).then_some(()));
    wait_for("unlit", || (tile(&compositor) == Some(false)).then_some(()));

    compositor.cc_tap("tile:keyboard");
    wait_for("keyboard up", || compositor.state().osk.then_some(()));
    compositor.action(subline_ipc::Action::ControlCenter);
    compositor.wait_still();
    assert!(!compositor.state().control_center);
    assert!(compositor.state().osk, "it stays up once the panel goes");
}

#[test]
fn the_keyboard_tiles_detail_chooses_when_it_comes_by_itself() {
    let compositor = Compositor::korean("952x1520")
        .args(&["--physical-keyboard"])
        .start();
    control_center(&compositor);
    compositor.cc_hold("tile:keyboard");
    wait_for("its detail", || {
        (compositor.cc().detail.as_deref() == Some("keyboard")).then_some(())
    });
    compositor.wait_still();
    let choices = |c: &Compositor| {
        c.cc()
            .rows
            .into_iter()
            .filter(|r| r.kind == "item")
            .take(3)
            .collect::<Vec<_>>()
    };
    let rows = choices(&compositor);
    assert_eq!(
        compositor
            .cc()
            .rows
            .iter()
            .filter(|r| r.kind == "item")
            .map(|r| r.name.as_str())
            .skip(3)
            .collect::<Vec<_>>(),
        ["키 소리", "누른 키 크게 보기"],
        "then the keyboard's switches; no key vibration without a motor"
    );
    assert!(rows[0].on && !rows[1].on && !rows[2].on, "auto by default");

    compositor.cc_tap(&format!("row:{}", rows[1].name));
    wait_for("written", || {
        config(&compositor)
            .contains("show = \"typing\"")
            .then_some(())
    });
    wait_for("checked", || choices(&compositor)[1].on.then_some(()));
    compositor.action(subline_ipc::Action::ControlCenter);
    compositor.wait_still();
    let w = TestWindow::open_typing(&compositor.wayland, "test.typing", 0xff202020);
    wait_for("text input entered", || {
        w.text.entered.load(Ordering::Relaxed).then_some(())
    });
    wait_for("up with a physical keyboard there too", || {
        compositor.state().osk.then_some(())
    });
}

const ESC: u32 = 1;

/// A typing window in the grid's middle cell, zoomed out to the whole grid, with the keyboard
/// called up by hand so its Esc can be pressed there.
fn in_the_whole_grid(config: &str) -> (Compositor, TestWindow) {
    let compositor = Compositor::korean("952x1520").config(config).start();
    let w = TestWindow::open_typing(&compositor.wayland, "test.typing", 0xff202020);
    wait_for("keyboard up", || compositor.state().osk.then_some(()));
    compositor.action(Action::Overview);
    compositor.action(Action::Overview);
    compositor.action(Action::ToggleKeyboard);
    wait_for("keyboard up", || compositor.state().osk.then_some(()));
    compositor.wait_still();
    let state = compositor.state();
    assert_eq!((state.view, state.whole), (View::Overview, true));
    (compositor, w)
}

#[test]
fn esc_steps_out_of_the_overview_when_set() {
    let (compositor, w) = in_the_whole_grid("version = 1\n[overview]\nfit = false\nesc = true\n");
    compositor.tap(at(0, 0.5));
    wait_for("the overview", || {
        (compositor.level() == (View::Overview, false)).then_some(())
    });
    compositor.wait_still();
    compositor.tap(at(0, 0.5));
    wait_for("the cell view", || {
        (compositor.level() == (View::Cell, false)).then_some(())
    });
    assert_eq!(compositor.focused_app().as_deref(), Some("test.typing"));
    assert!(
        !w.text.keys.lock().unwrap().iter().any(|&(k, _)| k == ESC),
        "the shell kept both"
    );

    compositor.wait_still();
    compositor.tap(at(0, 0.5));
    wait_for("Esc on the cell view to the app", || {
        (*w.text.keys.lock().unwrap() == [(ESC, true), (ESC, false)]).then_some(())
    });
}

#[test]
fn esc_leaves_the_fitted_overview_at_once() {
    let compositor = Compositor::korean("952x1520")
        .config("version = 1\n[overview]\nesc = true\nfit = true\n")
        .start();
    let _w = TestWindow::open_typing(&compositor.wayland, "test.typing", 0xff202020);
    wait_for("keyboard up", || compositor.state().osk.then_some(()));
    compositor.action(Action::Overview);
    compositor.action(Action::ToggleKeyboard);
    wait_for("keyboard up", || compositor.state().osk.then_some(()));
    compositor.wait_still();
    assert_eq!(
        compositor.level(),
        (View::Overview, true),
        "the overview is the whole grid"
    );
    compositor.tap(at(0, 0.5));
    wait_for("the cell view", || {
        (compositor.level() == (View::Cell, false)).then_some(())
    });
}

#[test]
fn esc_goes_to_the_app_in_the_overview_when_told() {
    let (compositor, w) = in_the_whole_grid(&format!("{}esc = false\n", common::TWO_STAGES));
    compositor.tap(at(0, 0.5));
    wait_for("Esc to the app", || {
        (*w.text.keys.lock().unwrap() == [(ESC, true), (ESC, false)]).then_some(())
    });
    assert_eq!(
        compositor.level(),
        (View::Overview, true),
        "still the whole grid"
    );
}

#[test]
fn the_keyboard_is_drawn_once_and_pressed_keys_go_over_it() {
    let (compositor, w) = typing_compositor();
    let bakes = compositor.state().osk_bakes;
    assert!(bakes > 0);
    for c in "gk".chars() {
        compositor.tap(letter(c));
    }
    wait_for("preedit 하", || {
        (*w.text.preedit.lock().unwrap() == "하").then_some(())
    });
    compositor.wait_still();
    assert_eq!(
        compositor.state().osk_bakes,
        bakes,
        "typed keys light up over the keyboard as it was drawn"
    );

    compositor.tap(at(SHIFT.0, SHIFT.1));
    compositor.wait_still();
    assert!(
        compositor.state().osk_bakes > bakes,
        "the shifted layer is drawn anew"
    );
}

const LANGUAGE: (usize, f64) = (4, 3.875);

/// A typing window under a keyboard set to its Latin letters, with `config` read.
fn latin(config: &str) -> (Compositor, TestWindow) {
    let compositor = Compositor::korean("952x1520").config(config).start();
    let w = TestWindow::open_typing(&compositor.wayland, "test.typing", 0xff202020);
    wait_for("keyboard up", || compositor.state().osk.then_some(()));
    compositor.wait_still();
    compositor.tap(at(LANGUAGE.0, LANGUAGE.1));
    wait_for("Latin", || {
        (compositor.state().language != "ko").then_some(())
    });
    compositor.wait_still();
    (compositor, w)
}

fn typed(w: &TestWindow, want: &str) {
    wait_for(want, || {
        (*w.text.committed.lock().unwrap() == want).then_some(())
    });
}

#[test]
fn latin_keys_follow_a_qwertz_keymap() {
    let (compositor, w) = latin("version = 1\n[keyboard]\nlanguages = \"ko, de\"\n");
    compositor.keep("osk-de");
    // By position: US y is QWERTZ z, US z is y, US [ is ü.
    compositor.tap(letter('y'));
    compositor.tap(letter('z'));
    compositor.tap(at(1, 12.0));
    typed(&w, "zyü");
    compositor.tap(at(SHIFT.0, SHIFT.1));
    compositor.tap(letter('y'));
    typed(&w, "zyüZ");
}

#[test]
fn latin_keys_follow_an_azerty_keymap() {
    let (compositor, w) = latin("version = 1\n[keyboard]\nlanguages = \"ko, fr\"\n");
    compositor.keep("osk-fr");
    compositor.tap(letter('q'));
    compositor.tap(letter('a'));
    compositor.tap(at(0, 2.5));
    typed(&w, "aqé");
    compositor.tap(at(LANGUAGE.0, LANGUAGE.1));
    wait_for("Hangul", || {
        (compositor.state().language == "ko").then_some(())
    });
    compositor.wait_still();
    compositor.keep("osk-fr-hangul");
    compositor.tap(letter('q'));
    wait_for("2-bul where it was", || {
        (*w.text.preedit.lock().unwrap() == "ㅂ").then_some(())
    });
}

#[test]
fn a_shape_of_ones_own_takes_the_latin_keys_and_a_broken_one_leaves_the_built_in() {
    let (compositor, w) = latin("version = 1\n[keyboard]\nosk_layout = \"colemak\"\n");
    let built_in = compositor.screenshot();
    let dir = compositor.dir().join("subline/osk");
    std::fs::create_dir_all(&dir).unwrap();
    let example = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../tools/osk-layouts/colemak.toml");
    std::fs::copy(&example, dir.join("colemak.toml")).unwrap();
    let changed = |from: &common::Shot| {
        compositor.wait_still();
        let shot = compositor.screenshot();
        (!shot.same(from)).then_some(shot)
    };
    let colemak = wait_for("the shape read", || changed(&built_in));
    compositor.keep("osk-colemak");
    // Colemak's f, s and k stand where QWERTY has e, d and n.
    compositor.tap(letter('e'));
    compositor.tap(letter('d'));
    compositor.tap(letter('n'));
    typed(&w, "fsk");

    std::fs::write(dir.join("colemak.toml"), "version = 2\nfoo = 1\n").unwrap();
    wait_for("the built-in keyboard back", || changed(&colemak));
    compositor.tap(letter('e'));
    typed(&w, "fske");
}

#[test]
fn a_cursor_out_of_its_window_lifts_it_no_more_than_one_at_its_bottom() {
    let compositor = Compositor::korean("952x1520")
        .config("version = 1\n[keyboard]\nadjust = \"pan\"\n")
        .start();
    let w = TestWindow::open_typing(&compositor.wayland, "test.typing", 0xff202020);
    wait_for("keyboard up", || compositor.state().osk.then_some(()));
    compositor.wait_still();
    let (_, height, _) = w.configured();
    // How far the window is lifted, by where a pointer at the same place lands on it.
    let place = |rect: (i32, i32, i32, i32)| {
        w.ask_now(common::client::Ask::Cursor(rect.0, rect.1, rect.2, rect.3));
        let done = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        w.ask(common::client::Ask::Sync(done.clone()));
        wait_for("the cursor told", || {
            done.load(Ordering::Relaxed).then_some(())
        });
        compositor.wait_still();
        // To the middle of the display's upper half, wiggled so the window hears it there.
        let now = compositor.outputs().pointer;
        compositor.pointer_by(476.0 - now[0], 400.0 - now[1]);
        *w.pointer.at.lock().unwrap() = (-1.0, -1.0);
        compositor.pointer_by(1.0, 0.0);
        compositor.pointer_by(-1.0, 0.0);
        wait_for("the pointer heard", || {
            (w.pointer.at.lock().unwrap().0 == 476.0).then_some(())
        });
        w.pointer.at.lock().unwrap().1
    };
    let at_top = place((0, 0, 10, 20));
    let at_bottom = place((0, height as i32 - 20, 10, 20));
    assert!(
        at_bottom > at_top,
        "a cursor behind the keyboard lifts the window: {at_top} {at_bottom}"
    );
    // A terminal looking back in its history has its cursor far below the rows it shows.
    let far = place((0, height as i32 * 3, 10, 20));
    assert_eq!(far, at_bottom);

    let text = compositor
        .state()
        .text_input
        .expect("a surface has the focus");
    assert_eq!(text.app_id.as_deref(), Some("test.typing"));
    assert!(text.enabled && text.inputs == 1, "{text:?}");
    assert_eq!(text.cursor, Some([0, height as i32 * 3, 10, 20]));
    assert!(text.lift.is_some_and(|l| l > 0), "lifted: {text:?}");
}

#[test]
fn a_mouse_types_on_the_keyboard_heard_but_not_felt() {
    let compositor = Compositor::korean("952x1520").start();
    let w = TestWindow::open_typing(&compositor.wayland, "test.typing", 0xff202020);
    wait_for("text input entered", || {
        w.text.entered.load(Ordering::Relaxed).then_some(())
    });
    wait_for("keyboard up", || compositor.state().osk.then_some(()));
    compositor.wait_still();
    let mut events = Socket::connect_to(&compositor.ipc).unwrap();
    assert_eq!(
        events.send(&Request::EventStream).unwrap(),
        Ok(Response::Handled)
    );

    compositor.pointer_to(keys::letter('q'));
    compositor.click();
    wait_for("ㅂ", || {
        (*w.text.preedit.lock().unwrap() == "ㅂ").then_some(())
    });
    let haptic = wait_for("the key's haptic event", || {
        match events.read_event().ok()? {
            Event::Feedback {
                kind: FeedbackKind::Haptic,
                name,
                on,
            } if name == "key" => Some(on),
            _ => None,
        }
    });
    assert!(!haptic, "a mouse is not felt");
    assert_eq!(
        w.pointer.buttons.load(Ordering::Relaxed),
        0,
        "the window beneath has no click"
    );

    compositor.pointer_to(keys::letter('w'));
    compositor.click_secondary();
    compositor.wait_still();
    assert_eq!(
        *w.text.preedit.lock().unwrap(),
        "ㅂ",
        "the right button types nothing"
    );
    assert_eq!(
        w.pointer.buttons.load(Ordering::Relaxed),
        0,
        "nor goes to the window"
    );

    // Held, the language key opens the menu; a row is clicked.
    compositor.pointer_to(keys::key(keys::Layer::Hangul, "한/영"));
    compositor.send(Request::PointerButton {
        pressed: true,
        secondary: false,
    });
    compositor.wait_held();
    compositor.send(Request::PointerButton {
        pressed: false,
        secondary: false,
    });
    let s = wait_for("the menu open", || {
        Some(compositor.state()).filter(|s| !s.osk_menu.is_empty())
    });
    let latin = s
        .osk_menu
        .iter()
        .find(|r| r.name == "language:en")
        .unwrap()
        .rect;
    compositor.pointer_to((
        (latin[0] + latin[2] / 2) as f64 / 952.0,
        (latin[1] + latin[3] / 2) as f64 / 1520.0,
    ));
    compositor.click();
    wait_for("Latin", || {
        (compositor.state().language != "ko").then_some(())
    });
}

#[test]
fn windows_make_room_for_the_keyboard_by_resizing() {
    let (compositor, w) = typing_compositor();
    w.caught_up();
    let (_, up, _) = w.configured();
    assert!(
        compositor
            .state()
            .text_input
            .is_some_and(|t| t.lift.is_none()),
        "nothing lifted"
    );
    compositor.action(Action::ToggleKeyboard);
    wait_for("keyboard down", || (!compositor.state().osk).then_some(()));
    let down = wait_for("its whole height back", || {
        let (_, h, _) = w.configured();
        (h > up + 200).then_some(h)
    });
    assert!(down > up, "{up} {down}");
}

#[test]
fn panning_for_an_app_that_tells_no_cursor_brings_up_where_it_was_pressed() {
    let compositor = Compositor::korean("952x1520")
        .config("version = 1\n[keyboard]\nadjust = \"pan\"\nshow = \"manual\"\n")
        .start();
    let w = TestWindow::open_typing(&compositor.wayland, "test.typing", 0xff202020);
    wait_for("text input entered", || {
        w.text.entered.load(Ordering::Relaxed).then_some(())
    });
    compositor.wait_still();
    let lift = |c: &Compositor| c.state().text_input.and_then(|t| t.lift);

    compositor.tap((0.5, 0.3));
    compositor.action(Action::ToggleKeyboard);
    wait_for("keyboard up", || compositor.state().osk.then_some(()));
    compositor.wait_still();
    assert_eq!(
        lift(&compositor),
        Some(0),
        "pressed above the keyboard: nothing to lift"
    );

    compositor.action(Action::ToggleKeyboard);
    wait_for("keyboard down", || (!compositor.state().osk).then_some(()));
    compositor.wait_still();
    compositor.tap((0.5, 0.92));
    compositor.action(Action::ToggleKeyboard);
    wait_for("keyboard up", || compositor.state().osk.then_some(()));
    compositor.wait_still();
    let l = lift(&compositor).expect("a window to lift");
    assert!(l > 100, "pressed behind the keyboard: lifted {l}");
}

#[test]
fn a_key_the_right_edge_takes_over_is_let_go_of() {
    const BACKSPACE_KEY: u32 = 14;
    let (compositor, w) = typing_compositor();
    // ⌫ reaches the right edge in the keyboard's part of it; 5 mm inward is the edge's pull.
    let y = at(BACKSPACE.0, BACKSPACE.1).1;
    let mut events = vec![(0, 0, "down", (0.995, y))];
    for i in 1..=5 {
        events.push((16_000 * i, 0, "motion", (0.995 - 0.0085 * i as f64, y)));
    }
    events.push((100_000, 0, "up", (0.0, 0.0)));
    compositor.replay_events(&events);
    compositor.tap(letter('g'));
    wait_for("preedit ㅎ", || {
        (*w.text.preedit.lock().unwrap() == "ㅎ").then_some(())
    });
    // Keys come to the app on the connection its preedit came on, so they are all in by now.
    let keys = w.text.keys.lock().unwrap().clone();
    assert!(
        keys.contains(&(BACKSPACE_KEY, true)),
        "⌫ acts as it lands: {keys:?}"
    );
    let last = keys.iter().rev().find(|(k, _)| *k == BACKSPACE_KEY);
    assert_eq!(
        last,
        Some(&(BACKSPACE_KEY, false)),
        "⌫ is not left pressed: {keys:?}"
    );
}

#[test]
fn a_keyboard_put_away_comes_back_when_the_field_is_tapped_again() {
    let (compositor, w) = typing_compositor();
    compositor.action(subline_ipc::Action::ToggleKeyboard);
    wait_for("put away", || (!compositor.state().osk).then_some(()));
    compositor.wait_still();
    assert!(
        compositor.state().text_input.is_some_and(|t| t.enabled),
        "the field is still typed into"
    );
    w.ask_now(common::client::Ask::Enable);
    wait_for("called back by the field", || {
        compositor.state().osk.then_some(())
    });
}

#[test]
fn a_fullscreen_window_ends_at_the_keyboard_typed_into_it() {
    let (compositor, w) = typing_compositor();
    w.ask_now(common::client::Ask::Fullscreen(None));
    let top = common::keys::TOP as u32;
    wait_for("fullscreen down to the keys", || {
        (w.drawn() == (952, top, true)).then_some(())
    });
    compositor.action(subline_ipc::Action::ToggleKeyboard);
    wait_for("the whole display once the keyboard is away", || {
        (w.drawn() == (952, 1520, true)).then_some(())
    });
}

#[test]
fn a_physical_backspace_held_takes_the_syllable_apart_then_the_app_deletes_on() {
    const BACKSPACE_KEY: u32 = 14;
    let (compositor, w) = typing_compositor();
    for code in [34, 37, 31] {
        compositor.key(code);
    }
    wait_for("preedit 한", || {
        (*w.text.preedit.lock().unwrap() == "한").then_some(())
    });
    compositor.send(Request::Key {
        code: BACKSPACE_KEY,
        pressed: true,
    });
    wait_for("preedit 하", || {
        (*w.text.preedit.lock().unwrap() == "하").then_some(())
    });
    wait_for("the held key goes on to the app", || {
        w.text
            .keys
            .lock()
            .unwrap()
            .contains(&(BACKSPACE_KEY, true))
            .then_some(())
    });
    assert_eq!(*w.text.preedit.lock().unwrap(), "");
    assert!(
        !w.text
            .keys
            .lock()
            .unwrap()
            .contains(&(BACKSPACE_KEY, false)),
        "still held"
    );
    compositor.send(Request::Key {
        code: BACKSPACE_KEY,
        pressed: false,
    });
    wait_for("and its release", || {
        w.text
            .keys
            .lock()
            .unwrap()
            .contains(&(BACKSPACE_KEY, false))
            .then_some(())
    });
}

/// Typing into a window that takes no composed text (no text-input), the keyboard's letters go
/// out as keys: it shows Latin there whatever 한/영 says, and 한/영 waits; back on a window that
/// takes text, Hangul is as it was.
#[test]
fn where_only_keys_go_the_keyboard_shows_what_they_type() {
    let compositor = Compositor::korean("952x1520").start();
    let plain = TestWindow::open(&compositor.wayland, "test.plain", 0xff202020);
    wait_for("first buffer", || {
        (plain.drawn_width.load(Ordering::Relaxed) > 0).then_some(())
    });
    compositor.wait_still();
    let swipe: Vec<_> = (0..8)
        .map(|i| (i * 16_000, 0.998 - i as f64 * 0.02, 0.8))
        .collect();
    compositor.replay_finger(&swipe);
    wait_for("keyboard up", || compositor.state().osk.then_some(()));
    compositor.wait_still();
    let state = compositor.state();
    assert!(
        state.language == "ko" && state.osk_latin_only,
        "Hangul picked, Latin shown over a window that takes keys only"
    );
    compositor.tap(letter('q'));
    wait_for("q as its key", || {
        plain
            .text
            .keys
            .lock()
            .unwrap()
            .contains(&(16, true))
            .then_some(())
    });
    compositor.wait_still();
    assert!(compositor.state().osk_latin_only);

    let typing = TestWindow::open_typing(&compositor.wayland, "test.typing", 0xff202020);
    wait_for("text input entered", || {
        typing.text.entered.load(Ordering::Relaxed).then_some(())
    });
    wait_for("Hangul again", || {
        (!compositor.state().osk_latin_only).then_some(())
    });
    compositor.wait_still();
    for c in "gks".chars() {
        compositor.tap(letter(c));
    }
    wait_for("한 composing", || {
        (*typing.text.preedit.lock().unwrap() == "한").then_some(())
    });
}

/// ⌫ of the app is down, and stays so.
fn backspace_held(c: &Compositor, w: &TestWindow) {
    c.replay_events(&[(0, 0, "down", at(BACKSPACE.0, BACKSPACE.1))]);
    wait_for("⌫ pressed", || {
        let keys = w.text.keys.lock().unwrap();
        keys.contains(&(14, true)).then_some(())
    });
}

fn backspace_let_go(w: &TestWindow) {
    wait_for("⌫ let go of", || {
        let keys = w.text.keys.lock().unwrap();
        keys.contains(&(14, false)).then_some(())
    });
}

#[test]
fn a_key_held_as_the_focus_goes_to_what_takes_no_text_is_let_go_of() {
    let (compositor, w) = typing_compositor();
    backspace_held(&compositor, &w);
    let launcher = TestLayer::open(
        &compositor.wayland,
        LayerSpec {
            layer: Layer::Top,
            anchor: Anchor::TOP,
            size: (400, 200),
            exclusive: 0,
            keyboard: KeyboardInteractivity::Exclusive,
            color: 0xff00ff00,
            popup: false,
        },
    );
    wait_for("the launcher's keyboard", || {
        let entered = &launcher.input.keyboard_entered;
        entered.load(Ordering::Relaxed).then_some(())
    });
    compositor.state();
    backspace_let_go(&w);
    let to_launcher = launcher.input.keys.lock().unwrap().clone();
    assert!(!to_launcher.contains(&(14, true)), "{to_launcher:?}");
}

const PLAIN: (ContentHint, ContentPurpose) = (ContentHint::None, ContentPurpose::Normal);

#[test]
fn a_key_held_in_one_field_is_not_the_next_ones() {
    let (compositor, w) = typing_compositor();
    backspace_held(&compositor, &w);
    w.ask_now(Ask::Field(Moment::Now, PLAIN));
    backspace_let_go(&w);
}

#[test]
fn a_letter_landed_on_in_one_field_is_not_typed_into_the_next() {
    let (compositor, w) = typing_compositor();
    let g = letter('g');
    compositor.replay_events(&[(0, 0, "down", g)]);
    w.ask_now(Ask::Field(Moment::Now, PLAIN));
    w.caught_up();
    compositor.replay_events(&[(0, 0, "up", g)]);
    compositor.tap(letter('k'));
    let shown = wait_for("a letter", || {
        let preedit = w.text.preedit.lock().unwrap().clone();
        ["ㅏ", "하"].contains(&preedit.as_str()).then_some(preedit)
    });
    assert_eq!(shown, "ㅏ");
}
