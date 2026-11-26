//! What lets a check drive the device paths without the device: sensor readings, screen power,
//! feedback told instead of felt, idle time, home's icons and closing a window by id.

mod common;

use std::{fs, sync::atomic::Ordering, time::Duration};

use common::{Compositor, client::TestWindow, wait_for};
use subline_ipc::{Action, Event, FeedbackKind, Request, Response, Socket, View};

#[test]
fn a_sensor_reading_turns_the_panel() {
    let compositor = Compositor::start("952x1520");
    let transform = || compositor.outputs().outputs[0].transform.clone();
    compositor.send(Request::Sensor("left-up".into()));
    assert_eq!(transform(), "90");
    compositor.wait_still();
    let shot = compositor.screenshot();
    assert_eq!(
        (shot.width, shot.height),
        (1520, 952),
        "the screenshot is upright, the mode turned"
    );
    compositor.send(Request::Sensor("normal".into()));
    assert_eq!(transform(), "normal");
    let reply = Socket::connect_to(&compositor.ipc)
        .unwrap()
        .send(&Request::Sensor("sideways".into()))
        .unwrap();
    assert!(
        reply.is_err(),
        "an unknown orientation is refused: {reply:?}"
    );
}

#[test]
fn the_screen_blanks_and_lights_on_request() {
    let compositor = Compositor::start("1520x952");
    compositor.action(Action::Overview);
    assert!(
        matches!(compositor.send(Request::HomeApps), Response::HomeApps(apps) if apps.is_empty()),
        "no icons out of home"
    );
    assert!(!compositor.state().screen_off);
    compositor.send(Request::ScreenPower(false));
    assert!(compositor.state().screen_off);
    compositor.send(Request::ScreenPower(true));
    assert!(!compositor.state().screen_off);
}

#[test]
fn idle_counts_from_the_last_input() {
    let compositor = Compositor::start("1520x952");
    std::thread::sleep(Duration::from_millis(400));
    assert!(compositor.state().idle_ms >= 400);
    compositor.send(Request::State);
    assert!(compositor.state().idle_ms >= 400, "asking is no input");
    compositor.pointer_by(5.0, 5.0);
    assert!(compositor.state().idle_ms < 400);
}

#[test]
fn a_stage_passed_under_the_finger_is_told_as_a_haptic_tick() {
    let compositor = Compositor::start("952x1520");
    let mut events = Socket::connect_to(&compositor.ipc).unwrap();
    assert_eq!(
        events.send(&Request::EventStream).unwrap(),
        Ok(Response::Handled)
    );
    compositor.replay("edge-bottom-45mm.jsonl");
    let tick = wait_for("a haptic event", || match events.read_event().ok()? {
        Event::Feedback {
            kind: FeedbackKind::Haptic,
            name,
            ..
        } => Some(name),
        _ => None,
    });
    assert_eq!(tick, "tick");
}

#[test]
fn home_lists_its_icons_where_a_tap_opens_them() {
    let data = std::env::temp_dir().join(format!("subline-hooks-{}", std::process::id()));
    let _ = fs::remove_dir_all(&data);
    fs::create_dir_all(data.join("applications")).unwrap();
    let marker = data.join("launched");
    let entry = format!(
        "[Desktop Entry]\nType=Application\nName=AAA Hooks\nExec=touch {}\n",
        marker.display()
    );
    fs::write(data.join("applications/test.hooks.desktop"), entry).unwrap();
    let compositor = Compositor::new("952x1520")
        .envs(&[("XDG_DATA_HOME", &data)])
        .start();
    wait_for("home", || {
        (compositor.state().view == View::Home).then_some(())
    });
    compositor.wait_still();
    let apps = match compositor.send(Request::HomeApps) {
        Response::HomeApps(apps) => apps,
        other => panic!("unexpected {other:?}"),
    };
    let app = apps
        .iter()
        .find(|a| a.id == "test.hooks")
        .expect("the test app among home's icons");
    let [x, y, w, h] = app.rect;
    compositor.tap(((x + w / 2) as f64 / 952.0, (y + h / 2) as f64 / 1520.0));
    wait_for("the launch", || marker.exists().then_some(()));
    let _ = fs::remove_dir_all(&data);
}

#[test]
fn a_window_closes_by_its_id() {
    let compositor = Compositor::start("1520x952");
    let a = TestWindow::open(&compositor.wayland, "test.a", 0xffcc3333);
    let id = wait_for("window a", || compositor.state().focused_window);
    compositor.send(Request::CloseWindow(id));
    wait_for("the close", || {
        a.closed.load(Ordering::Relaxed).then_some(())
    });
    let reply = Socket::connect_to(&compositor.ipc)
        .unwrap()
        .send(&Request::CloseWindow(id + 1000))
        .unwrap();
    assert!(reply.is_err(), "no such window: {reply:?}");
}

#[test]
fn without_libinput_no_input_device_is_listed() {
    let compositor = Compositor::start("1520x952");
    assert_eq!(
        compositor.send(Request::Inputs),
        Response::Inputs(Vec::new())
    );
}
