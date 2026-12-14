mod common;

use std::sync::atomic::Ordering;

use common::{Compositor, client::TestWindow, wait_for};
use subline_ipc::{Action, CellAt, PerfCommand, Request, Response, Socket, View};

/// A window's id and its tile.
type Tiled = (u64, Option<[i32; 4]>);

/// Each cell's windows and tiles, and the active cell, of the focused display's grid.
fn cells(compositor: &Compositor) -> (Vec<Vec<Tiled>>, CellAt) {
    let state = compositor.state();
    (
        state
            .cells
            .iter()
            .map(|w| w.tiles.iter().map(|c| (c.window.id, c.tile)).collect())
            .collect(),
        state.cell,
    )
}

/// Each display's grid by number, and which display has the keyboard.
fn displays(compositor: &Compositor) -> (Vec<usize>, usize) {
    let displays = compositor.state().displays;
    (
        displays.iter().map(|d| d.grid).collect(),
        displays.iter().position(|d| d.focused).unwrap(),
    )
}

/// Each grid's windows.
fn grids(compositor: &Compositor) -> Vec<Vec<u64>> {
    compositor
        .state()
        .grids
        .into_iter()
        .map(|g| g.windows)
        .collect()
}

/// Each grid's number and the display it belongs to.
fn owners(compositor: &Compositor) -> Vec<(usize, &'static str)> {
    let name =
        |d: Option<String>| -> &'static str { Box::leak(d.unwrap_or_default().into_boxed_str()) };
    compositor
        .state()
        .grids
        .into_iter()
        .map(|g| (g.number, name(g.display)))
        .collect()
}

/// Pixels that differ between two shots in the box at `(x, y)`.
fn changed_near(a: &common::Shot, b: &common::Shot, (x, y): (usize, usize)) -> usize {
    (y..(y + 32).min(a.height))
        .flat_map(|y| (x..(x + 32).min(a.width)).map(move |x| (x, y)))
        .filter(|&p| a.pixel(p) != b.pixel(p))
        .count()
}

#[test]
fn the_cursor_is_its_size_on_screen_and_not_less_below_scale_one() {
    let cursor_px = |scale: f64| {
        let compositor = Compositor::start("1280x720");
        compositor.send(Request::OutputSet(vec![subline_ipc::OutputChange {
            name: "headless".into(),
            scale: Some(scale),
            ..Default::default()
        }]));
        let to = |x: f64| x / scale;
        compositor.pointer_by(to(900.0), to(500.0));
        compositor.wait_still();
        let away = compositor.screenshot();
        compositor.pointer_by(to(-500.0), to(-300.0));
        compositor.wait_still();
        let shot = compositor.screenshot();
        (0..shot.height)
            .flat_map(|y| (0..shot.width).map(move |x| (x, y)))
            .filter(|&p| away.pixel(p) != shot.pixel(p))
            .count()
    };
    let (one, half, two) = (cursor_px(1.0), cursor_px(0.5), cursor_px(2.0));
    assert!(
        one > 50 && half * 10 >= one * 9 && half * 10 <= one * 11,
        "at 1: {one} px, at 0.5: {half} px"
    );
    assert!(
        (one * 3..=one * 5).contains(&two),
        "twice as wide and tall at 2: {one} px at 1, {two} px at 2"
    );
}

#[test]
fn a_monitor_lies_right_of_the_panel_and_draws_its_own() {
    let compositor = Compositor::start("1520x952,1280x720");
    let outputs = compositor.outputs();
    let names: Vec<&str> = outputs.outputs.iter().map(|o| o.name.as_str()).collect();
    assert_eq!(names, ["headless", "headless-2"]);
    assert!(outputs.outputs[0].builtin && outputs.outputs[0].primary);
    assert!(!outputs.outputs[1].builtin && !outputs.outputs[1].primary);
    assert_eq!(outputs.outputs[0].logical, [0, 0, 1520, 952]);
    assert_eq!(outputs.outputs[1].logical, [1520, 0, 1280, 720]);

    let main = compositor.screenshot();
    let monitor = compositor.screenshot_of(Some("headless-2"));
    assert_eq!((main.width, main.height), (1520, 952));
    assert_eq!((monitor.width, monitor.height), (1280, 720));
    assert_eq!(
        monitor.pixel((640, 10)),
        main.pixel((760, 10)),
        "the monitor has a top bar of its own"
    );
}

