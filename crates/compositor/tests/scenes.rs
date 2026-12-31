//! Fixed scenes of the shell, a picture each, for tools/scenes.sh to compare between two builds
//! on the same machine: a drawing refactor gives the same pixels. With SUBLINE_CHECK_SHOTS=<dir>
//! each scene keeps <dir>/NN-name.png (NN-name-gpu.png with SUBLINE_TEST_GPU), drawn by
//! SUBLINE_BIN or the compositor built with the tests; without it every scene says it is skipped.
//! They are ignored but for tools/scenes.sh, which runs them with --include-ignored.
//! SUBLINE_SCENES_COMPARE=<dir> compares <dir>/old with <dir>/new into <dir>/diff and
//! <dir>/report.md, and fails when a pair differs or one side is missing.

mod common;
#[path = "common/services.rs"]
mod services;

use std::{
    fs,
    os::unix::net::UnixListener,
    path::{Path, PathBuf},
    process::{Command, Stdio},
};

use common::{
    Bus, Compositor, Shot,
    client::{Spec, TestWindow},
    keys, wait_for,
};
use subline_ipc::{Action, Request, Response, View};

const PORTRAIT: &str = "952x1520";
const PASSWORD: &str = "qwe";

/// Where the pictures go; None, said so, when they are not asked for or the GPU asked for is
/// not there.
fn kept() -> Option<PathBuf> {
    let Some(dir) = std::env::var_os("SUBLINE_CHECK_SHOTS") else {
        common::skipped("no SUBLINE_CHECK_SHOTS");
        return None;
    };
    if std::env::var_os("SUBLINE_TEST_GPU").is_some() && !Compositor::on_gpu() {
        common::skipped("no render node");
        return None;
    }
    fs::create_dir_all(&dir).unwrap();
    Some(dir.into())
}

/// `output` (the main display if None) kept as `name`, once nothing moves and two pictures in a
/// row are the same: an icon decoded on its thread comes without an animation.
fn shoot(c: &Compositor, dir: &Path, name: &str, output: Option<&str>) {
    let gpu = if Compositor::on_gpu() { "-gpu" } else { "" };
    let path = dir.join(format!("{name}{gpu}.png"));
    let mut last: Option<Shot> = None;
    for _ in 0..20 {
        c.wait_still();
        c.send(Request::Screenshot {
            path: path.clone(),
            output: output.map(str::to_owned),
            rendition: subline_ipc::Rendition::Clean { cursor: true },
        });
        let shot = Shot::read(&path);
        if last.as_ref().is_some_and(|l| l.same(&shot)) {
            return;
        }
        last = Some(shot);
    }
    panic!("{name} never held still");
}

/// Every window at rest and drawn at its last size.
fn drawn(c: &Compositor, windows: &[&TestWindow]) {
    c.wait_still();
    for w in windows {
        w.caught_up();
    }
}

/// A window alone in the cell `x` right of the middle (of its row).
fn in_cell(c: &Compositor, x: i32, app: &str, color: u32) -> TestWindow {
    c.send(Request::cell(x, 0));
    c.open(app, color)
}

const RED: u32 = 0xffc02020;
const BLUE: u32 = 0xff2040c0;
const GREEN: u32 = 0xff20a040;

#[test]
#[ignore = "a scene: tools/scenes.sh"]
fn home() {
    let Some(dir) = kept() else { return };
    let c = Compositor::start(PORTRAIT);
    wait_for("home", || (c.state().view == View::Home).then_some(()));
    shoot(&c, &dir, "01-home", None);
}

#[test]
#[ignore = "a scene: tools/scenes.sh"]
fn home_search() {
    let Some(dir) = kept() else { return };
    let c = Compositor::start(PORTRAIT);
    wait_for("home", || (c.state().view == View::Home).then_some(()));
    // a p p 1
    for code in [30, 25, 25, 57, 2] {
        c.key(code);
    }
    shoot(&c, &dir, "02-home-search", None);
}

#[test]
#[ignore = "a scene: tools/scenes.sh"]
fn cells_two() {
    let Some(dir) = kept() else { return };
    let c = Compositor::start(PORTRAIT);
    let a = c.open("test.a", RED);
    let b = c.open("test.b", BLUE);
    drawn(&c, &[&a, &b]);
    shoot(&c, &dir, "03-cells-two", None);
}

#[test]
#[ignore = "a scene: tools/scenes.sh"]
fn maximized() {
    let Some(dir) = kept() else { return };
    let c = Compositor::start(PORTRAIT);
    let a = c.open("test.a", RED);
    let b = c.open("test.b", BLUE);
    c.action(Action::MaximizeTile);
    c.wait_still();
    drawn(&c, &[&a, &b]);
    shoot(&c, &dir, "04-maximized", None);
}

/// Windows in two cells of the 3x3 grid (grids have odd sides), the overview a stage short of
/// the whole grid.
fn two_cells() -> (Compositor, [TestWindow; 2]) {
    let c = Compositor::new(PORTRAIT).config(common::TWO_STAGES).start();
    let a = in_cell(&c, 0, "test.a", RED);
    let b = in_cell(&c, 1, "test.b", GREEN);
    drawn(&c, &[&a, &b]);
    (c, [a, b])
}

#[test]
#[ignore = "a scene: tools/scenes.sh"]
fn overview() {
    let Some(dir) = kept() else { return };
    let (c, _w) = two_cells();
    c.action(Action::Overview);
    wait_for("the overview", || {
        (c.state().view == View::Overview).then_some(())
    });
    shoot(&c, &dir, "05-overview", None);
}

#[test]
#[ignore = "a scene: tools/scenes.sh"]
fn overview_whole() {
    let Some(dir) = kept() else { return };
    let (c, _w) = two_cells();
    c.action(Action::OverviewWhole);
    wait_for("the whole grid", || c.state().whole.then_some(()));
    shoot(&c, &dir, "06-overview-whole", None);
}

