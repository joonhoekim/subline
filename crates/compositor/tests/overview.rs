mod common;

use std::sync::atomic::Ordering;

use common::{Compositor, client::TestWindow, wait_for};
use subline_ipc::{Action, View};

fn three_columns(compositor: &Compositor) -> Vec<TestWindow> {
    let windows: Vec<_> = ["test.a", "test.b", "test.c"]
        .iter()
        .map(|app| {
            let w = TestWindow::open(&compositor.wayland, app, 0xff808080);
            wait_for(app, || (compositor.focused_app()? == *app).then_some(()));
            w
        })
        .collect();
    for w in &windows {
        wait_for("first buffer", || (w.drawn_width.load(Ordering::Relaxed) > 0).then_some(()));
    }
    windows
}

fn enter_overview(compositor: &Compositor) {
    compositor.action(Action::Overview);
    compositor.wait_still();
    assert_eq!(compositor.state().view, View::Overview);
}

#[test]
fn overview_taps_and_pans() {
    let compositor = Compositor::start_rotated("1520x952", 0);
    let _windows = three_columns(&compositor);
    compositor.action(Action::FocusColumnLeft);
    compositor.wait_still();
    assert_eq!(compositor.focused_app().as_deref(), Some("test.b"));

    // At zoom 0.4 each full-width column is a 608 px tile; the one right of center is c.
    enter_overview(&compositor);
    compositor.replay_finger(&[(0, 0.9, 0.5)]);
    assert_eq!(compositor.state().view, View::Ribbon, "a tap returns to the ribbon");
    assert_eq!(compositor.focused_app().as_deref(), Some("test.c"));
    compositor.wait_still();

    // Dragging the zoomed-out ribbon right travels 1/0.4 as far: two columns back to a.
    enter_overview(&compositor);
    let drag: Vec<_> = (0..=10).map(|i| (i * 16_000, 0.3 + 0.06 * i as f64, 0.5)).collect();
    compositor.replay_finger(&drag);
    assert_eq!(compositor.state().view, View::Overview, "a pan stays in the overview");
    assert_eq!(compositor.focused_app().as_deref(), Some("test.a"));
    compositor.wait_still();

    compositor.replay_finger(&[(0, 0.5, 0.08)]);
    assert_eq!(compositor.state().view, View::Ribbon, "a tap on empty space goes back");
    assert_eq!(compositor.focused_app().as_deref(), Some("test.a"));
}

/// Center of the n-th dock tile on a 1520x952 output with three apps, screen-normalized.
fn dock_tile(n: usize) -> (f64, f64) {
    let x = 664 + 12 + n as i32 * 60 + 24;
    (x as f64 / 1520.0, 900.0 / 952.0)
}

#[test]
fn dock_tiles_focus_their_app() {
    let compositor = Compositor::start_rotated("1520x952", 0);
    let _windows = three_columns(&compositor);

    enter_overview(&compositor);
    assert!(compositor.state().dock, "the overview shows the dock");
    let (x, y) = dock_tile(0);
    compositor.replay_finger(&[(0, x, y)]);
    let state = compositor.state();
    assert_eq!((state.view, state.dock), (View::Ribbon, false));
    assert_eq!(compositor.focused_app().as_deref(), Some("test.a"));
    compositor.wait_still();

    compositor.action(Action::ToggleDock);
    let (x, y) = dock_tile(2);
    compositor.replay_finger(&[(0, x, y)]);
    assert_eq!(compositor.focused_app().as_deref(), Some("test.c"), "the dock over the ribbon works too");
    assert!(!compositor.state().dock);
    // A touch on the app focuses what is under it on screen, so let the ribbon arrive first.
    compositor.wait_still();

    compositor.action(Action::ToggleDock);
    compositor.replay_finger(&[(0, 0.5, 0.3)]);
    assert!(!compositor.state().dock, "a touch elsewhere puts the dock away");
    assert_eq!(compositor.focused_app().as_deref(), Some("test.c"));
}

#[test]
fn swiping_the_dock_down_puts_it_away() {
    let compositor = Compositor::start_rotated("1520x952", 0);
    let _windows = three_columns(&compositor);
    compositor.action(Action::ToggleDock);
    let (x, y) = dock_tile(1);
    let swipe: Vec<_> = (0..6).map(|i| (i * 16_000, x, y + i as f64 * 0.02)).collect();
    compositor.replay_finger(&swipe);
    assert!(!compositor.state().dock);
    assert_eq!(compositor.focused_app().as_deref(), Some("test.c"), "a swipe is not a tap on the tile");
}
