//! `subline msg shot`: pictures of a display, every display, a window and a region, as the
//! screen is drawn.

mod common;

use std::sync::atomic::Ordering;

use subline_ipc::{Action, CaptureKind, CaptureState, CaptureTarget, Request, ShotTarget};

use common::{Compositor, Shot, client::TestWindow, wait_for};

fn open(compositor: &Compositor, app: &str, color: u32) -> TestWindow {
    let w = TestWindow::open(&compositor.wayland, app, color);
    wait_for(app, || (compositor.focused_app()? == app).then_some(()));
    wait_for("first buffer", || (w.drawn_width.load(Ordering::Relaxed) > 0).then_some(()));
    compositor.wait_still();
    w
}

fn same_part(part: &Shot, whole: &Shot, (x0, y0): (usize, usize)) -> bool {
    (0..part.height).all(|y| (0..part.width).all(|x| part.pixel((x, y)) == whole.pixel((x0 + x, y0 + y))))
}

#[test]
fn a_display_and_a_region_of_it_are_what_the_screenshot_sees() {
    let compositor = Compositor::start_rotated("1280x800", 0);
    let _w = open(&compositor, "test.shot", 0xff3366cc);
    let whole = compositor.screenshot();

    let display = compositor.shot(ShotTarget::Display(None)).unwrap();
    assert!(display.same(&whole), "the display at hand is the screenshot");
    let named = compositor.shot(ShotTarget::Display(Some("headless".into()))).unwrap();
    assert!(named.same(&whole));

    let part = compositor.shot(ShotTarget::Region { output: "headless".into(), rect: [100, 200, 64, 48] }).unwrap();
    assert_eq!((part.width, part.height), (64, 48));
    assert!(same_part(&part, &whole, (100, 200)));

    let clipped = compositor.shot(ShotTarget::Region { output: "headless".into(), rect: [1200, 760, 200, 200] }).unwrap();
    assert_eq!((clipped.width, clipped.height), (80, 40), "kept on the display");
    assert!(compositor.shot(ShotTarget::Region { output: "headless".into(), rect: [2000, 0, 10, 10] }).is_err(), "off the display");
    assert!(compositor.shot(ShotTarget::Region { output: "headless".into(), rect: [0, 0, 0, 10] }).is_err(), "empty");
    assert!(compositor.shot(ShotTarget::Display(Some("nowhere".into()))).is_err());
}

#[test]
fn a_region_of_a_turned_display_is_upright() {
    let compositor = Compositor::start_rotated("1280x800", 0);
    let _w = open(&compositor, "test.shot", 0xff3366cc);
    compositor.send(Request::Sensor("left-up".into()));
    wait_for("turned", || (compositor.outputs().outputs[0].transform == "90").then_some(()));
    std::thread::sleep(std::time::Duration::from_millis(100));
    compositor.wait_still();
    let whole = compositor.screenshot();
    assert_eq!((whole.width, whole.height), (800, 1280));
    let part = compositor.shot(ShotTarget::Region { output: "headless".into(), rect: [10, 600, 300, 50] }).unwrap();
    assert_eq!((part.width, part.height), (300, 50));
    assert!(same_part(&part, &whole, (10, 600)));
}

#[test]
fn a_window_alone() {
    let compositor = Compositor::start_rotated("1280x800", 0);
    let a = open(&compositor, "test.left", 0xff3366cc);
    let _b = open(&compositor, "test.right", 0xffcc6633);
    let id = compositor.state().focused_window.unwrap();

    let right = compositor.shot(ShotTarget::Window(None)).unwrap();
    let (w, h, _) = *_b.drawn.lock().unwrap();
    assert_eq!((right.width as u32, right.height as u32), (w, h), "the window's own size");
    assert!((0..right.height).step_by(7).all(|y| (0..right.width).step_by(7).all(|x| right.pixel((x, y)) == [0xcc, 0x66, 0x33])), "nothing but the window");
    assert!(compositor.shot(ShotTarget::Window(Some(id))).unwrap().same(&right));

    let other = compositor.state().grids.iter().flat_map(|g| g.windows.clone()).find(|&w| w != id).unwrap();
    let left = compositor.shot(ShotTarget::Window(Some(other))).unwrap();
    assert_eq!(left.pixel((left.width / 2, left.height / 2)), [0x33, 0x66, 0xcc]);
    drop(a);
    assert!(compositor.shot(ShotTarget::Window(Some(999_999))).is_err());
}

