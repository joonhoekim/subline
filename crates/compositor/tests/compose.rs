//! The way from a key to text: accents, the methods without a dictionary, and what becomes of a word
//! being composed as the place typed into changes, is a password's, or is behind a lock.

mod common;

use std::{path::Path, sync::atomic::Ordering};

use common::{
    Compositor,
    client::{Ask, ContentHint, ContentPurpose, Heard, Input, Moment, TestWindow, Typing},
    keys, wait_for,
};
use subline_ipc::{Action, PowerHook, Request, Response, View};

const ESC: u32 = 1;
const BACKSPACE: u32 = 14;
const ENTER: u32 = 28;
const SPACE: u32 = 57;
const RIGHT_ALT: u32 = 100;
const CAPS: u32 = 58;
const APOSTROPHE: u32 = 40;
const HANGUL: u32 = 122;
const HANJA: u32 = 123;
const A: u32 = 30;
const B: u32 = 48;
const C: u32 = 46;
const E: u32 = 18;
const G: u32 = 34;
const I: u32 = 23;
const N: u32 = 49;
const R: u32 = 19;
const S: u32 = 31;
const T: u32 = 20;
const X: u32 = 45;
/// The dead acute accent of a German and of a Brazilian layout.
const ACUTE_DE: u32 = 13;
const ACUTE_BR: u32 = 26;
/// tiếng in Telex.
const TIENG: [u32; 7] = [T, I, E, E, N, G, S];
/// 한.
const HAN: [u32; 3] = [G, 37, S];

fn typing(languages: &'static str) -> (Compositor, TestWindow) {
    let c = Compositor::new("1280x800")
        .args(&["--physical-keyboard"])
        .languages(languages)
        .start();
    let w = TestWindow::open_typing(&c.wayland, "test.typing", 0xff202020);
    wait_for("text input entered", || {
        w.text.entered.load(Ordering::Relaxed).then_some(())
    });
    c.wait_still();
    (c, w)
}

fn types(c: &Compositor, codes: &[u32]) {
    for &code in codes {
        c.key(code);
    }
}

fn preedit(w: &TestWindow, want: &str) {
    let mut now = String::new();
    wait_for(&format!("{want:?} being composed"), || {
        now.clone_from(&w.text.preedit.lock().unwrap());
        (now == want).then_some(())
    });
}

fn committed(w: &TestWindow, want: &str) {
    wait_for(&format!("{want:?} typed"), || {
        (*w.text.committed.lock().unwrap() == want).then_some(())
    });
}

/// What the app read from the keys themselves.
fn keyed(w: &TestWindow, want: &str) {
    wait_for(&format!("{want:?} by keys"), || {
        (*w.text.typed.lock().unwrap() == want).then_some(())
    });
}

fn composed_nothing(w: &TestWindow) {
    let heard = w.text.heard.lock().unwrap();
    let shown = heard.iter().find(|h| matches!(h, Heard::Preedit(_)));
    assert_eq!(shown, None);
}

#[test]
fn an_accent_goes_on_the_letter_after_it() {
    let (c, w) = typing("de");
    c.key(ACUTE_DE);
    preedit(&w, "´");
    c.key(E);
    committed(&w, "é");
    preedit(&w, "");
    // No letter has it: neither is typed.
    c.key(ACUTE_DE);
    preedit(&w, "´");
    c.key(X);
    preedit(&w, "");
    c.key(ACUTE_DE);
    preedit(&w, "´");
    c.key(BACKSPACE);
    preedit(&w, "");
    c.key(A);
    keyed(&w, "a");
    assert_eq!(*w.text.committed.lock().unwrap(), "é");
}

#[test]
fn an_accent_ends_the_word_before_it() {
    let (c, w) = typing("vi@de");
    types(&c, &[T, I]);
    preedit(&w, "ti");
    c.key(ACUTE_DE);
    preedit(&w, "´");
    assert_eq!(*w.text.committed.lock().unwrap(), "ti");
    c.key(E);
    committed(&w, "tié");
}