#[test]
#[ignore = "a scene: tools/scenes.sh"]
fn dock() {
    let Some(dir) = kept() else { return };
    let c = Compositor::start(PORTRAIT);
    let a = c.open("test.a", RED);
    let b = c.open("test.b", BLUE);
    drawn(&c, &[&a, &b]);
    c.action(Action::ToggleDock);
    wait_for("the dock", || c.state().dock.then_some(()));
    shoot(&c, &dir, "07-dock", None);
}

#[test]
#[ignore = "a scene: tools/scenes.sh"]
fn dock_menu() {
    let Some(dir) = kept() else { return };
    let c = Compositor::start(PORTRAIT);
    let a = c.open("test.a", RED);
    let b = c.open("test.b", BLUE);
    let other = c.open("test.b", BLUE);
    b.ask(common::client::Ask::Title("Project notes".into()));
    other.ask(common::client::Ask::Title("Meeting agenda".into()));
    drawn(&c, &[&a, &b, &other]);
    c.action(Action::ToggleDock);
    wait_for("the dock", || c.state().dock.then_some(()));
    c.wait_still();
    // The second of two tiles, as dock.rs lays them out on a portrait display without a size:
    // 52 px tiles 12 apart, the panel 12 around them, 29 px above the bottom edge's band.
    let at = c.at_px((952.0 / 2.0 + 32.0, 1520.0 - 29.0 - 12.0 - 26.0));
    c.replay_events(&[(0, 0, "down", at)]);
    c.wait_held();
    c.replay_events(&[(700_000, 0, "up", at)]);
    shoot(&c, &dir, "08-dock-menu", None);
}

#[test]
#[ignore = "a scene: tools/scenes.sh"]
fn panel() {
    let Some(dir) = kept() else { return };
    let bus = Bus::start();
    let c = Compositor::on_bus(&bus);
    wait_for("the notification server", || {
        bus.gdbus("GetServerInformation", &[])
    });
    c.action(Action::Notifications);
    wait_for("the panel", || c.state().notifications.then_some(()));
    c.wait_still();
    bus.notify(0, "Download finished", "report.pdf", "[]");
    wait_for("the notification listed", || {
        (c.state().notification_list.len() == 1).then_some(())
    });
    let tabs: Vec<String> = c.state().panel_tabs.into_iter().map(|t| t.name).collect();
    assert!(!tabs.is_empty(), "the panel has tabs");
    for tab in tabs {
        c.tap_tab(&tab);
        wait_for(&tab, || (c.state().panel_tab == tab).then_some(()));
        shoot(&c, &dir, &format!("09-panel-{tab}"), None);
    }
}

#[test]
#[ignore = "a scene: tools/scenes.sh"]
fn control_center() {
    let Some(dir) = kept() else { return };
    let c = Compositor::start(PORTRAIT);
    c.action(Action::ControlCenter);
    c.cc();
    shoot(&c, &dir, "10-control-center", None);
}

#[test]
#[ignore = "a scene: tools/scenes.sh"]
fn control_detail() {
    let Some(dir) = kept() else { return };
    let c = Compositor::new(PORTRAIT)
        .args(&["--physical-keyboard"])
        .start();
    c.action(Action::ControlCenter);
    c.cc();
    c.wait_still();
    c.cc_hold("tile:keyboard");
    wait_for("its detail", || {
        (c.cc().detail.as_deref() == Some("keyboard")).then_some(())
    });
    shoot(&c, &dir, "11-control-detail", None);
}

fn keyboard_up(config: &str) -> (Compositor, TestWindow) {
    let c = Compositor::new(PORTRAIT).config(config).start();
    let w = TestWindow::open_typing(&c.wayland, "test.typing", 0xff202020);
    wait_for("the keyboard up", || c.state().osk.then_some(()));
    c.wait_still();
    drawn(&c, &[&w]);
    (c, w)
}

#[test]
#[ignore = "a scene: tools/scenes.sh"]
fn osk_full() {
    let Some(dir) = kept() else { return };
    let (c, _w) = keyboard_up("version = 1\n");
    shoot(&c, &dir, "12-osk-full", None);
}

#[test]
#[ignore = "a scene: tools/scenes.sh"]
fn osk_mobile() {
    let Some(dir) = kept() else { return };
    let (c, _w) = keyboard_up("version = 1\n[keyboard]\nstyle_portrait = \"mobile\"\n");
    shoot(&c, &dir, "13-osk-mobile", None);
}

#[test]
#[ignore = "a scene: tools/scenes.sh"]
fn osk_cursor() {
    let Some(dir) = kept() else { return };
    let (c, _w) = keyboard_up("version = 1\n");
    let space = keys::key_where(keys::Layer::Latin, |_, action| {
        *action == subline_osk_layout::Action::Space
    });
    c.replay_events(&[(0, 0, "down", space)]);
    c.wait_held();
    shoot(&c, &dir, "49-osk-cursor", None);
    let second = keys::letter('t');
    c.replay_events(&[(500_000, 1, "down", second), (550_000, 1, "up", second)]);
    c.wait_still();
    shoot(&c, &dir, "50-osk-selection", None);
    c.replay_events(&[(600_000, 0, "up", space)]);
}

