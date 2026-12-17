mod common;

use std::sync::atomic::Ordering;

use common::{
    Compositor, client::TestWindow, drag, four_fingers, four_pinch, left_pull, lift, swipe,
    three_fingers, wait_for,
};
use subline_ipc::{
    Action, EdgeKind, EdgeOutcome, Event, FeedbackKind, Request, Response, Socket, View,
};

fn three_tiles(compositor: &Compositor) -> Vec<TestWindow> {
    let windows: Vec<_> = ["test.a", "test.b", "test.c"]
        .iter()
        .map(|app| {
            let w = TestWindow::open(&compositor.wayland, app, 0xff808080);
            wait_for(app, || (compositor.focused_app()? == *app).then_some(()));
            w
        })
        .collect();
    for w in &windows {
        wait_for("first buffer", || {
            (w.drawn_width.load(Ordering::Relaxed) > 0).then_some(())
        });
    }
    windows
}

/// a, b and c each alone in a cell of the middle row, c's at hand.
fn three_cells(compositor: &Compositor) -> Vec<TestWindow> {
    ["test.a", "test.b", "test.c"]
        .iter()
        .zip([-1, 0, 1])
        .map(|(app, x)| {
            compositor.send(Request::cell(x, 0));
            let w = TestWindow::open(&compositor.wayland, app, 0xff808080);
            wait_for(app, || (compositor.focused_app()? == *app).then_some(()));
            wait_for("first buffer", || {
                (w.drawn_width.load(Ordering::Relaxed) > 0).then_some(())
            });
            w
        })
        .collect()
}

fn enter_overview(compositor: &Compositor) {
    compositor.action(Action::Overview);
    compositor.wait_still();
    assert_eq!(compositor.state().view, View::Overview);
}

#[test]
fn overview_taps_and_pans() {
    let compositor = Compositor::start("1520x952");
    let _windows = three_cells(&compositor);
    compositor.action(Action::FocusLeft);
    compositor.wait_still();
    assert_eq!(compositor.focused_app().as_deref(), Some("test.b"));

    // At zoom 0.5 each cell is a 760 px tile; the one right of center is c's.
    enter_overview(&compositor);
    compositor.replay_finger(&[(0, 0.9, 0.5)]);
    assert_eq!(
        compositor.state().view,
        View::Cell,
        "a tap returns to the cell view"
    );
    assert_eq!(compositor.focused_app().as_deref(), Some("test.c"));
    compositor.wait_still();

    // Dragging the cells right goes as three fingers do: one cell back, to b, however far and fast.
    enter_overview(&compositor);
    let drag: Vec<_> = (0..=10)
        .map(|i| (i * 16_000, 0.3 + 0.06 * i as f64, 0.5))
        .collect();
    compositor.replay_finger(&drag);
    assert_eq!(
        compositor.state().view,
        View::Overview,
        "a pan stays in the overview"
    );
    assert_eq!(compositor.focused_app().as_deref(), Some("test.b"));
    compositor.wait_still();

    compositor.replay_finger(&[(0, 0.5, 0.08)]);
    let state = compositor.state();
    assert_eq!(
        (state.view, state.cell),
        (View::Home, common::at(0, 1)),
        "a tap above goes to the empty cell above b"
    );
}

/// Center of the n-th dock tile on a 1520x952 output with three apps, screen-normalized.
fn dock_tile(n: usize) -> (f64, f64) {
    let x = 658 + 12 + n as i32 * 64 + 26;
    (x as f64 / 1520.0, 898.0 / 952.0)
}

#[test]
fn dock_tiles_focus_their_app() {
    let compositor = Compositor::start("1520x952");
    let _windows = three_cells(&compositor);

    enter_overview(&compositor);
    assert!(compositor.state().dock, "the overview shows the dock");
    let (x, y) = dock_tile(0);
    compositor.replay_finger(&[(0, x, y)]);
    let state = compositor.state();
    assert_eq!((state.view, state.dock), (View::Cell, false));
    assert_eq!(compositor.focused_app().as_deref(), Some("test.a"));
    compositor.wait_still();

    compositor.action(Action::ToggleDock);
    compositor.wait_still();
    let (x, y) = dock_tile(2);
    compositor.replay_finger(&[(0, x, y)]);
    assert_eq!(
        compositor.focused_app().as_deref(),
        Some("test.c"),
        "the dock over the cell view works too"
    );
    assert!(!compositor.state().dock);
    // A touch on the app focuses what is under it on screen, so let the cell view arrive first.
    compositor.wait_still();

    compositor.action(Action::ToggleDock);
    compositor.replay_finger(&[(0, 0.5, 0.3)]);
    assert!(
        !compositor.state().dock,
        "a touch elsewhere puts the dock away"
    );
    assert_eq!(compositor.focused_app().as_deref(), Some("test.c"));
}

