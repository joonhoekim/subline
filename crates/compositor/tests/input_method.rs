//! An outside input method (input-method-v2, as fcitx5) composing for an app's text input
//! (text-input-v3): who owns text input, its keyboard grab, its popup, the virtual keyboard.

mod common;

use std::sync::atomic::Ordering;

use common::{
    Compositor,
    client::{Ask, ContentHint, ContentPurpose, Moment, TestWindow},
    input_method::InputMethod,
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
