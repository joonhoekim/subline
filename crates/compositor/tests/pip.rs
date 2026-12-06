//! Picture in picture: windows the rules or a hand float in a corner of their display, moved by
//! the app's move requests and two fingers, staying as the cell view changes.

mod common;

use std::{cell::Cell, sync::atomic::Ordering, time::Duration};

use common::{
    Compositor,
    client::{Ask, Spec, TestWindow},
    wait_for,
};
use subline_ipc::{Action, PipState, Request};

const RED: (u32, [u8; 3]) = (0xffc02020, [0xc0, 0x20, 0x20]);
const BLUE: (u32, [u8; 3]) = (0xff2040c0, [0x20, 0x40, 0xc0]);
const GREEN: (u32, [u8; 3]) = (0xff20a040, [0x20, 0xa0, 0x40]);

/// Chromium's video window as it shows on this tablet.
fn chromium(moves: bool) -> Spec {
    Spec {
        title: Some("Picture in picture".into()),
        min: Some((284, 160)),
        max: Some((1216, 761)),
        moves,
        ..Default::default()
    }
}

/// The picture in picture window of `app`, drawn at its size and at rest.
fn floating(c: &Compositor, w: &TestWindow, app: &str) -> PipState {
    wait_for(&format!("{app} floating"), || {
        c.state()
            .pip
            .into_iter()
            .find(|p| p.window.app_id.as_deref().unwrap_or("") == app && p.size != [0, 0])
    });
    w.caught_up();
    c.wait_still();
    c.state()
        .pip
        .into_iter()
        .find(|p| p.window.app_id.as_deref().unwrap_or("") == app)
        .unwrap()
}

fn middle([x, y, w, h]: [i32; 4]) -> (f64, f64) {
    (x as f64 + w as f64 / 2.0, y as f64 + h as f64 / 2.0)
}

/// How far `s` rests from the work area's right and bottom edges.
fn gaps(c: &Compositor, s: &PipState) -> (i32, i32) {
    let area = c.state().work_area;
    (
        area[0] + area[2] - s.rest[0] - s.rest[2],
        area[1] + area[3] - s.rest[1] - s.rest[3],
    )
}

fn tiled(c: &Compositor) -> Vec<String> {
    c.state()
        .cells
        .iter()
        .flat_map(|w| &w.tiles)
        .filter_map(|c| c.window.app_id.clone())
        .collect()
}

/// Touch time going on across replays, as fingers' own clock does.
struct Clock(Cell<u64>);

impl Clock {
    fn new() -> Self {
        Self(Cell::new(0))
    }

    fn next(&self, us: u64) -> u64 {
        self.0.set(self.0.get() + us);
        self.0.get()
    }
}

/// One finger from `from` to `to` (logical px) over `steps` frames of 16 ms, then held still for
/// eight more; not lifted.
fn slide(c: &Compositor, clock: &Clock, slot: u32, from: (f64, f64), to: (f64, f64), steps: u64) {
    let mut events = Vec::new();
    for i in 1..=steps + 8 {
        let f = i.min(steps) as f64 / steps as f64;
        events.push((
            clock.next(16_000),
            slot,
            "motion",
            c.at_px((from.0 + (to.0 - from.0) * f, from.1 + (to.1 - from.1) * f)),
        ));
    }
    c.replay_events(&events);
}

