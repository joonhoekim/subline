mod common;

use std::sync::atomic::Ordering;

use common::{Compositor, client::TestWindow, wait_for};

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
