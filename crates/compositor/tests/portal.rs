//! subline's portal backend called on a bus of the test's own, as xdg-desktop-portal calls it:
//! apps' inhibits holding the idle steps, apps' global shortcuts heard from the keys, and the
//! screen sharing picker xdg-desktop-portal-wlr runs.

mod common;

use std::{
    collections::HashMap,
    io::Write,
    process::{Command, Stdio},
    sync::atomic::Ordering,
};

use common::{Bus, Compositor, client::TestWindow, wait_for};
use subline_ipc::{PowerHook, Request, Response, ShareTarget};
use zbus::{
    MatchRule,
    blocking::{Connection, MessageIterator},
    message::Type,
    zvariant::{ObjectPath, OwnedValue, Value},
};

const DEST: &str = "org.freedesktop.impl.portal.desktop.subline";
const PATH: &str = "/org/freedesktop/portal/desktop";
const INHIBIT: &str = "org.freedesktop.impl.portal.Inhibit";
const SHORTCUTS: &str = "org.freedesktop.impl.portal.GlobalShortcuts";

/// A connection to the bus, as the portal has, once the backend is on it.
fn portal(bus: &Bus) -> Connection {
    let conn = zbus::blocking::connection::Builder::address(bus.address.as_str())
        .unwrap()
        .build()
        .unwrap();
    let dbus = zbus::blocking::fdo::DBusProxy::new(&conn).unwrap();
    wait_for("the portal backend", || {
        dbus.name_has_owner(DEST.try_into().unwrap())
            .ok()
            .filter(|&on| on)
    });
    conn
}

fn path(p: &str) -> ObjectPath<'_> {
    ObjectPath::try_from(p).unwrap()
}

fn inhibit(conn: &Connection, handle: &str, app: &str, flags: u32) {
    let options: HashMap<&str, Value> = HashMap::new();
    conn.call_method(
        Some(DEST),
        PATH,
        Some(INHIBIT),
        "Inhibit",
        &(path(handle), app, "", flags, options),
    )
    .unwrap();
}

fn close(conn: &Connection, object: &str, iface: &str) {
    conn.call_method(Some(DEST), object, Some(iface), "Close", &())
        .unwrap();
}

/// A video app's idle inhibit keeps the screen on until its request closes; one that keeps the
/// machine awake lets the screen go off and lock but not sleep.
#[test]
fn an_apps_inhibit_holds_the_idle_steps_while_its_request_lasts() {
    let bus = Bus::start();
    let c = Compositor::on_bus(&bus);
    let conn = portal(&bus);
    inhibit(
        &conn,
        "/org/freedesktop/portal/desktop/request/1_1/video",
        "org.test.Video",
        8,
    );
    wait_for("the inhibit", || {
        (c.state().power.inhibitors == ["org.test.Video: idle"]).then_some(())
    });
    c.advance(3600.0);
    let s = c.state();
    assert_eq!(
        (s.power.screen.as_str(), s.locked, s.power.suspends),
        ("on", false, 0),
        "an hour, and nothing went"
    );
    close(
        &conn,
        "/org/freedesktop/portal/desktop/request/1_1/video",
        "org.freedesktop.impl.portal.Request",
    );
    wait_for("let go", || {
        c.state().power.inhibitors.is_empty().then_some(())
    });
    c.advance(1.0);
    let s = c.state();
    assert!(
        !s.screen_off && !s.locked && s.power.suspends == 0,
        "not as it lets go: {:?}",
        s.power
    );
    c.advance(300.0);
    assert!(c.state().screen_off, "idle counted from then");

    c.pointer_by(4.0, 4.0);
    let slept = c.state().power.suspends;
    inhibit(
        &conn,
        "/org/freedesktop/portal/desktop/request/1_1/copy",
        "org.test.Copy",
        4,
    );
    wait_for("the inhibit", || {
        (c.state().power.inhibitors == ["org.test.Copy: suspend"]).then_some(())
    });
    c.advance(3600.0);
    c.advance(10.0);
    let s = c.state();
    assert!(
        s.screen_off && s.locked,
        "only sleeping is held off: {:?}",
        s.power
    );
    assert_eq!(s.power.suspends, slept);
    close(
        &conn,
        "/org/freedesktop/portal/desktop/request/1_1/copy",
        "org.freedesktop.impl.portal.Request",
    );
    wait_for("let go", || {
        c.state().power.inhibitors.is_empty().then_some(())
    });
    c.advance(1.0);
    assert_eq!(c.state().power.suspends, slept, "not as it lets go");
    c.advance(15.0 * 60.0);
    assert_eq!(c.state().power.suspends, slept + 1, "counted from then");
}

