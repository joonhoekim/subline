mod common;

use std::path::PathBuf;

use common::{Bus, Compositor, Events, client::TestWindow, four_fingers, lift, wait_for};
use subline_ipc::{Action, Request, View};

const SIZE: &str = "1520x952";
const PICTURE: [u8; 3] = [0x10, 0xb0, 0x40];
const OTHER: [u8; 3] = [0xd0, 0x30, 0xa0];
/// Where a tap on the cover brings home up: above the dock.
const HINT: (f64, f64) = (0.5, 816.0 / 952.0);

/// A picture of one colour, written where the test's compositor can read it.
fn picture(name: &str, color: [u8; 3]) -> PathBuf {
    let path =
        std::env::temp_dir().join(format!("subline-picture-{}-{name}.png", std::process::id()));
    let file = std::io::BufWriter::new(std::fs::File::create(&path).unwrap());
    let mut encoder = png::Encoder::new(file, 64, 40);
    encoder.set_color(png::ColorType::Rgb);
    let mut writer = encoder.write_header().unwrap();
    writer.write_image_data(&color.repeat(64 * 40)).unwrap();
    path
}

fn config(picture: Option<&PathBuf>, empty: &str) -> String {
    let background = picture.map_or(String::new(), |p| {
        format!("[background]\nimage = \"{}\"\n", p.display())
    });
    format!("version = 1\n{background}[empty]\n{empty}\n")
}

fn empty(compositor: &Compositor) -> Option<String> {
    compositor.state().empty
}

fn open(compositor: &Compositor, app: &str) -> TestWindow {
    compositor.open(app, 0xffc02020)
}

/// How many of a sparse sample of the screen's pixels are `color`.
fn share(shot: &common::Shot, color: [u8; 3]) -> f64 {
    let points: Vec<(usize, usize)> = (0..952)
        .step_by(16)
        .flat_map(|y| (0..1520).step_by(16).map(move |x| (x, y)))
        .collect();
    points.iter().filter(|p| shot.pixel(**p) == color).count() as f64 / points.len() as f64
}

/// One finger from `from` to `to`, held there.
fn held(from: (f64, f64), to: (f64, f64)) -> Events {
    let mut events: Events = vec![(0, 0, "down", from)];
    events.extend((1..=15u64).map(|i| {
        let f = i as f64 / 15.0;
        (
            i * 16_000,
            0,
            "motion",
            (from.0 + (to.0 - from.0) * f, from.1 + (to.1 - from.1) * f),
        )
    }));
    events
}

/// The background picture is drawn behind an empty cell and the overview, and a new one is
/// drawn as soon as the file names it.
#[test]
fn the_picture_is_behind_empty_cells_and_the_overview() {
    let green = picture("green", PICTURE);
    let compositor = Compositor::new(SIZE)
        .config(&config(
            Some(&green),
            "follow_physical = false\ncontent = \"none\"",
        ))
        .start();
    let _a = open(&compositor, "test.a");
    compositor.wait_still();
    // Drawn while there was no window yet.
    let bakes = compositor.state().home_bakes;
    compositor.send(Request::Cell(6));
    compositor.wait_still();
    assert_eq!(
        (compositor.state().view, empty(&compositor).as_deref()),
        (View::Home, Some("none"))
    );
    let shot = wait_for("the picture", || {
        let shot = compositor.screenshot();
        (shot.pixel((760, 476)) == PICTURE).then_some(shot)
    });
    assert_ne!(shot.pixel((760, 952 - 50)), PICTURE, "the dock is over it");
    assert_eq!(
        compositor.state().home_bakes,
        bakes,
        "home is not drawn for the cell"
    );

    compositor.action(Action::Overview);
    compositor.wait_still();
    assert!(
        share(&compositor.screenshot(), PICTURE) > 0.2,
        "behind the overview too"
    );

    let other = picture("other", OTHER);
    compositor.configure(&config(
        Some(&other),
        "follow_physical = false\ncontent = \"none\"",
    ));
    wait_for("the new picture", || {
        (share(&compositor.screenshot(), OTHER) > 0.2).then_some(())
    });
    compositor.configure(&config(None, "follow_physical = false\ncontent = \"none\""));
    wait_for("the plain colour", || {
        (share(&compositor.screenshot(), OTHER) == 0.0).then_some(())
    });
}

