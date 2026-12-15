//! Headless on the GPU's render node (`--gpu`): skipped where there is none.

mod common;

use std::{sync::atomic::Ordering, time::Duration};

use common::{Compositor, Shot, client::TestWindow, dmabuf::DmabufWindow, wait_for};
use subline_ipc::{Action, PerfCommand, PerfStatus, Request, Response, View};

/// The share of pixels further apart than `tolerance` in some channel.
fn differ(a: &Shot, b: &Shot, tolerance: u8) -> f64 {
    assert_eq!((a.width, a.height), (b.width, b.height));
    let mut off = 0;
    for y in 0..a.height {
        for x in 0..a.width {
            off += usize::from(!common::near(a.pixel((x, y)), b.pixel((x, y)), tolerance));
        }
    }
    off as f64 / (a.width * a.height) as f64
}

#[test]
fn the_gpu_draws_what_the_cpu_draws() {
    let Some(gpu) = Compositor::new("1280x800").gpu() else {
        return;
    };
    let cpu = Compositor::start("1280x800");
    let mut windows = Vec::new();
    for c in [&cpu, &gpu] {
        windows.push(TestWindow::open(&c.wayland, "test.a", 0xff3060c0));
        wait_for("a", || (c.focused_app()? == "test.a").then_some(()));
        windows.push(TestWindow::open(&c.wayland, "test.b", 0xffc06030));
        wait_for("b", || (c.focused_app()? == "test.b").then_some(()));
        c.wait_still();
    }
    let (a, b) = (cpu.screenshot(), gpu.screenshot());
    let off = differ(&a, &b, 3);
    assert!(off < 0.005, "{:.2}% of the pixels differ", off * 100.0);
    let shown = (0..b.height).step_by(8).any(|y| {
        (0..b.width)
            .step_by(8)
            .any(|x| b.pixel((x, y)) == [0xc0, 0x60, 0x30])
    });
    assert!(shown, "the focused window is drawn");
}

#[test]
fn a_dmabuf_window_is_drawn() {
    let Some(compositor) = Compositor::new("1280x800").gpu() else {
        return;
    };
    let protocols = match compositor.send(Request::Version) {
        Response::Version { protocols, .. } => protocols,
        other => panic!("unexpected {other:?}"),
    };
    assert!(protocols.iter().any(|p| p == "zwp_linux_dmabuf_v1"));
    let window = DmabufWindow::open(&compositor.wayland, "test.dmabuf", 0xff20a040, false).unwrap();
    wait_for("the window", || {
        (compositor.focused_app()? == "test.dmabuf").then_some(())
    });
    wait_for("a buffer", || {
        (window.commits.load(Ordering::Relaxed) > 0).then_some(())
    });
    compositor.wait_still();
    assert!(
        !window.failed.load(Ordering::Relaxed),
        "the buffer was taken"
    );
    assert!(common::near(
        compositor.screenshot().pixel((640, 400)),
        [0x20, 0xa0, 0x40],
        1
    ));
}

#[test]
fn a_video_on_the_gpu_draws_every_refresh_and_waits_for_the_gpu() {
    // Late latching tells a window whose frame is too late at the vblank, before its buffer is
    // drawn, so a busy GPU drops buffers by design: a frame for every buffer holds only without.
    let Some(compositor) = Compositor::new("1280x800")
        .config("version = 1\n[display]\nlate_latch = false\n")
        .gpu()
    else {
        return;
    };
    let video = DmabufWindow::open(&compositor.wayland, "test.video", 0xff000000, true).unwrap();
    wait_for("the window", || {
        (compositor.focused_app()? == "test.video").then_some(())
    });
    compositor.wait_still();
    compositor.perf(PerfCommand::On);
    let (before, start) = (
        video.commits.load(Ordering::Relaxed),
        std::time::Instant::now(),
    );
    // Each buffer is drawn, one a refresh at most: as many frames as buffers, never faster than
    // 60 Hz however slowly the machine goes.
    wait_for("sixty buffers", || {
        (video.commits.load(Ordering::Relaxed) >= before + 60).then_some(())
    });
    let status = compositor.perf(PerfCommand::Status);
    let (commits, seconds) = (
        video.commits.load(Ordering::Relaxed) - before,
        start.elapsed().as_secs_f64(),
    );
    assert!(
        status.frames.abs_diff(commits as u64) <= 3,
        "{} frames for {commits} buffers",
        status.frames
    );
    assert!(
        commits as f64 <= seconds * 66.0 + 2.0,
        "{commits} buffers in {seconds:.2} s"
    );
    let path = compositor.dir().join("perf.jsonl");
    compositor.perf(PerfCommand::Dump { path: path.clone() });
    let frames: Vec<serde_json::Value> = std::fs::read_to_string(&path)
        .unwrap()
        .lines()
        .map(|l| serde_json::from_str(l).unwrap())
        .collect();
    assert!(
        frames
            .iter()
            .filter(|f| f["queued"] == true)
            .all(|f| f["submit_us"].is_u64()),
        "a frame drawn waits for the GPU"
    );
    assert!(!video.failed.load(Ordering::Relaxed));
}