#[test]
fn every_display_at_the_largest_scale() {
    let compositor = Compositor::start_rotated("1280x800,800x600@2", 0);
    let _w = open(&compositor, "test.shot", 0xff3366cc);
    let outputs = compositor.outputs().outputs;
    let [a, b] = [&outputs[0], &outputs[1]];
    assert_eq!(b.scale, 2.0);
    let left = a.logical[0].min(b.logical[0]);
    let top = a.logical[1].min(b.logical[1]);
    let right = (a.logical[0] + a.logical[2]).max(b.logical[0] + b.logical[2]);
    let bottom = (a.logical[1] + a.logical[3]).max(b.logical[1] + b.logical[3]);

    let all = compositor.shot(ShotTarget::All).unwrap();
    assert_eq!((all.width as i32, all.height as i32), ((right - left) * 2, (bottom - top) * 2), "the layout's bounds at scale 2");

    let first = compositor.screenshot_of(Some(&a.name));
    let at = |o: &subline_ipc::OutputInfo, (x, y): (i32, i32)| (((o.logical[0] - left + x) * 2) as usize, ((o.logical[1] - top + y) * 2) as usize);
    assert_eq!(all.pixel(at(a, (640, 400))), first.pixel((640, 400)), "the window in the middle of the first display");
    let second = compositor.screenshot_of(Some(&b.name));
    assert_eq!(all.pixel(at(b, (5, 150))), second.pixel((10, 300)), "the second display at its own scale");
    if b.logical[3] < a.logical[3] {
        assert_eq!(all.alpha(at(b, (5, b.logical[3] + 10))), 0, "no display there");
    }

    compositor.send(Request::OutputRemove { name: b.name.clone() });
    let one = compositor.shot(ShotTarget::All).unwrap();
    assert!(one.same(&compositor.screenshot()), "one display: that display");
}

