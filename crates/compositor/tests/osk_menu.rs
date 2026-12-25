//! The on-screen keyboard's menu: the language key held opens it over the keys, its rows choose
//! the input language or open the settings, and anything else closes it.

mod common;

use std::{path::Path, sync::atomic::Ordering};

use common::{Compositor, client::TestWindow, keys, wait_for};
use subline_ipc::{Action, ControlHit, ShellState};

fn up(compositor: &Compositor) {
    wait_for("keyboard up", || compositor.state().osk.then_some(()));
    compositor.wait_still();
}

/// Holds `at` until the long press fires, then lifts there.
fn hold(compositor: &Compositor, at: (f64, f64)) {
    compositor.replay_events(&[(0, 0, "down", at)]);
    compositor.wait_held();
    compositor.replay_events(&[(700_000, 0, "up", at)]);
}

fn row(s: &ShellState, name: &str) -> (f64, f64) {
    let ControlHit { rect, .. } = s
        .osk_menu
        .iter()
        .find(|r| r.name == name)
        .unwrap_or_else(|| panic!("no {name} in {:?}", s.osk_menu));
    (
        (rect[0] + rect[2] / 2) as f64 / 952.0,
        (rect[1] + rect[3] / 2) as f64 / 1520.0,
    )
}

fn names(s: &ShellState) -> Vec<&str> {
    s.osk_menu.iter().map(|r| r.name.as_str()).collect()
}

#[test]
fn the_language_key_held_opens_the_languages_and_the_settings() {
    let compositor = Compositor::korean("952x1520")
        .config("version = 1\n[keyboard]\nstyle_portrait = \"mobile\"\n")
        .start();
    let w = TestWindow::open_typing(&compositor.wayland, "test.typing", 0xff202020);
    wait_for("text input entered", || {
        w.text.entered.load(Ordering::Relaxed).then_some(())
    });
    up(&compositor);
    assert!(compositor.state().language == "ko");
    hold(&compositor, keys::mobile(keys::Layer::Hangul, "한/영"));
    let s = wait_for("the menu open", || {
        Some(compositor.state()).filter(|s| !s.osk_menu.is_empty())
    });
    assert_eq!(
        names(&s),
        ["language:ko", "language:en", "symbols", "settings"]
    );
    assert!(s.language == "ko", "held, the language key does not switch");
    let rows: Vec<i32> = s.osk_menu.iter().map(|r| r.rect[1] + r.rect[3]).collect();
    assert!(
        rows.iter().all(|&bottom| bottom <= 1520 - 35 - 250),
        "over the keys: {rows:?}"
    );

    compositor.tap(row(&s, "language:en"));
    wait_for("Latin", || {
        (compositor.state().language != "ko").then_some(())
    });
    assert!(compositor.state().osk_menu.is_empty(), "a row closes it");
    compositor.wait_still();
    compositor.tap(keys::mobile_char(keys::Layer::Latin, 'q'));
    wait_for("q", || {
        w.text
            .committed
            .lock()
            .unwrap()
            .ends_with('q')
            .then_some(())
    });

    // The one in use does nothing; a tap elsewhere closes it and types nothing.
    hold(&compositor, keys::mobile(keys::Layer::Latin, "한/영"));
    let s = wait_for("open again", || {
        Some(compositor.state()).filter(|s| !s.osk_menu.is_empty())
    });
    compositor.tap(row(&s, "language:en"));
    wait_for("closed", || {
        compositor.state().osk_menu.is_empty().then_some(())
    });
    assert!(compositor.state().language != "ko");
    hold(&compositor, keys::mobile(keys::Layer::Latin, "한/영"));
    wait_for("open again", || {
        (!compositor.state().osk_menu.is_empty()).then_some(())
    });
    let typed = w.text.committed.lock().unwrap().clone();
    compositor.tap(keys::mobile_char(keys::Layer::Latin, 'w'));
    wait_for("closed", || {
        compositor.state().osk_menu.is_empty().then_some(())
    });
    compositor.wait_still();
    assert_eq!(
        *w.text.committed.lock().unwrap(),
        typed,
        "the tap that closes it types nothing"
    );

    // A tap still switches.
    compositor.tap(keys::mobile(keys::Layer::Latin, "한/영"));
    wait_for("Hangul", || {
        (compositor.state().language == "ko").then_some(())
    });
}

#[test]
fn the_menu_has_hanja_while_there_is_hangul_to_convert() {
    let compositor = Compositor::korean("952x1520")
        .config("version = 1\n[keyboard]\nstyle_portrait = \"mobile\"\n")
        .start();
    let w = TestWindow::open_typing(&compositor.wayland, "test.typing", 0xff202020);
    up(&compositor);
    for jamo in ['g', 'k', 's'] {
        compositor.tap(keys::mobile_char(keys::Layer::Hangul, jamo));
    }
    wait_for("한", || {
        (*w.text.preedit.lock().unwrap() == "한").then_some(())
    });
    hold(&compositor, keys::mobile(keys::Layer::Hangul, "한/영"));
    let s = wait_for("the menu open", || {
        Some(compositor.state()).filter(|s| !s.osk_menu.is_empty())
    });
    assert_eq!(
        names(&s),
        ["language:ko", "language:en", "hanja", "symbols", "settings"]
    );
    compositor.tap(row(&s, "hanja"));
    let list = wait_for("the Hanja", || compositor.state().hanja);
    compositor.tap_rect(list.rows[0].rect);
    wait_for("typed", || {
        (*w.text.committed.lock().unwrap() == list.rows[0].text).then_some(())
    });
}

#[test]
fn abc_held_on_a_symbol_page_opens_it_too() {
    let compositor = Compositor::korean("952x1520")
        .config("version = 1\n[keyboard]\nstyle_portrait = \"mobile\"\n")
        .start();
    let _w = TestWindow::open_typing(&compositor.wayland, "test.typing", 0xff202020);
    up(&compositor);
    compositor.tap(keys::mobile(keys::Layer::Hangul, "123"));
    hold(&compositor, keys::mobile(keys::Layer::Symbols, "ABC"));
    wait_for("the menu open", || {
        (!compositor.state().osk_menu.is_empty()).then_some(())
    });
}

#[test]
fn behind_the_lock_there_is_no_menu() {
    let compositor = Compositor::korean("952x1520")
        .envs(&[("SUBLINE_TEST_PASSWORD", Path::new("qwe"))])
        .start();
    compositor.action(Action::Lock);
    wait_for("locked", || compositor.state().locked.then_some(()));
    compositor.tap((0.5, 0.45));
    up(&compositor);
    hold(&compositor, keys::key(keys::Layer::Latin, "한/영"));
    compositor.wait_still();
    let s = compositor.state();
    assert!(
        s.osk_menu.is_empty(),
        "no input language to choose, nor the settings app"
    );
    assert!(s.language != "ko");
}
