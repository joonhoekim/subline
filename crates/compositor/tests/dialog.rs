mod common;

use std::sync::atomic::Ordering;

use common::{Compositor, client::TestWindow, wait_for};

/// The screenshot's pixel at (x, y), RGBA.
fn pixel(compositor: &Compositor, x: u32, y: u32) -> [u8; 4] {
    let path = compositor.dir().join("shot.png");
    compositor.send(subline_ipc::Request::Screenshot { path: path.clone() });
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
    let state = compositor.state();
    let columns: usize = state.workspaces.iter().map(|ws| ws.columns.len()).sum();
    assert_eq!(columns, 1, "the dialog is no column of its own");
    // The white 300x200 dialog over the dark parent, in the middle of the screen.
    wait_for("the dialog drawn over the middle", || (pixel(&compositor, 400, 660) == [255, 255, 255, 255]).then_some(()));
    assert_ne!(pixel(&compositor, 400, 300), [255, 255, 255, 255], "the parent around it");
}