/// The own lock in the style set (the default with None), and each built-in style.
#[test]
#[ignore = "a scene: tools/scenes.sh"]
fn lock() {
    let Some(dir) = kept() else { return };
    for style in [None, Some("a"), Some("b"), Some("c"), Some("d"), Some("e")] {
        let config = style.map_or("version = 1\n".to_owned(), |s| {
            format!("version = 1\n[lock]\nstyle = \"{s}\"\n")
        });
        let c = Compositor::new(PORTRAIT)
            .envs(&[("SUBLINE_TEST_PASSWORD", Path::new(PASSWORD))])
            .config(&config)
            .start();
        if let Some(style) = style {
            wait_for("the style read", || {
                (c.state().power.style == style).then_some(())
            });
        }
        c.action(Action::Lock);
        wait_for("the lock shown", || {
            Some(c.state())
                .filter(|s| s.locked && s.power.lock == "locked" && !s.power.texts.is_empty())
        });
        shoot(
            &c,
            &dir,
            &format!("14-lock-{}", style.unwrap_or("default")),
            None,
        );
        if style.is_none() {
            c.configure("version = 1\n[appearance]\nlook = \"dots\"\n");
            c.tap((0.5, 0.45));
            wait_for("the password keyboard", || c.state().osk.then_some(()));
            shoot(&c, &dir, "14-unlock", None);
        }
    }
}

#[test]
#[ignore = "a scene: tools/scenes.sh"]
fn greeter() {
    let Some(dir) = kept() else { return };
    let me = String::from_utf8(Command::new("id").arg("-un").output().unwrap().stdout).unwrap();
    let me = me.trim();
    // As the session left it, and in the looks whose accent the look's text does not read on.
    for look in [
        None,
        Some("dots"),
        Some("segment"),
        Some("braun"),
        Some("paper"),
    ] {
        let home =
            std::env::temp_dir().join(format!("subline-scenes-greeter-{}", std::process::id()));
        let _ = fs::remove_dir_all(&home);
        let (share, looks) = (home.join("share"), home.join("looks"));
        fs::create_dir_all(share.join("wayland-sessions")).unwrap();
        fs::create_dir_all(&looks).unwrap();
        for name in ["subline", "other"] {
            fs::write(
                share.join(format!("wayland-sessions/{name}.desktop")),
                format!("[Desktop Entry]\nName={name}\nExec={name}-session\n"),
            )
            .unwrap();
        }
        if let Some(look) = look {
            let state = home.join(".local/state/subline");
            fs::create_dir_all(&state).unwrap();
            fs::write(state.join("greeter"), format!("{me}\n")).unwrap();
            fs::write(
                looks.join(format!("{me}.toml")),
                format!("base = \"{look}\"\n"),
            )
            .unwrap();
        }
        // A greetd that takes the connection and is never asked anything.
        let sock = home.join("greetd.sock");
        let _greetd = UnixListener::bind(&sock).unwrap();
        let c = Compositor::new(PORTRAIT)
            .args(&["--greeter"])
            .envs(&[
                ("GREETD_SOCK", &sock),
                ("HOME", &home),
                ("XDG_DATA_DIRS", &share),
                ("SUBLINE_SHARED_LOOKS", &looks),
            ])
            .start();
        wait_for("the keyboard up", || c.state().osk.then_some(()));
        let name = look.map_or("15-greeter".to_owned(), |look| format!("15-greeter-{look}"));
        shoot(&c, &dir, &name, None);
        if look.is_some() {
            // A tap on the session row opens the picker.
            let rest = c.screenshot();
            let (w, h) = (rest.width as f64, rest.height as f64);
            (28..48)
                .step_by(2)
                .find(|percent| {
                    c.tap(c.at_px((w / 2.0, h * *percent as f64 / 100.0)));
                    c.wait_still();
                    !c.screenshot().same(&rest)
                })
                .expect("the sessions' list");
            shoot(&c, &dir, &format!("{name}-sessions"), None);
        }
        drop(c);
        let _ = fs::remove_dir_all(&home);
    }
}

#[test]
#[ignore = "a scene: tools/scenes.sh"]
fn capture() {
    let Some(dir) = kept() else { return };
    let c = Compositor::start(PORTRAIT);
    let w = c.open("test.a", BLUE);
    drawn(&c, &[&w]);
    c.action(Action::Screenshot);
    wait_for("capture mode", || c.state().capture);
    shoot(&c, &dir, "16-capture", None);
}

#[test]
#[ignore = "a scene: tools/scenes.sh"]
fn picker() {
    let Some(dir) = kept() else { return };
    let c = Compositor::start(PORTRAIT);
    let w = c.open("test.a", 0xff3366cc);
    drawn(&c, &[&w]);
    c.action(Action::PickColor);
    wait_for("the picker's picture", || {
        c.state().picker.filter(|p| p.ready)
    });
    shoot(&c, &dir, "17-picker", None);
}

#[test]
#[ignore = "a scene: tools/scenes.sh"]
fn switcher() {
    let Some(dir) = kept() else { return };
    let c = Compositor::start(PORTRAIT);
    let a = in_cell(&c, -1, "test.a", RED);
    let b = in_cell(&c, 0, "test.b", GREEN);
    let d = in_cell(&c, 1, "test.c", BLUE);
    c.wait_still();
    drawn(&c, &[&a, &b, &d]);
    const ALT: u32 = 56;
    const TAB: u32 = 15;
    c.key_set(ALT, true);
    c.key_once(TAB);
    wait_for("the strip", || c.state().switcher);
    shoot(&c, &dir, "18-switcher", None);
    c.key_set(ALT, false);
}

#[test]
#[ignore = "a scene: tools/scenes.sh"]
fn drawer() {
    let Some(dir) = kept() else { return };
    let c = Compositor::start(PORTRAIT);
    let a = c.open("test.a", RED);
    let b = c.open("test.b", BLUE);
    c.action(Action::SendToDrawer);
    let n = wait_for("the tile in a drawer", || {
        c.state()
            .drawers
            .into_iter()
            .find(|d| d.window.as_ref().and_then(|w| w.app_id.as_deref()) == Some("test.b"))
    })
    .drawer;
    c.wait_still();
    c.send(Request::Drawer(n));
    wait_for("the drawer out", || {
        c.state()
            .drawers
            .into_iter()
            .find(|d| d.drawer == n && d.open)
    });
    c.wait_still();
    drawn(&c, &[&a, &b]);
    shoot(&c, &dir, "19-drawer", None);
}

