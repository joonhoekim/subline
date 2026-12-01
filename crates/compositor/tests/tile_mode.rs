mod common;

use std::sync::atomic::Ordering;

use common::{Compositor, Events, wait_for};
use subline_ipc::Action;

fn apps(compositor: &Compositor, cell: usize) -> Vec<String> {
    compositor.state().cells[cell]
        .tiles
        .iter()
        .map(|c| c.window.app_id.clone().unwrap_or_default())
        .collect()
}

fn tiles(compositor: &Compositor, cell: usize) -> Vec<[i32; 4]> {
    compositor.state().cells[cell]
        .tiles
        .iter()
        .map(|c| c.tile.unwrap_or_default())
        .collect()
}

/// The path from `from` to `to` in 16 ms steps from `t0`.
fn path(t0: u64, from: (f64, f64), to: (f64, f64)) -> Events {
    (1..=10)
        .map(|i| {
            let f = i as f64 / 10.0;
            (
                t0 + i * 16_000,
                0,
                "motion",
                (from.0 + (to.0 - from.0) * f, from.1 + (to.1 - from.1) * f),
            )
        })
        .collect()
}

#[test]
fn a_cell_given_a_main_tile_keeps_it_while_the_rest_share_what_is_left() {
    let compositor = Compositor::start("1520x952");
    let _a = compositor.window("test.a");
    let _b = compositor.window("test.b");
    let _c = compositor.window("test.c");
    compositor.wait_still();
    assert_eq!(compositor.state().cells[4].mode, "bsp");

    compositor.action(Action::CycleTileMode);
    compositor.wait_still();
    assert_eq!(compositor.state().cells[4].mode, "main");
    assert_eq!(
        apps(&compositor, 4),
        ["test.c", "test.a", "test.b"],
        "the focused window is the main tile"
    );
    assert_eq!(compositor.focused_app().as_deref(), Some("test.c"));
    assert_eq!(
        tiles(&compositor, 4),
        [
            [0, 0, 1013, 920],
            [1013, 0, 507, 460],
            [1013, 460, 507, 460]
        ]
    );

    let _d = compositor.window("test.d");
    compositor.wait_still();
    assert_eq!(
        tiles(&compositor, 4),
        [
            [0, 0, 1013, 920],
            [1013, 0, 507, 307],
            [1013, 307, 507, 307],
            [1013, 614, 507, 306]
        ],
        "a new window goes after the rest and the main tile stays"
    );
    assert_eq!(compositor.focused_app().as_deref(), Some("test.d"));

    compositor.action(Action::CycleTileMode);
    compositor.wait_still();
    assert_eq!(compositor.state().cells[4].mode, "bsp");
    assert_eq!(
        apps(&compositor, 4),
        ["test.c", "test.a", "test.b", "test.d"]
    );
    assert_eq!(compositor.focused_app().as_deref(), Some("test.d"));
}

#[test]
fn the_line_beside_the_main_tile_is_pulled_and_the_rests_lines_only_lift() {
    let compositor = Compositor::start("1520x952");
    let a = compositor.window("test.a");
    let b = compositor.window("test.b");
    let _c = compositor.window("test.c");
    compositor.action(Action::CycleTileMode);
    compositor.wait_still();
    let before = tiles(&compositor, 4);

    // The line between a and b, at the work area's middle.
    let line = (0.8, (32.0 + 460.0) / 952.0);
    let mut events: Events = vec![(0, 0, "down", line)];
    events.extend(path(0, line, (0.8, 0.75)));
    events.push((200_000, 0, "up", (0.8, 0.75)));
    compositor.replay_events(&events);
    wait_for("the pull across the rest's line in the app", || {
        (a.touch.ups.load(Ordering::Relaxed) + b.touch.ups.load(Ordering::Relaxed) == 1)
            .then_some(())
    });
    compositor.wait_still();
    assert_eq!(tiles(&compositor, 4), before, "the rest keep equal shares");

    let main_line = (1013.0 / 1520.0, 0.3);
    let mut events: Events = vec![(0, 0, "down", main_line)];
    events.extend(path(0, main_line, (0.5, 0.3)));
    let t = events.last().unwrap().0;
    events.extend((1..=12).map(|i| (t + i * 16_000, 0, "motion", (0.5, 0.3))));
    events.push((t + 13 * 16_000, 0, "up", (0.5, 0.3)));
    compositor.replay_events(&events);
    compositor.wait_still();
    assert_eq!(
        tiles(&compositor, 4),
        [[0, 0, 760, 920], [760, 0, 760, 460], [760, 460, 760, 460]],
        "the main tile's line follows the finger to the nearest sixth"
    );

    let above = (0.8, (32.0 + 452.0) / 952.0);
    compositor.replay_events(&[(0, 0, "down", above)]);
    compositor.wait_held();
    let mut events = path(700_000, above, (0.03, 0.5));
    let t = events.last().unwrap().0;
    events.push((t + 8_000, 0, "up", (0.03, 0.5)));
    compositor.replay_events(&events);
    compositor.wait_still();
    assert_eq!(
        apps(&compositor, 4),
        ["test.a", "test.c", "test.b"],
        "held by the rest's line and dropped on the main tile's outer side, a is the main tile"
    );
    assert_eq!(compositor.focused_app().as_deref(), Some("test.a"));
}

#[test]
fn cells_split_as_the_setting_says_until_they_are_given_their_own_way() {
    let compositor = Compositor::new("1520x952")
        .config("[tiles]\nmode = \"main\"\nmain_share = 0.5\n")
        .start();
    let _a = compositor.window("test.a");
    let _b = compositor.window("test.b");
    compositor.wait_still();
    assert_eq!(compositor.state().cells[4].mode, "main");
    assert_eq!(
        tiles(&compositor, 4),
        [[0, 0, 760, 920], [760, 0, 760, 920]]
    );

    compositor.configure("[tiles]\nmode = \"main\"\nmain_side = \"last\"\nmain_new = \"main\"\n");
    wait_for("the main tile on the other side", || {
        (tiles(&compositor, 4)[0] == [760, 0, 760, 920]).then_some(())
    });
    let _c = compositor.window("test.c");
    compositor.wait_still();
    assert_eq!(
        apps(&compositor, 4),
        ["test.c", "test.a", "test.b"],
        "a new window takes the main tile"
    );

    compositor.action(Action::CycleTileMode);
    compositor.configure("");
    wait_for("the other cells split in halves again", || {
        (compositor.state().cells[0].mode == "bsp").then_some(())
    });
    assert_eq!(
        compositor.state().cells[4].mode,
        "bsp",
        "the cell changed by hand keeps its own way"
    );
    compositor.configure("[tiles]\nmode = \"main\"\n");
    wait_for("the other cells with a main tile", || {
        (compositor.state().cells[0].mode == "main").then_some(())
    });
    assert_eq!(compositor.state().cells[4].mode, "bsp");
}
