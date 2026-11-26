//! The screen's colour and ease of seeing, headless: night light, its times and the filters as
//! the state shows them (headless draws them on the GPU only), the control center's tile,
//! automatic brightness from a light reading, gamma control refused where there is no LUT, and
//! the shell's text and cursor sizes.

mod common;

use std::{fs, path::Path};

use common::{Compositor, gamma::Gamma, wait_for};
use subline_ipc::{ColorState, Request};

const IDENTITY: [i32; 9] = [1000, 0, 0, 0, 1000, 0, 0, 0, 1000];

fn color(c: &Compositor) -> ColorState {
    c.state().color
}

fn night_gains(kelvin: f64) -> [i32; 3] {
    subline_color::temperature(kelvin).map(|g| (g * 1000.0).round() as i32)
}

fn diagonal(m: [i32; 9]) -> [i32; 3] {
    [m[0], m[4], m[8]]
}

#[test]
fn night_light_fades_in_and_out() {
    let c = Compositor::new("800x600")
        .config("version = 1\n[night]\nenabled = true\ntemperature = 3000\n")
        .start();
    let s = color(&c);
    assert!(s.night && !s.fading, "on from the start, at once: {s:?}");
    assert_eq!(diagonal(s.matrix), night_gains(3000.0));
    assert_eq!(s.displays.len(), 1);
    let path = if Compositor::on_gpu() {
        "shader"
    } else {
        "none"
    };
    assert_eq!(
        s.displays[0].path, path,
        "headless has no CTM: the GPU draws it in its shader, the CPU only says"
    );

    c.configure("version = 1\n[night]\nenabled = false\n[color]\nfade = 1\n");
    let s = color(&c);
    assert!(!s.night && s.fading && s.target == IDENTITY, "{s:?}");
    assert!(c.state().animating, "a fade keeps the frames coming");
    wait_for("faded out", || {
        let s = color(&c);
        (!s.fading && s.matrix == IDENTITY).then_some(())
    });
    c.wait_still();

    c.configure("version = 1\n[night]\nenabled = true\n[color]\nfade = 0\n");
    assert_eq!(
        diagonal(color(&c).matrix),
        night_gains(3500.0),
        "no fade: at once, at the default warmth"
    );
}

#[test]
fn night_light_keeps_its_times() {
    // The tests' clock stands at 09:41 UTC.
    let c = Compositor::new("800x600")
        .config("version = 1\n[night]\nenabled = true\nschedule = \"times\"\n[color]\nfade = 0\n")
        .start();
    assert!(!color(&c).night, "20:00 to 07:00 by default");
    assert_eq!(color(&c).matrix, IDENTITY);
    c.configure("version = 1\n[night]\nenabled = true\nschedule = \"times\"\nfrom = \"09:00\"\nto = \"10:00\"\n[color]\nfade = 0\n");
    assert!(color(&c).night);
    c.configure("version = 1\n[night]\nenabled = true\nschedule = \"times\"\nfrom = \"22:00\"\nto = \"09:45\"\n[color]\nfade = 0\n");
    assert!(color(&c).night, "across midnight");
    c.configure("version = 1\n[night]\nenabled = true\nschedule = \"times\"\nfrom = \"noon\"\nto = \"23:00\"\n[color]\nfade = 0\n");
    assert!(!color(&c).night, "a time that is none falls back to 20:00");
}

#[test]
fn grayscale_and_invert_go_with_night_light() {
    let c = Compositor::new("800x600").config("version = 1\n[night]\nenabled = true\ntemperature = 3500\n[color]\ngrayscale = true\ninvert = true\nfade = 0\n").start();
    let s = color(&c);
    let gains = subline_color::temperature(3500.0);
    let luma = [0.2126, 0.7152, 0.0722];
    let want: Vec<i32> = (0..9)
        .map(|i| (gains[i / 3] * luma[i % 3] * 1000.0).round() as i32)
        .collect();
    assert_eq!(s.matrix.to_vec(), want, "a warm gray");
    assert_eq!(s.invert, 1000);
    c.configure("version = 1\n[color]\ninvert = true\nfade = 0\n");
    let s = color(&c);
    assert_eq!((s.matrix, s.invert, s.night), (IDENTITY, 1000, false));
}

/// The control center's night light tile: the fourth row's right one, on a 952×1520 display.

