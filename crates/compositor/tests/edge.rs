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
        View::Overview => compositor.action(Action::Overview),
        View::Ribbon => {}
    }
    if compositor.state().dock {
        compositor.action(Action::ToggleDock);
    }
    if compositor.state().control_center {
        compositor.action(Action::ControlCenter);
    }
}

#[test]
fn bottom_edge_three_stages() {
    let compositor = portrait();
    // Judged by distance (4장): under 25 mm the dock, 25-50 mm the overview, past 50 mm or a flick home.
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
    // The panel spans x 212..740, y 40..216 on a 952x1520 output.
    compositor.replay_finger(&[(0, 0.5, 100.0 / 1520.0)]);
    assert!(compositor.state().control_center, "a touch on the panel keeps it open");
    compositor.replay_finger(&[(0, 0.5, 0.6)]);
    assert!(!compositor.state().control_center);
}
