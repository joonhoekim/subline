//! Fullscreen: a window over its whole display in the ribbon, its tile kept underneath.

mod common;

use std::sync::atomic::Ordering;

use common::{
    Compositor,
    client::{Ask, TestWindow},
    shell::{Anchor, KeyboardInteractivity, Layer, LayerSpec, TestLayer},
    wait_for,
};
use subline_ipc::{Action, Request};

const RED: (u32, [u8; 3]) = (0xffc02020, [0xc0, 0x20, 0x20]);
const GREEN: (u32, [u8; 3]) = (0xff20a040, [0x20, 0xa0, 0x40]);
const F11: u32 = 87;

fn open(compositor: &Compositor, app: &str, color: u32) -> TestWindow {
    let w = TestWindow::open(&compositor.wayland, app, color);
    wait_for(app, || (compositor.focused_app()? == app).then_some(()));
    wait_for("first buffer", || (w.drawn_width.load(Ordering::Relaxed) > 0).then_some(()));
    w
}

/// Configured so and drawn: the compositor has the buffer.
fn configured(w: &TestWindow, want: (u32, u32, bool)) {
    wait_for(&format!("drawn as configured {want:?}"), || (w.drawn() == want).then_some(()));
}

fn key(compositor: &Compositor, code: u32) {
    compositor.send(Request::KeyTap { code });
}

/// Whether the focused display's window of `app` is fullscreen, as IPC tells it.
fn fullscreen(compositor: &Compositor, app: &str) -> bool {
    let state = compositor.state();
    state.workspaces.iter().flat_map(|w| &w.columns).find(|c| c.window.app_id.as_deref() == Some(app)).is_some_and(|c| c.fullscreen)
}

#[test]
fn a_window_asking_covers_its_display_over_the_strip_and_a_bar() {
    let compositor = Compositor::start_rotated("1520x952", 0);
    let a = open(&compositor, "test.a", RED.0);
    let spec = LayerSpec { layer: Layer::Top, anchor: Anchor::TOP | Anchor::LEFT | Anchor::RIGHT, size: (0, 40), exclusive: 40, keyboard: KeyboardInteractivity::None, color: GREEN.0, popup: false };
    let bar = TestLayer::open(&compositor.wayland, spec);
    wait_for("the bar", || (bar.size() == (1520, 40)).then_some(()));
    configured(&a, (1520, 880, false));

    a.ask(Ask::Fullscreen(None));
    configured(&a, (1520, 952, true));
    assert!(fullscreen(&compositor, "test.a"));
    // The tile was as wide already: only the picture says the taller buffer has come.
    wait_for("drawn whole", || (compositor.screenshot().pixel((760, 940)) == RED.1).then_some(()));
    compositor.wait_still();
    let shot = compositor.screenshot();
    assert_eq!(shot.pixel((760, 10)), RED.1, "over the strip");
    assert_eq!(shot.pixel((760, 50)), RED.1, "over the bar");
    assert_eq!(shot.pixel((760, 940)), RED.1, "over the handle");
    assert_eq!(compositor.state().work_area, [0, 72, 1520, 880], "the others' room is as it was");

    a.ask(Ask::Unfullscreen);
    configured(&a, (1520, 880, false));
    assert!(!fullscreen(&compositor, "test.a"));
    compositor.wait_still();
    let shot = compositor.screenshot();
    assert_ne!(shot.pixel((760, 10)), RED.1, "the strip back");
    assert_eq!(shot.pixel((760, 50)), GREEN.1, "the bar back");
}

