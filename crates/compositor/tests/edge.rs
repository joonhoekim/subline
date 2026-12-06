mod common;

use common::Compositor;
use subline_desktop::theme::{SPACE_L, SPACE_S, SPACE_XS};
use subline_ipc::{Action, View};

/// The edge traces were recorded in portrait, the panel's native orientation.
fn portrait() -> Compositor {
    Compositor::start("952x1520")
}

fn reset(compositor: &Compositor) {
    let state = compositor.state();
    match state.view {
        View::Home => compositor.action(Action::Home),
        View::Overview => {
            while compositor.state().view == View::Overview {
                compositor.action(Action::Overview);
            }
        }
        View::Cell => {}
    }
    if compositor.state().dock {
        compositor.action(Action::ToggleDock);
    }
    if compositor.state().control_center {
        compositor.action(Action::ControlCenter);
    }
}

fn with_window(compositor: &Compositor) -> common::client::TestWindow {
    use std::sync::atomic::Ordering;
    let w = common::client::TestWindow::open(&compositor.wayland, "test.plain", 0xff303030);
    common::wait_for("window drawn", || {
        (w.drawn_width.load(Ordering::Relaxed) > 0).then_some(())
    });
    common::wait_for("the cell", || {
        (compositor.state().view == View::Cell).then_some(())
    });
    compositor.wait_still();
    w
}

const OVERVIEW_STAGE: &str = "version = 1\n[gesture]\nbottom_overview = true\n";

#[test]
fn bottom_edge_dock_or_home() {
    let compositor = portrait();
    let _w = with_window(&compositor);
    // Judged by distance: under 25 mm the dock, past it or a flick home.
    for (trace, view, dock) in [
        ("edge-bottom-19mm.jsonl", View::Cell, true),
        ("edge-bottom-45mm.jsonl", View::Home, false),
        ("edge-bottom-flick.jsonl", View::Home, false),
        ("edge-bottom-72mm-rest.jsonl", View::Home, false),
        ("edge-bottom-back.jsonl", View::Cell, false),
        ("edge-bottom-dock-1.jsonl", View::Cell, true),
        ("edge-bottom-dock-2.jsonl", View::Cell, true),
        ("edge-bottom-overview-1.jsonl", View::Home, false),
        ("edge-bottom-overview-2.jsonl", View::Home, false),
        ("edge-bottom-home-1.jsonl", View::Home, false),
        ("edge-bottom-home-2.jsonl", View::Home, false),
        ("edge-bottom-flick-1.jsonl", View::Home, false),
        ("edge-bottom-flick-2.jsonl", View::Home, false),
    ] {
        compositor.replay(trace);
        let state = compositor.state();
        assert_eq!((state.view, state.dock), (view, dock), "{trace}");
        reset(&compositor);
    }
}

#[test]
fn bottom_edge_three_stages_with_the_overview_stage() {
    let compositor = Compositor::new("952x1520").config(OVERVIEW_STAGE).start();
    let _w = with_window(&compositor);
    // Judged by distance: under 25 mm the dock, 25-50 mm the overview, past 50 mm or a flick home.
    for (trace, view, dock) in [
        ("edge-bottom-19mm.jsonl", View::Cell, true),
        ("edge-bottom-45mm.jsonl", View::Overview, true),
        ("edge-bottom-flick.jsonl", View::Home, false),
        ("edge-bottom-72mm-rest.jsonl", View::Home, false),
        ("edge-bottom-back.jsonl", View::Cell, false),
        ("edge-bottom-dock-1.jsonl", View::Cell, true),
        ("edge-bottom-dock-2.jsonl", View::Cell, true),
        ("edge-bottom-overview-1.jsonl", View::Overview, true),
        ("edge-bottom-overview-2.jsonl", View::Overview, true),
        ("edge-bottom-home-1.jsonl", View::Home, false),
        ("edge-bottom-home-2.jsonl", View::Home, false),
        ("edge-bottom-flick-1.jsonl", View::Home, false),
        ("edge-bottom-flick-2.jsonl", View::Home, false),
    ] {
        compositor.replay(trace);
        let state = compositor.state();
        assert_eq!((state.view, state.dock), (view, dock), "{trace}");
        reset(&compositor);
    }
}

/// Finger 0 held on the window; finger 1 up from the bottom edge by `rise` of the height, slower
/// than a flick, and lifted; then finger 0 lifted.
fn swipe_beside_a_held_finger(rise: f64) -> common::Events {
    let steps = (rise / 0.008).round() as u64;
    let mut events: common::Events = vec![
        (0, 0, "down", (0.5, 0.4)),
        (200_000, 1, "down", (0.3, 0.998)),
    ];
    events.extend((1..=steps).map(|i| {
        (
            200_000 + i * 16_000,
            1,
            "motion",
            (0.3, 0.998 - i as f64 * 0.008),
        )
    }));
    events.insert(4, (240_000, 0, "motion", (0.5, 0.41)));
    let end = 200_000 + steps * 16_000;
    events.extend([
        (end + 16_000, 1, "up", (0.0, 0.0)),
        (end + 100_000, 0, "up", (0.0, 0.0)),
    ]);
    events
}

