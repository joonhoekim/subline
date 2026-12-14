mod common;

use std::{fs, sync::atomic::Ordering};

use common::{
    Compositor,
    client::{Ask, Fractional, Spec, TestWindow},
    tile_of, wait_for,
};
use subline_ipc::{OutputChange, OutputInfo, Request};

fn change(name: &str) -> OutputChange {
    OutputChange {
        name: name.into(),
        ..Default::default()
    }
}

fn info<'a>(outputs: &'a [OutputInfo], name: &str) -> &'a OutputInfo {
    outputs.iter().find(|o| o.name == name).unwrap()
}

fn logical(compositor: &Compositor) -> Vec<(String, [i32; 4])> {
    compositor
        .outputs()
        .outputs
        .into_iter()
        .filter(|o| o.enabled)
        .map(|o| (o.name, o.logical))
        .collect()
}

/// The width of the focused display's first tile.
fn tile_width(compositor: &Compositor) -> i32 {
    let state = compositor.state();
    state.current_cell().tiles[0].tile.unwrap()[2]
}

#[test]
fn outputs_list_their_modes() {
    let compositor = Compositor::start("1520x952,1920x1080");
    let outputs = compositor.outputs().outputs;
    let monitor = info(&outputs, "headless-2");
    assert!(monitor.enabled);
    let modes: Vec<([i32; 2], i32, bool)> = monitor
        .modes
        .iter()
        .map(|m| (m.size, m.refresh_mhz, m.preferred))
        .collect();
    assert_eq!(
        modes,
        [
            ([1920, 1080], 60000, true),
            ([1920, 1080], 30000, false),
            ([1920, 1080], 120000, false),
            ([1280, 720], 60000, false)
        ]
    );
    assert_eq!(monitor.transform, "normal");
}

#[test]
fn scale_and_place_change_and_the_windows_follow() {
    let compositor = Compositor::start("1520x952,1280x720");
    compositor.send(Request::grid(2));
    let w = compositor.window("test.m");
    assert_eq!(tile_width(&compositor), 1280);

    let outputs = compositor
        .output_set(vec![OutputChange {
            scale: Some(2.0),
            ..change("headless-2")
        }])
        .unwrap();
    assert_eq!(info(&outputs, "headless-2").logical, [1520, 0, 640, 360]);
    assert_eq!(tile_width(&compositor), 640, "laid out at the new size");
    wait_for("the window drawn at the new size", || {
        (w.drawn_width.load(Ordering::Relaxed) == 640).then_some(())
    });

    compositor
        .output_set(vec![OutputChange {
            position: Some([-640, 100]),
            ..change("headless-2")
        }])
        .unwrap();
    assert_eq!(
        logical(&compositor),
        [
            ("headless".into(), [640, 0, 1520, 952]),
            ("headless-2".into(), [0, 100, 640, 360])
        ],
        "left of the panel, the top left the origin"
    );
    compositor.pointer_by(-5000.0, 0.0);
    compositor.pointer_by(0.0, 150.0);
    assert_eq!(
        compositor.outputs().pointer_output.as_deref(),
        Some("headless-2"),
        "the pointer goes left onto it"
    );

    compositor
        .output_set(vec![OutputChange {
            position: Some([300, 300]),
            ..change("headless-2")
        }])
        .unwrap();
    let placed = logical(&compositor);
    assert_eq!(placed[0].1, [640, 0, 1520, 952], "the panel holds still");
    assert_eq!(
        placed[1].1,
        [0, 300, 640, 360],
        "an overlap settles at the nearest side"
    );

    let file = compositor.remembered_displays();
    assert!(
        file.contains("id = \"subline|headless|1\"")
            && file.contains("scale = 2.0")
            && file.contains("position = [0, 300]"),
        "{file}"
    );
}

