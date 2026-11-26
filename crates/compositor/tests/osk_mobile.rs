mod common;

use std::sync::atomic::Ordering;

use common::{
    Compositor,
    client::TestWindow,
    keys::{key_sized, mobile, mobile_char},
    wait_for,
};
use subline_osk_layout::{Action, Layer, Style};

const MOBILE: &str = "version = 1\n[keyboard]\nstyle_portrait = \"mobile\"\n";

fn typing() -> (Compositor, TestWindow) {
    let compositor = Compositor::new("952x1520").config(MOBILE).start();
    let w = TestWindow::open_typing(&compositor.wayland, "test.typing", 0xff202020);
    wait_for("text input entered", || {
        w.text.entered.load(Ordering::Relaxed).then_some(())
    });
    wait_for("keyboard up", || compositor.state().osk.then_some(()));
    compositor.wait_still();
    (compositor, w)
}

#[test]
fn hangul_and_latin_on_the_mobile_board() {
    let (compositor, w) = typing();
    let text = || {
        format!(
            "{}|{}",
            w.text.committed.lock().unwrap(),
            w.text.preedit.lock().unwrap()
        )
    };
    for c in "gksrmf".chars() {
        compositor.tap(mobile_char(Layer::Hangul, c));
    }
    wait_for("한 then 글", || (text() == "한|글").then_some(()));
    compositor.tap(mobile(Layer::Hangul, "한/영"));
    for c in "hi".chars() {
        compositor.tap(mobile_char(Layer::Latin, c));
    }
    compositor.tap(mobile(Layer::Latin, "⇧"));
    compositor.tap(mobile_char(Layer::Latin, 'a'));
    wait_for("한글hiA", || (text() == "한글hiA|").then_some(()));
}

#[test]
fn the_symbol_pages_and_back() {
    let (compositor, w) = typing();
    let text = || {
        format!(
            "{}|{}",
            w.text.committed.lock().unwrap(),
            w.text.preedit.lock().unwrap()
        )
    };
    // 123 tapped on its own keeps the symbols up, #+= turns to the second page, 123 back.
    compositor.tap(mobile(Layer::Hangul, "123"));
    compositor.tap(mobile_char(Layer::Symbols, '1'));
    compositor.tap(mobile(Layer::Symbols, "#+="));
    compositor.tap(mobile_char(Layer::Symbols2, '['));
    compositor.tap(mobile_char(Layer::Symbols2, ']'));
    compositor.tap(mobile(Layer::Symbols2, "123"));
    compositor.tap(mobile_char(Layer::Symbols, '?'));
    compositor.tap(mobile(Layer::Symbols, "ABC"));
    compositor.tap(mobile_char(Layer::Hangul, 'q'));
    wait_for("1[]? then ㅂ", || (text() == "1[]?|ㅂ").then_some(()));
}

#[test]
fn ctrl_c_through_the_function_page() {
    const CTRL: u32 = 29;
    const C: u32 = 46;
    const F5: u32 = 63;
    let (compositor, w) = typing();
    let keys = || w.text.keys.lock().unwrap().clone();
    compositor.tap(mobile(Layer::Hangul, "123"));
    compositor.tap(mobile(Layer::Symbols, "Fn"));
    compositor.tap(mobile(Layer::Function, "F5"));
    wait_for("F5", || (keys() == [(F5, true), (F5, false)]).then_some(()));
    // Ctrl latched on the function page brings the letters back for the letter it goes with.
    compositor.tap(mobile(Layer::Function, "Ctrl"));
    compositor.tap(mobile_char(Layer::Hangul, 'c'));
    wait_for("Ctrl+C", || (keys().len() == 6).then_some(()));
    assert_eq!(
        keys()[2..],
        [(CTRL, true), (C, true), (C, false), (CTRL, false)]
    );
    assert_eq!(*w.text.committed.lock().unwrap(), "");
}

#[test]
fn the_keyboard_as_tall_as_set() {
    let compositor = Compositor::new("952x1520")
        .config("version = 1\n[keyboard]\nstyle_portrait = \"mobile\"\nheight_portrait = 1.4\n")
        .start();
    let w = TestWindow::open_typing(&compositor.wayland, "test.typing", 0xff202020);
    wait_for("keyboard up", || compositor.state().osk.then_some(()));
    compositor.wait_still();
    let tall = |c| {
        key_sized(Style::Mobile, Layer::Latin, 350.0, move |_, a| {
            a == Action::Char(c)
        })
    };
    compositor.tap(mobile(Layer::Hangul, "한/영"));
    wait_for("Latin", || (!compositor.state().osk_hangul).then_some(()));
    // q on the taller board stands over where a's row is on the default one.
    compositor.tap(tall('q'));
    compositor.tap(tall('z'));
    wait_for("qz", || {
        (*w.text.committed.lock().unwrap() == "qz").then_some(())
    });
    compositor.configure("[keyboard]\nstyle_portrait = \"mobile\"\nheight_portrait = 0.7\n");
    compositor.wait_still();
    let short = |c| {
        key_sized(Style::Mobile, Layer::Latin, 175.0, move |_, a| {
            a == Action::Char(c)
        })
    };
    compositor.tap(short('q'));
    wait_for("qzq", || {
        (*w.text.committed.lock().unwrap() == "qzq").then_some(())
    });
}

#[test]
fn each_key_class_is_told_as_its_sound() {
    use subline_ipc::{Event, FeedbackKind, Request, Response, Socket};
    let compositor = Compositor::new("952x1520")
        .config("version = 1\n[keyboard]\nstyle_portrait = \"mobile\"\nsound = true\n")
        .start();
    let _w = TestWindow::open_typing(&compositor.wayland, "test.typing", 0xff202020);
    wait_for("keyboard up", || compositor.state().osk.then_some(()));
    compositor.wait_still();
    let mut events = Socket::connect_to(&compositor.ipc).unwrap();
    assert_eq!(
        events.send(&Request::EventStream).unwrap(),
        Ok(Response::Handled)
    );
    for label in ["ㅂ", "⇧", "123"] {
        compositor.tap(mobile(Layer::Hangul, label));
    }
    compositor.tap(mobile(Layer::Symbols, "ABC"));
    compositor.tap(common::keys::key_on(
        Style::Mobile,
        Layer::Hangul,
        |_, a| a == Action::Space,
    ));
    compositor.tap(mobile(Layer::Hangul, "⏎"));
    compositor.tap(mobile(Layer::Hangul, "⌫"));
    let mut heard = Vec::new();
    while heard.len() < 7 {
        if let Event::Feedback {
            kind: FeedbackKind::Sound,
            name,
            on,
        } = events.read_event().unwrap()
        {
            assert!(on, "{name} on");
            heard.push(name);
        }
    }
    assert_eq!(
        heard,
        [
            "key-letter",
            "key-modifier",
            "key-layer",
            "key-layer",
            "key-space",
            "key-enter",
            "key-backspace"
        ]
    );
}