#[test]
fn the_pointer_crosses_and_stays_on_the_displays() {
    let compositor = Compositor::start("1520x952,1280x720");
    let at = |c: &Compositor| {
        let o = c.outputs();
        (o.pointer, o.pointer_output)
    };
    compositor.pointer_by(100.0, 100.0);
    assert_eq!(at(&compositor), ([100.0, 100.0], Some("headless".into())));
    compositor.wait_still();
    let without = compositor.screenshot_of(Some("headless-2"));

    compositor.pointer_by(2000.0, 200.0);
    assert_eq!(
        at(&compositor),
        ([2100.0, 300.0], Some("headless-2".into()))
    );
    compositor.wait_still();
    let with = compositor.screenshot_of(Some("headless-2"));
    assert!(
        changed_near(&without, &with, (580, 300)) > 0,
        "the cursor is drawn where the pointer is"
    );

    compositor.pointer_by(5000.0, 0.0);
    assert_eq!(
        at(&compositor).0,
        [2799.0, 300.0],
        "not past the right edge"
    );
    compositor.pointer_by(0.0, 900.0);
    assert_eq!(
        at(&compositor).0,
        [2799.0, 719.0],
        "the monitor is shorter than the panel"
    );
    compositor.pointer_by(-2000.0, 100.0);
    assert_eq!(
        at(&compositor),
        ([799.0, 819.0], Some("headless".into())),
        "back on the panel, which goes further down"
    );
    compositor.wait_still();
    assert_eq!(
        changed_near(
            &without,
            &compositor.screenshot_of(Some("headless-2")),
            (580, 300)
        ),
        0,
        "no cursor left behind"
    );
    compositor.pointer_by(-5000.0, -5000.0);
    assert_eq!(at(&compositor).0, [0.0, 0.0]);
}

#[test]
fn touch_stays_on_the_panel() {
    let compositor = Compositor::start("1520x952,1920x1080");
    let _a = compositor.window("test.a");
    let _b = compositor.window("test.b");
    compositor.wait_still();
    compositor.tap((0.25, 0.5));
    assert_eq!(compositor.focused_app().as_deref(), Some("test.a"));
    compositor.tap((0.75, 0.5));
    assert_eq!(
        compositor.focused_app().as_deref(),
        Some("test.b"),
        "the right half of the panel, not of both displays"
    );
}

/// Home lets go of the keyboard as Spotlight does: a search typed on the monitor's home ends
/// once a window elsewhere is clicked, and home called over windows goes away.
#[test]
fn home_lets_the_keyboard_go_to_another_display() {
    let compositor = Compositor::start("1520x952,1280x720");
    let a = compositor.window("test.a");
    compositor.wait_still();
    let pressed = |w: &TestWindow| w.text.keys.lock().unwrap().iter().filter(|k| k.1).count();
    compositor.send(Request::grid(2));
    compositor.wait_still();
    assert_eq!(
        (displays(&compositor).1, compositor.state().view),
        (1, View::Home),
        "the monitor's empty grid is home"
    );
    compositor.key(30);
    compositor.pointer_by(-5000.0, -5000.0);
    compositor.pointer_by(760.0, 500.0);
    compositor.click();
    compositor.key(48);
    wait_for("the key on a", || (pressed(&a) == 1).then_some(()));
    compositor.send(Request::grid(2));
    assert_eq!(
        compositor.state().view,
        View::Home,
        "an empty cell's home stays"
    );

    let b = compositor.window("test.b");
    compositor.wait_still();
    compositor.action(Action::Home);
    compositor.wait_still();
    assert_eq!(compositor.state().view, View::Home, "home called over b");
    compositor.click();
    compositor.key(48);
    wait_for("the key on a", || (pressed(&a) == 2).then_some(()));
    assert_eq!(pressed(&b), 0);
    compositor.send(Request::grid(2));
    compositor.wait_still();
    assert_eq!(
        (compositor.state().view, compositor.focused_app().as_deref()),
        (View::Cell, Some("test.b")),
        "home went once left"
    );
}

/// Mod+Ctrl+direction takes the keyboard to the display that way, to the window focused there
/// last; Mod+Ctrl+Shift+direction takes the window along.
#[test]
fn the_keyboard_goes_to_the_display_that_way() {
    let compositor = Compositor::start("1520x952,1280x720");
    let _a = compositor.window("test.a");
    let _b = compositor.window("test.b");
    let _c = compositor.window("test.c");
    compositor.wait_still();
    const KEY_L: u32 = 38;
    const KEY_J: u32 = 36;
    const KEY_SHIFT: u32 = 42;
    const KEY_CTRL: u32 = 29;
    const KEY_SUPER: u32 = 125;
    compositor.keys(&[KEY_SUPER, KEY_CTRL, KEY_SHIFT, KEY_L]);
    compositor.wait_still();
    assert_eq!(
        (displays(&compositor).1, compositor.focused_app().as_deref()),
        (1, Some("test.c")),
        "c went to the monitor, the keyboard along"
    );
    compositor.keys(&[KEY_SUPER, KEY_CTRL, KEY_J]);
    let on_panel = compositor.focused_app();
    assert_eq!(displays(&compositor).1, 0);
    assert!(
        matches!(on_panel.as_deref(), Some("test.a" | "test.b")),
        "the panel's window focused last: {on_panel:?}"
    );
    compositor.keys(&[KEY_SUPER, KEY_CTRL, KEY_L]);
    assert_eq!(
        (displays(&compositor).1, compositor.focused_app().as_deref()),
        (1, Some("test.c")),
        "back to c"
    );
    compositor.keys(&[KEY_SUPER, KEY_CTRL, KEY_L]);
    assert_eq!(displays(&compositor).1, 1, "nothing further right");
}

