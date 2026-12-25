//! The input languages: the list, going from one to another, and the layout each brings along.

mod common;

use std::{path::Path, sync::atomic::Ordering};

use common::{Compositor, client::TestWindow, keys, shell::TestLock, wait_for};
use subline_ipc::{Action, Request, ShellState, View};

const CAPS: u32 = 58;
const CTRL: u32 = 29;
const ENTER: u32 = 28;
const ESC: u32 = 1;
const HANGUL: u32 = 122;
const LEFT_SHIFT: u32 = 42;
const RIGHT_SHIFT: u32 = 54;
const RIGHT_ALT: u32 = 100;
const SUPER: u32 = 125;
const A: u32 = 30;
/// п on a Russian layout.
const G: u32 = 34;
const Q: u32 = 16;
const V: u32 = 47;
const X: u32 = 45;
const Y: u32 = 21;

fn list(c: &Compositor) -> Vec<String> {
    c.state().languages
}

fn now(c: &Compositor, id: &str) {
    wait_for(id, || (c.state().language == id).then_some(()));
}

/// A window that takes keys and no composed text.
fn plain(c: &Compositor) -> TestWindow {
    let w = TestWindow::open(&c.wayland, "test.plain", 0xff202020);
    wait_for("the window has the keys", || {
        c.key(LEFT_SHIFT);
        (!w.text.keys.lock().unwrap().is_empty()).then_some(())
    });
    c.wait_still();
    w
}

fn typed(w: &TestWindow, want: &str) {
    let mut now = String::new();
    wait_for(want, || {
        now.clone_from(&w.text.typed.lock().unwrap());
        (now == want).then_some(())
    });
}

fn group(w: &TestWindow, want: u32) {
    wait_for(&format!("layout {want}"), || {
        (w.text.group.load(Ordering::Relaxed) == want).then_some(())
    });
}

#[test]
fn an_empty_setting_takes_the_list_from_the_system() {
    let c = Compositor::start("1280x800");
    assert_eq!(list(&c), ["en"], "what the tests' environment gives");
    let c = Compositor::new("1280x800")
        .envs(&[("LC_ALL", Path::new("ko_KR.UTF-8"))])
        .start();
    assert_eq!(list(&c), ["ko", "en"]);
    assert_eq!(c.state().language, "ko", "the first to begin with");
    let c = Compositor::new("1280x800")
        .envs(&[
            ("LC_ALL", Path::new("de_DE.UTF-8")),
            ("XKB_DEFAULT_LAYOUT", Path::new("de")),
        ])
        .start();
    assert_eq!(list(&c), ["de"], "it types Latin letters itself");
    c.configure("version = 1\n[keyboard]\nlanguages = \"ru, ko\"\n");
    assert_eq!(list(&c), ["ru", "ko", "en"], "read at once, with English");
}

#[test]
fn each_language_brings_its_layout_and_leaves_the_locks_and_held_keys() {
    let c = Compositor::new("1280x800").languages("en, ru, ko").start();
    let w = plain(&c);
    c.key(G);
    typed(&w, "g");
    c.key(CAPS);
    c.key(G);
    typed(&w, "gG");
    let locked = w.text.locked.load(Ordering::Relaxed);
    assert_ne!(locked, 0, "Caps Lock");

    c.key_set(X, true);
    wait_for("x down", || {
        w.text
            .keys
            .lock()
            .unwrap()
            .contains(&(X, true))
            .then_some(())
    });
    c.keys(&[SUPER, LEFT_SHIFT, 57]);
    now(&c, "ru");
    group(&w, 1);
    assert_eq!(w.text.locked.load(Ordering::Relaxed), locked);
    assert!(
        !w.text.keys.lock().unwrap().contains(&(X, false)),
        "held on"
    );
    c.key_set(X, false);
    wait_for("x up", || {
        w.text
            .keys
            .lock()
            .unwrap()
            .contains(&(X, false))
            .then_some(())
    });
    c.key(G);
    typed(&w, "gGX\u{41f}");
    c.key(CAPS);
    c.key(G);
    typed(&w, "gGX\u{41f}\u{43f}");

    // Korean and English share a layout: apps are told nothing between them.
    c.action(Action::NextLanguage);
    now(&c, "ko");
    group(&w, 0);
    let told = w.text.groups_told.load(Ordering::Relaxed);
    c.action(Action::NextLanguage);
    now(&c, "en");
    c.key(G);
    typed(&w, "gGX\u{41f}\u{43f}g");
    assert_eq!(w.text.groups_told.load(Ordering::Relaxed), told);
}