/// The portal leaving the bus takes its inhibits along; the screen saver's state reaches monitors.
#[test]
fn inhibits_go_with_the_connection_and_monitors_hear_the_lock() {
    let bus = Bus::start();
    let c = Compositor::on_bus(&bus);
    {
        let conn = portal(&bus);
        inhibit(
            &conn,
            "/org/freedesktop/portal/desktop/request/1_2/a",
            "org.test.A",
            8 | 4 | 1,
        );
        wait_for("the inhibit", || {
            (c.state().power.inhibitors == ["org.test.A: idle, suspend, logout"]).then_some(())
        });
    }
    wait_for("let go with the connection", || {
        c.state().power.inhibitors.is_empty().then_some(())
    });

    let conn = portal(&bus);
    let rule = MatchRule::builder()
        .msg_type(Type::Signal)
        .interface(INHIBIT)
        .unwrap()
        .member("StateChanged")
        .unwrap()
        .build();
    let mut signals = MessageIterator::for_match_rule(rule, &conn, None).unwrap();
    let session = "/org/freedesktop/portal/desktop/session/1_3/m";
    let reply = conn
        .call_method(
            Some(DEST),
            PATH,
            Some(INHIBIT),
            "CreateMonitor",
            &(
                path("/org/freedesktop/portal/desktop/request/1_3/m"),
                path(session),
                "org.test.M",
                "",
            ),
        )
        .unwrap();
    assert_eq!(reply.body().deserialize::<u32>().unwrap(), 0);
    let mut heard = || {
        let message = signals.next().unwrap().unwrap();
        let (at, state): (zbus::zvariant::OwnedObjectPath, HashMap<String, OwnedValue>) =
            message.body().deserialize().unwrap();
        assert_eq!(at.as_str(), session);
        assert_eq!(
            u32::try_from(&state["session-state"]).unwrap(),
            1,
            "running"
        );
        bool::try_from(&state["screensaver-active"]).unwrap()
    };
    assert!(!heard(), "told at once");
    c.send(Request::action(subline_ipc::Action::Lock));
    assert!(heard(), "locked");
    c.send(Request::Power(PowerHook::Unlock));
    assert!(!heard(), "let go");
    close(&conn, session, "org.freedesktop.impl.portal.Session");
}

fn options(pairs: &[(&str, &str)]) -> HashMap<String, OwnedValue> {
    pairs
        .iter()
        .map(|(k, v)| {
            (
                (*k).to_owned(),
                OwnedValue::try_from(Value::from(*v)).unwrap(),
            )
        })
        .collect()
}

/// Shortcuts as the portal sends them: each id and its properties.
type Shortcuts = Vec<(String, HashMap<String, OwnedValue>)>;

/// The shortcuts handed back: id and the keys' description.
fn bound(reply: zbus::Message) -> (u32, Vec<(String, String)>) {
    let (response, results): (u32, HashMap<String, OwnedValue>) =
        reply.body().deserialize().unwrap();
    let list = results
        .get("shortcuts")
        .map(|v| <Shortcuts>::try_from(v.try_clone().unwrap()).unwrap())
        .unwrap_or_default();
    (
        response,
        list.into_iter()
            .map(|(id, o)| {
                (
                    id,
                    String::try_from(o["trigger_description"].try_clone().unwrap()).unwrap(),
                )
            })
            .collect(),
    )
}