/// A finger down on the panel keeps the panel at hand while the mouse presses on the monitor:
/// its moves are still the panel's. Once it lifts, a press takes the keyboard along again.
#[test]
fn a_finger_keeps_its_display_while_the_mouse_moves_away() {
    let compositor = Compositor::start("1520x952,1280x720");
    let a = compositor.window("test.a");
    compositor.wait_still();
    compositor.replay_events(&[
        (0, 0, "down", (0.5, 0.5)),
        (16_000, 0, "motion", (0.5, 0.52)),
    ]);
    compositor.pointer_by(2000.0, 300.0);
    compositor.click();
    assert_eq!(displays(&compositor).1, 0, "the panel stays at hand");
    compositor.replay_events(&[
        (300_000, 0, "motion", (0.5, 0.54)),
        (316_000, 0, "up", (0.0, 0.0)),
    ]);
    wait_for("the lift", || {
        (a.touch.ups.load(Ordering::Relaxed) == 1).then_some(())
    });
    assert_eq!(displays(&compositor).1, 0);
    compositor.click();
    assert_eq!(
        displays(&compositor).1,
        1,
        "the monitor, where the mouse pressed"
    );
}

/// The keyboard stays with the window clicked while the pointer goes over another display,
/// and only the display with the keyboard draws its focused window's line.
#[test]
fn the_pointer_crossing_a_display_leaves_the_keyboard() {
    let compositor = Compositor::start("1520x952,1280x720");
    let a = compositor.window("test.a");
    let b = compositor.window("test.b");
    compositor.wait_still();
    compositor.action(Action::MoveWindowToDisplayRight);
    compositor.wait_still();
    compositor.pointer_by(-5000.0, -5000.0);
    compositor.pointer_by(760.0, 500.0);
    compositor.click();
    assert_eq!(
        (displays(&compositor).1, compositor.focused_app().as_deref()),
        (0, Some("test.a"))
    );
    compositor.pointer_by(1520.0, 0.0);
    assert_eq!(
        compositor.outputs().pointer_output.as_deref(),
        Some("headless-2")
    );
    compositor.pointer_by(0.0, 100.0);
    assert_eq!(
        (displays(&compositor).1, compositor.focused_app().as_deref()),
        (0, Some("test.a")),
        "hovering the monitor moves nothing"
    );
    let pressed = |w: &TestWindow| w.text.keys.lock().unwrap().iter().filter(|k| k.1).count();
    compositor.key(30);
    wait_for("the key on a", || (pressed(&a) == 1).then_some(()));
    assert_eq!(pressed(&b), 0);
    compositor.click();
    assert_eq!(
        (displays(&compositor).1, compositor.focused_app().as_deref()),
        (1, Some("test.b")),
        "a press takes it"
    );
    compositor.key(30);
    wait_for("the key on b", || (pressed(&b) == 1).then_some(()));
    assert_eq!(pressed(&a), 1);
}

