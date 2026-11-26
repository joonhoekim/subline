//! `subline msg shot`: pictures of a display, every display, a window and a region, as the
//! screen is drawn.

mod common;

use subline_ipc::{Action, CaptureKind, CaptureState, Request, ShotTarget};

use common::{Compositor, Shot, wait_for};

fn same_part(part: &Shot, whole: &Shot, (x0, y0): (usize, usize)) -> bool {
    (0..part.height)
        .all(|y| (0..part.width).all(|x| part.pixel((x, y)) == whole.pixel((x0 + x, y0 + y))))
}

#[test]
fn a_display_and_a_region_of_it_are_what_the_screenshot_sees() {
    let compositor = Compositor::start("1280x800");
    let _w = compositor.open_still("test.shot", 0xff3366cc);
    let whole = compositor.screenshot();

    let display = compositor.shot(ShotTarget::Display(None)).unwrap();
    assert!(
        display.same(&whole),
        "the display at hand is the screenshot"
    );
    let named = compositor
        .shot(ShotTarget::Display(Some("headless".into())))
        .unwrap();
    assert!(named.same(&whole));

    let part = compositor
        .shot(ShotTarget::Region {
            output: "headless".into(),
            rect: [100, 200, 64, 48],
        })
        .unwrap();
    assert_eq!((part.width, part.height), (64, 48));
    assert!(same_part(&part, &whole, (100, 200)));

    let clipped = compositor
        .shot(ShotTarget::Region {
            output: "headless".into(),
            rect: [1200, 760, 200, 200],
        })
        .unwrap();
    assert_eq!(
        (clipped.width, clipped.height),
        (80, 40),
        "kept on the display"
    );
    assert!(
        compositor
            .shot(ShotTarget::Region {
                output: "headless".into(),
                rect: [2000, 0, 10, 10]
            })
            .is_err(),
        "off the display"
    );
    assert!(
        compositor
            .shot(ShotTarget::Region {
                output: "headless".into(),
                rect: [0, 0, 0, 10]
            })
            .is_err(),
        "empty"
    );
    assert!(
        compositor
            .shot(ShotTarget::Display(Some("nowhere".into())))
            .is_err()
    );
}

#[test]
fn a_region_of_a_turned_display_is_upright() {
    let compositor = Compositor::start("1280x800");
    let _w = compositor.open_still("test.shot", 0xff3366cc);
    compositor.send(Request::Sensor("left-up".into()));
    wait_for("turned", || {
        (compositor.outputs().outputs[0].transform == "90").then_some(())
    });
    compositor.wait_still();
    let whole = compositor.screenshot();
    assert_eq!((whole.width, whole.height), (800, 1280));
    let part = compositor
        .shot(ShotTarget::Region {
            output: "headless".into(),
            rect: [10, 600, 300, 50],
        })
        .unwrap();
    assert_eq!((part.width, part.height), (300, 50));
    assert!(same_part(&part, &whole, (10, 600)));
}

#[test]
fn a_window_alone() {
    let compositor = Compositor::start("1280x800");
    let a = compositor.open_still("test.left", 0xff3366cc);
    let _b = compositor.open_still("test.right", 0xffcc6633);
    let id = compositor.state().focused_window.unwrap();

    let right = compositor.shot(ShotTarget::Window(None)).unwrap();
    let (w, h, _) = *_b.drawn.lock().unwrap();
    assert_eq!(
        (right.width as u32, right.height as u32),
        (w, h),
        "the window's own size"
    );
    assert!(
        (0..right.height).step_by(7).all(|y| (0..right.width)
            .step_by(7)
            .all(|x| right.pixel((x, y)) == [0xcc, 0x66, 0x33])),
        "nothing but the window"
    );
    assert!(
        compositor
            .shot(ShotTarget::Window(Some(id)))
            .unwrap()
            .same(&right)
    );

    let other = compositor
        .state()
        .grids
        .iter()
        .flat_map(|g| g.windows.clone())
        .find(|&w| w != id)
        .unwrap();
    let left = compositor.shot(ShotTarget::Window(Some(other))).unwrap();
    assert_eq!(
        left.pixel((left.width / 2, left.height / 2)),
        [0x33, 0x66, 0xcc]
    );
    drop(a);
    assert!(compositor.shot(ShotTarget::Window(Some(999_999))).is_err());
}

