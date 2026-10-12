mod common;

use std::sync::atomic::Ordering;

use common::{Compositor, client::TestWindow, drag, wait_for};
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
    let x = 658 + 12 + n as i32 * 64 + 26;
    (x as f64 / 1520.0, 898.0 / 952.0)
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

#[test]
fn throwing_a_tile_up_closes_its_window() {
    let compositor = Compositor::start_rotated("1520x952", 0);
    let windows = three_columns(&compositor);
    let start = compositor.active_workspace();
    enter_overview(&compositor);

    // c's tile is 608x368 at the center, from y 298 to 666; a short lift comes back.
    compositor.replay_finger(&drag((0.5, 0.55), (0.5, 0.48), 300));
    compositor.wait_still();
    assert!(!windows[2].closed.load(Ordering::Relaxed), "a short lift springs back");
    assert_eq!(compositor.state().view, View::Overview);
    assert_eq!(compositor.active_workspace(), start, "a drag on a tile does not change workspace");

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
    let compositor = Compositor::start_dynamic("1520x952", 0);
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

/// The leftmost x of `color` on the first row under `from_y` that has it.
fn left_edge_of(shot: &common::Shot, color: [u8; 3], from_y: usize) -> Option<(usize, usize)> {
    (from_y..952).step_by(4).find_map(|y| (0..1520).find(|&x| shot.pixel((x, y)) == color).map(|x| (x, y)))
}

#[test]
fn a_scroll_on_the_current_ribbon_leaves_the_one_below_in_place() {
    let compositor = Compositor::start_fixed("1520x952", 0);
    compositor.send(subline_ipc::Request::Workspace(3));
    let below = TestWindow::open(&compositor.wayland, "test.d", 0xff2060c0);
    wait_for("d", || (compositor.focused_app()? == "test.d").then_some(()));
    wait_for("first buffer", || (below.drawn_width.load(Ordering::Relaxed) > 0).then_some(()));
    compositor.send(subline_ipc::Request::Workspace(2));
    let _windows = three_columns(&compositor);
    enter_overview(&compositor);

    let blue = [0x20, 0x60, 0xc0];
    let (x, y) = left_edge_of(&compositor.screenshot(), blue, 476).expect("the workspace below shows under the current one");
    // Drawn as laid out by the move itself, before the slide has gone anywhere.
    compositor.action(Action::FocusColumnLeft);
    let moving = compositor.screenshot();
    assert_eq!(moving.pixel((x, y)), blue, "the workspace below stays where it was");
    assert_ne!(moving.pixel((x.saturating_sub(4), y)), blue);
}

#[test]
fn pulling_a_tile_down_springs_back() {
    let compositor = Compositor::start_rotated("1520x952", 0);
    let windows = three_columns(&compositor);
    let start = compositor.active_workspace();
    enter_overview(&compositor);
    compositor.replay_finger(&drag((0.5, 0.4), (0.5, 0.6), 300));
    compositor.wait_still();
    assert!(!windows[2].closed.load(Ordering::Relaxed));
    assert_eq!(compositor.active_workspace(), start);
    assert_eq!(compositor.state().view, View::Overview);
}

#[test]
fn vertical_pans_start_from_empty_space() {
    let compositor = Compositor::start_rotated("1520x952", 0);
    let windows = three_columns(&compositor);
    let start = compositor.active_workspace();
    enter_overview(&compositor);
    // Below the tiles is an empty workspace.
    compositor.replay_finger(&drag((0.5, 0.78), (0.5, 0.5), 300));
    compositor.wait_still();
    assert_eq!(compositor.active_workspace(), start + 1);
    assert!(windows.iter().all(|w| !w.closed.load(Ordering::Relaxed)));
}

#[test]
fn a_workspace_swipe_shows_no_close_button_to_press() {
    // The traces were held with the bottom port up: screen (x, y) is native (y, 1 - x).
    let compositor = Compositor::start("1520x952");
    let windows = three_columns(&compositor);
    let start = compositor.active_workspace();
    compositor.action(Action::FocusWorkspaceDown);
    let other = TestWindow::open(&compositor.wayland, "test.d", 0xff808080);
    wait_for("d", || (compositor.focused_app()? == "test.d").then_some(()));
    compositor.action(Action::FocusWorkspaceUp);
    compositor.wait_still();

    compositor.replay("three-finger-up.jsonl");
    assert_eq!(compositor.active_workspace(), start + 1);
    // While it settles, a tap where the overview has the close button goes to the app.
    let (x, y) = (30.0 / 1520.0, 476.0 / 952.0);
    compositor.replay_finger(&[(0, y, 1.0 - x)]);
    compositor.wait_still();
    assert_eq!(compositor.state().view, View::Ribbon);
    assert_eq!(apps(&compositor).len(), 4);
    assert!(windows.iter().chain([&other]).all(|w| !w.closed.load(Ordering::Relaxed)));
}

type Events = Vec<(u64, u32, &'static str, (f64, f64))>;

/// Four fingers landing together at `from`, moving to `to` over `ms`, then held there for `hold_ms`.
fn four_fingers(t0: u64, from: (f64, f64), to: (f64, f64), ms: u64, hold_ms: u64) -> Events {
    let offsets = [-0.15, -0.05, 0.05, 0.15];
    let at = |s: usize, f: f64| (from.0 + offsets[s] + (to.0 - from.0) * f, from.1 + (to.1 - from.1) * f);
    let mut events: Events = (0..4).map(|s| (t0 + s as u64 * 8_000, s as u32, "down", at(s, 0.0))).collect();
    let steps = ms / 8;
    for i in 1..=steps + hold_ms / 8 {
        let f = i.min(steps) as f64 / steps as f64;
        events.extend((0..4).map(|s| (t0 + 100_000 + i * 8_000, s as u32, "motion", at(s, f))));
    }
    events
}

fn lift(events: &Events) -> Events {
    let t = events.last().unwrap().0 + 8_000;
    let fingers = events.iter().filter(|e| e.2 == "down").count() as u32;
    (0..fingers).map(|s| (t, s, "up", (0.0, 0.0))).collect()
}

fn swipe(compositor: &Compositor, events: Events) {
    compositor.replay_events(&events);
    compositor.replay_events(&lift(&events));
}

#[test]
fn four_fingers_up_zoom_out_to_the_overview_and_down_back() {
    let compositor = Compositor::start_rotated("1520x952", 0);
    let w = TestWindow::open(&compositor.wayland, "test.a", 0xff808080);
    wait_for("first buffer", || (w.drawn_width.load(Ordering::Relaxed) > 0).then_some(()));
    compositor.wait_still();
    let start = compositor.active_workspace();
    let side = (20, 476);
    assert_eq!(compositor.screenshot().pixel(side), [0x80; 3], "the window fills the screen");

    // A tenth of the height up: the window's lower edge follows to zoom 0.8.
    let short = four_fingers(0, (0.5, 0.7), (0.5, 0.6), 96, 160);
    compositor.replay_events(&short);
    assert_ne!(compositor.screenshot().pixel(side), [0x80; 3], "the window shrinks under the fingers");
    assert_eq!(compositor.state().view, View::Ribbon);
    compositor.replay_events(&lift(&short));
    let state = compositor.state();
    assert_eq!(state.view, View::Ribbon, "a short, slow swipe springs back");
    assert!(state.animating);
    compositor.wait_still();
    assert_eq!(compositor.screenshot().pixel(side), [0x80; 3]);

    swipe(&compositor, four_fingers(1_000_000, (0.5, 0.7), (0.5, 0.4), 160, 0));
    let state = compositor.state();
    assert_eq!((state.view, state.dock), (View::Overview, true), "a long swipe up opens the overview");
    compositor.wait_still();

    swipe(&compositor, four_fingers(2_000_000, (0.5, 0.3), (0.5, 0.35), 96, 160));
    assert_eq!(compositor.state().view, View::Overview, "a short swipe down stays");
    compositor.wait_still();

    swipe(&compositor, four_fingers(3_000_000, (0.5, 0.3), (0.5, 0.6), 160, 0));
    let state = compositor.state();
    assert_eq!((state.view, state.active_workspace), (View::Ribbon, start), "a long swipe down closes it");
}

#[test]
fn four_fingers_sideways_and_down_keep_moving_the_ribbon() {
    let compositor = Compositor::start_rotated("1520x952", 0);
    let _windows = three_columns(&compositor);
    compositor.wait_still();
    let start = compositor.active_workspace();

    swipe(&compositor, four_fingers(0, (0.4, 0.5), (0.8, 0.5), 160, 0));
    assert_eq!(compositor.focused_app().as_deref(), Some("test.b"), "right: the previous column");
    compositor.wait_still();

    compositor.action(Action::FocusWorkspaceDown);
    compositor.wait_still();
    assert_eq!(compositor.active_workspace(), start + 1);
    swipe(&compositor, four_fingers(1_000_000, (0.5, 0.3), (0.5, 0.7), 160, 0));
    let state = compositor.state();
    assert_eq!((state.view, state.active_workspace), (View::Ribbon, start), "down: the workspace above");
}

/// Four fingers around `center` whose distance from it goes from `from` to `to` times the
/// starting one over `ms`, then held for `hold_ms`.
fn four_pinch(t0: u64, center: (f64, f64), from: f64, to: f64, ms: u64, hold_ms: u64) -> Events {
    let offsets = [(-0.2, -0.2), (0.2, -0.2), (0.2, 0.2), (-0.2, 0.2)];
    let at = |s: usize, k: f64| (center.0 + offsets[s].0 * k, center.1 + offsets[s].1 * k);
    let mut events: Events = (0..4).map(|s| (t0 + s as u64 * 8_000, s as u32, "down", at(s, from))).collect();
    let steps = ms / 8;
    for i in 1..=steps + hold_ms / 8 {
        let k = from + (to - from) * i.min(steps) as f64 / steps as f64;
        events.extend((0..4).map(|s| (t0 + 100_000 + i * 8_000, s as u32, "motion", at(s, k))));
    }
    events
}

#[test]
fn four_fingers_gathering_zoom_out_to_the_overview_and_spreading_back() {
    let compositor = Compositor::start_rotated("1520x952", 0);
    let w = TestWindow::open(&compositor.wayland, "test.a", 0xff808080);
    wait_for("first buffer", || (w.drawn_width.load(Ordering::Relaxed) > 0).then_some(()));
    compositor.wait_still();
    let side = (20, 476);

    let short = four_pinch(0, (0.5, 0.5), 1.0, 0.85, 96, 160);
    compositor.replay_events(&short);
    assert_ne!(compositor.screenshot().pixel(side), [0x80; 3], "the window shrinks with the fingers");
    assert_eq!(compositor.state().view, View::Ribbon);
    compositor.replay_events(&lift(&short));
    assert_eq!(compositor.state().view, View::Ribbon, "a small, slow gather springs back");
    compositor.wait_still();
    assert_eq!(compositor.screenshot().pixel(side), [0x80; 3]);

    swipe(&compositor, four_pinch(1_000_000, (0.5, 0.5), 1.0, 0.4, 160, 0));
    let state = compositor.state();
    assert_eq!((state.view, state.dock), (View::Overview, true), "gathering opens the overview");
    compositor.wait_still();

    swipe(&compositor, four_pinch(2_000_000, (0.5, 0.5), 1.0, 0.4, 160, 0));
    assert_eq!(compositor.state().view, View::Overview, "gathering again in the overview does nothing");
    compositor.wait_still();

    swipe(&compositor, four_pinch(3_000_000, (0.5, 0.5), 0.5, 0.6, 96, 160));
    assert_eq!(compositor.state().view, View::Overview, "a small, slow spread stays");
    compositor.wait_still();

    swipe(&compositor, four_pinch(4_000_000, (0.5, 0.5), 0.5, 1.0, 160, 0));
    assert_eq!(compositor.state().view, View::Ribbon, "spreading leaves it");
}

/// Three fingers landing together at `from` and moving to `to` over `ms`.
fn three_fingers(t0: u64, from: (f64, f64), to: (f64, f64), ms: u64) -> Events {
    four_fingers(t0, from, to, ms, 0).into_iter().filter(|e| e.1 < 3).collect()
}

#[test]
fn gestures_follow_their_bindings() {
    let config = "[gestures]\nthree.up = \"overview\"\nthree.left = \"control-center\"\nfour.pinch_in = \"none\"\n";
    let compositor = Compositor::start_configured("1520x952", 0, config);
    let _windows = three_columns(&compositor);
    compositor.wait_still();
    let start = compositor.active_workspace();

    swipe(&compositor, four_pinch(0, (0.5, 0.5), 1.0, 0.4, 160, 0));
    assert_eq!(compositor.state().view, View::Ribbon, "gathering is unbound");

    swipe(&compositor, three_fingers(1_000_000, (0.5, 0.7), (0.5, 0.4), 160));
    let state = compositor.state();
    assert_eq!((state.view, state.active_workspace), (View::Overview, start), "three fingers up open the overview");
    compositor.wait_still();

    swipe(&compositor, three_fingers(2_000_000, (0.5, 0.3), (0.5, 0.6), 160));
    assert_eq!(compositor.state().view, View::Ribbon, "and down leave it");
    compositor.wait_still();

    swipe(&compositor, three_fingers(3_000_000, (0.6, 0.5), (0.3, 0.5), 160));
    assert!(compositor.state().control_center, "three fingers left open the control center");
    assert_eq!(compositor.focused_app().as_deref(), Some("test.c"), "and move no column");
}
