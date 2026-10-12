mod common;

use common::Compositor;
use subline_ipc::{Action, View};

/// The edge traces were recorded in portrait, the panel's native orientation.
fn portrait() -> Compositor {
    Compositor::start_rotated("952x1520", 0)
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
        View::Ribbon => {}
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
    common::wait_for("window drawn", || (w.drawn_width.load(Ordering::Relaxed) > 0).then_some(()));
    common::wait_for("ribbon", || (compositor.state().view == View::Ribbon).then_some(()));
    compositor.wait_still();
    w
}

#[test]
fn bottom_edge_three_stages() {
    let compositor = portrait();
    let _w = with_window(&compositor);
    // Judged by distance: under 25 mm the dock, 25-50 mm the overview, past 50 mm or a flick home.
    for (trace, view, dock) in [
        ("edge-bottom-19mm.jsonl", View::Ribbon, true),
        ("edge-bottom-45mm.jsonl", View::Overview, true),
        ("edge-bottom-flick.jsonl", View::Home, false),
        ("edge-bottom-72mm-rest.jsonl", View::Home, false),
        ("edge-bottom-back.jsonl", View::Ribbon, false),
        ("edge-bottom-dock-1.jsonl", View::Ribbon, true),
        ("edge-bottom-dock-2.jsonl", View::Ribbon, true),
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

#[test]
fn top_edge_strip_and_control_center() {
    let compositor = portrait();
    compositor.replay("edge-top-strip.jsonl");
    assert!(!compositor.state().control_center, "a short pull only peeks the strip");
    compositor.replay("edge-top-control-center.jsonl");
    assert!(compositor.state().control_center);
}

#[test]
fn control_center_closes_on_a_touch_outside() {
    let compositor = portrait();
    compositor.replay("edge-top-control-center.jsonl");
    assert!(compositor.state().control_center);
    // The panel hangs from the top right: x 584..944 from y 36 on a 952x1520 output.
    compositor.replay_finger(&[(0, 0.8, 100.0 / 1520.0)]);
    assert!(compositor.state().control_center, "a touch on the panel keeps it open");
    compositor.replay_finger(&[(0, 0.5, 0.6)]);
    assert!(!compositor.state().control_center);
}

#[test]
fn top_edge_zones_follow_the_strip() {
    use common::{client::TestWindow, wait_for};
    use std::sync::atomic::Ordering;
    let compositor = portrait();
    let a = TestWindow::open(&compositor.wayland, "test.a", 0xff802020);
    wait_for("a drawn", || (a.drawn_width.load(Ordering::Relaxed) > 0).then_some(()));
    let b = TestWindow::open(&compositor.wayland, "test.b", 0xff208020);
    wait_for("b drawn", || (b.drawn_width.load(Ordering::Relaxed) > 0).then_some(()));
    compositor.wait_still();
    assert_eq!(compositor.focused_app().as_deref(), Some("test.b"));
    let pull = |x: f64| -> Vec<(u64, f64, f64)> { (0..8).map(|i| (i * 16_000, x, 0.002 + 0.06 * i as f64)).collect() };

    // Two 20 px icons 8 px apart, centered: test.a's is at x 452..472, in the strip's 32 px.
    compositor.replay_finger(&[(0, 462.0 / 952.0, 16.0 / 1520.0)]);
    compositor.wait_still();
    assert_eq!(compositor.focused_app().as_deref(), Some("test.a"), "a tap on an icon goes to its column");

    compositor.replay_finger(&pull(0.5));
    let state = compositor.state();
    assert!(state.notifications && !state.control_center, "the center opens notifications");
    compositor.replay_finger(&[(0, 0.5, 0.8)]);
    assert!(!compositor.state().notifications, "a touch outside closes them");

    compositor.replay_finger(&pull(0.95));
    assert!(compositor.state().control_center, "the right opens control center");
    compositor.replay_finger(&[(0, 0.5, 0.8)]);

    compositor.replay_finger(&pull(0.03));
    assert_eq!(compositor.state().view, View::Overview, "a pull from the left opens the overview");
    compositor.action(Action::Overview);
    compositor.wait_still();
    compositor.replay_finger(&[(0, 0.03, 16.0 / 1520.0)]);
    assert_eq!(compositor.state().view, View::Home, "a tap on the left goes home");
}

#[test]
fn with_no_windows_the_overview_still_opens() {
    let compositor = portrait();
    assert_eq!(compositor.state().view, View::Home, "a session starts at home");
    compositor.replay("edge-bottom-45mm.jsonl");
    assert_eq!((compositor.state().view, compositor.state().dock), (View::Overview, true), "the bottom edge opens the empty grid's overview");
    compositor.wait_still();
    compositor.action(Action::Overview);
    assert!(compositor.state().whole, "and the whole grid after it");
    compositor.action(Action::Overview);
    assert_eq!(compositor.state().view, View::Home, "the third Mod+O leaves, to home as the ribbon has nothing");
    compositor.action(Action::Overview);
    compositor.wait_still();
    assert_eq!(compositor.state().view, View::Overview, "the shortcut opens it from home");
    compositor.replay_finger(&[(0, 0.5, 0.5)]);
    assert_eq!(compositor.state().view, View::Home, "a tap on the empty cell goes to it");

    let w = with_window(&compositor);
    assert_eq!(compositor.state().view, View::Ribbon, "the first window takes the screen once drawn");
    drop(w);
    common::wait_for("home again", || (compositor.state().view == View::Home).then_some(()));
}