#[test]
fn the_night_light_tile_turns_it_on_and_off() {
    let c = Compositor::new("952x1520")
        .config("version = 1\n[color]\nfade = 0\n")
        .start();
    c.action(subline_ipc::Action::ControlCenter);
    c.wait_still();
    c.cc_tap("tile:night_light");
    wait_for("night light on", || color(&c).night.then_some(()));
    assert!(
        c.config_text().contains("enabled = true"),
        "{}",
        c.config_text()
    );
    assert!(c.state().control_center, "a setting: the panel stays");
    let shot = c.screenshot();
    c.cc_tap("tile:night_light");
    wait_for("night light off", || (!color(&c).night).then_some(()));
    assert!(
        !c.config_text().contains("enabled = true"),
        "{}",
        c.config_text()
    );
    assert!(!c.screenshot().same(&shot), "the tile shows it");
}

#[test]
fn the_white_point_tile_turns_it_on_and_its_detail_sets_the_level() {
    let c = Compositor::new("952x1520")
        .config("version = 1\n[color]\nfade = 0\n")
        .start();
    assert_eq!((color(&c).white, color(&c).white_target), (1000, 1000));
    c.action(subline_ipc::Action::ControlCenter);
    c.wait_still();
    let tile = |c: &Compositor| {
        c.state()
            .control
            .and_then(|s| s.tiles.into_iter().find(|t| t.name == "white_point"))
            .map(|t| (t.on, t.text))
    };
    assert_eq!(tile(&c), Some((Some(false), "꺼짐".to_owned())));
    c.cc_tap("tile:white_point");
    wait_for("the white point reduced", || {
        (color(&c).white == 800).then_some(())
    });
    assert_eq!(
        tile(&c),
        Some((Some(true), "80%".to_owned())),
        "the level under the name"
    );
    assert_eq!(color(&c).displays[0].curve, "none", "nothing draws it here");
    assert!(
        diagonal(color(&c).matrix) == [1000; 3],
        "the matrix is not its"
    );
    c.cc_tap("tile:white_point");
    wait_for("off", || (color(&c).white == 1000).then_some(()));

    c.cc_hold("tile:white_point");
    wait_for("the detail", || {
        (c.state().control?.detail? == "white_point").then_some(())
    });
    c.wait_still();
    let rows = || c.cc().rows;
    assert_eq!(
        rows().iter().map(|r| r.name.clone()).collect::<Vec<_>>(),
        [
            "흰색의 밝기",
            "90%",
            "80%",
            "70%",
            "60%",
            "50%",
            "설정 앱에서 더 보기"
        ]
    );
    assert!(rows().iter().all(|r| !r.on), "off: no row is lit");
    c.cc_tap("row:80%");
    wait_for("on at the level it had", || {
        (color(&c).white == 800).then_some(())
    });
    assert!(
        !c.config_text().contains("level"),
        "the default level is not written: {}",
        c.config_text()
    );
    wait_for("its row lit", || {
        rows().iter().any(|r| r.on && r.name == "80%").then_some(())
    });
    c.cc_tap("row:60%");
    wait_for("lower", || (color(&c).white == 600).then_some(()));
    assert!(
        c.config_text().contains("level = 0.6") && c.config_text().contains("enabled = true"),
        "{}",
        c.config_text()
    );
    assert_eq!(
        rows()
            .iter()
            .filter(|r| r.on)
            .map(|r| r.name.clone())
            .collect::<Vec<_>>(),
        ["60%"]
    );
}

#[test]
fn the_white_point_comes_to_a_level_below_two_thirds() {
    let c = Compositor::new("952x1520")
        .config("version = 1\n[color]\nfade = 0.3\n")
        .start();
    c.configure("version = 1\n[color]\nfade = 0.3\n[white_point]\nenabled = true\nlevel = 0.3\n");
    assert_eq!(color(&c).white_target, 300, "below two thirds too");
    wait_for("there", || {
        Some(color(&c)).filter(|s| !s.fading && s.white == 300)
    });
}