#[test]
fn every_display_at_the_largest_scale() {
    let compositor = Compositor::start("1280x800,800x600@2");
    let _w = compositor.open_still("test.shot", 0xff3366cc);
    let outputs = compositor.outputs().outputs;
    let [a, b] = [&outputs[0], &outputs[1]];
    assert_eq!(b.scale, 2.0);
    let left = a.logical[0].min(b.logical[0]);
    let top = a.logical[1].min(b.logical[1]);
    let right = (a.logical[0] + a.logical[2]).max(b.logical[0] + b.logical[2]);
    let bottom = (a.logical[1] + a.logical[3]).max(b.logical[1] + b.logical[3]);

    let all = compositor.shot(ShotTarget::All).unwrap();
    assert_eq!(
        (all.width as i32, all.height as i32),
        ((right - left) * 2, (bottom - top) * 2),
        "the layout's bounds at scale 2"
    );

    let first = compositor.screenshot_of(Some(&a.name));
    let at = |o: &subline_ipc::OutputInfo, (x, y): (i32, i32)| {
        (
            ((o.logical[0] - left + x) * 2) as usize,
            ((o.logical[1] - top + y) * 2) as usize,
        )
    };
    assert_eq!(
        all.pixel(at(a, (640, 400))),
        first.pixel((640, 400)),
        "the window in the middle of the first display"
    );
    let second = compositor.screenshot_of(Some(&b.name));
    assert_eq!(
        all.pixel(at(b, (5, 150))),
        second.pixel((10, 300)),
        "the second display at its own scale"
    );
    if b.logical[3] < a.logical[3] {
        assert_eq!(
            all.alpha(at(b, (5, b.logical[3] + 10))),
            0,
            "no display there"
        );
    }

    compositor.send(Request::OutputRemove {
        name: b.name.clone(),
    });
    let one = compositor.shot(ShotTarget::All).unwrap();
    assert!(
        one.same(&compositor.screenshot()),
        "one display: that display"
    );
}

const ESC: u32 = 1;
const ENTER: u32 = 28;
const V: u32 = 47;
const S: u32 = 31;
const A: u32 = 30;

fn mode_up(c: &Compositor) -> CaptureState {
    wait_for("capture mode", || c.state().capture)
}

fn mode_gone(c: &Compositor) {
    wait_for("capture mode gone", || {
        c.state().capture.is_none().then_some(())
    });
}

fn button(state: &CaptureState, name: &str) -> [i32; 4] {
    state
        .buttons
        .iter()
        .find(|b| b.name == name)
        .unwrap_or_else(|| panic!("no {name} in {:?}", state.buttons))
        .rect
}

fn drag_px(c: &Compositor, from: (f64, f64), to: (f64, f64)) {
    c.replay_finger(&common::drag(c.at_px(from), c.at_px(to), 300));
}

/// What a clipboard manager reads as a PNG once the picture is told of.
fn copied(c: &Compositor, told: usize) -> Shot {
    wait_for("told", || {
        (c.state().notification_list.len() > told).then_some(())
    });
    let png = common::clip::read(&c.wayland, "image/png").expect("a picture on the clipboard");
    Shot::decode(&png)
}

fn told(c: &Compositor) -> usize {
    c.state().notification_list.len()
}

fn pictures(home: &std::path::Path) -> Vec<std::path::PathBuf> {
    std::fs::read_dir(home.join("Pictures/Screenshots"))
        .map(|d| {
            d.flatten()
                .map(|e| e.path())
                .filter(|p| p.extension().is_some_and(|e| e == "png"))
                .collect()
        })
        .unwrap_or_default()
}