#[test]
fn the_browsers_windows_float_by_the_built_in_rules() {
    let c = Compositor::start("1520x952");
    let a = c.open("test.a", RED.0);
    let p = TestWindow::open_spec(&c.wayland, "", BLUE.0, chromium(false));
    let s = floating(&c, &p, "");
    assert_eq!(
        (s.corner.as_str(), s.size, s.min, s.max),
        ("bottom-right", [380, 214], [284, 160], [1216, 761]),
        "a quarter of the long side, the app's own shape"
    );
    assert_eq!(s.rect, s.rest);
    assert_eq!(p.drawn(), (380, 214, false), "asked of the app");
    assert_eq!(tiled(&c), ["test.a"], "out of the grid");
    assert_eq!(
        c.focused_app().as_deref(),
        Some("test.a"),
        "the tiled window keeps the keyboard"
    );
    assert_eq!(gaps(&c, &s), (5, 5), "5 px from the right and the bottom");

    let f = TestWindow::open_spec(
        &c.wayland,
        "firefox-esr",
        GREEN.0,
        Spec {
            title: Some("화면 속 화면".into()),
            min: Some((107, 80)),
            ..Default::default()
        },
    );
    let s2 = floating(&c, &f, "firefox-esr");
    assert_eq!(s2.corner, "bottom-left", "the next free corner");
    assert_eq!(s2.size, [380, 214], "its buffer's shape");
    let shot_ = c.screenshot();
    assert_eq!(shot_.pixel(middle(s.rect).to_usize()), BLUE.1);
    assert_eq!(shot_.pixel(middle(s2.rect).to_usize()), GREEN.1);
    c.keep("pip-rules");
    drop(a);
}

#[test]
fn a_title_coming_late_floats_a_tile_once() {
    let c = Compositor::start("1520x952");
    let _a = c.open("test.a", RED.0);
    let w = c.open("firefox-esr", BLUE.0);
    assert_eq!(tiled(&c), ["test.a", "firefox-esr"]);
    w.ask(Ask::Title("Picture-in-Picture".into()));
    let s = floating(&c, &w, "firefox-esr");
    assert_eq!(tiled(&c), ["test.a"]);
    assert_eq!(s.size, [380, 214], "16:9 for a tile");

    w.ask(Ask::Title("Mozilla Firefox".into()));
    w.ask(Ask::Title("Picture-in-Picture".into()));
    w.caught_up();
    assert_eq!(c.state().pip.len(), 1, "rules had their say once");
    assert_eq!(tiled(&c), ["test.a"]);
}

#[test]
fn a_rule_of_ones_own_floats_a_window() {
    let c = Compositor::new("1520x952")
        .config("[pip]\nrules = [{ app_id = \"mpv\", title = \"*- mini\" }]\n")
        .start();
    let _a = c.open("test.a", RED.0);
    let other = TestWindow::open_spec(
        &c.wayland,
        "mpv",
        GREEN.0,
        Spec {
            title: Some("film.mkv - mpv".into()),
            ..Default::default()
        },
    );
    wait_for("mpv tiled", || {
        tiled(&c).contains(&"mpv".to_owned()).then_some(())
    });
    let w = TestWindow::open_spec(
        &c.wayland,
        "mpv",
        BLUE.0,
        Spec {
            title: Some("film.mkv - mini".into()),
            ..Default::default()
        },
    );
    let s = floating(&c, &w, "mpv");
    assert_eq!(s.size, [380, 380], "the app's square buffer");
    drop(other);
}

