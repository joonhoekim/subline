//! The `suspended` state of xdg_toplevel: a window nothing shows is told so, once, and hears
//! that it is seen again before the frame it is back in. Drawers and pictures in picture put
//! away are tried with the rest of theirs (drawer.rs, pip.rs).

mod common;

use std::{sync::atomic::Ordering, time::Duration};

use common::{
    Compositor,
    capture::Capturer,
    client::{Ask, Spec, TestWindow},
    wait_for,
};
use subline_ipc::{Action, PowerHook, Request, ShotTarget, View};

const RED: (u32, [u8; 3]) = (0xffc02020, [0xc0, 0x20, 0x20]);
const BLUE: u32 = 0xff2040c0;
/// Springs slow enough that what is on its way is still on its way when it is looked at.
const SLOW: &str = "version = 1\n[gesture]\nspring_omega = 8\n";

fn open(c: &Compositor, app: &str, spec: Spec) -> TestWindow {
    let w = TestWindow::open_spec(&c.wayland, app, BLUE, spec);
    wait_for("drawn", || {
        (w.drawn_width.load(Ordering::Relaxed) > 0).then_some(())
    });
    w
}

/// What `w` heard until now: how many configures, and whether the last said it is suspended.
/// Whatever the compositor sent before it answered the last request is in.
fn heard(w: &TestWindow) -> (usize, bool) {
    w.caught_up();
    (
        w.configures.lock().unwrap().len(),
        w.suspended.load(Ordering::Relaxed),
    )
}

fn suspended(what: &str, w: &TestWindow) {
    wait_for(what, || w.suspended.load(Ordering::Relaxed).then_some(()));
}

fn fading(c: &Compositor) -> bool {
    c.state().displays[0].grid_fade
}

#[test]
fn a_grid_left_is_suspended_once_faded_and_back_before_it_is_drawn() {
    let c = Compositor::new("1520x952").config(SLOW).start();
    let a = c.open_still("test.a", RED.0);
    let (told, _) = heard(&a);
    c.send(Request::grid(2));
    let while_fading = heard(&a);
    assert!(fading(&c), "the grid left is still drawn");
    assert_eq!(while_fading, (told, false), "drawn, it hears nothing");
    let b = c.open_still("test.b", BLUE);
    suspended("its grid gone from the screen", &a);
    assert_eq!(heard(&a), (told + 1, true), "one configure says so");

    let before = heard(&b).0;
    c.send(Request::grid(1));
    let back = heard(&a);
    let other = heard(&b);
    assert!(fading(&c));
    assert!(!back.1, "told before it comes in");
    assert_eq!(back.0, told + 2, "with one configure");
    assert!(!other.1, "the other grid is seen as it goes");
    suspended("the other grid gone", &b);
    assert_eq!(heard(&b).0, before + 1);

    // Shown over it and gone again: nothing changed for a window that shows nowhere.
    for _ in 0..3 {
        c.action(Action::Overview);
        c.wait_still();
    }
    assert_eq!(c.state().view, View::Cell);
    assert_eq!(heard(&b), (before + 1, true));
}

#[test]
fn a_finger_changes_the_grid_with_one_configure() {
    let config = format!("{SLOW}[edges]\nright.center = \"grid:2\"\n");
    let c = Compositor::new("1520x952").config(&config).start();
    let a = c.open_still("test.a", RED.0);
    c.send(Request::grid(2));
    let b = c.open_still("test.b", BLUE);
    c.send(Request::grid(1));
    c.wait_still();
    suspended("the second grid gone", &b);
    let (a_told, b_told) = (heard(&a).0, heard(&b).0);

    let pull = common::drag((0.999, 0.5), (0.75, 0.5), 160);
    let (last, held) = pull.split_last().unwrap();
    let mut events: common::Events = vec![(held[0].0, 0, "down", (held[0].1, held[0].2))];
    events.extend(held[1..].iter().map(|p| (p.0, 0, "motion", (p.1, p.2))));
    c.replay_events(&events);
    assert_eq!(
        (heard(&a), heard(&b)),
        ((a_told, false), (b_told, true)),
        "nothing for the finger's steps"
    );
    c.replay_events(&[(last.0, 0, "up", (last.1, last.2))]);
    let (left, come) = (heard(&a), heard(&b));
    assert!(fading(&c), "the finger went to the second grid");
    assert_eq!(
        (left.1, come),
        (false, (b_told + 1, false)),
        "both are seen"
    );
    suspended("the first grid gone", &a);
    assert_eq!(heard(&a).0, left.0 + 1);
}

/// Two cells of the grid shown are one picture: the other is a finger's move away.
#[test]
fn the_cells_of_the_grid_shown_are_left_alone() {
    let c = Compositor::new("1520x952").config(SLOW).start();
    let a = c.open_still("test.a", RED.0);
    c.send(Request::cell(0, 1));
    let b = c.open_still("test.b", BLUE);
    c.wait_still();
    let before = (heard(&a), heard(&b));
    assert!(!before.0.1 && !before.1.1);
    c.replay_events(&common::three_held((0.5, 0.5), (0.7, 0.5)));
    assert_eq!((heard(&a), heard(&b)), before, "nothing on the way");
}