#[test]
fn swiping_the_dock_down_puts_it_away() {
    let compositor = Compositor::start("1520x952");
    let _windows = three_tiles(&compositor);
    compositor.action(Action::ToggleDock);
    compositor.wait_still();
    let (x, y) = dock_tile(1);
    let swipe: Vec<_> = (0..6)
        .map(|i| (i * 16_000, x, y + i as f64 * 0.02))
        .collect();
    compositor.replay_finger(&swipe);
    assert!(!compositor.state().dock);
    assert_eq!(
        compositor.focused_app().as_deref(),
        Some("test.c"),
        "a swipe is not a tap on the tile"
    );
}

fn apps(compositor: &Compositor) -> Vec<String> {
    let state = compositor.state();
    state
        .cells
        .iter()
        .flat_map(|w| &w.tiles)
        .filter_map(|c| c.window.app_id.clone())
        .collect()
}

#[test]
fn a_tiles_label_lies_over_its_top_and_its_button_closes_it() {
    let compositor = Compositor::new("1520x952")
        .config("version = 1\n[overview]\ngap = 0\n")
        .start();
    let windows = three_cells(&compositor);
    enter_overview(&compositor);
    // c's tile is 760x460 at the center, from y 254: its label row the tile's top 36 px, the
    // button's middle 18 px in from the right end. With no gap, above the tile is the cell above.
    let shot = compositor.screenshot();
    assert_ne!(
        shot.pixel((1122, 272)),
        [0x80; 3],
        "the button over the window"
    );
    assert_eq!(
        shot.pixel((760, 400)),
        [0x80; 3],
        "the window below the row"
    );
    compositor.replay_finger(&[(0, 1122.0 / 1520.0, 236.0 / 952.0)]);
    assert_ne!(
        compositor.state().view,
        View::Overview,
        "above the tile is no button"
    );
    assert!(!windows[2].closed.load(Ordering::Relaxed));
    compositor.send(Request::cell(1, 0));
    compositor.wait_still();
    enter_overview(&compositor);
    compositor.replay_finger(&[(0, 1122.0 / 1520.0, 272.0 / 952.0)]);
    wait_for("c to close", || {
        (!apps(&compositor).contains(&"test.c".to_owned())).then_some(())
    });
    assert_eq!(
        compositor.state().view,
        View::Overview,
        "closing stays in the overview"
    );
}

#[test]
fn on_a_small_tile_only_the_button_as_drawn_closes() {
    const BLUE: (u32, [u8; 3]) = (0xff2040c0, [0x20, 0x40, 0xc0]);
    let compositor = Compositor::new("1520x952")
        .config(common::TWO_STAGES)
        .start();
    let _a = compositor.open("test.a", 0xff808080);
    let _b = compositor.open("test.b", 0xff606060);
    let c = compositor.open("test.c", BLUE.0);
    compositor.action(Action::Overview);
    compositor.action(Action::Overview);
    compositor.wait_still();
    assert_eq!(compositor.level(), (View::Overview, true));
    let [x, y, w, _] = compositor.screenshot().bounds(BLUE.1).unwrap();
    assert!(w < 200, "a third of a cell of the whole grid: {w}");
    // Beside the button, where a tile with room to spare would still close.
    let from_right = |px: usize| compositor.at_px(((x + w - 18 - px) as f64, (y - 18) as f64));
    compositor.tap(from_right(30));
    wait_for("into the window", || {
        (compositor.state().view == View::Cell).then_some(())
    });
    assert_eq!(compositor.focused_app().as_deref(), Some("test.c"));
    assert!(!c.closed.load(Ordering::Relaxed));

    compositor.wait_still();
    compositor.action(Action::Overview);
    compositor.action(Action::Overview);
    compositor.wait_still();
    compositor.tap(from_right(0));
    wait_for("c to close", || {
        (!apps(&compositor).contains(&"test.c".to_owned())).then_some(())
    });
}

#[test]
fn labels_at_the_bottom_lie_over_the_tiles_bottom_and_close_from_there() {
    let compositor = Compositor::new("1520x952")
        .config("version = 1\n[overview]\nlabels_at = \"bottom\"\n")
        .start();
    let windows = three_cells(&compositor);
    enter_overview(&compositor);
    // c's tile is 760x460 at the center, from y 254 to 714: its label row the bottom 36 px.
    let shot = compositor.screenshot();
    assert_ne!(
        shot.pixel((1122, 696)),
        [0x80; 3],
        "the button over the window's bottom"
    );
    assert_eq!(shot.pixel((1122, 272)), [0x80; 3], "nothing over its top");
    assert_eq!(shot.pixel((760, 400)), [0x80; 3]);
    compositor.replay_finger(&[(0, 1122.0 / 1520.0, 696.0 / 952.0)]);
    wait_for("c to close", || {
        (!apps(&compositor).contains(&"test.c".to_owned())).then_some(())
    });
    assert!(windows[2].closed.load(Ordering::Relaxed));
    assert_eq!(compositor.state().view, View::Overview);
}