#[test]
fn an_accent_chosen_with_altgr_is_one_too() {
    let (c, w) = typing("en@us(altgr-intl)");
    c.keys(&[RIGHT_ALT, 40]);
    preedit(&w, "´");
    c.key(E);
    committed(&w, "é");
}

#[test]
fn the_table_is_the_languages_own() {
    let (c, w) = typing("pt, de");
    types(&c, &[ACUTE_BR, C]);
    committed(&w, "ç");
    c.action(Action::NextLanguage);
    wait_for("German", || (c.state().language == "de").then_some(()));
    types(&c, &[ACUTE_DE, C]);
    committed(&w, "çć");
}

#[test]
fn a_key_of_two_characters_types_both() {
    let (c, w) = typing("ar");
    c.key(B);
    committed(&w, "\u{644}\u{627}");
}

#[test]
fn an_app_without_a_text_input_gets_the_dead_key() {
    let c = Compositor::new("1280x800").languages("de").start();
    let w = c.open("test.plain", 0xff202020);
    c.wait_still();
    types(&c, &[ACUTE_DE, E]);
    let keys = [ACUTE_DE, E].map(|k| [(k, true), (k, false)]).concat();
    wait_for("both keys", || {
        w.text.keys.lock().unwrap().ends_with(&keys).then_some(())
    });
}

#[test]
fn vietnamese_in_an_app() {
    let (c, w) = typing("vi");
    types(&c, &TIENG);
    preedit(&w, "tiếng");
    c.key(BACKSPACE);
    preedit(&w, "tiến");
    c.key(SPACE);
    committed(&w, "tiến");
    keyed(&w, " ");
    preedit(&w, "");
}

#[test]
fn vietnamese_in_homes_search() {
    let c = Compositor::new("952x1520")
        .args(&["--physical-keyboard"])
        .languages("vi@de")
        .start();
    let window = |title: &str| {
        let spec = common::client::Spec {
            title: Some(title.to_owned()),
            ..Default::default()
        };
        let w = TestWindow::open_spec(&c.wayland, "test.titled", 0xff808080, spec);
        c.wait_still();
        w
    };
    let _windows = [window("tiến lên"), window("một hai")];
    wait_for("the cell view", || {
        (c.state().view == View::Cell).then_some(())
    });
    c.action(Action::Home);
    wait_for("home", || (c.state().view == View::Home).then_some(()));
    c.wait_still();
    let found = |want: &[&str]| {
        wait_for(&format!("{want:?}"), || {
            let Response::HomeFound(rows) = c.send(Request::HomeFound) else {
                panic!("home's rows");
            };
            let mut titles: Vec<_> = rows.iter().map(|r| r.title.as_str()).collect();
            titles.sort_unstable();
            (titles == want).then_some(())
        })
    };
    types(&c, &TIENG);
    found(&[]);
    c.key(BACKSPACE);
    found(&["tiến lên"]);
    c.keep_still("vietnamese-home");
    // Esc is the accent's first, then the search's.
    c.key(ACUTE_DE);
    c.key(ESC);
    found(&["tiến lên"]);
    c.key(ENTER);
    wait_for("the window", || {
        (c.state().view == View::Cell).then_some(())
    });
}

#[test]
fn a_secret_field_gets_the_layouts_letters_and_shows_nothing_composed() {
    let (c, w) = typing("vi, de");
    let plain = (ContentHint::None, ContentPurpose::Normal);
    let (mut keys, mut text) = (String::new(), String::new());
    for content in [
        (ContentHint::None, ContentPurpose::Password),
        (ContentHint::None, ContentPurpose::Pin),
        (ContentHint::SensitiveData, ContentPurpose::Normal),
        (ContentHint::HiddenText, ContentPurpose::Normal),
    ] {
        w.ask_now(Ask::Field(Moment::Now, content));
        c.wait_still();
        types(&c, &[A, S]);
        keys += "as";
        keyed(&w, &keys);
        // To the other layout, for its accent.
        c.key(HANGUL);
        wait_for("German", || (c.state().language == "de").then_some(()));
        types(&c, &[ACUTE_DE, E]);
        text += "é";
        committed(&w, &text);
        w.ask_now(Ask::Field(Moment::Now, plain));
        c.wait_still();
        c.key(HANGUL);
        wait_for("Vietnamese", || (c.state().language == "vi").then_some(()));
    }
    composed_nothing(&w);
    types(&c, &[A, S]);
    preedit(&w, "á");
}

