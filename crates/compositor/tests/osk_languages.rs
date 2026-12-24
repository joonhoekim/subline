//! The boards of other languages on the on-screen keyboard: from the xkb layout, and from a file
//! of the user's, which here stands in the Korean board's place.

mod common;

use std::sync::{Arc, atomic::Ordering};

use common::{Compositor, client::TestWindow, wait_for};
use subline_osk_layout::{
    Arrangement, BUILT_IN, BoardId, Form, Keymap, Language, Layer, Letters, Style, View,
};

const MOBILE: &str = "version = 1\n[keyboard]\nstyle_portrait = \"mobile\"\n";
const KEYS_TOP: f64 = common::keys::TOP;
/// 한/영.
const KEY_HANGEUL: u32 = 122;
const SIZE: (f64, f64) = (952.0, 250.0);

fn source(id: &str) -> &'static str {
    BUILT_IN.iter().find(|(i, _)| *i == id).unwrap().1
}

/// The file at `osk/languages/ko.toml` holds `text`: the board picked with 한/영.
fn put(compositor: &Compositor, text: &str) {
    let dir = compositor.dir().join("subline/osk/languages");
    std::fs::create_dir_all(&dir).unwrap();
    let new = dir.join("ko.new");
    std::fs::write(&new, text).unwrap();
    std::fs::rename(new, dir.join("ko.toml")).unwrap();
}

fn typing(config: &str) -> (Compositor, TestWindow) {
    let compositor = Compositor::korean("952x1520").config(config).start();
    let w = TestWindow::open_typing(&compositor.wayland, "test.typing", 0xff202020);
    wait_for("text input entered", || {
        w.text.entered.load(Ordering::Relaxed).then_some(())
    });
    wait_for("keyboard up", || compositor.state().osk.then_some(()));
    compositor.wait_still();
    (compositor, w)
}

/// `text` for the Korean board, once the keyboard shows it.
fn showing(compositor: &Compositor, text: &str) {
    let before = compositor.screenshot();
    put(compositor, text);
    wait_for("the board of the file", || {
        compositor.wait_still();
        (!compositor.screenshot().same(&before)).then_some(())
    });
}

fn letters(text: &str) -> Letters {
    let id = BoardId::Language("ko".into());
    Letters::new(id, Language::parse(text).unwrap(), Arc::new(Keymap::us()))
}

/// The key showing `label` on the mobile board of `letters`, on the output (0..1), and the
/// height of a row there.
fn key(letters: &Letters, layer: Layer, label: &str) -> ((f64, f64), f64) {
    let arrangement = Arrangement {
        style: Style::Mobile,
        ..Arrangement::FULL
    };
    let view = View {
        arrangement: &arrangement,
        letters,
        keys_only: false,
        form: Form::Full,
        size: SIZE,
    };
    let keys = view.keys(layer);
    let key = keys.iter().find(|k| k.label == label);
    let (x, y, w, h) = key.unwrap_or_else(|| panic!("no {label}")).rect;
    let at = ((x + w / 2.0) / 952.0, (KEYS_TOP + y + h / 2.0) / 1520.0);
    (at, h / 1520.0)
}

fn typed(w: &TestWindow, want: &str) {
    wait_for(want, || {
        (*w.text.committed.lock().unwrap() == want).then_some(())
    });
}

/// Under the finger until its long press has come.
fn hold(compositor: &Compositor, at: (f64, f64)) {
    compositor.replay_events(&[(0, 0, "down", at)]);
    compositor.wait_held();
}

fn lift(compositor: &Compositor, at: (f64, f64)) {
    compositor.replay_events(&[(900_000, 0, "up", at)]);
}

#[test]
fn a_keymap_without_a_file_has_a_board_of_its_letters() {
    let config = format!("{MOBILE}languages = \"ko, ru\"\n");
    let (compositor, w) = typing(&config);
    if compositor.state().language == "ko" {
        compositor.tap(common::keys::mobile(common::keys::Layer::Hangul, "한/영"));
    }
    wait_for("the keymap's", || {
        (compositor.state().language == "ru").then_some(())
    });
    compositor.wait_still();
    // ф ы: the first two of the second of three rows of 12, 11 and 9.
    let row = SIZE.1 / 4.0;
    let second = |n: f64| {
        let unit = SIZE.0 / 12.0;
        ((unit * (n + 1.0)) / SIZE.0, (KEYS_TOP + 1.5 * row) / 1520.0)
    };
    compositor.tap(second(0.0));
    compositor.tap(second(1.0));
    typed(&w, "фы");
}

#[test]
fn a_file_of_ones_own_stands_for_the_board_and_a_broken_one_does_not() {
    let (compositor, w) = typing(MOBILE);
    let korean = compositor.screenshot();
    let cs = source("cs");
    showing(&compositor, cs);
    let board = letters(cs);
    let (z, _) = key(&board, Layer::Letters, "z");
    compositor.tap(z);
    typed(&w, "z");

    // The language's own letters come on a long press with the short ways off, and only they.
    compositor.configure("[keyboard]\nstyle_portrait = \"mobile\"\nlong_press = false\n");
    compositor.wait_still();
    let (e, _) = key(&board, Layer::Letters, "e");
    hold(&compositor, e);
    compositor.keep_still("long-press-only-letters");
    lift(&compositor, e);
    typed(&w, "zě");
    let (q, _) = key(&board, Layer::Letters, "q");
    hold(&compositor, q);
    lift(&compositor, q);
    typed(&w, "zěq");

    compositor.configure("[keyboard]\nstyle_portrait = \"mobile\"\n");
    put(&compositor, "version = 1\ncolour = 1\n");
    wait_for("the built-in board back", || {
        compositor.wait_still();
        compositor.screenshot().same(&korean).then_some(())
    });
}

