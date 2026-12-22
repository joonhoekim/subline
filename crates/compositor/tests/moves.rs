mod common;

use common::{Compositor, lift, wait_for};
use subline_ipc::{Action, DisplayGrid, MoveMap, Request, View};

const RED: (u32, [u8; 3]) = (0xffc02020, [0xc0, 0x20, 0x20]);
const BLUE: (u32, [u8; 3]) = (0xff2040c0, [0x20, 0x40, 0xc0]);
const ACCENT: [u8; 3] = [53, 132, 228];

fn display(compositor: &Compositor) -> DisplayGrid {
    compositor.state().displays.remove(0)
}

/// The map once it has come up whole.
fn shown(compositor: &Compositor) -> MoveMap {
    wait_for("the map up", || {
        display(compositor).move_map.filter(|m| m.alpha == 1000)
    })
}

/// The middle of cell `column`, `row` of the map, drawn `cell` big.
fn cell_middle(map: &MoveMap, cell: (i32, i32), (column, row): (i32, i32)) -> (usize, usize) {
    let [x, y, _, h] = map.rect;
    let map_h = map.rows as i32 * cell.1 + (map.rows as i32 - 1) * 5;
    let (left, top) = (x + 14 + 26 + 8, y + (h - map_h) / 2);
    (
        (left + column * (cell.0 + 5) + cell.0 / 2) as usize,
        (top + row * (cell.1 + 5) + cell.1 / 2) as usize,
    )
}

#[test]
fn a_move_shows_the_grids_map_with_the_cell_come_to_lit() {
    for (size, cell, name) in [
        ("1520x952", (34, 21), "move-map-landscape"),
        ("952x1520", (34, 54), "move-map-portrait"),
    ] {
        let compositor = Compositor::new(size)
            .config("version = 1\n[moves]\nmap_ms = 3000\n")
            .start();
        let _a = compositor.open("test.a", RED.0);
        compositor.wait_still();
        assert_eq!(
            display(&compositor).move_maps,
            0,
            "{size}: opening a window is not a move"
        );
        compositor.action(Action::FocusRight);
        shown(&compositor);
        compositor.wait_still();
        let map = shown(&compositor);
        assert_eq!(
            (map.number, map.rows, map.columns, map.lit),
            (1, 3, 3, [2000, 1000]),
            "{size}: lit on the cell right of the middle"
        );
        let [_, top, w, h] = compositor.state().work_area;
        assert!(
            (map.rect[0] * 2 + map.rect[2] - w).abs() <= 1
                && (map.rect[1] + map.rect[3] - top - h * 82 / 100).abs() <= 1,
            "{size}: across the middle, low: {map:?}"
        );
        compositor.wait_still();
        compositor.keep(name);
        let shot = compositor.screenshot();
        // The screen is a frame round its cell, over the tiles: its top edge a pixel above the cell.
        let frame_top = |at| {
            let (x, y) = cell_middle(&map, cell, at);
            (x, y - cell.1 as usize / 2 - 1)
        };
        assert_eq!(
            shot.pixel(frame_top((2, 1))),
            ACCENT,
            "{size}: the cell come to"
        );
        assert_ne!(
            shot.pixel(cell_middle(&map, cell, (2, 1))),
            ACCENT,
            "{size}: framed, not filled"
        );
        assert_ne!(
            shot.pixel(frame_top((1, 1))),
            ACCENT,
            "{size}: the cell left"
        );
        assert_eq!(display(&compositor).move_maps, 1, "{size}");
    }
}

#[test]
fn the_map_goes_once_the_screen_has_rested_its_time() {
    let compositor = Compositor::new("1520x952")
        .config("version = 1\n[moves]\nmap_ms = 200\n")
        .start();
    let _a = compositor.open("test.a", RED.0);
    compositor.wait_still();
    compositor.action(Action::FocusRight);
    let map = wait_for("the map up", || display(&compositor).move_map);
    wait_for("the map gone", || {
        display(&compositor).move_map.is_none().then_some(())
    });
    let shot = compositor.screenshot();
    assert_ne!(shot.pixel(cell_middle(&map, (34, 21), (2, 1))), ACCENT);
    compositor.send(Request::cell(0, 0));
    wait_for("up again for the next move", || {
        (display(&compositor).move_maps == 2).then_some(())
    });
}