#[test]
fn the_bottom_edge_is_swiped_beside_a_finger_held_on_a_window() {
    use std::sync::atomic::Ordering;
    let compositor = portrait();
    let w = with_window(&compositor);
    let seen = |counter: &std::sync::atomic::AtomicU32| counter.load(Ordering::Relaxed);

    compositor.replay_events(&swipe_beside_a_held_finger(0.08));
    let state = compositor.state();
    assert_eq!(
        (state.view, state.dock),
        (View::Cell, true),
        "15 mm up: the dock"
    );
    common::wait_for("the held finger's lift in the app", || {
        (seen(&w.touch.ups) == 1).then_some(())
    });
    assert_eq!(
        (seen(&w.touch.downs), seen(&w.touch.cancels)),
        (1, 0),
        "the app saw one finger, and kept it"
    );
    assert!(
        seen(&w.touch.motions) >= 1,
        "the held finger still moves in the app"
    );
    reset(&compositor);
    compositor.wait_still();

    compositor.replay_events(&swipe_beside_a_held_finger(0.2));
    assert_eq!(compositor.state().view, View::Home, "38 mm up: home");
    common::wait_for("the held finger's touch ends with the view", || {
        (seen(&w.touch.cancels) == 1).then_some(())
    });
    assert_eq!(
        (seen(&w.touch.downs), seen(&w.touch.ups)),
        (2, 1),
        "its lift over home is not the app's"
    );
}

#[test]
fn a_tap_on_the_bottom_edge_is_the_apps() {
    use std::sync::atomic::Ordering;
    let compositor = portrait();
    let w = with_window(&compositor);
    // A button's lower half reaches into the edge's band; a finger rolls a little as it taps.
    let mut events: common::Events = vec![(0, 0, "down", (0.5, 0.998))];
    events.extend((1..=4).map(|i| (i * 16_000, 0, "motion", (0.5, 0.998 - i as f64 * 0.0003))));
    events.push((80_000, 0, "up", (0.5, 0.9968)));
    compositor.replay_events(&events);
    common::wait_for("the tap in the app", || {
        (w.touch.ups.load(Ordering::Relaxed) == 1).then_some(())
    });
    assert_eq!(w.touch.cancels.load(Ordering::Relaxed), 0);
    let state = compositor.state();
    assert_eq!((state.view, state.dock), (View::Cell, false), "no dock");
}

#[test]
fn top_edge_top_bar_and_control_center() {
    let compositor = portrait();
    compositor.replay("edge-top-strip.jsonl");
    assert!(
        !compositor.state().control_center,
        "a short pull only peeks the top bar"
    );
    compositor.replay("edge-top-control-center.jsonl");
    assert!(compositor.state().control_center);
}

#[test]
fn control_center_closes_on_a_touch_outside() {
    let compositor = portrait();
    compositor.replay("edge-top-control-center.jsonl");
    assert!(compositor.state().control_center);
    // The panel hangs from the top right: x 584..944 from y 36 on a 952x1520 output; its
    // header's buttons start at x 738.
    // Where it has come to rest: on its way down a touch at y 72 may still be below it.
    compositor.wait_still();
    compositor.replay_finger(&[(0, 650.0 / 952.0, 72.0 / 1520.0)]);
    assert!(
        compositor.state().control_center,
        "a touch on the panel keeps it open"
    );
    compositor.replay_finger(&[(0, 0.5, 0.6)]);
    assert!(!compositor.state().control_center);
}

#[test]
fn top_edge_zones_follow_the_top_bar() {
    use common::{client::TestWindow, wait_for};
    use std::sync::atomic::Ordering;
    let compositor = portrait();
    let a = TestWindow::open(&compositor.wayland, "test.a", 0xff802020);
    wait_for("a drawn", || {
        (a.drawn_width.load(Ordering::Relaxed) > 0).then_some(())
    });
    let b = TestWindow::open(&compositor.wayland, "test.b", 0xff208020);
    wait_for("b drawn", || {
        (b.drawn_width.load(Ordering::Relaxed) > 0).then_some(())
    });
    compositor.wait_still();
    assert_eq!(compositor.focused_app().as_deref(), Some("test.b"));
    let pull = |x: f64| -> Vec<(u64, f64, f64)> {
        (0..8)
            .map(|i| (i * 16_000, x, 0.002 + 0.06 * i as f64))
            .collect()
    };

    // Two 20 px icons 8 px apart, centered: test.a's is at x 452..472, in the top bar's 32 px.
    compositor.replay_finger(&[(0, 462.0 / 952.0, 16.0 / 1520.0)]);
    compositor.wait_still();
    assert_eq!(
        compositor.focused_app().as_deref(),
        Some("test.a"),
        "a tap on an icon goes to its column"
    );

    compositor.replay_finger(&pull(0.5));
    let state = compositor.state();
    assert!(
        state.notifications && !state.control_center,
        "the center opens notifications"
    );
    compositor.replay_finger(&[(0, 0.5, 0.8)]);
    assert!(
        !compositor.state().notifications,
        "a touch outside closes them"
    );

    compositor.replay_finger(&pull(0.95));
    assert!(
        compositor.state().control_center,
        "the right opens control center"
    );
    compositor.replay_finger(&[(0, 0.5, 0.8)]);

    compositor.replay_finger(&pull(0.03));
    assert_eq!(
        compositor.state().view,
        View::Overview,
        "a pull from the left opens the overview"
    );
    compositor.action(Action::Overview);
    compositor.wait_still();
    compositor.replay_finger(&[(0, 0.03, 16.0 / 1520.0)]);
    assert_eq!(
        compositor.state().view,
        View::Home,
        "a tap on the left goes home"
    );
}