#[test]
fn a_password_with_an_accent_unlocks() {
    let c = Compositor::new("952x1520")
        .args(&["--physical-keyboard"])
        .envs(&[("SUBLINE_TEST_PASSWORD", Path::new("éa"))])
        .languages("de")
        .start();
    c.action(Action::Lock);
    wait_for("locked", || {
        let s = c.state();
        (s.locked && s.power.lock == "locked").then_some(())
    });
    types(&c, &[ACUTE_DE, E, A, ENTER]);
    wait_for("unlocked", || (!c.state().locked).then_some(()));
}

#[test]
fn another_field_of_the_app_does_not_get_the_word() {
    let (c, w) = typing("ko");
    types(&c, &HAN);
    preedit(&w, "한");
    let plain = (ContentHint::None, ContentPurpose::Normal);
    w.ask_now(Ask::Field(Moment::Now, plain));
    c.wait_still();
    types(&c, &[R, SPACE]);
    committed(&w, "ㄱ");
}

#[test]
fn a_click_comes_after_the_word_before_it() {
    let (c, w) = typing("ko, de");
    c.pointer_to((0.5, 0.4));
    types(&c, &HAN);
    preedit(&w, "한");
    c.click();
    committed(&w, "한");
    let order = wait_for("the click", || {
        let heard = w.text.heard.lock().unwrap().clone();
        heard.contains(&Heard::Press).then_some(heard)
    });
    let place = |of: &dyn Fn(&Heard) -> bool| order.iter().position(of).unwrap();
    assert!(
        place(&|h| matches!(h, Heard::Commit(text, _) if text == "한"))
            < place(&|h| *h == Heard::Press),
        "{order:?}"
    );
    // An accent waiting is typed by itself.
    c.key(HANGUL);
    wait_for("German", || (c.state().language == "de").then_some(()));
    c.key(ACUTE_DE);
    preedit(&w, "´");
    c.click();
    committed(&w, "한´");
}

/// Firefox enables its text input again as a button is let go, and commits that with what it says
/// of the first letter composed.
#[test]
fn a_word_begun_after_the_field_was_enabled_anew_stays() {
    let c = Compositor::new("1280x800")
        .args(&["--physical-keyboard"])
        .languages("ko")
        .start();
    let w = TestWindow::open_typing_as(&c.wayland, "test.typing", 0xff202020, Typing::Telling);
    wait_for("text input entered", || {
        w.text.entered.load(Ordering::Relaxed).then_some(())
    });
    c.wait_still();
    w.ask_now(Ask::EnableUncommitted);
    for (code, shown) in HAN.into_iter().zip(["ㅎ", "하", "한"]) {
        c.key(code);
        preedit(&w, shown);
        w.caught_up();
    }
    c.key(SPACE);
    committed(&w, "한");
}

/// GTK enables again as it hears of a click, by which time a word may have begun.
#[test]
fn a_word_begun_before_the_app_answered_the_click_goes_on() {
    let (c, w) = typing("ko");
    c.pointer_to((0.5, 0.4));
    types(&c, &HAN);
    preedit(&w, "한");
    c.click();
    committed(&w, "한");
    c.key(HAN[0]);
    preedit(&w, "ㅎ");
    for _ in 0..2 {
        w.ask_now(Ask::Enable);
        w.caught_up();
    }
    types(&c, &HAN[1..]);
    preedit(&w, "한");
    c.key(SPACE);
    committed(&w, "한한");
}

/// kitty takes no text once the keyboard left it.
#[test]
fn the_word_comes_before_the_keyboard_leaves() {
    let (c, w) = typing("ko");
    types(&c, &HAN);
    preedit(&w, "한");
    let _other = c.window("test.other");
    let order = wait_for("the keyboard gone", || {
        let heard = w.text.heard.lock().unwrap().clone();
        heard.contains(&Heard::Left).then_some(heard)
    });
    let last = order.iter().rposition(|h| *h == Heard::Left).unwrap();
    assert!(
        matches!(&order[last - 1], Heard::Commit(text, _) if text == "한"),
        "{order:?}"
    );
}