/// A machine with a backlight, as the tests' own but for it.
fn with_backlight(dir: &Path) -> std::path::PathBuf {
    let machine = dir.join("machine");
    for (path, text) in [
        ("sys/class/backlight/panel/max_brightness", "1000\n"),
        ("sys/class/backlight/panel/brightness", "500\n"),
        ("sys/class/power_supply/BAT0/type", "Battery\n"),
        ("sys/class/power_supply/BAT0/capacity", "80\n"),
    ] {
        fs::create_dir_all(machine.join(path).parent().unwrap()).unwrap();
        fs::write(machine.join(path), text).unwrap();
    }
    machine
}

#[test]
fn automatic_brightness_follows_the_light_and_keeps_the_owners_change() {
    let dir = std::env::temp_dir().join(format!("subline-light-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    let machine = with_backlight(&dir);
    let c = Compositor::new("800x600")
        .envs(&[("SUBLINE_SYSINFO_ROOT", &machine)])
        .config("version = 1\n[display]\nauto_brightness = true\n")
        .start();
    assert_eq!(c.state().brightness, Some(500));
    let auto = c.state().auto_brightness.expect("on");
    assert_eq!((auto.lux, auto.target), (None, None), "nothing heard yet");

    c.send(Request::Light(2000.0));
    wait_for("full brightness", || {
        (c.state().brightness == Some(1000)).then_some(())
    });
    assert_eq!(c.state().auto_brightness.unwrap().lux, Some(2000));

    // The owner turns it down with a key: a little under what the light asks, from now on.
    c.send(Request::DeviceKey { code: 224 });
    let down = c.state().brightness.unwrap();
    assert_eq!(down, 950);
    c.send(Request::Light(10.0));
    let level = ((subline_power::light::level(10.0) - 0.05) * 1000.0).round() as u32;
    wait_for("down with the light", || {
        let s = c.state();
        (s.brightness == Some(level) && !s.animating).then_some(())
    });
    assert_eq!(c.state().auto_brightness.unwrap().offset, -50);

    c.configure("version = 1\n");
    assert_eq!(c.state().auto_brightness, None);
    c.send(Request::Light(2000.0));
    std::thread::sleep(std::time::Duration::from_millis(300));
    assert_eq!(
        c.state().brightness,
        Some(level),
        "off: the light does nothing"
    );
    drop(c);
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn gamma_control_fails_without_a_lut() {
    let c = Compositor::start("800x600");
    let mut gamma = Gamma::connect(&c.wayland);
    let name = c.outputs().outputs[0].name.clone();
    assert_eq!(
        gamma.take(&name),
        None,
        "headless displays have no gamma LUT"
    );
    assert!(!color(&c).displays[0].ramp);
}

/// Pixels within `r` of `at` that differ between the two.
fn changed(a: &common::Shot, b: &common::Shot, at: (usize, usize), r: usize) -> usize {
    let (x0, y0) = (at.0.saturating_sub(r), at.1.saturating_sub(r));
    (y0..(at.1 + r).min(a.height))
        .flat_map(|y| (x0..(at.0 + r).min(a.width)).map(move |x| (x, y)))
        .filter(|p| a.pixel(*p) != b.pixel(*p))
        .count()
}

#[test]
fn the_cursor_is_as_big_as_its_knob() {
    let c = Compositor::start("800x600");
    let bare = c.screenshot();
    c.pointer_by(-1000.0, -1000.0);
    c.pointer_by(300.0, 300.0);
    c.wait_still();
    let small = changed(&bare, &c.screenshot(), (300, 300), 100);
    assert!(small > 50, "a cursor: {small} pixels");
    c.configure("version = 1\n[appearance]\ncursor_size = 48\n");
    c.pointer_by(1.0, 0.0);
    c.wait_still();
    let big = changed(&bare, &c.screenshot(), (300, 300), 100);
    assert!(big > small * 2, "{big} pixels against {small}");
}

#[test]
fn the_shells_text_grows_with_its_knob() {
    let c = Compositor::start("952x1520");
    c.action(subline_ipc::Action::ControlCenter);
    c.wait_still();
    let before = c.screenshot();
    c.configure("version = 1\n[appearance]\ntext_scale = 1.5\n");
    c.wait_still();
    let after = c.screenshot();
    // The tiles' names, the first row.
    let grown = changed(&before, &after, (700, 130), 100);
    assert!(grown > 500, "{grown} pixels changed");
    c.configure("version = 1\n");
    c.wait_still();
    assert!(c.screenshot().same(&before), "back as it was");
}