#[test]
fn a_flick_key_is_the_fingers_until_it_lifts() {
    let (compositor, w) = typing(MOBILE);
    let ja = source("ja-flick");
    showing(&compositor, ja);
    let board = letters(ja);
    let ((x, y), row) = key(&board, Layer::Letters, "な");
    compositor.tap((x, y));
    typed(&w, "な");
    hold(&compositor, (x, y));
    compositor.keep_still("flick-held");
    lift(&compositor, (x, y));
    typed(&w, "なな");
    let across = row * 1520.0 / 952.0;
    let far = 1.5;
    for (to, kana) in [
        ((x - far * across, y), "ななに"),
        ((x, y - far * row), "ななにぬ"),
        ((x + far * across, y), "ななにぬね"),
        // Down as far as a swipe that puts the keyboard away.
        ((x, y + 3.0 * row), "ななにぬねの"),
    ] {
        compositor.replay_events(&[
            (0, 0, "down", (x, y)),
            (40_000, 0, "motion", ((x + to.0) / 2.0, (y + to.1) / 2.0)),
            (80_000, 0, "motion", to),
            (120_000, 0, "up", to),
        ]);
        typed(&w, kana);
        assert!(compositor.state().osk, "{kana}: the keyboard stays");
    }
}

/// 한/영 of a physical keyboard under a finger: the finger landed on a key that is gone.
#[test]
fn a_finger_on_a_key_of_the_board_before_types_nothing() {
    let (compositor, w) = typing(MOBILE);
    let ko = letters(source("ko"));
    let (q, _) = key(&ko, Layer::Letters, "ㅂ");
    compositor.replay_events(&[(0, 0, "down", q)]);
    compositor.key_once(KEY_HANGEUL);
    wait_for("Latin", || {
        (compositor.state().language != "ko").then_some(())
    });
    compositor.replay_events(&[(50_000, 0, "up", q)]);
    compositor.wait_still();
    compositor.tap(q);
    typed(&w, "q");
}

/// Each board as it is drawn, held upright and sideways; `SUBLINE_CHECK_SHOTS` keeps them.
#[test]
fn boards_come_up_in_both_orientations() {
    let config = format!("{MOBILE}style_landscape = \"mobile\"\n");
    let ids = [
        "ru",
        "ar",
        "th",
        "ja",
        "ja-flick",
        "zh-bopomofo",
        "he",
        "hi",
        "fr",
        "cangjie",
    ];
    for (size, name) in [("952x1520", "portrait"), ("1520x952", "landscape")] {
        let compositor = Compositor::korean(size).config(&config).start();
        let w = TestWindow::open_typing(&compositor.wayland, "test.typing", 0xff202020);
        wait_for("text input entered", || {
            w.text.entered.load(Ordering::Relaxed).then_some(())
        });
        wait_for("keyboard up", || compositor.state().osk.then_some(()));
        compositor.keep_still(&format!("board-ko-{name}"));
        for id in ids {
            showing(&compositor, source(id));
            compositor.keep(&format!("board-{id}-{name}"));
        }
        compositor.key_once(KEY_HANGEUL);
        wait_for("Latin", || {
            (compositor.state().language != "ko").then_some(())
        });
        compositor.keep_still(&format!("board-en-{name}"));
    }
}

/// Tamil99 goes by a key's place: the board has the letters it makes, not the layout's.
#[test]
fn a_method_that_goes_by_the_keys_places_has_its_letters_on_the_board() {
    let method = subline_languages::language("ta").unwrap().methods[0];
    let keymap = Arc::new(Keymap::us());
    let mut names = subline_osk_layout::Names::new();
    for code in 1..=255 {
        for shift in [false, true] {
            let us = subline_osk_layout::us_char(code, shift);
            let face = us.and_then(|_| method.face(subline_languages::Key { us, text: us }));
            names.extend(face.map(|face| ((code, shift), face)));
        }
    }
    let board = Letters::of_method(keymap, names);
    let c = Compositor::new("952x1520")
        .config(MOBILE)
        .languages("ta@us")
        .start();
    let w = TestWindow::open_typing(&c.wayland, "test.typing", 0xff202020);
    wait_for("keyboard up", || c.state().osk.then_some(()));
    c.wait_still();
    c.keep_still("tamil99-mobile");
    for (label, want) in [("க", "க"), ("அ", "க"), ("ம", "கம")] {
        c.tap(key(&board, Layer::Letters, label).0);
        wait_for(want, || {
            let committed = w.text.committed.lock().unwrap().clone();
            let shown = committed + &w.text.preedit.lock().unwrap();
            (shown == want).then_some(())
        });
    }
}