const CTRL: u32 = 29;
const ALT: u32 = 56;
const R: u32 = 19;

/// An app's shortcut is given when free, heard as it is pressed and let go, kept for the app,
/// and can be taken away.
#[test]
fn an_apps_global_shortcut_is_heard_from_the_keys() {
    let bus = Bus::start();
    let c = Compositor::on_bus(&bus);
    let w = TestWindow::open(&c.wayland, "test.other", 0xff3333cc);
    wait_for("the window", || {
        (c.focused_app()? == "test.other").then_some(())
    });
    let conn = portal(&bus);
    let session = "/org/freedesktop/portal/desktop/session/1_4/s";
    let reply = conn
        .call_method(
            Some(DEST),
            PATH,
            Some(SHORTCUTS),
            "CreateSession",
            &(
                path("/org/freedesktop/portal/desktop/request/1_4/c"),
                path(session),
                "org.test.Rec",
                options(&[]),
            ),
        )
        .unwrap();
    assert_eq!(bound(reply).0, 0);
    let wanted = vec![
        (
            "record".to_owned(),
            options(&[
                ("description", "Start or stop recording"),
                ("preferred_trigger", "CTRL+ALT+r"),
            ]),
        ),
        (
            "quit".to_owned(),
            options(&[("description", "Quit"), ("preferred_trigger", "LOGO+q")]),
        ),
    ];
    let reply = conn
        .call_method(
            Some(DEST),
            PATH,
            Some(SHORTCUTS),
            "BindShortcuts",
            &(
                path("/org/freedesktop/portal/desktop/request/1_4/b"),
                path(session),
                wanted,
                "",
                options(&[]),
            ),
        )
        .unwrap();
    assert_eq!(
        bound(reply),
        (0, vec![("record".to_owned(), "Ctrl+Alt+R".to_owned())]),
        "Mod+Q is the shell's"
    );
    let reply = conn
        .call_method(
            Some(DEST),
            PATH,
            Some(SHORTCUTS),
            "ListShortcuts",
            &(
                path("/org/freedesktop/portal/desktop/request/1_4/l"),
                path(session),
            ),
        )
        .unwrap();
    assert_eq!(
        bound(reply).1,
        [("record".to_owned(), "Ctrl+Alt+R".to_owned())]
    );
    let kept = std::fs::read_to_string(c.dir().join("subline/shortcuts.json")).unwrap();
    assert!(
        kept.contains("org.test.Rec") && kept.contains("Ctrl+Alt+R"),
        "{kept}"
    );

    let rule = MatchRule::builder()
        .msg_type(Type::Signal)
        .interface(SHORTCUTS)
        .unwrap()
        .build();
    let mut signals = MessageIterator::for_match_rule(rule, &conn, None).unwrap();
    let mut next = || {
        let m = signals.next().unwrap().unwrap();
        let member = m.header().member().unwrap().to_string();
        (member, m)
    };
    let keys_before = w.text.keys.lock().unwrap().len();
    c.key_set(CTRL, true);
    c.key_set(ALT, true);
    c.key_set(R, true);
    let (member, m) = next();
    assert_eq!(member, "Activated");
    let (at, id, _, _): (
        zbus::zvariant::OwnedObjectPath,
        String,
        u64,
        HashMap<String, OwnedValue>,
    ) = m.body().deserialize().unwrap();
    assert_eq!((at.as_str(), id.as_str()), (session, "record"));
    c.key_set(R, false);
    assert_eq!(next().0, "Deactivated");
    c.key_set(ALT, false);
    c.key_set(CTRL, false);
    w.caught_up();
    let reached: Vec<u32> = w.text.keys.lock().unwrap()[keys_before..]
        .iter()
        .map(|(code, _)| *code)
        .collect();
    assert!(
        !reached.contains(&R),
        "the app with the keyboard does not get it: {reached:?}"
    );

    let Response::AppShortcuts(list) = c.send(Request::AppShortcuts) else {
        panic!()
    };
    assert_eq!(
        list.iter()
            .map(|s| (
                s.app_id.as_str(),
                s.id.as_str(),
                s.trigger.as_deref(),
                s.live
            ))
            .collect::<Vec<_>>(),
        [
            ("org.test.Rec", "record", Some("Ctrl+Alt+R"), true),
            ("org.test.Rec", "quit", None, true)
        ]
    );
    c.send(Request::AppShortcutRemove {
        app_id: "org.test.Rec".into(),
        id: "record".into(),
    });
    let (member, m) = next();
    assert_eq!(member, "ShortcutsChanged");
    let (_, left): (zbus::zvariant::OwnedObjectPath, Shortcuts) = m.body().deserialize().unwrap();
    assert!(left.is_empty(), "quit has no keys");
    for (code, pressed) in [
        (CTRL, true),
        (ALT, true),
        (R, true),
        (R, false),
        (ALT, false),
        (CTRL, false),
    ] {
        c.key_set(code, pressed);
    }
    w.caught_up();
    assert!(
        w.text
            .keys
            .lock()
            .unwrap()
            .iter()
            .any(|(code, _)| *code == R),
        "taken away, the keys reach the app"
    );
    close(&conn, session, "org.freedesktop.impl.portal.Session");
    wait_for("the session closed", || {
        let Response::AppShortcuts(list) = c.send(Request::AppShortcuts) else {
            panic!()
        };
        list.iter().all(|s| !s.live).then_some(())
    });
}

