//! A floating window still belongs to its cell and leaves its space to the tiled windows.

mod common;

use std::process::Command;

use common::{Compositor, at, binary, client::TestWindow, wait_for};
use subline_ipc::{Request, ShellState, TileState};

const MOD: u32 = 125;
const SHIFT: u32 = 42;
const SPACE: u32 = 57;

fn msg(c: &Compositor, args: &[&str]) -> String {
    let output = Command::new(binary())
        .arg("msg")
        .args(args)
        .env(subline_ipc::SOCKET_ENV, &c.ipc)
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "msg {args:?}: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8(output.stdout).unwrap()
}

fn tile(state: &ShellState, id: u64) -> &TileState {
    state
        .current_cell()
        .tiles
        .iter()
        .find(|t| t.window.id == id)
        .unwrap_or_else(|| panic!("no tile {id} in {:?}", state.cell))
}

#[test]
fn a_floating_window_stays_in_its_cell_and_tiles_again() {
    let c = Compositor::start("1520x952");
    let _a = c.open_still("test.a", 0xff336699);
    let a = c.window_id("test.a");
    let full = tile(&c.state(), a).tile.unwrap();
    let window = c.open_still("test.b", 0xff993366);
    let b = c.window_id("test.b");
    let split = c.state();
    assert!(!tile(&split, b).window.floating);
    assert_ne!(tile(&split, a).tile, Some(full));

    msg(&c, &["perform", "toggle-floating"]);
    window.caught_up();
    c.wait_still();
    let floating = c.state();
    assert_eq!(floating.cell, split.cell);
    assert_eq!(floating.focused_window, Some(b));
    assert!(tile(&floating, b).window.floating);
    assert_eq!(tile(&floating, a).tile, Some(full));
    let [x, y, w, h] = tile(&floating, b).tile.unwrap();
    let middle = ((x + w / 2) as usize, (y + h / 2) as usize);
    assert_eq!(c.screenshot().pixel(middle), [0x99, 0x33, 0x66]);

    c.send(Request::cell(1, 0));
    c.wait_still();
    let away = c.state();
    assert_eq!(away.cell, at(1, 0));
    assert!(away.current_cell().tiles.is_empty());
    assert_eq!(
        away.cell_at(split.cell).unwrap().tiles,
        floating.current_cell().tiles
    );
    assert!(away.pip.is_empty());
    let _other = c.open_still("test.other", 0xff22aa44);
    assert_eq!(c.screenshot().pixel(middle), [0x22, 0xaa, 0x44]);

    c.send(Request::cell(split.cell.x, split.cell.y));
    c.wait_still();
    assert_eq!(c.state().focused_window, Some(b));
    c.keys(&[MOD, SHIFT, SPACE]);
    c.wait_still();
    let back = c.state();
    assert_eq!(back.cell, split.cell);
    assert_eq!(back.current_cell().tiles, split.current_cell().tiles);
}

#[test]
fn mod_drags_move_and_resize_the_floating_window() {
    let c = Compositor::start("1520x952");
    let w = c.open_still("test.a", 0xff336699);
    let id = c.window_id("test.a");
    c.keys(&[MOD, SHIFT, SPACE]);
    w.caught_up();
    c.wait_still();
    let rect = || {
        let state = c.state();
        let t = tile(&state, id);
        assert!(t.window.floating);
        t.tile.unwrap()
    };
    let drag = |secondary, x: i32, y: i32, dx, dy| {
        c.pointer_to(c.at_px((x as f64, y as f64)));
        c.key_set(MOD, true);
        c.send(Request::PointerButton {
            pressed: true,
            secondary,
        });
        c.pointer_by(dx, dy);
        c.send(Request::PointerButton {
            pressed: false,
            secondary,
        });
        c.key_set(MOD, false);
        w.caught_up();
        c.wait_still();
    };

    let [x, y, width, height] = rect();
    drag(false, x + width / 2, y + height / 2, 40.0, 24.0);
    assert_eq!(rect(), [x + 40, y + 24, width, height]);
    let [x, y, _, _] = rect();
    drag(true, x + width - 16, y + height - 16, -48.0, -32.0);
    assert_eq!(rect(), [x, y, width - 48, height - 32]);
    assert_eq!(
        w.drawn(),
        ((width - 48) as u32, (height - 32) as u32, false)
    );
    let moved = rect();
    c.keys(&[MOD, SHIFT, SPACE]);
    assert!(!tile(&c.state(), id).window.floating);
    c.keys(&[MOD, SHIFT, SPACE]);
    assert_eq!(rect(), moved);
}

