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
fn a_grid_under_the_pad_comes_to_the_monitor_when_tapped() {
    let c = with_monitor("version = 1\n");
    c.send(Request::InputPad(true));
    let p = pad(&c);
    let numbers: Vec<usize> = p.grids.iter().map(|g| g.0).collect();
    assert_eq!(numbers, [1, 2], "the panel's grid and the monitor's");
    assert_eq!(
        c.state().displays[0].grid,
        0,
        "nothing moves when the pad comes up"
    );
    c.tap(mid(p.grids[0].1));
    wait_for("grid 1 on the monitor", || {
        (c.state().displays[1].grid == 0).then_some(())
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