#[test]
fn a_short_flick_down_opens_control_center_and_a_short_slow_pull_does_not() {
    let compositor = portrait();
    compositor.wait_still();
    // Control center here is about 200 px tall: a third of it is 0.043 of the screen.
    let to = 0.032;
    let slow: Vec<_> = (0..=50)
        .map(|i| {
            (
                i * 16_000,
                0.95,
                0.002 + (to - 0.002) * (i.min(40) as f64 / 40.0),
            )
        })
        .collect();
    compositor.replay_finger(&slow);
    compositor.wait_still();
    assert!(
        !compositor.state().control_center,
        "a short slow pull goes back in"
    );
    let flick: Vec<_> = (0..=4)
        .map(|i| (i * 16_000, 0.95, 0.002 + (to - 0.002) * i as f64 / 4.0))
        .collect();
    compositor.replay_finger(&flick);
    compositor.wait_still();
    assert!(
        compositor.state().control_center,
        "the same distance flicked opens it"
    );
    let tile = compositor
        .cc()
        .hits
        .into_iter()
        .find(|h| h.name.starts_with("tile:"))
        .expect("a tile");
    let from = compositor.cc_at(&tile.name);
    let to = (from.0, from.1 - 0.03);
    let push = |ms| common::drag(from, to, ms);
    compositor.replay_finger(
        &[
            push(600),
            vec![(616_000, to.0, to.1), (800_000, to.0, to.1)],
        ]
        .concat(),
    );
    compositor.wait_still();
    assert!(
        compositor.state().control_center,
        "a short slow push leaves it out"
    );
    compositor.replay_finger(&push(48));
    compositor.wait_still();
    assert!(
        !compositor.state().control_center,
        "a short flick up closes it"
    );
}

#[test]
fn notifications_give_way_to_control_center_through_their_reveal() {
    let compositor = portrait();
    compositor.action(Action::Notifications);
    compositor.wait_still();
    assert!(compositor.state().notifications);
    compositor.action(Action::ControlCenter);
    let state = compositor.state();
    assert!(
        state.animating && !state.control_center,
        "not at once: {state:?}"
    );
    compositor.wait_still();
    let state = compositor.state();
    assert!(state.control_center && !state.notifications);
}

#[test]
fn with_no_windows_the_overview_still_opens() {
    let config = format!("{}[gesture]\nbottom_overview = true\n", common::TWO_STAGES);
    let compositor = Compositor::new("952x1520").config(&config).start();
    assert_eq!(
        compositor.state().view,
        View::Home,
        "a session starts at home"
    );
    compositor.replay("edge-bottom-45mm.jsonl");
    assert_eq!(
        (compositor.state().view, compositor.state().dock),
        (View::Overview, true),
        "the bottom edge opens the empty grid's overview"
    );
    compositor.wait_still();
    compositor.action(Action::Overview);
    assert!(compositor.state().whole, "and the whole grid after it");
    compositor.action(Action::Overview);
    assert_eq!(
        compositor.state().view,
        View::Home,
        "the third Mod+O leaves, to home as the cell view has nothing"
    );
    compositor.action(Action::Overview);
    compositor.wait_still();
    assert_eq!(
        compositor.state().view,
        View::Overview,
        "the shortcut opens it from home"
    );
    compositor.replay_finger(&[(0, 0.5, 0.5)]);
    assert_eq!(
        compositor.state().view,
        View::Home,
        "a tap on the empty cell goes to it"
    );

    let w = with_window(&compositor);
    assert_eq!(
        compositor.state().view,
        View::Cell,
        "the first window takes the screen once drawn"
    );
    drop(w);
    common::wait_for("home again", || {
        (compositor.state().view == View::Home).then_some(())
    });
}

/// Moves the pointer to `(x, y)` on the main display and clicks there.
fn click_at(compositor: &Compositor, x: f64, y: f64) {
    compositor.pointer_by(-10_000.0, -10_000.0);
    compositor.pointer_by(x, y);
    compositor.click();
    compositor.wait_still();
}

fn where_now(compositor: &Compositor) -> (View, bool) {
    let state = compositor.state();
    (state.view, state.whole)
}

#[test]
fn the_top_bars_circle_is_filled_while_home_is_shown() {
    use common::{client::TestWindow, wait_for};
    use std::sync::atomic::Ordering;
    let compositor = Compositor::start("1520x952");
    // A 16 px circle around (26, 16) with a 2 px ring.
    let (middle, ring) = ((26, 16), (19, 16));
    let light = [191, 191, 191];
    compositor.wait_still();
    assert_eq!(compositor.state().view, View::Home);
    let shot = compositor.screenshot();
    assert_eq!(
        (shot.pixel(middle), shot.pixel(ring)),
        (light, light),
        "filled at home"
    );

    let a = TestWindow::open(&compositor.wayland, "test.a", 0xff802020);
    wait_for("a drawn", || {
        (a.drawn_width.load(Ordering::Relaxed) > 0).then_some(())
    });
    compositor.wait_still();
    assert_eq!(compositor.state().view, View::Cell);
    let shot = compositor.screenshot();
    assert_eq!(
        (shot.pixel(middle), shot.pixel(ring)),
        ([0, 0, 0], light),
        "an outline over a window"
    );

    compositor.action(Action::Overview);
    compositor.wait_still();
    assert_eq!(
        compositor.screenshot().pixel(middle),
        [0, 0, 0],
        "an outline in the overview"
    );
}

