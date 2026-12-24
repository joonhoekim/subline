//! Hanja conversion: the list by the cursor for the Hangul before it, and what choosing does to
//! an app that tells its text, to one that does not, and to one that takes none.

mod common;

use std::sync::atomic::Ordering;

use common::{
    Compositor,
    client::{Ask, TestWindow, Typing},
    wait_for,
};
use subline_ipc::{Action, HanjaState};

const ESC: u32 = 1;
const BACKSPACE: u32 = 14;
const ENTER: u32 = 28;
const SHIFT: u32 = 42;
const DOT: u32 = 52;
const SPACE: u32 = 57;
const HOME: u32 = 102;
const RIGHT: u32 = 106;
const DOWN: u32 = 108;
const PAGE_DOWN: u32 = 109;
const RIGHT_CTRL: u32 = 97;
const HANJA: u32 = 123;
const SUPER: u32 = 125;

/// 대한민국 in 2-bul.
const KOREA: [u32; 11] = [18, 24, 34, 37, 31, 30, 38, 31, 19, 49, 19];
/// 한.
const HAN: [u32; 3] = [34, 37, 31];

fn typing(typing: Typing) -> (Compositor, TestWindow) {
    let c = Compositor::korean("1280x800").start();
    let w = TestWindow::open_typing_as(&c.wayland, "test.typing", 0xff202020, typing);
    wait_for("text input entered", || {
        w.text.entered.load(Ordering::Relaxed).then_some(())
    });
    w.ask_now(Ask::Cursor(200, 100, 1, 20));
    c.wait_still();
    (c, w)
}

/// Types `codes`, whose last syllable is `composing` then.
fn compose(c: &Compositor, w: &TestWindow, codes: &[u32], composing: &str) {
    for &code in codes {
        c.key(code);
    }
    wait_for(composing, || {
        (*w.text.preedit.lock().unwrap() == composing).then_some(())
    });
}

fn list(c: &Compositor) -> HanjaState {
    wait_for("the list", || c.state().hanja)
}

fn open(c: &Compositor) -> HanjaState {
    c.key(HANJA);
    list(c)
}

fn chosen(s: &HanjaState) -> usize {
    s.rows.iter().position(|r| r.chosen).expect("one chosen")
}

fn committed(w: &TestWindow, text: &str) {
    let mut now = String::new();
    wait_for(text, || {
        now.clone_from(&w.text.committed.lock().unwrap());
        (now == text).then_some(())
    });
    assert_eq!(*w.text.preedit.lock().unwrap(), "");
}

#[test]
fn the_syllable_being_composed_becomes_the_hanja_chosen() {
    let (c, w) = typing(Typing::Silent);
    compose(&c, &w, &HAN, "한");
    let s = open(&c);
    assert_eq!((s.page, chosen(&s)), (1, 0));
    assert!(s.pages > 1);
    assert!(
        (3..9).contains(&s.rows.len()),
        "as many as fit over the on-screen keyboard: {}",
        s.rows.len()
    );
    assert!(s.rows[0].about.ends_with('한'), "{:?}", s.rows[0]);
    assert!(s.rows[0].rect[1] > 100, "under the cursor");
    c.keep_still("hanja");
    c.key(DOWN);
    let second = wait_for("the second", || Some(list(&c)).filter(|s| chosen(s) == 1));
    c.key(ENTER);
    committed(&w, &second.rows[1].text);
    assert!(c.state().hanja.is_none());
    assert!(
        w.text.keys.lock().unwrap().is_empty(),
        "no key was the app's"
    );
    assert_eq!(c.focused_app().as_deref(), Some("test.typing"));
}

#[test]
fn a_word_is_found_whole_and_taken_back_with_backspace_where_the_app_tells_nothing() {
    for says in [Typing::Silent, Typing::Late] {
        word_by_backspace(says);
    }
}

fn word_by_backspace(says: Typing) {
    let (c, w) = typing(says);
    compose(&c, &w, &KOREA, "국");
    let s = open(&c);
    assert_eq!(s.rows[0].text, "大韓民國");
    assert!(s.rows[0].about.contains(" · "), "{:?}", s.rows[0]);
    assert!(s.rows.iter().any(|r| r.text == "民國"), "then the shorter");
    c.keep_still("hanja-word");
    // The number of the first.
    c.key(2);
    committed(&w, "대한민大韓民國");
    let back = [(BACKSPACE, true), (BACKSPACE, false)];
    assert_eq!(*w.text.keys.lock().unwrap(), back.repeat(3));
    assert!(w.text.deleted.lock().unwrap().is_empty());
}

#[test]
fn an_app_that_tells_its_text_deletes_the_word_itself() {
    let (c, w) = typing(Typing::Telling);
    compose(&c, &w, &KOREA, "국");
    assert_eq!(open(&c).rows[0].text, "大韓民國");
    c.key(ENTER);
    committed(&w, "大韓民國");
    assert_eq!(*w.text.deleted.lock().unwrap(), [(9, 0)]);
    assert!(w.text.keys.lock().unwrap().is_empty());
}

#[test]
fn a_word_there_already_is_found_only_where_the_app_tells_it() {
    let apps = [
        (Typing::Telling, true),
        (Typing::Silent, false),
        (Typing::Late, false),
    ];
    for (says, found) in apps {
        let (c, w) = typing(says);
        compose(&c, &w, &KOREA, "국");
        // A key that may move the cursor finishes the syllable, and what was typed is forgotten.
        c.key(HOME);
        committed(&w, "대한민국");
        c.key(HANJA);
        c.wait_still();
        assert_eq!(c.state().hanja.is_some(), found);
        if found {
            c.key(ENTER);
            committed(&w, "大韓民國");
        }
    }
}

