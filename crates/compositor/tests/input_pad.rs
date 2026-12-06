//! The input pad: the touch display as another display's keyboard and touchpad. The panel is
//! 1280x800 at scale 1 and touched as it stands; the monitor comes right of it.

mod common;

use common::{Compositor, wait_for};
use subline_ipc::{InputPad, Request};

const W: f64 = 1280.0;
const H: f64 = 800.0;

fn pad(c: &Compositor) -> InputPad {
    wait_for("the input pad", || c.state().input_pad)
}

fn mid([x, y, w, h]: [i32; 4]) -> (f64, f64) {
    (
        (x as f64 + w as f64 / 2.0) / W,
        (y as f64 + h as f64 / 2.0) / H,
    )
}

fn with_monitor(config: &str) -> Compositor {
    let c = Compositor::new("1280x800").config(config).start();
    c.send(Request::OutputAdd {
        size: [1920, 1080],
        scale: None,
    });
    wait_for("the monitor", || {
        (c.outputs().outputs.len() == 2).then_some(())
    });
    c
}

#[test]
fn the_pad_moves_the_pointer_on_the_monitor_and_types_there() {
    let c = with_monitor("version = 1\n");
    assert!(
        c.state().input_pad.is_none(),
        "neither asked nor on by itself"
    );
    c.send(Request::InputPad(true));
    let p = pad(&c);
    assert!(p.keys);
    wait_for("the keyboard up on the pad", || c.state().osk.then_some(()));
    let outputs = c.outputs();
    assert_eq!(
        outputs.pointer_output.as_deref(),
        Some("headless-2"),
        "the pointer leaves the pad"
    );
    let before = outputs.pointer;

    let (x, y) = mid(p.touchpad);
    let steps: Vec<_> = (0..=10)
        .map(|i| {
            (
                i * 16_000,
                0,
                if i == 0 { "down" } else { "motion" },
                (x + i as f64 * 0.01, y),
            )
        })
        .chain([(176_000, 0, "up", (0.0, 0.0))])
        .collect();
    c.replay_events(&steps);
    let after = c.outputs();
    assert!(
        after.pointer[0] > before[0] + 50.0,
        "a finger to the right moves the pointer right: {before:?} {:?}",
        after.pointer
    );
    assert_eq!(after.pointer_output.as_deref(), Some("headless-2"));

    c.pointer_by(-5000.0, 0.0);
    assert_eq!(
        c.outputs().pointer_output.as_deref(),
        Some("headless-2"),
        "a mouse cannot go onto the pad either"
    );

    c.tap(mid(p.toggle));
    wait_for("the keyboard put away", || {
        (!c.state().osk && c.state().input_pad.is_some_and(|p| !p.keys)).then_some(())
    });
    let whole = pad(&c).touchpad;
    assert!(
        whole[3] > p.touchpad[3],
        "the touchpad takes the keyboard's room"
    );
}

#[test]
fn the_keyboard_comes_back_by_its_button_and_goes_swept_down() {
    let c = with_monitor("version = 1\n");
    c.send(Request::InputPad(true));
    let p = pad(&c);
    wait_for("the keyboard up on the pad", || c.state().osk.then_some(()));
    c.wait_still();
    let keys_top = (p.touchpad[1] + p.touchpad[3]) as f64 / H;
    c.replay_finger(&common::drag((0.5, keys_top + 0.1), (0.5, 0.99), 120));
    wait_for("swept down, the keyboard goes", || {
        (!c.state().osk && c.state().input_pad.is_some_and(|p| !p.keys)).then_some(())
    });
    c.wait_still();
    c.tap(mid(pad(&c).toggle));
    wait_for("the button brings it back", || {
        (c.state().osk && c.state().input_pad.is_some_and(|p| p.keys)).then_some(())
    });
    assert_eq!(pad(&c).touchpad, p.touchpad, "the touchpad as it was");
}