#[test]
fn a_language_switch_ends_the_word() {
    let (c, w) = typing("ko, en");
    types(&c, &HAN);
    preedit(&w, "한");
    c.key(HANGUL);
    committed(&w, "한");
}

#[test]
fn the_lock_ends_the_word_where_it_was() {
    let (c, w) = typing("ko");
    types(&c, &HAN);
    preedit(&w, "한");
    c.action(Action::Lock);
    wait_for("locked", || c.state().locked.then_some(()));
    committed(&w, "한");
}

#[test]
fn going_home_ends_the_word_where_it_was() {
    let (c, w) = typing("ko");
    types(&c, &HAN);
    preedit(&w, "한");
    c.action(Action::Home);
    committed(&w, "한");
}

/// The app goes to another field as it hears ⌫, with the Hanja chosen still to come.
#[test]
fn hanja_does_not_come_to_another_field() {
    let (c, w) = typing("ko");
    // 한국, the first syllable typed already.
    types(&c, &[G, 37, S, R, N, R]);
    preedit(&w, "국");
    c.key(HANJA);
    wait_for("the list", || c.state().hanja);
    let plain = (ContentHint::None, ContentPurpose::Normal);
    w.ask_now(Ask::Field(Moment::Key, plain));
    let field = w.text.states.load(Ordering::Relaxed) + 1;
    c.key(ENTER);
    wait_for("the other field", || {
        (w.text.states.load(Ordering::Relaxed) == field).then_some(())
    });
    types(&c, &[R, SPACE]);
    let heard = wait_for("what is typed there", || {
        let heard = w.text.heard.lock().unwrap().clone();
        let there = |h: &Heard| *h == Heard::Commit("ㄱ".into(), field);
        heard.iter().any(there).then_some(heard)
    });
    for h in heard {
        if let Heard::Commit(text, state) = h {
            assert!(state < field || text == "ㄱ", "{text} in the other field");
        }
    }
}

/// The dead key on the 60% keyboard is as the hardware's, and the keys of a method without a board
/// of its own show what it makes.
#[test]
fn the_on_screen_keyboard_goes_the_same_way() {
    let c = Compositor::new("952x1520").languages("am, de, ta").start();
    let w = TestWindow::open_typing(&c.wayland, "test.typing", 0xff202020);
    wait_for("the keyboard", || c.state().osk.then_some(()));
    c.wait_still();
    c.keep("osk-am");
    // s, then e.
    c.tap(keys::at(2, 3.25));
    preedit(&w, "ስ");
    c.tap(keys::at(1, 4.0));
    preedit(&w, "ሰ");
    c.action(Action::NextLanguage);
    committed(&w, "ሰ");
    c.wait_still();
    c.keep("osk-de");
    c.tap(keys::at(0, 12.5));
    preedit(&w, "´");
    c.tap(keys::at(1, 4.0));
    committed(&w, "ሰé");
    c.action(Action::NextLanguage);
    c.wait_still();
    c.keep("osk-ta");
    c.tap(keys::at(2, 7.25));
    preedit(&w, "க");
}

/// Qt says both in one commit as it goes from one field to the next.
#[test]
fn a_field_disabled_and_enabled_at_once_does_not_get_the_word() {
    let (c, w) = typing("ko");
    types(&c, &HAN);
    preedit(&w, "한");
    let states = w.text.states.load(Ordering::Relaxed);
    w.ask_now(Ask::Say(
        Input::First,
        Box::new(|ti| {
            ti.disable();
            ti.enable();
            ti.commit();
        }),
    ));
    assert_eq!(w.text.states.load(Ordering::Relaxed), states);
    w.caught_up();
    types(&c, &[R, SPACE]);
    wait_for("ㄱ typed", || {
        let committed = w.text.committed.lock().unwrap();
        committed.ends_with('ㄱ').then_some(())
    });
    assert_eq!(*w.text.committed.lock().unwrap(), "ㄱ");
}

