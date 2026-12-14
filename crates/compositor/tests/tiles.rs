mod common;

use std::{fs, sync::atomic::Ordering, time::Duration};

use common::{
    Compositor, Events,
    client::{Ask, TestWindow},
    drag, wait_for,
};
use subline_ipc::{Action, Request, Response, View};

/// Each cell's apps with their tiles.
fn cells(compositor: &Compositor) -> Vec<Vec<(String, [i32; 4])>> {
    compositor
        .state()
        .cells
        .iter()
        .map(|w| {
            w.tiles
                .iter()
                .map(|c| {
                    (
                        c.window.app_id.clone().unwrap_or_default(),
                        c.tile.unwrap_or_default(),
                    )
                })
                .collect()
        })
        .collect()
}

fn apps(compositor: &Compositor, cell: usize) -> Vec<String> {
    compositor.state().cells[cell]
        .tiles
        .iter()
        .map(|c| c.window.app_id.clone().unwrap_or_default())
        .collect()
}

fn tile(compositor: &Compositor, cell: usize, app: &str) -> [i32; 4] {
    cells(compositor)[cell]
        .iter()
        .find(|(a, _)| a == app)
        .unwrap_or_else(|| panic!("{app} in cell {cell}"))
        .1
}

/// Two windows side by side in the middle cell, at rest: a left, b right.
/// The overview of the middle cell at its zoom, the whole grid a stage beyond.
fn two() -> (Compositor, TestWindow, TestWindow) {
    let compositor = Compositor::new("1520x952")
        .config(&format!("{}list = true\n", common::TWO_STAGES))
        .start();
    let a = compositor.window("test.a");
    let b = compositor.window("test.b");
    compositor.wait_still();
    (compositor, a, b)
}

/// The path from `from` through each of `to`, 160 ms a leg, from `t0`.
fn path(t0: u64, from: (f64, f64), to: &[(f64, f64)]) -> Events {
    let mut points = vec![from];
    for &next in to {
        let last = *points.last().unwrap();
        points.extend(
            drag(last, next, 160)
                .into_iter()
                .skip(1)
                .map(|(_, x, y)| (x, y)),
        );
    }
    points
        .iter()
        .skip(1)
        .zip(0..)
        .map(|(&p, i)| (t0 + i * 16_000, 0, "motion", p))
        .collect()
}

/// Holds `from` past the long press, then moves through `to`, not yet letting go.
fn hold_and_move(compositor: &Compositor, from: (f64, f64), to: &[(f64, f64)]) -> u64 {
    compositor.replay_events(&[(0, 0, "down", from)]);
    compositor.wait_held();
    let events = path(700_000, from, to);
    compositor.replay_events(&events);
    events.last().map_or(700_000, |e| e.0)
}

/// Holds `from`, moves through `to` and lets go there.
fn hold_and_drop(compositor: &Compositor, from: (f64, f64), to: &[(f64, f64)]) {
    let t = hold_and_move(compositor, from, to);
    compositor.replay_events(&[(t + 8_000, 0, "up", *to.last().unwrap_or(&from))]);
}

#[test]
fn dragging_the_line_between_tiles_follows_the_finger_then_snaps_to_a_sixth() {
    let (compositor, a, b) = two();
    let mut events: Events = vec![(0, 0, "down", (0.5, 0.5))];
    events.extend(path(16_000, (0.5, 0.5), &[(0.62, 0.5)]));
    let t = events.last().unwrap().0;
    // Held still a while, so the release carries no speed.
    events.extend((1..=12).map(|i| (t + i * 16_000, 0, "motion", (0.62, 0.5))));
    compositor.replay_events(&events);
    assert_eq!(
        tile(&compositor, 4, "test.a"),
        [0, 0, 942, 920],
        "the line is under the finger"
    );
    assert_eq!(tile(&compositor, 4, "test.b"), [942, 0, 578, 920]);

    compositor.replay_events(&[(t + 13 * 16_000, 0, "up", (0.62, 0.5))]);
    compositor.wait_still();
    assert_eq!(
        tile(&compositor, 4, "test.a"),
        [0, 0, 1013, 920],
        "two thirds, the nearest sixth"
    );
    assert_eq!(tile(&compositor, 4, "test.b"), [1013, 0, 507, 920]);
    assert_eq!(
        a.touch.downs.load(Ordering::Relaxed) + b.touch.downs.load(Ordering::Relaxed),
        0,
        "the apps never saw the line's touch"
    );

    let mut events: Events = vec![(0, 0, "down", (1013.0 / 1520.0, 0.3))];
    events.extend(path(16_000, (1013.0 / 1520.0, 0.3), &[(0.99, 0.3)]));
    compositor.replay_events(&events);
    compositor.replay_events(&[(events.last().unwrap().0 + 8_000, 0, "up", (0.99, 0.3))]);
    compositor.wait_still();
    assert_eq!(
        tile(&compositor, 4, "test.b")[2],
        253,
        "no less than a sixth"
    );
}