#[test]
fn three_and_four_fingers_on_the_pad_are_the_monitors_gestures() {
    let c = with_monitor("version = 1\n");
    c.send(Request::InputPad(true));
    let p = pad(&c);
    c.tap(mid(p.toggle));
    wait_for("the keyboard put away", || {
        c.state().input_pad.is_some_and(|p| !p.keys).then_some(())
    });
    let _a = c.open("test.a", 0xff808080);
    c.wait_still();
    let monitor = |c: &Compositor| c.state().displays.remove(1);
    let cell = monitor(&c).cell;
    common::swipe(&c, common::three_fingers(0, (0.7, 0.55), (0.3, 0.55), 160));
    wait_for("the monitor's cell to the right", || {
        (monitor(&c).cell == common::at(cell.x + 1, cell.y)).then_some(())
    });
    c.wait_still();
    assert_eq!(
        c.state().displays[0].cell,
        common::at(0, 0),
        "the pad's own grid stays"
    );

    common::swipe(
        &c,
        common::four_pinch(1_000_000, (0.5, 0.55), 1.0, 0.4, 160, 0),
    );
    wait_for("the monitor's overview", || {
        (monitor(&c).view == Some(subline_ipc::View::Overview)).then_some(())
    });
}

#[test]
fn the_lock_takes_the_panel_and_gives_the_pad_back() {
    let c = Compositor::new("1280x800")
        .envs(&[("SUBLINE_TEST_PASSWORD", std::path::Path::new("pw"))])
        .start();
    c.send(Request::OutputAdd {
        size: [1920, 1080],
        scale: None,
    });
    wait_for("the monitor", || {
        (c.outputs().outputs.len() == 2).then_some(())
    });
    c.send(Request::InputPad(true));
    pad(&c);
    c.action(subline_ipc::Action::Lock);
    wait_for("locked, the pad stands back", || {
        let s = c.state();
        (s.locked && s.input_pad.is_none()).then_some(())
    });
    c.send(Request::Power(subline_ipc::PowerHook::Unlock));
    wait_for("unlocked", || (!c.state().locked).then_some(()));
    pad(&c);
}

#[test]
fn a_grid_under_the_pad_comes_to_the_monitor_when_tapped() {
    let c = with_monitor("version = 1\n");
    c.send(Request::InputPad(true));
    let p = pad(&c);
    let numbers: Vec<usize> = p.grids.iter().map(|g| g.0).collect();
    assert_eq!(numbers, [1, 2], "the panel's grid and the monitor's");
    assert_eq!(
        c.state().displays[0].grid,
        1,
        "nothing moves when the pad comes up"
    );
    c.tap(mid(p.grids[0].1));
    wait_for("grid 1 on the monitor", || {
        (c.state().displays[1].grid == 1).then_some(())
    });
}

#[test]
fn the_pad_goes_with_the_monitor_and_comes_as_the_settings_say() {
    let c = with_monitor("version = 1\n");
    c.send(Request::InputPad(true));
    pad(&c);
    c.send(Request::OutputRemove {
        name: "headless-2".into(),
    });
    wait_for("the pad gone", || {
        c.state().input_pad.is_none().then_some(())
    });
    c.send(Request::OutputAdd {
        size: [1920, 1080],
        scale: None,
    });
    std::thread::sleep(std::time::Duration::from_millis(300));
    assert!(
        c.state().input_pad.is_none(),
        "unplugged, it is off until asked again"
    );

    let c = with_monitor("version = 1\n[input_pad]\nauto = true\n");
    pad(&c);

    let c = with_monitor("version = 1\n[input_pad]\nask = true\n");
    wait_for("the question", || {
        c.state()
            .notification_list
            .iter()
            .any(|n| n.summary == "이 화면을 입력판으로 쓸까요?")
            .then_some(())
    });
    assert!(c.state().input_pad.is_none());
}

#[test]
fn the_top_bar_stays_over_the_pad_and_its_control_center_turns_the_pad_off() {
    let c = with_monitor("version = 1\n");
    c.send(Request::InputPad(true));
    let p = pad(&c);
    assert!(
        p.grids[0].1[1] >= 32,
        "the grids under the top bar: {:?}",
        p.grids
    );
    let pull: Vec<_> = (0..=12)
        .map(|i| {
            (
                i * 16_000,
                0,
                if i == 0 { "down" } else { "motion" },
                (0.95, 0.002 + i as f64 * 0.03),
            )
        })
        .chain([(208_000, 0, "up", (0.0, 0.0))])
        .collect();
    c.replay_events(&pull);
    c.wait_still();
    let cc = c.cc();
    assert!(
        cc.tiles.iter().any(|t| t.name == "input_pad"),
        "the way back is there while the pad is on: {:?}",
        cc.tiles.iter().map(|t| &t.name).collect::<Vec<_>>()
    );
    assert!(
        !cc.tiles.iter().any(|t| t.name == "lock"),
        "the lock is in the power menu"
    );
    c.cc_tap("tile:input_pad");
    wait_for("the pad off", || {
        c.state().input_pad.is_none().then_some(())
    });
}
