mod common;

use std::{fs, sync::atomic::Ordering};

use common::{Compositor, Events, client::TestWindow, drag, four_fingers, four_pinch, left_pull, lift, swipe, wait_for};
use subline_ipc::{Action, EdgeKind, EdgeOutcome, Event, FeedbackKind, Request, Response, Socket, View};

const RED: (u32, [u8; 3]) = (0xffc02020, [0xc0, 0x20, 0x20]);
const BLUE: (u32, [u8; 3]) = (0xff2040c0, [0x20, 0x40, 0xc0]);
const GREEN: (u32, [u8; 3]) = (0xff20a040, [0x20, 0xa0, 0x40]);

fn open(compositor: &Compositor, app: &str, color: u32) -> TestWindow {
    let w = TestWindow::open(&compositor.wayland, app, color);
    wait_for(app, || (compositor.focused_app()? == app).then_some(()));
    wait_for("first buffer", || (w.drawn_width.load(Ordering::Relaxed) > 0).then_some(()));
    w
}

fn at(compositor: &Compositor) -> (usize, View) {
    let state = compositor.state();
    (state.active_workspace, state.view)
}

/// Each cell's apps with their tiles, row by row.
fn cells(compositor: &Compositor) -> Vec<Vec<(String, [i32; 4])>> {
    compositor
        .state()
        .workspaces
        .iter()
        .map(|w| w.columns.iter().map(|c| (c.window.app_id.clone().unwrap_or_default(), c.tile.expect("a grid tile"))).collect())
        .collect()
}

fn apps(compositor: &Compositor, cell: usize) -> Vec<String> {
    cells(compositor)[cell].iter().map(|(a, _)| a.clone()).collect()
}

/// Three fingers moving from `from` to `to` and held there, not yet lifted.
fn three_held(from: (f64, f64), to: (f64, f64)) -> Events {
    four_fingers(0, from, to, 160, 200).into_iter().filter(|e| e.1 < 3).collect()
}

/// The bounding box of `color` on screen: left, top, right, bottom.
fn bounds(shot: &common::Shot, color: [u8; 3]) -> Option<(usize, usize, usize, usize)> {
    let mut found: Option<(usize, usize, usize, usize)> = None;
    for y in (40..952).step_by(2) {
        for x in (0..1520).step_by(2) {
            if shot.pixel((x, y)) == color {
                let b = found.get_or_insert((x, y, x, y));
                *b = (b.0.min(x), b.1.min(y), b.2.max(x), b.3.max(y));
            }
        }
    }
    found
}

#[test]
fn the_default_workspace_action_goes_to_the_middle_cell() {
    let compositor = Compositor::start_rotated("1520x952", 0);
    let _a = open(&compositor, "test.a", RED.0);
    compositor.send(Request::Workspace(9));
    compositor.wait_still();
    assert_eq!(at(&compositor), (8, View::Home), "once the cells rest");
    compositor.action(Action::FocusDefaultWorkspace);
    assert_eq!(at(&compositor), (4, View::Ribbon), "the middle of three by three");
    assert_eq!(compositor.focused_app().as_deref(), Some("test.a"));
}

#[test]
fn any_grid_starts_on_its_middle_cell() {
    for (config, middle) in [("count = 5\ncolumns = 5\ndefault = 1\n", 12), ("count = 1\ncolumns = 3\n", 1), ("count = 4\ncolumns = 2\n", 7)] {
        let compositor = Compositor::start_configured("1520x952", 0, &format!("version = 1\n[workspaces]\n{config}"));
        assert_eq!(at(&compositor), (middle, View::Home), "{config}");
        compositor.send(Request::Workspace(1));
        compositor.action(Action::FocusDefaultWorkspace);
        assert_eq!(at(&compositor).0, middle, "{config}");
    }
}

#[test]
fn a_login_starts_on_the_middle_cell_and_windows_split_it() {
    let compositor = Compositor::start_rotated("1520x952", 0);
    let state = compositor.state();
    assert_eq!(state.grid, Some([3, 3]));
    assert_eq!(state.workspaces.len(), 9);
    assert_eq!(at(&compositor), (4, View::Home), "the middle of nine, empty: home");

    let _a = open(&compositor, "test.a", RED.0);
    wait_for("the ribbon", || (compositor.state().view == View::Ribbon).then_some(()));
    assert_eq!(cells(&compositor)[4], [("test.a".to_owned(), [0, 0, 1520, 920])], "the first fills the cell under the strip");

    let b = open(&compositor, "test.b", BLUE.0);
    assert_eq!(cells(&compositor)[4], [("test.a".to_owned(), [0, 0, 760, 920]), ("test.b".to_owned(), [760, 0, 760, 920])], "the second takes half");
    wait_for("b at half the width", || (b.drawn_width.load(Ordering::Relaxed) == 760).then_some(()));
    let _c = open(&compositor, "test.c", GREEN.0);
    assert_eq!(cells(&compositor)[4][1..], [("test.b".to_owned(), [760, 0, 760, 460]), ("test.c".to_owned(), [760, 460, 760, 460])], "the third halves the focused one, the long way");
    assert!(cells(&compositor).iter().enumerate().all(|(i, c)| i == 4 || c.is_empty()), "nothing goes to another cell");
    compositor.wait_still();
    compositor.tap((0.25, 0.5));
    assert_eq!(compositor.focused_app().as_deref(), Some("test.a"), "a tap focuses the tile");
    compositor.tap((0.75, 0.8));
    assert_eq!(compositor.focused_app().as_deref(), Some("test.c"));

    compositor.action(Action::CycleColumnWidth);
    assert_eq!(cells(&compositor)[4][2].1, [760, 307, 760, 613], "two thirds of its split");
    compositor.action(Action::FocusWorkspaceUp);
    assert_eq!(compositor.focused_app().as_deref(), Some("test.b"), "the key goes to the tile above first");
    compositor.action(Action::FocusColumnLeft);
    assert_eq!(compositor.focused_app().as_deref(), Some("test.a"));
    compositor.action(Action::FocusColumnLeft);
    compositor.wait_still();
    assert_eq!(at(&compositor), (3, View::Home), "past the cell's edge: the empty cell beside");

    drop(b);
    wait_for("b gone", || (apps(&compositor, 4) == ["test.a", "test.c"]).then_some(()));
    assert_eq!(cells(&compositor)[4][1].1, [760, 0, 760, 920], "c takes b's place back");
}

#[test]
fn moving_a_window_trades_tiles_then_crosses_into_the_next_cell() {
    let compositor = Compositor::start_rotated("1520x952", 0);
    let _a = open(&compositor, "test.a", RED.0);
    let _b = open(&compositor, "test.b", BLUE.0);
    compositor.action(Action::MoveColumnLeft);
    assert_eq!(apps(&compositor, 4), ["test.b", "test.a"]);
    compositor.action(Action::MoveColumnRight);
    assert_eq!(apps(&compositor, 4), ["test.a", "test.b"]);

    compositor.action(Action::MoveColumnRight);
    assert_eq!(at(&compositor), (5, View::Ribbon), "the focus goes along");
    assert_eq!(cells(&compositor)[5], [("test.b".to_owned(), [0, 0, 1520, 920])], "filling the empty cell");
    assert_eq!(cells(&compositor)[4], [("test.a".to_owned(), [0, 0, 1520, 920])]);
    compositor.action(Action::MoveColumnRight);
    assert_eq!(compositor.active_workspace(), 5, "nothing right of the last column");

    compositor.action(Action::FocusColumnLeft);
    compositor.action(Action::MoveColumnRight);
    assert_eq!(apps(&compositor, 5), ["test.b", "test.a"], "it shares the tile focused there");
    assert_eq!(cells(&compositor)[5][1].1, [760, 0, 760, 920]);
    assert_eq!(at(&compositor), (5, View::Ribbon));
    compositor.send(Request::Workspace(5));
    compositor.wait_still();
    assert_eq!(at(&compositor), (4, View::Home), "the emptied cell shows home");
}