#[test]
fn a_small_window_scales_content_and_pointer_together_and_stays_above_tiles() {
    let c = Compositor::start("1520x952");
    let _a = c.open_still("test.a", 0xff336699);
    let w = TestWindow::open_spec(
        &c.wayland,
        "test.large",
        0xff993366,
        common::client::Spec {
            min: Some((1520, 800)),
            ..Default::default()
        },
    );
    wait_for("large window focused", || {
        (c.focused_app().as_deref() == Some("test.large")).then_some(())
    });
    let id = c.window_id("test.large");
    c.keys(&[MOD, SHIFT, SPACE]);
    w.caught_up();
    c.wait_still();
    let [x, _, width, _] = tile(&c.state(), id).tile.unwrap();
    assert_eq!(w.drawn(), (1520, 800, false));
    c.pointer_to(c.at_px((80.0, 480.0)));
    c.click();
    c.wait_still();
    assert_eq!(c.focused_app().as_deref(), Some("test.a"));
    let px = x + 3 * width / 4;
    assert_eq!(c.screenshot().pixel((px as usize, 480)), [0x99, 0x33, 0x66]);
    c.pointer_to(c.at_px((px as f64, 480.0)));
    wait_for("pointer three quarters across the surface", || {
        ((w.pointer.at.lock().unwrap().0 - 1140.0).abs() < 2.0).then_some(())
    });
    c.click();
    assert_eq!(c.state().focused_window, Some(id));
}

#[test]
fn the_floating_terminal_shortcut_gives_the_new_window_the_keyboard() {
    let c = Compositor::start("1520x952");
    c.configure("[launch]\nterminal = \"true\"\n");
    let _a = c.open_still("test.a", 0xff336699);
    let a = c.window_id("test.a");
    let original = tile(&c.state(), a).tile;
    c.keys(&[MOD, SHIFT, 28]);
    let waiting = c.state();
    let pending = waiting
        .current_cell()
        .tiles
        .iter()
        .find(|t| t.coming)
        .unwrap();
    assert!(pending.window.floating);
    assert_eq!(tile(&waiting, a).tile, original);
    let _b = TestWindow::open(&c.wayland, "test.term", 0xff993366);
    wait_for("the floating terminal gets focus", || {
        (c.focused_app().as_deref() == Some("test.term")).then_some(())
    });
    let state = c.state();
    assert_eq!(state.focused_window, Some(pending.window.id));
    assert!(tile(&state, pending.window.id).window.floating);
    assert_eq!(tile(&state, a).tile, original);
}

#[test]
fn opening_floating_leaves_the_existing_tile_at_its_size() {
    let c = Compositor::start("1520x952");
    let a = c.open_still("test.a", 0xff336699);
    let id = c.window_id("test.a");
    let full = tile(&c.state(), id).tile.unwrap();
    let size = a.drawn();

    let opened = msg(&c, &["open", "spawn:true", "floating"]);
    let b = opened.trim().parse().unwrap();
    let waiting = c.state();
    assert!(tile(&waiting, b).coming);
    assert_eq!(tile(&waiting, id).tile, Some(full));
    a.caught_up();
    assert_eq!(a.drawn(), size);

    let window = TestWindow::open(&c.wayland, "test.b", 0xff993366);
    wait_for("the window in the waiting tile", || {
        (!tile(&c.state(), b).coming).then_some(())
    });
    window.caught_up();
    a.caught_up();
    c.wait_still();
    let state = c.state();
    let t = tile(&state, b);
    assert_eq!(t.window.app_id.as_deref(), Some("test.b"));
    assert!(t.window.floating);
    let [_, _, width, height] = t.tile.unwrap();
    assert!(width > 0 && width < full[2] && height > 0 && height < full[3]);
    assert_eq!(window.drawn(), (width as u32, height as u32, false));
    assert_eq!(tile(&state, id).tile, Some(full));
    assert_eq!(a.drawn(), size);
}