fn home(name: &str) -> std::path::PathBuf {
    let home = std::env::temp_dir().join(format!("subline-shot-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&home);
    std::fs::create_dir_all(&home).unwrap();
    home
}

#[test]
fn the_window_key_puts_the_focused_window_on_the_clipboard() {
    let home = home("window");
    let c = Compositor::new("1280x800").envs(&[("HOME", &home)]).start();
    let w = c.open_still("test.shot", 0xff3366cc);
    let n = told(&c);
    c.action(Action::ScreenshotWindow);
    let shot = copied(&c, n);
    let (width, height, _) = *w.drawn.lock().unwrap();
    assert_eq!(
        (shot.width as u32, shot.height as u32),
        (width, height),
        "the window, not the display"
    );
    assert!(
        c.state()
            .notification_list
            .iter()
            .any(|n| n.summary == "스크린샷을 클립보드에 복사했어요")
    );
    assert!(pictures(&home).is_empty(), "no file unless saving is on");
    let _ = std::fs::remove_dir_all(&home);
}

#[test]
fn a_drag_in_capture_mode_takes_the_region() {
    let home = home("drag");
    let c = Compositor::new("952x1520").envs(&[("HOME", &home)]).start();
    let _w = c.open_still("test.shot", 0xff3366cc);
    let before = c.screenshot();
    c.action(Action::Screenshot);
    let mode = mode_up(&c);
    assert_eq!(
        (mode.kind, mode.save, mode.rect),
        (CaptureKind::Photo, false, None)
    );
    let names: Vec<&str> = mode.buttons.iter().map(|b| b.name.as_str()).collect();
    assert_eq!(
        names,
        ["display", "save", "close"],
        "one display, no recorder"
    );

    let n = told(&c);
    drag_px(&c, (100.0, 200.0), (400.0, 500.0));
    let shot = copied(&c, n);
    assert_eq!((shot.width, shot.height), (300, 300));
    assert!(
        same_part(&shot, &before, (100, 200)),
        "the screen there, without the shade"
    );
    assert!(c.state().capture.is_none(), "taken, capture mode is over");

    // Again, the key leaves it; so does Esc.
    c.action(Action::Screenshot);
    mode_up(&c);
    c.action(Action::Screenshot);
    mode_gone(&c);
    c.action(Action::Screenshot);
    mode_up(&c);
    c.key(ESC);
    mode_gone(&c);
    let _ = std::fs::remove_dir_all(&home);
}

#[test]
fn a_tap_takes_the_window_lit_under_it() {
    let home = home("tap");
    let c = Compositor::new("1280x800").envs(&[("HOME", &home)]).start();
    let w = c.open_still("test.shot", 0xff3366cc);
    c.action(Action::Screenshot);
    mode_up(&c);
    c.send(Request::PointerMotion {
        dx: 640.0,
        dy: 400.0,
    });
    let lit = wait_for("the window under the pointer lit", || {
        c.state().capture?.under
    });
    let (width, height, _) = *w.drawn.lock().unwrap();
    assert_eq!([lit[2], lit[3]], [width as i32, height as i32]);
    let n = told(&c);
    c.tap(c.at_px((640.0, 400.0)));
    let shot = copied(&c, n);
    assert_eq!((shot.width as u32, shot.height as u32), (width, height));
    assert_eq!(
        shot.pixel((shot.width / 2, shot.height / 2)),
        [0x33, 0x66, 0xcc]
    );
    let _ = std::fs::remove_dir_all(&home);
}

#[test]
fn the_bar_takes_the_display_every_display_and_saves() {
    let home = home("bar");
    let c = Compositor::new("952x1520,1280x720")
        .envs(&[("HOME", &home)])
        .start();
    c.action(Action::Screenshot);
    let mode = mode_up(&c);
    assert!(mode.buttons.iter().any(|b| b.name == "all"), "two displays");
    let n = told(&c);
    c.tap_rect(button(&mode, "display"));
    let display = copied(&c, n);
    assert_eq!((display.width, display.height), (952, 1520));

    c.action(Action::Screenshot);
    mode_up(&c);
    let n = told(&c);
    c.key(A);
    let all = copied(&c, n);
    assert_eq!((all.width, all.height), (952 + 1280, 1520));

    // Saving, once on, stays on and writes the file as well.
    c.action(Action::Screenshot);
    let mode = mode_up(&c);
    c.tap_rect(button(&mode, "save"));
    wait_for("saving on", || c.state().capture.filter(|m| m.save));
    let n = told(&c);
    c.key(ENTER);
    copied(&c, n);
    let files = wait_for("the file", || {
        Some(pictures(&home)).filter(|p| !p.is_empty())
    });
    assert_eq!(Shot::read(&files[0]).width, 952);
    c.action(Action::Screenshot);
    assert!(mode_up(&c).save, "remembered");
    c.key(S);
    wait_for("saving off", || c.state().capture.filter(|m| !m.save));
    c.key(ESC);
    let _ = std::fs::remove_dir_all(&home);
}

#[test]
fn a_video_records_the_region_the_window_or_the_display() {
    let home = home("video");
    let (recorder, args) = (home.join("recorder"), home.join("args"));
    std::fs::write(&recorder, format!("#!/bin/sh\nfor a; do last=$a; done\ntrap 'touch \"$last\"; exit 0' INT\necho \"$@\" > '{}'\nwhile kill -0 $PPID 2>/dev/null; do sleep 0.05; done\n", args.display())).unwrap();
    use std::os::unix::fs::PermissionsExt;
    std::fs::set_permissions(&recorder, std::fs::Permissions::from_mode(0o755)).unwrap();
    let envs: [(&str, &std::path::Path); 2] = [("SUBLINE_RECORDER", &recorder), ("HOME", &home)];
    let c = Compositor::new("952x1520").envs(&envs).start();
    let w = c.open_still("test.shot", 0xff3366cc);
    let record = |what: &dyn Fn(), expect: &dyn Fn(&str) -> bool| {
        let _ = std::fs::remove_file(&args);
        c.action(Action::Screenshot);
        mode_up(&c);
        c.key(V);
        wait_for("video", || {
            c.state().capture.filter(|m| m.kind == CaptureKind::Video)
        });
        what();
        let started = wait_for("the recorder", || {
            std::fs::read_to_string(&args)
                .ok()
                .filter(|a| !a.is_empty())
        });
        assert!(expect(&started), "{started}");
        wait_for("the red dot", || {
            c.state()
                .status
                .iter()
                .any(|s| s == "recording")
                .then_some(())
        });
        c.action(Action::Screenshot);
        let mode = mode_up(&c);
        c.tap_rect(button(&mode, "stop"));
        wait_for("stopped", || {
            (!c.state().status.iter().any(|s| s == "recording")).then_some(())
        });
    };
    record(&|| drag_px(&c, (100.0, 100.0), (500.0, 400.0)), &|a| {
        a.starts_with("-g 100,100 400x300 ")
    });
    let (width, height, _) = *w.drawn.lock().unwrap();
    record(&|| c.tap(c.at_px((476.0, 760.0))), &|a| {
        a.starts_with("-g ") && a.contains(&format!(" {width}x{height} "))
    });
    record(&|| c.key(ENTER), &|a| a.starts_with("-o headless "));
    let _ = std::fs::remove_dir_all(&home);
}

#[test]
fn the_settings_choose_the_videos_format_quality_and_rate() {
    let home = home("video-settings");
    let (recorder, args) = (home.join("recorder"), home.join("args"));
    std::fs::write(&recorder, format!("#!/bin/sh\nfor a; do last=$a; done\ntrap 'touch \"$last\"; exit 0' INT\necho \"$@\" > '{}'\nwhile kill -0 $PPID 2>/dev/null; do sleep 0.05; done\n", args.display())).unwrap();
    use std::os::unix::fs::PermissionsExt;
    std::fs::set_permissions(&recorder, std::fs::Permissions::from_mode(0o755)).unwrap();
    let envs: [(&str, &std::path::Path); 2] = [("SUBLINE_RECORDER", &recorder), ("HOME", &home)];
    let config = "version = 1\n[capture]\nvideo_format = \"webm\"\nvideo_quality = \"high\"\nvideo_fps = 30\n";
    let c = Compositor::new("952x1520")
        .envs(&envs)
        .config(config)
        .start();
    c.action(Action::Screenshot);
    mode_up(&c);
    c.key(V);
    wait_for("video", || {
        c.state().capture.filter(|m| m.kind == CaptureKind::Video)
    });
    c.key(ENTER);
    let started = wait_for("the recorder", || {
        std::fs::read_to_string(&args)
            .ok()
            .filter(|a| !a.is_empty())
    });
    assert!(
        started.starts_with("-o headless -c libvpx-vp9 "),
        "{started}"
    );
    assert!(
        started.contains(" -p crf=24 -r 30 -f ") && started.trim_end().ends_with(".webm"),
        "{started}"
    );
    let _ = std::fs::remove_dir_all(&home);
}