#[test]
fn a_shadow_in_the_next_cell_stays_out_of_the_view() {
    let compositor = Compositor::start_rotated("1520x952", 0);
    let _a = open(&compositor, "test.a", RED.0);
    let b = TestWindow::open_with_shadow(&compositor.wayland, "test.b", BLUE.0, 12);
    wait_for("b", || (compositor.focused_app()? == "test.b").then_some(()));
    compositor.action(Action::MoveColumnRight);
    assert_eq!(apps(&compositor, 5), ["test.b"]);
    wait_for("b fills its cell", || (b.drawn_width.load(Ordering::Relaxed) == 1520).then_some(()));
    compositor.action(Action::FocusColumnLeft);
    compositor.wait_still();
    assert_eq!(at(&compositor), (4, View::Ribbon));

    // b's buffer reaches 12 px past its tile, into this cell's right edge.
    let shot = compositor.screenshot();
    for x in [1508, 1514, 1519] {
        assert_eq!(shot.pixel((x, 500)), RED.1, "x {x}: a's, not b's shadow");
    }
}

#[test]
fn three_finger_swipes_go_cell_by_cell_and_stop_at_the_edges() {
    // The traces were held with the bottom port up.
    let compositor = Compositor::start("1520x952");
    let _a = open(&compositor, "test.a", RED.0);
    let _b = open(&compositor, "test.b", BLUE.0);
    compositor.wait_still();
    let steps = [
        ("three-finger-right.jsonl", (3, View::Home), "content follows the fingers: the cell to the left, empty"),
        ("three-finger-right.jsonl", (3, View::Home), "the grid's left edge"),
        ("three-finger-left.jsonl", (4, View::Ribbon), "back, whichever tile"),
        ("three-finger-left.jsonl", (5, View::Home), ""),
        ("three-finger-left.jsonl", (5, View::Home), "the right edge"),
        ("three-finger-up.jsonl", (8, View::Home), "the row below"),
        ("three-finger-up.jsonl", (8, View::Home), "the bottom edge"),
        ("three-finger-down.jsonl", (5, View::Home), ""),
        ("three-finger-down.jsonl", (2, View::Home), ""),
        ("three-finger-down.jsonl", (2, View::Home), "the top edge"),
    ];
    for (trace, want, why) in steps {
        compositor.replay(trace);
        compositor.wait_still();
        assert_eq!(at(&compositor), want, "{trace}: {why}");
    }
}

#[test]
fn a_held_swipe_shows_the_next_cell_and_rubber_bands_at_the_edge() {
    let compositor = Compositor::start_rotated("1520x952", 0);
    let _a = open(&compositor, "test.a", RED.0);
    compositor.send(Request::Workspace(6));
    let _b = open(&compositor, "test.b", BLUE.0);
    compositor.send(Request::Workspace(5));
    compositor.wait_still();

    // Three tenths of the width to the left, held.
    let held = three_held((0.7, 0.5), (0.4, 0.5));
    compositor.replay_events(&held);
    let shot = compositor.screenshot();
    assert_eq!(shot.pixel((1000, 500)), RED.1, "the current cell follows the fingers");
    assert_eq!(shot.pixel((1164, 500)), BLUE.1, "the next cell comes in beside it");
    compositor.replay_events(&lift(&held));
    compositor.wait_still();
    assert_eq!(compositor.active_workspace(), 4, "held and let go short of halfway: back");

    compositor.action(Action::FocusColumnRight);
    compositor.wait_still();
    assert_eq!(compositor.active_workspace(), 5);
    compositor.replay_events(&held);
    let shot = compositor.screenshot();
    assert_eq!(shot.pixel((1420, 500)), BLUE.1, "nothing beyond the last column: it hardly moves");
    compositor.replay_events(&lift(&held));
    compositor.wait_still();
    assert_eq!(compositor.active_workspace(), 5);
}

#[test]
fn the_overview_from_far_enough_shows_the_grid_whole_and_still() {
    let compositor = Compositor::start_configured("1520x952", 0, "version = 1\n[overview]\nzoom = 0.22\n");
    let _a = open(&compositor, "test.a", RED.0);
    compositor.send(Request::Workspace(6));
    let _b = open(&compositor, "test.b", BLUE.0);
    compositor.send(Request::Workspace(2));
    let _c = open(&compositor, "test.c", GREEN.0);
    compositor.send(Request::Workspace(5));
    compositor.wait_still();
    compositor.action(Action::Overview);
    compositor.wait_still();
    assert_eq!(compositor.state().view, View::Overview);

    let shot = compositor.screenshot();
    let (a, b, c) = (bounds(&shot, RED.1).unwrap(), bounds(&shot, BLUE.1).unwrap(), bounds(&shot, GREEN.1).unwrap());
    assert_eq!(a.1, b.1, "cells of a row line up");
    assert_eq!(a.0, c.0, "cells of a column line up");
    assert!(b.0 > a.2 && a.1 > c.3, "apart: {a:?} {b:?} {c:?}");
    let pitch = (b.0 - a.0, a.1 - c.1);
    for (cell, near) in [(a, 0), (b, 1), (c, 2)] {
        assert!(cell.0 > 20 && cell.2 < 1500 && cell.1 > 40 && cell.3 < 940, "all in sight ({near}): {cell:?}");
    }

    // Going to the next cell slides the whole sheet: nothing moves against anything else.
    compositor.action(Action::FocusColumnRight);
    let moving = compositor.screenshot();
    // b takes the focus ring, drawn over its edges as it comes: a and c show the sheet.
    let (a2, c2) = (bounds(&moving, RED.1).unwrap(), bounds(&moving, GREEN.1).unwrap());
    assert_eq!((a2.0, a2.2), (c2.0, c2.2), "still aligned while it moves");
    assert_eq!(a2.1 - c2.1, pitch.1);
    compositor.wait_still();

    // The empty cell below b is a slot: a tap goes there, to its home.
    let settled = compositor.screenshot();
    let b3 = bounds(&settled, BLUE.1).unwrap();
    let slot = ((b3.0 + b3.2) / 2, (b3.1 + b3.3) / 2 + pitch.1);
    compositor.tap((slot.0 as f64 / 1520.0, slot.1 as f64 / 952.0));
    assert_eq!(at(&compositor), (8, View::Home));
}

#[test]
fn the_dock_on_an_empty_cells_home_goes_to_a_running_apps_cell() {
    let compositor = Compositor::start_rotated("1520x952", 0);
    let _a = open(&compositor, "test.a", RED.0);
    compositor.send(Request::Workspace(1));
    compositor.wait_still();
    assert_eq!(at(&compositor), (0, View::Home));
    let tile = (((1520 - 76) / 2 + 12 + 26) as f64 / 1520.0, (952.0 - 54.0) / 952.0);
    compositor.tap(tile);
    assert_eq!(at(&compositor), (4, View::Ribbon));
    assert_eq!(compositor.focused_app().as_deref(), Some("test.a"));
}