#[test]
fn a_line_springing_into_place_stays_with_its_grid_when_the_display_shows_another() {
    let compositor = Compositor::start("1520x952");
    compositor.send(Request::grid(2));
    let _c = compositor.window("test.c");
    let _d = compositor.window("test.d");
    compositor.send(Request::grid(1));
    let _a = compositor.window("test.a");
    let _b = compositor.window("test.b");
    compositor.wait_still();
    let mut events: Events = vec![(0, 0, "down", (0.5, 0.5))];
    events.extend(path(16_000, (0.5, 0.5), &[(0.62, 0.5)]));
    let t = events.last().unwrap().0;
    events.extend((1..=12).map(|i| (t + i * 16_000, 0, "motion", (0.62, 0.5))));
    events.push((t + 13 * 16_000, 0, "up", (0.62, 0.5)));
    compositor.replay_events(&events);
    compositor.send(Request::grid(2));
    compositor.wait_still();
    assert_eq!(
        tile(&compositor, 4, "test.c"),
        [0, 0, 760, 920],
        "the other grid's line stays put"
    );
    compositor.send(Request::grid(1));
    compositor.wait_still();
    assert_eq!(
        tile(&compositor, 4, "test.a"),
        [0, 0, 1013, 920],
        "the line let go got to its sixth"
    );
}

#[test]
fn a_tile_held_by_its_line_trades_places_or_goes_beside_another() {
    let (compositor, _a, _b) = two();
    hold_and_drop(&compositor, (0.49, 0.5), &[(0.75, 0.5)]);
    assert_eq!(
        apps(&compositor, 4),
        ["test.b", "test.a"],
        "dropped on b's middle: they trade places"
    );
    assert_eq!(
        compositor.focused_app().as_deref(),
        Some("test.a"),
        "the moved one has the focus"
    );
    compositor.wait_still();

    hold_and_drop(&compositor, (0.51, 0.5), &[(0.25, 0.93)]);
    assert_eq!(apps(&compositor, 4), ["test.b", "test.a"]);
    assert_eq!(
        tile(&compositor, 4, "test.b"),
        [0, 0, 1520, 460],
        "a under b: b alone first, then split across"
    );
    assert_eq!(tile(&compositor, 4, "test.a"), [0, 460, 1520, 460]);
}

#[test]
fn dropping_a_tile_back_on_itself_changes_nothing() {
    let (compositor, _a, _b) = two();
    let before = cells(&compositor);
    hold_and_drop(&compositor, (0.49, 0.5), &[(0.75, 0.5), (0.25, 0.5)]);
    compositor.wait_still();
    assert_eq!(cells(&compositor), before);
    assert_eq!(
        compositor.focused_app().as_deref(),
        Some("test.a"),
        "the held one"
    );
}

#[test]
fn a_tile_held_at_the_screens_edge_goes_into_the_next_cell() {
    let (compositor, _a, _b) = two();
    let t = hold_and_move(&compositor, (0.51, 0.5), &[(0.998, 0.5)]);
    assert_eq!(
        compositor.cell(),
        common::at(1, 0),
        "the grid slid to the cell beyond the edge"
    );
    std::thread::sleep(Duration::from_millis(400));
    let events = path(t + 16_000, (0.998, 0.5), &[(0.5, 0.5)]);
    compositor.replay_events(&events);
    compositor.replay_events(&[(events.last().unwrap().0 + 8_000, 0, "up", (0.5, 0.5))]);
    assert_eq!(
        cells(&compositor)[5],
        [("test.b".to_owned(), [0, 0, 1520, 920])],
        "it fills the empty cell"
    );
    assert_eq!(apps(&compositor, 4), ["test.a"]);
    assert_eq!(
        (compositor.cell(), compositor.state().view),
        (common::at(1, 0), View::Cell)
    );
}