#[test]
fn a_held_swipe_holds_the_map_with_its_lit_cell_where_the_screen_is() {
    let compositor = Compositor::new("1520x952")
        .config("version = 1\n[moves]\nmap_ms = 200\n")
        .start();
    let _a = compositor.open("test.a", RED.0);
    compositor.wait_still();
    // 15 mm to the left (0.08 of the width), held short of the commit: the cell to the right a
    // little way in.
    let held = common::three_held((0.7, 0.5), (0.62, 0.5));
    compositor.replay_events(&held);
    let map = shown(&compositor);
    assert_eq!(map.lit[1], 1000);
    assert!(
        (1030..1200).contains(&map.lit[0]),
        "between the middle and the cell right of it: {map:?}"
    );
    std::thread::sleep(std::time::Duration::from_millis(400));
    assert!(
        display(&compositor).move_map.is_some(),
        "held past its time, it stays"
    );
    compositor.replay_events(&lift(&held));
    wait_for("gone after letting go", || {
        display(&compositor).move_map.is_none().then_some(())
    });
    assert_eq!(
        compositor.cell(),
        common::at(0, 0),
        "short of the commit: back"
    );
}

#[test]
fn a_move_from_a_fullscreen_window_shows_the_map_too() {
    let compositor = Compositor::new("1520x952")
        .config("version = 1\n[moves]\nmap_ms = 200\n")
        .start();
    let a = compositor.open("test.a", RED.0);
    compositor.action(Action::ToggleFullscreen);
    wait_for("fullscreen", || {
        (a.drawn() == (1520, 952, true)).then_some(())
    });
    compositor.wait_still();
    assert_eq!(
        compositor.screenshot().pixel((5, 5)),
        RED.1,
        "no top bar: the window covers"
    );
    let held = common::three_held((0.7, 0.5), (0.62, 0.5));
    compositor.replay_events(&held);
    let map = shown(&compositor);
    let shot = compositor.screenshot();
    let [x, y, w, h] = map.rect.map(|v| v as usize);
    assert!(
        (y..y + h).any(|y| (x..x + w).any(|x| shot.pixel((x, y)) == ACCENT)),
        "the map's frame is drawn over it: {map:?}"
    );
    compositor.replay_events(&lift(&held));
    wait_for("gone after letting go", || {
        display(&compositor).move_map.is_none().then_some(())
    });
}

#[test]
fn no_map_when_off_nor_in_the_overview() {
    let compositor = Compositor::new("1520x952")
        .config("version = 1\n[moves]\nmap = false\n")
        .start();
    let _a = compositor.open("test.a", RED.0);
    compositor.wait_still();
    compositor.action(Action::FocusRight);
    compositor.wait_still();
    assert_eq!(
        (
            display(&compositor).move_maps,
            display(&compositor).move_map
        ),
        (0, None),
        "off"
    );
    compositor.configure("version = 1\n");
    compositor.action(Action::Overview);
    compositor.wait_still();
    compositor.send(Request::cell(0, 0));
    compositor.wait_still();
    assert_eq!(
        (compositor.state().view, display(&compositor).move_maps),
        (View::Overview, 0),
        "the overview shows moves itself"
    );
    compositor.action(Action::Overview);
    compositor.action(Action::Overview);
    compositor.wait_still();
    assert_eq!(compositor.state().view, View::Cell);
    assert_eq!(display(&compositor).move_maps, 0, "nor coming back from it");
    compositor.send(Request::cell(1, 0));
    wait_for("on in the cell view", || {
        (display(&compositor).move_maps == 1).then_some(())
    });
}