#[test]
#[ignore = "a scene: tools/scenes.sh"]
fn pip() {
    let Some(dir) = kept() else { return };
    let c = Compositor::start(PORTRAIT);
    let a = c.open("test.a", RED);
    // Chromium's video window as it shows on the tablet.
    let p = TestWindow::open_spec(
        &c.wayland,
        "",
        BLUE,
        Spec {
            title: Some("Picture in picture".into()),
            min: Some((284, 160)),
            max: Some((1216, 761)),
            ..Default::default()
        },
    );
    wait_for("floating", || {
        c.state().pip.into_iter().find(|p| p.size != [0, 0])
    });
    c.wait_still();
    drawn(&c, &[&a, &p]);
    shoot(&c, &dir, "20-pip", None);
}

#[test]
#[ignore = "a scene: tools/scenes.sh"]
fn empty_cell() {
    let Some(dir) = kept() else { return };
    let c = Compositor::start(PORTRAIT);
    let _a = in_cell(&c, 0, "test.a", RED);
    c.wait_still();
    let full = c.cell();
    c.send(Request::cell(1, 0));
    wait_for("the empty cell", || (c.cell() != full).then_some(()));
    shoot(&c, &dir, "21-empty-cell", None);
}

#[test]
#[ignore = "a scene: tools/scenes.sh"]
fn two_displays() {
    let Some(dir) = kept() else { return };
    let c = Compositor::start("1520x952,1280x720");
    let a = c.open("test.a", RED);
    drawn(&c, &[&a]);
    shoot(&c, &dir, "22-two-displays", None);
    shoot(&c, &dir, "22-two-displays-second", Some("headless-2"));
}

#[test]
#[ignore = "a scene: tools/scenes.sh"]
fn rotated_panel() {
    let Some(dir) = kept() else { return };
    let c = Compositor::start(PORTRAIT);
    let a = c.open("test.a", RED);
    c.send(Request::Sensor("left-up".into()));
    wait_for("turned", || {
        (c.outputs().outputs[0].transform == "90").then_some(())
    });
    c.wait_still();
    drawn(&c, &[&a]);
    c.action(Action::Notifications);
    wait_for("the panel", || c.state().notifications.then_some(()));
    shoot(&c, &dir, "23-rotated-panel", None);
}

/// Holds `at` until the long press fires, then lifts there.
fn hold(c: &Compositor, at: (f64, f64)) {
    c.replay_events(&[(0, 0, "down", at)]);
    c.wait_held();
    c.replay_events(&[(700_000, 0, "up", at)]);
}

/// The middle of `rect`, from the display's corner in pixels.
fn middle(c: &Compositor, rect: [i32; 4]) -> (f64, f64) {
    c.at_px((
        rect[0] as f64 + rect[2] as f64 / 2.0,
        rect[1] as f64 + rect[3] as f64 / 2.0,
    ))
}

#[test]
#[ignore = "a scene: tools/scenes.sh"]
fn home_menu() {
    let Some(dir) = kept() else { return };
    let c = Compositor::start(PORTRAIT);
    let apps = c.data_home().join("applications");
    fs::create_dir_all(&apps).unwrap();
    fs::write(
        apps.join("test.menu.desktop"),
        "[Desktop Entry]\nType=Application\nName=AAA Menu\nExec=true\nActions=new;\n[Desktop Action new]\nName=New Thing\nExec=true\n",
    )
    .unwrap();
    wait_for("home", || (c.state().view == View::Home).then_some(()));
    let rect = wait_for("the app", || match c.send(Request::HomeApps) {
        Response::HomeApps(apps) => apps
            .into_iter()
            .find(|a| a.id == "test.menu")
            .map(|a| a.rect),
        _ => None,
    });
    c.wait_still();
    hold(&c, middle(&c, rect));
    wait_for("the menu", || match c.send(Request::HomeMenu) {
        Response::HomeMenu(rows) => (!rows.is_empty()).then_some(()),
        _ => None,
    });
    shoot(&c, &dir, "24-home-menu", None);
}

#[test]
#[ignore = "a scene: tools/scenes.sh"]
fn overview_menu() {
    let Some(dir) = kept() else { return };
    let (c, _w) = two_cells();
    c.action(Action::Overview);
    wait_for("the overview", || {
        (c.state().view == View::Overview).then_some(())
    });
    c.wait_still();
    let chip = wait_for("the grid's button", || {
        c.state()
            .overview_hits
            .into_iter()
            .find(|h| h.name == "grid:1")
    });
    hold(&c, middle(&c, chip.rect));
    wait_for("the menu", || {
        c.state()
            .overview_hits
            .iter()
            .any(|h| h.name.starts_with("menu:"))
            .then_some(())
    });
    shoot(&c, &dir, "25-overview-menu", None);
}

#[test]
#[ignore = "a scene: tools/scenes.sh"]
fn osk_menu() {
    let Some(dir) = kept() else { return };
    let (c, _w) = keyboard_up("version = 1\n[keyboard]\nstyle_portrait = \"mobile\"\n");
    hold(&c, keys::mobile(keys::Layer::Hangul, "한/영"));
    wait_for("the menu", || {
        (!c.state().osk_menu.is_empty()).then_some(())
    });
    shoot(&c, &dir, "26-osk-menu", None);
}

/// The pointer to `at` (logical) and the wheel turned `dy`.
fn wheel_at(c: &Compositor, at: (f64, f64), dy: f64) {
    let [x, y] = c.outputs().pointer;
    c.pointer_by(at.0 - x, at.1 - y);
    c.send(Request::PointerAxis { dx: 0.0, dy });
}