#[test]
fn a_new_list_keeps_the_locks_and_the_language() {
    let c = Compositor::new("1280x800")
        .config("version = 1\n[keyboard]\nlanguages = \"en, ru\"\n")
        .start();
    let w = plain(&c);
    c.key(CAPS);
    c.action(Action::NextLanguage);
    now(&c, "ru");
    c.key(G);
    typed(&w, "\u{41f}");
    c.configure("version = 1\n[keyboard]\nlanguages = \"de, en, ru\"\n");
    group(&w, 2);
    assert_eq!(c.state().language, "ru");
    c.key(G);
    typed(&w, "\u{41f}\u{41f}");
}

#[test]
fn a_layout_an_xkb_option_switches_to_brings_its_language() {
    let c = Compositor::new("1280x800")
        .config(
            "version = 1\n[keyboard]\nlanguages = \"en, ru\"\nxkb_options = \"grp:shifts_toggle\"\n",
        )
        .start();
    let w = plain(&c);
    c.keys(&[LEFT_SHIFT, RIGHT_SHIFT]);
    now(&c, "ru");
    c.key(G);
    typed(&w, "\u{43f}");
    c.keys(&[LEFT_SHIFT, RIGHT_SHIFT]);
    now(&c, "en");
    c.key(G);
    typed(&w, "\u{43f}g");

    // One held for as long as its key is does not.
    c.configure("version = 1\n[keyboard]\nlanguages = \"en, ru\"\nxkb_options = \"grp:switch\"\n");
    c.key_set(RIGHT_ALT, true);
    c.key(G);
    typed(&w, "\u{43f}g\u{43f}");
    assert_eq!(c.state().language, "en");
    c.key_set(RIGHT_ALT, false);
    c.key(G);
    typed(&w, "\u{43f}g\u{43f}g");
}

#[test]
fn right_alt_switches_languages_unless_a_layout_has_altgr_there() {
    let c = Compositor::new("1280x800").languages("ko, de").start();
    let w = plain(&c);
    c.action(Action::NextLanguage);
    now(&c, "de");
    c.keys(&[RIGHT_ALT, Q]);
    typed(&w, "@");
    assert_eq!(c.state().language, "de");

    // Asked for all the same, it does so whichever layout is in use.
    c.configure("version = 1\n[keyboard]\nright_alt_language = \"on\"\n");
    for id in ["ko", "de", "ko"] {
        c.key(RIGHT_ALT);
        now(&c, id);
    }

    let c = Compositor::korean("1280x800").start();
    c.key(RIGHT_ALT);
    now(&c, "en");
    c.configure("version = 1\n[keyboard]\nright_alt_language = \"off\"\n");
    c.key(RIGHT_ALT);
    c.wait_still();
    assert_eq!(c.state().language, "en");
}

#[test]
fn the_language_key_goes_between_the_last_two() {
    let c = Compositor::new("1280x800").languages("ko, en, ru").start();
    let _w = plain(&c);
    c.key(HANGUL);
    now(&c, "en");
    c.key(HANGUL);
    now(&c, "ko");
    c.send(Request::Language("ru".into()));
    now(&c, "ru");
    for id in ["ko", "ru", "ko"] {
        c.key(HANGUL);
        now(&c, id);
    }
    assert_eq!(
        c.reply(Request::Language("fr".into())),
        Err("no input language \"fr\" here: ko, en, ru".into())
    );
    assert_eq!(c.state().language, "ko");
}

#[test]
fn shortcuts_are_the_latin_letters_of_their_keys_in_any_language() {
    let c = Compositor::new("1280x800")
        .config("version = 1\n[keys.bind]\n\"Mod+Y\" = \"control-center\"\n")
        .languages("ru, en")
        .start();
    c.keys(&[SUPER, Y]);
    wait_for("Mod+Y", || c.state().control_center.then_some(()));
    c.keys(&[SUPER, Y]);
    wait_for("and again", || (!c.state().control_center).then_some(()));

    // Home's search takes the letters as they are, and Ctrl+A, Ctrl+X by their keys.
    if c.state().view != View::Home {
        c.action(Action::Home);
    }
    c.key(G);
    c.wait_still();
    let written = c.screenshot();
    c.keys(&[CTRL, A]);
    c.keys(&[CTRL, X]);
    wait_for("the letter cut", || {
        c.wait_still();
        (!c.screenshot().same(&written)).then_some(())
    });
    c.keys(&[CTRL, V]);
    wait_for("and pasted", || {
        c.wait_still();
        c.screenshot().same(&written).then_some(())
    });
    c.key(ESC);
}

#[test]
fn the_keyboard_types_the_layouts_letters_where_only_keys_go() {
    let c = Compositor::new("952x1520").languages("ru, en").start();
    let w = plain(&c);
    c.action(Action::ToggleKeyboard);
    wait_for("keyboard up", || c.state().osk.then_some(()));
    c.wait_still();
    c.keep("osk-ru");
    c.send(Request::Language("en".into()));
    c.wait_still();
    c.tap(keys::letter('g'));
    typed(&w, "g");
    c.tap(keys::key(keys::Layer::Latin, "\u{d55c}/\u{c601}"));
    now(&c, "ru");
    c.wait_still();
    c.tap(keys::letter('g'));
    typed(&w, "g\u{43f}");
}