#[test]
fn a_move_request_follows_the_finger_and_springs_to_a_corner() {
    let c = Compositor::start("1520x952");
    let _a = c.open("test.a", RED.0);
    let p = TestWindow::open_spec(&c.wayland, "", BLUE.0, chromium(true));
    let s = floating(&c, &p, "");
    let clock = Clock::new();
    let from = middle(s.rect);
    c.replay_events(&[(clock.next(16_000), 0, "down", c.at_px(from))]);
    wait_for("held by the finger", || {
        c.state().pip[0].moving.then_some(())
    });
    wait_for("the app hears it cancelled", || {
        (p.touch.cancels.load(Ordering::Relaxed) == 1).then_some(())
    });

    let to = (520.0, 360.0);
    slide(&c, &clock, 0, from, to, 20);
    let held = c.state().pip[0].clone();
    let want = [
        s.rect[0] + (to.0 - from.0) as i32,
        s.rect[1] + (to.1 - from.1) as i32,
    ];
    assert!(
        (held.rect[0] - want[0]).abs() <= 1 && (held.rect[1] - want[1]).abs() <= 1,
        "1:1 with the finger: {:?} for {want:?}",
        held.rect
    );
    c.keep("pip-held");
    c.replay_events(&[(clock.next(16_000), 0, "up", (0.0, 0.0))]);
    c.wait_still();
    let s = c.state().pip[0].clone();
    assert_eq!(
        (s.corner.as_str(), s.stashed.as_deref()),
        ("top-left", None)
    );
    assert_eq!(s.rect, s.rest);
    assert!(
        s.rest[0] > 0 && s.rest[1] > c.state().work_area[1],
        "inside the work area"
    );
    assert_eq!(
        p.touch.ups.load(Ordering::Relaxed),
        0,
        "the app does not see a tap"
    );

    // Thrown hard to the right: put away past the edge, a tab left showing.
    let from = middle(s.rect);
    c.replay_events(&[(clock.next(200_000), 0, "down", c.at_px(from))]);
    wait_for("held again", || c.state().pip[0].moving.then_some(()));
    let throw: Vec<_> = (1..=6)
        .map(|i| {
            (
                clock.next(16_000),
                0,
                "motion",
                c.at_px((from.0 + 120.0 * i as f64, from.1)),
            )
        })
        .collect();
    c.replay_events(&throw);
    c.replay_events(&[(clock.next(8_000), 0, "up", (0.0, 0.0))]);
    c.wait_still();
    let s = c.state().pip[0].clone();
    assert_eq!(
        (s.corner.as_str(), s.stashed.as_deref()),
        ("top-right", Some("right"))
    );
    assert!(
        s.rect[0] < 1520 && s.rect[0] > 1520 - 100,
        "a tab shows: {:?}",
        s.rect
    );
    c.keep("pip-stashed");
    let downs = p.touch.downs.load(Ordering::Relaxed);
    c.tap(c.at_px((1520.0 - 20.0, middle(s.rect).1)));
    c.wait_still();
    let s = c.state().pip[0].clone();
    assert_eq!(
        (s.corner.as_str(), s.stashed.as_deref()),
        ("top-right", None),
        "a tap on the tab brings it out"
    );
    assert_eq!(
        p.touch.downs.load(Ordering::Relaxed),
        downs,
        "the tab is the shell's"
    );
}

#[test]
fn the_pointer_moves_it_too_and_a_fling_puts_it_away() {
    let c = Compositor::start("1520x952");
    let _a = c.open("test.a", RED.0);
    let p = TestWindow::open_spec(&c.wayland, "", BLUE.0, chromium(true));
    let s = floating(&c, &p, "");
    let pointer = c.outputs().pointer;
    let from = middle(s.rect);
    c.pointer_by(from.0 - pointer[0], from.1 - pointer[1]);
    c.send(Request::PointerButton {
        pressed: true,
        secondary: false,
    });
    wait_for("held by the pointer", || {
        c.state().pip[0].moving.then_some(())
    });
    // A mouse's pace: the window follows each step, still at the end.
    for _ in 0..10 {
        c.pointer_by(-60.0, 0.0);
        std::thread::sleep(Duration::from_millis(16));
    }
    for _ in 0..8 {
        c.pointer_by(0.0, 0.0);
        std::thread::sleep(Duration::from_millis(20));
    }
    let held = c.state().pip[0].clone();
    assert_eq!(held.rect[0], s.rect[0] - 600, "1:1 with the pointer");
    c.send(Request::PointerButton {
        pressed: false,
        secondary: false,
    });
    c.wait_still();
    assert_eq!(c.state().pip[0].corner, "bottom-left");

    let s = c.state().pip[0].clone();
    let from = middle(s.rect);
    let pointer = c.outputs().pointer;
    c.pointer_by(from.0 - pointer[0], from.1 - pointer[1]);
    c.send(Request::PointerButton {
        pressed: true,
        secondary: false,
    });
    wait_for("held", || c.state().pip[0].moving.then_some(()));
    for _ in 0..4 {
        c.pointer_by(-100.0, 0.0);
    }
    c.send(Request::PointerButton {
        pressed: false,
        secondary: false,
    });
    c.wait_still();
    let s = c.state().pip[0].clone();
    assert_eq!(s.stashed.as_deref(), Some("left"), "flung past the edge");
    let pointer = c.outputs().pointer;
    c.pointer_by(20.0 - pointer[0], middle(s.rect).1 - pointer[1]);
    c.click();
    c.wait_still();
    assert_eq!(
        c.state().pip[0].stashed,
        None,
        "a click on the tab brings it out"
    );
}

