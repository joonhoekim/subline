//! A keyboard skin's shaders: drawn on the GPU (the panel by the background's, the keys through
//! the keys'), left out on the CPU, and their time standing still a moment after the last touch
//! unless the skin keeps it running.

mod common;

use std::time::Duration;

use common::{
    Compositor,
    client::TestWindow,
    keys::{cell, letter},
    wait_for,
};
use subline_ipc::PerfCommand;

const RED_KEYS: &str = "precision mediump float;\nvarying vec2 v_texcoord;\nuniform sampler2D tex;\nvoid main() { gl_FragColor = vec4(1.0, 0.0, 0.0, 1.0) * texture2D(tex, v_texcoord).a; }\n";
const GREEN: &str = "precision mediump float;\nvarying vec2 v_texcoord;\nvoid main() { gl_FragColor = vec4(0.0, 1.0, 0.0, 1.0); }\n";
const PULSE: &str = "precision mediump float;\nvarying vec2 v_texcoord;\nuniform sampler2D tex;\nuniform float time;\nvoid main() { gl_FragColor = texture2D(tex, v_texcoord) * (0.75 + 0.25 * sin(time * 6.0)); }\n";

/// A skin folder `name` with `shaders` (file, source) and a `[keyboard.shader]` table, chosen.
fn skin(c: &Compositor, name: &str, table: &str, shaders: &[(&str, &str)]) {
    let dir = c.dir().join("subline/osk-skin").join(name);
    std::fs::create_dir_all(&dir).unwrap();
    for (file, source) in shaders {
        std::fs::write(dir.join(file), source).unwrap();
    }
    std::fs::write(
        dir.join("skin.toml"),
        format!("version = 1\n[keyboard.shader]\n{table}"),
    )
    .unwrap();
    c.configure(&format!("version = 1\n[keyboard]\nskin = \"{name}\"\n"));
}

fn up(c: &Compositor) -> TestWindow {
    let w = TestWindow::open_typing(&c.wayland, "test.typing", 0xff202020);
    wait_for("keyboard up", || c.state().osk.then_some(()));
    c.wait_still();
    w
}

/// Inside q's key body, and between its row and the next, on the 60% board.
fn spots() -> ((usize, usize), (usize, usize)) {
    let q = cell(1, 1.5);
    let gap = cell(2, 1.5);
    (
        ((q.0 + 12.0) as usize, (q.1 + 8.0) as usize),
        ((gap.0 + 12.0) as usize, (gap.1 - 0.5) as usize),
    )
}

fn reddish(p: [u8; 3]) -> bool {
    p[0] > 200 && p[1] < 40 && p[2] < 40
}

fn greenish(p: [u8; 3]) -> bool {
    p[1] > 200 && p[0] < 40 && p[2] < 40
}

#[test]
fn the_gpu_paints_the_panel_and_the_keys_through_the_skins_shaders() {
    let Some(c) = Compositor::new("952x1520").gpu() else {
        return;
    };
    skin(
        &c,
        "loud",
        "background = \"green.glsl\"\nkeys = \"red.glsl\"\n",
        &[("green.glsl", GREEN), ("red.glsl", RED_KEYS)],
    );
    let _w = up(&c);
    let (key, gap) = spots();
    wait_for("red keys over a green panel", || {
        let shot = c.screenshot();
        (reddish(shot.pixel(key)) && greenish(shot.pixel(gap))).then_some(())
    });
}

#[test]
fn the_cpu_draws_the_keyboard_without_them() {
    if Compositor::on_gpu() {
        return common::skipped("the CPU's, under SUBLINE_TEST_GPU");
    }
    let c = Compositor::new("952x1520").config("version = 1\n").start();
    skin(
        &c,
        "loud",
        "background = \"green.glsl\"\nkeys = \"red.glsl\"\n",
        &[("green.glsl", GREEN), ("red.glsl", RED_KEYS)],
    );
    let _w = up(&c);
    std::thread::sleep(Duration::from_millis(1200));
    let (key, gap) = spots();
    let shot = c.screenshot();
    assert!(
        !reddish(shot.pixel(key)) && !greenish(shot.pixel(gap)),
        "as the skin has it, with its panel: {:?} {:?}",
        shot.pixel(key),
        shot.pixel(gap)
    );
}

#[test]
fn a_shaders_time_stands_still_a_moment_after_the_last_touch() {
    let Some(c) = Compositor::new("952x1520").gpu() else {
        return;
    };
    skin(
        &c,
        "pulse",
        "keys = \"pulse.glsl\"\n",
        &[("pulse.glsl", PULSE)],
    );
    let _w = up(&c);
    c.perf(PerfCommand::On);
    let still = c.perf(PerfCommand::Status).frames;
    std::thread::sleep(Duration::from_millis(300));
    assert!(
        c.perf(PerfCommand::Status).frames <= still + 1,
        "no touch, no frames"
    );
    c.tap(letter('q'));
    wait_for("frames while it runs", || {
        (c.perf(PerfCommand::Status).frames >= still + 20).then_some(())
    });
    wait_for("it stands still a second after the touch", || {
        let after = c.perf(PerfCommand::Status).frames;
        std::thread::sleep(Duration::from_millis(400));
        (c.perf(PerfCommand::Status).frames <= after + 1).then_some(())
    });

    skin(
        &c,
        "always",
        "keys = \"pulse.glsl\"\nanimate = \"always\"\n",
        &[("pulse.glsl", PULSE)],
    );
    let now = c.perf(PerfCommand::Status).frames;
    wait_for("frames on and on", || {
        (c.perf(PerfCommand::Status).frames >= now + 30).then_some(())
    });
}
