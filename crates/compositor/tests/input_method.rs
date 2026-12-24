//! An outside input method (input-method-v2, as fcitx5) composing for an app's text input
//! (text-input-v3): who owns text input, its keyboard grab, its popup, the virtual keyboard.

mod common;

use std::sync::atomic::Ordering;

use subline_ipc::Action;

use common::{
    Compositor,
    client::{Ask, ContentHint, ContentPurpose, Input, Moment, TestWindow},
    input_method::{Grabbed, InputMethod, Told},
    wait_for,
};

const G: u32 = 34;
const A: u32 = 30;
const D: u32 = 32;
const SUPER: u32 = 125;
const CTRL: u32 = 29;
const CTRL_MASK: u32 = 4;

fn typing(config: &str) -> (Compositor, TestWindow) {
    let compositor = Compositor::korean("1280x800").config(config).start();
    let w = TestWindow::open_typing(&compositor.wayland, "test.typing", 0xff202020);
    wait_for("text input entered", || {
        w.text.entered.load(Ordering::Relaxed).then_some(())
    });
    compositor.wait_still();
    (compositor, w)
}

fn active(compositor: &Compositor) -> InputMethod {
    let im = InputMethod::connect(&compositor.wayland);
    wait_for("input method activated", || {
        im.log.active.load(Ordering::Relaxed).then_some(())
    });
    wait_for("the grab's keymap", || {
        (im.log.keymaps.load(Ordering::Relaxed) > 0).then_some(())
    });
    im
}

#[test]
fn the_input_method_takes_the_keys_and_composes_for_the_app() {
    let (compositor, w) = typing("version = 1\n");
    let im = active(&compositor);

    compositor.key_once(G);
    wait_for("g in the grab", || {
        (*im.log.keys.lock().unwrap() == [(G, true), (G, false)]).then_some(())
    });
    assert!(
        w.text.keys.lock().unwrap().is_empty(),
        "the app heard no key"
    );
    assert_eq!(
        *w.text.preedit.lock().unwrap(),
        "",
        "the built-in composition stayed out"
    );

    im.text(None, Some("ㅎ"));
    wait_for("preedit ㅎ", || {
        (*w.text.preedit.lock().unwrap() == "ㅎ").then_some(())
    });
    im.text(Some("한"), None);
    wait_for("한 committed", || {
        (*w.text.committed.lock().unwrap() == "한").then_some(())
    });
    assert_eq!(*w.text.preedit.lock().unwrap(), "");

    // What the input method does not compose it gives back through a virtual keyboard.
    im.forward(A, true);
    im.forward(A, false);
    wait_for("a in the app", || {
        (*w.text.keys.lock().unwrap() == [(A, true), (A, false)]).then_some(())
    });
}

#[test]
fn a_modifier_held_as_the_grab_goes_is_let_go_in_the_app() {
    let (compositor, w) = typing("version = 1\n");
    let im = active(&compositor);
    compositor.key_set(CTRL, true);
    wait_for("ctrl in the grab", || {
        im.log
            .keys
            .lock()
            .unwrap()
            .contains(&(CTRL, true))
            .then_some(())
    });
    im.forward(CTRL, true);
    wait_for("ctrl in the app", || {
        (w.text.mods.load(Ordering::Relaxed) & CTRL_MASK != 0).then_some(())
    });

    im.ungrab();
    wait_for("g past the grab", || {
        compositor.key_once(G);
        std::thread::sleep(std::time::Duration::from_millis(50));
        w.text
            .keys
            .lock()
            .unwrap()
            .contains(&(G, false))
            .then_some(())
    });
    compositor.key_set(CTRL, false);
    wait_for("ctrl let go in the app", || {
        (w.text.mods.load(Ordering::Relaxed) & CTRL_MASK == 0).then_some(())
    });
}

#[test]
fn shortcuts_come_before_the_grab() {
    let (compositor, _w) = typing("version = 1\n");
    let im = active(&compositor);
    for code in [SUPER, D] {
        compositor.key_set(code, true);
    }
    for code in [D, SUPER] {
        compositor.key_set(code, false);
    }
    compositor.key_once(G);
    wait_for("g in the grab", || {
        im.log
            .keys
            .lock()
            .unwrap()
            .contains(&(G, false))
            .then_some(())
    });
    let keys = im.log.keys.lock().unwrap().clone();
    assert!(
        !keys.iter().any(|&(k, _)| k == D),
        "the shortcut's key stayed with the shell: {keys:?}"
    );
    assert!(
        keys.contains(&(SUPER, true)) && keys.contains(&(SUPER, false)),
        "modifiers alone go to the grab: {keys:?}"
    );
}