#[test]
fn two_fingers_size_it_within_the_apps_limits() {
    let c = Compositor::start("1520x952");
    let _a = c.open("test.a", RED.0);
    let p = TestWindow::open_spec(&c.wayland, "", BLUE.0, chromium(true));
    let s = floating(&c, &p, "");
    let clock = Clock::new();
    let m = middle(s.rect);
    let (a0, b0) = ((m.0 - 40.0, m.1), (m.0 + 40.0, m.1));
    c.replay_events(&[
        (clock.next(16_000), 0, "down", c.at_px(a0)),
        (clock.next(8_000), 1, "down", c.at_px(b0)),
    ]);
    wait_for("the app's finger cancelled", || {
        (p.touch.cancels.load(Ordering::Relaxed) >= 1).then_some(())
    });
    // Half again as far apart: half again as wide, held.
    let mut events = Vec::new();
    for i in 1..=12 {
        let k = 40.0 + 20.0 * i as f64 / 12.0;
        let t = clock.next(16_000);
        events.push((t, 0, "motion", c.at_px((m.0 - k, m.1))));
        events.push((t, 1, "motion", c.at_px((m.0 + k, m.1))));
    }
    c.replay_events(&events);
    let held = c.state().pip[0].clone();
    assert!(
        (held.rect[2] - 570).abs() <= 2,
        "1:1 with the fingers: {:?}",
        held.rect
    );
    assert!(
        (held.rect[3] as f64 - held.rect[2] as f64 * 214.0 / 380.0).abs() <= 2.0,
        "its shape kept: {:?}",
        held.rect
    );
    // Far apart: as wide as the app lets it be.
    let t = clock.next(16_000);
    c.replay_events(&[
        (t, 0, "motion", c.at_px((m.0 - 700.0, m.1))),
        (t, 1, "motion", c.at_px((m.0 + 700.0, m.1))),
    ]);
    assert_eq!(c.state().pip[0].rect[2], 1216, "the app's most");
    let t = clock.next(16_000);
    c.replay_events(&[
        (t, 0, "motion", c.at_px((m.0 - 10.0, m.1))),
        (t, 1, "motion", c.at_px((m.0 + 10.0, m.1))),
    ]);
    assert_eq!(c.state().pip[0].rect[2], 284, "the app's least");
    let t = clock.next(16_000);
    c.replay_events(&[(t, 0, "motion", c.at_px(a0)), (t, 1, "motion", c.at_px(b0))]);
    let mut still = Vec::new();
    for i in 1..=12 {
        let k = 40.0 + 20.0 * i as f64 / 12.0;
        let t = clock.next(16_000);
        still.push((t, 0, "motion", c.at_px((m.0 - k, m.1))));
        still.push((t, 1, "motion", c.at_px((m.0 + k, m.1))));
    }
    for _ in 0..8 {
        let t = clock.next(16_000);
        still.push((t, 0, "motion", c.at_px((m.0 - 60.0, m.1))));
        still.push((t, 1, "motion", c.at_px((m.0 + 60.0, m.1))));
    }
    c.replay_events(&still);
    c.replay_events(&[(clock.next(16_000), 1, "up", (0.0, 0.0))]);
    c.replay_events(&[(clock.next(16_000), 0, "up", (0.0, 0.0))]);
    c.wait_still();
    let s = c.state().pip[0].clone();
    assert_eq!(s.size, [570, 321], "asked of the app");
    p.caught_up();
    assert_eq!(p.drawn(), (570, 321, false));
    assert_eq!((s.corner.as_str(), s.rect), ("bottom-right", s.rest));
    c.keep("pip-pinched");
}