/// Files' "Set as Background" goes through the portal to subline, which keeps a copy of the
/// picture and shows it.
#[test]
fn the_portal_sets_the_picture() {
    let bus = Bus::start();
    let compositor = Compositor::new(SIZE)
        .args(&["--notifications"])
        .envs(&[(
            "DBUS_SESSION_BUS_ADDRESS",
            std::path::Path::new(&bus.address),
        )])
        .start();
    compositor.configure(&config(None, "follow_physical = false\ncontent = \"none\""));
    let green = picture("portal green", PICTURE);
    let uri = format!("file://{}", green.display().to_string().replace(' ', "%20"));
    let call = |uri: &str, on: &str| {
        let out = std::process::Command::new("gdbus")
            .args([
                "call",
                "--session",
                "--dest",
                "org.freedesktop.impl.portal.desktop.subline",
                "--object-path",
                "/org/freedesktop/portal/desktop",
            ])
            .args([
                "--method",
                "org.freedesktop.impl.portal.Wallpaper.SetWallpaperURI",
                "/org/freedesktop/portal/desktop/request/1_1/t",
                "org.gnome.Nautilus",
                "",
                uri,
            ])
            .arg(format!("{{'set-on': <'{on}'>}}"))
            .env("DBUS_SESSION_BUS_ADDRESS", &bus.address)
            .output()
            .unwrap();
        out.status
            .success()
            .then(|| String::from_utf8_lossy(&out.stdout).trim().to_owned())
    };
    assert_eq!(
        wait_for("the portal backend", || call(&uri, "both")).as_str(),
        "(uint32 0,)"
    );
    let copy = compositor
        .data_home()
        .join("subline/backgrounds")
        .join(green.file_name().unwrap());
    assert!(copy.is_file(), "kept a copy");
    assert!(
        compositor.config_text().contains(&*copy.to_string_lossy()),
        "{}",
        compositor.config_text()
    );
    compositor.send(Request::Cell(6));
    wait_for("the picture", || {
        (share(&compositor.screenshot(), PICTURE) > 0.5).then_some(())
    });
    assert_eq!(
        call(&uri, "lockscreen").as_deref(),
        Some("(uint32 2,)"),
        "the lock screen has no picture of its own"
    );
    assert_eq!(
        call("https://example.com/a.png", "background").as_deref(),
        Some("(uint32 2,)")
    );
    let _ = std::fs::remove_file(green);
}

/// Apps ask the portal for the dark style and accent, and hear when the settings change them.
#[test]
fn the_portal_tells_the_appearance() {
    let bus = Bus::start();
    let compositor = Compositor::new(SIZE)
        .args(&["--notifications"])
        .envs(&[(
            "DBUS_SESSION_BUS_ADDRESS",
            std::path::Path::new(&bus.address),
        )])
        .start();
    let read = |key: &str| {
        let out = std::process::Command::new("gdbus")
            .args([
                "call",
                "--session",
                "--dest",
                "org.freedesktop.impl.portal.desktop.subline",
                "--object-path",
                "/org/freedesktop/portal/desktop",
            ])
            .args([
                "--method",
                "org.freedesktop.impl.portal.Settings.ReadOne",
                "org.freedesktop.appearance",
                key,
            ])
            .env("DBUS_SESSION_BUS_ADDRESS", &bus.address)
            .output()
            .unwrap();
        out.status
            .success()
            .then(|| String::from_utf8_lossy(&out.stdout).trim().to_owned())
    };
    assert_eq!(
        wait_for("the portal backend", || read("color-scheme")),
        "(<uint32 1>,)",
        "dark unless asked otherwise"
    );
    assert!(
        read("accent-color").unwrap().starts_with("(<(0.20"),
        "{:?}",
        read("accent-color")
    );
    assert_eq!(read("nothing"), None);
    let mut monitor = std::process::Command::new("gdbus")
        .args([
            "monitor",
            "--session",
            "--dest",
            "org.freedesktop.impl.portal.desktop.subline",
        ])
        .env("DBUS_SESSION_BUS_ADDRESS", &bus.address)
        .stdout(std::process::Stdio::piped())
        .spawn()
        .unwrap();
    let mut lines =
        std::io::BufRead::lines(std::io::BufReader::new(monitor.stdout.take().unwrap()));
    lines.next().expect("gdbus says it monitors").unwrap();
    compositor.configure("version = 1\n[appearance]\ndark = false\n");
    let heard = lines
        .find(|l| l.as_ref().is_ok_and(|l| l.contains("SettingChanged")))
        .unwrap()
        .unwrap();
    assert!(heard.contains("'color-scheme', <uint32 2>"), "{heard}");
    let _ = monitor.kill();
    assert_eq!(read("color-scheme").as_deref(), Some("(<uint32 2>,)"));
}

/// With nothing on empty cells, home comes only when called, and goes when called again.
#[test]
fn nothing_shows_until_home_is_called() {
    let compositor = Compositor::new(SIZE)
        .config(&config(None, "follow_physical = false\ncontent = \"none\""))
        .start();
    compositor.wait_still();
    compositor.screenshot();
    assert_eq!(
        (empty(&compositor).as_deref(), compositor.state().home_bakes),
        (Some("none"), 0)
    );
    compositor.action(Action::Home);
    compositor.wait_still();
    compositor.screenshot();
    assert_eq!(empty(&compositor).as_deref(), Some("home"));
    assert!(compositor.state().home_bakes > 0);
    compositor.action(Action::Home);
    compositor.wait_still();
    assert_eq!(
        empty(&compositor).as_deref(),
        Some("none"),
        "called again, it goes"
    );
}

