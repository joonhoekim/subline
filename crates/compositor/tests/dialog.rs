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
    compositor.send(subline_ipc::Request::Screenshot {
        path: path.clone(),
        output: None,
        rendition: subline_ipc::Rendition::Clean { cursor: true },
    });
    let decoder = png::Decoder::new(std::io::BufReader::new(std::fs::File::open(&path).unwrap()));
    let mut reader = decoder.read_info().unwrap();
    let mut buf = vec![0; reader.output_buffer_size().unwrap()];
    let info = reader.next_frame(&mut buf).unwrap();
    let i = ((y * info.width + x) * 4) as usize;
    [buf[i], buf[i + 1], buf[i + 2], buf[i + 3]]
}

#[test]
fn a_dialog_sits_over_its_parent_not_beside_it() {
    let compositor = Compositor::start("800x1280");
    let w = TestWindow::open_with_dialog(&compositor.wayland, "test.parent", 0xff303030);
    wait_for("drawn", || {
        (w.drawn_width.load(Ordering::Relaxed) > 0).then_some(())
    });
    compositor.wait_still();
    let tiles = || {
        compositor
            .state()
            .cells
            .iter()
            .map(|ws| ws.tiles.len())
            .sum::<usize>()
    };
    wait_for("the dialog off the cell view", || {
        (tiles() == 1).then_some(())
    });
    // The white 300x200 dialog's middle and left are over the parent's middle.
    wait_for("the dialog drawn over the middle", || {
        [(400, 640), (260, 640)]
            .iter()
            .all(|&(x, y)| pixel(&compositor, x, y) == [255, 255, 255, 255])
            .then_some(())
    });
    assert_ne!(
        pixel(&compositor, 400, 300),
        [255, 255, 255, 255],
        "the parent around it"
    );
}

#[test]
fn a_dialog_bigger_than_the_screen_is_told_to_fit() {
    let compositor = Compositor::start("800x1280");
    let w = TestWindow::open_spec(
        &compositor.wayland,
        "test.parent",
        0xff303030,
        common::client::Spec {
            dialog: Some((1000, 1600)),
            ..Default::default()
        },
    );
    wait_for("drawn", || {
        (w.drawn_width.load(Ordering::Relaxed) > 0).then_some(())
    });
    compositor.wait_still();
    // Told to fit, the dialog's red edge is on the screen's sides and bottom.
    let red = [255, 0, 0, 255];
    wait_for("the dialog within the screen", || {
        [(0, 640), (799, 640), (100, 1279)]
            .iter()
            .all(|&(x, y)| pixel(&compositor, x, y) == red)
            .then_some(())
    });
}

const SLOW: &str = "version = 1\n[gesture]\nspring_omega = 8\n";

fn tile_of(compositor: &Compositor, app: &str) -> Option<(u64, [i32; 4])> {
    let state = compositor.state();
    let c = common::tile_of(&state, app)?;
    Some((c.window.id, c.tile?))
}

/// The white dialog's run across row `y`, if any of it shows there.
fn white_run(shot: &common::Shot, y: usize) -> Option<(usize, usize)> {
    let white: Vec<usize> = (0..shot.width)
        .filter(|&x| shot.pixel((x, y)) == [255, 255, 255])
        .collect();
    Some((*white.first()?, *white.last()?))
}

#[test]
fn a_dialog_fades_in_over_its_parent_and_fades_away() {
    let compositor = Compositor::new("1520x952").config(SLOW).start();
    let w = TestWindow::open_with_dialog(&compositor.wayland, "test.parent", 0xff303030);
    let (parent, _) = wait_for("the parent", || tile_of(&compositor, "test.parent"));
    let coming = wait_for("the dialog fading in", || {
        compositor.state().displays[0]
            .appearing
            .iter()
            .find(|a| a.id != parent && a.shown > 0)
            .cloned()
    });
    assert!(coming.shown < 1000, "it comes in, not at once: {coming:?}");

    compositor.wait_still();
    let (_, [x, y, width, height]) = tile_of(&compositor, "test.parent").unwrap();
    let middle = ((x + width / 2) as usize, (y + height / 2) as usize);
    wait_for("the dialog over the middle of its parent", || {
        (compositor.screenshot().pixel(middle) == [255, 255, 255]).then_some(())
    });

    w.ask_now(common::client::Ask::CloseSecond);
    let closing = wait_for("the dialog's ghost", || {
        Some(compositor.state().displays[0].closing.clone()).filter(|c| !c.is_empty())
    });
    assert!(closing.iter().all(|&c| c > 0 && c <= 1000), "{closing:?}");
    compositor.wait_still();
    assert!(
        compositor.state().displays[0].closing.is_empty(),
        "the ghost is gone"
    );
    assert_ne!(
        compositor.screenshot().pixel(middle),
        [255, 255, 255],
        "the parent where the dialog was"
    );
}