#[test]
fn a_mode_changes_and_a_bad_one_is_refused() {
    let compositor = Compositor::start("1520x952,1920x1080");
    let outputs = compositor
        .output_set(vec![OutputChange {
            mode: Some("1280x720".into()),
            ..change("headless-2")
        }])
        .unwrap();
    let monitor = info(&outputs, "headless-2");
    assert_eq!(
        (monitor.mode, monitor.logical),
        ([1280, 720], [1520, 0, 1280, 720])
    );
    compositor
        .output_set(vec![OutputChange {
            mode: Some("1920x1080@30".into()),
            ..change("headless-2")
        }])
        .unwrap();
    assert_eq!(
        info(&compositor.outputs().outputs, "headless-2").refresh_mhz,
        30000
    );

    let err = compositor
        .output_set(vec![OutputChange {
            mode: Some("800x600".into()),
            ..change("headless-2")
        }])
        .unwrap_err();
    assert!(err.contains("no mode"), "{err}");
    assert!(
        compositor
            .output_set(vec![OutputChange {
                scale: Some(9.0),
                ..change("headless-2")
            }])
            .is_err()
    );
    assert!(
        compositor
            .output_set(vec![OutputChange {
                transform: Some("flipped".into()),
                ..change("headless")
            }])
            .is_err(),
        "the panel only turns"
    );
    assert!(compositor.output_set(vec![change("DP-9")]).is_err());
    assert_eq!(
        info(&compositor.outputs().outputs, "headless-2").mode,
        [1920, 1080],
        "nothing changed by what was refused"
    );
}

#[test]
fn a_display_turned_off_stays_listed_and_comes_back() {
    let compositor = Compositor::start("1520x952,1280x720");
    compositor.send(Request::grid(2));
    let _w = compositor.window("test.m");
    let outputs = compositor
        .output_set(vec![OutputChange {
            enabled: Some(false),
            ..change("headless-2")
        }])
        .unwrap();
    assert!(!info(&outputs, "headless-2").enabled);
    assert_eq!(
        logical(&compositor),
        [("headless".into(), [0, 0, 1520, 952])]
    );
    let grids = compositor.state().grids;
    assert_eq!(
        grids
            .iter()
            .find(|g| g.number == 2)
            .and_then(|g| g.display.as_deref()),
        Some("headless"),
        "its grid waits on the panel"
    );

    assert!(
        compositor
            .output_set(vec![OutputChange {
                enabled: Some(false),
                ..change("headless")
            }])
            .is_err(),
        "one display stays on"
    );

    compositor
        .output_set(vec![OutputChange {
            enabled: Some(true),
            transform: Some("90".into()),
            ..change("headless-2")
        }])
        .unwrap();
    assert_eq!(
        logical(&compositor),
        [
            ("headless".into(), [0, 0, 1520, 952]),
            ("headless-2".into(), [1520, 0, 720, 1280])
        ],
        "on again, turned"
    );
    let grids = compositor.state().grids;
    assert_eq!(
        grids
            .iter()
            .find(|g| g.number == 2)
            .and_then(|g| g.display.as_deref()),
        Some("headless-2"),
        "its grid went back"
    );
}

#[test]
fn an_arrangement_comes_back_with_its_monitors() {
    let compositor = Compositor::start("1520x952");
    compositor.send(Request::OutputAdd {
        size: [1280, 720],
        scale: None,
    });
    compositor
        .output_set(vec![OutputChange {
            scale: Some(2.0),
            position: Some([-640, 0]),
            ..change("headless-2")
        }])
        .unwrap();
    assert_eq!(logical(&compositor)[1].1, [0, 0, 640, 360]);

    compositor.send(Request::OutputRemove {
        name: "headless-2".into(),
    });
    assert_eq!(
        logical(&compositor),
        [("headless".into(), [0, 0, 1520, 952])],
        "the panel alone at the origin"
    );

    compositor.send(Request::OutputAdd {
        size: [1280, 720],
        scale: None,
    });
    assert_eq!(
        logical(&compositor),
        [
            ("headless".into(), [640, 0, 1520, 952]),
            ("headless-2".into(), [0, 0, 640, 360])
        ],
        "as it was arranged, no questions asked"
    );

    compositor.send(Request::OutputAdd {
        size: [1280, 720],
        scale: None,
    });
    let three = logical(&compositor);
    assert_eq!(
        three[1].1,
        [0, 0, 640, 360],
        "in a set not seen before the two stay"
    );
    assert_eq!(
        three[2].1,
        [2160, 0, 1280, 720],
        "and the new one goes right of them"
    );
}