#[test]
fn another_grid_comes_in_over_the_one_left() {
    let compositor = Compositor::new("1520x952")
        .config("version = 1\n[gesture]\nspring_omega = 8\n")
        .start();
    let _a = compositor.open("test.a", RED.0);
    compositor.wait_still();
    compositor.send(Request::grid(2));
    let _b = compositor.open("test.b", BLUE.0);
    compositor.wait_still();
    assert_eq!(
        display(&compositor).grid_fades,
        1,
        "the first grid's window faded under the second's empty cell"
    );
    compositor.send(Request::grid(1));
    let fading = compositor.screenshot();
    compositor.keep("grid-fade");
    assert_ne!(
        fading.pixel((760, 500)),
        RED.1,
        "the grid come to is not all there yet"
    );
    assert_eq!(display(&compositor).grid_fades, 2);
    compositor.wait_still();
    assert_eq!(compositor.screenshot().pixel((760, 500)), RED.1);
    assert!(!display(&compositor).grid_fade);

    compositor.configure("version = 1\n[gesture]\nspring_omega = 8\n[moves]\ngrid_fade = false\n");
    compositor.send(Request::grid(2));
    assert_eq!(
        compositor.screenshot().pixel((760, 500)),
        BLUE.1,
        "off, at once"
    );
    assert_eq!(display(&compositor).grid_fades, 2);
    compositor.configure("version = 1\n[gesture]\nspring_omega = 8\n");
    compositor.action(Action::Overview);
    compositor.wait_still();
    compositor.send(Request::grid(1));
    compositor.wait_still();
    assert_eq!(
        (compositor.state().view, display(&compositor).grid_fades),
        (View::Overview, 2),
        "the overview shows the grid in place"
    );
    compositor.action(Action::Overview);
    compositor.action(Action::Overview);
    compositor.wait_still();
    assert_eq!(compositor.state().view, View::Cell);
    compositor.send(Request::grid(2));
    compositor.wait_still();
    assert_eq!(
        display(&compositor).grid_fades,
        3,
        "out of the overview and at rest, it fades again"
    );
}

#[test]
fn a_window_carried_into_the_next_cell_stays_where_it_was() {
    let compositor = Compositor::new("1520x952")
        .config("version = 1\n[gesture]\nspring_omega = 8\n[moves]\nmap = false\n")
        .start();
    let _a = compositor.open("test.a", RED.0);
    compositor.wait_still();
    compositor.action(Action::MoveTileLeft);
    let carried = compositor.screenshot();
    assert_eq!(compositor.cell(), common::at(-1, 0));
    assert_eq!(
        carried.pixel((1400, 500)),
        RED.1,
        "over the emptied cell sliding away under it"
    );
    compositor.wait_still();
    assert_eq!(compositor.screenshot().pixel((1400, 500)), RED.1);

    compositor.configure(
        "version = 1\n[gesture]\nspring_omega = 8\n[moves]\nmap = false\ncarry = false\n",
    );
    compositor.action(Action::MoveTileRight);
    let riding = compositor.screenshot();
    assert_eq!(compositor.cell(), common::at(0, 0));
    assert_ne!(
        riding.pixel((200, 500)),
        RED.1,
        "off, it comes in with the new cell from the right"
    );
    compositor.wait_still();
    assert_eq!(compositor.screenshot().pixel((200, 500)), RED.1);
}

