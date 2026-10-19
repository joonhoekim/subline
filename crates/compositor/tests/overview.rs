mod common;

use std::sync::atomic::Ordering;

use common::{Compositor, client::TestWindow, drag, four_fingers, four_pinch, left_pull, lift, swipe, three_fingers, wait_for};
use subline_ipc::{Action, EdgeKind, EdgeOutcome, Event, FeedbackKind, Request, Response, Socket, View};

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
    let compositor = Compositor::start_fixed("1520x952", 0);
    let _windows = three_columns(&compositor);
    compositor.action(Action::FocusColumnLeft);
    compositor.wait_still();
    assert_eq!(compositor.focused_app().as_deref(), Some("test.b"));

    // At zoom 0.5 each full-width column is a 760 px tile; the one right of center is c.
    enter_overview(&compositor);
    compositor.replay_finger(&[(0, 0.9, 0.5)]);
    assert_eq!(compositor.state().view, View::Ribbon, "a tap returns to the ribbon");
    assert_eq!(compositor.focused_app().as_deref(), Some("test.c"));
    compositor.wait_still();

    // Dragging the zoomed-out ribbon right travels 1/0.5 as far: two columns back to a.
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
    let compositor = Compositor::start_fixed("1520x952", 0);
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
    compositor.wait_still();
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
    compositor.wait_still();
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
fn tapping_a_tiles_close_button_closes_it() {
    let compositor = Compositor::start_fixed("1520x952", 0);
    let windows = three_columns(&compositor);
    enter_overview(&compositor);
    // c's tile is 760x460 at the center, from y 254; its label row is the 36 px above it, the
    // button's middle 18 px in from the row's right end. The window's own corner is the tile.
    compositor.replay_finger(&[(0, 1122.0 / 1520.0, 270.0 / 952.0)]);
    assert_eq!(compositor.state().view, View::Ribbon, "the window's corner is not the button");
    assert!(!windows[2].closed.load(Ordering::Relaxed));
    compositor.wait_still();
    enter_overview(&compositor);
    compositor.replay_finger(&[(0, 1122.0 / 1520.0, 236.0 / 952.0)]);
    wait_for("c to close", || (!apps(&compositor).contains(&"test.c".to_owned())).then_some(()));
    assert!(windows[2].closed.load(Ordering::Relaxed));
    assert!(!windows[1].closed.load(Ordering::Relaxed));
    assert_eq!(compositor.state().view, View::Overview, "closing stays in the overview");
}

#[test]
fn with_no_gap_the_labels_lie_over_the_tiles_and_their_buttons_still_close() {
    let compositor = Compositor::start_configured("1520x952", 0, &format!("{}[overview]\ngap = 0\n", common::FIXED));
    let windows = three_columns(&compositor);
    enter_overview(&compositor);
    // c's tile is 760x460 at the center, from y 254: its label row now the tile's top 36 px,
    // the button's middle 18 px in from the right end. Above the tile is b's workspace.
    let shot = compositor.screenshot();
    assert_ne!(shot.pixel((1122, 272)), [0x80; 3], "the button over the window");
    assert_eq!(shot.pixel((760, 400)), [0x80; 3], "the window below the row");
    compositor.replay_finger(&[(0, 1122.0 / 1520.0, 236.0 / 952.0)]);
    assert_eq!(compositor.state().view, View::Ribbon, "above the tile is no button");
    assert!(!windows[2].closed.load(Ordering::Relaxed));
    compositor.wait_still();
    enter_overview(&compositor);
    compositor.replay_finger(&[(0, 1122.0 / 1520.0, 272.0 / 952.0)]);
    wait_for("c to close", || (!apps(&compositor).contains(&"test.c".to_owned())).then_some(()));
    assert_eq!(compositor.state().view, View::Overview, "closing stays in the overview");
}