#[test]
fn a_click_on_each_of_the_top_bars_left_does_its_own() {
    use common::{client::TestWindow, wait_for};
    use std::sync::atomic::Ordering;
    let compositor = Compositor::new("1520x952")
        .config(common::TWO_STAGES)
        .start();
    let a = TestWindow::open(&compositor.wayland, "test.a", 0xff802020);
    wait_for("a drawn", || {
        (a.drawn_width.load(Ordering::Relaxed) > 0).then_some(())
    });
    compositor.wait_still();
    assert_eq!(where_now(&compositor), (View::Cell, false));
    // One grid: home's circle 20 wide, then the 3×3 cells 22 wide.
    let circle = (SPACE_L + 10) as f64;
    let cells = SPACE_L + 20 + SPACE_S;
    let halfway = (cells - SPACE_S / 2) as f64;
    let cells = (cells + 11) as f64;
    click_at(&compositor, circle, 16.0);
    assert_eq!(
        where_now(&compositor),
        (View::Home, false),
        "the circle goes home"
    );
    click_at(&compositor, 2.0, 30.0);
    assert_eq!(
        where_now(&compositor),
        (View::Cell, false),
        "and again back; the corner is the circle's"
    );

    click_at(&compositor, cells, 16.0);
    assert_eq!(
        where_now(&compositor),
        (View::Overview, false),
        "the cells open the overview"
    );
    click_at(&compositor, cells, 16.0);
    assert_eq!(
        where_now(&compositor),
        (View::Cell, false),
        "and again leave it"
    );
    click_at(&compositor, halfway + 1.0, 16.0);
    assert_eq!(
        where_now(&compositor),
        (View::Overview, false),
        "past halfway to the cells is theirs"
    );
    click_at(&compositor, circle, 16.0);
    assert_eq!(
        where_now(&compositor),
        (View::Home, false),
        "the circle from the overview"
    );
    compositor.action(Action::Home);
    compositor.wait_still();

    click_at(&compositor, 90.0, 16.0);
    assert_eq!(
        where_now(&compositor),
        (View::Cell, false),
        "beside the cells nothing"
    );

    let tap = |x: f64| {
        compositor.replay_finger(&[(0, x / 1520.0, 16.0 / 952.0)]);
        compositor.wait_still();
    };
    tap(90.0);
    assert_eq!(
        where_now(&compositor),
        (View::Cell, false),
        "a finger beside the cells does nothing either"
    );
    tap(57.0);
    assert_eq!(
        where_now(&compositor),
        (View::Overview, false),
        "a finger on the cells is the click's"
    );
    tap(26.0);
    assert_eq!(
        where_now(&compositor),
        (View::Home, false),
        "and on the circle goes home"
    );
}

#[test]
fn a_click_on_the_grids_number_opens_the_whole_grid() {
    let compositor = Compositor::new("1520x952,1280x720")
        .config(common::TWO_STAGES)
        .start();
    compositor.wait_still();
    // Two grids: home's circle 20 wide, then grid 1's number 20 wide, then its cells.
    let number = SPACE_L + 20 + SPACE_S;
    let cells = number + 20 + SPACE_XS;
    let halfway = (cells - SPACE_XS / 2) as f64;
    let (number, cells) = ((number + 10) as f64, (cells + 11) as f64);
    click_at(&compositor, number, 16.0);
    assert_eq!(
        where_now(&compositor),
        (View::Overview, true),
        "the number opens the whole grid"
    );
    click_at(&compositor, cells, 16.0);
    assert_eq!(
        where_now(&compositor),
        (View::Overview, false),
        "the cells step in to the overview"
    );
    click_at(&compositor, number, 16.0);
    assert_eq!(
        where_now(&compositor),
        (View::Overview, true),
        "the number steps out again"
    );
    click_at(&compositor, number, 16.0);
    assert!(
        where_now(&compositor).0 != View::Overview,
        "and again leaves it"
    );
    click_at(&compositor, halfway - 1.0, 16.0);
    assert_eq!(
        where_now(&compositor),
        (View::Overview, true),
        "up to halfway to the cells is the number's"
    );
    compositor.action(Action::Overview);
    compositor.wait_still();
    click_at(&compositor, halfway + 1.0, 16.0);
    assert_eq!(
        where_now(&compositor),
        (View::Overview, false),
        "past it the cells'"
    );
}

#[test]
fn fitted_the_overview_is_the_whole_grid_and_one_stage() {
    let compositor = Compositor::new("952x1520")
        .config("version = 1\n[overview]\nfit = true\n[gesture]\nbottom_overview = true\n")
        .start();
    compositor.replay("edge-bottom-45mm.jsonl");
    compositor.wait_still();
    assert_eq!(
        where_now(&compositor),
        (View::Overview, true),
        "the bottom edge opens the overview, fitted to the grid"
    );
    compositor.action(Action::Overview);
    assert_eq!(
        compositor.state().view,
        View::Home,
        "Mod+O again leaves: there is no stage beyond"
    );
    compositor.action(Action::Overview);
    compositor.wait_still();
    assert_eq!(
        where_now(&compositor),
        (View::Overview, true),
        "and opens it again from home"
    );

    // Two grids on a wide display: grid 1's number 20 wide after the circle, then its cells.
    let compositor = Compositor::new("1520x952,1280x720")
        .config("version = 1\n[overview]\nfit = true\n")
        .start();
    compositor.wait_still();
    let number = SPACE_L + 20 + SPACE_S;
    let (number, cells) = ((number + 10) as f64, (number + 20 + SPACE_XS + 11) as f64);
    click_at(&compositor, number, 16.0);
    assert_eq!(
        where_now(&compositor),
        (View::Overview, true),
        "the number opens the overview"
    );
    click_at(&compositor, number, 16.0);
    assert!(
        where_now(&compositor).0 != View::Overview,
        "and again leaves it"
    );
    click_at(&compositor, cells, 16.0);
    assert_eq!(
        where_now(&compositor),
        (View::Overview, true),
        "the cells open the same overview"
    );
    click_at(&compositor, cells, 16.0);
    assert!(where_now(&compositor).0 != View::Overview, "and leave it");
}

