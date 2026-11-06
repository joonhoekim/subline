mod common;

use std::sync::atomic::Ordering;

use common::{Compositor, client::TestWindow, wait_for};
use subline_ipc::{Action, Request};

const ALT: u32 = 56;
const SHIFT: u32 = 42;
const TAB: u32 = 15;
const ESC: u32 = 1;
const A: u32 = 30;

/// Alone in the next cell of the middle row.
fn open(compositor: &Compositor, app: &str, color: u32) -> TestWindow {
    let used = compositor.state().workspaces.iter().filter(|w| !w.columns.is_empty()).count();
    compositor.send(Request::Workspace(4 + used));
    let w = TestWindow::open(&compositor.wayland, app, color);
    wait_for(app, || (compositor.focused_app()? == app).then_some(()));
    wait_for("first buffer", || (w.drawn_width.load(Ordering::Relaxed) > 0).then_some(()));
    w
}

fn key(compositor: &Compositor, code: u32, pressed: bool) {
    compositor.send(Request::Key { code, pressed });
}

fn tap(compositor: &Compositor, code: u32) {
    key(compositor, code, true);
    key(compositor, code, false);
}

/// The strip's windows by app and the one picked.
fn strip(compositor: &Compositor) -> Option<(Vec<String>, usize)> {
    let state = compositor.state();
    let s = state.switcher?;
    let apps = s.windows.iter().map(|id| state.workspaces.iter().flat_map(|w| &w.columns).find(|c| c.window.id == *id).and_then(|c| c.window.app_id.clone()).unwrap_or_default()).collect();
    Some((apps, s.picked))
}

#[test]
fn alt_tab_goes_back_through_the_windows_by_when_they_were_used() {
    let compositor = Compositor::start_rotated("1520x952", 0);
    let _a = open(&compositor, "test.a", 0xffcc3333);
    let _b = open(&compositor, "test.b", 0xff33cc33);
    let c = open(&compositor, "test.c", 0xff3333cc);
    compositor.wait_still();

    key(&compositor, ALT, true);
    tap(&compositor, TAB);
    assert_eq!(strip(&compositor), Some((vec!["test.c".into(), "test.b".into(), "test.a".into()], 1)), "the one before is picked");
    tap(&compositor, TAB);
    assert_eq!(strip(&compositor).map(|s| s.1), Some(2));
    key(&compositor, ALT, false);
    assert_eq!(strip(&compositor), None);
    wait_for("test.a", || (compositor.focused_app()? == "test.a").then_some(()));

    // A quick one goes back to the window before.
    key(&compositor, ALT, true);
    tap(&compositor, TAB);
    key(&compositor, ALT, false);
    wait_for("test.c", || (compositor.focused_app()? == "test.c").then_some(()));

    // Shift goes the other way; Esc lets it go without moving, and keys meanwhile reach no app.
    key(&compositor, ALT, true);
    key(&compositor, SHIFT, true);
    tap(&compositor, TAB);
    key(&compositor, SHIFT, false);
    assert_eq!(strip(&compositor), Some((vec!["test.c".into(), "test.a".into(), "test.b".into()], 2)));
    compositor.wait_still();
    assert_ne!(compositor.screenshot().pixel((760, 476)), [0x33, 0x33, 0xcc], "the strip is over the window");
    tap(&compositor, ESC);
    assert_eq!(strip(&compositor), None);
    key(&compositor, ALT, false);
    assert_eq!(compositor.focused_app().as_deref(), Some("test.c"));

    key(&compositor, ALT, true);
    tap(&compositor, TAB);
    let before = c.text.keys.lock().unwrap().len();
    tap(&compositor, A);
    key(&compositor, ALT, false);
    wait_for("test.a", || (compositor.focused_app()? == "test.a").then_some(()));
    c.caught_up();
    assert!(!c.text.keys.lock().unwrap()[before..].iter().any(|k| k.0 == A), "the letter went nowhere");

    // Without a modifier held it goes at once.
    compositor.action(Action::CycleWindows);
    wait_for("test.c again", || (compositor.focused_app()? == "test.c").then_some(()));
    assert_eq!(strip(&compositor), None);
}

#[test]
fn the_strip_comes_and_fades_and_its_highlight_slides() {
    let compositor = Compositor::start_rotated("1520x952", 0);
    let _a = open(&compositor, "test.a", 0xffcc3333);
    let _b = open(&compositor, "test.b", 0xff33cc33);
    let c = open(&compositor, "test.c", 0xff3333cc);
    compositor.wait_still();
    assert_eq!(compositor.screenshot().pixel((760, 476)), [0x33, 0x33, 0xcc]);

    key(&compositor, ALT, true);
    tap(&compositor, TAB);
    let s = compositor.state().switcher.unwrap();
    assert_eq!((s.picked, s.pick), (1, 1000), "it comes with the highlight on the one before");
    compositor.wait_still();
    let s = compositor.state().switcher.unwrap();
    assert_eq!((s.shown, s.pick), (1000, 1000), "all the way in");

    tap(&compositor, TAB);
    tap(&compositor, TAB);
    let mut path = Vec::new();
    loop {
        let state = compositor.state();
        path.push(state.switcher.as_ref().unwrap().pick);
        if !state.animating {
            break;
        }
    }
    assert!(path.iter().all(|p| *p <= 2000), "between the cards: {path:?}");
    assert_eq!((compositor.state().switcher.unwrap().picked, path.last().copied()), (0, Some(0)), "around to the first");

    // Let go, it is down at once for the keys while it fades.
    tap(&compositor, ESC);
    assert_eq!(strip(&compositor), None);
    key(&compositor, ALT, false);
    let before = c.text.keys.lock().unwrap().len();
    tap(&compositor, A);
    c.caught_up();
    wait_for("the letter", || c.text.keys.lock().unwrap()[before..].iter().any(|k| k.0 == A).then_some(()));
    compositor.wait_still();
    assert_eq!(compositor.screenshot().pixel((760, 476)), [0x33, 0x33, 0xcc], "and gone");
}
