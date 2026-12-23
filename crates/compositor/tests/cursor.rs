//! The cursor's themes: which is drawn, when it moves and when it stops, what apps are told, and
//! the mice that have a theme and buttons of their own.

mod common;

use std::{fs, os::unix::fs::PermissionsExt, path::Path, time::Duration};

use common::{Compositor, Shot, remote::Remote, wait_for};
use subline_ipc::{PerfCommand, View};

const KEY_LEFTMETA: u32 = 125;
const KEY_T: u32 = 20;

const RED: [u8; 3] = [255, 0, 0];
const GREEN: [u8; 3] = [0, 255, 0];
const BLUE: [u8; 3] = [0, 0, 255];

/// A theme of one square: red and green by turns, blue once at rest.
const BLINK: &str = r##"
units = 24
[palette]
r = "#ff0000"
g = "#00ff00"
b = "#0000ff"
[art]
red = """
rrrr
rrrr
rrrr
rrrr
"""
green = """
gggg
gggg
gggg
gggg
"""
blue = """
bbbb
bbbb
bbbb
bbbb
"""
[default]
frames = ["red", "green"]
frame_ms = 100
rest = "blue"
"##;

fn theme(c: &Compositor, name: &str, text: &str) {
    let dir = c.dir().join("subline/cursors").join(name);
    fs::create_dir_all(&dir).unwrap();
    fs::write(dir.join("theme.toml"), text).unwrap();
}

/// The colour just inside the hotspot of a cursor at `at`.
fn colour(shot: &Shot, at: (usize, usize)) -> [u8; 3] {
    shot.pixel((at.0 + 2, at.1 + 2))
}

fn to_the_middle(c: &Compositor) {
    c.pointer_by(-5000.0, -5000.0);
    c.pointer_by(300.0, 300.0);
}

fn frames(c: &Compositor) -> u64 {
    c.perf(PerfCommand::Status)
        .outputs
        .iter()
        .map(|o| o.frames)
        .sum()
}

#[test]
fn a_theme_moves_while_the_pointer_is_used_and_then_nothing_is_drawn() {
    let c = Compositor::start("800x600");
    theme(&c, "blink", BLINK);
    c.configure("version = 1\n[appearance]\ncursor_theme = \"blink\"\n");
    c.perf(PerfCommand::On);
    to_the_middle(&c);
    let mut seen = Vec::new();
    // Kept in use meanwhile: on a loaded machine its 3 seconds may pass between two pictures.
    wait_for("both frames", || {
        c.pointer_by(1.0, 0.0);
        c.pointer_by(-1.0, 0.0);
        let now = colour(&c.screenshot(), (300, 300));
        if !seen.contains(&now) {
            seen.push(now);
        }
        (seen.contains(&RED) && seen.contains(&GREEN)).then_some(())
    });
    wait_for("its rest", || {
        (colour(&c.screenshot(), (300, 300)) == BLUE).then_some(())
    });
    std::thread::sleep(Duration::from_millis(300));
    let before = frames(&c);
    std::thread::sleep(Duration::from_millis(700));
    assert_eq!(frames(&c), before, "at rest nothing is drawn");
    c.pointer_by(1.0, 0.0);
    wait_for("it moves again", || {
        c.pointer_by(1.0, 0.0);
        c.pointer_by(-1.0, 0.0);
        [RED, GREEN]
            .contains(&colour(&c.screenshot(), (301, 300)))
            .then_some(())
    });
}

#[test]
fn with_motion_reduced_it_stands_still() {
    let c = Compositor::start("800x600");
    theme(&c, "blink", BLINK);
    c.configure("version = 1\n[appearance]\ncursor_theme = \"blink\"\nmotion = \"reduced\"\n");
    to_the_middle(&c);
    for _ in 0..12 {
        assert_eq!(colour(&c.screenshot(), (300, 300)), RED);
        std::thread::sleep(Duration::from_millis(40));
    }
}

#[test]
fn a_theme_changed_on_disk_is_read_again_and_a_broken_one_leaves_the_systems() {
    let c = Compositor::start("800x600");
    let still = |colour: &str| {
        format!(
            "[palette]\na = \"{colour}\"\n[art]\nx = \"\"\"\naaaa\naaaa\naaaa\n\"\"\"\n[default]\nframes = \"x\"\n"
        )
    };
    theme(&c, "mine", &still("#00ff00"));
    c.configure("version = 1\n[appearance]\ncursor_theme = \"mine\"\n");
    to_the_middle(&c);
    let shows = |what: &str, is: &dyn Fn([u8; 3]) -> bool| {
        wait_for(what, || is(c.screenshot().pixel((301, 301))).then_some(()));
    };
    shows("the theme", &|p| p == GREEN);
    theme(&c, "mine", &still("#0000ff"));
    shows("the file as it is now", &|p| p == BLUE);
    theme(&c, "mine", "[default]\nframes = \"nothing\"\n");
    shows("the system's", &|p| p != BLUE && p != GREEN);
}