#[test]
fn the_label_size_scales_the_row_and_its_button() {
    let compositor = Compositor::new("1520x952")
        .config("version = 1\n[overview]\nlabel_size = 1.5\n")
        .start();
    let windows = three_cells(&compositor);
    enter_overview(&compositor);
    // c's tile is 760x460 at the center, from x 380 and y 254: its row 54 px, the button 36 px
    // across, 9 px in from the row's top right.
    let shot = compositor.screenshot();
    assert_ne!(
        shot.pixel((760, 254 + 45)),
        [0x80; 3],
        "the row reaches 54 px down"
    );
    assert_eq!(
        shot.pixel((760, 254 + 60)),
        [0x80; 3],
        "the window below it"
    );
    compositor.replay_finger(&[(0, 1113.0 / 1520.0, 281.0 / 952.0)]);
    wait_for("c to close", || {
        (!apps(&compositor).contains(&"test.c".to_owned())).then_some(())
    });
    assert!(windows[2].closed.load(Ordering::Relaxed));
}

#[test]
fn the_list_and_the_tiles_labels_can_be_turned_off() {
    let compositor = Compositor::new("1520x952")
        .config("version = 1\n[overview]\nlist = true\n")
        .start();
    let windows = three_cells(&compositor);
    enter_overview(&compositor);
    // The list's rows lie over b's tile; c's label row, its X at 1122, over c's top.
    let (row, cross) = ((150, 442), (1122, 272));
    let shot = compositor.screenshot();
    assert_ne!(shot.pixel(row), [0x80; 3], "the list over b");
    assert_ne!(shot.pixel(cross), [0x80; 3], "c's close button");

    compositor.configure("version = 1\n[overview]\nlist = false\nlabels = false\n");
    wait_for("the list to go", || {
        (compositor.screenshot().pixel(row) == [0x80; 3]).then_some(())
    });
    let shot = compositor.screenshot();
    assert_eq!(shot.pixel(cross), [0x80; 3], "no label row");
    assert_eq!(compositor.state().view, View::Overview);

    compositor.replay_finger(&[(0, cross.0 as f64 / 1520.0, cross.1 as f64 / 952.0)]);
    assert_eq!(
        compositor.state().view,
        View::Cell,
        "where the X was is c's window"
    );
    assert!(!windows[2].closed.load(Ordering::Relaxed));
    compositor.wait_still();
    enter_overview(&compositor);
    compositor.replay_finger(&[(0, row.0 as f64 / 1520.0, row.1 as f64 / 952.0)]);
    assert_eq!(
        (compositor.state().view, compositor.cell()),
        (View::Cell, common::at(0, 0)),
        "where a row was is b's tile"
    );
    assert_eq!(compositor.focused_app().as_deref(), Some("test.b"));
}

#[test]
fn holding_a_cells_close_button_closes_its_windows() {
    let compositor = Compositor::new("1520x952")
        .config("version = 1\n[overview]\nlist = true\n")
        .start();
    let windows = three_tiles(&compositor);
    compositor.send(Request::cell(1, 0));
    let other = TestWindow::open(&compositor.wayland, "test.d", 0xff808080);
    wait_for("d", || {
        (compositor.focused_app()? == "test.d").then_some(())
    });
    compositor.send(Request::cell(0, 0));
    enter_overview(&compositor);

    // The list of the nine cells is centered down the left side under the top bar, each row of the
    // grid a group: rows 44 high, 6 apart and 12 more between groups, the first at y 258, the
    // close button first. The middle cell's row is at y 482, the one after it at 532.
    let button = (30.0 / 1520.0, 504.0 / 952.0);
    compositor.replay_finger(&[(0, button.0, button.1)]);
    compositor.wait_still();
    assert_eq!(apps(&compositor).len(), 4, "a tap does not close");
    assert_eq!(compositor.state().view, View::Overview);

    let mut events = Socket::connect_to(&compositor.ipc).unwrap();
    assert_eq!(
        events.send(&Request::EventStream).unwrap(),
        Ok(Response::Handled)
    );
    compositor.replay_events(&[(0, 0, "down", button)]);
    compositor.wait_held();
    compositor.replay_events(&[(900_000, 0, "up", button)]);
    wait_for("a, b and c to close", || {
        (apps(&compositor) == ["test.d"]).then_some(())
    });
    let felt = wait_for("felt", || match events.read_event().ok()? {
        Event::Feedback {
            kind: FeedbackKind::Haptic,
            name,
            ..
        } => Some(name),
        _ => None,
    });
    assert_eq!(felt, "double", "a thing done that cannot be undone");
    assert!(windows.iter().all(|w| w.closed.load(Ordering::Relaxed)));
    assert!(
        !other.closed.load(Ordering::Relaxed),
        "the other cell keeps its window"
    );

    // A tap on a row's name goes to that cell.
    compositor.wait_still();
    compositor.replay_finger(&[(0, 110.0 / 1520.0, 554.0 / 952.0)]);
    wait_for("d's cell", || {
        (compositor.focused_app()? == "test.d").then_some(())
    });
}