/// Two monitors alike to the EDID's last byte each keep their own place: behind an MST hub by
/// their ports, else by their connectors' order.
#[test]
fn monitors_alike_keep_their_own_places() {
    for mst in [false, true] {
        let compositor = Compositor::start("1520x952,1280x720");
        let port = |p: &str| mst.then(|| p.to_owned());
        compositor.send(Request::OutputRemove {
            name: "headless-2".into(),
        });
        compositor.send(Request::OutputAdd {
            size: [1280, 720],
            scale: None,
        });
        compositor.send(Request::OutputAddTwin {
            of: "headless-2".into(),
            mst: port("1"),
        });
        compositor.send(Request::OutputRemove {
            name: "headless-2".into(),
        });
        compositor.send(Request::OutputAddTwin {
            of: "headless-3".into(),
            mst: port("8"),
        });
        let placed = vec![
            OutputChange {
                position: Some([1520, 0]),
                ..change("headless-3")
            },
            OutputChange {
                position: Some([1520, 720]),
                ..change("headless-2")
            },
        ];
        compositor.output_set(placed).unwrap();
        let sorted = || {
            let mut l = logical(&compositor);
            l.sort();
            l
        };
        let arranged = sorted();
        assert_eq!(
            arranged[1..],
            [
                ("headless-2".into(), [1520, 720, 1280, 720]),
                ("headless-3".into(), [1520, 0, 1280, 720])
            ],
            "mst {mst}"
        );

        compositor.send(Request::OutputRemove {
            name: "headless-3".into(),
        });
        compositor.send(Request::OutputAddTwin {
            of: "headless-2".into(),
            mst: port("1"),
        });
        assert_eq!(sorted(), arranged, "back as arranged, mst {mst}");
    }
}

#[test]
fn the_file_is_read_again_when_it_changes() {
    let compositor = Compositor::start("1520x952,1280x720");
    fs::create_dir_all(compositor.dir().join("subline")).unwrap();
    fs::write(
        compositor.dir().join("subline/displays.toml"),
        "[[set]]\n[[set.display]]\nid = \"subline|headless|0\"\n[[set.display]]\nid = \"subline|headless|1\"\nscale = 1.25\nposition = [0, 952]\n",
    )
    .unwrap();
    wait_for("the monitor below the panel", || {
        (logical(&compositor).get(1)?.1 == [0, 952, 1024, 576]).then_some(())
    });
}

#[test]
fn the_panels_scale_is_the_display_scale_knob() {
    let compositor = Compositor::new("1520x952").config("version = 1\n").start();
    let outputs = compositor
        .output_set(vec![OutputChange {
            scale: Some(1.5),
            ..change("headless")
        }])
        .unwrap();
    let [_, _, w, h] = info(&outputs, "headless").logical;
    assert!(
        (1013..=1014).contains(&w) && (634..=635).contains(&h),
        "{w}x{h}"
    );
    let config = fs::read_to_string(compositor.dir().join("subline/config.toml")).unwrap();
    assert!(config.contains("scale = 1.5"), "{config}");
    assert!(
        !compositor.remembered_displays().contains("scale"),
        "not in the arrangement"
    );
}

#[test]
fn the_panel_goes_below_one_to_hold_more() {
    let compositor = Compositor::new("1920x1080").config("version = 1\n").start();
    let w = compositor.window("test.wide");
    let outputs = compositor
        .output_set(vec![OutputChange {
            scale: Some(0.75),
            ..change("headless")
        }])
        .unwrap();
    assert_eq!(info(&outputs, "headless").logical, [0, 0, 2560, 1440]);
    let config = fs::read_to_string(compositor.dir().join("subline/config.toml")).unwrap();
    assert!(config.contains("scale = 0.75"), "{config}");
    wait_for("the window over the wider screen", || {
        (w.drawn_width.load(Ordering::Relaxed) > 1920).then_some(())
    });
    assert!(
        compositor
            .output_set(vec![OutputChange {
                scale: Some(0.5),
                ..change("headless")
            }])
            .is_ok()
    );
    assert!(
        compositor
            .output_set(vec![OutputChange {
                scale: Some(0.4),
                ..change("headless")
            }])
            .is_err()
    );
}