#[test]
fn a_mouse_has_its_own_cursor_and_buttons() {
    let c = Compositor::start("800x600");
    theme(&c, "blink", BLINK);
    let plain = BLINK.replace("frames = [\"red\", \"green\"]", "frames = \"blue\"");
    theme(&c, "plain", &plain);
    c.configure(
        r#"version = 1
[appearance]
cursor_theme = "plain"
[[mouse.devices]]
name = "Virtual Pointer"
cursor = "blink"
buttons = { side = "overview", right = "none" }
"#,
    );
    to_the_middle(&c);
    wait_for("the one for every mouse", || {
        (colour(&c.screenshot(), (300, 300)) == BLUE).then_some(())
    });
    let mut mouse = Remote::connect(&c.wayland, None);
    mouse.to((200, 200), (800, 600));
    wait_for("its own", || {
        mouse.to((200, 200), (800, 600));
        [RED, GREEN]
            .contains(&colour(&c.screenshot(), (200, 200)))
            .then_some(())
    });
    to_the_middle(&c);
    wait_for("the one for every mouse again", || {
        (colour(&c.screenshot(), (300, 300)) == BLUE).then_some(())
    });
    let view = c.state().view;
    assert_ne!(view, View::Overview);
    mouse.press(0x111);
    assert_eq!(c.state().view, view, "the right button does nothing");
    mouse.press(0x113);
    wait_for("the thumb's action", || {
        (c.state().view == View::Overview).then_some(())
    });
}

#[test]
fn apps_are_told_of_the_theme_written_out_for_them() {
    let dir = std::env::temp_dir().join(format!("subline-cursor-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(dir.join("subline")).unwrap();
    let config = dir.join("subline/config.toml");
    let out = dir.join("out");
    let choose = |name: &str| {
        fs::write(
            &config,
            format!(
                "version = 1\n[appearance]\ncursor_theme = \"{name}\"\n[keys.bind]\n\"Mod+T\" = \"spawn:sh -c 'printf %s $XCURSOR_THEME > {}'\"\n",
                out.display()
            ),
        )
        .unwrap();
    };
    choose("cat");
    let (script, log, now) = (
        dir.join("gsettings"),
        dir.join("gsettings.log"),
        dir.join("now"),
    );
    fs::write(&now, "Bibata").unwrap();
    fs::write(
        &script,
        format!(
            "#!/bin/sh\necho \"$@\" >> '{log}'\n[ \"$3\" = cursor-theme ] || exit 1\ncase \"$1\" in get) echo \"'$(cat '{now}')'\";; set) printf %s \"$4\" > '{now}';; esac\nexit 0\n",
            log = log.display(),
            now = now.display()
        ),
    )
    .unwrap();
    fs::set_permissions(&script, fs::Permissions::from_mode(0o755)).unwrap();
    // Where the machine's own path has none of the test's, apps would not find the theme either.
    let data = dir.join("data");
    let icons = data.join("icons");
    let envs: [(&str, &Path); 4] = [
        ("SUBLINE_GSETTINGS", &script),
        ("XDG_CONFIG_HOME", &dir),
        ("XDG_DATA_HOME", &data),
        ("XCURSOR_PATH", &icons),
    ];
    let c = Compositor::new("800x600").envs(&envs).start();
    wait_for("told", || {
        (fs::read_to_string(&now).ok()? == "subline-cat").then_some(())
    });
    let cursors = icons.join("subline-cat/cursors");
    for name in ["default", "left_ptr", "text", "xterm", "wait"] {
        assert_eq!(
            &fs::read(cursors.join(name)).unwrap()[..4],
            b"Xcur",
            "{name}"
        );
    }
    c.keys(&[KEY_LEFTMETA, KEY_T]);
    wait_for("the launched app's", || {
        (fs::read_to_string(&out).ok()? == "subline-cat").then_some(())
    });
    choose("space");
    wait_for("the next one", || {
        (fs::read_to_string(&now).ok()? == "subline-space").then_some(())
    });
    choose("");
    wait_for("handed back", || {
        (fs::read_to_string(&now).ok()? == "Bibata").then_some(())
    });
    let left: Vec<_> = fs::read_dir(&icons)
        .unwrap()
        .map(|e| e.unwrap().file_name().into_string().unwrap())
        .filter(|n| n.starts_with('.'))
        .collect();
    assert!(left.is_empty(), "half-written: {left:?}");
    drop(c);
    let _ = fs::remove_dir_all(&dir);
}