#[test]
#[ignore = "a scene: tools/scenes.sh"]
fn notes_scrolled() {
    let Some(dir) = kept() else { return };
    let bus = Bus::start();
    let c = Compositor::on_bus(&bus);
    wait_for("the notification server", || {
        bus.gdbus("GetServerInformation", &[])
    });
    for i in 0..20 {
        bus.notify_as(&format!("App{i}"), 0, &format!("Note {i}"), "body", "[]");
    }
    wait_for("listed", || {
        (c.state().notification_list.len() == 20).then_some(())
    });
    c.action(Action::Notifications);
    wait_for("the panel", || c.state().notifications.then_some(()));
    c.wait_still();
    wheel_at(&c, (476.0, 760.0), 300.0);
    shoot(&c, &dir, "27-notes-scrolled", None);
    wheel_at(&c, (476.0, 760.0), -300.0);
    c.wait_still();
    for i in 0..4 {
        bus.notify_as("Mail", 0, &format!("Message {i}"), "body", "[]");
    }
    wait_for("stacked", || {
        (c.state().notification_list.len() == 24).then_some(())
    });
    shoot(&c, &dir, "27-notes-stacked", None);
}

#[test]
#[ignore = "a scene: tools/scenes.sh"]
fn home_scrolled() {
    let Some(dir) = kept() else { return };
    let c = Compositor::start(PORTRAIT);
    let apps = c.data_home().join("applications");
    fs::create_dir_all(&apps).unwrap();
    for i in 0..80 {
        fs::write(
            apps.join(format!("test.w{i:02}.desktop")),
            format!("[Desktop Entry]\nType=Application\nName=WWW {i:02}\nExec=true\n"),
        )
        .unwrap();
    }
    wait_for("home", || (c.state().view == View::Home).then_some(()));
    wait_for("the apps", || match c.send(Request::HomeApps) {
        Response::HomeApps(apps) => apps.iter().any(|a| a.id == "test.w01").then_some(()),
        _ => None,
    });
    c.wait_still();
    wheel_at(&c, (476.0, 760.0), 360.0);
    shoot(&c, &dir, "28-home-scrolled", None);
}

#[test]
#[ignore = "a scene: tools/scenes.sh"]
fn control_scrolled() {
    let Some(dir) = kept() else { return };
    let c = Compositor::new("800x480")
        .config("version = 1\n[appearance]\ntext_scale = 1.5\n")
        .start();
    c.action(Action::ControlCenter);
    c.wait_still();
    let state = c.cc();
    let [max, _] = state.scroll;
    assert!(max > 0, "the body is too tall");
    let r = state.rect;
    let at = ((r[0] + r[2] / 2) as f64, (r[1] + r[3] / 2) as f64);
    wheel_at(&c, at, (max / 2) as f64);
    wait_for("scrolled", || (c.cc().scroll[1] > 0).then_some(()));
    shoot(&c, &dir, "29-control-scrolled", None);
}

/// A finger from `from` to `to` (as fractions of the display), from `t0`, not let go.
fn moved(c: &Compositor, t0: u64, from: (f64, f64), to: (f64, f64)) {
    let events: Vec<_> = common::drag(from, to, 320)
        .into_iter()
        .skip(1)
        .map(|(t, x, y)| (t0 + t, 0, "motion", (x, y)))
        .collect();
    c.replay_events(&events);
}

#[test]
#[ignore = "a scene: tools/scenes.sh"]
fn tile_lifted() {
    let Some(dir) = kept() else { return };
    let c = Compositor::start(PORTRAIT);
    let a = c.open("test.a", RED);
    let b = c.open("test.b", BLUE);
    drawn(&c, &[&a, &b]);
    c.replay_events(&[(0, 0, "down", (0.49, 0.5))]);
    c.wait_held();
    moved(&c, 700_000, (0.49, 0.5), (0.7, 0.6));
    shoot(&c, &dir, "30-tile-lifted", None);
}

#[test]
#[ignore = "a scene: tools/scenes.sh"]
fn capture_drawn() {
    let Some(dir) = kept() else { return };
    let c = Compositor::start(PORTRAIT);
    let w = c.open("test.a", BLUE);
    drawn(&c, &[&w]);
    c.action(Action::Screenshot);
    wait_for("capture mode", || c.state().capture);
    c.replay_events(&[(0, 0, "down", (0.2, 0.3))]);
    moved(&c, 0, (0.2, 0.3), (0.6, 0.55));
    shoot(&c, &dir, "31-capture-drawn", None);
}

#[test]
#[ignore = "a scene: tools/scenes.sh"]
fn chooser() {
    let Some(dir) = kept() else { return };
    let c = Compositor::start(PORTRAIT);
    let w = c.open("test.a", GREEN);
    drawn(&c, &[&w]);
    let mut asker = Command::new(env!("CARGO_BIN_EXE_subline"))
        .args(["msg", "choose-share"])
        .env(subline_ipc::SOCKET_ENV, &c.ipc)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .spawn()
        .unwrap();
    wait_for("the chooser up", || {
        c.state().chooser.filter(|s| s.shown == 1000)
    });
    shoot(&c, &dir, "32-chooser", None);
    asker.kill().unwrap();
    asker.wait().unwrap();
}

#[test]
#[ignore = "a scene: tools/scenes.sh"]
fn seam_dragged() {
    let Some(dir) = kept() else { return };
    let c = Compositor::start("1520x952");
    let a = c.open("test.a", RED);
    let b = c.open("test.b", BLUE);
    drawn(&c, &[&a, &b]);
    c.replay_events(&[(0, 0, "down", (0.5, 0.5))]);
    moved(&c, 16_000, (0.5, 0.5), (0.62, 0.5));
    shoot(&c, &dir, "33-seam-dragged", None);
}