#[test]
fn the_popup_stands_by_the_text_cursor() {
    let (compositor, _w) = typing("version = 1\n");
    let im = active(&compositor);
    im.popup(40, 20, 0xffff0000);
    let rect = wait_for("the text cursor told", || *im.log.rectangle.lock().unwrap());
    // The app sets no cursor rectangle: the popup stands under the surface's corner.
    assert_eq!(rect, (0, 0, 0, 0));
    wait_for("the popup drawn", || {
        let shot = compositor.screenshot();
        (0..shot.height)
            .step_by(2)
            .any(|y| {
                (0..shot.width)
                    .step_by(2)
                    .any(|x| shot.pixel((x, y)) == [255, 0, 0])
            })
            .then_some(())
    });
}

#[test]
fn builtin_leaves_the_input_method_unavailable() {
    let (compositor, w) = typing("version = 1\n[keyboard]\ninput_method = \"builtin\"\n");
    let im = InputMethod::connect(&compositor.wayland);
    wait_for("unavailable", || {
        im.log.unavailable.load(Ordering::Relaxed).then_some(())
    });
    compositor.key_once(G);
    wait_for("ㅎ composed by subline", || {
        (*w.text.preedit.lock().unwrap() == "ㅎ").then_some(())
    });
    assert!(!im.log.active.load(Ordering::Relaxed));
    assert!(im.log.keys.lock().unwrap().is_empty());
}

#[test]
fn the_built_in_composition_comes_back_when_the_input_method_goes() {
    let (compositor, w) = typing("version = 1\n");
    let im = active(&compositor);
    drop(im);
    // The grab is gone once the key composes again.
    wait_for("ㅎ composed by subline", || {
        compositor.key_once(G);
        std::thread::sleep(std::time::Duration::from_millis(50));
        w.text
            .preedit
            .lock()
            .unwrap()
            .starts_with('ㅎ')
            .then_some(())
    });
}

#[test]
fn the_osk_types_keys_into_the_input_method() {
    let compositor = Compositor::korean("952x1520").start();
    let w = TestWindow::open_typing(&compositor.wayland, "test.typing", 0xff202020);
    wait_for("text input entered", || {
        w.text.entered.load(Ordering::Relaxed).then_some(())
    });
    let im = active(&compositor);
    wait_for("keyboard up", || compositor.state().osk.then_some(()));
    compositor.wait_still();
    compositor.tap(common::keys::letter('g'));
    wait_for("g in the grab", || {
        im.log
            .keys
            .lock()
            .unwrap()
            .contains(&(G, false))
            .then_some(())
    });
    assert_eq!(
        *w.text.preedit.lock().unwrap(),
        "",
        "the OSK left composing to the input method"
    );
}

/// fcitx5 drops its word as it hears of another window.
#[test]
fn it_hears_of_the_other_window_before_it_composes_there() {
    let (compositor, _w) = typing("version = 1\n");
    let other = TestWindow::open_typing(&compositor.wayland, "test.other", 0xff202020);
    wait_for("text input entered", || {
        other.text.entered.load(Ordering::Relaxed).then_some(())
    });
    let im = active(&compositor);
    for to in [Action::FocusLeft, Action::FocusRight] {
        compositor.wait_still();
        im.log.places.lock().unwrap().clear();
        compositor.action(to);
        let told = wait_for("both windows and the text input told", || {
            let told = im.log.places.lock().unwrap().clone();
            (told.len() >= 3).then_some(told)
        });
        assert_eq!(told, [Told::Window, Told::Window, Told::Activated]);
    }
}

#[test]
fn a_new_keymap_goes_to_the_grab() {
    let (compositor, _w) = typing("version = 1\n");
    let im = active(&compositor);
    let before = im.log.keymaps.load(Ordering::Relaxed);
    compositor.configure("version = 1\n[keyboard]\nlanguages = \"ko, ru\"\n");
    wait_for("the keymap with Russian", || {
        (im.log.keymaps.load(Ordering::Relaxed) > before).then_some(())
    });
}