#[test]
fn plugging_and_unplugging_moves_no_window() {
    let compositor = Compositor::start("1520x952");
    let _a = compositor.window("test.a");
    let _b = compositor.window("test.b");
    compositor.wait_still();
    let cells_before = cells(&compositor);
    let main = compositor.screenshot();

    let outputs = match compositor.send(Request::OutputAdd {
        size: [2560, 1440],
        scale: Some(1.5),
    }) {
        Response::Outputs(o) => o,
        other => panic!("unexpected {other:?}"),
    };
    assert_eq!(
        outputs.outputs[1].logical,
        [1520, 0, 1707, 960],
        "logical size at its scale, right of the panel"
    );
    compositor.wait_still();
    assert_eq!(cells(&compositor), cells_before);
    let with = compositor.screenshot();
    assert!(
        (0..952).step_by(50).all(|y| (0..1520)
            .step_by(50)
            .all(|x| with.pixel((x, y)) == main.pixel((x, y)))),
        "the panel looks the same"
    );

    compositor.pointer_by(2000.0, 500.0);
    assert_eq!(
        compositor.outputs().pointer_output.as_deref(),
        Some("headless-2")
    );
    compositor.send(Request::OutputRemove {
        name: "headless-2".into(),
    });
    compositor.wait_still();
    assert_eq!(cells(&compositor), cells_before);
    let outputs = compositor.outputs();
    assert_eq!(outputs.outputs.len(), 1);
    assert_eq!(
        (outputs.pointer, outputs.pointer_output.as_deref()),
        ([1519.0, 500.0], Some("headless")),
        "the pointer comes back to the nearest place"
    );

    let reply = Socket::connect_to(&compositor.ipc)
        .unwrap()
        .send(&Request::OutputRemove {
            name: "headless".into(),
        })
        .unwrap();
    assert!(reply.is_err(), "the panel cannot be unplugged");

    compositor.send(Request::OutputAdd {
        size: [1280, 720],
        scale: None,
    });
    assert_eq!(
        compositor.outputs().outputs[1].name,
        "headless-2",
        "the name comes back"
    );
    assert_eq!(cells(&compositor), cells_before);
}

#[test]
fn frames_are_timed_per_display() {
    let compositor = Compositor::start("1520x952,1280x720");
    let perf = |command| match compositor.send(Request::Perf(command)) {
        Response::Perf(status) => status,
        other => panic!("unexpected {other:?}"),
    };
    perf(PerfCommand::On);
    // A screenshot draws every display again; asking the state or perf does not.
    let status = wait_for("frames on both", || {
        compositor.screenshot();
        Some(perf(PerfCommand::Status))
            .filter(|s| s.outputs.len() == 2 && s.outputs.iter().all(|o| o.frames >= 5))
    });
    assert_eq!(status.outputs[0].name, "headless");
    assert_eq!(
        status.outputs[0].frames, status.frames,
        "the summary is the panel's"
    );
    assert_eq!(status.outputs[1].name, "headless-2");
    assert!(status.outputs[1].render.is_some());
}

#[test]
fn one_display_makes_grids_as_they_are_called() {
    let compositor = Compositor::start("1520x952");
    assert_eq!(owners(&compositor), [(1, "headless")], "one grid to start");
    let a = compositor.window("test.a");
    let a_id = compositor.window_id("test.a");

    compositor.send(Request::grid(2));
    compositor.wait_still();
    let state = compositor.state();
    assert_eq!(
        (state.grid, state.cell),
        (2, CellAt::MIDDLE),
        "grid 2 made, on its middle cell"
    );
    assert_eq!(state.view, View::Home, "nothing open there");
    assert_eq!(state.focused_window, None);
    let b = compositor.window("test.b");
    let b_id = compositor.window_id("test.b");
    assert_eq!(grids(&compositor), vec![vec![a_id], vec![b_id]]);

    compositor.send(Request::grid(1));
    compositor.wait_still();
    let state = compositor.state();
    assert_eq!(
        (state.grid, state.cell, state.view),
        (1, CellAt::MIDDLE, View::Cell),
        "grid 1 as it was left"
    );
    assert_eq!(compositor.focused_app().as_deref(), Some("test.a"));
    wait_for("a drawn", || {
        (compositor.screenshot().pixel((760, 500)) == [128, 128, 128]).then_some(())
    });
    assert_eq!(
        b.drawn_width.load(Ordering::Relaxed),
        1520,
        "b keeps its size where it is not shown"
    );
    assert_eq!(
        owners(&compositor),
        [(1, "headless"), (2, "headless")],
        "a grid with a window stays"
    );

    compositor.send(Request::grid(5));
    assert_eq!(compositor.state().grid, 5);
    compositor.send(Request::grid(1));
    assert_eq!(
        owners(&compositor),
        [(1, "headless"), (2, "headless")],
        "an empty grid made by calling it goes once left"
    );

    compositor.send(Request::grid(4));
    let c = compositor.window("test.c");
    drop(c);
    wait_for("c gone", || {
        compositor.state().focused_window.is_none().then_some(())
    });
    assert_eq!(owners(&compositor).len(), 3, "shown, it stays empty");
    compositor.send(Request::grid(1));
    assert_eq!(
        owners(&compositor),
        [(1, "headless"), (2, "headless")],
        "one emptied goes once left too"
    );

    drop(b);
    wait_for("b gone", || {
        (grids(&compositor) == vec![vec![a_id]]).then_some(())
    });
    assert_eq!(
        owners(&compositor),
        [(1, "headless")],
        "one emptied where it is not shown goes at once"
    );
    drop(a);
}