#[test]
fn a_lone_consonant_opens_its_characters() {
    let (c, w) = typing(Typing::Silent);
    compose(&c, &w, &[30], "ㅁ");
    let s = open(&c);
    assert!(s.rows.len() > 9, "a grid");
    let row = |i: usize| s.rows[i].rect[1];
    assert_eq!(row(0), row(8));
    assert!(row(9) > row(0));
    c.keep_still("hanja-symbols");
    c.key(DOWN);
    c.key(RIGHT);
    wait_for("the one under the second", || {
        (chosen(&list(&c)) == 10).then_some(())
    });
    // The third of that row.
    c.key(4);
    committed(&w, &s.rows[11].text);
}

#[test]
fn esc_leaves_the_syllable_and_another_key_goes_on() {
    let (c, w) = typing(Typing::Silent);
    compose(&c, &w, &HAN, "한");
    open(&c);
    c.key(ESC);
    wait_for("closed", || c.state().hanja.is_none().then_some(()));
    assert_eq!(*w.text.preedit.lock().unwrap(), "한");
    open(&c);
    // ㅏ takes the ㄴ over: 하나.
    c.key(37);
    committed_with(&w, "하", "나");
    assert!(c.state().hanja.is_none());
    open(&c);
    c.key(SPACE);
    wait_for("closed", || c.state().hanja.is_none().then_some(()));
    committed(&w, "하나");
    wait_for("the space", || {
        w.text
            .keys
            .lock()
            .unwrap()
            .contains(&(SPACE, true))
            .then_some(())
    });
    open_nothing(&c);
}

fn committed_with(w: &TestWindow, text: &str, preedit: &str) {
    wait_for(preedit, || {
        (*w.text.preedit.lock().unwrap() == preedit).then_some(())
    });
    assert_eq!(*w.text.committed.lock().unwrap(), text);
}

fn open_nothing(c: &Compositor) {
    c.key(HANJA);
    c.wait_still();
    assert!(
        c.state().hanja.is_none(),
        "nothing there to turn into Hanja"
    );
}

#[test]
fn a_finger_chooses_and_turns_the_page() {
    let (c, w) = typing(Typing::Silent);
    compose(&c, &w, &HAN, "한");
    let first = open(&c);
    c.key(PAGE_DOWN);
    let s = wait_for("the second page", || Some(list(&c)).filter(|s| s.page == 2));
    assert_ne!(s.rows[0].text, first.rows[0].text);
    c.tap_rect(s.rows[2].rect);
    committed(&w, &s.rows[2].text);
    assert!(c.state().hanja.is_none());
    // Beside the list the finger is the app's, and the list goes.
    compose(&c, &w, &HAN, "한");
    open(&c);
    c.tap((0.8, 0.8));
    wait_for("closed", || c.state().hanja.is_none().then_some(()));
}

#[test]
fn the_shortcut_opens_it_without_a_hanja_key() {
    let (c, w) = typing(Typing::Silent);
    compose(&c, &w, &HAN, "한");
    c.keys(&[SUPER, SHIFT, DOT]);
    let first = list(&c).rows[0].text.clone();
    c.key(ENTER);
    committed(&w, &first);
    c.action(Action::Hanja);
    c.wait_still();
    assert!(c.state().hanja.is_none());
}

#[test]
fn a_password_is_not_looked_up_and_an_app_without_text_input_gets_the_key() {
    let (c, w) = typing(Typing::Password);
    c.keys(&HAN);
    wait_for("the layout's letters", || {
        (*w.text.typed.lock().unwrap() == "gks").then_some(())
    });
    assert_eq!(*w.text.preedit.lock().unwrap(), "", "nothing composes");
    open_nothing(&c);
    drop(w);
    let plain = c.open("test.keys", 0xff202020);
    c.wait_still();
    c.key(HANJA);
    wait_for("the key", || {
        plain
            .text
            .keys
            .lock()
            .unwrap()
            .contains(&(HANJA, true))
            .then_some(())
    });
}

#[test]
fn what_is_typed_right_after_a_choice_comes_after_it() {
    let (c, w) = typing(Typing::Silent);
    compose(&c, &w, &KOREA, "국");
    open(&c);
    c.key(ENTER);
    // ㄱ and a space, before the app has had the time to delete the Hangul.
    c.key(19);
    c.key(SPACE);
    committed(&w, "대한민大韓民國ㄱ");
}

#[test]
fn right_ctrl_is_the_hanja_key_where_the_setting_says_so() {
    let (c, w) = typing(Typing::Silent);
    compose(&c, &w, &HAN, "한");
    c.key(RIGHT_CTRL);
    c.wait_still();
    assert!(c.state().hanja.is_none(), "a Ctrl by default");
    c.configure("version = 1\n[keyboard]\nrctrl_hanja = true\n");
    c.key(RIGHT_CTRL);
    list(&c);
    c.key(RIGHT_CTRL);
    wait_for("closed", || c.state().hanja.is_none().then_some(()));
    // The number while the key is still down: it is not Ctrl+1.
    let chosen = open(&c).rows[0].text.clone();
    c.key(ESC);
    c.keys(&[RIGHT_CTRL, 2]);
    committed(&w, &chosen);
}