#[test]
fn a_dialog_stays_in_the_displays_middle_whatever_its_parents_tile() {
    let compositor = Compositor::new("1520x952").config(SLOW).start();
    // The room left of a 600 px bar: x 0..920, y 32..952 below the top bar.
    let spec = LayerSpec {
        layer: Layer::Bottom,
        anchor: Anchor::RIGHT | Anchor::TOP | Anchor::BOTTOM,
        size: (600, 0),
        exclusive: 600,
        keyboard: KeyboardInteractivity::None,
        color: 0xff20a040,
        popup: false,
    };
    let _bar = TestLayer::open(&compositor.wayland, spec);
    let a = TestWindow::open(&compositor.wayland, "test.a", 0xffff0000);
    wait_for("a drawn", || {
        (a.drawn_width.load(Ordering::Relaxed) > 0).then_some(())
    });
    let b = TestWindow::open(&compositor.wayland, "test.b", 0xff0000ff);
    wait_for("b drawn", || {
        (b.drawn_width.load(Ordering::Relaxed) > 0).then_some(())
    });
    let p = TestWindow::open_with_dialog(&compositor.wayland, "test.parent", 0xff303030);
    wait_for("the parent drawn", || {
        (p.drawn_width.load(Ordering::Relaxed) > 0).then_some(())
    });
    compositor.wait_still();
    let (a_id, _) = tile_of(&compositor, "test.a").unwrap();
    let (_, tile) = tile_of(&compositor, "test.parent").unwrap();
    assert!(
        tile[2] < 300 || tile[0] + tile[2] / 2 != 460,
        "the parent's middle is not the room's: {tile:?}"
    );

    // The 300x200 dialog: x 310..610, y 392..592, its focus line 2 px in.
    let middle = |shot: &common::Shot| white_run(shot, 492);
    wait_for("the dialog in the room's middle", || {
        (middle(&compositor.screenshot()) == Some((312, 607))).then_some(())
    });
    assert_eq!(
        white_run(&compositor.screenshot(), 391),
        None,
        "nothing of it above"
    );

    compositor.send(subline_ipc::Request::CloseWindow(a_id));
    wait_for("a to close", || {
        a.closed.load(Ordering::Relaxed).then_some(())
    });
    drop(a);
    assert_eq!(
        middle(&compositor.screenshot()),
        Some((312, 607)),
        "still while its parent springs"
    );
    compositor.wait_still();
    assert_eq!(
        middle(&compositor.screenshot()),
        Some((312, 607)),
        "and at rest"
    );
}

#[test]
fn a_dialog_goes_up_over_the_keyboard_when_it_comes() {
    let compositor = Compositor::start("952x1520");
    let w = TestWindow::open_with_dialog(&compositor.wayland, "test.parent", 0xff303030);
    wait_for("drawn", || {
        (w.drawn_width.load(Ordering::Relaxed) > 0).then_some(())
    });
    compositor.wait_still();
    // The white 300x200 dialog's rows down the display's middle, between the top bar and where
    // the keyboard's top is.
    let top = common::keys::TOP as usize;
    let rows = |compositor: &Compositor| {
        let shot = compositor.screenshot();
        let white: Vec<usize> = (40..top)
            .filter(|&y| shot.pixel((476, y)) == [255, 255, 255])
            .collect();
        Some((*white.first()?, *white.last()?)).filter(|(first, last)| last - first == 195)
    };
    let before = wait_for("the dialog in the display's middle", || rows(&compositor));
    assert!(((before.0 + before.1) / 2).abs_diff((32 + 1520) / 2) <= 1);

    compositor.action(subline_ipc::Action::ToggleKeyboard);
    wait_for("the keyboard", || compositor.state().osk.then_some(()));
    compositor.wait_still();
    let after = wait_for("the dialog whole above the keyboard", || {
        rows(&compositor).filter(|rows| *rows != before)
    });
    assert!(
        ((after.0 + after.1) / 2).abs_diff((32 + top) / 2) <= 10,
        "in the middle of the room the keyboard leaves, a margin over its top: {after:?}"
    );
}