#[test]
fn it_stays_over_cells_fullscreen_and_goes_with_the_lock_and_overview() {
    let c = Compositor::start("1520x952");
    let a = c.open("test.a", RED.0);
    let p = TestWindow::open_spec(&c.wayland, "", BLUE.0, chromium(false));
    let s = floating(&c, &p, "");
    let at = middle(s.rect).to_usize();

    c.send(Request::cell(-1, 1));
    c.wait_still();
    assert_eq!(c.cell(), common::at(-1, 1));
    assert_eq!(
        c.state().view,
        subline_ipc::View::Home,
        "an empty cell shows home"
    );
    assert_eq!(
        c.state().pip[0].rect,
        s.rect,
        "it stays as the cell changes"
    );
    assert_eq!(c.screenshot().pixel(at), BLUE.1, "over home");
    c.keep("pip-home");
    c.send(Request::cell(0, 0));
    c.wait_still();

    a.ask(Ask::Fullscreen(None));
    wait_for("fullscreen", || {
        (a.drawn() == (1520, 952, true)).then_some(())
    });
    c.wait_still();
    let shot_ = c.screenshot();
    assert_eq!(shot_.pixel(at), BLUE.1, "over a fullscreen window");
    assert_eq!(shot_.pixel((200, 200)), RED.1);
    c.keep("pip-fullscreen");
    a.ask(Ask::Unfullscreen);
    wait_for("tiled again", || (!a.drawn().2).then_some(()));

    c.action(Action::Overview);
    c.wait_still();
    assert_eq!(c.state().view, subline_ipc::View::Overview);
    assert_ne!(c.screenshot().pixel(at), BLUE.1, "hidden in the overview");
    c.keep("pip-overview");
    let downs = p.touch.downs.load(Ordering::Relaxed);
    c.tap(c.at_px(middle(s.rect)));
    c.wait_still();
    assert_eq!(
        p.touch.downs.load(Ordering::Relaxed),
        downs,
        "nothing reaches it there"
    );
    // The tap went to the cell under it, an empty one.
    assert_eq!(c.state().view, subline_ipc::View::Home);
    assert_eq!(
        c.screenshot().pixel(at),
        BLUE.1,
        "out of the overview, shown again"
    );

    c.action(Action::Lock);
    wait_for("locked", || {
        Some(c.state()).filter(|s| s.locked && s.power.lock == "locked")
    });
    assert_ne!(c.screenshot().pixel(at), BLUE.1, "not over the lock");
    let downs = p.touch.downs.load(Ordering::Relaxed);
    c.tap(c.at_px(middle(s.rect)));
    p.caught_up();
    assert_eq!(
        p.touch.downs.load(Ordering::Relaxed),
        downs,
        "nothing reaches it while locked"
    );
}

#[test]
fn it_closes_as_any_window_does() {
    let c = Compositor::start("1520x952");
    let _a = c.open("test.a", RED.0);
    let p = TestWindow::open_spec(&c.wayland, "", BLUE.0, chromium(false));
    let s = floating(&c, &p, "");
    c.tap(c.at_px(middle(s.rect)));
    wait_for("keys to it", || {
        c.state().pip.first().is_some_and(|p| p.keys).then_some(())
    });
    c.action(Action::CloseWindow);
    wait_for("asked to close", || {
        p.closed.load(Ordering::Relaxed).then_some(())
    });
    wait_for("gone", || c.state().pip.is_empty().then_some(()));
    assert_eq!(tiled(&c), ["test.a"]);
    assert_eq!(c.focused_app().as_deref(), Some("test.a"));

    let q = TestWindow::open_spec(&c.wayland, "", GREEN.0, chromium(false));
    let s = floating(&c, &q, "");
    c.send(Request::CloseWindow(s.window.id));
    wait_for("closed by id", || c.state().pip.is_empty().then_some(()));
}

trait ToUsize {
    fn to_usize(self) -> (usize, usize);
}

impl ToUsize for (f64, f64) {
    fn to_usize(self) -> (usize, usize) {
        (self.0 as usize, self.1 as usize)
    }
}