#[test]
fn vertical_drags_move_between_cells_from_tiles_too() {
    let compositor = Compositor::start("1520x952");
    let windows = three_cells(&compositor);
    let start = compositor.cell();
    enter_overview(&compositor);

    // c's tile is at the center; below it is an empty cell.
    compositor.replay_finger(&drag((0.5, 0.55), (0.5, 0.25), 300));
    compositor.wait_still();
    assert_eq!(
        compositor.cell(),
        below(start),
        "a drag up on a tile goes down a cell"
    );
    assert_eq!(compositor.state().view, View::Overview);

    // Now c's tile shows above, its lower part from the top down to y 216.
    compositor.replay_finger(&drag((0.5, 0.12), (0.5, 0.38), 300));
    compositor.wait_still();
    assert_eq!(compositor.cell(), start, "and down on one goes back up");

    compositor.replay_finger(&drag((0.5, 0.78), (0.5, 0.5), 300));
    compositor.wait_still();
    assert_eq!(
        compositor.cell(),
        below(start),
        "empty space moves the same way"
    );
    assert!(
        windows.iter().all(|w| !w.closed.load(Ordering::Relaxed)),
        "no drag closes a window"
    );
    assert_eq!(apps(&compositor).len(), 3);
}

#[test]
fn a_cell_swipe_shows_no_close_button_to_press() {
    // The traces were held with the bottom port up: screen (x, y) is native (y, 1 - x).
    let compositor = Compositor::new("1520x952").rotation(90).start();
    let windows = three_tiles(&compositor);
    let start = compositor.cell();
    compositor.send(Request::cell(start.x, start.y - 1));
    let other = TestWindow::open(&compositor.wayland, "test.d", 0xff808080);
    wait_for("d", || {
        (compositor.focused_app()? == "test.d").then_some(())
    });
    compositor.send(Request::cell(start.x, start.y));
    compositor.wait_still();

    compositor.replay("three-finger-up.jsonl");
    assert_eq!(compositor.cell(), below(start));
    // While it settles, a tap where the overview has the close button goes to the app.
    let (x, y) = (30.0 / 1520.0, 476.0 / 952.0);
    compositor.replay_finger(&[(0, y, 1.0 - x)]);
    compositor.wait_still();
    assert_eq!(compositor.state().view, View::Cell);
    assert_eq!(apps(&compositor).len(), 4);
    assert!(
        windows
            .iter()
            .chain([&other])
            .all(|w| !w.closed.load(Ordering::Relaxed))
    );
}

#[test]
fn four_fingers_up_zoom_out_to_the_overview_and_down_back() {
    let compositor = Compositor::start("1520x952");
    let w = TestWindow::open(&compositor.wayland, "test.a", 0xff808080);
    wait_for("first buffer", || {
        (w.drawn_width.load(Ordering::Relaxed) > 0).then_some(())
    });
    compositor.wait_still();
    let start = compositor.cell();
    let side = (20, 476);
    assert_eq!(
        compositor.screenshot().pixel(side),
        [0x80; 3],
        "the window fills the screen"
    );

    // A tenth of the height up: the window's lower edge follows to zoom 0.8.
    let short = four_fingers(0, (0.5, 0.7), (0.5, 0.6), 96, 160);
    compositor.replay_events(&short);
    assert_ne!(
        compositor.screenshot().pixel(side),
        [0x80; 3],
        "the window shrinks under the fingers"
    );
    assert_eq!(compositor.state().view, View::Cell);
    compositor.replay_events(&lift(&short));
    let state = compositor.state();
    assert_eq!(state.view, View::Cell, "a short, slow swipe springs back");
    assert!(state.animating);
    compositor.wait_still();
    assert_eq!(compositor.screenshot().pixel(side), [0x80; 3]);

    swipe(
        &compositor,
        four_fingers(1_000_000, (0.5, 0.7), (0.5, 0.4), 160, 0),
    );
    let state = compositor.state();
    assert_eq!(
        (state.view, state.dock),
        (View::Overview, true),
        "a long swipe up opens the overview"
    );
    compositor.wait_still();

    swipe(
        &compositor,
        four_fingers(2_000_000, (0.5, 0.3), (0.5, 0.35), 96, 160),
    );
    assert_eq!(
        compositor.state().view,
        View::Overview,
        "a short swipe down stays"
    );
    compositor.wait_still();

    swipe(
        &compositor,
        four_fingers(3_000_000, (0.5, 0.3), (0.5, 0.6), 160, 0),
    );
    let state = compositor.state();
    assert_eq!(
        (state.view, state.cell),
        (View::Cell, start),
        "a long swipe down closes it"
    );
}

#[test]
fn four_fingers_sideways_and_down_keep_moving_the_cells() {
    let compositor = Compositor::start("1520x952");
    let _windows = three_cells(&compositor);
    compositor.wait_still();

    swipe(&compositor, four_fingers(0, (0.4, 0.5), (0.8, 0.5), 160, 0));
    assert_eq!(
        compositor.focused_app().as_deref(),
        Some("test.b"),
        "right: the cell to the left"
    );
    compositor.wait_still();
    let start = compositor.cell();

    compositor.action(Action::FocusDown);
    compositor.wait_still();
    assert_eq!(compositor.cell(), below(start));
    swipe(
        &compositor,
        four_fingers(1_000_000, (0.5, 0.3), (0.5, 0.7), 160, 0),
    );
    let state = compositor.state();
    assert_eq!(
        (state.view, state.cell),
        (View::Cell, start),
        "down: the cell above"
    );
}

