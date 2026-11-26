//! The colour picker: from control center or its action, a still picture with a magnifier; the
//! pixel picked copied in a format, every format, or shown with a copy button for each.

mod common;

use std::sync::atomic::Ordering;

use subline_ipc::{Action, PickerState, Request, Response, Socket};

use common::{Compositor, client::TestWindow, wait_for};

const ESC: u32 = 1;
const ENTER: u32 = 28;
const SHIFT: u32 = 42;
const RIGHT: u32 = 106;
const DOWN: u32 = 108;
const TWO: u32 = 3;

fn ready(c: &Compositor) -> PickerState {
    wait_for("the picker's picture", || {
        c.state().picker.filter(|p| p.ready)
    })
}

fn gone(c: &Compositor) {
    wait_for("the picker gone", || {
        c.state().picker.is_none().then_some(())
    });
}

fn text(c: &Compositor) -> String {
    String::from_utf8(
        common::clip::read(&c.wayland, "text/plain;charset=utf-8").expect("text on the clipboard"),
    )
    .unwrap()
}

fn button(state: &PickerState, name: &str) -> [i32; 4] {
    state
        .buttons
        .iter()
        .find(|b| b.name == name)
        .unwrap_or_else(|| panic!("no {name} in {:?}", state.buttons))
        .rect
}

#[test]
fn a_click_copies_the_colour_under_the_magnifier_as_hex() {
    let c = Compositor::start("1280x800");
    let _w = c.open_still("test.picker", 0xff3366cc);
    c.pointer_to((0.5, 0.5));
    let told = c.state().notification_list.len();
    c.action(Action::PickColor);
    let picker = ready(&c);
    assert_eq!(picker.px, Some([640, 400]), "under the pointer");
    assert_eq!(picker.color, Some([0x33, 0x66, 0xcc]));
    assert_eq!(
        picker
            .buttons
            .iter()
            .map(|b| b.name.as_str())
            .collect::<Vec<_>>(),
        ["close"]
    );

    c.pointer_by(-600.0, -390.0);
    wait_for("the magnifier follows the pointer", || {
        (c.state().picker?.px == Some([40, 10])).then_some(())
    });
    c.pointer_by(600.0, 390.0);
    wait_for("back on the window", || {
        (c.state().picker?.px == Some([640, 400])).then_some(())
    });
    c.click();
    gone(&c);
    assert_eq!(text(&c), "#3366cc");
    wait_for("in the clipboard history", || {
        match c.send(Request::ClipboardList) {
            Response::Clipboard(list) => list
                .first()
                .is_some_and(|e| e.text == "#3366cc")
                .then_some(()),
            _ => None,
        }
    });
    wait_for("told", || {
        (c.state().notification_list.len() > told).then_some(())
    });
    assert!(
        c.state()
            .notification_list
            .iter()
            .any(|n| n.summary == "색을 복사했어요" && n.body == "#3366cc")
    );

    // Again, the action closes it, and so does Esc.
    c.action(Action::PickColor);
    ready(&c);
    c.action(Action::PickColor);
    gone(&c);
    c.action(Action::PickColor);
    ready(&c);
    c.key(ESC);
    gone(&c);
}

#[test]
fn the_keys_move_a_pixel_and_the_format_is_the_settings() {
    let c = Compositor::start("1280x800");
    let _w = c.open_still("test.picker", 0xff3366cc);
    c.configure("version = 1\n[picker]\nformat = \"hsl\"\n");
    c.pointer_to((0.5, 0.5));
    c.action(Action::PickColor);
    assert_eq!(ready(&c).px, Some([640, 400]));
    c.key(RIGHT);
    wait_for("a pixel right", || {
        (c.state().picker?.px == Some([641, 400])).then_some(())
    });
    c.send(Request::Key {
        code: SHIFT,
        pressed: true,
    });
    c.key(DOWN);
    c.send(Request::Key {
        code: SHIFT,
        pressed: false,
    });
    wait_for("ten down", || {
        (c.state().picker?.px == Some([641, 410])).then_some(())
    });
    c.key(ENTER);
    gone(&c);
    assert_eq!(text(&c), "hsl(220, 60%, 50%)");

    c.configure("version = 1\n[picker]\nresult = \"copy-all\"\n");
    c.action(Action::PickColor);
    ready(&c);
    c.key(ENTER);
    gone(&c);
    assert_eq!(
        text(&c),
        "#3366cc\nrgb(51, 102, 204)\nhsl(220, 60%, 50%)\nhsv(220, 75%, 80%)"
    );
}

