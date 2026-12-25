//! Key sounds as told by `feedback` events: by class, as the settings turn each class, and the
//! same for every character of a password.

mod common;

use std::path::Path;

use common::{Compositor, client::TestWindow, keys, wait_for};
use subline_ipc::{Action, Event, FeedbackKind, Request, Response, Socket};

fn listen(compositor: &Compositor) -> Socket {
    let mut events = Socket::connect_to(&compositor.ipc).unwrap();
    assert_eq!(
        events.send(&Request::EventStream).unwrap(),
        Ok(Response::Handled)
    );
    events
}

/// The next `n` key sounds told, by name and whether on.
fn heard(events: &mut Socket, n: usize) -> Vec<(String, bool)> {
    let mut heard = Vec::new();
    while heard.len() < n {
        if let Event::Feedback {
            kind: FeedbackKind::Sound,
            name,
            on,
        } = events.read_event().unwrap()
            && name.starts_with("key-")
        {
            heard.push((name, on));
        }
    }
    heard
}

#[test]
fn a_class_sounds_as_its_setting_says() {
    let config = "version = 1\n[keyboard]\nsound = true\nsound_modifier = \"none\"\nsound_space_volume = 0\n";
    let compositor = Compositor::new("952x1520").config(config).start();
    let _w = TestWindow::open_typing(&compositor.wayland, "test.typing", 0xff202020);
    wait_for("keyboard up", || compositor.state().osk.then_some(()));
    compositor.wait_still();
    let mut events = listen(&compositor);
    compositor.tap(keys::letter('q'));
    compositor.tap(keys::key(keys::Layer::Hangul, "Ctrl"));
    compositor.tap(keys::key_where(keys::Layer::Hangul, |_, a| {
        *a == subline_osk_layout::Action::Space
    }));
    let on = |name: &str, on: bool| (name.to_owned(), on);
    assert_eq!(
        heard(&mut events, 3),
        [
            on("key-letter", true),
            on("key-modifier", false),
            on("key-space", false)
        ]
    );
}

#[test]
fn a_password_sounds_the_same_for_every_character() {
    let compositor = Compositor::new("952x1520")
        .envs(&[("SUBLINE_TEST_PASSWORD", Path::new("qwe"))])
        .config("version = 1\n[keyboard]\nsound = true\n")
        .start();
    compositor.action(Action::Lock);
    wait_for("locked", || compositor.state().locked.then_some(()));
    compositor.tap((0.5, 0.45));
    wait_for("keyboard up", || compositor.state().osk.then_some(()));
    compositor.wait_still();
    let mut events = listen(&compositor);
    compositor.tap(keys::letter('q'));
    compositor.tap(keys::key_where(keys::Layer::Latin, |_, a| {
        *a == subline_osk_layout::Action::Space
    }));
    compositor.tap(keys::key(keys::Layer::Latin, "1"));
    compositor.tap(keys::key(keys::Layer::Latin, "⌫"));
    let names: Vec<String> = heard(&mut events, 4).into_iter().map(|(n, _)| n).collect();
    assert_eq!(
        names,
        ["key-letter", "key-letter", "key-letter", "key-backspace"]
    );
}