/// `subline msg choose-share` as xdpw runs it, with what it offers on stdin.
fn chooser(c: &Compositor, dmenu: Option<&str>) -> std::process::Child {
    let mut child = Command::new(env!("CARGO_BIN_EXE_subline"))
        .args(["msg", "choose-share"])
        .args(dmenu.map(|_| "--dmenu"))
        .env(subline_ipc::SOCKET_ENV, &c.ipc)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let mut stdin = child.stdin.take().unwrap();
    stdin.write_all(dmenu.unwrap_or("").as_bytes()).unwrap();
    drop(stdin);
    child
}

fn up(c: &Compositor) -> subline_ipc::ChooserState {
    wait_for("the picker up", || {
        c.state()
            .chooser
            .filter(|s| s.shown == 1000 && !c.state().animating)
    })
}

fn printed(child: std::process::Child) -> (bool, String) {
    let out = child.wait_with_output().unwrap();
    (
        out.status.success(),
        String::from_utf8_lossy(&out.stdout).into_owned(),
    )
}

fn tap_at(c: &Compositor, [x, y, w, h]: [i32; 4]) {
    c.tap(c.at_px(((x + w / 2) as f64, (y + h / 2) as f64)));
}

/// The picker offers what xdpw offers, and the card tapped is the line printed back.
#[test]
fn the_picker_prints_the_display_or_the_window_tapped() {
    let c = Compositor::start("952x1520");
    let w = TestWindow::open(&c.wayland, "test.share", 0xff33aa66);
    wait_for("the window", || {
        (w.drawn_width.load(Ordering::Relaxed) > 0).then_some(())
    });
    c.wait_still();

    let name = c.outputs().outputs[0].name.clone();
    let line = format!("Monitor: {name} Smithay headless\n");
    let child = chooser(&c, Some(&line));
    let state = up(&c);
    assert_eq!(
        state
            .cards
            .iter()
            .map(|c| c.target.clone())
            .collect::<Vec<_>>(),
        [ShareTarget::Display(name)],
        "only what xdpw offers"
    );
    c.keep("portal-displays");
    tap_at(&c, state.cards[0].rect);
    assert_eq!(printed(child), (true, line));
    wait_for("the picker down", || {
        c.state().chooser.is_none().then_some(())
    });

    let child = chooser(&c, None);
    let state = up(&c);
    let ShareTarget::Window(id) = state.cards[1].target.clone() else {
        panic!("{state:?}")
    };
    assert_eq!(state.cards[1].label, "test.share");
    c.wait_still();
    c.keep("portal-both");
    tap_at(&c, state.cards[1].rect);
    assert_eq!(printed(child), (true, format!("Window: {id}\n")));

    // xdpw's dmenu lines name a window by its title and identifier.
    let child = chooser(&c, Some(&format!("Window: test.share ({id})\n")));
    let state = up(&c);
    assert_eq!(state.cards.len(), 1);
    tap_at(&c, state.cards[0].rect);
    assert_eq!(
        printed(child),
        (true, format!("Window: test.share ({id})\n"))
    );
}