#[test]
#[ignore = "a scene: tools/scenes.sh"]
fn picker_shown() {
    let Some(dir) = kept() else { return };
    let c = Compositor::new(PORTRAIT)
        .config("version = 1\n[picker]\nresult = \"show\"\n")
        .start();
    let w = c.open("test.a", 0xff3366cc);
    drawn(&c, &[&w]);
    c.action(Action::PickColor);
    wait_for("the picker's picture", || {
        c.state().picker.filter(|p| p.ready)
    });
    c.tap(c.at_px((300.0, 600.0)));
    wait_for("the result", || {
        c.state().picker.filter(|p| !p.rows.is_empty())
    });
    shoot(&c, &dir, "34-picker-shown", None);
}

#[test]
#[ignore = "a scene: tools/scenes.sh"]
fn launch_card() {
    let Some(dir) = kept() else { return };
    let c = Compositor::start(PORTRAIT);
    let a = c.open("test.a", RED);
    drawn(&c, &[&a]);
    c.action(Action::Home);
    wait_for("home", || (c.state().view == View::Home).then_some(()));
    let rect = wait_for("the app", || match c.send(Request::HomeApps) {
        Response::HomeApps(apps) => apps.into_iter().find(|a| a.id == "app-00").map(|a| a.rect),
        _ => None,
    });
    c.wait_still();
    c.tap(middle(&c, rect));
    wait_for("the card's tile", || {
        let state = c.state();
        (state.view == View::Cell && state.current_cell().tiles.iter().any(|t| t.coming))
            .then_some(())
    });
    shoot(&c, &dir, "35-launch-card", None);
}

#[test]
#[ignore = "a scene: tools/scenes.sh"]
fn input_pad() {
    let Some(dir) = kept() else { return };
    let c = Compositor::start("1280x800");
    c.send(Request::OutputAdd {
        size: [1920, 1080],
        scale: None,
    });
    wait_for("the monitor", || {
        (c.outputs().outputs.len() == 2).then_some(())
    });
    c.send(Request::InputPad(true));
    wait_for("the input pad", || c.state().input_pad);
    wait_for("the keyboard up on the pad", || c.state().osk.then_some(()));
    shoot(&c, &dir, "36-input-pad", None);
}

#[test]
#[ignore = "a scene: tools/scenes.sh"]
fn home_window() {
    let Some(dir) = kept() else { return };
    let c = Compositor::new(PORTRAIT)
        .config("version = 1\n[home]\nstyle = \"window\"\n")
        .start();
    let w = c.open("test.a", RED);
    drawn(&c, &[&w]);
    c.action(Action::Home);
    wait_for("home", || (c.state().view == View::Home).then_some(()));
    shoot(&c, &dir, "37-home-window", None);
}

#[test]
#[ignore = "a scene: tools/scenes.sh"]
fn wifi_join() {
    let Some(dir) = kept() else { return };
    let state = std::env::temp_dir().join(format!("subline-scene-join-{}", std::process::id()));
    let _ = fs::remove_dir_all(&state);
    let system = services::System::start(&state);
    let tools = system.tools();
    let envs: Vec<(&str, &Path)> = tools.iter().map(|(k, v)| (*k, v.as_path())).collect();
    let c = Compositor::new(PORTRAIT)
        .args(&["--system-services"])
        .envs(&envs)
        .start();
    c.action(Action::ControlCenter);
    c.wait_still();
    wait_for("NetworkManager read", || {
        c.cc()
            .tiles
            .into_iter()
            .find(|t| t.name == "wifi" && t.text == "Home")
    });
    c.cc_hold("tile:wifi");
    wait_for("the detail", || {
        (c.cc().detail.as_deref() == Some("wifi")).then_some(())
    });
    c.wait_still();
    wait_for("the networks", || {
        c.cc().rows.into_iter().find(|r| r.name == "Neighbour")
    });
    c.cc_tap("row:Neighbour");
    wait_for("the card", || c.state().join);
    wait_for("the keyboard", || c.state().osk.then_some(()));
    shoot(&c, &dir, "38-wifi-join", None);
}

#[test]
#[ignore = "a scene: tools/scenes.sh"]
fn hotspot() {
    let Some(dir) = kept() else { return };
    let state = std::env::temp_dir().join(format!("subline-scene-hotspot-{}", std::process::id()));
    let _ = fs::remove_dir_all(&state);
    let system = services::System::start_with(
        &state,
        services::Hotspot {
            ap: true,
            saved: true,
            ..Default::default()
        },
    );
    let tools = system.tools();
    let envs: Vec<(&str, &Path)> = tools.iter().map(|(k, v)| (*k, v.as_path())).collect();
    let c = Compositor::new(PORTRAIT)
        .args(&["--system-services"])
        .envs(&envs)
        .start();
    c.action(Action::ControlCenter);
    c.wait_still();
    wait_for("NetworkManager read", || {
        c.cc().tiles.into_iter().find(|t| t.name == "hotspot")
    });
    wait_for("the microphone's tile, which comes before it", || {
        c.cc().tiles.into_iter().find(|t| t.name == "microphone")
    });
    c.cc_hold("tile:hotspot");
    wait_for("the detail, as saved", || {
        c.cc().rows.into_iter().find(|r| r.kind == "qr")
    });
    shoot(&c, &dir, "39-hotspot-detail", None);
    c.cc_tap("switch");
    wait_for("the card", || c.state().join);
    shoot(&c, &dir, "40-hotspot-confirm", None);
}