/// A session saved from a three by three grid: three tiles in the middle cell (a third, then
/// the rest halved), one in the cell right of it, which was current.
fn restore(start: &str) -> (Compositor, Vec<TestWindow>, std::path::PathBuf) {
    let dir = std::env::temp_dir().join(format!("subline-grid-session-{start}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(dir.join("subline")).unwrap();
    fs::create_dir_all(dir.join("applications")).unwrap();
    let empty = r#"{"active":0,"columns":[]}"#;
    let middle = r#"{"active":1,"columns":[{"app_id":"test.a","width":"full"},{"app_id":"test.b","width":"full"},{"app_id":"test.c","width":"full"}],
        "tiles":{"split":{"ratio":0.3333333333333333,"first":"leaf","second":{"split":{"ratio":0.5,"first":"leaf","second":"leaf"}}}}}"#;
    let right = r#"{"active":0,"columns":[{"app_id":"test.d","width":"full"}],"tiles":"leaf"}"#;
    let saved = [empty, empty, empty, empty, middle, right, empty, empty, empty].join(",");
    fs::write(dir.join("subline/session.json"), format!(r#"{{"active":5,"grid":[3,3],"workspaces":[{saved}],"widths":{{}}}}"#)).unwrap();
    for app in ["a", "b", "c", "d"] {
        fs::write(dir.join(format!("applications/test.{app}.desktop")), "[Desktop Entry]\nType=Application\nName=T\nExec=true\n").unwrap();
    }
    fs::write(dir.join("subline/config.toml"), format!("version = 1\n[workspaces]\nstart = \"{start}\"\n")).unwrap();
    let compositor = Compositor::start_with("1520x952", 0, &["--session"], &[("XDG_STATE_HOME", &dir), ("XDG_DATA_HOME", &dir), ("XDG_CONFIG_HOME", &dir)]);
    let windows = ["d", "c", "a", "b"]
        .iter()
        .map(|app| {
            let w = TestWindow::open(&compositor.wayland, &format!("test.{app}"), 0xff303030);
            wait_for("drawn", || (w.drawn_width.load(Ordering::Relaxed) > 0).then_some(()));
            w
        })
        .collect();
    let middle_cell = |c: &Compositor| cells(c)[4].clone();
    let want = [("test.a", [0, 0, 507, 920]), ("test.b", [507, 0, 507, 920]), ("test.c", [1014, 0, 506, 920])].map(|(a, t)| (a.to_owned(), t));
    wait_for("the middle cell as it was", || (middle_cell(&compositor) == want).then_some(()));
    assert_eq!(apps(&compositor, 5), ["test.d"]);
    (compositor, windows, dir)
}

#[test]
fn a_restored_grid_comes_back_in_shape_on_the_default_cell() {
    let (compositor, _windows, dir) = restore("default");
    wait_for("the middle cell's b", || (compositor.focused_app()? == "test.b").then_some(()));
    assert_eq!(at(&compositor), (4, View::Ribbon), "the default cell, with its focused tile");
    let saved = || fs::read_to_string(dir.join("subline/session.json")).ok();
    wait_for("saved", || saved().filter(|t| t.contains("\"active\": 4") && t.contains("\"split\"")).map(drop));
    let text = saved().unwrap();
    assert!(text.contains("\"grid\"") && text.contains("\"split\""), "{text}");
    assert_eq!(text.matches("\"columns\"").count(), 9, "every cell is saved: {text}");
    drop(compositor);
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn a_restored_grid_starts_where_it_was_left() {
    let (compositor, _windows, dir) = restore("last");
    wait_for("d's cell", || (compositor.focused_app()? == "test.d").then_some(()));
    assert_eq!(at(&compositor), (5, View::Ribbon));
    drop(compositor);
    let _ = fs::remove_dir_all(&dir);
}

/// Three windows: a red one in the middle cell, blue below left, green top right; current is
/// the middle.
fn three_cells(compositor: &Compositor) -> Vec<TestWindow> {
    let a = open(compositor, "test.a", RED.0);
    compositor.send(Request::Workspace(7));
    let b = open(compositor, "test.b", BLUE.0);
    compositor.send(Request::Workspace(3));
    let c = open(compositor, "test.c", GREEN.0);
    compositor.send(Request::Workspace(5));
    compositor.wait_still();
    vec![a, b, c]
}

fn level(compositor: &Compositor) -> (View, bool) {
    let state = compositor.state();
    (state.view, state.whole)
}

#[test]
fn the_glance_action_goes_straight_to_the_whole_grid_and_back_to_the_ribbon() {
    let compositor = Compositor::start_configured("1520x952", 0, common::TWO_STAGES);
    let _windows = three_cells(&compositor);
    assert_eq!(level(&compositor), (View::Ribbon, false));
    compositor.action(Action::OverviewWhole);
    compositor.wait_still();
    assert_eq!(level(&compositor), (View::Overview, true), "from the ribbon, in one go");
    let red = bounds(&compositor.screenshot(), RED.1).unwrap();
    assert!(red.2 - red.0 < 400, "at the whole grid's zoom: {red:?}");
    compositor.action(Action::OverviewWhole);
    compositor.wait_still();
    assert_eq!(level(&compositor), (View::Ribbon, false), "again: back to the ribbon");

    compositor.action(Action::Overview);
    compositor.wait_still();
    assert_eq!(level(&compositor), (View::Overview, false));
    compositor.action(Action::OverviewWhole);
    compositor.wait_still();
    assert_eq!(level(&compositor), (View::Overview, true), "from the overview, a level on");
}

#[test]
fn the_glance_action_is_the_overview_where_no_stage_lies_beyond_it() {
    let compositor = Compositor::start_configured("1520x952", 0, "version = 1\n[overview]\nfit = true\n");
    let _windows = three_cells(&compositor);
    compositor.action(Action::OverviewWhole);
    compositor.wait_still();
    assert_eq!(level(&compositor), (View::Overview, true), "fitted, the overview is the whole grid");
    compositor.action(Action::OverviewWhole);
    compositor.wait_still();
    assert_eq!(level(&compositor), (View::Ribbon, false));
}

#[test]
fn the_overview_called_again_shows_the_whole_grid_and_a_tap_goes_there() {
    let compositor = Compositor::start_configured("1520x952", 0, &format!("{}list = true\n", common::TWO_STAGES));
    let _windows = three_cells(&compositor);
    compositor.action(Action::Overview);
    compositor.wait_still();
    assert_eq!(level(&compositor), (View::Overview, false));
    let a = bounds(&compositor.screenshot(), RED.1).unwrap();
    assert!((a.2 - a.0).abs_diff(760) <= 2, "the overview at its zoom, 0.5: {a:?}");

    compositor.action(Action::Overview);
    compositor.wait_still();
    assert_eq!(level(&compositor), (View::Overview, true), "again: the whole grid");
    let shot = compositor.screenshot();
    let (a, b, c) = (bounds(&shot, RED.1).unwrap(), bounds(&shot, BLUE.1).unwrap(), bounds(&shot, GREEN.1).unwrap());
    for cell in [a, b, c] {
        assert!(cell.0 > 190 && cell.2 < 1512 && cell.1 >= 40 && cell.3 < 870, "in sight, clear of the list and the dock: {cell:?}");
    }
    let pitch = (a.0 - b.0, b.1 - a.1);
    assert!((c.0 - a.0).abs_diff(pitch.0) <= 2 && (a.1 - c.1).abs_diff(pitch.1) <= 2, "cells line up: {a:?} {b:?} {c:?}");
    assert!(a.2 - a.0 < 400, "smaller than the overview's: {a:?}");

    // Another cell becoming current moves nothing: the whole view is the grid's, not the cell's.
    compositor.action(Action::FocusColumnLeft);
    assert!(close(bounds(&compositor.screenshot(), RED.1).unwrap(), a), "while it moves");
    compositor.wait_still();
    assert!(close(bounds(&compositor.screenshot(), RED.1).unwrap(), a));
    assert_eq!(level(&compositor), (View::Overview, true));

    // A tap on green's tile goes straight to it.
    compositor.tap((((c.0 + c.2) / 2) as f64 / 1520.0, ((c.1 + c.3) / 2) as f64 / 952.0));
    assert_eq!((compositor.active_workspace(), level(&compositor)), (2, (View::Ribbon, false)));
    assert_eq!(compositor.focused_app().as_deref(), Some("test.c"));
    compositor.wait_still();

    // A tap on an empty cell goes to its home: the one right of blue's.
    compositor.action(Action::Overview);
    compositor.action(Action::Overview);
    compositor.wait_still();
    let b = bounds(&compositor.screenshot(), BLUE.1).unwrap();
    compositor.tap((((b.0 + b.2) / 2 + pitch.0) as f64 / 1520.0, ((b.1 + b.3) / 2) as f64 / 952.0));
    assert_eq!((compositor.active_workspace(), compositor.state().view), (7, View::Home));

    compositor.send(Request::Workspace(5));
    compositor.action(Action::Overview);
    compositor.action(Action::Overview);
    compositor.action(Action::Overview);
    assert_eq!(level(&compositor), (View::Ribbon, false), "a third time leaves");
}

#[test]
fn the_cells_stand_the_gap_apart_and_the_whole_view_moves_into_the_lists_room() {
    let config = |more: &str| format!("version = 1\n[focus]\nborder = false\n[overview]\nlist = true\nfit = false\n{more}");
    let compositor = Compositor::start_configured("1520x952", 0, &config(""));
    let _windows = three_cells(&compositor);
    compositor.action(Action::Overview);
    compositor.wait_still();
    // a is the middle cell's, b the one down and left, c up and right: the gaps beside and
    // under a, and beside and over it. 4 % of the shorter side is 38 px; sampled every 2 px.
    let gaps = || {
        let shot = compositor.screenshot();
        let (a, b, c) = (bounds(&shot, RED.1).unwrap(), bounds(&shot, BLUE.1).unwrap(), bounds(&shot, GREEN.1).unwrap());
        ((a.0 - b.2, b.1 - a.3), (c.0 - a.2, a.1 - c.3))
    };
    let even = |((x, y), other): ((usize, usize), (usize, usize)), gap: usize| x.abs_diff(gap) <= 3 && y.abs_diff(gap) <= 3 && x.abs_diff(other.0) <= 2 && y.abs_diff(other.1) <= 2;
    let first = gaps();
    assert!(even(first, 39), "the gap each way: {first:?}");

    compositor.configure(&config("labels = false\n"));
    compositor.wait_still();
    assert_eq!(gaps(), first, "the labels take no room of their own");

    compositor.configure(&config("gap = 0\n"));
    wait_for("the cells to close up", || (gaps().0.1 < first.0.1).then_some(()));
    compositor.wait_still();
    assert!(even(gaps(), 1), "touching: {:?}", gaps());

    compositor.configure(&config("gap = 0.1\n"));
    wait_for("the cells to part", || (gaps().0.1 > first.0.1).then_some(()));
    compositor.wait_still();
    assert!(even(gaps(), 96), "a tenth of the shorter side: {:?}", gaps());

    compositor.configure(&config(""));
    compositor.action(Action::Overview);
    compositor.wait_still();
    assert_eq!(level(&compositor), (View::Overview, true));
    let whole = || {
        let shot = compositor.screenshot();
        (bounds(&shot, RED.1).unwrap(), bounds(&shot, BLUE.1).unwrap())
    };
    let (a, b) = whole();
    assert!(b.0 > 188, "right of the list: {b:?}");
    assert!(even(gaps(), 39), "the whole view keeps the gap: {:?}", gaps());

    compositor.configure(&config("labels = false\n").replace("list = true", "list = false"));
    wait_for("the grid to move", || (whole().1.0 < b.0).then_some(()));
    compositor.wait_still();
    let (a2, b2) = whole();
    assert!(b2.0 < b.0 && (a2.2 - a2.0).abs_diff(a.2 - a.0) <= 2, "centred in the list's room, at its own size: {a:?} {a2:?} {b2:?}");
    assert_eq!(level(&compositor), (View::Overview, true));
}

#[test]
fn fitted_the_overview_is_the_whole_grid_and_nothing_lies_beyond() {
    let compositor = Compositor::start_configured("1520x952", 0, "version = 1\n[overview]\nfit = true\nlist = true\n");
    let _windows = three_cells(&compositor);
    compositor.action(Action::Overview);
    compositor.wait_still();
    assert_eq!(level(&compositor), (View::Overview, true), "the overview is the whole grid");
    let shot = compositor.screenshot();
    let (a, b, c) = (bounds(&shot, RED.1).unwrap(), bounds(&shot, BLUE.1).unwrap(), bounds(&shot, GREEN.1).unwrap());
    for cell in [a, b, c] {
        assert!(cell.0 > 190 && cell.2 < 1512 && cell.1 >= 40 && cell.3 < 870, "in sight, clear of the list and the dock: {cell:?}");
    }
    assert!((a.0 - b.2).abs_diff(39) <= 3 && (b.1 - a.3).abs_diff(39) <= 3, "the gap each way: {a:?} {b:?}");
    compositor.action(Action::Overview);
    compositor.wait_still();
    assert_eq!(level(&compositor), (View::Ribbon, false), "Mod+O again leaves");

    swipe(&compositor, four_pinch(0, (0.5, 0.5), 1.0, 0.4, 160, 0));
    assert_eq!(level(&compositor), (View::Overview, true), "gathering opens it");
    compositor.wait_still();
    swipe(&compositor, four_pinch(1_000_000, (0.5, 0.5), 1.0, 0.4, 160, 0));
    assert_eq!(level(&compositor), (View::Overview, true), "and again goes no further");
    compositor.wait_still();
    swipe(&compositor, four_pinch(2_000_000, (0.5, 0.5), 0.5, 1.0, 160, 0));
    assert_eq!(level(&compositor), (View::Ribbon, false), "spreading leaves it at once");
    compositor.wait_still();

    // A grid that fits at the overview's zoom stays at it, the whole grid in sight.
    compositor.configure("version = 1\n[workspaces]\ncount = 1\ncolumns = 3\n[overview]\nzoom = 0.2\nfit = true\n");
    wait_for("one row", || (compositor.state().workspaces.len() == 3).then_some(()));
    compositor.action(Action::Overview);
    compositor.wait_still();
    assert_eq!(level(&compositor), (View::Overview, true));
    let a = bounds(&compositor.screenshot(), RED.1).unwrap();
    assert!((a.2 - a.0).abs_diff(304) <= 2, "at zoom 0.2: {a:?}");
}

#[test]
fn the_overview_gesture_again_goes_to_the_whole_grid_and_its_mirror_comes_back_a_level() {
    let compositor = Compositor::start_configured("1520x952", 0, common::TWO_STAGES);
    let _windows = three_cells(&compositor);
    let start = compositor.active_workspace();

    swipe(&compositor, four_pinch(0, (0.5, 0.5), 1.0, 0.4, 160, 0));
    assert_eq!(level(&compositor), (View::Overview, false));
    compositor.wait_still();
    let held = four_pinch(1_000_000, (0.5, 0.5), 1.0, 0.8, 96, 160);
    compositor.replay_events(&held);
    assert!(compositor.state().animating || bounds(&compositor.screenshot(), GREEN.1).is_some(), "the grid comes in with the fingers");
    compositor.replay_events(&lift(&held));
    assert_eq!(level(&compositor), (View::Overview, false), "a small, slow gather springs back");
    compositor.wait_still();
    swipe(&compositor, four_pinch(2_000_000, (0.5, 0.5), 1.0, 0.4, 160, 0));
    assert_eq!(level(&compositor), (View::Overview, true), "gathering again: the whole grid");
    compositor.wait_still();
    swipe(&compositor, four_pinch(3_000_000, (0.5, 0.5), 1.0, 0.4, 160, 0));
    assert_eq!(level(&compositor), (View::Overview, true), "and no further");
    compositor.wait_still();
    swipe(&compositor, four_pinch(4_000_000, (0.5, 0.5), 0.5, 1.0, 160, 0));
    assert_eq!(level(&compositor), (View::Overview, false), "spreading: back to the overview");
    compositor.wait_still();
    swipe(&compositor, four_pinch(5_000_000, (0.5, 0.5), 0.5, 1.0, 160, 0));
    assert_eq!(level(&compositor), (View::Ribbon, false), "and to the cell");
    compositor.wait_still();

    swipe(&compositor, four_fingers(6_000_000, (0.5, 0.7), (0.5, 0.4), 160, 0));
    compositor.wait_still();
    swipe(&compositor, four_fingers(7_000_000, (0.5, 0.7), (0.5, 0.4), 160, 0));
    assert_eq!(level(&compositor), (View::Overview, true), "four fingers up, twice");
    compositor.wait_still();
    swipe(&compositor, four_fingers(8_000_000, (0.5, 0.3), (0.5, 0.6), 160, 0));
    assert_eq!(level(&compositor), (View::Overview, false), "down a level");
    compositor.wait_still();
    swipe(&compositor, four_fingers(9_000_000, (0.5, 0.3), (0.5, 0.6), 160, 0));
    assert_eq!((compositor.active_workspace(), level(&compositor)), (start, (View::Ribbon, false)));

    compositor.action(Action::Overview);
    compositor.action(Action::Overview);
    compositor.wait_still();
    compositor.replay_events(&edge_up());
    assert_eq!(level(&compositor), (View::Overview, false), "the bottom edge lands in the overview");
}

/// Haptic ticks until the next top-edge drag ends, and how it ended.
fn ticks_to_release(events: &mut Socket) -> (usize, EdgeOutcome) {
    let mut ticks = 0;
    loop {
        match events.read_event().unwrap() {
            Event::Feedback { kind: FeedbackKind::Haptic, name, .. } if name == "tick" => ticks += 1,
            Event::EdgeEnded { edge: EdgeKind::Top, outcome } => return (ticks, outcome),
            _ => {}
        }
    }
}

#[test]
fn the_strips_left_pulled_further_zooms_out_further() {
    let compositor = Compositor::start_configured("1520x952", 0, common::TWO_STAGES);
    let _windows = three_cells(&compositor);
    let mut events = Socket::connect_to(&compositor.ipc).unwrap();
    assert_eq!(events.send(&Request::EventStream).unwrap(), Ok(Response::Handled));
    let red_width = || bounds(&compositor.screenshot(), RED.1).map(|b| b.2 - b.0);
    let pull = |mm: &[f64]| {
        let held = left_pull(mm);
        compositor.replay_events(&held);
        let width = red_width();
        compositor.replay_events(&lift(&held));
        width
    };
    let back = || {
        while level(&compositor) != (View::Ribbon, false) {
            compositor.action(Action::Overview);
        }
        compositor.wait_still();
    };
    assert!(red_width().unwrap() > 1500, "the window fills the screen");

    let width = pull(&[30.0]).unwrap();
    assert!(width.abs_diff(760) <= 2, "30 mm down the camera is at the overview's zoom: {width}");
    assert_eq!(ticks_to_release(&mut events), (1, EdgeOutcome::Overview));
    assert_eq!(level(&compositor), (View::Overview, false), "a short pull opens the overview");
    back();

    let held = left_pull(&[65.0]);
    compositor.replay_events(&held);
    let shot = compositor.screenshot();
    compositor.replay_events(&lift(&held));
    let width = bounds(&shot, RED.1).map(|b| b.2 - b.0).unwrap();
    assert!(width < 500, "further down it backs off on towards the whole grid: {width}");
    assert!(bounds(&shot, BLUE.1).is_some() && bounds(&shot, GREEN.1).is_some(), "the far cells come into sight");
    assert_eq!(ticks_to_release(&mut events), (2, EdgeOutcome::Whole));
    assert_eq!(level(&compositor), (View::Overview, true), "a long pull opens the whole grid");
    compositor.wait_still();
    let whole = red_width().unwrap();
    assert!(whole < width, "and springs on into it: {whole}");
    back();

    let width = pull(&[65.0, 4.0]).unwrap();
    assert!(width > 1300, "back up, the camera comes back with the finger: {width}");
    assert_eq!(ticks_to_release(&mut events), (4, EdgeOutcome::Cancel));
    assert_eq!(level(&compositor), (View::Ribbon, false), "and letting go there cancels");
    compositor.wait_still();
    assert!(red_width().unwrap() > 1500);

    compositor.replay_finger(&drag((0.01, 0.004), (0.01, 20.0 / 118.4), 48));
    assert_eq!(ticks_to_release(&mut events), (1, EdgeOutcome::Whole));
    assert_eq!(level(&compositor), (View::Overview, true), "a flick down goes deepest");
    compositor.wait_still();

    pull(&[30.0]);
    assert_eq!(ticks_to_release(&mut events), (1, EdgeOutcome::Overview));
    assert_eq!(level(&compositor), (View::Overview, false), "from the whole grid a short pull is the overview");
    compositor.wait_still();
    let width = pull(&[55.0]).unwrap();
    assert!(width < 740, "from the overview the camera backs off only past it: {width}");
    assert_eq!(ticks_to_release(&mut events), (2, EdgeOutcome::Whole));
    assert_eq!(level(&compositor), (View::Overview, true), "and a long one the whole grid");
}

#[test]
fn a_grid_too_big_for_the_screen_pans_in_the_whole_view() {
    let compositor = Compositor::start_configured("1520x952", 0, "version = 1\n[overview]\nfit = true\n[workspaces]\ncount = 9\ncolumns = 9\n");
    compositor.send(Request::Workspace(41));
    let _a = open(&compositor, "test.a", RED.0);
    compositor.action(Action::Overview);
    compositor.wait_still();
    assert_eq!(level(&compositor), (View::Overview, true));
    let a = bounds(&compositor.screenshot(), RED.1).unwrap();

    compositor.replay_finger(&common::drag((0.5, 0.12), (0.5, 0.3), 300));
    compositor.wait_still();
    let moved = bounds(&compositor.screenshot(), RED.1).unwrap();
    assert!(moved.1 > a.1 + 20, "the grid follows the finger down: {a:?} {moved:?}");
    assert_eq!((compositor.active_workspace(), level(&compositor)), (40, (View::Overview, true)), "panning goes nowhere");

    compositor.replay_finger(&common::drag((0.5, 0.12), (0.5, 0.9), 300));
    compositor.wait_still();
    let far = bounds(&compositor.screenshot(), RED.1).unwrap();
    compositor.replay_finger(&common::drag((0.5, 0.12), (0.5, 0.5), 300));
    compositor.wait_still();
    assert_eq!(bounds(&compositor.screenshot(), RED.1), Some(far), "it stops at the grid's edge");
}

fn close(a: (usize, usize, usize, usize), b: (usize, usize, usize, usize)) -> bool {
    [(a.0, b.0), (a.1, b.1), (a.2, b.2), (a.3, b.3)].iter().all(|(x, y)| x.abs_diff(*y) <= 2)
}

/// One finger up from the bottom edge 30% of the height and resting there: the overview's stage.
fn edge_up() -> Events {
    let mut events: Events = vec![(0, 0, "down", (0.5, 0.998))];
    events.extend((1..30u64).map(|i| (i * 16_000, 0, "motion", (0.5, 0.998 - 0.3 * (i.min(19) as f64 / 19.0)))));
    events.push((30 * 16_000, 0, "up", (0.0, 0.0)));
    events
}

/// Home is drawn once and moved: swiping between empty cells redraws none of it; typing does.
#[test]
fn home_is_drawn_once_and_moved_until_it_changes() {
    let compositor = Compositor::start_rotated("952x1520", 0);
    compositor.wait_still();
    let bakes = || compositor.state().home_bakes;
    compositor.screenshot();

    let swipe = |from: f64, to: f64| {
        let held = three_held((from, 0.5), (to, 0.5));
        compositor.replay_events(&held);
        compositor.screenshot();
        compositor.replay_events(&lift(&held));
        compositor.screenshot();
        compositor.wait_still();
        compositor.screenshot();
    };
    let drawn = bakes();
    swipe(0.8, 0.2);
    assert_eq!(at(&compositor), (5, View::Home), "the empty cell beside");
    swipe(0.2, 0.8);
    assert_eq!(at(&compositor), (4, View::Home));
    assert_eq!(bakes(), drawn, "the cells moved home's picture without drawing it again");

    // Scrolling the apps moves the grid's layer: home is not drawn again for each offset.
    let drawn = bakes();
    compositor.replay_finger(&common::drag((0.5, 0.8), (0.5, 0.6), 300));
    compositor.wait_still();
    compositor.screenshot();
    assert_eq!(bakes(), drawn, "scrolled without drawing home again");

    let drawn = bakes();
    compositor.tap((476.0 / 952.0, 176.0 / 1520.0));
    compositor.wait_still();
    compositor.screenshot();
    assert!(bakes() > drawn, "the search's caret draws home again");
    let drawn = bakes();
    compositor.tap(common::keys::letter('f'));
    compositor.screenshot();
    assert!(bakes() > drawn, "so does a letter typed");
}

#[test]
fn the_dock_fades_out_while_the_cells_move_and_back_in_in_place() {
    let compositor = Compositor::start_configured("1520x952", 0, "version = 1\n[dock]\npinned = [\"test.pinned\"]\n");
    compositor.wait_still();
    let fade = || compositor.state().dock_fade;
    assert_eq!((at(&compositor), fade()), ((4, View::Home), 1000));

    let little = three_held((0.6, 0.5), (0.54, 0.5));
    compositor.replay_events(&little);
    let partly = fade();
    assert!(partly > 0 && partly < 1000, "a little of the way, a little faded: {partly}");
    compositor.replay_events(&lift(&little));
    compositor.wait_still();
    assert_eq!((at(&compositor), fade()), ((4, View::Home), 1000), "let go short: back, and in again");

    let far = three_held((0.8, 0.5), (0.2, 0.5));
    compositor.replay_events(&far);
    assert_eq!(fade(), 0, "gone well before the next cell is in");
    compositor.replay_events(&lift(&far));
    assert!(fade() < 100, "still out while the cells settle: {}", fade());
    compositor.wait_still();
    assert_eq!((at(&compositor), fade()), ((5, View::Home), 1000), "in again once they are still");

    compositor.action(Action::FocusColumnLeft);
    wait_for("faded by a key's move", || (fade() < 500).then_some(()));
    compositor.wait_still();
    assert_eq!((at(&compositor), fade()), ((4, View::Home), 1000));
}

fn sizes(compositor: &Compositor) -> Vec<(usize, Option<[usize; 2]>)> {
    compositor.state().grids.into_iter().map(|g| (g.number, g.size)).collect()
}

#[test]
fn a_grid_has_its_own_size_and_the_keys_keep_to_it() {
    let compositor = Compositor::start_configured("1520x952", 0, "version = 1\n[workspaces]\nsize_2 = \"5x1\"\n");
    let _a = open(&compositor, "test.a", RED.0);
    compositor.send(Request::Grid(2));
    compositor.wait_still();
    let state = compositor.state();
    assert_eq!((state.grid_index, state.workspaces.len(), state.active_workspace), (1, 5, 2), "five in a row, on the middle one");
    assert_eq!(sizes(&compositor), [(1, Some([3, 3])), (2, Some([1, 5]))]);
    compositor.action(Action::FocusWorkspaceDown);
    assert_eq!(at(&compositor), (2, View::Home), "one row: nothing below");
    for _ in 0..3 {
        compositor.action(Action::FocusColumnRight);
    }
    assert_eq!(at(&compositor), (4, View::Home), "the row's end");
    compositor.send(Request::Grid(1));
    compositor.wait_still();
    let state = compositor.state();
    assert_eq!((state.workspaces.len(), state.active_workspace, state.view), (9, 4, View::Ribbon), "grid 1 as it was");
}

#[test]
fn a_grids_size_changes_around_its_middle() {
    let config = |size: &str| format!("version = 1\n[workspaces]\n{size}");
    let compositor = Compositor::start_configured("1520x952", 0, &config("size_2 = \"5x5\"\n"));
    let _a = open(&compositor, "test.a", RED.0);
    compositor.send(Request::Grid(2));
    let _b = open(&compositor, "test.b", BLUE.0);
    compositor.send(Request::Workspace(1));
    let _c = open(&compositor, "test.c", GREEN.0);
    compositor.send(Request::Workspace(9));
    let _d = open(&compositor, "test.d", 0xff808080);
    assert_eq!((apps(&compositor, 12), apps(&compositor, 0), apps(&compositor, 8)), (vec!["test.b".to_owned()], vec!["test.c".to_owned()], vec!["test.d".to_owned()]));

    compositor.configure(&config("size_2 = \"3x3\"\n"));
    wait_for("three by three", || (compositor.state().workspaces.len() == 9).then_some(()));
    assert_eq!(apps(&compositor, 4), ["test.b"], "the middle stays the middle");
    assert_eq!(apps(&compositor, 0), ["test.c"], "a corner past the edge goes to the nearest cell");
    assert_eq!(apps(&compositor, 2), ["test.d"], "the cell beside the middle's corner keeps its place to it");
    assert_eq!(compositor.active_workspace(), 2, "the current cell goes with it");
    assert_eq!(sizes(&compositor), [(1, Some([3, 3])), (2, Some([3, 3]))]);

    compositor.configure(&config("count = 1\nsize_2 = \"5x5\"\n"));
    wait_for("five by five", || (compositor.state().workspaces.len() == 25).then_some(()));
    assert_eq!((apps(&compositor, 12), apps(&compositor, 8)), (vec!["test.b".to_owned()], vec!["test.d".to_owned()]));
    assert_eq!(sizes(&compositor), [(1, Some([1, 3])), (2, Some([5, 5]))], "grid 1 follows the shared size alone");
    compositor.send(Request::Grid(1));
    assert_eq!(apps(&compositor, 1), ["test.a"], "grid 1's middle row is its only one");
}

#[test]
fn the_whole_view_lays_out_a_grid_by_its_own_size() {
    let compositor = Compositor::start_configured("1520x952", 0, "version = 1\n[overview]\nzoom = 0.22\nfit = true\nlist = true\n[workspaces]\nsize_1 = \"5x1\"\n");
    assert_eq!(compositor.state().workspaces.len(), 5);
    compositor.send(Request::Workspace(1));
    let _a = open(&compositor, "test.a", RED.0);
    compositor.send(Request::Workspace(3));
    let _b = open(&compositor, "test.b", BLUE.0);
    compositor.send(Request::Workspace(5));
    let _c = open(&compositor, "test.c", GREEN.0);
    compositor.send(Request::Workspace(3));
    compositor.wait_still();
    compositor.action(Action::Overview);
    compositor.wait_still();
    assert_eq!(level(&compositor), (View::Overview, true));
    let shot = compositor.screenshot();
    let (a, b, c) = (bounds(&shot, RED.1).unwrap(), bounds(&shot, BLUE.1).unwrap(), bounds(&shot, GREEN.1).unwrap());
    assert!(a.1 == b.1 && b.1 == c.1, "one row: {a:?} {b:?} {c:?}");
    assert!(a.2 < b.0 && b.2 < c.0, "left to right: {a:?} {b:?} {c:?}");
    assert_eq!(b.0 - a.0, c.0 - b.0, "evenly");
    assert!(a.0 > 0 && c.2 < 1518, "all in sight: {a:?} {c:?}");
}

#[test]
fn a_restored_grid_comes_back_to_its_own_size() {
    let dir = std::env::temp_dir().join(format!("subline-grid-session-sizes-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(dir.join("subline")).unwrap();
    fs::create_dir_all(dir.join("applications")).unwrap();
    let cell = |app: &str| format!(r#"{{"active":0,"columns":[{{"app_id":"{app}","width":"full"}}],"tiles":"leaf"}}"#);
    let empty = r#"{"active":0,"columns":[]}"#.to_owned();
    let first: Vec<String> = (0..9).map(|i| if i == 4 { cell("test.a") } else { empty.clone() }).collect();
    let second: Vec<String> = (0..5).map(|i| if i == 4 { cell("test.b") } else { empty.clone() }).collect();
    let saved = format!(
        r#"{{"grids":[{{"active":4,"workspaces":[{}],"display":""}},{{"active":4,"workspaces":[{}],"display":"","size":[1,5]}}],"grid":[3,3],"widths":{{}}}}"#,
        first.join(","),
        second.join(",")
    );
    fs::write(dir.join("subline/session.json"), saved).unwrap();
    for app in ["a", "b"] {
        fs::write(dir.join(format!("applications/test.{app}.desktop")), "[Desktop Entry]\nType=Application\nName=T\nExec=true\n").unwrap();
    }
    fs::write(dir.join("subline/config.toml"), "version = 1\n[workspaces]\nsize_2 = \"5x1\"\n").unwrap();
    let compositor = Compositor::start_with("1520x952", 0, &["--session"], &[("XDG_STATE_HOME", &dir), ("XDG_DATA_HOME", &dir), ("XDG_CONFIG_HOME", &dir)]);
    let _windows: Vec<TestWindow> = ["a", "b"]
        .iter()
        .map(|app| {
            let w = TestWindow::open(&compositor.wayland, &format!("test.{app}"), 0xff303030);
            wait_for("drawn", || (w.drawn_width.load(Ordering::Relaxed) > 0).then_some(()));
            w
        })
        .collect();
    wait_for("b in grid 2", || compositor.state().grids.iter().find(|g| g.number == 2)?.windows.first().copied());
    compositor.send(Request::Grid(2));
    assert_eq!(compositor.state().workspaces.len(), 5);
    assert_eq!(apps(&compositor, 4), ["test.b"], "the row's last cell, as saved");
    let saved = || fs::read_to_string(dir.join("subline/session.json")).ok();
    wait_for("each grid's size saved", || saved()?.contains("\"size\": [\n        1,\n        5\n      ]").then_some(()));
    drop(compositor);
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn the_whole_view_is_at_its_own_size() {
    let config = |zoom: &str| format!("version = 1\n[focus]\nborder = false\n[overview]\nwhole_zoom = {zoom}\n");
    let compositor = Compositor::start_configured("1520x952", 0, &config("0.25"));
    let _windows = three_cells(&compositor);
    compositor.action(Action::Overview);
    compositor.action(Action::Overview);
    compositor.wait_still();
    assert_eq!(level(&compositor), (View::Overview, true));
    let width = || {
        let a = bounds(&compositor.screenshot(), RED.1).unwrap();
        (a.2 - a.0) as f64
    };
    let at_quarter = width();
    compositor.configure(&config("0.15"));
    wait_for("the grid to shrink", || (width() < at_quarter - 10.0).then_some(()));
    compositor.wait_still();
    let ratio = width() / at_quarter;
    assert!((ratio - 0.6).abs() < 0.02, "in proportion: {ratio}");
}

#[test]
fn fitted_at_a_glance_the_whole_grid_fits_whatever_its_size_says() {
    let config = |more: &str| format!("version = 1\n[focus]\nborder = false\n[overview]\nlist = true\n{more}");
    let compositor = Compositor::start_configured("1520x952", 0, &config("fit = true\n"));
    let _windows = three_cells(&compositor);
    compositor.action(Action::Overview);
    compositor.wait_still();
    let fitted = bounds(&compositor.screenshot(), RED.1).unwrap();
    compositor.action(Action::Overview);
    compositor.wait_still();

    compositor.configure(&config("whole_fit = true\nwhole_zoom = 0.15\n"));
    compositor.action(Action::Overview);
    compositor.wait_still();
    assert_eq!(level(&compositor), (View::Overview, false), "the overview first");
    compositor.action(Action::Overview);
    compositor.wait_still();
    assert_eq!(level(&compositor), (View::Overview, true));
    let shot = compositor.screenshot();
    let (a, b, c) = (bounds(&shot, RED.1).unwrap(), bounds(&shot, BLUE.1).unwrap(), bounds(&shot, GREEN.1).unwrap());
    assert!((a.2 - a.0).abs_diff(fitted.2 - fitted.0) <= 2, "at the zoom the whole grid fits at, not 0.15: {a:?} {fitted:?}");
    for cell in [a, b, c] {
        assert!(cell.0 > 190 && cell.2 < 1512 && cell.1 >= 40 && cell.3 < 870, "in sight: {cell:?}");
    }
}

/// One row of nine cells: red in the middle (current), green right of it, blue at the end.
fn nine_in_a_row(compositor: &Compositor) -> Vec<TestWindow> {
    let a = open(compositor, "test.a", RED.0);
    compositor.send(Request::Workspace(6));
    let c = open(compositor, "test.c", GREEN.0);
    compositor.send(Request::Workspace(9));
    let b = open(compositor, "test.b", BLUE.0);
    compositor.send(Request::Workspace(5));
    compositor.wait_still();
    vec![a, b, c]
}

/// Saved where `SUBLINE_FOLLOW_SHOTS` says, to look at.
fn keep_shot(compositor: &Compositor, name: &str) {
    if let Some(dir) = std::env::var_os("SUBLINE_FOLLOW_SHOTS") {
        let path = std::path::Path::new(&dir).join(format!("{name}.png"));
        compositor.send(Request::Screenshot { path, output: None, shown: false });
    }
}

fn nine_at_a_glance(more: &str) -> (Compositor, Vec<TestWindow>) {
    let config = format!("version = 1\n[focus]\nborder = false\n[workspaces]\ncount = 1\ncolumns = 9\n[overview]\nfit = false\nwhole_zoom = 0.2\n{more}");
    let compositor = Compositor::start_configured("1520x952", 0, &config);
    let windows = nine_in_a_row(&compositor);
    compositor.action(Action::Overview);
    compositor.action(Action::Overview);
    compositor.wait_still();
    assert_eq!(level(&compositor), (View::Overview, true));
    (compositor, windows)
}

#[test]
fn at_a_glance_the_view_holds_still_unless_it_follows() {
    let (compositor, _windows) = nine_at_a_glance("whole_follow = false\n");
    let a = bounds(&compositor.screenshot(), RED.1).unwrap();
    compositor.action(Action::FocusColumnRight);
    compositor.action(Action::FocusColumnRight);
    compositor.wait_still();
    assert!(close(bounds(&compositor.screenshot(), RED.1).unwrap(), a), "still, the current cell off the screen or not");
    assert_eq!(compositor.active_workspace(), 6);
}

#[test]
fn following_at_a_glance_reveals_only_what_is_out_of_sight() {
    let (compositor, _windows) = nine_at_a_glance("follow = \"reveal\"\nwhole_follow = true\n");
    let a = bounds(&compositor.screenshot(), RED.1).unwrap();
    let c = bounds(&compositor.screenshot(), GREEN.1).unwrap();
    let pitch = c.0 - a.0;
    compositor.action(Action::FocusColumnRight);
    compositor.wait_still();
    assert!(close(bounds(&compositor.screenshot(), RED.1).unwrap(), a), "green is in sight: nothing moves");

    keep_shot(&compositor, "glance-reveal-before");
    compositor.action(Action::FocusColumnRight);
    compositor.wait_still();
    keep_shot(&compositor, "glance-reveal-after-right");
    let moved = bounds(&compositor.screenshot(), RED.1).unwrap();
    let by = a.0 - moved.0;
    assert!(by > 20 && by < pitch, "the next cell comes just into sight, less than a cell: {by} of {pitch}");
    assert_eq!(moved.2 - moved.0, a.2 - a.0);

    compositor.send(Request::Workspace(9));
    compositor.wait_still();
    let b = bounds(&compositor.screenshot(), BLUE.1).unwrap();
    assert!(b.0 > 228 && b.2 < 1512 && b.2 > 1300, "the far end in sight at the right: {b:?}");
}

#[test]
fn following_at_a_glance_to_the_middle_stops_at_the_grids_edge() {
    let (compositor, _windows) = nine_at_a_glance("follow = \"center\"\n");
    let a = bounds(&compositor.screenshot(), RED.1).unwrap();
    keep_shot(&compositor, "glance-center-before");
    compositor.action(Action::FocusColumnRight);
    compositor.wait_still();
    keep_shot(&compositor, "glance-center-after-right");
    let c = bounds(&compositor.screenshot(), GREEN.1).unwrap();
    assert!(close(c, a), "green comes where red was, the middle: {c:?} {a:?}");

    compositor.send(Request::Workspace(9));
    compositor.wait_still();
    let shot = compositor.screenshot();
    let b = bounds(&shot, BLUE.1).unwrap();
    assert!(b.0 > a.2 && b.2 < 1512, "the end cell no further than the grid's edge, right of the middle: {b:?} {a:?}");
}

#[test]
fn the_overview_revealing_keeps_its_view_while_the_current_cell_is_in_sight() {
    let config = |follow: &str| format!("version = 1\n[focus]\nborder = false\n[overview]\nlist = true\nfit = false\nzoom = 0.28\nfollow = \"{follow}\"\n");
    let compositor = Compositor::start_configured("1520x952", 0, &config("reveal"));
    let a = open(&compositor, "test.a", RED.0);
    compositor.send(Request::Workspace(6));
    let b = open(&compositor, "test.b", BLUE.0);
    compositor.send(Request::Workspace(4));
    let c = open(&compositor, "test.c", GREEN.0);
    compositor.send(Request::Workspace(5));
    compositor.wait_still();
    let _windows = (a, b, c);
    compositor.action(Action::Overview);
    compositor.wait_still();
    let red = || bounds(&compositor.screenshot(), RED.1).unwrap();
    let (a, b) = (red(), bounds(&compositor.screenshot(), BLUE.1).unwrap());
    let middle = a.0;
    keep_shot(&compositor, "reveal-before");

    compositor.action(Action::FocusColumnRight);
    assert!(close(red(), a), "while it would move");
    compositor.wait_still();
    keep_shot(&compositor, "reveal-after-right");
    assert!(close(red(), a) && close(bounds(&compositor.screenshot(), BLUE.1).unwrap(), b), "blue is in sight: the tiles stay");
    assert_eq!(compositor.active_workspace(), 5);

    compositor.action(Action::FocusColumnLeft);
    compositor.action(Action::FocusColumnLeft);
    compositor.wait_still();
    keep_shot(&compositor, "reveal-after-left-twice");
    let g = bounds(&compositor.screenshot(), GREEN.1).unwrap();
    let moved = red();
    assert!(g.0 > 228 && g.0 < middle, "green comes just past the list, short of the middle: {g:?} {middle}");
    assert_eq!(moved.0 - a.0, g.0 - (2 * a.0 - b.0), "the sheet moves as one, by just that much");

    compositor.configure(&config("center"));
    compositor.wait_still();
    let g = bounds(&compositor.screenshot(), GREEN.1).unwrap();
    assert_eq!(g.0.abs_diff(middle) <= 2, true, "to the middle once it centres: {g:?} {middle}");
    keep_shot(&compositor, "center-before");
    compositor.action(Action::FocusColumnRight);
    compositor.wait_still();
    keep_shot(&compositor, "center-after-right");
    assert!(red().0.abs_diff(middle) <= 2, "centring moves red to the middle");
}

#[test]
fn a_hand_pan_in_the_revealing_overview_lands_on_a_cell() {
    let config = "version = 1\n[focus]\nborder = false\n[overview]\nfit = false\nzoom = 0.28\nfollow = \"reveal\"\n";
    let compositor = Compositor::start_configured("1520x952", 0, config);
    let _a = open(&compositor, "test.a", RED.0);
    compositor.send(Request::Workspace(6));
    let _b = open(&compositor, "test.b", BLUE.0);
    compositor.send(Request::Workspace(5));
    compositor.action(Action::Overview);
    compositor.wait_still();
    let a = bounds(&compositor.screenshot(), RED.1).unwrap();
    compositor.action(Action::FocusColumnRight);
    compositor.wait_still();
    assert!(close(bounds(&compositor.screenshot(), RED.1).unwrap(), a));

    // The finger takes the sheet from where it is shown and lets it land on red, in the middle.
    compositor.replay_finger(&common::drag((0.5, 0.5), (0.55, 0.5), 600));
    compositor.wait_still();
    assert_eq!(compositor.active_workspace(), 4);
    assert!(close(bounds(&compositor.screenshot(), RED.1).unwrap(), a), "red where it was, the middle");
    compositor.action(Action::Overview);
    compositor.wait_still();
    assert_eq!(level(&compositor), (View::Ribbon, false));
    assert_eq!(compositor.focused_app().as_deref(), Some("test.a"));
}

#[test]
fn a_swipe_out_of_a_cell_leaves_its_focus_where_it_was() {
    let compositor = Compositor::start_rotated("1520x952", 0);
    let _a = open(&compositor, "test.a", RED.0);
    let _b = open(&compositor, "test.b", BLUE.0);
    compositor.wait_still();
    let cell = compositor.active_workspace();
    assert_eq!(cells(&compositor)[cell][0].1[0], 0, "a on the left");

    // The first finger lands on a's tile.
    swipe(&compositor, common::three_fingers(1_000_000, (0.45, 0.5), (0.15, 0.5), 250));
    compositor.wait_still();
    assert_eq!(compositor.active_workspace(), cell + 1);
    assert_eq!(compositor.state().workspaces[cell].active_column, 1, "b still focused there");
    swipe(&compositor, common::three_fingers(2_000_000, (0.45, 0.5), (0.75, 0.5), 250));
    compositor.wait_still();
    assert_eq!(compositor.active_workspace(), cell);
    assert_eq!(compositor.focused_app().as_deref(), Some("test.b"));
}
