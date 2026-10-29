mod common;

use std::sync::atomic::Ordering;

use common::{Compositor, client::{Pip, TestWindow}, wait_for};
use subline_ipc::{Action, View};

const BIG: (u32, [u8; 3]) = (0xff0000ff, [0, 0, 255]);
const SMALL: u32 = 0xff00ff00;

fn tile(c: &Compositor, app: &str) -> [i32; 4] {
    c.state().workspaces.iter().flat_map(|w| &w.columns).find(|col| col.window.app_id.as_deref() == Some(app)).and_then(|col| col.tile).unwrap()
}

#[test]
fn a_window_too_big_for_its_tile_is_cut_to_it() {
    let c = Compositor::start_rotated("1520x952", 0);
    let small = TestWindow::open(&c.wayland, "test.small", SMALL);
    wait_for("small", || (c.focused_app()? == "test.small").then_some(()));
    let big = TestWindow::open_pip(&c.wayland, "test.big", BIG.0, Pip { min: Some((1400, 300)), ..Default::default() });
    wait_for("big", || (c.focused_app()? == "test.big").then_some(()));
    c.wait_still();
    small.caught_up();
    big.caught_up();
    assert_eq!(tile(&c, "test.big")[2], 760, "the split stays even");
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
    // Where the window would reach over the next cell, a press is that cell's.
    let cell = c.state().active_workspace;
    c.tap(c.at_px(((right + gap + 20) as f64, y as f64)));
    wait_for("the next cell", || (c.state().active_workspace == cell + 1).then_some(()));
    assert_eq!(big.touch.downs.load(Ordering::Relaxed), 0);
}