#[test]
fn maximizing_a_tile_fills_its_cell_until_a_new_window_comes() {
    let (compositor, _a, _b) = two();
    compositor.action(Action::MaximizeTile);
    let state = compositor.state();
    assert!(state.cells[4].maximized);
    assert_eq!(tile(&compositor, 4, "test.b"), [0, 0, 1520, 920]);
    assert_eq!(
        tile(&compositor, 4, "test.a"),
        [0, 0, 760, 920],
        "a stays behind in its place"
    );
    compositor.action(Action::MaximizeTile);
    assert!(!compositor.state().cells[4].maximized);
    assert_eq!(tile(&compositor, 4, "test.b"), [760, 0, 760, 920]);

    compositor.action(Action::MaximizeTile);
    let _c = compositor.window("test.c");
    assert!(
        !compositor.state().cells[4].maximized,
        "a new window lets it go"
    );
    assert_eq!(
        tile(&compositor, 4, "test.c"),
        [760, 460, 760, 460],
        "and shares b as ever"
    );
    compositor.wait_still();

    compositor.action(Action::MaximizeTile);
    assert!(compositor.state().cells[4].maximized);
    compositor.action(Action::FocusLeft);
    assert!(
        !compositor.state().cells[4].maximized,
        "focus going to another tile lets it go"
    );
}

#[test]
fn a_tap_or_a_drag_along_a_line_is_the_apps() {
    let (compositor, a, _b) = two();
    let before = cells(&compositor);
    compositor.tap((0.49, 0.5));
    compositor.tap((0.49, 0.5));
    wait_for("the tile beside the line touched", || {
        (a.touch.ups.load(Ordering::Relaxed) == 2).then_some(())
    });
    assert_eq!(a.touch.downs.load(Ordering::Relaxed), 2);
    assert!(
        !compositor.state().cells[4].maximized,
        "two taps on a line are the app's"
    );
    let mut events: Events = vec![(0, 0, "down", (0.49, 0.4))];
    events.extend(path(16_000, (0.49, 0.4), &[(0.49, 0.7)]));
    let t = events.last().unwrap().0;
    events.push((t + 16_000, 0, "up", (0.49, 0.7)));
    compositor.replay_events(&events);
    wait_for("the drag along the line in the app", || {
        (a.touch.ups.load(Ordering::Relaxed) == 3).then_some(())
    });
    assert!(a.touch.motions.load(Ordering::Relaxed) > 0);
    compositor.wait_still();
    assert_eq!(cells(&compositor), before, "the split stays where it was");
}

/// The middle of a tile's half in the overview of the middle cell at the default zoom.
const LEFT_HALF: (f64, f64) = (570.0 / 1520.0, 0.509);
const RIGHT_HALF: (f64, f64) = (950.0 / 1520.0, 0.509);

#[test]
fn in_the_overview_a_held_tile_trades_places_or_moves_to_an_empty_cell() {
    let (compositor, _a, _b) = two();
    compositor.action(Action::Overview);
    compositor.wait_still();
    hold_and_drop(&compositor, LEFT_HALF, &[RIGHT_HALF]);
    assert_eq!(apps(&compositor, 4), ["test.b", "test.a"]);
    assert_eq!(
        compositor.state().view,
        View::Overview,
        "still in the overview"
    );
    compositor.wait_still();

    hold_and_drop(&compositor, RIGHT_HALF, &[(0.89, 0.509)]);
    assert_eq!(
        apps(&compositor, 5),
        ["test.a"],
        "into the empty cell beside"
    );
    assert_eq!(apps(&compositor, 4), ["test.b"]);
}

#[test]
fn in_the_overview_a_held_tile_goes_to_another_grid_on_its_button() {
    let (compositor, _a, _b) = two();
    compositor.action(Action::Overview);
    compositor.wait_still();
    hold_and_drop(&compositor, RIGHT_HALF, &[common::grid_button(0, 1, false)]);
    let state = compositor.state();
    assert_eq!(apps(&compositor, 4), ["test.a"]);
    let grids: Vec<_> = state
        .grids
        .iter()
        .map(|g| (g.number, g.shown, g.windows.len()))
        .collect();
    assert_eq!(
        grids,
        [(1, true, 1), (2, false, 1)],
        "b in grid 2, made by letting it go on the new grid's button"
    );
    assert_eq!((state.grid, state.view), (1, View::Overview));

    compositor.wait_still();
    compositor.tap(common::grid_button(0, 1, false));
    compositor.wait_still();
    assert_eq!(compositor.state().grid, 2, "a tap shows the grid");
    assert_eq!(apps(&compositor, 4), ["test.b"]);

    compositor.action(Action::Overview);
    compositor.wait_still();
    compositor.tap(common::grid_button(0, 2, false));
    compositor.wait_still();
    let state = compositor.state();
    assert_eq!(
        (state.grid, state.view),
        (3, View::Overview),
        "the last button makes a new grid, shown in the overview"
    );
    assert_eq!(state.grids.len(), 3);
}