#[test]
fn the_window_key_saves_the_focused_window() {
    let home = std::env::temp_dir().join(format!("subline-shot-home-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&home);
    std::fs::create_dir_all(&home).unwrap();
    let compositor = Compositor::start_with("1280x800", 0, &[], &[("HOME", &home)]);
    let w = open(&compositor, "test.shot", 0xff3366cc);
    compositor.action(Action::ScreenshotWindow);
    let dir = home.join("Pictures/Screenshots");
    let path = wait_for("the picture", || std::fs::read_dir(&dir).ok()?.flatten().map(|e| e.path()).find(|p| p.extension().is_some_and(|e| e == "png")));
    let file = std::fs::File::open(&path).unwrap();
    let reader = png::Decoder::new(std::io::BufReader::new(file)).read_info().unwrap();
    let (width, height, _) = *w.drawn.lock().unwrap();
    assert_eq!((reader.info().width, reader.info().height), (width, height), "the window, not the display");
    let _ = std::fs::remove_dir_all(&home);
}

fn key(c: &Compositor, code: u32) {
    c.send(Request::Key { code, pressed: true });
    c.send(Request::Key { code, pressed: false });
}

const ENTER: u32 = 28;
const P: u32 = 25;
const V: u32 = 47;

fn sheet_up(c: &Compositor) -> CaptureState {
    wait_for("the capture sheet up", || c.state().capture.filter(|s| s.shown == 1000 && !c.state().animating))
}

fn saved(home: &std::path::Path) -> Shot {
    let dir = home.join("Pictures/Screenshots");
    let path = wait_for("the picture", || std::fs::read_dir(&dir).ok()?.flatten().map(|e| e.path()).find(|p| p.extension().is_some_and(|e| e == "png")));
    let shot = Shot::read(&path);
    std::fs::remove_file(&path).unwrap();
    shot
}

fn home(name: &str) -> std::path::PathBuf {
    let home = std::env::temp_dir().join(format!("subline-shot-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&home);
    std::fs::create_dir_all(&home).unwrap();
    home
}

#[test]
fn the_capture_sheet_offers_what_each_kind_can_take() {
    let home = home("sheet");
    let c = Compositor::start_with("952x1520,1280x720", 0, &[], &[("HOME", &home)]);
    let w = open(&c, "test.shot", 0xff3366cc);
    let id = c.state().focused_window.unwrap();
    c.action(Action::Capture);
    let sheet = sheet_up(&c);
    assert_eq!(sheet.kind, CaptureKind::Photo);
    let targets: Vec<CaptureTarget> = sheet.cards.iter().map(|c| c.target.clone()).collect();
    assert_eq!(
        targets,
        [CaptureTarget::Display("headless".into()), CaptureTarget::All, CaptureTarget::Display("headless-2".into()), CaptureTarget::Window(id)],
        "the display at hand first"
    );
    assert!(c.state().chooser.is_none(), "not the screen share picker");

    key(&c, V);
    let video = wait_for("video", || c.state().capture.filter(|s| s.kind == CaptureKind::Video));
    let targets: Vec<CaptureTarget> = video.cards.iter().map(|c| c.target.clone()).collect();
    assert_eq!(targets, [CaptureTarget::Display("headless".into()), CaptureTarget::Display("headless-2".into())], "no window, not every display");
    let [x, y, w_, h] = video.kinds[0];
    c.tap(c.at_px(((x + w_ / 2) as f64, (y + h / 2) as f64)));
    wait_for("a photo again", || c.state().capture.filter(|s| s.kind == CaptureKind::Photo && s.cards.len() == 4));

    // The window's card: the window alone.
    let [x, y, w_, h] = sheet.cards[3].rect;
    c.tap(c.at_px(((x + w_ / 2) as f64, (y + h / 2) as f64)));
    let window = saved(&home);
    let (width, height, _) = *w.drawn.lock().unwrap();
    assert_eq!((window.width as u32, window.height as u32), (width, height));
    wait_for("the sheet gone", || c.state().capture.is_none().then_some(()));

    // Enter takes the display at hand, without the sheet in it.
    c.action(Action::Capture);
    let sheet = sheet_up(&c);
    key(&c, ENTER);
    let display = saved(&home);
    assert_eq!((display.width, display.height), (952, 1520));
    c.wait_still();
    let now = c.screenshot();
    let [x, y, w_, h] = sheet.cards[0].rect;
    let (x, y) = (x as usize, y as usize);
    assert!((y..y + h as usize).step_by(5).all(|y| (x..x + w_ as usize).step_by(5).all(|x| display.pixel((x, y)) == now.pixel((x, y)))), "where the sheet was, the screen");

    // Every display.
    c.action(Action::Capture);
    let sheet = sheet_up(&c);
    key(&c, P);
    let [x, y, w_, h] = sheet.cards[1].rect;
    c.tap(c.at_px(((x + w_ / 2) as f64, (y + h / 2) as f64)));
    let all = saved(&home);
    assert_eq!((all.width, all.height), (952 + 1280, 1520));
    let _ = std::fs::remove_dir_all(&home);
}

#[test]
fn the_control_centers_button_opens_the_sheet() {
    let home = home("cc");
    let c = Compositor::start_with("952x1520", 0, &[], &[("HOME", &home)]);
    c.action(Action::ControlCenter);
    c.wait_still();
    c.cc_tap("button:screenshot");
    wait_for("the panel goes in", || (!c.state().control_center).then_some(()));
    let sheet = sheet_up(&c);
    assert_eq!(sheet.cards[0].target, CaptureTarget::Display("headless".into()));
    assert!(!sheet.cards.iter().any(|c| c.target == CaptureTarget::All), "one display");
    key(&c, ENTER);
    let shot = saved(&home);
    assert_eq!((shot.width, shot.height), (952, 1520));
    let _ = std::fs::remove_dir_all(&home);
}

#[test]
fn the_sheet_waits_its_turn_and_goes_away() {
    let c = Compositor::start_rotated("952x1520", 0);
    c.action(Action::Capture);
    sheet_up(&c);
    c.action(Action::Capture);
    assert!(c.state().capture.is_some(), "one sheet at a time");
    key(&c, 1);
    wait_for("put away", || c.state().capture.is_none().then_some(()));
    assert!(!c.state().animating || c.state().capture.is_none());
}
