//! Looks: the shell drawn in another look at once, a look file of one's own read again as it
//! changes, control center's round icons four to a row, and the other built-in looks' colours and
//! parts.

mod common;

use std::fs;

use common::{Compositor, wait_for};
use subline_ipc::Action;

const SIZE: &str = "952x1520";
/// Below home's grid and above the dock: only the backdrop.
const GROUND: (usize, usize) = (476, 1300);
const DEFAULT_GROUND: [u8; 3] = [28, 31, 36];

fn ground(c: &Compositor, want: [u8; 3]) {
    wait_for("the backdrop", || {
        (c.screenshot().pixel(GROUND) == want).then_some(())
    });
}

fn rect(c: &Compositor, name: &str) -> [i32; 4] {
    wait_for(name, || {
        c.state()
            .control?
            .hits
            .into_iter()
            .find(|h| h.name == name)
            .map(|h| h.rect)
    })
}

#[test]
fn the_dots_look_takes_the_shell_at_once() {
    let c = Compositor::new(SIZE).config("version = 1\n").start();
    c.wait_still();
    ground(&c, DEFAULT_GROUND);
    c.configure(
        "version = 1\n[appearance]\nlook = \"dots\"\n[control_center]\nlayout = \"tiles\"\n",
    );
    ground(&c, [0, 0, 0]);

    c.action(Action::ControlCenter);
    c.wait_still();
    // Each tile's dot at its right end: dark style on, rotation lock off.
    let pip = |r: [i32; 4]| ((r[0] + r[2] - 13) as usize, (r[1] + r[3] / 2) as usize);
    let shot = c.screenshot();
    assert_eq!(
        shot.pixel(pip(rect(&c, "tile:dark_style"))),
        [242, 242, 242]
    );
    assert_eq!(
        shot.pixel(pip(rect(&c, "tile:rotation_lock"))),
        [42, 43, 46]
    );
    c.action(Action::ControlCenter);

    c.configure("version = 1\n");
    ground(&c, DEFAULT_GROUND);
}

#[test]
fn the_segment_look_writes_the_top_bar_clock_in_amber_bars() {
    let c = Compositor::new(SIZE)
        .config("version = 1\n[appearance]\nlook = \"segment\"\n")
        .start();
    ground(&c, [0, 0, 0]);
    c.wait_still();
    // The top bar's clock and battery stand at the right of its top rows; only the lit bars are this amber.
    let amber = |p: [u8; 3]| p[0] > 230 && (150..200).contains(&p[1]) && p[2] < 40;
    let shot = c.screenshot();
    let lit = (0..40)
        .flat_map(|y| (shot.width / 2..shot.width).map(move |x| (x, y)))
        .filter(|&p| amber(shot.pixel(p)))
        .count();
    assert!(lit > 20, "{lit} amber pixels in the top bar");
}

#[test]
fn a_look_file_of_ones_own_is_read_again_when_it_changes() {
    let c = Compositor::new(SIZE).config("version = 1\n").start();
    let dir = c.dir().join("subline/look");
    fs::create_dir_all(&dir).unwrap();
    let file = dir.join("night.toml");
    fs::write(&file, "base = \"dots\"\n[colors]\nground = \"#102030\"\n").unwrap();
    c.configure("version = 1\n[appearance]\nlook = \"night\"\n");
    ground(&c, [16, 32, 48]);
    fs::write(&file, "base = \"dots\"\n[colors]\nground = \"#203040\"\n").unwrap();
    ground(&c, [32, 48, 64]);
    fs::write(&file, "base = \"dots\"\n[colors]\nground = \"blue\"\n").unwrap();
    ground(&c, DEFAULT_GROUND);
}

#[test]
fn control_center_icons_go_four_to_a_row_and_a_detail_opens_on_a_long_press() {
    let c = Compositor::new(SIZE)
        .config("version = 1\n[control_center]\nshow_unavailable = true\n")
        .start();
    c.action(Action::ControlCenter);
    c.wait_still();
    let first: Vec<[i32; 4]> = ["wifi", "bluetooth", "airplane", "rotation_lock"]
        .iter()
        .map(|t| rect(&c, &format!("tile:{t}")))
        .collect();
    assert!(
        first.iter().all(|r| r[1] == first[0][1]),
        "one row: {first:?}"
    );
    assert!(
        first.windows(2).all(|w| w[1][0] > w[0][0] + w[0][2]),
        "left to right: {first:?}"
    );
    let keyboard = rect(&c, "tile:keyboard");
    assert!(
        keyboard[1] > first[0][1] && keyboard[0] == first[0][0],
        "the fifth starts the next row"
    );

    c.cc_hold("tile:keyboard");
    wait_for("its detail", || {
        (c.cc().detail.as_deref() == Some("keyboard")).then_some(())
    });
}