#[test]
fn the_pointer_takes_it_to_another_display_and_it_comes_back_when_that_goes() {
    let c = Compositor::start("1520x952,1280x800");
    let _a = c.open("test.a", RED.0);
    let p = TestWindow::open_spec(&c.wayland, "", BLUE.0, chromium(true));
    let s = floating(&c, &p, "");
    let main = s.display.clone();
    let pointer = c.outputs().pointer;
    let from = middle(s.rect);
    c.pointer_by(from.0 - pointer[0], from.1 - pointer[1]);
    c.send(Request::PointerButton {
        pressed: true,
        secondary: false,
    });
    wait_for("held by the pointer", || {
        c.state().pip[0].moving.then_some(())
    });
    for _ in 0..10 {
        c.pointer_by(60.0, -45.0);
        std::thread::sleep(Duration::from_millis(16));
    }
    for _ in 0..8 {
        c.pointer_by(0.0, 0.0);
        std::thread::sleep(Duration::from_millis(20));
    }
    c.send(Request::PointerButton {
        pressed: false,
        secondary: false,
    });
    c.wait_still();
    let s = c.state().pip[0].clone();
    assert_ne!(s.display, main, "on the display the pointer took it to");
    assert_eq!((s.corner.as_str(), s.rect), ("top-left", s.rest));

    c.send(Request::OutputRemove {
        name: s.display.clone(),
    });
    c.wait_still();
    let s = c.state().pip[0].clone();
    assert_eq!(
        (s.display.as_str(), s.corner.as_str()),
        (main.as_str(), "top-left"),
        "back on the main display, in the same corner"
    );
    assert_eq!(s.rect, s.rest);
}

/// A finger thrown from the middle of `s` across by `dx` per frame, let go.
fn throw(c: &Compositor, clock: &Clock, s: &PipState, dx: f64) {
    let from = middle(s.rect);
    c.replay_events(&[(clock.next(200_000), 0, "down", c.at_px(from))]);
    wait_for("held", || c.state().pip[0].moving.then_some(()));
    let throw: Vec<_> = (1..=6)
        .map(|i| {
            (
                clock.next(16_000),
                0,
                "motion",
                c.at_px((from.0 + dx * i as f64, from.1)),
            )
        })
        .collect();
    c.replay_events(&throw);
    c.replay_events(&[(clock.next(8_000), 0, "up", (0.0, 0.0))]);
    c.wait_still();
}

#[test]
fn the_margin_is_a_setting_and_the_edges_come_first() {
    let c = Compositor::start("1520x952");
    let _a = c.open("test.a", RED.0);
    let p = TestWindow::open_spec(&c.wayland, "", BLUE.0, chromium(false));
    let s = floating(&c, &p, "");
    assert_eq!(gaps(&c, &s), (5, 5));
    c.configure("[pip]\nmargin = 0\n");
    c.wait_still();
    let s = c.state().pip[0].clone();
    assert_eq!(
        (gaps(&c, &s), s.rect),
        ((0, 0), s.rest),
        "right against the edges"
    );
    assert_eq!(
        c.screenshot().pixel((1519, 951)),
        BLUE.1,
        "to the last pixel"
    );

    let (downs, cancels) = (
        p.touch.downs.load(Ordering::Relaxed),
        p.touch.cancels.load(Ordering::Relaxed),
    );
    c.tap(c.at_px(middle(s.rect)));
    p.caught_up();
    assert_eq!(
        p.touch.downs.load(Ordering::Relaxed),
        downs + 1,
        "a finger on it is its"
    );
    // From the screen's last row, over it: it lands on the window, and going up is taken back
    // for the bottom edge, all the way home.
    let x = middle(s.rect).0;
    let up: Vec<_> = (0..=20)
        .map(|i| {
            (
                i * 16_000,
                c.at_px((x, 951.0 - 30.0 * i as f64)).0,
                c.at_px((x, 951.0 - 30.0 * i as f64)).1,
            )
        })
        .collect();
    c.replay_finger(&up);
    c.wait_still();
    assert_eq!(
        c.state().view,
        subline_ipc::View::Home,
        "the edge gesture had it"
    );
    p.caught_up();
    assert_eq!(
        p.touch.downs.load(Ordering::Relaxed),
        downs + 2,
        "the landing was its"
    );
    assert_eq!(
        p.touch.cancels.load(Ordering::Relaxed),
        cancels + 1,
        "then taken back"
    );
    assert!(!c.state().pip[0].moving);
    let here = c.cell();
    c.send(Request::cell(here.x, here.y));
    c.wait_still();

    // The keyboard's edge over it: the finger is its until it goes inward, then the edge's.
    let y = middle(s.rect).1;
    let inward: Vec<_> = (0..=20)
        .map(|i| {
            (
                i * 16_000,
                c.at_px((1519.0 - 15.0 * i as f64, y)).0,
                c.at_px((1519.0 - 15.0 * i as f64, y)).1,
            )
        })
        .collect();
    c.replay_finger(&inward);
    wait_for("the keyboard", || c.state().osk.then_some(()));
    c.wait_still();
    p.caught_up();
    assert_eq!(
        p.touch.cancels.load(Ordering::Relaxed),
        cancels + 2,
        "it heard that finger cancelled"
    );
    let now = c.state().pip[0].rect;
    assert!(
        now[0] == s.rect[0] && now[1] < s.rect[1],
        "and made room for the keyboard: {:?} {:?}",
        s.rect,
        now
    );
}