#[test]
fn labels_at_the_bottom_lie_over_the_tiles_bottom_and_close_from_there() {
    let compositor = Compositor::start_configured("1520x952", 0, &format!("{}[overview]\nlabels_at = \"bottom\"\n", common::FIXED));
    let windows = three_columns(&compositor);
    enter_overview(&compositor);
    // c's tile is 760x460 at the center, from y 254 to 714: its label row the bottom 36 px.
    let shot = compositor.screenshot();
    assert_ne!(shot.pixel((1122, 696)), [0x80; 3], "the button over the window's bottom");
    assert_eq!(shot.pixel((1122, 272)), [0x80; 3], "nothing over its top");
    assert_eq!(shot.pixel((760, 400)), [0x80; 3]);
    compositor.replay_finger(&[(0, 1122.0 / 1520.0, 696.0 / 952.0)]);
    wait_for("c to close", || (!apps(&compositor).contains(&"test.c".to_owned())).then_some(()));
    assert!(windows[2].closed.load(Ordering::Relaxed));
    assert_eq!(compositor.state().view, View::Overview);
}

#[test]
fn the_list_and_the_tiles_labels_can_be_turned_off() {
    let compositor = Compositor::start_configured("1520x952", 0, &format!("{}[overview]\nlist = true\n", common::FIXED));
    let windows = three_columns(&compositor);
    let start = compositor.active_workspace();
    enter_overview(&compositor);
    // The list's first row lies over b's tile; c's label row, its X at 1122, over the backdrop.
    let (row, cross, backdrop) = ((150, 442), (1122, 236), (1300, 150));
    let shot = compositor.screenshot();
    assert_ne!(shot.pixel(row), [0x80; 3], "the list over b");
    assert_ne!(shot.pixel(cross), shot.pixel(backdrop), "c's close button");

    compositor.configure(&format!("{}[overview]\nlist = false\nlabels = false\n", common::FIXED));
    wait_for("the list to go", || (compositor.screenshot().pixel(row) == [0x80; 3]).then_some(()));
    let shot = compositor.screenshot();
    assert_eq!(shot.pixel(cross), shot.pixel(backdrop), "no label row");
    assert_eq!(compositor.state().view, View::Overview);

    compositor.replay_finger(&[(0, cross.0 as f64 / 1520.0, cross.1 as f64 / 952.0)]);
    assert_eq!(compositor.state().view, View::Ribbon, "where the X was is empty space");
    assert!(!windows[2].closed.load(Ordering::Relaxed));
    compositor.wait_still();
    enter_overview(&compositor);
    compositor.replay_finger(&[(0, row.0 as f64 / 1520.0, row.1 as f64 / 952.0)]);
    assert_eq!((compositor.state().view, compositor.active_workspace()), (View::Ribbon, start), "where a row was is b's tile");
    assert_eq!(compositor.focused_app().as_deref(), Some("test.b"));
}

#[test]
fn holding_a_workspaces_close_button_closes_its_windows() {
    let compositor = Compositor::start_configured("1520x952", 0, &format!("{}[overview]\nlist = true\n", common::DYNAMIC));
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
    compositor.wait_held();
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
    // A slow spring, for the frames below to catch the current row's slide under way.
    let compositor = Compositor::start_configured("1520x952", 0, &format!("{}[gesture]\nspring_omega = 8\n", common::FIXED));
    compositor.send(subline_ipc::Request::Workspace(3));
    let below = TestWindow::open(&compositor.wayland, "test.d", 0xff2060c0);
    wait_for("d", || (compositor.focused_app()? == "test.d").then_some(()));
    wait_for("first buffer", || (below.drawn_width.load(Ordering::Relaxed) > 0).then_some(()));
    compositor.send(subline_ipc::Request::Workspace(2));
    let _windows = three_columns(&compositor);
    enter_overview(&compositor);

    let blue = [0x20, 0x60, 0xc0];
    let below_x = |shot: &common::Shot| left_edge_of(shot, blue, 476).expect("the workspace below shows under the current one").0;
    let from = below_x(&compositor.screenshot());
    compositor.action(Action::FocusColumnLeft);
    // The view's follow takes the row below only from where it was to where it rests; the
    // current row's own slide would take it past and back. A late frame is still on that way.
    let mut seen = Vec::new();
    for _ in 0..40 {
        if !compositor.state().animating {
            break;
        }
        seen.push(below_x(&compositor.screenshot()));
    }
    compositor.wait_still();
    let to = below_x(&compositor.screenshot());
    assert!(seen.iter().all(|x| (from.min(to)..=from.max(to)).contains(x)), "the workspace below goes from {from} to {to} only: {seen:?}");
}