#[test]
fn what_an_opaque_fullscreen_window_covers_is_suspended() {
    let c = Compositor::new("1520x952").config(SLOW).start();
    let a = c.open_still("test.a", RED.0);
    let b = open(
        &c,
        "test.b",
        Spec {
            opaque: true,
            ..Spec::default()
        },
    );
    c.wait_still();
    let told = heard(&a).0;
    b.ask_now(Ask::Fullscreen(None));
    wait_for("fullscreen", || {
        (b.drawn() == (1520, 952, true)).then_some(())
    });
    suspended("covered", &a);
    c.wait_still();
    assert_eq!(heard(&a), (told + 1, true));
    assert!(!heard(&b).1);

    // Every tile is seen in the overview.
    c.action(Action::Overview);
    assert!(!heard(&a).1, "seen from the overview's first frame");
    c.wait_still();
    assert!(!heard(&a).1);
    // Out to the whole grid, then back to the cell.
    c.action(Action::Overview);
    c.action(Action::Overview);
    suspended("covered again", &a);
    c.wait_still();
    assert_eq!(c.state().view, View::Cell);

    // The window goes with its cell, and still covers it.
    let told = heard(&a);
    c.replay_events(&common::three_held((0.5, 0.5), (0.4, 0.5)));
    assert_eq!(heard(&a), told, "nothing for a finger that moves the cells");
    c.replay_events(&common::lift(&common::three_held((0.5, 0.5), (0.4, 0.5))));
    c.wait_still();
    assert_eq!(heard(&a), told);

    c.action(Action::ToggleFullscreen);
    assert!(!heard(&a).1, "back before the fullscreen window shrinks");
}

#[test]
fn what_shows_through_a_fullscreen_window_is_not_suspended() {
    let c = Compositor::start("1520x952");
    let a = c.open_still("test.a", RED.0);
    let b = c.open_still("test.b", BLUE);
    b.ask_now(Ask::Fullscreen(None));
    wait_for("fullscreen", || {
        (b.drawn() == (1520, 952, true)).then_some(())
    });
    c.wait_still();
    assert!(!heard(&a).1, "nothing says the window over it is opaque");
}

#[test]
fn the_lock_suspends_every_window_and_leaves_them_seen() {
    let c = Compositor::new("1520x952").config(SLOW).start();
    let a = c.open_still("test.a", RED.0);
    let b = c.open_still("test.b", BLUE);
    c.action(Action::Lock);
    suspended("behind the lock", &a);
    suspended("behind the lock", &b);
    let told = heard(&a).0;

    // An app started behind the lock is not kept from drawing its first picture.
    let late = open(&c, "test.late", Spec::default());
    suspended("drawn, and behind the lock", &late);
    assert!(!late.configures.lock().unwrap()[0]);
    c.wait_still();

    c.send(Request::Power(PowerHook::SessionUnlock));
    assert!(!c.state().locked);
    assert!(
        !heard(&a).1 && !heard(&b).1 && !heard(&late).1,
        "seen as the lock fades"
    );
    assert!(heard(&a).0 > told);
}

#[test]
fn a_screen_off_suspends_every_window() {
    let c = Compositor::start("1520x952,1280x720");
    let a = c.open_still("test.a", RED.0);
    let b = c.open_still("test.b", BLUE);
    c.action(Action::MoveWindowToDisplayRight);
    c.wait_still();
    let told = (heard(&a).0, heard(&b).0);
    c.send(Request::ScreenPower(false));
    suspended("dark", &a);
    suspended("dark", &b);
    assert_eq!((heard(&a).0, heard(&b).0), (told.0 + 1, told.1 + 1));
    c.send(Request::ScreenPower(true));
    assert_eq!(
        (heard(&a), heard(&b)),
        ((told.0 + 2, false), (told.1 + 2, false)),
        "told as the screens come on"
    );
}

#[test]
fn a_window_going_to_another_display_is_seen_throughout() {
    let c = Compositor::start("1520x952,1280x720");
    let a = c.open_still("test.a", RED.0);
    let b = c.open_still("test.b", BLUE);
    c.action(Action::MoveWindowToDisplayRight);
    c.wait_still();
    c.action(Action::MoveWindowToDisplayLeft);
    c.wait_still();
    heard(&a);
    heard(&b);
    for w in [&a, &b] {
        assert!(!w.configures.lock().unwrap().contains(&true));
    }

    // From a grid no display shows to the one the other display shows.
    let id = c.window_id("test.b");
    c.send(Request::grid(3));
    c.wait_still();
    suspended("its grid gone", &a);
    c.send(Request::FocusWindow(id));
    assert!(!heard(&b).1, "gone to, it is seen");
}

#[test]
fn a_captured_window_draws_on_wherever_it_is() {
    let c = Compositor::start("1520x952");
    let a = open(
        &c,
        "test.a",
        Spec {
            framed: true,
            ..Spec::default()
        },
    );
    let id = c.window_id("test.a");
    c.send(Request::grid(2));
    let _b = c.open_still("test.b", BLUE);
    suspended("its grid gone", &a);

    // A picture of it is what it drew last, and wakes nothing.
    let told = heard(&a).0;
    let shot = c.shot(ShotTarget::Window(Some(id))).unwrap();
    assert_eq!(
        shot.pixel((shot.width / 2, shot.height / 2)),
        [0x20, 0x40, 0xc0]
    );
    assert_eq!(heard(&a), (told, true));

    let shared = {
        let wayland = c.wayland.clone();
        std::thread::spawn(move || {
            // Told, it draws once more. The third copy waits for another picture, which never
            // comes, and so keeps the session.
            Capturer::connect(&wayland)
                .window_copy("test.a", 3, Duration::from_secs(3))
                .remove(0)
                .is_some()
        })
    };
    wait_for("told it is looked at", || {
        (!a.suspended.load(Ordering::Relaxed)).then_some(())
    });
    let frames = a.frames.load(Ordering::Relaxed);
    wait_for("frames while it is shared", || {
        (a.frames.load(Ordering::Relaxed) > frames + 5).then_some(())
    });
    assert!(shared.join().unwrap(), "copied");
    suspended("no longer shared", &a);
    assert_eq!(heard(&a).0, told + 2);
}
