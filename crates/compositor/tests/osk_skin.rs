//! Keyboard skins: a file's colours and keys over the look's keyboard, chosen for each look, read
//! again when the file changes, and the look's keyboard back when it breaks.

mod common;

use common::{Compositor, client::TestWindow, keys::cell, wait_for};

/// Inside q's key body on the 60% board.
fn q_body() -> (usize, usize) {
    let c = cell(1, 1.5);
    ((c.0 + 12.0) as usize, (c.1 + 8.0) as usize)
}

fn near(a: [u8; 3], b: [u8; 3]) -> bool {
    a.iter().zip(b).all(|(&a, b)| a.abs_diff(b) <= 2)
}

const LOOK_KEY: [u8; 3] = [56, 59, 66];
const MINT_KEY: [u8; 3] = [0x2a, 0x3b, 0x36];

#[test]
fn a_skin_colours_the_keys_for_its_look_and_lets_go_when_broken() {
    let compositor = Compositor::start_configured("952x1520", 0, "version = 1\n");
    let skins = compositor.dir().join("subline/osk-skin");
    std::fs::create_dir_all(&skins).unwrap();
    let mint = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/../../tools/osk-skins/mint.toml")).unwrap();
    std::fs::write(skins.join("mint.toml"), &mint).unwrap();
    let _w = TestWindow::open_typing(&compositor.wayland, "test.typing", 0xff202020);
    wait_for("keyboard up", || compositor.state().osk.then_some(()));
    compositor.wait_still();
    assert!(near(compositor.screenshot().pixel(q_body()), LOOK_KEY), "the look's keys");

    compositor.configure("version = 1\n[look.default]\nkeyboard = \"mint\"\n");
    wait_for("mint keys", || near(compositor.screenshot().pixel(q_body()), MINT_KEY).then_some(()));

    // Chosen for the default look only: the dots look keeps its own keyboard.
    compositor.configure("version = 1\n[appearance]\nlook = \"dots\"\n[look.default]\nkeyboard = \"mint\"\n");
    wait_for("not mint in dots", || (!near(compositor.screenshot().pixel(q_body()), MINT_KEY)).then_some(()));

    compositor.configure("version = 1\n[look.default]\nkeyboard = \"mint\"\n");
    wait_for("mint again", || near(compositor.screenshot().pixel(q_body()), MINT_KEY).then_some(()));
    std::fs::write(skins.join("mint.toml"), format!("{mint}\nsparkle = true\n")).unwrap();
    wait_for("the look's keys again", || near(compositor.screenshot().pixel(q_body()), LOOK_KEY).then_some(()));
}