#[test]
fn the_screen_draws_back_while_it_moves_between_cells() {
    let compositor = Compositor::new("1520x952")
        .config("version = 1\n[moves]\nmap = false\n")
        .start();
    let _a = compositor.open("test.a", RED.0);
    compositor.wait_still();
    compositor.action(Action::FocusRight);
    compositor.wait_still();
    assert_eq!(
        (display(&compositor).dips, compositor.state().view),
        (1, View::Home),
        "into the empty cell too"
    );
    let _b = compositor.open("test.b", BLUE.0);
    compositor.action(Action::FocusLeft);
    compositor.wait_still();
    let d = display(&compositor);
    assert_eq!((d.dips, d.zoom), (2, 1000), "drew back and came in again");

    // Three tenths of a cell pulled: drawn back with the fingers, at once.
    let held = common::three_held((0.7, 0.5), (0.4, 0.5));
    compositor.replay_events(&held);
    let zoom = wait_for("drawn back", || {
        Some(display(&compositor).zoom).filter(|z| *z < 1000)
    });
    assert!(
        (900..970).contains(&zoom),
        "short of the whole tenth: {zoom}"
    );
    compositor.replay_events(&lift(&held));
    compositor.wait_still();
    assert_eq!(display(&compositor).zoom, 1000);

    compositor.configure("version = 1\n[moves]\nmap = false\nzoom = 0\n");
    let dips = display(&compositor).dips;
    compositor.action(Action::FocusLeft);
    compositor.wait_still();
    assert_eq!(display(&compositor).dips, dips, "flat when off");
    compositor.configure("version = 1\n[moves]\nmap = false\n[appearance]\nmotion = \"reduced\"\n");
    compositor.action(Action::FocusRight);
    compositor.wait_still();
    assert_eq!(display(&compositor).dips, dips, "nor with motion reduced");
    compositor.configure("version = 1\n[moves]\nmap = false\n");
    compositor.action(Action::Overview);
    compositor.wait_still();
    compositor.send(Request::cell(0, 0));
    compositor.wait_still();
    assert_eq!(
        display(&compositor).dips,
        dips,
        "the overview is drawn back already"
    );
}

#[test]
fn a_move_can_take_a_timed_curve_instead_of_the_spring() {
    let compositor = Compositor::new("1520x952")
        .config("version = 1\n[moves]\nmap = false\nzoom = 0\n")
        .start();
    let _a = compositor.open("test.a", RED.0);
    compositor.wait_still();
    compositor.action(Action::FocusRight);
    std::thread::sleep(std::time::Duration::from_millis(500));
    assert_ne!(
        compositor.screenshot().pixel((760, 500)),
        RED.1,
        "the spring has long arrived"
    );
    compositor.wait_still();

    compositor.configure(
        "version = 1\n[moves]\nmap = false\nzoom = 0\neasing = \"smooth\"\nduration_ms = 4000\n",
    );
    compositor.action(Action::FocusLeft);
    std::thread::sleep(std::time::Duration::from_millis(500));
    assert_ne!(
        compositor.screenshot().pixel((760, 500)),
        RED.1,
        "smooth: slow to leave, the window still on its way"
    );
    compositor.wait_still();
    assert_eq!(
        compositor.screenshot().pixel((760, 500)),
        RED.1,
        "and there in the end"
    );
}

#[test]
fn a_thrown_move_is_the_springs_whatever_the_curve() {
    let compositor = Compositor::new("1520x952")
        .config(
            "version = 1\n[moves]\nmap = false\nzoom = 0\neasing = \"smooth\"\nduration_ms = 10000\n",
        )
        .start();
    let _a = compositor.open("test.a", RED.0);
    compositor.wait_still();
    let thrown = std::time::Instant::now();
    common::swipe(
        &compositor,
        common::three_fingers(0, (0.7, 0.5), (0.3, 0.5), 160),
    );
    wait_for("the cell to the right", || {
        (compositor.cell() == common::at(1, 0) && !compositor.state().animating).then_some(())
    });
    assert!(
        thrown.elapsed() < std::time::Duration::from_secs(8),
        "home long before the curve's ten seconds: {:?}",
        thrown.elapsed()
    );
}