/// The cover names the cell; pulled up it gives way to home, which follows the finger and goes
/// back down the same way, or with a tap on nothing.
#[test]
fn the_cover_gives_way_to_home_pulled_up() {
    let compositor = Compositor::new(SIZE)
        .config(&config(None, "follow_physical = false"))
        .start();
    compositor.wait_still();
    compositor.screenshot();
    let state = compositor.state();
    assert_eq!(
        (state.empty.as_deref(), state.home_bakes),
        (Some("cover"), 0),
        "the cover by default"
    );
    let bakes = state.cover_bakes;
    assert!(bakes > 0);
    compositor.configure(&format!(
        "{}[grid]\nnames = [\"\", \"\", \"\", \"\", \"메일\"]\n",
        config(None, "follow_physical = false")
    ));
    wait_for("the cell's new name drawn", || {
        compositor.screenshot();
        (compositor.state().cover_bakes > bakes).then_some(())
    });

    let pull = held((0.5, 0.6), (0.5, 0.35));
    compositor.replay_events(&pull);
    compositor.screenshot();
    assert_eq!(
        empty(&compositor).as_deref(),
        Some("cover"),
        "held, not yet let go"
    );
    assert!(
        compositor.state().home_bakes > 0,
        "home is coming up with the finger"
    );
    compositor.replay_events(&lift(&pull));
    compositor.wait_still();
    assert_eq!(
        empty(&compositor).as_deref(),
        Some("home"),
        "let go a quarter up, it comes the rest of the way"
    );

    compositor.tap((0.95, 0.12));
    compositor.wait_still();
    assert_eq!(
        empty(&compositor).as_deref(),
        Some("cover"),
        "a tap on nothing puts it away"
    );

    compositor.tap(HINT);
    compositor.wait_still();
    assert_eq!(
        empty(&compositor).as_deref(),
        Some("home"),
        "a tap on the hint brings it"
    );
    compositor.replay_finger(&common::drag((0.5, 0.4), (0.5, 0.75), 200));
    compositor.wait_still();
    assert_eq!(
        empty(&compositor).as_deref(),
        Some("cover"),
        "pulled down from the grid's top"
    );

    let mut edge: Events = vec![(0, 0, "down", (0.5, 0.998))];
    edge.extend((1..30u64).map(|i| {
        (
            i * 16_000,
            0,
            "motion",
            (0.5, 0.998 - 0.6 * (i.min(19) as f64 / 19.0)),
        )
    }));
    edge.push((30 * 16_000, 0, "up", (0.0, 0.0)));
    compositor.replay_events(&edge);
    compositor.wait_still();
    assert_eq!(
        empty(&compositor).as_deref(),
        Some("home"),
        "the bottom edge brings home over the cover"
    );

    let held = four_fingers(0, (0.8, 0.5), (0.2, 0.5), 160, 0)
        .into_iter()
        .filter(|e| e.1 < 3)
        .collect::<Events>();
    compositor.replay_events(&held);
    compositor.replay_events(&lift(&held));
    compositor.wait_still();
    let state = compositor.state();
    assert_eq!(
        (state.current_cell, state.empty.as_deref()),
        (5, Some("cover")),
        "the next cell starts from its cover"
    );
}

/// Following the physical keyboard: home without one, nothing with one; the chosen content
/// once following is off.
#[test]
fn following_the_keyboard_chooses_home_or_nothing() {
    let compositor = Compositor::new(SIZE).config(&config(None, "")).start();
    compositor.wait_still();
    assert_eq!(empty(&compositor).as_deref(), Some("home"));
    let typing = Compositor::new(SIZE)
        .args(&["--physical-keyboard"])
        .config(&config(None, ""))
        .start();
    typing.wait_still();
    assert_eq!(empty(&typing).as_deref(), Some("none"));
    typing.configure(&config(None, "follow_physical = false"));
    wait_for("the cover", || {
        (empty(&typing).as_deref() == Some("cover")).then_some(())
    });
}

/// Covers are drawn once per cell and moved: swiping between empty cells draws none again.
#[test]
fn covers_are_drawn_once_and_moved() {
    let compositor = Compositor::new(SIZE)
        .config(&config(None, "follow_physical = false"))
        .start();
    compositor.wait_still();
    let bakes = || compositor.state().cover_bakes;
    let swipe = |from: f64, to: f64| {
        let held: Events = four_fingers(0, (from, 0.5), (to, 0.5), 160, 200)
            .into_iter()
            .filter(|e| e.1 < 3)
            .collect();
        compositor.replay_events(&held);
        compositor.screenshot();
        compositor.replay_events(&lift(&held));
        compositor.screenshot();
        compositor.wait_still();
        compositor.screenshot();
    };
    swipe(0.8, 0.2);
    swipe(0.2, 0.8);
    let drawn = bakes();
    swipe(0.8, 0.2);
    assert_eq!(compositor.current_cell(), 5);
    swipe(0.2, 0.8);
    assert_eq!(compositor.current_cell(), 4);
    assert_eq!(
        bakes(),
        drawn,
        "the cells moved their covers without drawing them again"
    );
    assert_eq!(compositor.state().home_bakes, 0);
}