/// The window is found to have a password under the click only after the key is there.
#[test]
fn a_password_clicked_into_is_not_the_input_methods() {
    let (compositor, w) = typing("version = 1\n");
    let im = active(&compositor);
    w.ask_now(Ask::Field(
        Moment::Pressed,
        (ContentHint::None, ContentPurpose::Password),
    ));
    compositor.pointer_to((0.5, 0.4));
    compositor.click();
    compositor.key(G);
    compositor.key(A);
    wait_for("both in the app", || {
        (*w.text.typed.lock().unwrap() == "ga").then_some(())
    });
    wait_for("the input method let go", || {
        (!im.log.active.load(Ordering::Relaxed)).then_some(())
    });
    assert!(im.log.keys.lock().unwrap().is_empty());
}

#[test]
fn the_keys_are_its_again_a_while_after_a_click_the_app_says_nothing_of() {
    let (compositor, _w) = typing("version = 1\n");
    let im = active(&compositor);
    compositor.pointer_to((0.5, 0.4));
    compositor.click();
    wait_for("a key in the grab", || {
        compositor.key(G);
        im.log
            .keys
            .lock()
            .unwrap()
            .contains(&(G, true))
            .then_some(())
    });
}

/// It has one field: nothing to wait for.
#[test]
fn a_key_right_after_a_click_in_a_terminal_is_its() {
    let (compositor, w) = typing("version = 1\n");
    let im = active(&compositor);
    let before = im.log.dones.load(Ordering::Relaxed);
    let terminal = (ContentHint::None, ContentPurpose::Terminal);
    w.ask_now(Ask::Field(Moment::Now, terminal));
    wait_for("the terminal's field", || {
        (im.log.dones.load(Ordering::Relaxed) > before && im.log.active.load(Ordering::Relaxed))
            .then_some(())
    });
    compositor.wait_still();
    compositor.pointer_to((0.5, 0.4));
    compositor.click();
    compositor.key(G);
    wait_for("the key's release in the grab", || {
        im.log
            .keys
            .lock()
            .unwrap()
            .contains(&(G, false))
            .then_some(())
    });
    assert_eq!(*w.text.typed.lock().unwrap(), "");
}

#[test]
fn text_for_the_field_before_is_dropped() {
    let (compositor, w) = typing("version = 1\n");
    let im = active(&compositor);
    let before = im.log.dones.load(Ordering::Relaxed);
    w.ask_now(Ask::Enable);
    wait_for("the new field", || {
        (im.log.dones.load(Ordering::Relaxed) > before).then_some(())
    });
    compositor.wait_still();
    im.text_for(Some(before), Some("늦음"), None);
    im.text(Some("지금"), None);
    wait_for("the text for the field now", || {
        w.text
            .committed
            .lock()
            .unwrap()
            .ends_with("지금")
            .then_some(())
    });
    assert_eq!(*w.text.committed.lock().unwrap(), "지금");
}

#[test]
fn text_told_of_a_secret_stays_here_when_it_is_one_no_more() {
    let (compositor, w) = typing("version = 1\n");
    let im = active(&compositor);
    w.ask_now(Ask::Say(
        Input::First,
        Box::new(|ti| {
            ti.enable();
            ti.set_content_type(ContentHint::None, ContentPurpose::Password);
            ti.set_surrounding_text("hunter2".into(), 7, 7);
            ti.commit();
        }),
    ));
    wait_for("the password's field", || {
        (!im.log.active.load(Ordering::Relaxed)).then_some(())
    });
    w.ask_now(Ask::Say(
        Input::First,
        Box::new(|ti| {
            ti.set_content_type(ContentHint::None, ContentPurpose::Normal);
            ti.commit();
        }),
    ));
    wait_for("the password shown", || {
        im.log.active.load(Ordering::Relaxed).then_some(())
    });
    w.ask_now(Ask::Say(
        Input::First,
        Box::new(|ti| {
            ti.set_surrounding_text("told anew".into(), 0, 0);
            ti.commit();
        }),
    ));
    let told = wait_for("the text told anew", || {
        let told = im.log.surrounding.lock().unwrap().clone();
        told.contains(&"told anew".to_owned()).then_some(told)
    });
    assert!(!told.contains(&"hunter2".to_owned()), "{told:?}");
}

