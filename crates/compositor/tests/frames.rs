mod common;

use std::{sync::atomic::Ordering, time::Duration};

use common::{Compositor, client::TestWindow, wait_for};
use subline_ipc::{OutputChange, Request};

fn open(compositor: &Compositor, app: &str) -> TestWindow {
    let w = TestWindow::open_framed(&compositor.wayland, app, 0xff808080);
    wait_for(app, || (compositor.focused_app()? == app).then_some(()));
    wait_for("frames", || (w.frames.load(Ordering::Relaxed) > 0).then_some(()));
    w
}

/// Frame callbacks each window hears over `span`.
fn heard<const N: usize>(windows: [&TestWindow; N], span: Duration) -> [u32; N] {
    let before = windows.map(|w| w.frames.load(Ordering::Relaxed));
    std::thread::sleep(span);
    let mut after = windows.map(|w| w.frames.load(Ordering::Relaxed));
    for (a, b) in after.iter_mut().zip(before) {
        *a -= b;
    }
    after
}

#[test]
fn each_display_paces_the_windows_on_it() {
    let compositor = Compositor::start_rotated("1520x952,1280x720", 0);
    let panel = open(&compositor, "test.panel");
    compositor.pointer_by(2000.0, 300.0);
    let monitor = open(&compositor, "test.monitor");
    let slow = OutputChange { name: "headless-2".into(), mode: Some("1280x720@30".into()), ..Default::default() };
    compositor.send(Request::OutputSet(vec![slow]));
    compositor.wait_still();

    // Each window commits nothing new as soon as it hears: it hears no faster than its display.
    let [p, m] = heard([&panel, &monitor], Duration::from_secs(2));
    assert!((80..=130).contains(&p), "the panel's window at 60 Hz heard {p} in 2 s");
    assert!((35..=70).contains(&m), "the monitor's window at 30 Hz heard {m} in 2 s");
}