#[test]
#[ignore = "a scene: tools/scenes.sh"]
fn main_tile() {
    let Some(dir) = kept() else { return };
    let c = Compositor::start(PORTRAIT);
    let a = c.open("test.a", RED);
    let b = c.open("test.b", BLUE);
    let g = c.open("test.c", GREEN);
    c.action(Action::CycleTileMode);
    drawn(&c, &[&a, &b, &g]);
    shoot(&c, &dir, "41-main-tile", None);
}

#[test]
#[ignore = "a scene: tools/scenes.sh"]
fn gaps() {
    let Some(dir) = kept() else { return };
    let c = Compositor::new(PORTRAIT)
        .config("[tiles]\ngap_mm = 3\nedge_gap_mm = 3\n")
        .start();
    let a = c.open("test.a", RED);
    let b = c.open("test.b", BLUE);
    let g = c.open("test.c", GREEN);
    drawn(&c, &[&a, &b, &g]);
    shoot(&c, &dir, "42-gaps", None);
}

#[test]
#[ignore = "a scene: tools/scenes.sh"]
fn lines_around_tiles() {
    let Some(dir) = kept() else { return };
    let c = Compositor::new(PORTRAIT)
        .config(
            "[tiles]\ngap_mm = 3\nedge_gap_mm = 3\n\
             [focus]\nborder_side = \"outside\"\nunfocused = true\nglow = true\n",
        )
        .start();
    let a = c.open("test.a", RED);
    let b = c.open("test.b", BLUE);
    let g = c.open("test.c", GREEN);
    drawn(&c, &[&a, &b, &g]);
    shoot(&c, &dir, "43-lines-around-tiles", None);
}

/// One pair's difference: pixels where any channel differs, the largest channel difference,
/// and the mean channel difference over every channel of every pixel.
struct Difference {
    pixels: usize,
    max: u8,
    mean: f64,
}

/// The pair compared; where they differ, `new` greyed with the differing pixels in magenta.
fn difference(old: &Shot, new: &Shot) -> (Difference, Option<Vec<u8>>) {
    let mut d = Difference {
        pixels: 0,
        max: 0,
        mean: 0.0,
    };
    let mut marked = Vec::with_capacity(new.rgba.len());
    let mut sum = 0u64;
    for (o, n) in old
        .rgba
        .as_chunks::<4>()
        .0
        .iter()
        .zip(new.rgba.as_chunks::<4>().0.iter())
    {
        let most = o.iter().zip(n).map(|(a, b)| a.abs_diff(*b)).max().unwrap();
        sum += o
            .iter()
            .zip(n)
            .map(|(a, b)| a.abs_diff(*b) as u64)
            .sum::<u64>();
        if most > 0 {
            d.pixels += 1;
            d.max = d.max.max(most);
            marked.extend_from_slice(&[255, 0, 255, 255]);
        } else {
            let grey = ((n[0] as u32 + n[1] as u32 + n[2] as u32) / 3 / 4 + 32) as u8;
            marked.extend_from_slice(&[grey, grey, grey, 255]);
        }
    }
    d.mean = sum as f64 / new.rgba.len().max(1) as f64;
    let marked = (d.pixels > 0).then_some(marked);
    (d, marked)
}

/// Pictures of one size, `width` wide, left to right with a light strip between them.
fn beside(width: usize, pictures: [&[u8]; 3]) -> ((usize, usize), Vec<u8>) {
    const STRIP: usize = 16;
    let height = pictures[0].len() / 4 / width;
    let mut rgba = Vec::with_capacity((width * 3 + STRIP * 2) * height * 4);
    for row in 0..height {
        for (i, picture) in pictures.iter().enumerate() {
            if i > 0 {
                rgba.extend(std::iter::repeat_n(255u8, STRIP * 4));
            }
            rgba.extend_from_slice(&picture[row * width * 4..(row + 1) * width * 4]);
        }
    }
    ((width * 3 + STRIP * 2, height), rgba)
}

fn write_png(path: &Path, (w, h): (usize, usize), rgba: &[u8]) {
    let file = std::io::BufWriter::new(fs::File::create(path).unwrap());
    let mut encoder = png::Encoder::new(file, w as u32, h as u32);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    encoder
        .write_header()
        .unwrap()
        .write_image_data(rgba)
        .unwrap();
}

fn pictures(dir: &Path) -> Vec<String> {
    fs::read_dir(dir)
        .map(|d| {
            d.flatten()
                .filter_map(|e| e.file_name().into_string().ok())
                .filter(|n| n.ends_with(".png"))
                .collect()
        })
        .unwrap_or_default()
}