#[test]
fn a_dock_icon_dropped_on_an_empty_cell_in_the_overview_opens_the_app_there() {
    let data = std::env::temp_dir().join(format!("subline-tiles-{}", std::process::id()));
    let _ = fs::remove_dir_all(&data);
    fs::create_dir_all(data.join("applications")).unwrap();
    let marker = data.join("launched");
    let entry = format!(
        "[Desktop Entry]\nType=Application\nName=Launcher\nExec=touch {}\n",
        marker.display()
    );
    fs::write(data.join("applications/test.launcher.desktop"), entry).unwrap();
    let compositor = Compositor::new("1520x952")
        .envs(&[("XDG_DATA_HOME", &data)])
        .start();
    compositor.configure("[dock]\npinned = [\"test.launcher\"]\n");
    let _a = compositor.window("test.a");
    compositor.action(Action::Overview);
    compositor.wait_still();

    // The launcher is the first of two dock tiles, the running a after the separator.
    let launcher = (
        (1520.0 - (2.0 * 52.0 + 12.0 + 14.0 + 24.0)) / 2.0 + 12.0 + 26.0,
        952.0 - 54.0,
    );
    hold_and_drop(
        &compositor,
        (launcher.0 / 1520.0, launcher.1 / 952.0),
        &[(0.89, 0.5)],
    );
    wait_for("the launch", || marker.exists().then_some(()));
    let config = fs::read_to_string(compositor.dir().join("subline/config.toml")).unwrap();
    assert!(
        config.contains("pinned = [\"test.launcher\"]"),
        "still pinned: {config}"
    );

    let _l = TestWindow::open(&compositor.wayland, "test.launcher", 0xff808080);
    wait_for("the window in the cell it was dropped on", || {
        (apps(&compositor, 5) == ["test.launcher"]).then_some(())
    });
    assert_eq!(apps(&compositor, 4), ["test.a"]);
    assert_eq!(compositor.state().view, View::Overview);
    let _ = fs::remove_dir_all(&data);
}

fn settling(compositor: &Compositor, app: &str) -> Option<subline_ipc::Settling> {
    let id = compositor
        .state()
        .cells
        .iter()
        .flat_map(|w| &w.tiles)
        .find(|c| c.window.app_id.as_deref() == Some(app))?
        .window
        .id;
    compositor.state().displays[0]
        .settling
        .iter()
        .find(|s| s.id == id)
        .cloned()
}

#[test]
fn a_dropped_tile_keeps_the_fingers_speed_and_settles_from_its_held_up_size() {
    let (compositor, _a, _b) = two();
    compositor.configure(&format!(
        "{}list = true\n[gesture]\nspring_omega = 8\n",
        common::TWO_STAGES
    ));
    let t = hold_and_move(&compositor, (0.49, 0.5), &[(0.75, 0.5)]);
    compositor.wait_still();
    compositor.replay_events(&[(t + 300_000, 0, "up", (0.75, 0.5))]);
    let still = settling(&compositor, "test.a").expect("the dropped tile springs to its place");
    assert!(
        still.scale > 1000,
        "it shrinks back from held up, not at once: {still:?}"
    );
    assert!(
        still.thrown[0].abs() < 50,
        "let go still, it is not thrown: {still:?}"
    );
    compositor.wait_still();
    assert_eq!(compositor.state().displays[0].settling, [], "all at rest");

    hold_and_drop(&compositor, (0.49, 0.5), &[(0.75, 0.5)]);
    let thrown = settling(&compositor, "test.b").expect("the dropped tile springs to its place");
    assert!(
        thrown.thrown[0] > 1000,
        "let go moving right, it goes on at the finger's speed: {thrown:?}"
    );
    assert!(thrown.thrown[1].abs() < 50, "{thrown:?}");
    compositor.wait_still();
    assert_eq!(apps(&compositor, 4), ["test.a", "test.b"]);
}

fn id_of(compositor: &Compositor, app: &str) -> Option<u64> {
    Some(
        compositor
            .state()
            .cells
            .iter()
            .flat_map(|w| &w.tiles)
            .find(|c| c.window.app_id.as_deref() == Some(app))?
            .window
            .id,
    )
}

#[test]
fn a_second_window_fades_in_while_the_first_takes_its_half() {
    let compositor = Compositor::new("1520x952")
        .config("version = 1\n[gesture]\nspring_omega = 8\n")
        .start();
    let _a = compositor.window("test.a");
    compositor.wait_still();
    let full = tile(&compositor, 4, "test.a");

    let _b = TestWindow::open(&compositor.wayland, "test.b", 0xffff0000);
    let b = wait_for("b", || id_of(&compositor, "test.b"));
    let a = id_of(&compositor, "test.a").unwrap();
    let coming = wait_for("b fading in", || {
        compositor.state().displays[0]
            .appearing
            .iter()
            .find(|w| w.id == b && w.shown > 0)
            .cloned()
    });
    assert!(coming.shown < 1000, "it comes in, not at once: {coming:?}");
    assert!(
        compositor.state().displays[0]
            .appearing
            .iter()
            .all(|w| w.id != a),
        "a was there"
    );

    compositor.wait_still();
    let state = compositor.state();
    assert_eq!(state.displays[0].appearing, [], "b is all there");
    assert_eq!(state.displays[0].settling, [], "a rests");
    assert!(
        tile(&compositor, 4, "test.a")[2] < full[2],
        "a has its half"
    );
}

