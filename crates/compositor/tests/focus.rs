mod common;

use std::{
    fs,
    os::unix::fs::PermissionsExt,
    path::{Path, PathBuf},
    sync::atomic::Ordering,
    time::Duration,
};

use common::{Compositor, client::TestWindow, wait_for};
use subline_ipc::{Action, View};

const RED: (u32, [u8; 3]) = (0xffc02020, [0xc0, 0x20, 0x20]);
const BLUE: (u32, [u8; 3]) = (0xff2040c0, [0x20, 0x40, 0xc0]);
const ACCENT: [u8; 3] = [0x35, 0x84, 0xe4];
const MID_Y: usize = 500;

/// A cell split in two: a on the left, b (focused) on the right, each 760 wide.
fn split(config: &str) -> (Compositor, TestWindow, TestWindow) {
    let compositor = Compositor::new("1520x952").config(config).start();
    let a = compositor.open("test.a", RED.0);
    let b = compositor.open("test.b", BLUE.0);
    wait_for("b at half the width", || {
        (b.drawn_width.load(Ordering::Relaxed) == 760).then_some(())
    });
    compositor.wait_still();
    (compositor, a, b)
}

fn all(shot: &common::Shot, color: [u8; 3]) -> Vec<(usize, usize)> {
    (0..1520)
        .flat_map(|x| (40..940).map(move |y| (x, y)))
        .filter(|&p| shot.pixel(p) == color)
        .collect()
}

#[test]
fn one_window_has_no_border_and_a_split_marks_the_focused_tile() {
    let compositor = Compositor::start("1520x952");
    let _a = compositor.open("test.a", RED.0);
    compositor.wait_still();
    let shot = compositor.screenshot();
    for x in [0, 1, 2, 760, 1517, 1519] {
        assert_eq!(
            shot.pixel((x, MID_Y)),
            RED.1,
            "a window alone is left bare ({x})"
        );
    }
    assert_eq!(shot.pixel((760, 33)), RED.1, "nothing along its top");

    let b = compositor.open("test.b", BLUE.0);
    wait_for("b at half the width", || {
        (b.drawn_width.load(Ordering::Relaxed) == 760).then_some(())
    });
    compositor.wait_still();
    let shot = compositor.screenshot();
    for x in [760, 762, 1517, 1519] {
        assert_eq!(
            shot.pixel((x, MID_Y)),
            ACCENT,
            "a line just inside the focused tile ({x})"
        );
    }
    assert_eq!(
        shot.pixel((1100, 33)),
        ACCENT,
        "along its top, under the top bar"
    );
    assert_eq!(shot.pixel((1100, 951)), ACCENT, "and its bottom");
    assert_eq!(shot.pixel((763, MID_Y)), BLUE.1, "three pixels wide");
    assert_eq!(shot.pixel((1100, MID_Y)), BLUE.1);
    for x in [0, 300, 759] {
        assert_eq!(
            shot.pixel((x, MID_Y)),
            RED.1,
            "nothing on the other tile ({x})"
        );
    }

    // Focus moves to a: the line goes with it.
    compositor.tap((0.25, 0.5));
    assert_eq!(compositor.focused_app().as_deref(), Some("test.a"));
    compositor.wait_still();
    let shot = compositor.screenshot();
    for x in [0, 759] {
        assert_eq!(shot.pixel((x, MID_Y)), ACCENT, "now around a ({x})");
    }
    for x in [760, 1519] {
        assert_eq!(shot.pixel((x, MID_Y)), BLUE.1, "and gone from b ({x})");
    }
}

#[test]
fn the_line_slides_over_when_focus_moves() {
    let (compositor, _a, _b) = split("version = 1\n");
    compositor.action(Action::FocusLeft);
    assert_eq!(compositor.focused_app().as_deref(), Some("test.a"));
    let moving = compositor.screenshot();
    let line: Vec<usize> = (0..1520)
        .filter(|&x| moving.pixel((x, MID_Y)) == ACCENT)
        .collect();
    let odd: Vec<(usize, [u8; 3])> = (0..1520)
        .map(|x| (x, moving.pixel((x, MID_Y))))
        .filter(|(_, c)| *c != RED.1 && *c != BLUE.1)
        .collect();
    assert!(
        line.iter().any(|&x| x > 760),
        "it starts from b: {line:?} {odd:?}"
    );
    compositor.wait_still();
    assert_eq!(compositor.screenshot().pixel((0, MID_Y)), ACCENT);
}