#[test]
#[ignore = "tools/scenes.sh compares"]
fn compare() {
    let Some(root) = std::env::var_os("SUBLINE_SCENES_COMPARE") else {
        return common::skipped("no SUBLINE_SCENES_COMPARE");
    };
    let root = PathBuf::from(root);
    let (old_dir, new_dir, diff_dir) = (root.join("old"), root.join("new"), root.join("diff"));
    let side_dir = root.join("side");
    fs::create_dir_all(&diff_dir).unwrap();
    fs::create_dir_all(&side_dir).unwrap();
    let mut names = pictures(&old_dir);
    names.extend(pictures(&new_dir));
    names.sort_by_key(|n| (n.replace("-gpu.png", ".png"), n.ends_with("-gpu.png")));
    names.dedup();
    let mut rows = Vec::new();
    let (mut same, mut differ, mut missing) = (0, 0, 0);
    for name in &names {
        let scene = name.trim_end_matches(".png");
        let (old, new) = (old_dir.join(name), new_dir.join(name));
        let row = match (old.exists(), new.exists()) {
            (true, true) => {
                let (o, n) = (Shot::read(&old), Shot::read(&new));
                if (o.width, o.height) != (n.width, n.height) {
                    differ += 1;
                    format!(
                        "| {scene} | {}x{} / {}x{} | size differs | | |",
                        o.width, o.height, n.width, n.height
                    )
                } else {
                    let (d, marked) = difference(&o, &n);
                    if let Some(marked) = marked {
                        differ += 1;
                        write_png(&diff_dir.join(name), (n.width, n.height), &marked);
                        let (size, rgba) = beside(n.width, [&o.rgba, &n.rgba, &marked]);
                        write_png(&side_dir.join(name), size, &rgba);
                    } else {
                        same += 1;
                    }
                    format!(
                        "| {scene} | {}x{} | {}{} | {} | {:.4} |",
                        n.width,
                        n.height,
                        d.pixels,
                        if d.pixels > 0 { " !" } else { "" },
                        d.max,
                        d.mean
                    )
                }
            }
            (o, _) => {
                missing += 1;
                format!(
                    "| {scene} | | missing in {} | | |",
                    if o { "new" } else { "old" }
                )
            }
        };
        rows.push(row);
    }
    let title = std::env::var("SUBLINE_SCENES_TITLE").unwrap_or_else(|_| "scenes".into());
    let summary = format!(
        "{} scenes: {same} the same, {differ} differ, {missing} missing on one side",
        names.len()
    );
    let mut report = format!(
        "# {title}\n\n{summary}\n\nPixels differ where any channel does; max and mean are channel \
         differences (0-255), the mean over every channel of every pixel. diff/ has each \
         differing scene: the new picture greyed, the differing pixels magenta. side/ has the three \
         beside each other: old, new, diff.\n\n\
         | scene | size | differing px | max | mean |\n| --- | --- | --- | --- | --- |\n"
    );
    for row in rows {
        report.push_str(&row);
        report.push('\n');
    }
    fs::write(root.join("report.md"), report).unwrap();
    eprintln!("{summary}");
    assert!(!names.is_empty(), "no pictures in {}", root.display());
    assert_eq!((differ, missing), (0, 0), "{summary}");
}

#[test]
#[ignore = "a scene: tools/scenes.sh"]
fn ssh_menu() {
    let Some(dir) = kept() else { return };
    let state = std::env::temp_dir().join(format!("subline-scene-ssh-{}", std::process::id()));
    let _ = fs::remove_dir_all(&state);
    let system = services::System::start(&state);
    let tools = system.tools();
    let envs: Vec<(&str, &Path)> = tools.iter().map(|(k, v)| (*k, v.as_path())).collect();
    let c = Compositor::new("1280x800")
        .args(&["--system-services"])
        .envs(&envs)
        .start();
    let clock: u64 = common::CLOCK.parse().unwrap();
    for (id, user, host, ago) in [
        ("13", "jh", "192.168.0.5", 1980),
        ("14", "alice", "fe80::1", 86_400 + 600),
    ] {
        system.login(services::Login {
            id,
            user,
            host,
            remote: true,
            since: (clock - ago) * 1_000_000,
        });
    }
    let (x, w) = wait_for("the SSH mark", || {
        c.state().displays[0]
            .top_bar_spots
            .iter()
            .find(|s| s.0 == "ssh")
            .map(|s| (s.1, s.2))
    });
    let [px, py] = c.outputs().pointer;
    c.pointer_by(x as f64 + w as f64 / 2.0 - px, 16.0 - py);
    c.send(Request::PointerButton {
        pressed: true,
        secondary: false,
    });
    c.send(Request::PointerButton {
        pressed: false,
        secondary: false,
    });
    wait_for("the menu", || (c.state().ssh_menu.len() >= 2).then_some(()));
    shoot(&c, &dir, "44-ssh-menu", None);
}

#[test]
#[ignore = "a scene: tools/scenes.sh"]
fn ssh_past() {
    use services::Wtmp;
    let Some(dir) = kept() else { return };
    let c = Compositor::new("1280x800")
        .config("version = 1\n[top_bar]\nssh = \"always\"\n")
        .start();
    let clock: i64 = common::CLOCK.parse().unwrap();
    fs::write(
        c.machine("/var/log/wtmp"),
        services::wtmp(&[
            Wtmp::Login(21, "alice", "fe80::1", clock - 86_400 - 600),
            Wtmp::Logout(21, clock - 86_400 + 4800),
            Wtmp::Login(22, "jh", "192.168.0.5", clock - 7200),
            Wtmp::Logout(22, clock - 7195),
        ]),
    )
    .unwrap();
    let (x, w) = wait_for("the SSH mark", || {
        c.state().displays[0]
            .top_bar_spots
            .iter()
            .find(|s| s.0 == "ssh")
            .map(|s| (s.1, s.2))
    });
    let [px, py] = c.outputs().pointer;
    c.pointer_by(x as f64 + w as f64 / 2.0 - px, 16.0 - py);
    c.click();
    wait_for("the menu", || (c.state().ssh_menu.len() == 2).then_some(()));
    shoot(&c, &dir, "45-ssh-past", None);
}

#[test]
#[ignore = "a scene: tools/scenes.sh"]
fn edge_mode() {
    let Some(dir) = kept() else { return };
    let c = Compositor::start(PORTRAIT);
    let a = c.open("test.a", RED);
    drawn(&c, &[&a]);
    c.action(Action::EdgeMode);
    c.wait_still();
    shoot(&c, &dir, "46-edge-mode", None);
    // Up.
    c.key_once(103);
    c.wait_still();
    shoot(&c, &dir, "47-edge-mode-top", None);
}

#[test]
#[ignore = "a scene: tools/scenes.sh"]
fn drawer_home() {
    let Some(dir) = kept() else { return };
    let c = Compositor::start(PORTRAIT);
    let a = c.open("test.a", RED);
    drawn(&c, &[&a]);
    c.action(Action::ToggleDrawer);
    c.wait_still();
    shoot(&c, &dir, "48-drawer-home", None);
}
