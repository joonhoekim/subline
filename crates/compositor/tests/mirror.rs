mod common;

use common::{Compositor, Shot};
use subline_ipc::{OutputChange, OutputInfo, Request};

fn mirror(name: &str, source: &str) -> OutputChange {
    OutputChange {
        name: name.into(),
        mirror: Some(source.into()),
        ..Default::default()
    }
}

fn info<'a>(outputs: &'a [OutputInfo], name: &str) -> &'a OutputInfo {
    outputs.iter().find(|o| o.name == name).unwrap()
}

/// The displays with a place of their own: those the pointer and windows reach.
fn placed(compositor: &Compositor) -> Vec<String> {
    compositor
        .state()
        .displays
        .into_iter()
        .map(|d| d.output)
        .collect()
}

/// Each grid's number and the display it belongs to.
fn owners(compositor: &Compositor) -> Vec<(usize, String)> {
    compositor
        .state()
        .grids
        .into_iter()
        .map(|g| (g.number, g.display.unwrap_or_default()))
        .collect()
}

/// Pixels of `mirror` that differ from `main` drawn `k` times as large at `at`, over every
/// `step`th pixel of `main`.
fn differing(main: &Shot, mirror: &Shot, k: f64, at: (usize, usize), step: usize) -> usize {
    let mut n = 0;
    for y in (0..main.height).step_by(step) {
        for x in (0..main.width).step_by(step) {
            let (mx, my) = (
                at.0 + (x as f64 * k) as usize,
                at.1 + (y as f64 * k) as usize,
            );
            if mirror.pixel((mx, my)) != main.pixel((x, y)) {
                n += 1;
            }
        }
    }
    n
}

/// The clear color: 0.05 is 12 on the CPU, which truncates, and 13 on a GPU, which rounds.
fn bar(px: [u8; 3]) -> bool {
    px.iter().all(|c| c.abs_diff(12) <= 1)
}

#[test]
fn a_mirror_shows_the_panel_whole_with_bars() {
    let compositor = Compositor::start("1440x1080,1920x1080");
    let _w = compositor.window("test.a");
    let outputs = compositor
        .output_set(vec![mirror("headless-2", "headless")])
        .unwrap();
    let monitor = info(&outputs, "headless-2");
    assert_eq!(monitor.mirror.as_deref(), Some("headless"));
    assert!(monitor.enabled && !monitor.primary);
    assert_eq!(
        monitor.logical,
        info(&outputs, "headless").logical,
        "it lies where the panel does"
    );
    assert_eq!(monitor.mode, [1920, 1080]);
    assert_eq!(
        placed(&compositor),
        ["headless"],
        "no place, grid or shell of its own"
    );

    compositor.wait_still();
    let main = compositor.screenshot();
    let shown = compositor.screenshot_of(Some("headless-2"));
    assert_eq!((shown.width, shown.height), (1920, 1080));
    assert_eq!(shown.pixel((240 + 720, 540)), [128, 128, 128], "the window");
    assert_eq!(
        differing(&main, &shown, 1.0, (240, 0), 1),
        0,
        "the panel pixel for pixel, 240 px in"
    );
    for y in (0..1080).step_by(60) {
        let edges = [
            shown.pixel((0, y)),
            shown.pixel((239, y)),
            shown.pixel((1680, y)),
            shown.pixel((1919, y)),
        ];
        assert!(
            edges.into_iter().all(bar),
            "bars left and right at {y}: {edges:?}"
        );
    }

    compositor.pointer_by(5000.0, 300.0);
    let pointer = compositor.outputs();
    assert_eq!(
        (pointer.pointer, pointer.pointer_output.as_deref()),
        ([1439.0, 300.0], Some("headless")),
        "the pointer stops at the panel's edge"
    );
    compositor.pointer_by(-700.0, 0.0);
    compositor.wait_still();
    let (main, shown) = (
        compositor.screenshot(),
        compositor.screenshot_of(Some("headless-2")),
    );
    assert_eq!(
        differing(&main, &shown, 1.0, (240, 0), 1),
        0,
        "the cursor drawn on both"
    );
}

#[test]
fn a_mirror_of_another_shape_is_scaled_to_fit() {
    let compositor = Compositor::start("960x600,1920x1080");
    let _w = compositor.window("test.a");
    compositor
        .output_set(vec![mirror("headless-2", "headless")])
        .unwrap();
    compositor.wait_still();
    let main = compositor.screenshot();
    let shown = compositor.screenshot_of(Some("headless-2"));
    // 960×600 at 1.8 is 1728×1080: bars of 96 px each side.
    assert!(bar(shown.pixel((95, 540))) && bar(shown.pixel((1824, 540))));
    let samples = (600 / 8) * (960 / 8);
    let off = differing(&main, &shown, 1.8, (96, 0), 8);
    assert!(off * 20 < samples, "{off} of {samples} samples differ");
}

