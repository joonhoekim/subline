mod common;

use std::sync::atomic::Ordering;

use common::{
    Compositor,
    client::TestWindow,
    shell::{Anchor, KeyboardInteractivity, Layer, LayerSpec, TestLayer},
    wait_for,
};

fn pixel(compositor: &Compositor, x: u32, y: u32) -> [u8; 4] {
    let path = compositor.dir().join("shot.png");
    compositor.send(subline_ipc::Request::Screenshot { path: path.clone(), output: None, shown: false });
    let decoder = png::Decoder::new(std::io::BufReader::new(std::fs::File::open(&path).unwrap()));
    let mut reader = decoder.read_info().unwrap();
    let mut buf = vec![0; reader.output_buffer_size().unwrap()];
    let info = reader.next_frame(&mut buf).unwrap();
    let i = ((y * info.width + x) * 4) as usize;
    [buf[i], buf[i + 1], buf[i + 2], buf[i + 3]]
}

#[test]
fn a_dialog_sits_over_its_parent_not_beside_it() {
    let compositor = Compositor::start_rotated("800x1280", 0);
    let w = TestWindow::open_with_dialog(&compositor.wayland, "test.parent", 0xff303030);
    wait_for("drawn", || (w.drawn_width.load(Ordering::Relaxed) > 0).then_some(()));
    compositor.wait_still();
    let columns = || compositor.state().workspaces.iter().map(|ws| ws.columns.len()).sum::<usize>();
    wait_for("the dialog off the ribbon", || (columns() == 1).then_some(()));
    // The white 300x200 dialog's middle and left are over the parent's middle.
    wait_for("the dialog drawn over the middle", || [(400, 640), (260, 640)].iter().all(|&(x, y)| pixel(&compositor, x, y) == [255, 255, 255, 255]).then_some(()));
    assert_ne!(pixel(&compositor, 400, 300), [255, 255, 255, 255], "the parent around it");
}

#[test]
fn a_dialog_bigger_than_the_screen_is_told_to_fit() {
    let compositor = Compositor::start_rotated("800x1280", 0);
    let w = TestWindow::open_with_dialog_of(&compositor.wayland, "test.parent", 0xff303030, (1000, 1600));
    wait_for("drawn", || (w.drawn_width.load(Ordering::Relaxed) > 0).then_some(()));
    compositor.wait_still();
    // Told to fit, the dialog's red edge is on the screen's sides and bottom.
    let red = [255, 0, 0, 255];
    wait_for("the dialog within the screen", || [(0, 640), (799, 640), (100, 1279)].iter().all(|&(x, y)| pixel(&compositor, x, y) == red).then_some(()));
}

const SLOW: &str = "version = 1\n[gesture]\nspring_omega = 8\n";

fn column(compositor: &Compositor, app: &str) -> Option<(u64, [i32; 4])> {
    let state = compositor.state();
    let c = state.workspaces.iter().flat_map(|w| &w.columns).find(|c| c.window.app_id.as_deref() == Some(app))?;
    Some((c.window.id, c.tile?))
}

/// The white dialog's run across row `y`, if any of it shows there.
fn white_run(shot: &common::Shot, y: usize) -> Option<(usize, usize)> {
    let white: Vec<usize> = (0..shot.width).filter(|&x| shot.pixel((x, y)) == [255, 255, 255]).collect();
    Some((*white.first()?, *white.last()?))
}