/// Firefox enables as a button is let go, and says only with the first letter what is there.
#[test]
fn a_field_enabled_anew_is_not_told_with_the_text_of_the_one_before() {
    let (compositor, w) = typing("version = 1\n");
    let im = active(&compositor);
    w.ask_now(Ask::Say(
        Input::First,
        Box::new(|ti| {
            ti.set_surrounding_text("before".into(), 0, 0);
            ti.commit();
        }),
    ));
    wait_for("the text before", || {
        (*im.log.surrounding.lock().unwrap() == ["before"]).then_some(())
    });
    let dones = im.log.dones.load(Ordering::Relaxed);
    w.ask_now(Ask::EnableUncommitted);
    wait_for("the new lifetime", || {
        (im.log.dones.load(Ordering::Relaxed) > dones && im.log.active.load(Ordering::Relaxed))
            .then_some(())
    });
    w.ask_now(Ask::Say(
        Input::First,
        Box::new(|ti| {
            ti.set_surrounding_text("after".into(), 0, 0);
            ti.commit();
        }),
    ));
    wait_for("the text after", || {
        let told = im.log.surrounding.lock().unwrap();
        (told.last().unwrap() == "after").then_some(())
    });
    assert_eq!(*im.log.surrounding.lock().unwrap(), ["before", "after"]);
}

/// What is typed into is told by the text input that has it alone. Tried until the key came within
/// the while a key waits.
#[test]
fn another_text_input_of_the_app_does_not_tell_what_was_clicked_into() {
    let (compositor, w) = typing("version = 1\n");
    let _im = active(&compositor);
    w.ask_now(Ask::Say(Input::Other, Box::new(|ti| ti.commit())));
    compositor.pointer_to((0.5, 0.4));
    let mut said = 0;
    wait_for("a key in the app", || {
        w.ask_now(Ask::SayPressed(Input::Other, Box::new(|ti| ti.commit())));
        compositor.click();
        said += 1;
        wait_for("the other one's commit", || {
            (w.text.said.load(Ordering::Relaxed) == said).then_some(())
        });
        compositor.key(G);
        w.caught_up();
        (!w.text.typed.lock().unwrap().is_empty()).then_some(())
    });
}

#[test]
fn letters_of_the_osk_go_on_with_the_input_methods_word() {
    const K: u32 = 37;
    let compositor = Compositor::korean("952x1520").start();
    let w = TestWindow::open_typing(&compositor.wayland, "test.typing", 0xff202020);
    wait_for("text input entered", || {
        w.text.entered.load(Ordering::Relaxed).then_some(())
    });
    let im = active(&compositor);
    wait_for("keyboard up", || compositor.state().osk.then_some(()));
    compositor.wait_still();
    let grabbed = |code| {
        wait_for("the key in the grab", || {
            let keys = im.log.keys.lock().unwrap();
            keys.contains(&(code, false)).then_some(())
        })
    };
    compositor.tap(common::keys::letter('g'));
    grabbed(G);
    im.text(None, Some("ㅎ"));
    wait_for("preedit ㅎ", || {
        (*w.text.preedit.lock().unwrap() == "ㅎ").then_some(())
    });
    compositor.tap(common::keys::letter('k'));
    grabbed(K);
    im.text(Some("하"), None);
    wait_for("the word", || {
        let committed = w.text.committed.lock().unwrap();
        committed.ends_with('하').then_some(())
    });
    assert_eq!(*w.text.committed.lock().unwrap(), "하");
}

#[test]
fn the_grab_hears_of_a_layout_before_the_next_key() {
    let compositor = Compositor::new("1280x800")
        .args(&["--physical-keyboard"])
        .languages("en, ru")
        .start();
    let w = TestWindow::open_typing(&compositor.wayland, "test.typing", 0xff202020);
    wait_for("text input entered", || {
        w.text.entered.load(Ordering::Relaxed).then_some(())
    });
    let im = active(&compositor);
    compositor.action(subline_ipc::Action::NextLanguage);
    wait_for("Russian", || {
        let grabbed = im.log.grabbed.lock().unwrap();
        (grabbed.last() == Some(&Grabbed::Group(1))).then_some(())
    });
    // The keymap changes under it.
    im.log.grabbed.lock().unwrap().clear();
    compositor.configure("version = 1\n[keyboard]\nlanguages = \"de, en, ru\"\n");
    wait_for("Russian in the new keymap", || {
        let grabbed = im.log.grabbed.lock().unwrap();
        (*grabbed == [Grabbed::Keymap, Grabbed::Group(2)]).then_some(())
    });
}