#[test]
fn an_app_that_cannot_draw_below_one_is_told_one() {
    let compositor = Compositor::new("1920x1080").config("version = 1\n").start();
    compositor
        .output_set(vec![OutputChange {
            scale: Some(0.75),
            ..change("headless")
        }])
        .unwrap();
    let open = |app: &str, fractional| {
        let w = TestWindow::open_spec(
            &compositor.wayland,
            app,
            0xff20c040,
            Spec {
                fractional: Some(fractional),
                ..Spec::default()
            },
        );
        wait_for(app, || (compositor.focused_app()? == app).then_some(()));
        w
    };

    let small = open("test.small", Fractional::NoDestination);
    wait_for("the window told 1", || {
        (small.scale.load(Ordering::Relaxed) == 120).then_some(())
    });
    small.caught_up();
    compositor.wait_still();
    let state = compositor.state();
    let tile = tile_of(&state, "test.small").and_then(|t| t.tile).unwrap();
    let px = |v: i32| (v as f64 * 0.75).round() as i32;
    let [_, _, w, h] = compositor
        .screenshot()
        .bounds([0x20, 0xc0, 0x40])
        .unwrap()
        .map(|v| v as i32);
    assert!(
        (w - px(tile[2])).abs() <= 2 && (h - px(tile[3])).abs() <= 2,
        "it fills its tile: {w}x{h} of {}x{}",
        px(tile[2]),
        px(tile[3])
    );

    let sharp = open("test.sharp", Fractional::Viewport);
    sharp.caught_up();
    assert_eq!(
        sharp.scale.load(Ordering::Relaxed),
        90,
        "an app that draws below 1 is told the display's scale"
    );

    compositor
        .output_set(vec![OutputChange {
            scale: Some(0.5),
            ..change("headless")
        }])
        .unwrap();
    wait_for("the other window told 0.5", || {
        (sharp.scale.load(Ordering::Relaxed) == 60).then_some(())
    });
    small.caught_up();
    assert_eq!(
        small.scale.load(Ordering::Relaxed),
        120,
        "the window told 1 still is at another scale below 1"
    );
}

#[test]
fn a_popup_of_a_window_told_one_is_told_one() {
    let compositor = Compositor::new("1920x1080").config("version = 1\n").start();
    compositor
        .output_set(vec![OutputChange {
            scale: Some(0.75),
            ..change("headless")
        }])
        .unwrap();
    let small = TestWindow::open_spec(
        &compositor.wayland,
        "test.small",
        0xff20c040,
        Spec {
            fractional: Some(Fractional::NoDestination),
            ..Spec::default()
        },
    );
    wait_for("the window told 1", || {
        (small.scale.load(Ordering::Relaxed) == 120).then_some(())
    });
    small.caught_up();

    small.ask(Ask::Popup {
        at: (40, 40),
        size: (200, 200),
    });
    wait_for("its popup told a scale", || {
        match small.popup_scale.load(Ordering::Relaxed) {
            0 => None,
            n => Some(n),
        }
    });
    small.caught_up();
    assert_eq!(
        small.popup_scale.load(Ordering::Relaxed),
        120,
        "the popup of a window told 1 is told 1"
    );
}

#[test]
fn variable_refresh_is_told_only_of_displays_that_can() {
    let compositor = Compositor::new("1520x952")
        .config("version = 1\n[display]\nvrr = true\n")
        .start();
    compositor.wait_still();
    assert_eq!(
        info(&compositor.outputs().outputs, "headless").vrr,
        None,
        "a display with no such connector says nothing of it"
    );
}

#[test]
fn a_new_scale_leaves_the_view_on_its_cell() {
    let compositor = Compositor::start("1520x952");
    let _a = compositor.open("test.a", 0xffc02020);
    compositor.send(Request::cell(1, 0));
    let _b = compositor.open("test.b", 0xff2040c0);
    compositor.wait_still();
    compositor
        .output_set(vec![OutputChange {
            scale: Some(1.5),
            ..change("headless")
        }])
        .unwrap();
    // A view resting at the right column is no further along it than before: nothing slides.
    for _ in 0..6 {
        let shot = compositor.screenshot();
        let (a, b) = (
            shot.bounds([0xc0, 0x20, 0x20]),
            shot.bounds([0x20, 0x40, 0xc0]),
        );
        assert!(
            a.is_none() && b.is_some_and(|b| b[0] <= 1),
            "b holds its place, a out of sight: {a:?} {b:?}"
        );
    }
}