#[test]
fn a_closed_window_fades_where_it_was_and_the_other_springs_into_its_place() {
    closed_and_gone(|compositor, a, id| {
        compositor.send(Request::CloseWindow(id));
        wait_for("a to close", || {
            a.closed.load(Ordering::Relaxed).then_some(())
        });
        drop(a);
    });
}

#[test]
fn a_window_whose_app_is_gone_at_once_still_fades_where_it_was() {
    closed_and_gone(|_, a, _| drop(a));
}

/// a left of b in a cell; `close` takes a (with its id) away.
fn closed_and_gone(close: impl FnOnce(&Compositor, TestWindow, u64)) {
    let compositor = Compositor::new("1520x952")
        .config("version = 1\n[gesture]\nspring_omega = 8\n")
        .start();
    let a = TestWindow::open(&compositor.wayland, "test.a", 0xffff0000);
    wait_for("a", || {
        (compositor.focused_app()? == "test.a").then_some(())
    });
    wait_for("first buffer", || {
        (a.drawn_width.load(Ordering::Relaxed) > 0).then_some(())
    });
    let _b = compositor.window("test.b");
    compositor.wait_still();
    let [x, y, w, h] = tile(&compositor, 4, "test.a");
    let b = id_of(&compositor, "test.b").unwrap();
    assert!(tile(&compositor, 4, "test.b")[0] > x, "b on the right");

    close(&compositor, a, id_of(&compositor, "test.a").unwrap());
    let closing = wait_for("a's ghost", || {
        let state = compositor.state();
        (id_of(&compositor, "test.a").is_none() && !state.displays[0].closing.is_empty())
            .then(|| state.displays[0].closing.clone())
    });
    assert!(closing.iter().all(|&c| c > 0 && c <= 1000), "{closing:?}");
    let [r, g, _] = compositor
        .screenshot()
        .pixel(((x + w / 2) as usize, (y + h / 2) as usize));
    assert!(
        r as i32 > g as i32 + 10,
        "a's last frame still shows where it was, red over gray: {r} {g}"
    );
    assert!(
        compositor.state().displays[0]
            .settling
            .iter()
            .any(|s| s.id == b),
        "b springs from the right half to the whole cell"
    );

    compositor.wait_still();
    let state = compositor.state();
    assert!(state.displays[0].closing.is_empty(), "the ghost is gone");
    assert_eq!(state.displays[0].settling, [], "b rests");
    assert_eq!(cells(&compositor)[4].len(), 1);
}

const RED: (u32, [u8; 3]) = (0xffc02020, [0xc0, 0x20, 0x20]);
const GREEN: (u32, [u8; 3]) = (0xff20a040, [0x20, 0xa0, 0x40]);

fn open_colored(compositor: &Compositor, app: &str, color: u32) -> TestWindow {
    let w = TestWindow::open(&compositor.wayland, app, color);
    wait_for(app, || (compositor.focused_app()? == app).then_some(()));
    wait_for("first buffer", || {
        (w.drawn_width.load(Ordering::Relaxed) > 0).then_some(())
    });
    w
}

fn tile_of(compositor: &Compositor, app: &str) -> [i32; 4] {
    cells(compositor)
        .into_iter()
        .flatten()
        .find(|(a, _)| a == app)
        .unwrap_or_else(|| panic!("{app}"))
        .1
}

fn late(compositor: &Compositor, id: u64) -> Option<u32> {
    compositor.state().displays[0]
        .late
        .iter()
        .find(|l| l.id == id)
        .map(|l| l.shown)
}

