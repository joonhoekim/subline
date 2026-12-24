//! Edge mode: the edge zones picked with keys, an edge and then the way to a third of it as
//! seen from the middle of the screen; the zones shown where they lie, for a finger too.

mod common;

use common::{Compositor, wait_for};
use subline_ipc::{Action, EdgeModeState, View};

const MOD: u32 = 125;
const ESC: u32 = 1;
const BACKSPACE: u32 = 14;
const A: u32 = 30;
const O: u32 = 24;
const I: u32 = 23;
const J: u32 = 36;
const K: u32 = 37;
const L: u32 = 38;
const UP: u32 = 103;
const RIGHT: u32 = 106;

const ZONES: &str = "version = 1\n[edges]\nleft.center = \"drawer\"\nleft.bottom = \"grid:2\"\nbottom.left = \"none\"\n";

fn mode(c: &Compositor) -> Option<EdgeModeState> {
    c.state().edge_mode
}

fn enter(c: &Compositor) {
    c.key_set(MOD, true);
    c.key_once(A);
    c.key_set(MOD, false);
    let up = mode(c).expect("edge mode is up");
    assert_eq!(up.edge, None);
}

/// The panel out: "control-center" or "notifications".
fn panel(c: &Compositor) -> Option<&'static str> {
    let state = c.state();
    match (state.control_center, state.notifications) {
        (true, _) => Some("control-center"),
        (_, true) => Some("notifications"),
        _ => None,
    }
}

#[test]
fn an_edge_and_a_way_from_the_middle_do_what_the_zone_does() {
    let c = Compositor::new("1520x952").config(ZONES).start();
    let window = c.open("test.a", 0xffcc3333);
    c.wait_still();

    enter(&c);
    c.key_once(I);
    assert_eq!(mode(&c).unwrap().edge.as_deref(), Some("top"));
    c.key_once(L);
    assert_eq!(mode(&c), None);
    wait_for("the control center", || {
        (panel(&c) == Some("control-center")).then_some(())
    });
    c.key_once(ESC);
    wait_for("it away", || panel(&c).is_none().then_some(()));

    // The way to the edge again is its middle, once let go of.
    enter(&c);
    c.key_once(I);
    c.key_set(I, true);
    assert!(mode(&c).is_some(), "it may be half of a chord");
    c.key_set(I, false);
    assert_eq!(mode(&c), None);
    wait_for("the notifications", || {
        (panel(&c) == Some("notifications")).then_some(())
    });
    c.key_once(ESC);
    wait_for("them away", || panel(&c).is_none().then_some(()));

    // The arrows are the same ways, with Mod held all along too.
    c.key_set(MOD, true);
    c.key_once(A);
    c.key_once(UP);
    c.key_once(RIGHT);
    c.key_set(MOD, false);
    wait_for("the control center again", || {
        (panel(&c) == Some("control-center")).then_some(())
    });
    c.key_once(ESC);

    enter(&c);
    c.key_once(J);
    c.key_once(K);
    wait_for("grid 2", || {
        c.state()
            .grids
            .iter()
            .any(|g| g.number == 2 && g.shown)
            .then_some(())
    });
    window.caught_up();
    let keys = window.text.keys.lock().unwrap().clone();
    assert!(
        !keys.iter().any(|k| [A, I, J, K, L].contains(&k.0)),
        "the window heard none of it: {keys:?}"
    );
}

#[test]
fn a_chord_picks_a_corner_and_no_app_gets_its_other_half() {
    for chord in [[I, J], [J, I]] {
        let c = Compositor::new("1520x952").config(ZONES).start();
        let window = c.open("test.a", 0xffcc3333);
        c.wait_still();
        enter(&c);
        c.key_once(I);
        for key in chord {
            c.key_set(key, true);
        }
        for key in chord {
            c.key_set(key, false);
        }
        wait_for("the overview", || {
            (c.state().view == View::Overview).then_some(())
        });
        assert_eq!(mode(&c), None);
        window.caught_up();
        let keys = window.text.keys.lock().unwrap().clone();
        assert!(
            !keys.iter().any(|k| chord.contains(&k.0)),
            "{chord:?}: {keys:?}"
        );
    }
}