#[test]
fn without_snapping_it_stays_where_it_is_dropped() {
    let c = Compositor::new("1520x952")
        .config("[pip]\nsnap = false\n")
        .start();
    let _a = c.open("test.a", RED.0);
    let p = TestWindow::open_spec(&c.wayland, "", BLUE.0, chromium(true));
    let s = floating(&c, &p, "");
    assert_eq!(s.corner, "bottom-right", "a new one starts in a corner");
    let clock = Clock::new();
    let from = middle(s.rect);
    c.replay_events(&[(clock.next(16_000), 0, "down", c.at_px(from))]);
    wait_for("held", || c.state().pip[0].moving.then_some(()));
    let to = (700.0, 450.0);
    slide(&c, &clock, 0, from, to, 30);
    let held = c.state().pip[0].rect;
    c.replay_events(&[(clock.next(16_000), 0, "up", (0.0, 0.0))]);
    c.wait_still();
    let s = c.state().pip[0].clone();
    assert_eq!(s.rect, s.rest);
    assert!(
        (s.rect[0] - held[0]).abs() <= 1 && (s.rect[1] - held[1]).abs() <= 1,
        "where it was let go: {:?} for {held:?}",
        s.rect
    );
    assert_eq!(s.stashed, None);

    // Down past the bottom: held within the work area.
    let from = middle(s.rect);
    c.replay_events(&[(clock.next(200_000), 0, "down", c.at_px(from))]);
    wait_for("held", || c.state().pip[0].moving.then_some(()));
    slide(&c, &clock, 0, from, (from.0, 940.0), 30);
    c.replay_events(&[(clock.next(16_000), 0, "up", (0.0, 0.0))]);
    c.wait_still();
    let s = c.state().pip[0].clone();
    assert_eq!(gaps(&c, &s).1, 5, "the margin kept: {:?}", s.rest);
    assert!((s.rect[0] - held[0]).abs() <= 1, "across where it was");

    // Thrown past the right edge: put away at its height, back out at that edge.
    let y = s.rect[1];
    throw(&c, &clock, &s, 120.0);
    let s = c.state().pip[0].clone();
    assert_eq!(s.stashed.as_deref(), Some("right"));
    assert_eq!(s.rect[1], y, "put away at its height");
    c.tap(c.at_px((1519.0 - (1520 - s.rect[0]) as f64 / 2.0, middle(s.rect).1)));
    c.wait_still();
    let s = c.state().pip[0].clone();
    assert_eq!(
        (s.stashed.as_deref(), s.rect[1], gaps(&c, &s)),
        (None, y, (5, 5)),
        "out at the right edge, at its height"
    );
}