#[test]
fn each_display_starts_with_a_grid_of_its_own() {
    let compositor = Compositor::start("1520x952,1280x720,1280x720");
    assert_eq!(displays(&compositor), (vec![1, 2, 3], 0));
    assert_eq!(
        owners(&compositor),
        [(1, "headless"), (2, "headless-2"), (3, "headless-3")]
    );

    let compositor = Compositor::start("1520x952");
    let _a = compositor.window("test.a");
    compositor.send(Request::grid(2));
    let _b = compositor.window("test.b");
    compositor.send(Request::OutputAdd {
        size: [1280, 720],
        scale: None,
    });
    assert_eq!(
        displays(&compositor).0,
        vec![2, 3],
        "the lowest number free"
    );
    assert_eq!(
        owners(&compositor),
        [(1, "headless"), (2, "headless"), (3, "headless-2")]
    );
}

#[test]
fn a_grid_called_is_made_on_the_display_with_the_keyboard() {
    let compositor = Compositor::start("1520x952,1280x720");
    // By key: a click on the monitor's home opens the app under it, whose tile keeps the grid.
    compositor.action(Action::FocusDisplayRight);
    compositor.send(Request::grid(5));
    assert_eq!(displays(&compositor), (vec![1, 5], 1));
    assert_eq!(
        owners(&compositor),
        [(1, "headless"), (5, "headless-2")],
        "the monitor's empty grid 2 went once left"
    );
}

#[test]
fn a_missing_grid_is_made_where_the_keyboard_is_not_where_the_pointer_is() {
    let compositor = Compositor::start("1520x952,1280x720");
    let _a = compositor.window("test.a");
    compositor.send(Request::grid(3));
    let c = compositor.window("test.c");
    compositor.send(Request::grid(1));
    assert_eq!(
        owners(&compositor),
        [(1, "headless"), (2, "headless-2"), (3, "headless")]
    );
    drop(c);
    wait_for("grid 3 gone with its window", || {
        (owners(&compositor) == [(1, "headless"), (2, "headless-2")]).then_some(())
    });

    compositor.pointer_by(300.0, 300.0);
    compositor.send(Request::grid(2));
    assert_eq!(
        displays(&compositor),
        (vec![1, 2], 1),
        "the keyboard on the monitor"
    );
    assert_eq!(
        compositor.outputs().pointer_output.as_deref(),
        Some("headless"),
        "the pointer stays on the panel"
    );
    compositor.send(Request::grid(3));
    assert_eq!(
        displays(&compositor),
        (vec![1, 3], 1),
        "grid 3 made on the monitor, not on the panel under the pointer"
    );
    assert_eq!(owners(&compositor), [(1, "headless"), (3, "headless-2")]);
}

#[test]
fn another_displays_grid_takes_the_keyboard_there_and_stays() {
    let compositor = Compositor::start("1520x952,1280x720");
    let _a = compositor.window("test.a");
    compositor.send(Request::grid(2));
    assert_eq!(
        displays(&compositor),
        (vec![1, 2], 1),
        "grid 2 is the monitor's: the keyboard goes there, nothing moves"
    );
    let _b = compositor.window("test.b");
    compositor.send(Request::grid(5));
    let _c = compositor.window("test.c");
    compositor.send(Request::grid(2));
    compositor.send(Request::grid(1));
    assert_eq!(displays(&compositor), (vec![1, 2], 0));
    assert_eq!(compositor.focused_app().as_deref(), Some("test.a"));

    compositor.send(Request::grid(5));
    assert_eq!(
        displays(&compositor),
        (vec![1, 5], 1),
        "the monitor shows its grid 5, the panel keeps grid 1"
    );
    assert_eq!(compositor.focused_app().as_deref(), Some("test.c"));
}

#[test]
fn windows_are_sent_to_other_grids() {
    let compositor = Compositor::start("1520x952,1280x720");
    let _a = compositor.window("test.a");
    let _b = compositor.window("test.b");
    let (a, b) = (
        compositor.window_id("test.a"),
        compositor.window_id("test.b"),
    );

    compositor.action(Action::MoveWindowToDisplayRight);
    compositor.wait_still();
    assert_eq!(grids(&compositor), vec![vec![a], vec![b]]);
    assert_eq!(
        displays(&compositor).1,
        1,
        "the keyboard goes along to the monitor"
    );
    assert_eq!(compositor.focused_app().as_deref(), Some("test.b"));
    compositor.action(Action::MoveWindowToDisplayRight);
    assert_eq!(
        grids(&compositor),
        vec![vec![a], vec![b]],
        "nothing further right"
    );

    compositor.action(Action::MoveWindowToDisplayLeft);
    compositor.wait_still();
    assert_eq!(grids(&compositor), vec![vec![a, b], vec![]]);
    assert_eq!(displays(&compositor).1, 0);

    compositor.send(Request::send_to_grid(3));
    compositor.wait_still();
    assert_eq!(
        grids(&compositor),
        vec![vec![a], vec![], vec![b]],
        "into grid 3, made on this display"
    );
    assert_eq!(owners(&compositor)[2], (3, "headless"));
    assert_eq!(
        (displays(&compositor).1, compositor.focused_app().as_deref()),
        (0, Some("test.a")),
        "the keyboard stays"
    );
}