#[test]
fn four_fingers_gathering_zoom_out_to_the_overview_and_spreading_back() {
    let compositor = Compositor::start("1520x952");
    let w = TestWindow::open(&compositor.wayland, "test.a", 0xff808080);
    wait_for("first buffer", || {
        (w.drawn_width.load(Ordering::Relaxed) > 0).then_some(())
    });
    compositor.wait_still();
    let side = (20, 476);

    let short = four_pinch(0, (0.5, 0.5), 1.0, 0.85, 96, 160);
    compositor.replay_events(&short);
    assert_ne!(
        compositor.screenshot().pixel(side),
        [0x80; 3],
        "the window shrinks with the fingers"
    );
    assert_eq!(compositor.state().view, View::Cell);
    compositor.replay_events(&lift(&short));
    assert_eq!(
        compositor.state().view,
        View::Cell,
        "a small, slow gather springs back"
    );
    compositor.wait_still();
    assert_eq!(compositor.screenshot().pixel(side), [0x80; 3]);

    swipe(
        &compositor,
        four_pinch(1_000_000, (0.5, 0.5), 1.0, 0.4, 160, 0),
    );
    let state = compositor.state();
    assert_eq!(
        (state.view, state.dock),
        (View::Overview, true),
        "gathering opens the overview"
    );
    compositor.wait_still();

    swipe(
        &compositor,
        four_pinch(3_000_000, (0.5, 0.5), 0.5, 0.6, 96, 160),
    );
    assert_eq!(
        compositor.state().view,
        View::Overview,
        "a small, slow spread stays"
    );
    compositor.wait_still();

    swipe(
        &compositor,
        four_pinch(4_000_000, (0.5, 0.5), 0.5, 1.0, 160, 0),
    );
    assert_eq!(compositor.state().view, View::Cell, "spreading leaves it");
}

#[test]
fn gestures_follow_their_bindings() {
    let config = "[gestures]\nthree.up = \"overview\"\nthree.left = \"control-center\"\nfour.pinch_in = \"none\"\n";
    let compositor = Compositor::new("1520x952").config(config).start();
    let _windows = three_tiles(&compositor);
    compositor.wait_still();
    let start = compositor.cell();

    swipe(&compositor, four_pinch(0, (0.5, 0.5), 1.0, 0.4, 160, 0));
    assert_eq!(compositor.state().view, View::Cell, "gathering is unbound");

    swipe(
        &compositor,
        three_fingers(1_000_000, (0.5, 0.7), (0.5, 0.4), 160),
    );
    let state = compositor.state();
    assert_eq!(
        (state.view, state.cell),
        (View::Overview, start),
        "three fingers up open the overview"
    );
    compositor.wait_still();

    swipe(
        &compositor,
        three_fingers(2_000_000, (0.5, 0.3), (0.5, 0.6), 160),
    );
    assert_eq!(compositor.state().view, View::Cell, "and down leave it");
    compositor.wait_still();

    swipe(
        &compositor,
        three_fingers(3_000_000, (0.6, 0.5), (0.3, 0.5), 160),
    );
    assert!(
        compositor.state().control_center,
        "three fingers left open the control center"
    );
    assert_eq!(
        compositor.focused_app().as_deref(),
        Some("test.c"),
        "and move no tile"
    );
}

#[test]
fn the_overview_zoom_follows_the_setting_as_it_changes() {
    // Measured by the window's colour: no focus line over its edges.
    let compositor = Compositor::new("1520x952")
        .config("version = 1\n[focus]\nborder = false\n")
        .start();
    let w = TestWindow::open(&compositor.wayland, "test.a", 0xffc02020);
    wait_for("first buffer", || {
        (w.drawn_width.load(Ordering::Relaxed) > 0).then_some(())
    });
    enter_overview(&compositor);
    let width = || {
        let shot = compositor.screenshot();
        let xs: Vec<usize> = (0..1520)
            .filter(|&x| shot.pixel((x, 476)) == [0xc0, 0x20, 0x20])
            .collect();
        xs.last().unwrap() - xs.first().unwrap() + 1
    };
    assert_eq!(width(), 760, "half the screen by default");

    std::fs::write(
        compositor.dir().join("subline/config.toml"),
        "version = 1\n[overview]\nzoom = 0.3\n[focus]\nborder = false\n",
    )
    .unwrap();
    wait_for("the new zoom", || {
        (compositor.state().animating || width() != 760).then_some(())
    });
    compositor.wait_still();
    assert_eq!(width(), 456);
    assert_eq!(compositor.state().view, View::Overview);
}