#[test]
fn put_away_it_stops_drawing_until_it_comes_out() {
    let c = Compositor::start("1520x952");
    let _a = c.open("test.a", RED.0);
    let p = TestWindow::open_spec(
        &c.wayland,
        "",
        BLUE.0,
        Spec {
            framed: true,
            ..chromium(true)
        },
    );
    let s = floating(&c, &p, "");
    let drawing = |what: &str| {
        let n = p.frames.load(Ordering::Relaxed);
        wait_for(what, || {
            (p.frames.load(Ordering::Relaxed) > n + 3).then_some(())
        });
    };
    drawing("frames while it is out");
    let clock = Clock::new();
    throw(&c, &clock, &s, 120.0);
    let s = c.state().pip[0].clone();
    assert_eq!((s.stashed.as_deref(), s.paused), (Some("right"), true));
    wait_for("told it is suspended", || {
        p.suspended.load(Ordering::Relaxed).then_some(())
    });
    let tab = 1520 - s.rect[0];
    let n = p.frames.load(Ordering::Relaxed);
    std::thread::sleep(Duration::from_millis(500));
    assert!(
        p.frames.load(Ordering::Relaxed) <= n + 1,
        "no frames while put away"
    );
    c.keep("pip-paused");

    c.tap(c.at_px((1519.0 - tab as f64 / 2.0, middle(s.rect).1)));
    wait_for("not suspended", || {
        (!p.suspended.load(Ordering::Relaxed)).then_some(())
    });
    drawing("frames again");
    c.wait_still();
    assert!(!c.state().pip[0].paused);

    // A wider tab, and drawing on while put away: both as soon as the file says.
    c.configure("[pip]\ntab_mm = 8\n");
    let s = c.state().pip[0].clone();
    throw(&c, &clock, &s, 120.0);
    let s = c.state().pip[0].clone();
    assert!(
        ((1520 - s.rect[0]) - 2 * tab).abs() <= 1,
        "twice as wide: {} for {tab}",
        1520 - s.rect[0]
    );
    assert!(s.paused);
    c.configure("[pip]\ntab_mm = 8\nstash_pause = false\n");
    wait_for("not suspended", || {
        (!p.suspended.load(Ordering::Relaxed)).then_some(())
    });
    drawing("frames while put away");
    assert!(!c.state().pip[0].paused);
}

#[test]
fn closed_it_gives_the_keyboard_to_its_apps_window() {
    let c = Compositor::start("1520x952");
    let browser = c.open("test.browser", GREEN.0);
    let home = c.cell();
    c.send(Request::cell(home.x + 1, home.y));
    let _a = c.open("test.a", RED.0);
    let elsewhere = c.cell();
    assert_ne!(elsewhere, home);
    browser.ask(Ask::Second("Picture in picture".into()));
    wait_for("its video window floating", || {
        c.state().pip.first().filter(|p| p.size != [0, 0]).cloned()
    });
    c.wait_still();
    assert_eq!(c.focused_app().as_deref(), Some("test.a"));
    browser.ask(Ask::CloseSecond);
    wait_for("gone", || c.state().pip.is_empty().then_some(()));
    wait_for("the browser has the keyboard", || {
        (c.focused_app()? == "test.browser").then_some(())
    });
    assert_eq!(c.cell(), home, "and is in view");

    // Another client of the same app_id when no window of its own is there.
    c.send(Request::cell(elsewhere.x, elsewhere.y));
    wait_for("test.a again", || {
        (c.focused_app()? == "test.a").then_some(())
    });
    let f = c.open("firefox-esr", BLUE.0);
    c.send(Request::cell(home.x, home.y));
    wait_for("the browser again", || {
        (c.focused_app()? == "test.browser").then_some(())
    });
    let p = TestWindow::open_spec(
        &c.wayland,
        "firefox-esr",
        BLUE.0,
        Spec {
            title: Some("Picture-in-Picture".into()),
            ..Default::default()
        },
    );
    floating(&c, &p, "firefox-esr");
    drop(p);
    wait_for("gone", || c.state().pip.is_empty().then_some(()));
    wait_for("firefox has the keyboard", || {
        (c.focused_app()? == "firefox-esr").then_some(())
    });
    assert_eq!(c.cell(), elsewhere);
    drop(f);
}