#[test]
fn letting_go_of_the_volume_or_pressing_its_keys_sounds_once() {
    use std::{fs, os::unix::fs::PermissionsExt, path::Path, time::Duration};
    let dir = std::env::temp_dir().join(format!("subline-sound-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    let theme = dir.join("share/sounds/freedesktop/stereo");
    fs::create_dir_all(&theme).unwrap();
    fs::write(theme.join("audio-volume-change.oga"), "").unwrap();
    let (script, log) = (dir.join("play"), dir.join("played"));
    fs::write(
        &script,
        format!("#!/bin/sh\necho \"$@\" >> '{}'\n", log.display()),
    )
    .unwrap();
    fs::set_permissions(&script, fs::Permissions::from_mode(0o755)).unwrap();
    let share = dir.join("share");
    let envs: [(&str, &Path); 2] = [("SUBLINE_SOUND_CMD", &script), ("XDG_DATA_DIRS", &share)];
    let compositor = Compositor::new("952x1520").envs(&envs).start();
    let played = || {
        fs::read_to_string(&log)
            .unwrap_or_default()
            .lines()
            .map(str::to_owned)
            .collect::<Vec<_>>()
    };
    let quiet = || std::thread::sleep(Duration::from_millis(400));

    // The control center hangs at (564, 36); its sliders' tracks run from about x 636 on.
    compositor.action(Action::ControlCenter);
    compositor.wait_still();
    let at = |x: f64, y: f64| (x / 952.0, y / 1520.0);
    let row = |name: &str| compositor.cc_at(name).1 * 1520.0;
    let (brightness, volume) = (row("slider:brightness"), row("slider:volume"));
    compositor.replay_finger(&common::drag(at(700.0, volume), at(860.0, volume), 300));
    common::wait_for("a sound on letting go", || {
        (played().len() == 1).then_some(())
    });
    assert!(
        played()[0].ends_with("sounds/freedesktop/stereo/audio-volume-change.oga"),
        "{:?}",
        played()
    );
    compositor.tap(at(760.0, volume));
    common::wait_for("a tap sets it too", || (played().len() == 2).then_some(()));
    compositor.replay_finger(&common::drag(
        at(700.0, brightness),
        at(860.0, brightness),
        300,
    ));
    quiet();
    assert_eq!(played().len(), 2, "not for the brightness");

    compositor.pointer_by(-10_000.0, -10_000.0);
    compositor.pointer_by(800.0, volume);
    compositor.click();
    common::wait_for("a click on it sounds", || {
        (played().len() == 3).then_some(())
    });
    assert!(compositor.state().control_center);

    for code in [115, 115, 115, 114] {
        compositor.send(subline_ipc::Request::DeviceKey { code });
    }
    common::wait_for("presses close together sound once", || {
        (played().len() == 4).then_some(())
    });
    quiet();
    assert_eq!(played().len(), 4);
    compositor.send(subline_ipc::Request::DeviceKey { code: 114 });
    common::wait_for("a press on its own sounds", || {
        (played().len() == 5).then_some(())
    });
    compositor.send(subline_ipc::Request::DeviceKey { code: 113 });
    quiet();
    assert_eq!(played().len(), 5, "muting does not");

    fs::create_dir_all(compositor.dir().join("subline")).unwrap();
    compositor.configure("version = 1\n[sound]\nvolume_feedback = false\n");
    compositor.tap(at(760.0, volume));
    compositor.send(subline_ipc::Request::DeviceKey { code: 115 });
    quiet();
    assert_eq!(played().len(), 5, "nothing when it is off");
    drop(compositor);
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn brightness_and_mic_keys_show_their_level() {
    use std::fs;
    let compositor = Compositor::start("952x1520");
    compositor.send(subline_ipc::Request::DeviceKey { code: 225 });
    assert_eq!(
        compositor.state().osd,
        None,
        "no backlight, nothing to show"
    );
    fs::write(
        compositor.machine("sys/class/backlight/panel/max_brightness"),
        "1000\n",
    )
    .unwrap();
    fs::write(
        compositor.machine("sys/class/backlight/panel/brightness"),
        "500\n",
    )
    .unwrap();
    compositor.action(Action::ControlCenter);
    common::wait_for("the backlight read", || {
        (compositor.state().brightness == Some(500)).then_some(())
    });
    compositor.action(Action::ControlCenter);

    compositor.send(subline_ipc::Request::DeviceKey { code: 225 });
    let state = compositor.state();
    assert_eq!(
        (state.brightness, state.osd.as_deref()),
        (Some(550), Some("brightness"))
    );
    assert_eq!(
        state.osd_level,
        Some(550),
        "shown anew, its bar starts at the level"
    );
    for _ in 0..3 {
        compositor.send(subline_ipc::Request::DeviceKey { code: 224 });
    }
    assert_eq!(compositor.state().brightness, Some(400));
    let mut bar = Vec::new();
    while let Some(level) = compositor.state().osd_level {
        bar.push(level);
        if level == 400 {
            break;
        }
    }
    assert!(
        bar.iter().all(|l| (400..=550).contains(l)),
        "the bar goes from one level to the other: {bar:?}"
    );
    compositor.send(subline_ipc::Request::DeviceKey { code: 243 });
    assert_eq!(
        compositor.state().brightness,
        Some(500),
        "the cycle goes to the next quarter"
    );

    common::wait_for("the level shown whole", || {
        (compositor.state().osd_shown == 1000).then_some(())
    });
    let pressed = std::time::Instant::now();
    compositor.send(subline_ipc::Request::DeviceKey { code: 248 });
    let state = compositor.state();
    assert_eq!(state.osd.as_deref(), Some("mic"));
    if pressed.elapsed() < std::time::Duration::from_secs(1) {
        assert_eq!(
            state.osd_shown, 1000,
            "another kind takes the plate as it stands, it does not come in anew"
        );
    }
    compositor.send(subline_ipc::Request::ScreenPower(false));
    compositor.send(subline_ipc::Request::DeviceKey { code: 225 });
    assert_eq!(
        compositor.state().brightness,
        Some(500),
        "nothing while the screen is off"
    );
}

#[test]
fn the_keys_stop_at_the_dimmest_and_a_value_goes_below() {
    use std::fs;
    use subline_ipc::{Request, Response};
    let compositor = Compositor::start("952x1520");
    fs::write(
        compositor.machine("sys/class/backlight/panel/max_brightness"),
        "1000\n",
    )
    .unwrap();
    fs::write(
        compositor.machine("sys/class/backlight/panel/brightness"),
        "500\n",
    )
    .unwrap();
    compositor.action(Action::ControlCenter);
    common::wait_for("the backlight read", || {
        (compositor.state().brightness == Some(500)).then_some(())
    });
    compositor.action(Action::ControlCenter);
    assert_eq!(
        compositor.send(Request::Backlight(None)),
        Response::Backlight {
            value: 500,
            dimmest: 10,
            max: 1000
        }
    );

    for _ in 0..12 {
        compositor.send(Request::DeviceKey { code: 224 });
    }
    assert_eq!(
        compositor.state().brightness,
        Some(10),
        "the keys stop at 1%"
    );

    assert_eq!(
        compositor.send(Request::Backlight(Some(0))),
        Response::Backlight {
            value: 0,
            dimmest: 10,
            max: 1000
        }
    );
    assert_eq!(compositor.state().brightness, Some(0));
    compositor.send(Request::DeviceKey { code: 224 });
    assert_eq!(
        compositor.state().brightness,
        Some(0),
        "down does not bring it up to the dimmest"
    );
    compositor.send(Request::DeviceKey { code: 225 });
    assert_eq!(
        compositor.state().brightness,
        Some(50),
        "up goes back to the usual steps"
    );
    assert_eq!(
        compositor.send(Request::Backlight(Some(5000))),
        Response::Backlight {
            value: 1000,
            dimmest: 10,
            max: 1000
        },
        "no higher than the top"
    );
}

/// Grids 1 to `n` on the main display, a window in each, grid `n` shown.
fn grids_with_windows(compositor: &Compositor, n: usize) -> Vec<common::client::TestWindow> {
    grids_with_windows_from(compositor, 1, n)
}

fn top_bar_grids(compositor: &Compositor) -> (Vec<(Option<usize>, bool, bool)>, usize) {
    compositor.wait_still();
    let display = compositor.state().displays.into_iter().next().unwrap();
    (
        display
            .top_bar_grids
            .iter()
            .map(|g| (g.number, g.cells, g.current))
            .collect(),
        display.top_bar_more,
    )
}

#[test]
fn the_top_bar_shows_every_grid_of_its_display() {
    let compositor = Compositor::new("1520x952")
        .config(common::TWO_STAGES)
        .start();
    let _windows = grids_with_windows(&compositor, 3);
    assert_eq!(
        top_bar_grids(&compositor),
        (
            vec![
                (Some(1), true, false),
                (Some(2), true, false),
                (Some(3), true, true)
            ],
            0
        ),
        "each with its number and cells, by number"
    );

    let shown = compositor.state().displays[0].top_bar_grids.clone();
    let shot = compositor.screenshot();
    assert_eq!(
        shot.pixel(((shown[2].x + 3) as usize, 16)),
        [210, 210, 210],
        "the current grid's number lit"
    );
    assert_eq!(
        shot.pixel(((shown[0].x + 3) as usize, 16)),
        [78, 82, 94],
        "another's not"
    );
    let middle = |g: &subline_ipc::TopBarGrid| (g.x + g.width - 8) as f64;
    click_at(&compositor, middle(&shown[0]), 16.0);
    assert_eq!(
        compositor.state().grid,
        1,
        "a click on another grid's cells goes there"
    );
    assert_eq!(where_now(&compositor).0, View::Cell);
    click_at(&compositor, (shown[1].x + 10) as f64, 16.0);
    assert_eq!(compositor.state().grid, 2, "and on its number");
    assert_eq!(
        top_bar_grids(&compositor).0,
        vec![
            (Some(1), true, false),
            (Some(2), true, true),
            (Some(3), true, false)
        ]
    );

    compositor.action(Action::Overview);
    compositor.wait_still();
    let shown = compositor.state().displays[0].top_bar_grids.clone();
    click_at(&compositor, middle(&shown[2]), 16.0);
    assert_eq!(
        (compositor.state().grid, where_now(&compositor)),
        (3, (View::Overview, false)),
        "from the overview it stays in the overview"
    );

    compositor.configure(&format!(
        "{}[top_bar]\ngrid_map = \"current\"\n",
        common::TWO_STAGES
    ));
    assert_eq!(
        top_bar_grids(&compositor),
        (vec![(Some(3), true, true)], 0),
        "current: the one shown only"
    );
}

#[test]
fn short_of_room_the_top_bar_shows_numbers_then_how_many_more() {
    let compositor = Compositor::new("600x1000")
        .config(common::TWO_STAGES)
        .start();
    let _windows = grids_with_windows(&compositor, 2);
    assert_eq!(
        top_bar_grids(&compositor),
        (vec![(Some(1), true, false), (Some(2), true, true)], 0),
        "two fit with their cells in a third of 600 px"
    );
    let _more = grids_with_windows_from(&compositor, 3, 5);
    compositor.send(subline_ipc::Request::Grid(3));
    assert_eq!(
        top_bar_grids(&compositor),
        (
            vec![
                (Some(1), false, false),
                (Some(2), false, false),
                (Some(3), true, true)
            ],
            2
        ),
        "the rest as numbers, as many as fit, then +2"
    );
}

/// Grids `from` to `to` on the display with the keyboard, a window in each, grid `to` shown.
fn grids_with_windows_from(
    compositor: &Compositor,
    from: usize,
    to: usize,
) -> Vec<common::client::TestWindow> {
    use std::sync::atomic::Ordering;
    (from..=to)
        .map(|g| {
            compositor.send(subline_ipc::Request::Grid(g));
            let w = common::client::TestWindow::open(
                &compositor.wayland,
                &format!("test.{g}"),
                0xff802020,
            );
            common::wait_for("drawn", || {
                (w.drawn_width.load(Ordering::Relaxed) > 0).then_some(())
            });
            w
        })
        .collect()
}

#[test]
fn a_brightness_key_held_keeps_stepping_until_let_go() {
    use std::fs;
    let compositor = Compositor::start("952x1520");
    fs::write(
        compositor.machine("sys/class/backlight/panel/max_brightness"),
        "1000\n",
    )
    .unwrap();
    fs::write(
        compositor.machine("sys/class/backlight/panel/brightness"),
        "200\n",
    )
    .unwrap();
    compositor.action(Action::ControlCenter);
    common::wait_for("the backlight read", || {
        (compositor.state().brightness == Some(200)).then_some(())
    });
    compositor.action(Action::ControlCenter);
    compositor.send(subline_ipc::Request::Key {
        code: 225,
        pressed: true,
    });
    // In thousandths; a step is 50.
    let level = || compositor.state().osd_level.unwrap_or(0);
    common::wait_for("more than one step while held", || {
        (level() >= 400).then_some(())
    });
    compositor.send(subline_ipc::Request::Key {
        code: 225,
        pressed: false,
    });
    compositor.wait_still();
    let at = level();
    std::thread::sleep(std::time::Duration::from_millis(400));
    assert_eq!(level(), at, "no step after letting go");
}

#[test]
fn the_edge_zones_meet_where_the_settings_put_them() {
    let compositor = portrait();
    let _w = with_window(&compositor);
    let pull = |x: f64| -> Vec<(u64, f64, f64)> {
        (0..8)
            .map(|i| (i * 16_000, x, 0.002 + 0.06 * i as f64))
            .collect()
    };
    let inward = |y: f64| -> Vec<(u64, f64, f64)> {
        (0..6)
            .map(|i| (i * 16_000, 0.998 - 0.03 * i as f64, y))
            .collect()
    };

    compositor.replay_finger(&pull(0.6));
    assert!(
        compositor.state().notifications,
        "0.6 along the top is its center third"
    );
    compositor.replay_finger(&[(0, 0.5, 0.8)]);
    compositor.replay_finger(&inward(0.62));
    compositor.wait_still();
    assert!(
        !compositor.state().osk,
        "0.62 down the right edge is above its bottom third"
    );

    compositor.configure("version = 1\n[edges]\ntop.right_start = 0.5\nright.bottom_start = 0.6\n");
    compositor.replay_finger(&pull(0.6));
    let state = compositor.state();
    assert!(
        state.control_center && !state.notifications,
        "the right zone starts at the middle now"
    );
    compositor.replay_finger(&[(0, 0.5, 0.8)]);
    compositor.replay_finger(&inward(0.62));
    compositor.wait_still();
    assert!(compositor.state().osk, "and the keyboard's from 0.6 down");
}

#[test]
fn a_tap_on_the_top_bar_goes_to_what_it_shows_whatever_the_zone() {
    use common::{client::TestWindow, wait_for};
    use std::sync::atomic::Ordering;
    let compositor = Compositor::new("952x1520")
        .config("version = 1\n[edges]\ntop.left_end = 0.2\ntop.right_start = 0.4\n")
        .start();
    let a = TestWindow::open(&compositor.wayland, "test.a", 0xff802020);
    wait_for("a drawn", || {
        (a.drawn_width.load(Ordering::Relaxed) > 0).then_some(())
    });
    let b = TestWindow::open(&compositor.wayland, "test.b", 0xff208020);
    wait_for("b drawn", || {
        (b.drawn_width.load(Ordering::Relaxed) > 0).then_some(())
    });
    compositor.wait_still();

    // test.a's icon is at x 452..472, in the top bar's center, where the zone is the right one.
    compositor.replay_finger(&[
        (0, 462.0 / 952.0, 4.0 / 1520.0),
        (16_000, 462.0 / 952.0, 16.0 / 1520.0),
    ]);
    compositor.wait_still();
    let state = compositor.state();
    assert_eq!(
        compositor.focused_app().as_deref(),
        Some("test.a"),
        "the tap is the icon's"
    );
    assert!(
        !state.control_center && !state.notifications,
        "and what the touch drew out is put back"
    );

    let pull: Vec<(u64, f64, f64)> = (0..8)
        .map(|i| (i * 16_000, 462.0 / 952.0, 0.002 + 0.06 * i as f64))
        .collect();
    compositor.replay_finger(&pull);
    assert!(
        compositor.state().control_center,
        "a pull from there is the zone's"
    );
}

#[test]
fn the_edge_zones_do_what_the_settings_bind_them_to() {
    let config = "version = 1\n[edges]\nleft.center = \"toggle-dock\"\nbottom.left = \"overview\"\nright.bottom = \"none\"\ntop.center = \"no-such-action\"\n";
    let compositor = Compositor::new("952x1520").config(config).start();
    let w = with_window(&compositor);
    let from_left = |y: f64, step: f64| -> Vec<(u64, f64, f64)> {
        (0..6)
            .map(|i| (i * 16_000, 0.002 + step * i as f64, y))
            .chain([(400_000, 0.002 + step * 5.0, y)])
            .collect()
    };
    let from_right = |y: f64| -> Vec<(u64, f64, f64)> {
        (0..6)
            .map(|i| (i * 16_000, 0.998 - 0.03 * i as f64, y))
            .collect()
    };
    let up = |x: f64| -> Vec<(u64, f64, f64)> {
        (0..8)
            .map(|i| (i * 16_000, x, 0.998 - 0.01 * i as f64))
            .chain([(600_000, x, 0.928)])
            .collect()
    };

    // 952 px are 123.7 mm across at this size's density: 0.02 a step is 2.5 mm.
    compositor.replay_finger(&from_left(0.5, 0.01));
    compositor.wait_still();
    assert!(
        !compositor.state().dock,
        "let go of at rest short of gesture's 15 mm: nothing"
    );
    compositor.replay_finger(&from_left(0.5, 0.04));
    compositor.wait_still();
    assert!(
        compositor.state().dock,
        "the left edge's center does what it is bound to, once"
    );
    compositor.action(Action::ToggleDock);

    // In the bound zone a tap and a drag along the edge (a scroll bar there) are the app's.
    use std::sync::atomic::Ordering;
    let (ups, cancels) = (
        w.touch.ups.load(Ordering::Relaxed),
        w.touch.cancels.load(Ordering::Relaxed),
    );
    compositor.replay_finger(&[(0, 0.002, 0.5)]);
    common::wait_for("the tap in the app", || {
        (w.touch.ups.load(Ordering::Relaxed) == ups + 1).then_some(())
    });
    let along: Vec<(u64, f64, f64)> = (0..12)
        .map(|i| (i * 16_000, 0.002, 0.45 + 0.01 * i as f64))
        .collect();
    let motions = w.touch.motions.load(Ordering::Relaxed);
    compositor.replay_finger(&along);
    common::wait_for("the drag along the edge in the app", || {
        (w.touch.ups.load(Ordering::Relaxed) == ups + 2).then_some(())
    });
    assert!(w.touch.motions.load(Ordering::Relaxed) > motions);
    assert_eq!(w.touch.cancels.load(Ordering::Relaxed), cancels);
    compositor.wait_still();
    assert!(
        !compositor.state().dock,
        "neither did what the zone is bound to"
    );

    compositor.replay_finger(&from_left(0.1, 0.04));
    compositor.wait_still();
    assert!(
        !compositor.state().dock,
        "the zone above it is bound to nothing"
    );

    compositor.replay_finger(&from_right(0.9));
    compositor.wait_still();
    assert!(!compositor.state().osk, "the keyboard's zone was unbound");

    compositor.replay_finger(&up(0.1));
    compositor.wait_still();
    assert_eq!(
        compositor.state().view,
        View::Overview,
        "the overview's pull from the bottom left"
    );
    reset(&compositor);
    compositor.wait_still();
    compositor.replay_finger(&up(0.5));
    compositor.wait_still();
    assert_eq!(
        (compositor.state().view, compositor.state().dock),
        (View::Cell, true),
        "the bottom's center is still the dock and home"
    );

    let pull: Vec<(u64, f64, f64)> = (0..8)
        .map(|i| (i * 16_000, 0.5, 0.002 + 0.06 * i as f64))
        .collect();
    compositor.replay_finger(&pull);
    let state = compositor.state();
    assert!(
        !state.notifications && !state.control_center,
        "a zone bound to no action there is does nothing"
    );
}