#[test]
fn a_grid_changed_in_the_overview_shows_in_the_overview() {
    let compositor = Compositor::new("1520x952")
        .config(common::TWO_STAGES)
        .start();
    let _a = TestWindow::open(&compositor.wayland, "test.a", 0xff808080);
    wait_for("first buffer", || {
        (_a.drawn_width.load(Ordering::Relaxed) > 0).then_some(())
    });
    compositor.wait_still();
    enter_overview(&compositor);

    compositor.send(subline_ipc::Request::grid(2));
    let state = compositor.state();
    assert_eq!(
        (state.grid, state.view, state.dock),
        (2, View::Overview, true),
        "a new, empty grid in the overview"
    );
    compositor.send(subline_ipc::Request::grid(1));
    assert_eq!(
        (compositor.state().grid, compositor.state().view),
        (1, View::Overview),
        "and back"
    );
    assert_eq!(
        compositor.state().grids.len(),
        1,
        "the empty grid left goes"
    );

    compositor.action(Action::Overview);
    assert!(compositor.state().whole);
    compositor.send(subline_ipc::Request::grid(3));
    let state = compositor.state();
    assert_eq!(
        (state.grid, state.view, state.whole),
        (3, View::Overview, true),
        "the whole grid stays whole"
    );
}

#[test]
fn a_grid_on_another_display_opens_the_overview_there() {
    let compositor = Compositor::start("1520x952,1280x720");
    enter_overview(&compositor);
    compositor.send(subline_ipc::Request::grid(2));
    let state = compositor.state();
    let focused = state.displays.iter().position(|d| d.focused);
    assert_eq!(
        (focused, state.grid, state.view),
        (Some(1), 2, View::Overview),
        "the monitor shows its grid in its overview"
    );
}

#[test]
fn four_fingers_open_the_overview_with_no_windows() {
    let compositor = Compositor::start("1520x952");
    assert_eq!(compositor.state().view, View::Home);
    swipe(&compositor, four_fingers(0, (0.5, 0.7), (0.5, 0.4), 160, 0));
    assert_eq!(
        compositor.state().view,
        View::Overview,
        "an empty grid has an overview too"
    );
    compositor.wait_still();
    swipe(
        &compositor,
        four_fingers(1_000_000, (0.5, 0.3), (0.5, 0.6), 160, 0),
    );
    assert_eq!(
        compositor.state().view,
        View::Home,
        "and leaving it comes back home"
    );
}

#[test]
fn a_close_button_held_fills_only_on_its_own_display() {
    // The finger moves the keyboard to the first display, and the other's focus line fades as it
    // goes; that is not what is looked for here.
    let compositor = Compositor::new("1520x952,1520x952")
        .config("version = 1\n[focus]\nborder = false\n")
        .start();
    let _windows = three_tiles(&compositor);
    enter_overview(&compositor);
    compositor.send(subline_ipc::Request::grid(2));
    let _other = TestWindow::open(&compositor.wayland, "test.d", 0xff808080);
    wait_for("d", || {
        (compositor.focused_app()? == "test.d").then_some(())
    });
    compositor.wait_still();
    _other.caught_up();
    compositor.wait_still();
    let before = compositor.screenshot_of(Some("headless-2"));

    // The touchscreen is the first display's: its middle cell's close button, as above.
    let button = (30.0 / 1520.0, 504.0 / 952.0);
    compositor.replay_events(&[(0, 0, "down", button)]);
    compositor.wait_held();
    let held = compositor.screenshot_of(Some("headless-2"));
    compositor.replay_events(&[(400_000, 0, "up", (0.5, 0.05))]);
    let differ = (0..952)
        .step_by(2)
        .flat_map(|y| (0..400).step_by(2).map(move |x| (x, y)))
        .filter(|&p| before.pixel(p) != held.pixel(p))
        .count();
    assert_eq!(differ, 0, "the other display's list stays as it was");
}

#[test]
fn where_there_is_no_stage_beyond_the_top_bars_left_pull_ends_at_the_overview() {
    let one_cell = "version = 1\n[grid]\nrows = 1\ncolumns = 1\n[overview]\nfit = false\n";
    for (config, whole) in [
        (one_cell, false),
        ("version = 1\n[overview]\nfit = true\n", true),
    ] {
        let compositor = Compositor::new("1520x952").config(config).start();
        let w = TestWindow::open(&compositor.wayland, "test.a", 0xff808080);
        wait_for("first buffer", || {
            (w.drawn_width.load(Ordering::Relaxed) > 0).then_some(())
        });
        compositor.wait_still();
        let mut events = Socket::connect_to(&compositor.ipc).unwrap();
        assert_eq!(
            events.send(&Request::EventStream).unwrap(),
            Ok(Response::Handled)
        );
        let held = left_pull(&[65.0]);
        compositor.replay_events(&held);
        compositor.replay_events(&lift(&held));
        let mut ticks = 0;
        let outcome = loop {
            match events.read_event().unwrap() {
                Event::Feedback {
                    kind: FeedbackKind::Haptic,
                    ..
                } => ticks += 1,
                Event::EdgeEnded {
                    edge: EdgeKind::Top,
                    outcome,
                    ..
                } => break outcome,
                _ => {}
            }
        };
        assert_eq!(
            (ticks, outcome),
            (1, EdgeOutcome::Overview),
            "{config}: one stage, one tick"
        );
        let state = compositor.state();
        assert_eq!(
            (state.view, state.whole),
            (View::Overview, whole),
            "{config}: fitted, the overview is the whole grid"
        );
    }
}