#[test]
fn a_window_late_to_draw_its_new_size_covers_it_with_its_old_look_until_it_does() {
    let compositor = Compositor::start("1520x952");
    let _a = open_colored(&compositor, "test.a", RED.0);
    let b = open_colored(&compositor, "test.b", GREEN.0);
    compositor.wait_still();
    let id = id_of(&compositor, "test.b").unwrap();
    let was = tile_of(&compositor, "test.b");

    b.ask_now(Ask::Hold);
    compositor.action(Action::CycleSplit);
    let now = wait_for("b's new tile", || {
        Some(tile_of(&compositor, "test.b")).filter(|t| t != &was)
    });
    wait_for("b late, its old look over the new tile", || {
        (late(&compositor, id)? == 0).then_some(())
    });
    compositor.wait_still();
    assert_eq!(late(&compositor, id), Some(0), "still waiting for b");
    let area = compositor.state().work_area;
    let (left, right, y) = (
        (area[0] + now[0]) as usize,
        (area[0] + now[0] + now[2]) as usize,
        (area[1] + now[1] + now[3] / 2) as usize,
    );
    let shot = compositor.screenshot();
    assert_eq!(
        shot.pixel((left + 16, y)),
        GREEN.1,
        "the old look reaches the new tile's left edge"
    );
    assert_eq!(shot.pixel((right - 16, y)), GREEN.1, "and its right edge");
    if left > 3 {
        assert_eq!(shot.pixel((left - 3, y)), RED.1, "and no further");
    }

    b.ask(Ask::Draw);
    wait_for("b drawn at the new size", || {
        (b.drawn().0 == now[2] as u32).then_some(())
    });
    compositor.wait_still();
    assert_eq!(late(&compositor, id), None, "at rest");
    let shot = compositor.screenshot();
    assert_eq!(shot.pixel((left + 16, y)), GREEN.1);
    assert_eq!(shot.pixel((right - 16, y)), GREEN.1);
}

#[test]
fn with_motion_reduced_a_late_window_is_left_as_it_draws() {
    let compositor = Compositor::new("1520x952")
        .config("version = 1\n[appearance]\nmotion = \"reduced\"\n")
        .start();
    let _a = open_colored(&compositor, "test.a", RED.0);
    let b = open_colored(&compositor, "test.b", GREEN.0);
    compositor.wait_still();
    let id = id_of(&compositor, "test.b").unwrap();
    let was = tile_of(&compositor, "test.b");

    b.ask_now(Ask::Hold);
    compositor.action(Action::CycleSplit);
    wait_for("b's new tile", || {
        Some(tile_of(&compositor, "test.b")).filter(|t| t != &was)
    });
    std::thread::sleep(Duration::from_millis(200));
    compositor.wait_still();
    assert_eq!(late(&compositor, id), None);
    b.ask(Ask::Draw);
}

#[test]
fn a_tile_waiting_for_its_window_is_pressed_held_and_dropped_as_one_with_a_window() {
    let coming = |c: &Compositor| -> Vec<(String, bool)> {
        c.state().cells[4]
            .tiles
            .iter()
            .map(|col| (col.window.app_id.clone().unwrap_or_default(), col.coming))
            .collect()
    };
    let (compositor, _a, b) = two();
    drop(b);
    wait_for("one window", || {
        (apps(&compositor, 4) == ["test.a"]).then_some(())
    });
    compositor.action(Action::Home);
    wait_for("home", || {
        (compositor.state().view == View::Home).then_some(())
    });
    let icon = wait_for("the app", || match compositor.send(Request::HomeApps) {
        Response::HomeApps(apps) => apps.into_iter().find(|a| a.id == "app-00").map(|a| a.rect),
        _ => None,
    });
    compositor.tap(compositor.at_px((
        icon[0] as f64 + icon[2] as f64 / 2.0,
        icon[1] as f64 + icon[3] as f64 / 2.0,
    )));
    wait_for("its tile", || {
        (coming(&compositor) == [("test.a".into(), false), ("app-00".into(), true)]).then_some(())
    });
    compositor.wait_still();

    // On the cell view a press goes to the tile under it, with a window or not.
    compositor.tap(LEFT_HALF);
    wait_for("the window pressed", || {
        (compositor.focused_app().as_deref() == Some("test.a")).then_some(())
    });
    compositor.tap(RIGHT_HALF);
    wait_for("the tile pressed", || {
        (compositor.state().cells[4].active_tile == 1
            && compositor.state().focused_window.is_none())
        .then_some(())
    });

    compositor.action(Action::Overview);
    compositor.wait_still();
    hold_and_drop(&compositor, RIGHT_HALF, &[LEFT_HALF]);
    assert_eq!(
        coming(&compositor),
        [("app-00".into(), true), ("test.a".into(), false)],
        "the tile traded places with the window"
    );
    compositor.wait_still();
    hold_and_drop(&compositor, LEFT_HALF, &[(0.89, 0.509)]);
    wait_for("the tile in the cell beside", || {
        (apps(&compositor, 5) == ["app-00"] && apps(&compositor, 4) == ["test.a"]).then_some(())
    });

    let _b = compositor.window("test.b");
    wait_for("the window in the tile where it was put", || {
        (apps(&compositor, 5) == ["test.b"]).then_some(())
    });
    assert_eq!(apps(&compositor, 4), ["test.a"]);
}