#[test]
fn an_unplugged_monitors_grids_wait_on_the_panel_and_go_back() {
    let compositor = Compositor::start("1520x952,1280x720");
    let _a = compositor.window("test.a");
    compositor.pointer_by(2000.0, 300.0);
    compositor.click();
    let _b = compositor.window("test.b");
    compositor.send(Request::grid(4));
    let _c = compositor.window("test.c");
    compositor.send(Request::grid(2));
    let b = compositor.window_id("test.b");
    compositor.wait_still();

    compositor.send(Request::OutputRemove {
        name: "headless-2".into(),
    });
    compositor.wait_still();
    assert_eq!(
        displays(&compositor),
        (vec![1], 0),
        "the keyboard back on the panel, which shows what it showed"
    );
    assert_eq!(
        owners(&compositor),
        [(1, "headless"), (2, "headless"), (4, "headless")],
        "the monitor's grids are the panel's now"
    );
    let state = compositor.state();
    assert_eq!(state.grids[1].windows, vec![b], "nothing in them changed");
    assert!(!state.grids[1].shown);
    assert_eq!(compositor.focused_app().as_deref(), Some("test.a"));

    compositor.send(Request::grid(2));
    compositor.wait_still();
    assert_eq!(
        compositor.focused_app().as_deref(),
        Some("test.b"),
        "the panel shows the monitor's grid"
    );
    assert_eq!(
        compositor.state().cells[4].tiles[0].tile,
        Some([0, 0, 1520, 920]),
        "laid out for the panel"
    );

    compositor.send(Request::OutputAdd {
        size: [1280, 720],
        scale: None,
    });
    compositor.wait_still();
    assert_eq!(
        owners(&compositor),
        [(1, "headless"), (2, "headless-2"), (4, "headless-2")],
        "given back"
    );
    assert_eq!(
        displays(&compositor),
        (vec![1, 2], 0),
        "the monitor shows what it showed, the panel its own again"
    );
    assert_eq!(compositor.focused_app().as_deref(), Some("test.a"));
}

/// The middle of the `n`th button (from 0) of the `row`th row of grid buttons in the panel's
/// overview with two displays: the panel's row first, the monitor's under it.
/// Each display's view, "whole" for the overview zoomed out to the whole grid.
fn views(compositor: &Compositor) -> Vec<&'static str> {
    let name = |d: &subline_ipc::DisplayGrid| match (d.view.unwrap(), d.whole) {
        (View::Overview, true) => "whole",
        (View::Overview, false) => "overview",
        (View::Cell, _) => "cell",
        (View::Home, _) => "home",
    };
    compositor.state().displays.iter().map(name).collect()
}

#[test]
fn the_overview_and_its_stage_follow_on_every_display_unless_told_not_to() {
    let compositor = Compositor::start("1520x952,1280x720");
    let _a = compositor.window("test.a");
    compositor.wait_still();
    assert_eq!(views(&compositor), ["cell", "home"]);

    for (step, want) in [
        ("overview", ["overview"; 2]),
        ("whole", ["whole"; 2]),
        ("closed", ["cell", "home"]),
    ] {
        compositor.action(Action::Overview);
        compositor.wait_still();
        assert_eq!(
            views(&compositor),
            want,
            "Mod+O to {step} on the panel steps the monitor too"
        );
    }
    compositor.action(Action::OverviewWhole);
    compositor.wait_still();
    assert_eq!(
        views(&compositor),
        ["whole"; 2],
        "straight to the whole grid, everywhere"
    );
    compositor.action(Action::FocusDisplayRight);
    compositor.action(Action::Overview);
    compositor.wait_still();
    assert_eq!(
        views(&compositor),
        ["cell", "home"],
        "closed from the monitor, each goes back to what it showed"
    );

    compositor.configure("[overview]\nall_displays = false\n");
    compositor.action(Action::Overview);
    compositor.wait_still();
    assert_eq!(
        views(&compositor),
        ["cell", "overview"],
        "only where it was opened"
    );
}

