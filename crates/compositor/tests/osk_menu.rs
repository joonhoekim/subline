//! The on-screen keyboard's menu: 한/영 held opens it over the keys, its rows turn the
//! keyboard's settings, and anything else closes it.

mod common;

use std::{path::Path, sync::atomic::Ordering};

use common::{Compositor, client::TestWindow, keys, wait_for};
use subline_ipc::{Action, ControlHit, ShellState};
use subline_osk_layout::Layer;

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
    let ControlHit { rect, .. } = s.osk_menu.iter().find(|r| r.name == name).unwrap_or_else(|| panic!("no {name} in {:?}", s.osk_menu));
    ((rect[0] + rect[2] / 2) as f64 / 952.0, (rect[1] + rect[3] / 2) as f64 / 1520.0)
}

fn names(s: &ShellState) -> Vec<&str> {
    s.osk_menu.iter().map(|r| r.name.as_str()).collect()
}

#[test]
fn hangul_held_opens_the_menu_and_its_rows_turn_the_settings() {
    let compositor = Compositor::start_configured("952x1520", 0, "version = 1\n[keyboard]\nstyle_portrait = \"mobile\"\n");
    let w = TestWindow::open_typing(&compositor.wayland, "test.typing", 0xff202020);
    wait_for("text input entered", || w.text.entered.load(Ordering::Relaxed).then_some(()));
    up(&compositor);
    let hangul = compositor.state().osk_hangul;
    hold(&compositor, keys::mobile(Layer::Hangul, "한/영"));
    let s = wait_for("the menu open", || Some(compositor.state()).filter(|s| !s.osk_menu.is_empty()));
    assert_eq!(names(&s), ["mobile", "key-sound", "key-haptics", "skin", "settings"]);
    assert_eq!(s.osk_hangul, hangul, "held, 한/영 does not switch");
    let rows: Vec<i32> = s.osk_menu.iter().map(|r| r.rect[1] + r.rect[3]).collect();
    assert!(rows.iter().all(|&bottom| bottom <= 1520 - 35 - 250), "over the keys: {rows:?}");

    compositor.tap(row(&s, "key-haptics"));
    wait_for("key vibration off", || compositor.config_text().contains("keys = false").then_some(()));
    hold(&compositor, keys::mobile(Layer::Hangul, "한/영"));
    let s = wait_for("open again", || Some(compositor.state()).filter(|s| !s.osk_menu.is_empty()));
    compositor.tap(row(&s, "key-sound"));
    wait_for("key sound on", || compositor.config_text().contains("sound = true").then_some(()));

    // The skin row goes on to the next skin, for this look.
    let skins = compositor.dir().join("subline/osk-skin");
    std::fs::create_dir_all(&skins).unwrap();
    std::fs::write(skins.join("mint.toml"), "version = 1\n[colors.keyboard]\nkey = \"#2a3b36\"\n").unwrap();
    hold(&compositor, keys::mobile(Layer::Hangul, "한/영"));
    let s = wait_for("open again", || Some(compositor.state()).filter(|s| !s.osk_menu.is_empty()));
    compositor.tap(row(&s, "skin"));
    wait_for("mint for the default look", || compositor.config_text().contains("[look.default]\nkeyboard = \"mint\"").then_some(()));
    assert!(compositor.state().osk_menu.is_empty(), "a row closes it");

    // A tap elsewhere closes it and types nothing.
    hold(&compositor, keys::mobile(Layer::Hangul, "한/영"));
    wait_for("open again", || (!compositor.state().osk_menu.is_empty()).then_some(()));
    compositor.tap(keys::mobile_char(Layer::Hangul, 'q'));
    wait_for("closed", || compositor.state().osk_menu.is_empty().then_some(()));
    assert_eq!(*w.text.preedit.lock().unwrap(), "", "the tap that closes it types nothing");

    // The board for the way the display is held.
    hold(&compositor, keys::mobile(Layer::Hangul, "한/영"));
    let s = wait_for("open again", || Some(compositor.state()).filter(|s| !s.osk_menu.is_empty()));
    compositor.tap(row(&s, "mobile"));
    wait_for("the full board in portrait", || compositor.config_text().contains("style_portrait = \"full\"").then_some(()));
    compositor.wait_still();
    compositor.tap(keys::letter('q'));
    wait_for("ㅂ on the full board", || (*w.text.preedit.lock().unwrap() == "ㅂ").then_some(()));
}

#[test]
fn abc_held_on_a_symbol_page_opens_it_too() {
    let compositor = Compositor::start_configured("952x1520", 0, "version = 1\n[keyboard]\nstyle_portrait = \"mobile\"\n");
    let _w = TestWindow::open_typing(&compositor.wayland, "test.typing", 0xff202020);
    up(&compositor);
    compositor.tap(keys::mobile(Layer::Hangul, "123"));
    hold(&compositor, keys::mobile(Layer::Symbols, "ABC"));
    wait_for("the menu open", || (!compositor.state().osk_menu.is_empty()).then_some(()));
}

#[test]
fn behind_the_lock_the_menu_does_not_open_the_settings_app() {
    let compositor = Compositor::start_custom("952x1520", 0, &[], &[("SUBLINE_TEST_PASSWORD", Path::new("qwe"))], None);
    compositor.action(Action::Lock);
    wait_for("locked", || compositor.state().locked.then_some(()));
    compositor.tap((0.5, 0.45));
    up(&compositor);
    hold(&compositor, keys::key(Layer::Latin, "한/영"));
    let s = wait_for("the menu open", || Some(compositor.state()).filter(|s| !s.osk_menu.is_empty()));
    assert_eq!(names(&s), ["mobile", "key-sound", "key-haptics", "skin"]);
}