#[test]
fn with_motion_off_whatever_is_asked_for_is_there_at_once() {
    let compositor = Compositor::new("1520x952")
        .config("version = 1\n[appearance]\nmotion = \"off\"\n")
        .start();
    let _a = TestWindow::open(&compositor.wayland, "test.a", 0xff808080);
    wait_for("the cell view", || {
        (compositor.state().view == View::Cell).then_some(())
    });
    compositor.wait_still();
    let at_rest = |what: &str| {
        let state = compositor.state();
        assert!(!state.animating, "{what}: nothing on its way");
        state
    };

    compositor.action(Action::Home);
    assert_eq!(at_rest("home").view, View::Home);
    compositor.action(Action::Home);
    assert_eq!(at_rest("back from home").view, View::Cell);

    compositor.action(Action::Notifications);
    assert!(at_rest("the notifications").notifications);
    compositor.action(Action::ControlCenter);
    // The one panel is gone at once; the other is out by the next frame.
    assert!(!at_rest("the notifications give way").notifications);
    wait_for("control center in their place", || {
        compositor.state().control_center.then_some(())
    });
    at_rest("control center out");
    compositor.action(Action::ControlCenter);
    assert!(!at_rest("control center away").control_center);

    compositor.action(Action::FocusRight);
    assert_eq!(at_rest("the next cell").cell, common::at(1, 0));
    compositor.action(Action::FocusLeft);
    assert_eq!(at_rest("and back").cell, common::at(0, 0));

    // Three fingers dragged short of the next cell and let go: back where it was, at once.
    let held = common::three_held((0.7, 0.5), (0.62, 0.5));
    compositor.replay_events(&held);
    compositor.replay_events(&lift(&held));
    assert_eq!(at_rest("a drag let go").cell, common::at(0, 0));

    compositor.send(Request::Sensor("right-up".into()));
    assert_eq!(compositor.outputs().outputs[0].transform, "270");
    at_rest("the display turned");
}

#[test]
fn with_motion_off_the_overview_is_there_at_once() {
    let compositor = Compositor::new("1520x952")
        .config("version = 1\n[appearance]\nmotion = \"off\"\n")
        .start();
    let _a = TestWindow::open(&compositor.wayland, "test.a", 0xff808080);
    wait_for("the cell view", || {
        (compositor.state().view == View::Cell).then_some(())
    });
    compositor.wait_still();
    let zoom = || compositor.state().displays[0].zoom;
    compositor.action(Action::Overview);
    let first = zoom();
    assert!(first < 1000, "already zoomed out: {first}");
    compositor.wait_still();
    assert_eq!(zoom(), first, "nothing left to move");
    compositor.send(Request::KeyTap { code: 1 });
    wait_for("the cell view", || {
        (compositor.state().view == View::Cell).then_some(())
    });
    assert_eq!(zoom(), 1000, "and back at once");

    compositor.configure("version = 1\n");
    compositor.wait_still();
    compositor.action(Action::Overview);
    let first = zoom();
    compositor.wait_still();
    assert!(
        first > zoom() + 100,
        "with motion on it zooms out over frames: {first} then {}",
        zoom()
    );
}

/// The cell below `at`.
fn below(at: subline_ipc::CellAt) -> subline_ipc::CellAt {
    subline_ipc::CellAt::new(at.x, at.y - 1)
}

/// Each grid's number and windows.
fn numbered(c: &Compositor) -> Vec<(usize, Vec<u64>)> {
    c.state()
        .grids
        .into_iter()
        .map(|g| (g.number, g.windows))
        .collect()
}