#[test]
fn f11_toggles_the_focused_window_and_focus_moving_on_lets_go() {
    let compositor = Compositor::start_rotated("1520x952", 0);
    let a = open(&compositor, "test.a", RED.0);
    let b = open(&compositor, "test.b", GREEN.0);
    configured(&b, (760, 920, false));

    key(&compositor, F11);
    configured(&b, (1520, 952, true));
    assert_eq!(a.configured(), (760, 920, false), "the other tile stays");
    assert!(!b.text.keys.lock().unwrap().contains(&(F11, true)), "the shell's key, not the app's");
    compositor.wait_still();
    assert_eq!(compositor.screenshot().pixel((100, 500)), GREEN.1, "over the other tile");

    key(&compositor, F11);
    configured(&b, (760, 920, false));

    compositor.action(Action::ToggleFullscreen);
    configured(&b, (1520, 952, true));
    compositor.action(Action::FocusColumnLeft);
    configured(&b, (760, 920, false));
    assert_eq!(compositor.focused_app().as_deref(), Some("test.a"));
    assert!(!fullscreen(&compositor, "test.b"));
}

#[test]
fn closing_a_fullscreen_window_gives_its_tile_back() {
    let compositor = Compositor::start_rotated("1520x952", 0);
    let a = open(&compositor, "test.a", RED.0);
    let b = open(&compositor, "test.b", GREEN.0);
    b.ask(Ask::Fullscreen(None));
    configured(&b, (1520, 952, true));
    drop(b);
    configured(&a, (1520, 920, false));
    assert_eq!(compositor.focused_app().as_deref(), Some("test.a"));
    compositor.wait_still();
    assert_ne!(compositor.screenshot().pixel((760, 10)), RED.1, "the strip");
}

#[test]
fn the_overview_shows_the_tile_and_the_ribbon_covers_again() {
    let compositor = Compositor::start_configured("1520x952", 0, common::TWO_STAGES);
    let _a = open(&compositor, "test.a", RED.0);
    let b = open(&compositor, "test.b", GREEN.0);
    b.ask(Ask::Fullscreen(None));
    configured(&b, (1520, 952, true));

    compositor.action(Action::Overview);
    configured(&b, (760, 920, false));
    assert!(fullscreen(&compositor, "test.b"), "still asked for");
    compositor.wait_still();

    // Out to the whole grid, then back to the ribbon.
    compositor.action(Action::Overview);
    compositor.action(Action::Overview);
    configured(&b, (1520, 952, true));
    compositor.wait_still();
    assert_eq!(compositor.screenshot().pixel((760, 10)), GREEN.1);
}

#[test]
fn a_fullscreen_window_moved_to_another_cell_stays_fullscreen() {
    let compositor = Compositor::start_rotated("1520x952", 0);
    let a = open(&compositor, "test.a", RED.0);
    a.ask(Ask::Fullscreen(None));
    configured(&a, (1520, 952, true));
    let cell = compositor.active_workspace();
    compositor.action(Action::MoveColumnRight);
    wait_for("the next cell", || (compositor.active_workspace() == cell + 1).then_some(()));
    assert!(fullscreen(&compositor, "test.a"));
    assert_eq!(a.configured(), (1520, 952, true));
    compositor.wait_still();
    assert_eq!(compositor.screenshot().pixel((760, 10)), RED.1);
}

#[test]
fn fullscreen_on_another_display_goes_to_its_grid() {
    let compositor = Compositor::start_rotated("1520x952,1280x720", 0);
    let _a = open(&compositor, "test.a", GREEN.0);
    let b = open(&compositor, "test.b", RED.0);
    b.ask(Ask::Fullscreen(Some("headless-2".into())));
    configured(&b, (1280, 720, true));
    let grids: Vec<usize> = compositor.state().grids.iter().map(|g| g.windows.len()).collect();
    assert_eq!(grids, [1, 1], "one window on each display");
    compositor.wait_still();
    assert_eq!(compositor.screenshot_of(Some("headless-2")).pixel((640, 10)), RED.1, "over the monitor's strip");
    assert_ne!(compositor.screenshot().pixel((760, 10)), GREEN.1, "the panel's strip stays");
}

#[test]
fn a_panel_pulled_over_a_fullscreen_window_brings_the_strip() {
    let compositor = Compositor::start_rotated("1520x952", 0);
    let a = open(&compositor, "test.a", RED.0);
    a.ask(Ask::Fullscreen(None));
    configured(&a, (1520, 952, true));
    compositor.wait_still();
    assert_eq!(compositor.screenshot().pixel((760, 10)), RED.1);

    compositor.action(Action::Notifications);
    compositor.wait_still();
    assert_ne!(compositor.screenshot().pixel((760, 10)), RED.1, "the strip over it with the panel");
    assert_eq!(a.configured(), (1520, 952, true), "the window stays as it is");

    compositor.action(Action::Notifications);
    compositor.wait_still();
    assert_eq!(compositor.screenshot().pixel((760, 10)), RED.1);
}