/// Sent before the app heard that the focus went.
#[test]
fn what_a_text_input_says_without_the_focus_does_not_wait_for_it() {
    let c = Compositor::new("1280x800")
        .args(&["--physical-keyboard"])
        .languages("ko")
        .start();
    let w = TestWindow::open_typing_as(&c.wayland, "test.typing", 0xff202020, Typing::Once);
    let enabled = |app: &str| {
        let told = c.state().text_input;
        told.filter(|t| t.app_id.as_deref() == Some(app))
            .map(|t| t.enabled)
    };
    wait_for("the field", || {
        (enabled("test.typing") == Some(true)).then_some(())
    });
    let other = c.window("test.other");
    wait_for("the focus gone", || enabled("test.other"));
    for commits in [true, false] {
        w.ask_now(Ask::Say(
            Input::First,
            Box::new(move |ti| {
                ti.enable();
                if commits {
                    ti.commit();
                }
            }),
        ));
    }
    w.caught_up();
    drop(other);
    let told = wait_for("the focus back", || enabled("test.typing"));
    assert!(!told, "enabled before the focus came");
    w.ask_now(Ask::Say(Input::First, Box::new(|ti| ti.commit())));
    w.caught_up();
    assert_eq!(enabled("test.typing"), Some(false), "a commit of nothing");
}

fn locked(password: &'static str, config: &str) -> (Compositor, TestWindow) {
    let c = Compositor::new("952x1520")
        .args(&["--physical-keyboard"])
        .envs(&[("SUBLINE_TEST_PASSWORD", Path::new(password))])
        .config(config)
        .languages("de")
        .start();
    let w = TestWindow::open_typing(&c.wayland, "test.typing", 0xff202020);
    wait_for("text input entered", || {
        w.text.entered.load(Ordering::Relaxed).then_some(())
    });
    c.action(Action::Lock);
    wait_for("locked", || {
        let s = c.state();
        (s.locked && s.power.lock == "locked").then_some(())
    });
    (c, w)
}

#[test]
fn no_app_has_the_text_focus_behind_the_lock() {
    let (c, _w) = locked("a", "version = 1\n");
    assert!(c.state().text_input.is_none());
}

#[test]
fn an_accent_begun_on_the_lock_does_not_reach_the_app_behind_it() {
    let (c, w) = locked("a", "version = 1\n");
    c.key(ACUTE_DE);
    c.send(Request::Power(PowerHook::Unlock));
    wait_for("unlocked", || (!c.state().locked).then_some(()));
    c.wait_still();
    types(&c, &[ACUTE_DE, E]);
    wait_for("é typed", || {
        let committed = w.text.committed.lock().unwrap();
        committed.ends_with('é').then_some(())
    });
    assert_eq!(*w.text.committed.lock().unwrap(), "é");
}

#[test]
fn an_accent_goes_with_the_panel_it_was_begun_on() {
    let (c, _w) = locked("ea", "version = 1\n[lock]\npanel_idle = 10\n");
    types(&c, &[A, ACUTE_DE]);
    c.send(Request::Power(PowerHook::Advance { ms: 11_000 }));
    assert_eq!(c.state().power.unlock.as_deref(), Some("locked"));
    types(&c, &[E, A, ENTER]);
    wait_for("unlocked", || (!c.state().locked).then_some(()));
}

#[test]
fn caps_lock_made_a_compose_key_composes() {
    let c = Compositor::new("1280x800")
        .args(&["--physical-keyboard"])
        .config("version = 1\n[keyboard]\nlanguages = \"en\"\nxkb_options = \"compose:caps\"\n")
        .start();
    let w = TestWindow::open_typing(&c.wayland, "test.typing", 0xff202020);
    wait_for("text input entered", || {
        w.text.entered.load(Ordering::Relaxed).then_some(())
    });
    c.wait_still();
    types(&c, &[CAPS, APOSTROPHE, E]);
    committed(&w, "é");
}