#[test]
fn in_the_overview_a_grid_is_given_to_another_display() {
    let compositor = Compositor::new("1520x952,1280x720")
        .config("version = 1\n[overview]\nlist = true\n")
        .start();
    let _a = compositor.window("test.a");
    let _b = compositor.window("test.b");
    compositor.send(Request::send_to_grid(3));
    compositor.action(Action::Overview);
    compositor.wait_still();

    compositor.replay_finger(&common::drag(
        common::grid_button(0, 1, true),
        common::grid_button(1, 0, true),
        300,
    ));
    compositor.wait_still();
    assert_eq!(
        owners(&compositor),
        [(1, "headless"), (3, "headless-2")],
        "grid 3 dragged onto the monitor's row; the empty grid 2 it hid goes"
    );
    assert_eq!(
        displays(&compositor),
        (vec![1, 3], 0),
        "shown there; the keyboard stays"
    );
    assert_eq!(compositor.state().view, View::Overview);

    compositor.replay_finger(&common::drag(
        common::grid_button(1, 0, true),
        common::grid_button(0, 1, true),
        300,
    ));
    compositor.wait_still();
    assert_eq!(
        owners(&compositor),
        [(1, "headless"), (2, "headless-2"), (3, "headless")],
        "grid 3 dragged back here; the monitor gets a new one"
    );
    assert_eq!(displays(&compositor), (vec![3, 2], 0));

    compositor.send(Request::OutputRemove {
        name: "headless-2".into(),
    });
    compositor.send(Request::OutputAdd {
        size: [1280, 720],
        scale: None,
    });
    compositor.wait_still();
    assert_eq!(
        owners(&compositor),
        [(1, "headless"), (2, "headless-2"), (3, "headless")],
        "given ones belong where they were given"
    );
}

#[test]
fn a_click_on_a_monitors_top_bar_opens_the_panel_there() {
    let compositor = Compositor::start("1520x952,1280x720");
    let spots = compositor.state().displays[1].top_bar_spots.clone();
    let (_, x, w) = spots.iter().find(|s| s.0 == "wifi").expect("a Wi-Fi glyph");
    compositor.pointer_by(1520.0 + *x as f64 + *w as f64 / 2.0, 10.0);
    compositor.click();
    compositor.wait_still();
    assert_eq!(displays(&compositor).1, 1);
    assert!(
        compositor.state().control_center,
        "the control center on the monitor"
    );
    compositor.send(Request::grid(1));
    assert_eq!(displays(&compositor).1, 0);
    assert!(!compositor.state().control_center, "not on the panel");
    compositor.pointer_by(-1000.0, 300.0);
    compositor.click();
    compositor.wait_still();
    assert!(
        !compositor.state().control_center,
        "a click outside puts it away"
    );

    compositor.pointer_by(-5000.0, -1000.0);
    compositor.pointer_by(1520.0 + 640.0, 10.0);
    compositor.click();
    compositor.wait_still();
    assert!(
        compositor.state().notifications,
        "the middle opens the notifications"
    );
}

#[test]
fn a_tap_on_a_monitors_dock_takes_the_keyboard_to_the_window() {
    let compositor = Compositor::start("1520x952,1280x720");
    let _a = compositor.window("test.a");
    // The monitor shows its own empty grid's home, with the dock and test.a its one tile.
    compositor.pointer_by(1520.0 + 640.0, 720.0 - 54.0);
    compositor.click();
    compositor.wait_still();
    assert_eq!(
        displays(&compositor),
        (vec![1, 2], 0),
        "the window's display has the keyboard"
    );
    assert_eq!(compositor.focused_app().as_deref(), Some("test.a"));
    let _b = compositor.window("test.b");
    assert_eq!(
        grids(&compositor)[0].len(),
        2,
        "a new window goes to the keyboard's grid"
    );
}

#[test]
fn the_on_screen_keyboard_comes_up_only_on_a_touch_display() {
    let compositor = Compositor::start("1520x952,1280x720");
    compositor.pointer_by(2000.0, 300.0);
    compositor.click();
    let w = TestWindow::open_typing(&compositor.wayland, "test.typing", 0xff202020);
    wait_for("text input entered", || {
        w.text.entered.load(Ordering::Relaxed).then_some(())
    });
    compositor.wait_still();
    assert!(!compositor.state().osk, "the monitor is no touch display");

    compositor.send(Request::send_to_grid(1));
    compositor.wait_still();
    assert_eq!(
        displays(&compositor).1,
        0,
        "the keyboard went along to the panel"
    );
    wait_for("keyboard up on the panel", || {
        compositor.state().osk.then_some(())
    });
}

#[test]
fn a_grid_count_from_before_changes_nothing() {
    let compositor = Compositor::new("1520x952,1280x720")
        .config("version = 1\n[grid]\ngrids = 1\n")
        .start();
    assert_eq!(displays(&compositor).0, vec![1, 2]);
    assert_eq!(owners(&compositor), [(1, "headless"), (2, "headless-2")]);
}

