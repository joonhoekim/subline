//! Keyboard skins: a file's colours and keys over the look's keyboard, chosen for each look, read
//! again when the file changes, and the look's keyboard back when it breaks.

mod common;

use common::{Compositor, client::TestWindow, keys::cell, wait_for};

/// Inside q's key body on the 60% board.
fn q_body() -> (usize, usize) {
    let c = cell(1, 1.5);
    ((c.0 + 12.0) as usize, (c.1 + 8.0) as usize)
}

const LOOK_KEY: [u8; 3] = [56, 59, 66];
const MINT_KEY: [u8; 3] = [0x2a, 0x3b, 0x36];

#[test]
fn a_skin_colours_the_keys_for_its_look_and_lets_go_when_broken() {
    let compositor = Compositor::new("952x1520").config("version = 1\n").start();
    let skins = compositor.dir().join("subline/osk-skin");
    std::fs::create_dir_all(&skins).unwrap();
    let mint = std::fs::read_to_string(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../tools/osk-skins/mint.toml"
    ))
    .unwrap();
    std::fs::write(skins.join("mint.toml"), &mint).unwrap();
    let _w = TestWindow::open_typing(&compositor.wayland, "test.typing", 0xff202020);
    wait_for("keyboard up", || compositor.state().osk.then_some(()));
    compositor.wait_still();
    assert!(
        common::near(compositor.screenshot().pixel(q_body()), LOOK_KEY, 2),
        "the look's keys"
    );

    compositor.configure("version = 1\n[look.default]\nkeyboard = \"mint\"\n");
    wait_for("mint keys", || {
        common::near(compositor.screenshot().pixel(q_body()), MINT_KEY, 2).then_some(())
    });

    // Chosen for the default look only: the dots look keeps its own keyboard.
    compositor.configure(
        "version = 1\n[appearance]\nlook = \"dots\"\n[look.default]\nkeyboard = \"mint\"\n",
    );
    wait_for("not mint in dots", || {
        (!common::near(compositor.screenshot().pixel(q_body()), MINT_KEY, 2)).then_some(())
    });

    compositor.configure("version = 1\n[look.default]\nkeyboard = \"mint\"\n");
    wait_for("mint again", || {
        common::near(compositor.screenshot().pixel(q_body()), MINT_KEY, 2).then_some(())
    });
    std::fs::write(skins.join("mint.toml"), format!("{mint}\nsparkle = true\n")).unwrap();
    wait_for("the look's keys again", || {
        common::near(compositor.screenshot().pixel(q_body()), LOOK_KEY, 2).then_some(())
    });
}