#[test]
fn keys_back_out_and_a_zone_that_does_nothing_keeps_it_up() {
    let c = Compositor::new("1520x952").config(ZONES).start();
    let window = c.open("test.a", 0xffcc3333);
    c.wait_still();

    enter(&c);
    c.key_once(I);
    c.key_once(K);
    assert_eq!(mode(&c).unwrap().edge.as_deref(), Some("bottom"));
    c.key_once(J);
    assert_eq!(
        mode(&c).unwrap().edge.as_deref(),
        Some("bottom"),
        "nothing is bound there"
    );
    c.key_once(BACKSPACE);
    assert_eq!(mode(&c).unwrap().edge, None);
    c.key_once(O);
    assert!(mode(&c).is_some(), "a key that means nothing is let by");
    c.key_once(ESC);
    assert_eq!(mode(&c), None);

    // Again closes it, and so does another shortcut, which is done.
    enter(&c);
    c.action(Action::EdgeMode);
    assert_eq!(mode(&c), None);
    enter(&c);
    c.key_set(MOD, true);
    c.key_once(O);
    c.key_set(MOD, false);
    wait_for("the overview", || {
        (c.state().view == View::Overview).then_some(())
    });
    assert_eq!(mode(&c), None);
    window.caught_up();
    assert!(
        !window.text.keys.lock().unwrap().iter().any(|k| k.0 == O),
        "none of it to the window"
    );
}

#[test]
fn a_chord_to_a_zone_that_does_nothing_does_not_pick_the_middle_one() {
    let c = Compositor::new("1520x952").config(ZONES).start();
    let _a = c.open("test.a", 0xffcc3333);
    c.wait_still();
    for chord in [[J, I], [I, J]] {
        enter(&c);
        c.key_once(J);
        for key in chord {
            c.key_set(key, true);
        }
        for key in chord {
            c.key_set(key, false);
        }
        assert_eq!(
            mode(&c).expect("it stays").edge.as_deref(),
            Some("left"),
            "{chord:?}"
        );
        assert!(!c.state().drawers.iter().any(|d| d.open), "{chord:?}");
        c.key_once(ESC);
        c.wait_still();
    }
}

#[test]
fn a_zones_drawer_comes_from_its_edge() {
    let c = Compositor::new("1520x952").config(ZONES).start();
    let _a = c.open("test.a", 0xffcc3333);
    c.wait_still();
    enter(&c);
    c.key_once(J);
    c.key_once(J);
    let d = wait_for("the drawer", || {
        c.state().drawers.into_iter().find(|d| d.open)
    });
    assert_eq!(d.edge, "left");
}

#[test]
fn the_zones_are_shown_and_a_finger_picks_one() {
    let c = Compositor::new("1520x952").config(ZONES).start();
    let _a = c.open("test.a", 0xffcc3333);
    c.wait_still();
    let before = c.screenshot();
    enter(&c);
    c.wait_still();
    let shown = c.screenshot();
    let window = (400, 330);
    assert_ne!(before.pixel(window), shown.pixel(window), "it goes dim");
    let up = mode(&c).unwrap();
    assert_eq!(up.zones.len(), 12);
    let rect = |name: &str| {
        let zone = up.zones.iter().find(|z| z.zone == name).unwrap();
        (zone.rect, zone.does.is_some())
    };
    let (none, does) = rect("bottom.left");
    assert!(!does);
    c.tap_rect(none);
    assert_eq!(mode(&c), None, "nothing there: a tap away from the zones");
    enter(&c);
    let (right, does) = rect("top.right");
    assert!(does);
    c.tap_rect(right);
    wait_for("the control center", || {
        (panel(&c) == Some("control-center")).then_some(())
    });
    assert_eq!(mode(&c), None);
}