#[test]
fn shown_each_format_has_its_copy_button() {
    let c = Compositor::start("1280x800");
    let _w = c.open_still("test.picker", 0xff3366cc);
    c.configure("version = 1\n[picker]\nresult = \"show\"\n");
    c.action(Action::PickColor);
    ready(&c);
    c.tap(c.at_px((300.0, 300.0)));
    let shown = wait_for("the result", || {
        c.state().picker.filter(|p| !p.rows.is_empty())
    });
    let values: Vec<&str> = shown.rows.iter().map(|r| r.value.as_str()).collect();
    assert_eq!(
        values,
        [
            "#3366cc",
            "rgb(51, 102, 204)",
            "hsl(220, 60%, 50%)",
            "hsv(220, 75%, 80%)"
        ]
    );
    assert!(shown.rows.iter().all(|r| !r.copied));

    c.tap_rect(button(&shown, "copy:rgb"));
    wait_for("rgb copied", || {
        c.state()
            .picker?
            .rows
            .iter()
            .find(|r| r.format == "rgb")?
            .copied
            .then_some(())
    });
    assert_eq!(text(&c), "rgb(51, 102, 204)");
    c.key(TWO);
    wait_for("the second key copies rgb too", || {
        c.state()
            .picker?
            .rows
            .iter()
            .find(|r| r.format == "rgb")?
            .copied
            .then_some(())
    });
    c.tap_rect(button(&shown, "copy:hsv"));
    wait_for("hsv copied", || {
        c.state()
            .picker?
            .rows
            .iter()
            .find(|r| r.format == "hsv")?
            .copied
            .then_some(())
    });
    assert_eq!(text(&c), "hsv(220, 75%, 80%)");
    c.tap(c.at_px((200.0, 600.0)));
    gone(&c);
}

#[test]
fn from_control_center_once_it_is_away() {
    let c = Compositor::start("1280x800");
    let _w = c.open_still("test.picker", 0xff3366cc);
    c.action(Action::ControlCenter);
    c.cc();
    c.wait_still();
    c.cc_tap("tile:color_picker");
    let picker = ready(&c);
    assert!(c.state().control.is_none(), "the panel went in first");
    c.tap_rect(button(&picker, "close"));
    gone(&c);
}

#[test]
fn asked_through_ipc_it_answers_and_copies_nothing() {
    let c = Compositor::start("1280x800");
    let _w = c.open_still("test.picker", 0xff3366cc);
    let ipc = c.ipc.clone();
    let asked = std::thread::spawn(move || {
        Socket::connect_to(&ipc)
            .unwrap()
            .send_within(&Request::PickColor, None)
            .unwrap()
            .unwrap()
    });
    ready(&c);
    c.tap(c.at_px((640.0, 400.0)));
    assert_eq!(
        asked.join().unwrap(),
        Response::Color(Some([0x33, 0x66, 0xcc]))
    );
    gone(&c);
    assert!(
        common::clip::read(&c.wayland, "text/plain;charset=utf-8").is_none(),
        "nothing copied"
    );

    let ipc = c.ipc.clone();
    let asked = std::thread::spawn(move || {
        Socket::connect_to(&ipc)
            .unwrap()
            .send_within(&Request::PickColor, None)
            .unwrap()
            .unwrap()
    });
    ready(&c);
    c.key(ESC);
    assert_eq!(asked.join().unwrap(), Response::Color(None));
}

#[test]
fn its_keys_never_reach_the_app() {
    let c = Compositor::start("1280x800");
    let w = TestWindow::open_typing(&c.wayland, "test.typing", 0xff3366cc);
    wait_for("text input entered", || {
        w.text.entered.load(Ordering::Relaxed).then_some(())
    });
    c.wait_still();
    c.action(Action::PickColor);
    ready(&c);
    c.key(RIGHT);
    c.send(Request::KeyTap { code: ENTER });
    gone(&c);
    c.send(Request::KeyTap { code: 30 });
    wait_for("the app's key after", || {
        (w.text.keys.lock().unwrap().iter().any(|&(k, _)| k == 30)
            || !w.text.committed.lock().unwrap().is_empty()
            || !w.text.preedit.lock().unwrap().is_empty())
        .then_some(())
    });
    let keys = w.text.keys.lock().unwrap().clone();
    let committed = w.text.committed.lock().unwrap().clone();
    assert!(
        !keys.iter().any(|&(k, _)| k == ENTER || k == RIGHT),
        "{keys:?}"
    );
    assert!(!committed.contains('\n'), "{committed:?}");
}