#[test]
fn dimming_darkens_the_other_tile_only() {
    let (compositor, _a, _b) = split("version = 1\n[focus]\ndim = true\n");
    let shot = compositor.screenshot();
    let dimmed = RED.1.map(|c| (c as f64 * 0.85).round() as u8);
    assert!(
        common::near(shot.pixel((300, MID_Y)), dimmed, 2),
        "a dimmed by 0.15: {:?}",
        shot.pixel((300, MID_Y))
    );
    assert_eq!(shot.pixel((1100, MID_Y)), BLUE.1, "the focused tile is not");
    assert_eq!(
        shot.pixel((761, MID_Y)),
        ACCENT,
        "the line stays with dimming on"
    );

    compositor.action(Action::Overview);
    compositor.wait_still();
    assert_eq!(compositor.state().view, View::Overview);
    assert!(
        all(&compositor.screenshot(), RED.1).len() > 1000,
        "no dimming in the overview"
    );
}

#[test]
fn dimming_alone_without_a_border() {
    let (compositor, _a, _b) =
        split("version = 1\n[focus]\ndim = true\nborder = false\ndim_strength = 0.5\n");
    let shot = compositor.screenshot();
    assert!(
        common::near(shot.pixel((300, MID_Y)), [0x60, 0x10, 0x10], 2),
        "{:?}",
        shot.pixel((300, MID_Y))
    );
    assert_eq!(shot.pixel((761, MID_Y)), BLUE.1, "no line");
}

#[test]
fn the_overview_shows_the_line_on_the_focused_tile() {
    let (compositor, _a, _b) = split("version = 1\n");
    compositor.action(Action::Overview);
    compositor.wait_still();
    let shot = compositor.screenshot();
    let blue = all(&shot, BLUE.1);
    let (left, right) = (
        blue.iter().map(|p| p.0).min().unwrap(),
        blue.iter().map(|p| p.0).max().unwrap(),
    );
    let y = blue.iter().map(|p| p.1).sum::<usize>() / blue.len();
    assert_eq!(
        shot.pixel((left - 2, y)),
        ACCENT,
        "left of b's content, inside its tile"
    );
    assert_eq!(shot.pixel((right + 2, y)), ACCENT);
    let red: Vec<usize> = (0..1520).filter(|&x| shot.pixel((x, y)) == RED.1).collect();
    assert!(!red.is_empty(), "a in sight");
    assert!(
        !(red[0].saturating_sub(4)..red[0]).any(|x| shot.pixel((x, y)) == ACCENT),
        "none on a"
    );
}

#[test]
fn the_overview_marks_the_focus_on_a_lone_tile_and_on_an_empty_cell() {
    let compositor = Compositor::start("1520x952");
    let _a = compositor.open("test.a", RED.0);
    compositor.wait_still();
    compositor.action(Action::Overview);
    compositor.wait_still();
    let shot = compositor.screenshot();
    let red = all(&shot, RED.1);
    let left = red.iter().map(|p| p.0).min().unwrap();
    let y = red.iter().map(|p| p.1).sum::<usize>() / red.len();
    assert_eq!(
        shot.pixel((left - 2, y)),
        ACCENT,
        "a window alone is marked in the overview"
    );

    // Focus to the empty cell on its right: the line goes there.
    compositor.action(Action::FocusRight);
    compositor.wait_still();
    assert_eq!(compositor.state().view, View::Overview);
    let shot = compositor.screenshot();
    let line = all(&shot, ACCENT);
    assert!(
        line.len() > 100,
        "a line round the empty cell: {}",
        line.len()
    );
    let right = all(&shot, RED.1).iter().map(|p| p.0).max().unwrap();
    assert!(
        line.iter().all(|p| p.0 > right + 2),
        "right of a, none on it"
    );

    compositor.action(Action::Overview);
    compositor.action(Action::Overview);
    compositor.wait_still();
    assert!(
        all(&compositor.screenshot(), ACCENT).is_empty(),
        "out of the overview, an empty cell bears no line"
    );
}

#[test]
fn a_custom_colour_and_the_accent() {
    let (compositor, _a, _b) =
        split("version = 1\n[focus]\nborder_color = \"custom\"\nborder_custom = \"#00ff00\"\n");
    assert_eq!(compositor.screenshot().pixel((761, MID_Y)), [0, 255, 0]);
    drop(compositor);

    let (compositor, _a, _b) = split("version = 1\n[appearance]\naccent = \"orange\"\n");
    assert_eq!(
        compositor.screenshot().pixel((761, MID_Y)),
        [0xed, 0x5b, 0x00],
        "the border follows the accent"
    );
    drop(compositor);

    let (compositor, _a, _b) = split("version = 1\n[focus]\nhighlight = false\n");
    assert_eq!(compositor.screenshot().pixel((761, MID_Y)), BLUE.1, "off");
}