/// Put away by a tap beside it, by Esc, by a pull down: nothing printed, and xdpw hears no.
#[test]
fn the_picker_put_away_answers_nothing() {
    let c = Compositor::start("952x1520");
    let child = chooser(&c, None);
    let state = up(&c);
    let [x, y, w, _] = state.cards[0].rect;
    assert!(y > 300, "it lies low, under the thumb: {y}");
    let busy = Command::new(env!("CARGO_BIN_EXE_subline"))
        .args(["msg", "choose-share"])
        .env(subline_ipc::SOCKET_ENV, &c.ipc)
        .stdout(Stdio::piped())
        .output()
        .unwrap();
    assert!(
        !busy.status.success() && busy.stdout.is_empty(),
        "one at a time"
    );
    c.tap(c.at_px(((x + w / 2) as f64, 200.0)));
    assert_eq!(printed(child), (false, String::new()));

    let child = chooser(&c, None);
    up(&c);
    c.key_set(1, true);
    c.key_set(1, false);
    assert_eq!(printed(child), (false, String::new()));

    // A short pull springs back; a long one puts it away.
    let child = chooser(&c, None);
    let state = up(&c);
    let [x, y, w, h] = state.cards[0].rect;
    let from = c.at_px(((x + w / 2) as f64, (y + h / 2) as f64));
    c.replay_finger(&common::drag(from, (from.0, from.1 + 0.025), 800));
    let back = up(&c);
    assert_eq!(back.cards[0].rect, state.cards[0].rect, "sprung back");
    c.replay_finger(&common::drag(from, (from.0, from.1 + 0.4), 300));
    assert_eq!(printed(child), (false, String::new()));

    // The asker gone, the sheet goes.
    let mut child = chooser(&c, None);
    up(&c);
    child.kill().unwrap();
    child.wait().unwrap();
    wait_for("the picker down", || {
        c.state().chooser.is_none().then_some(())
    });
}