#[test]
fn the_window_left_slides_away_into_an_empty_cell() {
    let compositor = Compositor::new("1520x952")
        .config("version = 1\n[moves]\nmap = false\nzoom = 0\n[gesture]\nspring_omega = 8\n")
        .start();
    let _a = compositor.open("test.a", RED.0);
    compositor.wait_still();
    compositor.action(Action::FocusRight);
    let shot = compositor.screenshot();
    assert!(
        (0..760).step_by(40).any(|x| shot.pixel((x, 500)) == RED.1),
        "still sliding out on the left"
    );
    compositor.wait_still();
    assert_eq!(
        compositor.state().view,
        View::Home,
        "the empty cell's home once at rest"
    );
    assert!(
        (0..1520)
            .step_by(40)
            .all(|x| compositor.screenshot().pixel((x, 500)) != RED.1)
    );
}

#[test]
fn a_move_with_no_cell_beyond_ticks_lights_the_edge_and_nudges() {
    use subline_ipc::{Event, FeedbackKind, Response, Socket};
    let compositor = Compositor::new("1520x952")
        .config("version = 1\n[moves]\nmap = false\n")
        .start();
    let _a = compositor.open("test.a", RED.0);
    compositor.send(Request::cell(1, 0));
    compositor.wait_still();
    let mut events = Socket::connect_to(&compositor.ipc).unwrap();
    assert_eq!(
        events.send(&Request::EventStream).unwrap(),
        Ok(Response::Handled)
    );

    // The right column: the key finds no cell beyond.
    let edge = (1510, 500);
    let before = compositor.screenshot().pixel(edge);
    compositor.action(Action::FocusRight);
    let tick = wait_for("a haptic event", || match events.read_event().ok()? {
        Event::Feedback {
            kind: FeedbackKind::Haptic,
            name,
            ..
        } => Some(name),
        _ => None,
    });
    let d = display(&compositor);
    assert_eq!(
        (tick.as_str(), d.blocks, d.edge_lit.as_deref()),
        ("tick", 1, Some("right"))
    );
    compositor.wait_still();
    assert_eq!(
        (compositor.cell(), display(&compositor).edge_lit),
        (common::at(1, 0), None),
        "still there, the light gone"
    );
    assert_eq!(
        compositor.screenshot().pixel(edge),
        before,
        "and the cells back where they were"
    );

    // Off: told, but not lit.
    compositor.configure("version = 1\n[moves]\nmap = false\nedge_glow = false\n");
    compositor.action(Action::FocusRight);
    let d = display(&compositor);
    assert_eq!((d.blocks, d.edge_lit), (2, None));
    compositor.wait_still();
    compositor.configure("version = 1\n[moves]\nmap = false\n");

    // Three fingers pushing past the end: once, however far they push.
    let held = common::three_held((0.7, 0.5), (0.4, 0.5));
    compositor.replay_events(&held);
    assert_eq!(display(&compositor).blocks, 3);
    compositor.replay_events(&lift(&held));
    compositor.wait_still();
    assert_eq!(
        (display(&compositor).blocks, compositor.cell()),
        (3, common::at(1, 0))
    );

    // A move that goes is not blocked.
    compositor.action(Action::FocusLeft);
    compositor.wait_still();
    assert_eq!(
        (display(&compositor).blocks, compositor.cell()),
        (3, common::at(0, 0))
    );

    // The top row: lit under the top bar, at the work area's top. A shot counts only if the light
    // was still there after it was taken.
    compositor.send(Request::cell(0, 1));
    compositor.wait_still();
    let [_, top, w, _] = compositor.state().work_area;
    let under_top_bar = ((w / 2) as usize, top as usize + 2);
    let before = compositor.screenshot().pixel(under_top_bar);
    let lit = (0..5).find_map(|_| {
        compositor.action(Action::FocusUp);
        let shot = compositor.screenshot();
        let still = display(&compositor).edge_lit.as_deref() == Some("up");
        compositor.wait_still();
        still.then(|| shot.pixel(under_top_bar))
    });
    assert_ne!(
        lit.expect("a shot while lit"),
        before,
        "lit just under the top bar"
    );
}
