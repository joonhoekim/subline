//! Remote access: a remote desktop server's virtual pointer moves and clicks as a mouse, on the
//! display it was made for or across the arrangement, and its keyboard's keys are shortcuts.

mod common;

use std::sync::atomic::Ordering;

use subline_ipc::Request;

use common::{Compositor, client::TestWindow, remote::Remote, wait_for};

fn pointer(c: &Compositor) -> ([f64; 2], Option<String>) {
    let o = c.outputs();
    (o.pointer, o.pointer_output)
}

#[test]
fn a_remote_pointer_moves_and_clicks_as_a_mouse() {
    let c = Compositor::start("1280x800");
    let w = TestWindow::open(&c.wayland, "test.remote", 0xff3366cc);
    wait_for("the window", || {
        (c.focused_app()? == "test.remote").then_some(())
    });
    wait_for("its first buffer", || {
        (w.drawn_width.load(Ordering::Relaxed) > 0).then_some(())
    });
    wait_for("the cell view", || {
        (c.state().view == subline_ipc::View::Cell).then_some(())
    });
    c.wait_still();
    let mut remote = Remote::connect(&c.wayland, None);
    remote.to((640, 400), (1280, 800));
    wait_for("the pointer there", || {
        (pointer(&c).0 == [640.0, 400.0]).then_some(())
    });
    remote.click();
    wait_for("the window clicked", || {
        (w.pointer.buttons.load(Ordering::Relaxed) > 0).then_some(())
    });
    assert!(
        c.state().status.iter().any(|g| g == "remote"),
        "the top bar shows a remote is there"
    );
    drop(remote);
    wait_for("the mark gone with it", || {
        (!c.state().status.iter().any(|g| g == "remote")).then_some(())
    });
}

#[test]
fn on_the_display_it_was_made_for_or_across_them() {
    let c = Compositor::start("1280x800");
    c.send(Request::OutputAdd {
        size: [1000, 600],
        scale: None,
    });
    let second = wait_for("two displays", || {
        c.outputs().outputs.get(1).map(|o| o.name.clone())
    });
    let mut on_second = Remote::connect(&c.wayland, Some(1));
    on_second.to((500, 300), (1000, 600));
    wait_for("on the second display", || {
        (pointer(&c) == ([1780.0, 300.0], Some(second.clone()))).then_some(())
    });
    let mut across = Remote::connect(&c.wayland, None);
    across.to((100, 400), (2280, 800));
    wait_for("back on the first", || {
        (pointer(&c).0 == [100.0, 400.0]).then_some(())
    });
}

const SUPER: u32 = 125;
const SHIFT: u32 = 42;
const C: u32 = 46;
const ESC: u32 = 1;
const A: u32 = 30;

#[test]
fn its_keys_are_shortcuts_and_reach_the_app() {
    let c = Compositor::start("1280x800");
    let w = TestWindow::open_typing(&c.wayland, "test.typing", 0xff3366cc);
    wait_for("text input entered", || {
        w.text.entered.load(Ordering::Relaxed).then_some(())
    });
    c.wait_still();
    let mut remote = Remote::connect(&c.wayland, None);
    remote.keys(&[SUPER, SHIFT, C]);
    wait_for("Mod+Shift+C, the picker", || c.state().picker.map(|_| ()));
    remote.keys(&[ESC]);
    wait_for("Esc, gone", || c.state().picker.is_none().then_some(()));
    remote.keys(&[A]);
    wait_for("typed into the app", || {
        let typed = !w.text.committed.lock().unwrap().is_empty()
            || !w.text.preedit.lock().unwrap().is_empty()
            || w.text.keys.lock().unwrap().iter().any(|&(k, _)| k == A);
        typed.then_some(())
    });
}