#[test]
fn its_grids_go_like_unplugging_and_come_back() {
    let compositor = Compositor::start("1520x952,1280x720");
    compositor.send(Request::Grid(2));
    let _w = compositor.window("test.m");
    assert_eq!(
        owners(&compositor),
        [(1, "headless".into()), (2, "headless-2".into())]
    );

    compositor
        .output_set(vec![mirror("headless-2", "headless")])
        .unwrap();
    assert_eq!(
        owners(&compositor),
        [(2, "headless".into())],
        "its grid stays in sight on the panel; the panel's empty one goes"
    );
    let file = compositor.remembered_displays();
    assert!(file.contains("mirror = \"subline|headless|0\""), "{file}");

    compositor.send(Request::OutputRemove {
        name: "headless-2".into(),
    });
    compositor.send(Request::OutputAdd {
        size: [1280, 720],
        scale: None,
    });
    let outputs = compositor.outputs().outputs;
    assert_eq!(
        info(&outputs, "headless-2").mirror.as_deref(),
        Some("headless"),
        "plugged in again, it mirrors again"
    );
    assert_eq!(placed(&compositor), ["headless"]);

    let outputs = compositor
        .output_set(vec![mirror("headless-2", "")])
        .unwrap();
    assert_eq!(info(&outputs, "headless-2").mirror, None);
    assert_eq!(
        info(&outputs, "headless-2").logical,
        [1520, 0, 1280, 720],
        "right of the panel again"
    );
    assert_eq!(
        owners(&compositor),
        [(1, "headless".into()), (2, "headless-2".into())],
        "its grid went back"
    );
    assert_eq!(placed(&compositor), ["headless", "headless-2"]);
}

#[test]
fn what_cannot_mirror_is_refused() {
    let compositor = Compositor::start("1520x952,1280x720,1280x720");
    let err = compositor
        .output_set(vec![mirror("headless", "headless-2")])
        .unwrap_err();
    assert!(err.contains("built-in"), "{err}");
    let err = compositor
        .output_set(vec![mirror("headless-2", "headless-2")])
        .unwrap_err();
    assert!(err.contains("itself"), "{err}");
    assert!(
        compositor
            .output_set(vec![mirror("headless-2", "DP-9")])
            .is_err()
    );
    let err = compositor
        .output_set(vec![
            mirror("headless-2", "headless"),
            mirror("headless-3", "headless-2"),
        ])
        .unwrap_err();
    assert!(err.contains("mirrors too"), "{err}");
    assert_eq!(
        placed(&compositor).len(),
        3,
        "nothing changed by what was refused"
    );

    compositor
        .output_set(vec![
            mirror("headless-2", "headless"),
            mirror("headless-3", "headless"),
        ])
        .unwrap();
    assert_eq!(placed(&compositor), ["headless"], "two mirrors of one");
    let err = compositor
        .output_set(vec![OutputChange {
            enabled: Some(false),
            ..mirror("headless", "")
        }])
        .unwrap_err();
    assert!(
        err.contains("mirrors too"),
        "the mirrors' source stays on: {err}"
    );
}

#[test]
fn the_monitor_alone_when_the_panel_is_off() {
    let compositor = Compositor::start("1520x952,1280x720");
    let _w = compositor.window("test.a");
    let outputs = compositor
        .output_set(vec![OutputChange {
            name: "headless".into(),
            enabled: Some(false),
            ..Default::default()
        }])
        .unwrap();
    assert!(!info(&outputs, "headless").enabled);
    assert!(
        info(&outputs, "headless-2").primary,
        "the monitor is the main display"
    );
    assert_eq!(placed(&compositor), ["headless-2"]);
    assert!(
        owners(&compositor).iter().all(|(_, d)| d == "headless-2"),
        "the panel's grid went to the monitor"
    );
    let state = compositor.state();
    assert_eq!(
        state.displays.iter().map(|d| d.grid).collect::<Vec<_>>(),
        [1],
        "the panel's grid stays in sight on the monitor"
    );
    assert_eq!(
        compositor.focused_app().as_deref(),
        Some("test.a"),
        "and the keyboard with it"
    );
    let file = compositor.remembered_displays();
    assert!(file.contains("enabled = false"), "{file}");

    compositor
        .output_set(vec![OutputChange {
            name: "headless".into(),
            enabled: Some(true),
            ..Default::default()
        }])
        .unwrap();
    let grids: Vec<usize> = compositor.state().displays.iter().map(|d| d.grid).collect();
    assert_eq!(
        grids,
        [1, 2],
        "back on, the panel takes its grid back and the monitor shows its own"
    );
    compositor
        .output_set(vec![OutputChange {
            name: "headless".into(),
            enabled: Some(false),
            ..Default::default()
        }])
        .unwrap();

    compositor.send(Request::OutputRemove {
        name: "headless-2".into(),
    });
    assert_eq!(
        placed(&compositor),
        ["headless"],
        "unplugged, the panel comes on"
    );
    compositor.send(Request::OutputAdd {
        size: [1280, 720],
        scale: None,
    });
    assert_eq!(
        placed(&compositor),
        ["headless-2"],
        "plugged in again, the monitor alone"
    );
}