#[test]
fn text_size_cursor_size_and_reduced_motion_are_told_to_apps() {
    let dir = std::env::temp_dir().join(format!("subline-access-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(dir.join("subline")).unwrap();
    let config = dir.join("subline/config.toml");
    fs::write(
        &config,
        "version = 1\n[appearance]\ntext_scale = 1.25\ncursor_size = 48\nmotion = \"reduced\"\n",
    )
    .unwrap();
    let script = fake_gsettings(&dir, "blue");
    let log = dir.join("gsettings.log");
    let read = || fs::read_to_string(&log).unwrap_or_default();
    let envs: [(&str, &Path); 2] = [("SUBLINE_GSETTINGS", &script), ("XDG_CONFIG_HOME", &dir)];
    let compositor = Compositor::new("800x600").envs(&envs).start();
    let i = "set org.gnome.desktop.interface";
    wait_for("told", || {
        (read().contains(&format!("{i} text-scaling-factor 1.25"))
            && read().contains(&format!("{i} cursor-size 48"))
            && read().contains(&format!("{i} enable-animations false")))
        .then_some(())
    });
    fs::write(
        &config,
        "version = 1\n[appearance]\ntext_scale = 1.25\ncursor_size = 32\n",
    )
    .unwrap();
    wait_for("a new size", || {
        read()
            .contains(&format!("{i} cursor-size 32"))
            .then_some(())
    });
    assert!(
        !read().contains(&format!("{i} enable-animations true")),
        "animations are on already: read, not written"
    );
    assert!(
        !read().contains(&format!("{i} accent-color")),
        "the accent is blue already: {}",
        read()
    );
    drop(compositor);
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn the_font_roles_are_told_to_apps_at_the_size_each_has() {
    let dir = std::env::temp_dir().join(format!("subline-app-fonts-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(dir.join("subline")).unwrap();
    let config = dir.join("subline/config.toml");
    fs::write(
        &config,
        "version = 1\n[appearance.fonts]\nsans = \"Inter Display\"\n",
    )
    .unwrap();
    let script = fake_gsettings(&dir, "blue");
    let log = dir.join("gsettings.log");
    let read = || fs::read_to_string(&log).unwrap_or_default();
    let envs: [(&str, &Path); 2] = [("SUBLINE_GSETTINGS", &script), ("XDG_CONFIG_HOME", &dir)];
    let compositor = Compositor::new("800x600").envs(&envs).start();
    let i = "org.gnome.desktop.interface";
    wait_for("the sans told", || {
        (read().contains(&format!("set {i} font-name Inter Display 11"))
            && read().contains(&format!("set {i} document-font-name Inter Display 12")))
        .then_some(())
    });
    assert!(
        !read().contains("monospace-font-name"),
        "a role never named is left alone: {}",
        read()
    );
    fs::write(
        &config,
        "version = 1\n[appearance.fonts]\nmono = \"D2Coding\"\n",
    )
    .unwrap();
    wait_for("the mono told and the sans handed back", || {
        (read().contains(&format!("set {i} monospace-font-name D2Coding 10"))
            && read().contains(&format!("reset {i} font-name"))
            && read().contains(&format!("reset {i} document-font-name")))
        .then_some(())
    });
    let reads = compositor.state().settings_reads;
    fs::write(
        &config,
        "version = 1\n[appearance]\nsync_apps = false\n[appearance.fonts]\nmono = \"Other Mono\"\n",
    )
    .unwrap();
    wait_for("the settings read", || {
        (compositor.state().settings_reads > reads).then_some(())
    });
    fs::write(
        &config,
        "version = 1\n[appearance.fonts]\nmono = \"Third Mono\"\n",
    )
    .unwrap();
    wait_for("told again when on", || {
        read()
            .contains(&format!("set {i} monospace-font-name Third Mono 10"))
            .then_some(())
    });
    assert!(
        !read().contains("Other Mono"),
        "left alone when off: {}",
        read()
    );
    drop(compositor);
    let _ = fs::remove_dir_all(&dir);
}

/// A stand-in for gsettings that logs its arguments and reports `current` as the accent.
fn fake_gsettings(dir: &Path, current: &str) -> PathBuf {
    let script = dir.join("gsettings");
    let log = dir.join("gsettings.log");
    let body = format!(
        "#!/bin/sh\necho \"$@\" >> '{}'\n[ \"$1\" = get ] && case \"$3\" in accent-color) echo \"'{current}'\";; color-scheme) echo \"'prefer-dark'\";; gtk-theme) echo \"'Adwaita-dark'\";; text-scaling-factor) echo 1.0;; cursor-size) echo 24;; enable-animations) echo true;; font-name) echo \"'Cantarell 11'\";; document-font-name) echo \"'Cantarell 12'\";; monospace-font-name) echo \"'Source Code Pro 10'\";; esac\nexit 0\n",
        log.display()
    );
    fs::write(&script, body).unwrap();
    fs::set_permissions(&script, fs::Permissions::from_mode(0o755)).unwrap();
    script
}

#[test]
fn the_accent_and_style_are_told_to_apps_when_they_differ() {
    let dir = std::env::temp_dir().join(format!("subline-accent-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(dir.join("subline")).unwrap();
    let config = dir.join("subline/config.toml");
    fs::write(
        &config,
        "version = 1\n[appearance]\naccent = \"custom\"\naccent_color = \"#e01b24\"\n",
    )
    .unwrap();
    let script = fake_gsettings(&dir, "blue");
    let log = dir.join("gsettings.log");
    let read = || fs::read_to_string(&log).unwrap_or_default();
    let envs: [(&str, &Path); 2] = [("SUBLINE_GSETTINGS", &script), ("XDG_CONFIG_HOME", &dir)];

    let compositor = Compositor::new("800x600").envs(&envs).start();
    wait_for("the accent set", || {
        read()
            .contains("set org.gnome.desktop.interface accent-color red")
            .then_some(())
    });
    fs::write(&config, "version = 1\n[appearance]\naccent = \"custom\"\naccent_color = \"#e01b24\"\ndark = false\n").unwrap();
    wait_for("the light style set", || {
        (read().contains("set org.gnome.desktop.interface color-scheme default")
            && read().contains("set org.gnome.desktop.interface gtk-theme Adwaita"))
        .then_some(())
    });
    fs::write(
        &config,
        "version = 1\n[appearance]\naccent = \"green\"\nsync_apps = false\n",
    )
    .unwrap();
    std::thread::sleep(Duration::from_millis(2500));
    assert!(!read().contains("green"), "left alone when off: {}", read());
    drop(compositor);

    fs::write(&config, "version = 1\n").unwrap();
    fs::remove_file(&log).unwrap();
    let compositor = Compositor::new("800x600").envs(&envs).start();
    wait_for("the accent read", || read().contains("get").then_some(()));
    std::thread::sleep(Duration::from_millis(300));
    assert!(
        !read().contains("set"),
        "already blue: read, not written: {}",
        read()
    );
    drop(compositor);
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn the_lines_width_and_corners_are_settings() {
    let (compositor, _a, _b) = split("version = 1\n[focus]\nborder_width = 6\nborder_radius = 0\n");
    let shot = compositor.screenshot();
    assert_eq!(shot.pixel((765, MID_Y)), ACCENT, "six pixels wide");
    assert_eq!(shot.pixel((766, MID_Y)), BLUE.1);
    assert_eq!(shot.pixel((766, 38)), BLUE.1, "a square inner corner");
    compositor.configure("version = 1\n");
    compositor.wait_still();
    let shot = compositor.screenshot();
    assert_eq!(shot.pixel((763, MID_Y)), BLUE.1, "three again");
    assert_eq!(shot.pixel((764, 36)), ACCENT, "the corner round again");
}

#[test]
fn the_pointer_over_another_tile_leaves_the_keyboard_where_it_is() {
    let (compositor, _a, _b) = split("version = 1\n");
    compositor.pointer_by(-5000.0, -5000.0);
    compositor.pointer_by(1100.0, 400.0);
    compositor.pointer_by(-800.0, 100.0);
    compositor.wait_still();
    assert_eq!(
        compositor.focused_app().as_deref(),
        Some("test.b"),
        "hovering a does not focus it"
    );
}

/// `app`'s tile on the screen: x, y, width, height, under the 32 px top bar.
fn on_screen(compositor: &Compositor, app: &str) -> [usize; 4] {
    let [x, y, w, h] = common::tile_of(&compositor.state(), app)
        .and_then(|t| t.tile)
        .unwrap_or_else(|| panic!("{app}"));
    [x as usize, y as usize + 32, w as usize, h as usize]
}

const OTHER: [u8; 3] = [0x00, 0xff, 0x00];

#[test]
fn with_gaps_the_lines_go_around_the_tiles_and_the_other_tiles_have_theirs() {
    let compositor = Compositor::new("1520x952")
        .config(
            "[tiles]\ngap_mm = 4\nedge_gap_mm = 4\n\
             [focus]\nborder_side = \"outside\"\nunfocused = true\nunfocused_color = \"#00ff00\"\n",
        )
        .start();
    let a = compositor.open("test.a", RED.0);
    let b = compositor.open("test.b", BLUE.0);
    compositor.wait_still();
    a.caught_up();
    b.caught_up();
    let [ax, ay, aw, ah] = on_screen(&compositor, "test.a");
    let [bx, by, bw, bh] = on_screen(&compositor, "test.b");
    assert!(
        bx > ax + aw + 6 && ax >= 3,
        "gaps for the lines: a {ax}+{aw}, b {bx}"
    );
    let shot = compositor.screenshot();
    let y = by + bh / 2;
    for x in [bx, bx + 1, bx + bw - 1] {
        assert_eq!(shot.pixel((x, y)), BLUE.1, "nothing of b is covered ({x})");
    }
    for x in [bx - 1, bx - 3, bx + bw, bx + bw + 2] {
        assert_eq!(
            shot.pixel((x, y)),
            ACCENT,
            "the line around b, three wide ({x})"
        );
    }
    assert_ne!(shot.pixel((bx - 4, y)), ACCENT, "and no wider");
    assert_eq!(shot.pixel((bx + bw / 2, by - 2)), ACCENT, "above it");
    assert_eq!(shot.pixel((bx + bw / 2, by + bh + 1)), ACCENT, "and below");
    assert_ne!(
        shot.pixel((bx - 3, by - 3)),
        ACCENT,
        "the outer corner is rounded off"
    );

    for x in [ax, ax + aw - 1] {
        assert_eq!(shot.pixel((x, y)), RED.1, "nothing of a is covered ({x})");
    }
    for x in [ax - 1, ax - 3, ax + aw, ax + aw + 2] {
        assert_eq!(shot.pixel((x, y)), OTHER, "the other tile's own line ({x})");
    }
    assert_eq!(shot.pixel((ax + aw / 2, ay + ah)), OTHER);

    compositor.action(Action::FocusLeft);
    compositor.wait_still();
    let shot = compositor.screenshot();
    assert_eq!(
        shot.pixel((ax - 2, y)),
        ACCENT,
        "the focus line went over to a"
    );
    assert_eq!(shot.pixel((bx - 2, y)), OTHER, "and b has the other line");
}

#[test]
fn a_line_asked_around_tiles_with_no_gap_for_it_stays_inside() {
    let (compositor, _a, _b) = split("[focus]\nborder_side = \"outside\"\nunfocused = true\n");
    let shot = compositor.screenshot();
    for x in [760, 762, 1517, 1519] {
        assert_eq!(
            shot.pixel((x, MID_Y)),
            ACCENT,
            "inside the focused tile ({x})"
        );
    }
    assert_eq!(shot.pixel((763, MID_Y)), BLUE.1);
    assert_ne!(
        shot.pixel((759, MID_Y)),
        RED.1,
        "the other tile's line, inside it"
    );
    assert_eq!(shot.pixel((756, MID_Y)), RED.1);
}

#[test]
fn the_focused_line_glows_over_the_tile_beside_it() {
    let (compositor, _a, _b) = split("[focus]\nglow = true\nglow_size = 12\n");
    let shot = compositor.screenshot();
    assert_eq!(shot.pixel((760, MID_Y)), ACCENT, "the line itself");
    let near = shot.pixel((759, MID_Y));
    assert!(
        near != RED.1 && near != ACCENT,
        "the line's colour over a beside it, fading: {near:?}"
    );
    let further = shot.pixel((753, MID_Y));
    assert!(
        further[2] < near[2] && further[0] > near[0],
        "fainter further out: {near:?} then {further:?}"
    );
    assert_eq!(shot.pixel((745, MID_Y)), RED.1, "and gone past its size");
    assert_eq!(shot.pixel((1100, MID_Y)), BLUE.1, "none inside the tile");
}