/// xdg-desktop-portal-wlr (`SUBLINE_TEST_XDPW` names its binary) shares a window picked on the
/// sheet, as the portal asks it: a PipeWire stream of the window comes back. It makes a video
/// stream on the session's PipeWire, so it runs only when asked for.
#[test]
fn xdpw_shares_the_window_picked_on_the_sheet() {
    let Some(xdpw) = std::env::var_os("SUBLINE_TEST_XDPW") else {
        return common::skipped("no SUBLINE_TEST_XDPW");
    };
    let pipewire =
        std::env::var_os("XDG_RUNTIME_DIR").expect("the session's runtime dir, for its PipeWire");
    let bus = Bus::start();
    let c = Compositor::start("952x1520");
    let w = TestWindow::open(&c.wayland, "test.share", 0xff33aa66);
    wait_for("the window", || {
        (w.drawn_width.load(Ordering::Relaxed) > 0).then_some(())
    });
    let config = c.dir().join("xdpw.ini");
    std::fs::write(
        &config,
        format!(
            "[screencast]\nchooser_type=dmenu\nchooser_cmd={} msg choose-share --dmenu\n",
            env!("CARGO_BIN_EXE_subline")
        ),
    )
    .unwrap();
    let mut portal_wlr = Command::new(xdpw)
        .args(["-l", "INFO", "-c"])
        .arg(&config)
        .env("DBUS_SESSION_BUS_ADDRESS", &bus.address)
        .env("WAYLAND_DISPLAY", &c.wayland)
        .env("PIPEWIRE_RUNTIME_DIR", &pipewire)
        .env(subline_ipc::SOCKET_ENV, &c.ipc)
        .spawn()
        .unwrap();
    let conn = zbus::blocking::connection::Builder::address(bus.address.as_str())
        .unwrap()
        .build()
        .unwrap();
    let dbus = zbus::blocking::fdo::DBusProxy::new(&conn).unwrap();
    let wlr = "org.freedesktop.impl.portal.desktop.wlr";
    wait_for("xdpw on the bus", || {
        dbus.name_has_owner(wlr.try_into().unwrap())
            .ok()
            .filter(|&on| on)
    });
    let cast = "org.freedesktop.impl.portal.ScreenCast";
    let session = "/org/freedesktop/portal/desktop/session/1_9/cast";
    let call = |method: &str, body: &dyn erased::Body| body.call(&conn, wlr, cast, method);
    let (response, _) = call(
        "CreateSession",
        &(
            path("/org/freedesktop/portal/desktop/request/1_9/a"),
            path(session),
            "org.test.Meet",
            options(&[]),
        ),
    );
    assert_eq!(response, 0);
    let mut types = options(&[]);
    types.insert("types".into(), OwnedValue::from(3u32));
    // xdpw runs the chooser while the sources are selected.
    let selected = {
        let conn = conn.clone();
        std::thread::spawn(move || {
            erased::Body::call(
                &(
                    path("/org/freedesktop/portal/desktop/request/1_9/b"),
                    path(session),
                    "org.test.Meet",
                    types,
                ),
                &conn,
                wlr,
                cast,
                "SelectSources",
            )
        })
    };
    let state = up(&c);
    let window = state
        .cards
        .iter()
        .find(|card| matches!(card.target, ShareTarget::Window(_)))
        .expect("the window offered")
        .clone();
    c.keep("portal-xdpw");
    tap_at(&c, window.rect);
    assert_eq!(selected.join().unwrap().0, 0);
    let reply = conn
        .call_method(
            Some(wlr),
            PATH,
            Some(cast),
            "Start",
            &(
                path("/org/freedesktop/portal/desktop/request/1_9/c"),
                path(session),
                "org.test.Meet",
                "",
                options(&[]),
            ),
        )
        .unwrap();
    let (response, results): (u32, HashMap<String, OwnedValue>) =
        reply.body().deserialize().unwrap();
    assert_eq!(response, 0, "{results:?}");
    let streams = <Vec<(u32, HashMap<String, OwnedValue>)>>::try_from(
        results["streams"].try_clone().unwrap(),
    )
    .unwrap();
    assert_eq!(streams.len(), 1);
    assert!(streams[0].0 > 0, "a PipeWire node");
    assert_eq!(
        u32::try_from(&streams[0].1["source_type"]).unwrap(),
        2,
        "a window"
    );
    conn.call_method(
        Some(wlr),
        session,
        Some("org.freedesktop.impl.portal.Session"),
        "Close",
        &(),
    )
    .unwrap();
    let _ = portal_wlr.kill();
    let _ = portal_wlr.wait();
}

mod erased {
    use std::collections::HashMap;

    use zbus::{blocking::Connection, zvariant::OwnedValue};

    /// A call's body of any shape, answered with (response, results).
    pub trait Body {
        fn call(
            &self,
            conn: &Connection,
            dest: &str,
            iface: &str,
            method: &str,
        ) -> (u32, HashMap<String, OwnedValue>);
    }

    impl<T: serde::Serialize + zbus::zvariant::DynamicType> Body for T {
        fn call(
            &self,
            conn: &Connection,
            dest: &str,
            iface: &str,
            method: &str,
        ) -> (u32, HashMap<String, OwnedValue>) {
            let reply = conn
                .call_method(Some(dest), super::PATH, Some(iface), method, self)
                .unwrap();
            reply.body().deserialize().unwrap()
        }
    }
}