fn press_language(c: &Compositor) {
    let (_, x, w) = wait_for("the language on the top bar", || {
        let spots = c.state().displays[0].top_bar_spots.clone();
        spots.into_iter().find(|(name, ..)| name == "language")
    });
    let [px, py] = c.outputs().pointer;
    c.pointer_by(x as f64 + w as f64 / 2.0 - px, 16.0 - py);
    c.click();
}

#[test]
fn the_top_bar_shows_the_language_where_there_are_several() {
    let marks = |s: &ShellState| -> Vec<String> {
        let marks = s.status.iter().filter(|n| n.starts_with("language:"));
        marks.cloned().collect()
    };
    let c = Compositor::start("1280x800");
    c.wait_still();
    assert!(
        marks(&c.state()).is_empty(),
        "one language: nothing to tell"
    );

    let c = Compositor::korean("1280x800").start();
    c.wait_still();
    let shown = c.state().osd_shown;
    assert_eq!(marks(&c.state()), ["language:\u{d55c}"]);
    let spots = c.state().displays[0].top_bar_spots.clone();
    c.keep("top-bar-ko");
    press_language(&c);
    now(&c, "en");
    c.wait_still();
    assert_eq!(marks(&c.state()), ["language:A"]);
    assert_eq!(
        c.state().displays[0].top_bar_spots,
        spots,
        "what is beside it stays where it was"
    );
    assert_eq!(c.state().osd_shown, shown, "of two, the bar tells enough");

    c.configure("version = 1\n[keyboard]\nlanguages = \"ko, en, en@us(dvorak)\"\n");
    c.action(Action::NextLanguage);
    now(&c, "en@us(dvorak)");
    wait_for("the OSD", || {
        (c.state().osd.as_deref() == Some("language")).then_some(())
    });
    if std::env::var_os("SUBLINE_CHECK_SHOTS").is_some() {
        // It has faded in by then, and stays longer.
        std::thread::sleep(std::time::Duration::from_millis(250));
    }
    c.keep("osd-language");
    assert_eq!(
        marks(&c.state()),
        ["language:A us(dvorak)"],
        "told from the other English"
    );
}

#[test]
fn behind_the_lock_the_language_key_goes_through_the_layouts() {
    let start = |password: &'static str| {
        let c = Compositor::new("952x1520")
            .args(&["--physical-keyboard"])
            .envs(&[("SUBLINE_TEST_PASSWORD", Path::new(password))])
            .languages("ko, ru, en")
            .start();
        c.action(Action::Lock);
        wait_for("locked", || {
            let s = c.state();
            (s.locked && s.power.lock == "locked").then_some(())
        });
        c
    };
    let c = start("\u{43f}");
    assert_eq!(c.state().language, "en", "no method composes a password");
    c.key(HANGUL);
    now(&c, "ru");
    c.key(G);
    c.keep_still("lock-ru");
    c.wait_still();
    // Its name at the end of the password's label is a button too.
    c.tap((0.91, 0.41));
    now(&c, "en");
    c.key(HANGUL);
    now(&c, "ru");
    c.key(ENTER);
    wait_for("unlocked", || (!c.state().locked).then_some(()));
    assert_eq!(c.state().language, "ko", "as before the lock");
    c.key(HANGUL);
    now(&c, "ru");
}

#[test]
fn behind_a_clients_lock_the_language_key_is_the_shells() {
    let c = Compositor::new("952x1520")
        .args(&["--physical-keyboard"])
        .languages("ko, ru")
        .start();
    let lock = TestLock::lock(&c.wayland, 0xff00ff00);
    wait_for("the lock has the keys", || {
        lock.input
            .keyboard_entered
            .load(Ordering::Relaxed)
            .then_some(())
    });
    c.key(HANGUL);
    now(&c, "ru");
    c.key(G);
    wait_for("the letter's key", || {
        (*lock.input.keys.lock().unwrap() == [(G, true), (G, false)]).then_some(())
    });
}

#[test]
fn the_login_screen_goes_by_the_system_not_by_the_settings() {
    let c = Compositor::new("952x1520")
        .args(&["--greeter"])
        .envs(&[
            ("LC_ALL", Path::new("ru_RU.UTF-8")),
            ("XKB_DEFAULT_LAYOUT", Path::new("us,ru")),
        ])
        .languages("ko, de")
        .start();
    assert_eq!(list(&c), ["ru", "en"]);
    now(&c, "en");
    c.keep_still("greeter-en");
    c.key(HANGUL);
    now(&c, "ru");
    c.keep_still("greeter-ru");
}