/// Two coloured windows side by side with gaps between them and at the edges; the gaps in px.
/// One cell, so that a tile held in the gap at the screen's edge has no cell beyond to slide to.
fn gapped() -> (Compositor, TestWindow, TestWindow, i32, i32) {
    let compositor = Compositor::new("1520x952")
        .config("[grid]\nrows = 1\ncolumns = 1\n[tiles]\ngap_mm = 4\nedge_gap_mm = 2\n")
        .start();
    let a = open_colored(&compositor, "test.a", RED.0);
    let b = open_colored(&compositor, "test.b", GREEN.0);
    compositor.wait_still();
    a.caught_up();
    b.caught_up();
    let (ta, tb) = (
        tile_of(&compositor, "test.a"),
        tile_of(&compositor, "test.b"),
    );
    (compositor, a, b, tb[0] - ta[0] - ta[2], ta[0])
}

/// A point of the work area (below the 32 px top bar) as a touch takes it.
fn in_area(compositor: &Compositor, x: i32, y: i32) -> (f64, f64) {
    compositor.at_px((x as f64 + 0.5, y as f64 + 32.5))
}

#[test]
fn gaps_stand_between_tiles_and_at_the_edges_and_show_the_background() {
    let (compositor, _a, _b, gap, edge) = gapped();
    assert!(gap > 0 && edge > 0, "gap {gap}, edge {edge}");
    let (ta, tb) = (
        tile_of(&compositor, "test.a"),
        tile_of(&compositor, "test.b"),
    );
    assert_eq!((ta[1], tb[1]), (edge, edge));
    assert_eq!(tb[0] + tb[2], 1520 - edge, "as far from the right edge");
    assert_eq!(ta[3], 920 - 2 * edge);
    assert!(
        (ta[2] - tb[2]).abs() <= 1,
        "the halves stay halves: {ta:?} {tb:?}"
    );

    let shot = compositor.screenshot();
    let y = 32 + 460;
    assert_eq!(shot.pixel(((ta[0] + ta[2] - 8) as usize, y)), RED.1);
    assert_eq!(shot.pixel(((tb[0] + tb[2] / 2) as usize, y)), GREEN.1);
    for (x, y) in [
        (ta[0] + ta[2] + gap / 2, 32 + 460),
        (edge / 2, 32 + 460),
        (400, 32 + edge / 2),
    ] {
        let pixel = shot.pixel((x as usize, y as usize));
        assert!(
            pixel != RED.1 && pixel != GREEN.1,
            "({x}, {y}) is in a gap: {pixel:?}"
        );
    }

    assert_eq!(compositor.focused_app().as_deref(), Some("test.b"));
    compositor.action(Action::FocusLeft);
    assert_eq!(
        compositor.focused_app().as_deref(),
        Some("test.a"),
        "the tile across the gap is the tile beside"
    );
    compositor.action(Action::MaximizeTile);
    compositor.wait_still();
    assert_eq!(
        tile_of(&compositor, "test.a"),
        [edge, edge, 1520 - 2 * edge, 920 - 2 * edge],
        "a tile filling its cell keeps the gap at the edge"
    );
}

#[test]
fn a_finger_in_a_gap_pulls_the_line_lifts_the_tile_on_its_side_and_drops_beside_the_nearest() {
    let (compositor, a, b, gap, edge) = gapped();
    let ta = tile_of(&compositor, "test.a");
    let line = ta[0] + ta[2] + gap / 2;

    // In the gap, a little left of the line: the left tile is the one lifted.
    let hold = in_area(&compositor, line - gap / 4 - 1, 460);
    hold_and_drop(&compositor, hold, &[in_area(&compositor, 1140, 460)]);
    assert_eq!(
        apps(&compositor, 0),
        ["test.b", "test.a"],
        "a, held from the gap, dropped on b's middle"
    );
    compositor.wait_still();

    // Right of the line it is the right tile, a now; let go in the gap at the left edge.
    let hold = in_area(&compositor, line + gap / 4 + 1, 460);
    hold_and_drop(&compositor, hold, &[in_area(&compositor, edge / 2, 300)]);
    assert_eq!(
        apps(&compositor, 0),
        ["test.a", "test.b"],
        "in the gap at the edge, the nearest tile's nearest side"
    );
    compositor.wait_still();

    let from = in_area(&compositor, line, 300);
    let to = in_area(&compositor, line + 200, 300);
    let mut events: Events = vec![(0, 0, "down", from)];
    events.extend(path(16_000, from, &[to]));
    let t = events.last().unwrap().0;
    events.extend((1..=12).map(|i| (t + i * 16_000, 0, "motion", to)));
    events.push((t + 13 * 16_000, 0, "up", to));
    compositor.replay_events(&events);
    compositor.wait_still();
    let (ta, tb) = (
        tile_of(&compositor, "test.a"),
        tile_of(&compositor, "test.b"),
    );
    assert!(
        ta[2] > tb[2] + 300,
        "the line pulled from the gap: {ta:?} {tb:?}"
    );
    assert_eq!(tb[0] - ta[0] - ta[2], gap, "the gap goes with the line");
    assert_eq!(
        a.touch.downs.load(Ordering::Relaxed) + b.touch.downs.load(Ordering::Relaxed),
        0,
        "no touch in a gap was an app's"
    );
}