#[test]
fn vertical_drags_move_between_workspaces_from_tiles_too() {
    let compositor = Compositor::start_fixed("1520x952", 0);
    let windows = three_columns(&compositor);
    let start = compositor.active_workspace();
    enter_overview(&compositor);

    // c's tile is at the center; below it is an empty workspace.
    compositor.replay_finger(&drag((0.5, 0.55), (0.5, 0.25), 300));
    compositor.wait_still();
    assert_eq!(compositor.active_workspace(), start + 1, "a drag up on a tile goes down a workspace");
    assert_eq!(compositor.state().view, View::Overview);

    // Now c's tile shows above, its lower part from the top down to y 216.
    compositor.replay_finger(&drag((0.5, 0.12), (0.5, 0.38), 300));
    compositor.wait_still();
    assert_eq!(compositor.active_workspace(), start, "and down on one goes back up");

    compositor.replay_finger(&drag((0.5, 0.78), (0.5, 0.5), 300));
    compositor.wait_still();
    assert_eq!(compositor.active_workspace(), start + 1, "empty space moves the same way");
    assert!(windows.iter().all(|w| !w.closed.load(Ordering::Relaxed)), "no drag closes a window");
    assert_eq!(apps(&compositor).len(), 3);
}

#[test]
fn a_workspace_swipe_shows_no_close_button_to_press() {
    // The traces were held with the bottom port up: screen (x, y) is native (y, 1 - x).
    let compositor = Compositor::start_fixed("1520x952", 90);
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
    let compositor = Compositor::start_fixed("1520x952", 0);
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

#[test]
fn four_fingers_gathering_zoom_out_to_the_overview_and_spreading_back() {
    let compositor = Compositor::start_fixed("1520x952", 0);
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
    assert_eq!(compositor.state().view, View::Overview, "gathering again over ribbons does nothing: they have no whole view");
    compositor.wait_still();

    swipe(&compositor, four_pinch(3_000_000, (0.5, 0.5), 0.5, 0.6, 96, 160));
    assert_eq!(compositor.state().view, View::Overview, "a small, slow spread stays");
    compositor.wait_still();

    swipe(&compositor, four_pinch(4_000_000, (0.5, 0.5), 0.5, 1.0, 160, 0));
    assert_eq!(compositor.state().view, View::Ribbon, "spreading leaves it");
}

#[test]
fn gestures_follow_their_bindings() {
    let config = "[workspaces]\nmode = \"fixed\"\n[gestures]\nthree.up = \"overview\"\nthree.left = \"control-center\"\nfour.pinch_in = \"none\"\n";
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

#[test]
fn the_overview_zoom_follows_the_setting_as_it_changes() {
    let compositor = Compositor::start_fixed("1520x952", 0);
    let w = TestWindow::open(&compositor.wayland, "test.a", 0xffc02020);
    wait_for("first buffer", || (w.drawn_width.load(Ordering::Relaxed) > 0).then_some(()));
    enter_overview(&compositor);
    let width = || {
        let shot = compositor.screenshot();
        let xs: Vec<usize> = (0..1520).filter(|&x| shot.pixel((x, 476)) == [0xc0, 0x20, 0x20]).collect();
        xs.last().unwrap() - xs.first().unwrap() + 1
    };
    assert_eq!(width(), 760, "half the screen by default");

    std::fs::write(compositor.dir().join("subline/config.toml"), format!("{}[overview]\nzoom = 0.3\n", common::FIXED)).unwrap();
    wait_for("the new zoom", || (compositor.state().animating || width() != 760).then_some(()));
    compositor.wait_still();
    assert_eq!(width(), 456);
    assert_eq!(compositor.state().view, View::Overview);
}

#[test]
fn a_grid_changed_in_the_overview_shows_in_the_overview() {
    let compositor = Compositor::start_configured("1520x952", 0, common::TWO_STAGES);
    let _a = TestWindow::open(&compositor.wayland, "test.a", 0xff808080);
    wait_for("first buffer", || (_a.drawn_width.load(Ordering::Relaxed) > 0).then_some(()));
    compositor.wait_still();
    enter_overview(&compositor);

    compositor.send(subline_ipc::Request::Grid(2));
    let state = compositor.state();
    assert_eq!((state.grid_index, state.view, state.dock), (1, View::Overview, true), "a new, empty grid in the overview");
    compositor.send(subline_ipc::Request::Grid(1));
    assert_eq!((compositor.state().grid_index, compositor.state().view), (0, View::Overview), "and back");
    assert_eq!(compositor.state().grids.len(), 1, "the empty grid left goes");

    compositor.action(Action::Overview);
    assert!(compositor.state().whole);
    compositor.send(subline_ipc::Request::Grid(3));
    let state = compositor.state();
    assert_eq!((state.grid_index, state.view, state.whole), (2, View::Overview, true), "the whole grid stays whole");
}

#[test]
fn a_grid_on_another_display_opens_the_overview_there() {
    let compositor = Compositor::start_rotated("1520x952,1280x720", 0);
    enter_overview(&compositor);
    compositor.send(subline_ipc::Request::Grid(2));
    let state = compositor.state();
    let focused = state.displays.iter().position(|d| d.focused);
    assert_eq!((focused, state.grid_index, state.view), (Some(1), 1, View::Overview), "the monitor shows its grid in its overview");
}

#[test]
fn four_fingers_open_the_overview_with_no_windows() {
    let compositor = Compositor::start_rotated("1520x952", 0);
    assert_eq!(compositor.state().view, View::Home);
    swipe(&compositor, four_fingers(0, (0.5, 0.7), (0.5, 0.4), 160, 0));
    assert_eq!(compositor.state().view, View::Overview, "an empty grid has an overview too");
    compositor.wait_still();
    swipe(&compositor, four_fingers(1_000_000, (0.5, 0.3), (0.5, 0.6), 160, 0));
    assert_eq!(compositor.state().view, View::Home, "and leaving it comes back home");
}

#[test]
fn a_close_button_held_fills_only_on_its_own_display() {
    let compositor = Compositor::start_dynamic("1520x952,1520x952", 0);
    let _windows = three_columns(&compositor);
    enter_overview(&compositor);
    compositor.send(subline_ipc::Request::Grid(2));
    let _other = TestWindow::open(&compositor.wayland, "test.d", 0xff808080);
    wait_for("d", || (compositor.focused_app()? == "test.d").then_some(()));
    compositor.wait_still();
    _other.caught_up();
    compositor.wait_still();
    let before = compositor.screenshot_of(Some("headless-2"));

    // The touchscreen is the first display's: its first row's close button, as above.
    let button = (30.0 / 1520.0, 442.0 / 952.0);
    compositor.replay_events(&[(0, 0, "down", button)]);
    std::thread::sleep(std::time::Duration::from_millis(400));
    let held = compositor.screenshot_of(Some("headless-2"));
    compositor.replay_events(&[(400_000, 0, "up", (0.5, 0.05))]);
    let differ = (0..952).step_by(2).flat_map(|y| (0..400).step_by(2).map(move |x| (x, y))).filter(|&p| before.pixel(p) != held.pixel(p)).count();
    assert_eq!(differ, 0, "the other display's list stays as it was");
}

#[test]
fn where_there_is_no_stage_beyond_the_strips_left_pull_ends_at_the_overview() {
    let one_cell = "version = 1\n[workspaces]\ncount = 1\ncolumns = 1\n[overview]\nfit = false\n";
    for (config, whole) in [(common::FIXED, false), (one_cell, false), ("version = 1\n[overview]\nfit = true\n", true)] {
        let compositor = Compositor::start_configured("1520x952", 0, config);
        let w = TestWindow::open(&compositor.wayland, "test.a", 0xff808080);
        wait_for("first buffer", || (w.drawn_width.load(Ordering::Relaxed) > 0).then_some(()));
        compositor.wait_still();
        let mut events = Socket::connect_to(&compositor.ipc).unwrap();
        assert_eq!(events.send(&Request::EventStream).unwrap(), Ok(Response::Handled));
        let held = left_pull(&[65.0]);
        compositor.replay_events(&held);
        compositor.replay_events(&lift(&held));
        let mut ticks = 0;
        let outcome = loop {
            match events.read_event().unwrap() {
                Event::Feedback { kind: FeedbackKind::Haptic, .. } => ticks += 1,
                Event::EdgeEnded { edge: EdgeKind::Top, outcome } => break outcome,
                _ => {}
            }
        };
        assert_eq!((ticks, outcome), (1, EdgeOutcome::Overview), "{config}: one stage, one tick");
        let state = compositor.state();
        assert_eq!((state.view, state.whole), (View::Overview, whole), "{config}: fitted, the overview is the whole grid");
    }
}