/// The control center in `look` with tiles, after the backdrop turned `want`.
fn tiles_in(look: &str, want: [u8; 3]) -> Compositor {
    let c = Compositor::new(SIZE).config("version = 1\n").start();
    c.wait_still();
    c.configure(&format!(
        "version = 1\n[appearance]\nlook = \"{look}\"\n[control_center]\nlayout = \"tiles\"\n"
    ));
    ground(&c, want);
    c.action(Action::ControlCenter);
    c.wait_still();
    c
}

/// Each tile's dot at its right end.
fn pip(r: [i32; 4]) -> (usize, usize) {
    ((r[0] + r[2] - 13) as usize, (r[1] + r[3] / 2) as usize)
}

#[test]
fn the_high_contrast_look_is_white_on_black_with_a_thick_edge() {
    let c = tiles_in("contrast", [0, 0, 0]);
    let panel = wait_for("the panel", || c.state().control.map(|s| s.rect));
    let shot = c.screenshot();
    let (x, y) = (panel[0] as usize, (panel[1] + panel[3] / 2) as usize);
    assert_eq!(
        [
            shot.pixel((x, y)),
            shot.pixel((x + 1, y)),
            shot.pixel((x + 2, y))
        ],
        [[255; 3], [255; 3], [0; 3]],
        "two white columns, then the black panel"
    );
    assert_eq!(
        shot.pixel(pip(rect(&c, "tile:dark_style"))),
        [255, 255, 255]
    );
    assert_eq!(
        shot.pixel(pip(rect(&c, "tile:rotation_lock"))),
        [118, 118, 118]
    );
}

#[test]
fn the_terminal_look_is_green_and_square() {
    let c = tiles_in("terminal", [0, 0, 0]);
    let shot = c.screenshot();
    let tile = rect(&c, "tile:dark_style");
    assert_eq!(shot.pixel(pip(tile)), [51, 255, 102], "the dot on");
    assert_eq!(
        shot.pixel(((tile[0] + 3) as usize, tile[1] as usize)),
        [34, 176, 72],
        "the edge reaches near the corner: a round one would be 12 px off"
    );
}

#[test]
fn the_braun_look_is_warm_grey_with_orange_for_on() {
    let c = tiles_in("braun", [31, 30, 28]);
    let shot = c.screenshot();
    let left = |r: [i32; 4]| ((r[0] + 6) as usize, (r[1] + r[3] / 2) as usize);
    assert_eq!(
        shot.pixel(left(rect(&c, "tile:dark_style"))),
        [255, 106, 19]
    );
    assert_eq!(
        shot.pixel(left(rect(&c, "tile:rotation_lock"))),
        [62, 60, 57]
    );
}

#[test]
fn the_paper_look_is_ink_on_off_white_and_reaches_the_top_bar() {
    let c = tiles_in("paper", [244, 241, 234]);
    let shot = c.screenshot();
    assert_eq!(
        shot.pixel(pip(rect(&c, "tile:dark_style"))),
        [29, 28, 26],
        "the dot on, in ink"
    );
    assert_eq!(
        shot.pixel((476, 4)),
        [233, 229, 220],
        "the top bar's own colour"
    );
}

#[test]
fn the_veil_look_lets_what_is_under_a_panel_show() {
    let c = Compositor::new(SIZE).config("version = 1\n").start();
    c.wait_still();
    c.configure("version = 1\n[appearance]\nlook = \"veil\"\n");
    ground(&c, [28, 31, 36]);
    c.action(Action::ControlCenter);
    c.wait_still();
    let state = c.cc();
    // Inside the panel, away from tiles and text: the panel's colour over the ground.
    let at = (
        (state.rect[0] + 6) as usize,
        (state.rect[1] + state.rect[3] / 2) as usize,
    );
    let (panel, a) = ([0x16, 0x18, 0x1c], 0xe6 as f64 / 255.0);
    let want: Vec<i32> = (0..3)
        .map(|i| (panel[i] as f64 * a + [28, 31, 36][i] as f64 * (1.0 - a)).round() as i32)
        .collect();
    let got = c.screenshot().pixel(at);
    assert!(
        (0..3).all(|i| (got[i] as i32 - want[i]).abs() <= 1),
        "{got:?} is the panel over the ground, {want:?}"
    );
}

#[test]
fn the_dock_handle_takes_a_new_look() {
    let c = Compositor::new(SIZE).config("version = 1\n").start();
    let _a = c.window("test.a");
    c.wait_still();
    let red = |p: [u8; 3]| p[0] > p[1] + 100;
    let handle_red = || {
        let shot = c.screenshot();
        (1400..1520).any(|y| red(shot.pixel((476, y))))
    };
    assert!(!handle_red());
    let dir = c.dir().join("subline/look");
    fs::create_dir_all(&dir).unwrap();
    fs::write(
        dir.join("red.toml"),
        "base = \"default\"\n[colors.dock]\nhandle = \"#ff0000\"\n",
    )
    .unwrap();
    c.configure("version = 1\n[appearance]\nlook = \"red\"\n");
    wait_for("the handle in the look's colour", || {
        handle_red().then_some(())
    });
}