#[test]
fn a_dialog_fades_in_over_its_parent_and_fades_away() {
    let compositor = Compositor::start_configured("1520x952", 0, SLOW);
    let w = TestWindow::open_with_dialog(&compositor.wayland, "test.parent", 0xff303030);
    let (parent, _) = wait_for("the parent", || column(&compositor, "test.parent"));
    let coming = wait_for("the dialog fading in", || compositor.state().displays[0].appearing.iter().find(|a| a.id != parent && a.shown > 0).cloned());
    assert!(coming.shown < 1000, "it comes in, not at once: {coming:?}");

    compositor.wait_still();
    let (_, [x, y, width, height]) = column(&compositor, "test.parent").unwrap();
    let middle = ((x + width / 2) as usize, (y + height / 2) as usize);
    wait_for("the dialog over the middle of its parent", || (compositor.screenshot().pixel(middle) == [255, 255, 255]).then_some(()));

    w.ask_now(common::client::Ask::CloseSecond);
    let closing = wait_for("the dialog's ghost", || Some(compositor.state().displays[0].closing.clone()).filter(|c| !c.is_empty()));
    assert!(closing.iter().all(|&c| c > 0 && c <= 1000), "{closing:?}");
    compositor.wait_still();
    assert!(compositor.state().displays[0].closing.is_empty(), "the ghost is gone");
    assert_ne!(compositor.screenshot().pixel(middle), [255, 255, 255], "the parent where the dialog was");
}

#[test]
fn a_dialog_goes_where_its_springing_parent_is_drawn() {
    let compositor = Compositor::start_configured("1520x952", 0, SLOW);
    // The cell ends 600 px short of the screen's right edge, so a parent sliding right of its
    // place still shows its right edge.
    let spec = LayerSpec { layer: Layer::Bottom, anchor: Anchor::RIGHT | Anchor::TOP | Anchor::BOTTOM, size: (600, 0), exclusive: 600, keyboard: KeyboardInteractivity::None, color: 0xff20a040, popup: false };
    let _bar = TestLayer::open(&compositor.wayland, spec);
    let a = TestWindow::open(&compositor.wayland, "test.a", 0xffff0000);
    wait_for("a drawn", || (a.drawn_width.load(Ordering::Relaxed) > 0).then_some(()));
    let p = TestWindow::open_with_dialog(&compositor.wayland, "test.parent", 0xff303030);
    wait_for("the parent drawn", || (p.drawn_width.load(Ordering::Relaxed) > 0).then_some(()));
    compositor.wait_still();
    let (a_id, a_tile) = column(&compositor, "test.a").unwrap();
    let (parent, before) = column(&compositor, "test.parent").unwrap();
    assert!(before[0] > a_tile[0], "the parent on the right");
    assert!(before[0] + before[2] <= 920, "the cell left of the bar");

    compositor.send(subline_ipc::Request::CloseWindow(a_id));
    wait_for("a to close", || a.closed.load(Ordering::Relaxed).then_some(()));
    drop(a);
    let [x, y, width, height] = wait_for("the parent's new place", || column(&compositor, "test.parent").filter(|(_, t)| t[0] < before[0]).map(|(_, t)| t));
    let row = (y + height / 2) as usize;
    // Its right edge, past the closed window's ghost, at its new width once it has drawn it.
    p.caught_up();
    // One slow to draw its new size (a loaded machine) turns to it, drawn otherwise till then.
    wait_for("the parent not late", || compositor.state().displays[0].late.iter().all(|l| l.id != parent).then_some(()));
    let shot = compositor.screenshot();
    let springing = compositor.state().displays[0].settling.iter().any(|s| s.id == parent);
    let right = (0..shot.width).rev().find(|&x| shot.pixel((x, row)) == [0x30, 0x30, 0x30]).expect("the parent") as i32 + 1;
    let (left_white, right_white) = white_run(&shot, row).expect("the dialog in its parent's middle row");
    let drawn = right - width / 2;
    // Give or take the focus line over its edge.
    assert!((right_white as i32 + 1 - 150 - drawn).abs() <= 5, "over the middle of its parent as drawn ({drawn}): {left_white}..{right_white}");
    if springing {
        assert!(drawn > x + width / 2, "the parent drawn right of its new place, the dialog with it: {drawn} vs {}", x + width / 2);
    }

    compositor.wait_still();
    let (left, right) = white_run(&compositor.screenshot(), row).unwrap();
    assert!(((left + right) as i32 / 2 - (x + width / 2)).abs() <= 2, "at rest over the middle of its parent");
}
