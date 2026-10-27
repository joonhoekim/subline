mod common;

use std::sync::atomic::Ordering;

use common::{Compositor, client::{Pip, TestWindow}, wait_for};
use subline_ipc::{Action, View};

const BIG: (u32, [u8; 3]) = (0xff0000ff, [0, 0, 255]);
const SMALL: u32 = 0xff00ff00;

fn tile(c: &Compositor, app: &str) -> [i32; 4] {
    c.state().workspaces.iter().flat_map(|w| &w.columns).find(|col| col.window.app_id.as_deref() == Some(app)).and_then(|col| col.tile).unwrap()
}

/// A small window, then beside it on the right one that draws no smaller than `min`, at rest.
fn beside(c: &Compositor, min: (i32, i32)) -> (TestWindow, TestWindow) {
    let small = TestWindow::open(&c.wayland, "test.small", SMALL);
    wait_for("small", || (c.focused_app()? == "test.small").then_some(()));
    let big = TestWindow::open_pip(&c.wayland, "test.big", BIG.0, Pip { min: Some(min), ..Default::default() });
    wait_for("big", || (c.focused_app()? == "test.big").then_some(()));
    c.wait_still();
    small.caught_up();
    big.caught_up();
    (small, big)
}

#[test]
fn a_tile_grows_to_its_windows_minimum_size() {
    let c = Compositor::start_rotated("1520x952", 0);
    let (small, big) = beside(&c, (1000, 300));
    assert_eq!(tile(&c, "test.big")[2], 1000, "taken from the split");
    assert_eq!(tile(&c, "test.small")[2], 520);
    wait_for("asked", || (big.configured().0 == 1000 && small.configured().0 == 520).then_some(()));
}

#[test]
fn the_users_floor_takes_from_an_outer_split_when_the_nearest_cannot_give() {
    let c = Compositor::start_configured("1520x952", 0, "version = 1\n[tiles]\nmin_width = 500\n");
    let windows: Vec<TestWindow> = ["test.a", "test.b", "test.c", "test.d"]
        .into_iter()
        .map(|app| {
            let w = TestWindow::open(&c.wayland, app, SMALL);
            wait_for(app, || (c.focused_app()? == app).then_some(()));
            w
        })
        .collect();
    c.wait_still();
    // a | (b | c over d): the new tiles halve theirs short of 500; a's split gives them more.
    let widths: Vec<i32> = ["test.a", "test.b", "test.c", "test.d"].iter().map(|app| tile(&c, app)[2]).collect();
    assert!(widths.iter().all(|&w| w >= 500), "{widths:?}");
    assert!(widths[0] < 760, "{widths:?}");
    drop(windows);
}

#[test]
fn a_window_too_big_for_its_cell_is_cut_to_its_tile() {
    let c = Compositor::start_configured("1520x952", 0, "version = 1\n[tiles]\noverflow = false\n");
    let (_small, big) = beside(&c, (1400, 300));
    let t = tile(&c, "test.big");
    assert_eq!(t[2], 1267, "as far as a split goes, a sixth left");
    wait_for("asked its minimum", || (big.configured().0 == 1400).then_some(()));

    c.action(Action::Overview);
    c.wait_still();
    assert_eq!(c.state().view, View::Overview);
    // The cell as the overview shows it at half size: from the small window's left edge.
    let shot = c.screenshot();
    let ys: Vec<usize> = (0..shot.height).filter(|&y| (0..shot.width).any(|x| shot.pixel((x, y)) == BIG.1)).collect();
    let y = ys[ys.len() / 2];
    let left = (0..shot.width).find(|&x| shot.pixel((x, y)) == [0, 255, 0]).unwrap();
    let right = left + 760;
    let gap = 952 * 4 / 100;
    assert_eq!(shot.pixel((right - 10, y)), BIG.1);
    assert_ne!(shot.pixel((right + gap / 2, y)), BIG.1, "nothing in the gap beside the cell");
    // Where the window used to reach over the next cell (to 253 + 1400 of the cell at half
    // size), a press is that cell's.
    let cell = c.state().active_workspace;
    c.tap(c.at_px(((right + gap + 20) as f64, y as f64)));
    wait_for("the next cell", || (c.state().active_workspace == cell + 1).then_some(()));
    assert_eq!(big.touch.downs.load(Ordering::Relaxed), 0);
}

#[test]
fn a_window_its_cell_cannot_fit_goes_to_the_next_empty_cell_and_the_view_follows() {
    let c = Compositor::start_rotated("1520x952", 0);
    let cell = c.state().active_workspace;
    let small = TestWindow::open(&c.wayland, "test.small", SMALL);
    wait_for("small", || (c.focused_app()? == "test.small").then_some(()));
    let big = TestWindow::open_pip(&c.wayland, "test.big", BIG.0, Pip { min: Some((1400, 300)), ..Default::default() });
    wait_for("big", || (c.focused_app()? == "test.big").then_some(()));
    c.wait_still();
    let s = c.state();
    assert_eq!(s.active_workspace, cell + 1, "followed");
    assert_eq!(s.workspaces[cell + 1].columns.len(), 1);
    assert_eq!(tile(&c, "test.small")[2], 1520, "left whole");
    wait_for("asked the whole cell", || (big.configured().0 == 1520).then_some(()));
    drop(small);
}

#[test]
fn a_window_that_tells_its_minimum_size_with_its_first_buffer_goes_on_too() {
    let c = Compositor::start_rotated("1520x952", 0);
    let cell = c.state().active_workspace;
    let _small = TestWindow::open(&c.wayland, "test.small", SMALL);
    wait_for("small", || (c.focused_app()? == "test.small").then_some(()));
    let big = TestWindow::open_pip(&c.wayland, "test.big", BIG.0, Pip { min: Some((1400, 300)), late_min: true, ..Default::default() });
    wait_for("big", || (c.focused_app()? == "test.big").then_some(()));
    wait_for("the next cell", || (c.state().active_workspace == cell + 1).then_some(()));
    c.wait_still();
    assert_eq!(tile(&c, "test.small")[2], 1520);
    wait_for("asked the whole cell", || (big.configured().0 == 1520).then_some(()));
}

#[test]
fn with_no_empty_cell_the_window_goes_to_a_new_grid() {
    let c = Compositor::start_configured("1520x952", 0, "version = 1\n[workspaces]\ncount = 1\ncolumns = 1\n");
    let _small = TestWindow::open(&c.wayland, "test.small", SMALL);
    wait_for("small", || (c.focused_app()? == "test.small").then_some(()));
    let _big = TestWindow::open_pip(&c.wayland, "test.big", BIG.0, Pip { min: Some((1400, 300)), ..Default::default() });
    wait_for("big", || (c.focused_app()? == "test.big").then_some(()));
    c.wait_still();
    assert_eq!(c.state().grid_index, 1, "the next number, shown");
    assert_eq!(tile(&c, "test.big")[2], 1520);
}