#[test]
fn a_screen_shader_runs_on_the_gpu() {
    let dir = std::env::temp_dir().join(format!("subline-test-shader-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let shader = dir.join("invert.frag");
    std::fs::write(&shader, "precision mediump float;\nvarying vec2 v_texcoord;\nuniform sampler2D tex;\nvoid main() {\n    vec4 c = texture2D(tex, v_texcoord);\n    gl_FragColor = vec4(1.0 - c.rgb, 1.0);\n}\n").unwrap();
    let config = format!(
        "version = 1\n[shaders]\nchain = [\"{}\"]\n",
        shader.display()
    );
    let Some(compositor) = Compositor::new("1280x800").config(&config).gpu() else {
        return;
    };
    let _window = TestWindow::open(&compositor.wayland, "test.a", 0xff3060c0);
    wait_for("a", || {
        (compositor.focused_app()? == "test.a").then_some(())
    });
    compositor.wait_still();
    // A screenshot is taken before the shader; the screen shows it after.
    wait_for("the window", || {
        (compositor.screenshot().pixel((640, 400)) == [0x30, 0x60, 0xc0]).then_some(())
    });
    wait_for("the shader", || {
        common::near(compositor.shown().pixel((640, 400)), [0xcf, 0x9f, 0x3f], 1).then_some(())
    });
    let _ = std::fs::remove_dir_all(&dir);
}

/// Shaders in a chain run in turn, each on the one before's picture, the right way up; a knob
/// turned in the settings is the value the shader runs with.
#[test]
fn a_chain_of_shaders_runs_in_turn_with_its_knobs() {
    let dir = std::env::temp_dir().join(format!("subline-test-chain-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let head = "precision mediump float;\nvarying vec2 v_texcoord;\nuniform sampler2D tex;\n";
    let invert = dir.join("invert.frag");
    std::fs::write(&invert, format!("{head}void main() {{ vec4 c = texture2D(tex, v_texcoord); gl_FragColor = vec4(1.0 - c.rgb, 1.0); }}\n")).unwrap();
    // Red over the top half (v_texcoord is y up), as strong as the knob says.
    let top = dir.join("top.frag");
    std::fs::write(&top, format!("// top.frag — the top half red\n#define RED 1.0 // @0..1 how red\n{head}void main() {{ vec4 c = texture2D(tex, v_texcoord); gl_FragColor = v_texcoord.y > 0.5 ? vec4(RED, 0.0, 0.0, 1.0) : c; }}\n")).unwrap();
    let config = |red: &str| {
        format!(
            "version = 1\n[shaders]\nchain = [\"{}\", \"{}\"]\n[shaders.values.\"{}\"]\nRED = {red}\n",
            invert.display(),
            top.display(),
            top.display()
        )
    };
    let Some(compositor) = Compositor::new("1280x800").config(&config("1.0")).gpu() else {
        return;
    };
    let _window = TestWindow::open(&compositor.wayland, "test.a", 0xff3060c0);
    wait_for("a", || {
        (compositor.focused_app()? == "test.a").then_some(())
    });
    compositor.wait_still();
    wait_for("the top red", || {
        common::near(compositor.shown().pixel((640, 200)), [0xff, 0, 0], 1).then_some(())
    });
    wait_for("the bottom inverted by the first", || {
        common::near(compositor.shown().pixel((640, 600)), [0xcf, 0x9f, 0x3f], 1).then_some(())
    });
    compositor.configure(&config("0.5"));
    wait_for("the knob", || {
        common::near(compositor.shown().pixel((640, 200)), [0x80, 0, 0], 2).then_some(())
    });

    // One that does not compile is left out, and the others still run; the IPC says why.
    let broken = dir.join("broken.frag");
    std::fs::write(
        &broken,
        format!("{head}void main() {{ gl_FragColor = nothing; }}\n"),
    )
    .unwrap();
    compositor.configure(&format!(
        "version = 1\n[shaders]\nchain = [\"{}\", \"{}\", \"missing\"]\n",
        broken.display(),
        invert.display()
    ));
    wait_for("the rest", || {
        common::near(compositor.shown().pixel((640, 600)), [0xcf, 0x9f, 0x3f], 1).then_some(())
    });
    let states = wait_for("the states", || match compositor.send(Request::Shaders) {
        Response::Shaders(s) if s.len() == 3 && s[0].error.is_some() => Some(s),
        _ => None,
    });
    assert_eq!(
        (states[1].error.as_deref(), states[2].name.as_str()),
        (None, "missing")
    );
    assert!(states[2].error.is_some(), "a missing file says so");
    let _ = std::fs::remove_dir_all(&dir);
}

/// While the cell view rests a shader is told of the tiles: where each is, its app's mark and the
/// focused one, so one shader can treat tiles apart.
#[test]
fn a_shader_is_told_of_the_tiles_their_marks_and_the_focus() {
    let dir = std::env::temp_dir().join(format!("subline-test-tiles-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let shader = dir.join("tiles.frag");
    std::fs::write(&shader, "precision mediump float;
varying vec2 v_texcoord;
uniform sampler2D tex;
uniform int subline_tile_count;
uniform vec4 subline_focus;
uniform vec4 subline_tiles[16];
uniform vec2 subline_tile_marks[16];
bool inside(vec4 r) { return all(greaterThanEqual(v_texcoord, r.xy)) && all(lessThan(v_texcoord, r.xy + r.zw)); }
void main() {
    vec4 c = texture2D(tex, v_texcoord);
    for (int i = 0; i < 16; i++) {
        if (i < subline_tile_count && inside(subline_tiles[i]) && subline_tile_marks[i].x == 1.0) { c = vec4(0.0, 1.0, 0.0, 1.0); }
    }
    if (subline_tile_count > 0 && !inside(subline_focus) && c.g < 0.9) { c = vec4(1.0, 0.0, 0.0, 1.0); }
    gl_FragColor = c;
}
").unwrap();
    let config = format!(
        "version = 1\n[focus]\nborder = false\n[shaders]\nchain = [\"{}\"]\nmarks = [\"test.marked\"]\n",
        shader.display()
    );
    let Some(compositor) = Compositor::new("1280x800").config(&config).gpu() else {
        return;
    };
    let _a = TestWindow::open(&compositor.wayland, "test.marked", 0xff3060c0);
    wait_for("a", || {
        (compositor.focused_app()? == "test.marked").then_some(())
    });
    let _b = TestWindow::open(&compositor.wayland, "test.b", 0xffc06030);
    wait_for("b", || {
        (compositor.focused_app()? == "test.b").then_some(())
    });
    compositor.wait_still();
    let at = |x, y| compositor.shown().pixel((x, y));
    let tiles = [compositor.state().current_cell()]
        .iter()
        .flat_map(|w| w.tiles.iter())
        .filter_map(|c| {
            c.tile
                .map(|t| (c.window.app_id.clone().unwrap_or_default(), t))
        })
        .collect::<Vec<_>>();
    let centre = |app: &str| {
        tiles
            .iter()
            .find(|(a, _)| a == app)
            .map(|(_, t)| ((t[0] + t[2] / 2) as usize, (t[1] + t[3] / 2) as usize))
            .unwrap()
    };
    let (marked, focused) = (centre("test.marked"), centre("test.b"));
    wait_for("the marked tile green", || {
        common::near(at(marked.0, marked.1), [0, 0xff, 0], 1).then_some(())
    });
    assert!(
        common::near(at(focused.0, focused.1), [0xc0, 0x60, 0x30], 1),
        "the focused one as it is: {:?}",
        at(focused.0, focused.1)
    );
    assert!(
        common::near(at(640, 10), [0xff, 0, 0], 1),
        "outside the focus and the marks, red: {:?}",
        at(640, 10)
    );
    let _ = std::fs::remove_dir_all(&dir);
}

/// Ctrl+Alt+Shift+Esc sets the user's shader aside and brings it back, locked or not; so does
/// the action. The lock is drawn without it unless `display.shader_lock`.
#[test]
fn the_emergency_key_toggles_the_screen_shader() {
    const CTRL: u32 = 29;
    const ALT: u32 = 56;
    const SHIFT: u32 = 42;
    const ESC: u32 = 1;
    let dir =
        std::env::temp_dir().join(format!("subline-test-shader-aside-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let shader = dir.join("invert.frag");
    std::fs::write(&shader, "precision mediump float;\nvarying vec2 v_texcoord;\nuniform sampler2D tex;\nvoid main() {\n    vec4 c = texture2D(tex, v_texcoord);\n    gl_FragColor = vec4(1.0 - c.rgb, 1.0);\n}\n").unwrap();
    let config = format!(
        "version = 1\n[shaders]\nchain = [\"{}\"]\n",
        shader.display()
    );
    let Some(compositor) = Compositor::new("1280x800").config(&config).gpu() else {
        return;
    };
    let _window = TestWindow::open(&compositor.wayland, "test.a", 0xff3060c0);
    wait_for("a", || {
        (compositor.focused_app()? == "test.a").then_some(())
    });
    compositor.wait_still();
    let at = (640, 400);
    let inverted = [0xcf, 0x9f, 0x3f];
    wait_for("the shader", || {
        common::near(compositor.shown().pixel(at), inverted, 1).then_some(())
    });
    let chord = || {
        for code in [CTRL, ALT, SHIFT, ESC] {
            compositor.send(Request::Key {
                code,
                pressed: true,
            });
        }
        for code in [ESC, SHIFT, ALT, CTRL] {
            compositor.send(Request::Key {
                code,
                pressed: false,
            });
        }
    };
    chord();
    assert_eq!(compositor.state().osd.as_deref(), Some("shaders"));
    wait_for("the shader set aside", || {
        common::near(compositor.shown().pixel(at), [0x30, 0x60, 0xc0], 1).then_some(())
    });
    assert_eq!(
        compositor.focused_app().as_deref(),
        Some("test.a"),
        "the key is not the app's"
    );
    chord();
    wait_for("the shader back", || {
        common::near(compositor.shown().pixel(at), inverted, 1).then_some(())
    });
    compositor.send(Request::action(Action::ToggleShaders));
    wait_for("set aside by the action", || {
        common::near(compositor.shown().pixel(at), [0x30, 0x60, 0xc0], 1).then_some(())
    });
    assert!(
        compositor.config_text().contains("on = false"),
        "kept in the file: {}",
        compositor.config_text()
    );
    compositor.send(Request::action(Action::ToggleShaders));
    wait_for("back by the action", || {
        common::near(compositor.shown().pixel(at), inverted, 1).then_some(())
    });
    assert!(
        !compositor.config_text().contains("on = false"),
        "back to the default"
    );
    compositor.configure(&format!("{config}on = false\n"));
    wait_for("set aside by the file", || {
        common::near(compositor.shown().pixel(at), [0x30, 0x60, 0xc0], 1).then_some(())
    });
    compositor.configure(&config);
    wait_for("back by the file", || {
        common::near(compositor.shown().pixel(at), inverted, 1).then_some(())
    });
    compositor.send(Request::action(Action::Lock));
    wait_for("locked", || compositor.state().locked.then_some(()));
    compositor.wait_still();
    let through = |c: [u8; 3]| c.map(|v| 255 - v);
    wait_for("the lock without the shader", || {
        common::near(
            compositor.shown().pixel(at),
            compositor.screenshot().pixel(at),
            2,
        )
        .then_some(())
    });
    compositor.configure(&format!("{config}[display]\nshader_lock = true\n"));
    wait_for("the lock through the shader", || {
        common::near(
            compositor.shown().pixel(at),
            through(compositor.screenshot().pixel(at)),
            2,
        )
        .then_some(())
    });
    chord();
    wait_for("set aside on the lock", || {
        common::near(
            compositor.shown().pixel(at),
            compositor.screenshot().pixel(at),
            2,
        )
        .then_some(())
    });
    let _ = std::fs::remove_dir_all(&dir);
}

/// Control center's tile sets the shader aside and back; it is there only while one is set.
#[test]
fn control_centers_tile_toggles_the_screen_shader() {
    let dir = std::env::temp_dir().join(format!("subline-test-shader-tile-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let shader = dir.join("invert.frag");
    std::fs::write(&shader, "precision mediump float;\nvarying vec2 v_texcoord;\nuniform sampler2D tex;\nvoid main() {\n    vec4 c = texture2D(tex, v_texcoord);\n    gl_FragColor = vec4(1.0 - c.rgb, 1.0);\n}\n").unwrap();
    let Some(compositor) = Compositor::new("1280x800").gpu() else {
        return;
    };
    let tile = || {
        compositor
            .state()
            .control?
            .tiles
            .into_iter()
            .find(|t| t.name == "screen_shader")
            .map(|t| t.on)
    };
    compositor.send(Request::action(Action::ControlCenter));
    compositor.wait_still();
    assert_eq!(tile(), None, "no shader, no tile");
    compositor.configure(&format!(
        "version = 1\n[shaders]\nchain = [\"{}\"]\n",
        shader.display()
    ));
    wait_for("the tile", || (tile() == Some(Some(true))).then_some(()));
    compositor.wait_still();
    let at = (40, 760);
    let through = |c: [u8; 3]| c.map(|v| 255 - v);
    wait_for("the shader", || {
        common::near(
            compositor.shown().pixel(at),
            through(compositor.screenshot().pixel(at)),
            2,
        )
        .then_some(())
    });
    compositor.cc_tap("tile:screen_shader");
    wait_for("the tile off", || {
        (tile() == Some(Some(false))).then_some(())
    });
    assert_eq!(compositor.state().osd, None, "the tile says it itself");
    compositor.wait_still();
    wait_for("set aside", || {
        common::near(
            compositor.shown().pixel(at),
            compositor.screenshot().pixel(at),
            2,
        )
        .then_some(())
    });
    compositor.cc_tap("tile:screen_shader");
    wait_for("the tile on", || (tile() == Some(Some(true))).then_some(()));
    compositor.wait_still();
    wait_for("back", || {
        common::near(
            compositor.shown().pixel(at),
            through(compositor.screenshot().pixel(at)),
            2,
        )
        .then_some(())
    });
    let _ = std::fs::remove_dir_all(&dir);
}

/// The tile's long press lists the presets; one tapped is put on, and the tile stays while a
/// preset waits, with no shader named.
#[test]
fn control_centers_tile_holds_the_shader_presets() {
    let dir = std::env::temp_dir().join(format!(
        "subline-test-shader-presets-{}",
        std::process::id()
    ));
    std::fs::create_dir_all(&dir).unwrap();
    let shader = dir.join("invert.frag");
    std::fs::write(&shader, "precision mediump float;\nvarying vec2 v_texcoord;\nuniform sampler2D tex;\nvoid main() {\n    vec4 c = texture2D(tex, v_texcoord);\n    gl_FragColor = vec4(1.0 - c.rgb, 1.0);\n}\n").unwrap();
    let path = shader.display();
    let config = format!(
        "version = 1\n[shaders]\non = false\nchain = [\"{path}\"]\n[shaders.presets.inverted]\nchain = [\"{path}\"]\n[shaders.presets.plain]\nchain = []\n"
    );
    let Some(compositor) = Compositor::new("1280x800").config(&config).gpu() else {
        return;
    };
    let tile = || {
        compositor
            .state()
            .control?
            .tiles
            .into_iter()
            .find(|t| t.name == "screen_shader")
            .map(|t| t.on)
    };
    let on = |name: &str| {
        compositor
            .state()
            .control?
            .rows
            .into_iter()
            .find(|r| r.name == name)
            .map(|r| r.on)
    };
    compositor.send(Request::action(Action::ControlCenter));
    wait_for("the tile", || (tile() == Some(Some(false))).then_some(()));
    compositor.wait_still();
    compositor.cc_hold("tile:screen_shader");
    wait_for("the presets", || {
        (compositor.state().control?.detail? == "shaders").then_some(())
    });
    compositor.wait_still();
    assert_eq!(
        (on("inverted"), on("plain")),
        (Some(true), Some(false)),
        "the shaders now are preset inverted's"
    );
    compositor.cc_tap("row:plain");
    wait_for("plain put on", || (on("plain") == Some(true)).then_some(()));
    assert!(
        !compositor.config_text().contains("on = false"),
        "a preset picked turns the shaders on"
    );
    assert_eq!(
        tile(),
        Some(None),
        "no shader named, a preset to pick: the tile stays"
    );
    compositor.cc_tap("row:inverted");
    wait_for("inverted put on", || {
        (tile() == Some(Some(true))).then_some(())
    });
    let _ = std::fs::remove_dir_all(&dir);
}

/// A glass look's panel shows the window under it through its tint on the GPU; the CPU draws
/// the look's fallback, which hides it.
#[test]
fn a_glass_panel_shows_what_is_under_it_and_falls_back_without_the_gpu() {
    let config = "version = 1\n[appearance]\nlook = \"glass\"\n";
    let Some(gpu) = Compositor::new("1280x800").config(config).gpu() else {
        return;
    };
    let cpu = Compositor::new("1280x800").config(config).start();
    let mut windows = Vec::new();
    let mut seen = Vec::new();
    for c in [&gpu, &cpu] {
        windows.push(TestWindow::open(&c.wayland, "test.a", 0xff3060c0));
        wait_for("a", || (c.focused_app()? == "test.a").then_some(()));
        c.send(Request::action(Action::ControlCenter));
        c.wait_still();
        let [x, y, _, h] = wait_for("control center", || c.state().control).rect;
        let at = ((x + 6) as usize, (y + h / 2) as usize);
        seen.push(if std::ptr::eq(c, &gpu) {
            c.shown().pixel(at)
        } else {
            c.screenshot().pixel(at)
        });
    }
    let (glass, plain) = (seen[0], seen[1]);
    assert!(
        glass[2] > 90 && glass[2] > glass[0] + 40,
        "the blue window shows through the glass: {glass:?}"
    );
    // Under SUBLINE_TEST_GPU the "CPU" one draws on the GPU too, with its glass.
    if !Compositor::on_gpu() {
        assert!(plain[2] < 70, "the fallback (veil) hides it: {plain:?}");
    }
    let [x, y, _, h] = gpu.state().control.unwrap().rect;
    gpu.configure(&format!("{config}[look.glass]\nopacity = 0.95\n"));
    gpu.wait_still();
    let dark = gpu.shown().pixel(((x + 6) as usize, (y + h / 2) as usize));
    assert!(
        dark[2] + 40 < glass[2],
        "turned up, its colour covers the window: {dark:?} from {glass:?}"
    );
}

/// At scale 2 the glass is the panel's shape: its far corner is cut round like the near one,
/// and the window shows there untouched.
#[test]
fn a_glass_panel_keeps_its_shape_at_scale_2() {
    let config = "version = 1\n[appearance]\nlook = \"glass\"\n";
    let Some(c) = Compositor::new("1280x800@2").config(config).gpu() else {
        return;
    };
    let _window = TestWindow::open(&c.wayland, "test.a", 0xff3060c0);
    wait_for("a", || (c.focused_app()? == "test.a").then_some(()));
    c.send(Request::action(Action::ControlCenter));
    c.wait_still();
    let [x, y, w, h] = wait_for("control center", || c.state().control).rect;
    let shot = c.shown();
    let at = |px: i32, py: i32| shot.pixel(((px * 2) as usize, (py * 2) as usize));
    let window = [0x30, 0x60, 0xc0];
    assert_eq!(at(x + 1, y + 1), window, "the near corner is cut");
    assert_eq!(at(x + w - 2, y + h - 2), window, "so is the far one");
    assert_ne!(
        at(x + w - 12, y + h / 2),
        window,
        "inside the far edge is glass"
    );
}

/// What `c` (0..255) shows as through the colour the knobs ask for.
#[test]
fn a_screen_shader_that_reads_the_time_keeps_drawing() {
    let dir = std::env::temp_dir().join(format!("subline-test-time-shader-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let shader = dir.join("pulse.frag");
    std::fs::write(&shader, "precision mediump float;\nvarying vec2 v_texcoord;\nuniform sampler2D tex;\nuniform float time;\nvoid main() {\n    vec4 c = texture2D(tex, v_texcoord);\n    gl_FragColor = vec4(c.rgb * (0.75 + 0.25 * sin(time)), 1.0);\n}\n").unwrap();
    let config = format!(
        "version = 1\n[shaders]\nchain = [\"{}\"]\n",
        shader.display()
    );
    let Some(compositor) = Compositor::new("1280x800").config(&config).gpu() else {
        return;
    };
    compositor.perf(PerfCommand::On);
    wait_for("frames with nothing else moving", || {
        (compositor.perf(PerfCommand::Status).frames >= 30).then_some(())
    });
    let _ = std::fs::remove_dir_all(&dir);
}

/// A shader that names the time behind a knob at 0 does not keep the display drawing; the knob
/// turned up, it does.
#[test]
fn a_shader_whose_motion_knob_is_at_zero_stands_still() {
    let dir =
        std::env::temp_dir().join(format!("subline-test-still-shader-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let shader = dir.join("wave.frag");
    std::fs::write(&shader, "#define SPEED 0.0 // @0..2 !motion\nprecision mediump float;\nvarying vec2 v_texcoord;\nuniform sampler2D tex;\nuniform float time;\nvoid main() {\n    float k = SPEED > 0.0 ? sin(time * SPEED) : 0.0;\n    gl_FragColor = vec4(texture2D(tex, v_texcoord).rgb * (0.75 + 0.25 * k), 1.0);\n}\n").unwrap();
    let config = |speed: &str| {
        format!(
            "version = 1\n[shaders]\nchain = [\"{}\"]\n[shaders.values.\"{}\"]\nSPEED = {speed}\n",
            shader.display(),
            shader.display()
        )
    };
    let Some(compositor) = Compositor::new("1280x800").config(&config("0.0")).gpu() else {
        return;
    };
    let compositor = &compositor;
    let animated = |want: bool| {
        move || match compositor.send(Request::Shaders) {
            Response::Shaders(s)
                if s.len() == 1 && s[0].error.is_none() && s[0].animated == want =>
            {
                Some(())
            }
            _ => None,
        }
    };
    wait_for("still with the knob at 0", animated(false));
    compositor.configure(&config("1.0"));
    wait_for("drawing on with the knob up", animated(true));
    compositor.perf(PerfCommand::On);
    wait_for("frames with nothing else moving", || {
        (compositor.perf(PerfCommand::Status).frames >= 30).then_some(())
    });
    compositor.configure(&config("0.0"));
    wait_for("still again", animated(false));
    let _ = std::fs::remove_dir_all(&dir);
}

fn through(grade: &subline_color::Grade, c: [u8; 3]) -> [u8; 3] {
    grade
        .apply(c.map(|v| v as f64 / 255.0))
        .map(|v| (v * 255.0).round() as u8)
}

#[test]
fn night_light_and_the_filters_go_through_the_shader_on_the_gpu() {
    let config = "version = 1\n[night]\nenabled = true\ntemperature = 3000\n[color]\ngrayscale = true\nfade = 0\n";
    let Some(compositor) = Compositor::new("1280x800").config(config).gpu() else {
        return;
    };
    let _window = TestWindow::open(&compositor.wayland, "test.a", 0xff3060c0);
    wait_for("a", || {
        (compositor.focused_app()? == "test.a").then_some(())
    });
    compositor.wait_still();
    let at = (640, 400);
    wait_for("the window", || {
        (compositor.screenshot().pixel(at) == [0x30, 0x60, 0xc0]).then_some(())
    });
    assert_eq!(
        compositor.state().color.displays[0].path,
        "shader",
        "no CTM here"
    );
    let knobs = |grayscale, invert| subline_color::Knobs {
        night: true,
        kelvin: 3000.0,
        grayscale,
        invert,
        ..Default::default()
    };
    let grade = knobs(true, false).target(subline_color::Clock(0));
    wait_for("a warm gray", || {
        common::near(
            compositor.shown().pixel(at),
            through(&grade, [0x30, 0x60, 0xc0]),
            2,
        )
        .then_some(())
    });

    compositor.configure("version = 1\n[night]\nenabled = true\ntemperature = 3000\n[color]\ninvert = true\nfade = 0\n");
    let grade = knobs(false, true).target(subline_color::Clock(0));
    wait_for("inverted and warm", || {
        common::near(
            compositor.shown().pixel(at),
            through(&grade, [0x30, 0x60, 0xc0]),
            2,
        )
        .then_some(())
    });

    // After the user's shader, in the same pass: its inverse inverted again, warmed.
    let dir = std::env::temp_dir().join(format!("subline-test-tint-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let shader = dir.join("invert.frag");
    std::fs::write(&shader, "precision mediump float;\nvarying vec2 v_texcoord;\nuniform sampler2D tex;\nvoid main() {\n    vec4 c = texture2D(tex, v_texcoord);\n    gl_FragColor = vec4(1.0 - c.rgb, 1.0);\n}\n").unwrap();
    compositor.configure(&format!("version = 1\n[shaders]\nchain = [\"{}\"]\n[night]\nenabled = true\ntemperature = 3000\n[color]\ninvert = true\nfade = 0\n", shader.display()));
    let grade = knobs(false, false).target(subline_color::Clock(0));
    wait_for("the user's, then the colour", || {
        common::near(
            compositor.shown().pixel(at),
            through(&grade, [0x30, 0x60, 0xc0]),
            2,
        )
        .then_some(())
    });

    compositor.configure("version = 1\n");
    wait_for("plain again", || {
        common::near(compositor.shown().pixel(at), [0x30, 0x60, 0xc0], 1).then_some(())
    });
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_white_point_goes_through_the_shader_before_night_light() {
    let Some(compositor) = Compositor::new("1280x800")
        .config("version = 1\n[color]\nfade = 0\n")
        .gpu()
    else {
        return;
    };
    let bright = [0xf0, 0xd0, 0x40];
    let _window = TestWindow::open(&compositor.wayland, "test.a", 0xfff0d040);
    wait_for("a", || {
        (compositor.focused_app()? == "test.a").then_some(())
    });
    compositor.wait_still();
    let at = (640, 400);
    wait_for("the window", || {
        (compositor.screenshot().pixel(at) == bright).then_some(())
    });

    compositor
        .configure("version = 1\n[color]\nfade = 0\n[white_point]\nenabled = true\nlevel = 0.8\n");
    let knobs = subline_color::Knobs {
        white: 0.8,
        ..Default::default()
    };
    let grade = knobs.target(subline_color::Clock(0));
    wait_for("bright channels bent down, the dark one kept", || {
        common::near(compositor.shown().pixel(at), through(&grade, bright), 2).then_some(())
    });
    assert_eq!(compositor.state().color.displays[0].curve, "shader");
    assert_eq!(compositor.shown().pixel(at)[2], 0x40, "below the knee");
    assert_eq!(
        compositor.screenshot().pixel(at),
        bright,
        "a screenshot is the frame before the colour"
    );

    compositor.configure("version = 1\n[color]\nfade = 0\n[night]\nenabled = true\ntemperature = 3000\n[white_point]\nenabled = true\nlevel = 0.8\n");
    let grade = subline_color::Knobs {
        night: true,
        kelvin: 3000.0,
        ..knobs
    }
    .target(subline_color::Clock(0));
    wait_for("then warmed", || {
        common::near(compositor.shown().pixel(at), through(&grade, bright), 2).then_some(())
    });

    compositor.configure("version = 1\n[color]\nfade = 0\ninvert = true\n[white_point]\nenabled = true\nlevel = 0.8\n");
    let grade = subline_color::Knobs {
        invert: true,
        ..knobs
    }
    .target(subline_color::Clock(0));
    wait_for("the inverse bent", || {
        common::near(compositor.shown().pixel(at), through(&grade, bright), 2).then_some(())
    });

    compositor
        .configure("version = 1\n[color]\nfade = 0\n[white_point]\nenabled = true\nlevel = 0.4\n");
    let grade = subline_color::Knobs {
        white: 0.4,
        ..knobs
    }
    .target(subline_color::Clock(0));
    wait_for("below two thirds, the dark channel with the rest", || {
        common::near(compositor.shown().pixel(at), through(&grade, bright), 2).then_some(())
    });
    assert!(compositor.shown().pixel(at)[2] < 0x40);

    compositor.configure("version = 1\n");
    wait_for("plain again", || {
        common::near(compositor.shown().pixel(at), bright, 1).then_some(())
    });
}

/// The buffer, drawn damage by damage over many frames, ends up as a frame drawn whole would.
fn the_buffer_holds_a_whole_frame(compositor: &Compositor) {
    let _windows: Vec<TestWindow> = ["test.a", "test.b", "test.c"]
        .iter()
        .zip([0xff3060c0, 0xffc06030, 0xff30a060])
        .map(|(app, color)| {
            let w = TestWindow::open(&compositor.wayland, app, color);
            wait_for(app, || (compositor.focused_app()? == *app).then_some(()));
            w
        })
        .collect();
    for action in [
        Action::Overview,
        Action::Overview,
        Action::Home,
        Action::Home,
        Action::ToggleDock,
        Action::ToggleDock,
        Action::FocusLeft,
    ] {
        compositor.action(action);
        compositor.wait_still();
    }
    std::thread::sleep(Duration::from_millis(100));
    let off = differ(&compositor.shown(), &compositor.screenshot(), 2);
    assert!(
        off < 0.001,
        "{:.2}% of the pixels differ from a whole frame",
        off * 100.0
    );
}

/// Through a shader that keeps to each pixel only the frame's damage is drawn again: the
/// buffer still ends up as the whole frame through it.
#[test]
fn a_local_shader_draws_only_the_damage_and_holds_a_whole_frame() {
    let dir = std::env::temp_dir().join(format!("subline-test-local-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let shader = dir.join("invert.frag");
    std::fs::write(&shader, "precision mediump float;\nvarying vec2 v_texcoord;\nuniform sampler2D tex;\nvoid main() {\n    vec4 c = texture2D(tex, v_texcoord);\n    gl_FragColor = vec4(1.0 - c.rgb, 1.0);\n}\n").unwrap();
    let config = format!(
        "version = 1\n[shaders]\nchain = [\"{}\"]\n",
        shader.display()
    );
    let Some(compositor) = Compositor::new("1280x800").config(&config).gpu() else {
        return;
    };
    let _windows: Vec<TestWindow> = ["test.a", "test.b", "test.c"]
        .iter()
        .zip([0xff3060c0, 0xffc06030, 0xff30a060])
        .map(|(app, color)| {
            let w = TestWindow::open(&compositor.wayland, app, color);
            wait_for(app, || (compositor.focused_app()? == *app).then_some(()));
            w
        })
        .collect();
    for action in [
        Action::Overview,
        Action::Overview,
        Action::Home,
        Action::Home,
        Action::ToggleDock,
        Action::ToggleDock,
        Action::FocusLeft,
    ] {
        compositor.action(action);
        compositor.wait_still();
    }
    std::thread::sleep(Duration::from_millis(100));
    let (shown, whole) = (compositor.shown(), compositor.screenshot());
    let mut off = 0;
    for y in 0..whole.height {
        for x in 0..whole.width {
            off += usize::from(!common::near(
                shown.pixel((x, y)),
                whole.pixel((x, y)).map(|c| 255 - c),
                2,
            ));
        }
    }
    let off = off as f64 / (whole.width * whole.height) as f64;
    assert!(
        off < 0.001,
        "{:.2}% of the pixels differ from the whole frame inverted",
        off * 100.0
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_cpu_buffer_holds_a_whole_frame() {
    the_buffer_holds_a_whole_frame(&Compositor::start("1280x800"));
}

#[test]
fn the_gpu_buffer_holds_a_whole_frame() {
    let Some(compositor) = Compositor::new("1280x800").gpu() else {
        return;
    };
    the_buffer_holds_a_whole_frame(&compositor);
}

/// Turned a quarter, a screenshot is upright and the buffer stays in the panel's own pixels.
fn a_turned_display(compositor: &Compositor) -> PerfStatus {
    let window = TestWindow::open(&compositor.wayland, "test.a", 0xff3060c0);
    wait_for("a", || {
        (compositor.focused_app()? == "test.a").then_some(())
    });
    compositor.wait_still();
    compositor.perf(PerfCommand::On);
    compositor.send(Request::Sensor("left-up".into()));
    wait_for("turned", || {
        (compositor.outputs().outputs[0].transform == "90").then_some(())
    });
    wait_for("the window drawn at the turned width", || {
        (window.drawn_width.load(Ordering::Relaxed) == 800).then_some(())
    });
    compositor.wait_still();
    let shot = compositor.screenshot();
    assert_eq!((shot.width, shot.height), (800, 1280));
    assert_eq!(
        shot.pixel((400, 700)),
        [0x30, 0x60, 0xc0],
        "the window fills the turned display"
    );
    let shown = compositor.shown();
    assert_eq!((shown.width, shown.height), (1280, 800));
    compositor.perf(PerfCommand::Status)
}

#[test]
fn the_cpu_turns_a_display() {
    a_turned_display(&Compositor::start("1280x800"));
}

#[test]
fn the_gpu_animates_a_turn() {
    let Some(compositor) = Compositor::new("1280x800").gpu() else {
        return;
    };
    let status = a_turned_display(&compositor);
    assert!(
        status.frames >= 10,
        "the turn is drawn frame by frame: {} frames",
        status.frames
    );
}

/// How steeply neighbouring pixels differ, on average: what blur takes away. Squared, as a soft
/// edge differs as much in all as a hard one, only over more pixels.
fn edges(shot: &Shot) -> f64 {
    let mut sum = 0u64;
    for y in 0..shot.height {
        for x in 1..shot.width {
            sum += u64::from(shot.pixel((x, y))[1].abs_diff(shot.pixel((x - 1, y))[1])).pow(2);
        }
    }
    sum as f64 / (shot.width * shot.height) as f64
}

/// A picture of the display's size in black and white stripes 16 pixels wide.
fn stripes(name: &str, (w, h): (u32, u32)) -> std::path::PathBuf {
    let path =
        std::env::temp_dir().join(format!("subline-stripes-{}-{name}.png", std::process::id()));
    let file = std::io::BufWriter::new(std::fs::File::create(&path).unwrap());
    let mut encoder = png::Encoder::new(file, w, h);
    encoder.set_color(png::ColorType::Grayscale);
    let row: Vec<u8> = (0..w)
        .map(|x| if x / 16 % 2 == 0 { 0 } else { 255 })
        .collect();
    let mut writer = encoder.write_header().unwrap();
    writer.write_image_data(&row.repeat(h as usize)).unwrap();
    path
}

/// `lock.blur` blurs the background picture the lock darkens, through the glass's blur on the
/// GPU; the CPU only darkens it, as without the setting.
#[test]
fn the_lock_blurs_its_background_picture_when_asked_and_only_darkens_it_without_the_gpu() {
    let picture = stripes("lock", (952, 1520));
    let config = |blur: bool| {
        format!(
            "version = 1\n[background]\nimage = \"{}\"\n[lock]\nstyle = \"b\"\nblur = {blur}\n",
            picture.display()
        )
    };
    let plain = config(false);
    let Some(gpu) = Compositor::new("952x1520").config(&plain).gpu() else {
        return;
    };
    let cpu = Compositor::new("952x1520").config(&plain).start();
    for c in [&gpu, &cpu] {
        c.action(Action::Lock);
        wait_for("locked", || {
            let s = c.state();
            (s.locked && s.power.lock == "locked").then_some(())
        });
        wait_for("the picture behind the lock", || {
            (edges(&c.shown()) > 300.0).then_some(())
        });
        c.wait_still();
        let sharp = edges(&c.shown());
        c.configure(&config(true));
        c.wait_still();
        let asked = edges(&c.shown());
        if std::ptr::eq(c, &gpu) || Compositor::on_gpu() {
            assert!(asked < sharp * 0.2, "blurred: {asked:.0} from {sharp:.0}");
        } else {
            assert!(
                (asked - sharp).abs() < sharp * 0.01,
                "only darkened: {asked:.0} against {sharp:.0}"
            );
        }
        assert!(c.state().locked);
    }
    let _ = std::fs::remove_file(picture);
}

/// In the overview a window is drawn smaller than it is; `display.sharp_scaling` draws it through
/// the Catmull-Rom filter, which keeps more of its stripes than the linear one.
#[test]
fn a_window_drawn_smaller_keeps_its_edges() {
    let Some(compositor) = Compositor::new("1280x800").gpu() else {
        return;
    };
    let _window = TestWindow::open_spec(
        &compositor.wayland,
        "test.a",
        0xff40ff40,
        common::client::Spec {
            striped: true,
            ..Default::default()
        },
    );
    wait_for("a", || {
        (compositor.focused_app()? == "test.a").then_some(())
    });
    wait_for("the cell view", || {
        (compositor.state().view == View::Cell).then_some(())
    });
    compositor.action(Action::Overview);
    let shot = |sharp: bool| {
        compositor.configure(&format!(
            "[display]\nsharp_scaling = {sharp}\n[overview]\nzoom = 0.85\n"
        ));
        compositor.wait_still();
        assert_eq!(compositor.state().view, View::Overview);
        edges(&compositor.shown())
    };
    let (linear, sharp) = (shot(false), shot(true));
    assert!(
        sharp > linear * 1.03,
        "sharp {sharp:.2} against linear {linear:.2}"
    );
}

/// A photo from capture mode leaves the screen shader out, or takes it as the screen shows it
/// when the settings say so; the IPC screenshot never does.
#[test]
fn a_screenshot_takes_the_screen_shader_when_asked() {
    let dir = std::env::temp_dir().join(format!("subline-test-shot-shader-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let shader = dir.join("invert.frag");
    std::fs::write(&shader, "precision mediump float;\nvarying vec2 v_texcoord;\nuniform sampler2D tex;\nvoid main() {\n    vec4 c = texture2D(tex, v_texcoord);\n    gl_FragColor = vec4(1.0 - c.rgb, 1.0);\n}\n").unwrap();
    let config = |with: bool| {
        format!(
            "version = 1\n[shaders]\nchain = [\"{}\"]\n[capture]\nshader = {with}\n",
            shader.display()
        )
    };
    let Some(compositor) = Compositor::new("1280x800").config(&config(false)).gpu() else {
        return;
    };
    let _window = TestWindow::open(&compositor.wayland, "test.a", 0xff3060c0);
    wait_for("a", || {
        (compositor.focused_app()? == "test.a").then_some(())
    });
    compositor.wait_still();
    wait_for("the shader", || {
        common::near(compositor.shown().pixel((640, 400)), [0xcf, 0x9f, 0x3f], 1).then_some(())
    });
    let photo = |c: &Compositor| {
        let told = c.state().notification_list.len();
        c.send(Request::action(subline_ipc::Action::Screenshot));
        wait_for("capture mode", || c.state().capture);
        c.send(Request::KeyTap { code: 28 });
        wait_for("told", || {
            (c.state().notification_list.len() > told).then_some(())
        });
        common::Shot::decode(&common::clip::read(&c.wayland, "image/png").unwrap())
    };
    assert_eq!(
        photo(&compositor).pixel((640, 400)),
        [0x30, 0x60, 0xc0],
        "without the shader"
    );
    compositor.configure(&config(true));
    assert!(
        common::near(photo(&compositor).pixel((640, 400)), [0xcf, 0x9f, 0x3f], 1),
        "as the screen shows it"
    );
    assert_eq!(
        compositor.screenshot().pixel((640, 400)),
        [0x30, 0x60, 0xc0],
        "the IPC's never"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_colour_picker_takes_the_apps_colour_under_the_screen_shader() {
    let dir =
        std::env::temp_dir().join(format!("subline-test-picker-shader-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let shader = dir.join("invert.frag");
    std::fs::write(&shader, "precision mediump float;\nvarying vec2 v_texcoord;\nuniform sampler2D tex;\nvoid main() {\n    vec4 c = texture2D(tex, v_texcoord);\n    gl_FragColor = vec4(1.0 - c.rgb, 1.0);\n}\n").unwrap();
    let config = format!(
        "version = 1\n[shaders]\nchain = [\"{}\"]\n[capture]\nshader = true\n",
        shader.display()
    );
    let Some(compositor) = Compositor::new("1280x800").config(&config).gpu() else {
        return;
    };
    let _window = TestWindow::open(&compositor.wayland, "test.a", 0xff3060c0);
    wait_for("a", || {
        (compositor.focused_app()? == "test.a").then_some(())
    });
    compositor.wait_still();
    wait_for("the shader", || {
        common::near(compositor.shown().pixel((640, 400)), [0xcf, 0x9f, 0x3f], 1).then_some(())
    });
    compositor.pointer_to((0.5, 0.5));
    compositor.send(Request::action(subline_ipc::Action::PickColor));
    let picker = wait_for("the picker's picture", || {
        compositor.state().picker.filter(|p| p.ready)
    });
    assert_eq!(
        picker.color,
        Some([0x30, 0x60, 0xc0]),
        "the app's colour, whatever capture.shader says"
    );
    wait_for("still shaded on screen", || {
        common::near(compositor.shown().pixel((300, 600)), [0xcf, 0x9f, 0x3f], 1).then_some(())
    });
    let _ = std::fs::remove_dir_all(&dir);
}