#[test]
fn a_window_still_drawn_larger_than_its_tile_leaves_the_tile_beside_it_alone() {
    let compositor = Compositor::start("1520x952");
    let a = open_colored(&compositor, "test.a", RED.0);
    let b = open_colored(&compositor, "test.b", GREEN.0);
    compositor.action(Action::MoveTileLeft);
    compositor.action(Action::CycleSplit);
    compositor.wait_still();
    a.caught_up();
    b.caught_up();
    assert_eq!(tile_of(&compositor, "test.b"), [0, 0, 1013, 920]);

    // b, over a in the stack, keeps drawing two thirds wide in a tile of a third.
    b.ask_now(Ask::Hold);
    compositor.action(Action::CycleSplit);
    wait_for("b's tile a third", || {
        (tile_of(&compositor, "test.b")[2] == 507).then_some(())
    });
    wait_for("a drawn in its two thirds", || {
        (a.drawn_width.load(Ordering::Relaxed) == 1013).then_some(())
    });
    compositor.wait_still();
    assert_eq!(
        b.drawn_width.load(Ordering::Relaxed),
        1013,
        "b has not drawn"
    );
    let shot = compositor.screenshot();
    for x in [560, 760, 1000] {
        assert_eq!(shot.pixel((x, 500)), RED.1, "x {x}: a's tile shows a");
    }
    let downs = b.touch.downs.load(Ordering::Relaxed);
    compositor.tap(compositor.at_px((760.0, 500.0)));
    wait_for("the press in a", || {
        (a.touch.downs.load(Ordering::Relaxed) == 1).then_some(())
    });
    assert_eq!(b.touch.downs.load(Ordering::Relaxed), downs);
}

#[test]
fn a_line_being_pulled_lets_go_when_a_window_opens_in_its_cell() {
    let compositor = Compositor::start("1520x952");
    let _a = compositor.window("test.a");
    let _b = compositor.window("test.b");
    let _c = compositor.window("test.c");
    compositor.action(Action::FocusLeft);
    compositor.wait_still();
    assert_eq!(compositor.focused_app().as_deref(), Some("test.a"));
    assert_eq!(tile(&compositor, 4, "test.b"), [760, 0, 760, 460]);
    assert_eq!(tile(&compositor, 4, "test.c"), [760, 460, 760, 460]);

    // The line between b and c, pulled down a little and held there.
    let line = compositor.at_px((1140.0, 32.0 + 460.0));
    let lower = compositor.at_px((1140.0, 32.0 + 520.0));
    let mut events: Events = vec![(0, 0, "down", line)];
    events.extend(path(16_000, line, &[lower]));
    compositor.replay_events(&events);
    let pulled = tile(&compositor, 4, "test.b");
    assert!(pulled[3] > 460, "the line follows the finger: {pulled:?}");

    // A window opens beside a: the splits are numbered anew, b and c's is no longer the second.
    let _d = compositor.window("test.d");
    compositor.wait_still();
    let (a, d) = (
        tile(&compositor, 4, "test.a"),
        tile(&compositor, 4, "test.d"),
    );
    assert_eq!(
        (a[3], d[3]),
        (460, 460),
        "a and the new window share a's place"
    );
    let held = tile(&compositor, 4, "test.b");

    let far = compositor.at_px((1140.0, 32.0 + 760.0));
    let t = events.last().unwrap().0;
    let mut more = path(t + 16_000, lower, &[far]);
    let t = more.last().unwrap().0;
    more.push((t + 16_000, 0, "up", far));
    compositor.replay_events(&more);
    compositor.wait_still();
    assert_eq!(
        (
            tile(&compositor, 4, "test.a")[3],
            tile(&compositor, 4, "test.d")[3]
        ),
        (460, 460),
        "the finger's line is not the one between a and the new window"
    );
    assert_eq!(
        tile(&compositor, 4, "test.b"),
        held,
        "and the line it held stays where it was let go of"
    );
}
