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

fn apps(compositor: &Compositor) -> Vec<String> {
    let state = compositor.state();
    state.workspaces.iter().flat_map(|w| &w.columns).filter_map(|c| c.window.app_id.clone()).collect()
}

/// A finger moving from `from` to `to` (screen-normalized) over `ms`, a sample every 16 ms.
fn drag(from: (f64, f64), to: (f64, f64), ms: u64) -> Vec<(u64, f64, f64)> {
    let n = (ms / 16).max(1);
    (0..=n)
        .map(|i| {
            let f = i as f64 / n as f64;
            (i * 16_000, from.0 + (to.0 - from.0) * f, from.1 + (to.1 - from.1) * f)
        })
        .collect()
}

#[test]
fn throwing_a_tile_up_closes_its_window() {
    let compositor = Compositor::start_rotated("1520x952", 0);
    let windows = three_columns(&compositor);
    enter_overview(&compositor);

    // c's tile is 608x368 at the center, from y 298 to 666; a short lift comes back.
    compositor.replay_finger(&drag((0.5, 0.55), (0.5, 0.48), 300));
    compositor.wait_still();
    assert!(!windows[2].closed.load(Ordering::Relaxed), "a short lift springs back");
    assert_eq!(compositor.state().view, View::Overview);
    assert_eq!(compositor.active_workspace(), 0, "a drag on a tile does not change workspace");

    // Past a third of the tile's height.
    compositor.replay_finger(&drag((0.5, 0.55), (0.5, 0.38), 400));
    wait_for("c to close", || (!apps(&compositor).contains(&"test.c".to_owned())).then_some(()));
    assert!(windows[2].closed.load(Ordering::Relaxed));
    assert_eq!(compositor.state().view, View::Overview);

    // A flick, not as far as a third: b is now at the center.
    compositor.wait_still();
    compositor.replay_finger(&[(0, 0.5, 0.55), (80_000, 0.5, 0.55), (96_000, 0.5, 0.49), (112_000, 0.5, 0.43)]);
    wait_for("b to close", || (!apps(&compositor).contains(&"test.b".to_owned())).then_some(()));
    assert_eq!(apps(&compositor), ["test.a"]);
}

#[test]
fn tapping_a_tiles_close_button_closes_it() {
    let compositor = Compositor::start_rotated("1520x952", 0);
    let windows = three_columns(&compositor);
    enter_overview(&compositor);
    // c's tile is 608x368 at the center, from y 300; its label row is the 36 px above it, the
    // button's middle 18 px in from the row's right end. The window's own corner is the tile.
    compositor.replay_finger(&[(0, 1046.0 / 1520.0, 316.0 / 952.0)]);
    assert_eq!(compositor.state().view, View::Ribbon, "the window's corner is not the button");
    assert!(!windows[2].closed.load(Ordering::Relaxed));
    compositor.wait_still();
    enter_overview(&compositor);
    compositor.replay_finger(&[(0, 1046.0 / 1520.0, 282.0 / 952.0)]);
    wait_for("c to close", || (!apps(&compositor).contains(&"test.c".to_owned())).then_some(()));
    assert!(windows[2].closed.load(Ordering::Relaxed));
    assert!(!windows[1].closed.load(Ordering::Relaxed));
    assert_eq!(compositor.state().view, View::Overview, "closing stays in the overview");
}

#[test]
fn holding_a_workspaces_close_button_closes_its_windows() {
    let compositor = Compositor::start_rotated("1520x952", 0);
    let windows = three_columns(&compositor);
    compositor.action(Action::FocusWorkspaceDown);
    let other = TestWindow::open(&compositor.wayland, "test.d", 0xff808080);
    wait_for("d", || (compositor.focused_app()? == "test.d").then_some(()));
    compositor.action(Action::FocusWorkspaceUp);
    enter_overview(&compositor);

    // The list of three rows (two workspaces and the empty one) is centered down the left side
    // under the strip: rows at y 420, 470 and 520, each 44 high, the close button first.
    let button = (30.0 / 1520.0, 442.0 / 952.0);
    compositor.replay_finger(&[(0, button.0, button.1)]);
    compositor.wait_still();
    assert_eq!(apps(&compositor).len(), 4, "a tap does not close");
    assert_eq!(compositor.state().view, View::Overview);

    compositor.replay_events(&[(0, 0, "down", button)]);
    std::thread::sleep(std::time::Duration::from_millis(900));
    compositor.replay_events(&[(900_000, 0, "up", button)]);
    wait_for("a, b and c to close", || (apps(&compositor) == ["test.d"]).then_some(()));
    assert!(windows.iter().all(|w| w.closed.load(Ordering::Relaxed)));
    assert!(!other.closed.load(Ordering::Relaxed), "the other workspace keeps its window");

    // A tap on a row's name goes to that workspace: rows at y 420, 470 and 520 (the emptied
    // workspace stays while current), d's the second.
    compositor.wait_still();
    compositor.replay_finger(&[(0, 110.0 / 1520.0, 492.0 / 952.0)]);
    wait_for("d's workspace", || (compositor.focused_app()? == "test.d").then_some(()));
}

#[test]
fn pulling_a_tile_down_springs_back() {
    let compositor = Compositor::start_rotated("1520x952", 0);
    let windows = three_columns(&compositor);
    enter_overview(&compositor);
    compositor.replay_finger(&drag((0.5, 0.4), (0.5, 0.6), 300));
    compositor.wait_still();
    assert!(!windows[2].closed.load(Ordering::Relaxed));
    assert_eq!(compositor.active_workspace(), 0);
    assert_eq!(compositor.state().view, View::Overview);
}

#[test]
fn vertical_pans_start_from_empty_space() {
    let compositor = Compositor::start_rotated("1520x952", 0);
    let windows = three_columns(&compositor);
    enter_overview(&compositor);
    // Below the tiles is the empty workspace at the bottom.
    compositor.replay_finger(&drag((0.5, 0.78), (0.5, 0.5), 300));
    compositor.wait_still();
    assert_eq!(compositor.active_workspace(), 1);
    assert!(windows.iter().all(|w| !w.closed.load(Ordering::Relaxed)));
}

#[test]
fn a_workspace_swipe_shows_no_close_button_to_press() {
    // The traces were held with the bottom port up: screen (x, y) is native (y, 1 - x).
    let compositor = Compositor::start("1520x952");
    let windows = three_columns(&compositor);
    compositor.action(Action::FocusWorkspaceDown);
    let other = TestWindow::open(&compositor.wayland, "test.d", 0xff808080);
    wait_for("d", || (compositor.focused_app()? == "test.d").then_some(()));
    compositor.action(Action::FocusWorkspaceUp);
    compositor.wait_still();

    compositor.replay("three-finger-up.jsonl");
    assert_eq!(compositor.active_workspace(), 1);
    // While it settles, a tap where the overview has the close button goes to the app.
    let (x, y) = (30.0 / 1520.0, 476.0 / 952.0);
    compositor.replay_finger(&[(0, y, 1.0 - x)]);
    compositor.wait_still();
    assert_eq!(compositor.state().view, View::Ribbon);
    assert_eq!(apps(&compositor).len(), 4);
    assert!(windows.iter().chain([&other]).all(|w| !w.closed.load(Ordering::Relaxed)));
}