#[test]
fn a_small_display_draws_every_view() {
    // vkms's 1024x768 and 800x600 at scale 2 (tools/drm-check.sh) once panicked the overview's
    // fit and home's grid on negative sizes.
    for size in ["1024x768@2", "800x600@2"] {
        let mut compositor = Compositor::start(size);
        let _w = compositor.window("test.small");
        compositor.wait_still();
        for action in [
            Action::Overview,
            Action::Home,
            Action::ToggleDock,
            Action::Notifications,
            Action::ControlCenter,
            Action::ToggleKeyboard,
        ] {
            compositor.action(action);
            compositor.wait_still();
            compositor.screenshot();
            compositor.action(action);
            compositor.wait_still();
            assert!(compositor.alive(), "{size} after {action:?}");
        }
    }
}

#[test]
fn a_new_display_starts_at_the_users_overview_zoom() {
    let compositor = Compositor::new("1520x952")
        .config("[overview]\nzoom = 0.3\n")
        .start();
    compositor.wait_still();
    compositor.send(Request::OutputAdd {
        size: [1280, 720],
        scale: None,
    });
    let zoom = |compositor: &Compositor| compositor.state().displays[1].zoom;
    assert_eq!(
        zoom(&compositor),
        300,
        "its home is at the user's zoom from the start"
    );
    compositor.wait_still();
    assert_eq!(zoom(&compositor), 300);
}

#[test]
fn a_sent_window_is_followed_only_when_the_setting_says() {
    for (follows, grid, app) in [(false, 1, "test.a"), (true, 3, "test.b")] {
        let compositor = Compositor::new("1520x952")
            .config(&format!("version = 1\n[grid]\nsend_follows = {follows}\n"))
            .start();
        let _a = compositor.window("test.a");
        let _b = compositor.window("test.b");
        let (a, b) = (
            compositor.window_id("test.a"),
            compositor.window_id("test.b"),
        );
        compositor.send(Request::send_to_grid(3));
        compositor.wait_still();
        assert_eq!(
            (grids(&compositor), owners(&compositor)[1].0),
            (vec![vec![a], vec![b]], 3),
            "follows = {follows}"
        );
        assert_eq!(
            (
                displays(&compositor).0[0],
                compositor.focused_app().as_deref()
            ),
            (grid, Some(app)),
            "follows = {follows}"
        );
    }
}

#[test]
fn a_grid_renumbered_keeps_its_windows_display_and_size() {
    let compositor = Compositor::new("1520x952,1280x720")
        .config("version = 1\n[grid]\nsize_1 = \"5x3\"\n")
        .start();
    let _a = compositor.window("test.a");
    let _b = compositor.window("test.b");
    compositor.send(Request::send_to_grid(2));
    compositor.wait_still();
    let before = grids(&compositor);
    let shown = displays(&compositor);
    assert_eq!(owners(&compositor), [(1, "headless"), (2, "headless-2")]);

    let renumber = |grid, to| match compositor.send(Request::RenumberGrid { grid, to }) {
        Response::Handled => {}
        other => panic!("{other:?}"),
    };
    renumber(1, 5);
    assert_eq!(owners(&compositor), [(2, "headless-2"), (5, "headless")]);
    assert_eq!(grids(&compositor), [before[1].clone(), before[0].clone()]);
    assert_eq!(
        displays(&compositor),
        (vec![5, 2], shown.1),
        "nothing moves"
    );
    let size = |n| {
        compositor
            .state()
            .grids
            .into_iter()
            .find(|g| g.number == n)
            .and_then(|g| g.size)
    };
    assert_eq!(size(5), Some([3, 5]), "its size goes with it");
    let config = compositor.config_text();
    assert!(
        config.contains("size_5 = \"5x3\"") && !config.contains("size_1"),
        "{config}"
    );

    renumber(5, 2);
    assert_eq!(
        owners(&compositor),
        [(2, "headless"), (5, "headless-2")],
        "to a number taken: the two trade"
    );
    assert_eq!(displays(&compositor), (vec![2, 5], shown.1));
    assert_eq!(size(2), Some([3, 5]));

    compositor.send(Request::grid(5));
    assert_eq!(displays(&compositor).1, 1, "Mod+N follows the number");

    assert!(
        compositor
            .reply(Request::RenumberGrid { grid: 3, to: 1 })
            .is_err(),
        "no grid 3"
    );
    assert!(
        compositor
            .reply(Request::RenumberGrid { grid: 2, to: 10 })
            .is_err()
    );
}