#[test]
fn a_grids_menu_gives_it_another_number_by_a_tap_or_a_key() {
    let c = Compositor::start("1520x952");
    let _a = c.window("test.a");
    c.send(Request::grid(2));
    let _b = c.window("test.b");
    c.send(Request::grid(1));
    c.wait_still();
    let before = numbered(&c);
    let [(1, a), (2, b)] = &before[..] else {
        panic!("{before:?}");
    };
    let (a, b) = (a.clone(), b.clone());
    c.action(Action::Overview);
    c.wait_still();
    let hits = || c.state().overview_hits;
    let middle = |name: &str| {
        let r = wait_for(name, || hits().into_iter().find(|h| h.name == name)).rect;
        c.at_px((
            r[0] as f64 + r[2] as f64 / 2.0,
            r[1] as f64 + r[3] as f64 / 2.0,
        ))
    };
    let numbers = || {
        hits()
            .into_iter()
            .filter(|h| h.name.starts_with("number:"))
            .count()
    };
    let open_menu = |grid: usize| {
        c.pointer_to(middle(&format!("grid:{grid}")));
        c.click_secondary();
        wait_for("the menu's numbers", || (numbers() == 9).then_some(()));
    };

    open_menu(1);
    c.tap(middle("number:2"));
    wait_for("the two traded", || {
        (numbered(&c) == [(1, b.clone()), (2, a.clone())]).then_some(())
    });
    assert_eq!(numbers(), 0, "the menu closed");
    assert_eq!(
        c.state().displays[0].grid,
        2,
        "the display shows what it showed"
    );
    assert_eq!(c.state().view, View::Overview);

    open_menu(2);
    c.key(4);
    wait_for("to a free number by its key", || {
        (numbered(&c) == [(1, b.clone()), (3, a.clone())]).then_some(())
    });
    assert_eq!(c.state().displays[0].grid, 3);

    open_menu(3);
    c.key(1);
    wait_for("Esc closes the menu", || (numbers() == 0).then_some(()));
    assert_eq!(c.state().view, View::Overview, "and only the menu");
    assert_eq!(numbered(&c), [(1, b.clone()), (3, a.clone())]);
}

#[test]
fn a_tiles_menu_sends_it_to_another_grid_or_closes_it() {
    let c = Compositor::start("1520x952");
    let a = c.window("test.a");
    let b = c.window("test.b");
    c.wait_still();
    let windows = |grid: usize| {
        numbered(&c)
            .into_iter()
            .find(|(n, _)| *n == grid)
            .map(|(_, w)| w.len())
    };
    assert_eq!(windows(1), Some(2));
    enter_overview(&c);
    let hits = || c.state().overview_hits;
    let middle = |name: &str| {
        let r = wait_for(name, || hits().into_iter().find(|h| h.name == name)).rect;
        c.at_px((
            r[0] as f64 + r[2] as f64 / 2.0,
            r[1] as f64 + r[3] as f64 / 2.0,
        ))
    };
    let menu = || {
        hits()
            .into_iter()
            .filter(|h| h.name.starts_with("number:") || h.name.starts_with("menu:"))
            .map(|h| h.name)
            .collect::<Vec<_>>()
    };
    let open = |what: &str| wait_for(what, || (menu().len() == 10).then_some(()));
    // At zoom 0.5 the cell is 760x476 at the center, a's tile its left half.
    let on_a = c.at_px((570.0, 520.0));

    let half = b.drawn_width.load(Ordering::Relaxed);
    c.pointer_to(on_a);
    c.click_secondary();
    open("the menu by a right click");
    assert!(menu().contains(&"menu:창 닫기".to_owned()), "{:?}", menu());
    c.tap(middle("number:3"));
    wait_for("a in grid 3", || (windows(3) == Some(1)).then_some(()));
    assert_eq!(windows(1), Some(1));
    assert!(menu().is_empty(), "the menu closed");
    assert_eq!(c.state().view, View::Overview, "the overview stays");
    assert_eq!(c.state().displays[0].grid, 1, "on the grid it showed");

    // b grows into the whole cell once its wider buffer is in. Held still, its menu opens and
    // stays once the finger lets go.
    wait_for("b's wider buffer", || {
        (b.drawn_width.load(Ordering::Relaxed) > half).then_some(())
    });
    c.wait_still();
    let on_b = c.at_px((950.0, 520.0));
    c.replay_events(&[(0, 0, "down", on_b)]);
    c.wait_held();
    open("the menu by a hold");
    c.replay_events(&[(700_000, 0, "up", on_b)]);
    c.wait_still();
    assert_eq!(menu().len(), 10, "the menu stays after the finger");
    c.tap(middle("menu:창 닫기"));
    wait_for("b to close", || {
        b.closed.load(Ordering::Relaxed).then_some(())
    });
    assert!(menu().is_empty());
    assert!(!a.closed.load(Ordering::Relaxed));
}

#[test]
fn a_tile_held_then_moved_leaves_its_menu_and_is_lifted() {
    let c = Compositor::start("1520x952");
    let _a = c.window("test.a");
    let _b = c.window("test.b");
    c.wait_still();
    enter_overview(&c);
    let numbers = || {
        c.state()
            .overview_hits
            .into_iter()
            .filter(|h| h.name.starts_with("number:"))
            .count()
    };
    let (on_a, on_b) = (c.at_px((570.0, 520.0)), c.at_px((950.0, 520.0)));
    c.replay_events(&[(0, 0, "down", on_a)]);
    c.wait_held();
    wait_for("the menu", || (numbers() == 9).then_some(()));
    c.replay_events(&[
        (600_000, 0, "motion", c.at_px((620.0, 520.0))),
        (616_000, 0, "motion", c.at_px((800.0, 520.0))),
        (632_000, 0, "motion", on_b),
    ]);
    wait_for("the menu to close", || (numbers() == 0).then_some(()));
    c.replay_events(&[(700_000, 0, "up", on_b)]);
    c.wait_still();
    assert_eq!(apps(&c), ["test.b", "test.a"], "a put in b's place");
}