fn id_of(compositor: &Compositor, app: &str) -> u64 {
    compositor.state().workspaces.iter().flat_map(|w| &w.columns).find(|c| c.window.app_id.as_deref() == Some(app)).unwrap().window.id
}

#[test]
fn going_fullscreen_and_back_turns_from_the_tile_and_back_to_it() {
    let compositor = Compositor::start_configured("1520x952", 0, "version = 1\n[gesture]\nspring_omega = 8\n");
    let _a = open(&compositor, "test.a", RED.0);
    let b = open(&compositor, "test.b", GREEN.0);
    configured(&b, (760, 920, false));
    compositor.wait_still();
    let id = id_of(&compositor, "test.b");

    key(&compositor, F11);
    let turning = wait_for("b turning to the whole display", || compositor.state().displays[0].turning.iter().find(|t| t.id == id).cloned());
    assert!(turning.shown < 1000, "{turning:?}");
    configured(&b, (1520, 952, true));
    compositor.wait_still();
    assert_eq!(compositor.state().displays[0].turning, [], "at rest");
    let shot = compositor.screenshot();
    assert_eq!(shot.pixel((100, 500)), GREEN.1, "over the other tile");
    assert_eq!(shot.pixel((760, 10)), GREEN.1, "over the strip");

    key(&compositor, F11);
    let turning = wait_for("b turning back to its tile", || compositor.state().displays[0].turning.iter().find(|t| t.id == id).cloned());
    assert!(turning.shown < 1000, "{turning:?}");
    configured(&b, (760, 920, false));
    compositor.wait_still();
    assert_eq!(compositor.state().displays[0].turning, []);
    assert_eq!(compositor.screenshot().pixel((100, 500)), RED.1, "a's tile shows again");
}

#[test]
fn a_closed_fullscreen_window_fades_over_the_strip() {
    let compositor = Compositor::start_configured("1520x952", 0, "version = 1\n[gesture]\nspring_omega = 8\n");
    let _a = open(&compositor, "test.a", RED.0);
    let b = open(&compositor, "test.b", GREEN.0);
    b.ask(Ask::Fullscreen(None));
    configured(&b, (1520, 952, true));
    compositor.wait_still();

    drop(b);
    let closing = wait_for("b's ghost", || Some(compositor.state().displays[0].closing.clone()).filter(|c| !c.is_empty()));
    assert!(closing.iter().all(|&c| c > 0 && c <= 1000), "{closing:?}");
    compositor.wait_still();
    assert!(compositor.state().displays[0].closing.is_empty(), "the ghost is gone");
    assert_ne!(compositor.screenshot().pixel((760, 10)), GREEN.1, "the strip");
}

#[test]
fn the_hidden_strip_takes_no_taps_but_the_pulls_stay() {
    let compositor = Compositor::start_rotated("1520x952", 0);
    let a = open(&compositor, "test.a", RED.0);
    a.ask(Ask::Fullscreen(None));
    configured(&a, (1520, 952, true));
    compositor.wait_still();

    for x in [26.0, 57.0, 760.0, 1500.0] {
        compositor.replay_finger(&[(0, x / 1520.0, 8.0 / 952.0)]);
        compositor.wait_still();
        let state = compositor.state();
        assert_eq!((state.view, state.notifications, state.control_center), (subline_ipc::View::Ribbon, false, false), "a tap at x {x} over the hidden strip");
    }

    let pull = |x: f64| -> Vec<(u64, f64, f64)> { (0..8).map(|i| (i * 16_000, x, 0.002 + 0.06 * i as f64)).collect() };
    compositor.replay_finger(&pull(0.95));
    assert!(compositor.state().control_center, "a pull still brings the control center");
}
