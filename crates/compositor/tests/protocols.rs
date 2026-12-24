//! The small desktop protocols, each as the tool that uses it would: task bars
//! (foreign-toplevel), clipboard managers (data-control), idle daemons (idle-notify), games
//! (pointer-constraints, relative-pointer), toolkits (xdg-decoration).

mod common;

use std::{
    os::{fd::AsFd, fd::AsRawFd, unix::net::UnixStream},
    sync::atomic::Ordering,
    time::{Duration, Instant},
};

use common::{Compositor, client::TestWindow, wait_for};
use subline_ipc::{Request, Response};
use wayland_client::{
    Connection, Dispatch, EventQueue, Proxy, QueueHandle, WEnum, event_created_child,
    globals::{GlobalList, GlobalListContents, registry_queue_init},
    protocol::{
        wl_buffer, wl_compositor, wl_keyboard, wl_pointer, wl_registry, wl_seat, wl_shm,
        wl_shm_pool, wl_subcompositor, wl_subsurface, wl_surface,
    },
};
use wayland_protocols::{
    ext::{
        data_control::v1::client::{
            ext_data_control_device_v1::{self, ExtDataControlDeviceV1},
            ext_data_control_manager_v1::ExtDataControlManagerV1,
            ext_data_control_offer_v1::{self, ExtDataControlOfferV1},
            ext_data_control_source_v1::{self, ExtDataControlSourceV1},
        },
        foreign_toplevel_list::v1::client::{
            ext_foreign_toplevel_handle_v1::{self, ExtForeignToplevelHandleV1},
            ext_foreign_toplevel_list_v1::{self, ExtForeignToplevelListV1},
        },
        idle_notify::v1::client::{
            ext_idle_notification_v1::{self, ExtIdleNotificationV1},
            ext_idle_notifier_v1::ExtIdleNotifierV1,
        },
    },
    wp::{
        idle_inhibit::zv1::client::{
            zwp_idle_inhibit_manager_v1::ZwpIdleInhibitManagerV1,
            zwp_idle_inhibitor_v1::ZwpIdleInhibitorV1,
        },
        keyboard_shortcuts_inhibit::zv1::client::{
            zwp_keyboard_shortcuts_inhibit_manager_v1::ZwpKeyboardShortcutsInhibitManagerV1,
            zwp_keyboard_shortcuts_inhibitor_v1::{self, ZwpKeyboardShortcutsInhibitorV1},
        },
        pointer_constraints::zv1::client::{
            zwp_locked_pointer_v1::{self, ZwpLockedPointerV1},
            zwp_pointer_constraints_v1::{Lifetime, ZwpPointerConstraintsV1},
        },
        primary_selection::zv1::client::{
            zwp_primary_selection_device_manager_v1::ZwpPrimarySelectionDeviceManagerV1,
            zwp_primary_selection_device_v1::{self, ZwpPrimarySelectionDeviceV1},
            zwp_primary_selection_offer_v1::ZwpPrimarySelectionOfferV1,
        },
        relative_pointer::zv1::client::{
            zwp_relative_pointer_manager_v1::ZwpRelativePointerManagerV1,
            zwp_relative_pointer_v1::{self, ZwpRelativePointerV1},
        },
        security_context::v1::client::{
            wp_security_context_manager_v1::WpSecurityContextManagerV1,
            wp_security_context_v1::WpSecurityContextV1,
        },
    },
    xdg::{
        activation::v1::client::{
            xdg_activation_token_v1::{self, XdgActivationTokenV1},
            xdg_activation_v1::XdgActivationV1,
        },
        decoration::zv1::client::{
            zxdg_decoration_manager_v1::ZxdgDecorationManagerV1,
            zxdg_toplevel_decoration_v1::{self, Mode, ZxdgToplevelDecorationV1},
        },
        shell::client::{xdg_surface, xdg_toplevel, xdg_wm_base},
    },
};
use wayland_protocols_wlr::foreign_toplevel::v1::client::{
    zwlr_foreign_toplevel_handle_v1::{self, ZwlrForeignToplevelHandleV1},
    zwlr_foreign_toplevel_manager_v1::{self, ZwlrForeignToplevelManagerV1},
};

#[derive(Default, Debug, Clone)]
struct Toplevel {
    title: String,
    app_id: String,
    activated: bool,
    closed: bool,
}

#[derive(Default)]
struct State {
    wlr: Vec<(ZwlrForeignToplevelHandleV1, Toplevel)>,
    ext: Vec<(ExtForeignToplevelHandleV1, Toplevel)>,
    idle: Vec<&'static str>,
    decoration: Option<Mode>,
    configured: Option<(u32, (i32, i32))>,
    /// Configures heard, whatever they said.
    configures: u32,
    entered: bool,
    locked: bool,
    relative: (f64, f64),
    offers: Vec<(ExtDataControlOfferV1, Vec<String>)>,
    selection: Option<ExtDataControlOfferV1>,
    sent: Vec<String>,
    /// The serial of the last wl_keyboard.enter.
    keyboard_enter: Option<u32>,
    /// Keys heard by evdev code, pressed.
    keys: Vec<u32>,
    primary: Option<ZwpPrimarySelectionOfferV1>,
    /// The primary selection as data-control offers it.
    control_primary: Option<ExtDataControlOfferV1>,
    primary_offers: Vec<ZwpPrimarySelectionOfferV1>,
    inhibited: Option<bool>,
    token: Option<String>,
    released: Vec<wl_buffer::WlBuffer>,
}

struct Client {
    _conn: Connection,
    queue: EventQueue<State>,
    state: State,
    globals: GlobalList,
}

impl Client {
    fn connect(compositor: &Compositor) -> Self {
        let conn =
            Connection::from_socket(UnixStream::connect(&compositor.wayland).unwrap()).unwrap();
        let (globals, queue) = registry_queue_init::<State>(&conn).unwrap();
        Self {
            _conn: conn,
            queue,
            state: State::default(),
            globals,
        }
    }

    fn bind<I: Proxy + 'static>(&self, version: u32) -> I
    where
        State: Dispatch<I, ()>,
    {
        self.globals
            .bind(&self.queue.handle(), 1..=version, ())
            .unwrap_or_else(|_| panic!("{}", I::interface().name))
    }

    fn until(&mut self, what: &str, done: impl Fn(&State) -> bool) {
        let deadline = Instant::now() + Duration::from_secs(5);
        while !done(&self.state) {
            assert!(Instant::now() < deadline, "timed out waiting for {what}");
            self.queue.flush().unwrap();
            if let Some(guard) = self.queue.prepare_read() {
                let mut pfd = libc::pollfd {
                    fd: guard.connection_fd().as_raw_fd(),
                    events: libc::POLLIN,
                    revents: 0,
                };
                // Safety: one valid pollfd for the duration of the call.
                if unsafe { libc::poll(&mut pfd, 1, 20) } > 0 {
                    let _ = guard.read();
                }
            }
            self.queue.dispatch_pending(&mut self.state).unwrap();
        }
    }

    fn roundtrip(&mut self) {
        self.queue.roundtrip(&mut self.state).unwrap();
    }

    /// A gray xdg toplevel, drawn at the size it is configured to.
    fn window(&mut self, app_id: &str) -> (wl_surface::WlSurface, xdg_toplevel::XdgToplevel) {
        let qh = self.queue.handle();
        let compositor: wl_compositor::WlCompositor = self.bind(4);
        let wm: xdg_wm_base::XdgWmBase = self.bind(1);
        let surface = compositor.create_surface(&qh, ());
        let xdg = wm.get_xdg_surface(&surface, &qh, ());
        let toplevel = xdg.get_toplevel(&qh, ());
        toplevel.set_app_id(app_id.into());
        (surface, toplevel)
    }

    fn draw(&mut self, surface: &wl_surface::WlSurface, (w, h): (i32, i32)) -> wl_buffer::WlBuffer {
        let qh = self.queue.handle();
        let shm: wl_shm::WlShm = self.bind(1);
        let file = tempfile();
        file.set_len((w * h * 4) as u64).unwrap();
        let pool = shm.create_pool(file.as_fd(), w * h * 4, &qh, ());
        let buffer = pool.create_buffer(0, w, h, w * 4, wl_shm::Format::Xrgb8888, &qh, ());
        pool.destroy();
        surface.attach(Some(&buffer), 0, 0);
        surface.damage_buffer(0, 0, w, h);
        surface.commit();
        buffer
    }
}

fn tempfile() -> std::fs::File {
    static N: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
    let path = std::env::temp_dir().join(format!(
        "subline-proto-{}-{}",
        std::process::id(),
        N.fetch_add(1, Ordering::Relaxed)
    ));
    let file = std::fs::File::options()
        .read(true)
        .write(true)
        .create(true)
        .truncate(true)
        .open(&path)
        .unwrap();
    let _ = std::fs::remove_file(&path);
    file
}

#[test]
fn version_lists_the_globals_served() {
    let compositor = Compositor::start("1280x800");
    let Response::Version { protocols, .. } = compositor.send(Request::Version) else {
        panic!()
    };
    let client = Client::connect(&compositor);
    let served: Vec<String> = client
        .globals
        .contents()
        .clone_list()
        .into_iter()
        .map(|g| g.interface)
        .collect();
    for p in &protocols {
        assert!(served.contains(p), "{p} is listed but not served");
    }
    for p in &served {
        assert!(protocols.contains(p), "{p} is served but not listed");
    }
    for p in [
        "zwlr_screencopy_manager_v1",
        "ext_image_copy_capture_manager_v1",
        "zxdg_decoration_manager_v1",
        "ext_idle_notifier_v1",
        "zwlr_foreign_toplevel_manager_v1",
    ] {
        assert!(protocols.iter().any(|g| g == p), "{p}");
    }
}

#[test]
fn a_sandboxed_client_sees_no_privileged_globals() {
    let compositor = Compositor::start("1280x800");
    let mut client = Client::connect(&compositor);
    let manager: WpSecurityContextManagerV1 = client.bind(1);
    let path = compositor.dir().join("sandbox.sock");
    let listener = std::os::unix::net::UnixListener::bind(&path).unwrap();
    let (_close, close_peer) = UnixStream::pair().unwrap();
    let context = manager.create_listener(
        listener.as_fd(),
        close_peer.as_fd(),
        &client.queue.handle(),
        (),
    );
    context.set_sandbox_engine("org.flatpak".into());
    context.set_app_id("org.example.App".into());
    context.commit();
    client.roundtrip();

    let conn = Connection::from_socket(UnixStream::connect(&path).unwrap()).unwrap();
    let (globals, _queue) = registry_queue_init::<State>(&conn).unwrap();
    let seen: Vec<String> = globals
        .contents()
        .clone_list()
        .into_iter()
        .map(|g| g.interface)
        .collect();
    for p in [
        "wl_compositor",
        "xdg_wm_base",
        "wl_seat",
        "wl_output",
        "zwp_text_input_manager_v3",
        "wl_data_device_manager",
        "zwp_tablet_manager_v2",
    ] {
        assert!(seen.iter().any(|g| g == p), "{p} is for every app");
    }
    for p in [
        "zwlr_screencopy_manager_v1",
        "zwlr_gamma_control_manager_v1",
        "ext_image_copy_capture_manager_v1",
        "ext_output_image_capture_source_manager_v1",
        "ext_foreign_toplevel_image_capture_source_manager_v1",
        "ext_foreign_toplevel_list_v1",
        "zwlr_foreign_toplevel_manager_v1",
        "ext_data_control_manager_v1",
        "zwlr_data_control_manager_v1",
        "zwlr_output_manager_v1",
        "zwp_input_method_manager_v2",
        "zwp_virtual_keyboard_manager_v1",
        "zwlr_virtual_pointer_manager_v1",
        "zwlr_layer_shell_v1",
        "ext_session_lock_manager_v1",
        "wp_security_context_manager_v1",
    ] {
        assert!(!seen.iter().any(|g| g == p), "{p} is hidden from a sandbox");
    }
}

/// `suspended` came with version 6 of xdg_wm_base: this window is bound at 1.
#[test]
fn a_window_of_an_older_version_hears_nothing_of_the_dark() {
    let compositor = Compositor::start("1280x800");
    let mut client = Client::connect(&compositor);
    let (surface, _toplevel) = client.window("test.old");
    surface.commit();
    client.until("configure", |s| s.configured.is_some());
    let size = client.state.configured.unwrap().1;
    let _buffer = client.draw(&surface, size);
    let new = compositor.open_still("test.new", 0xff3366cc);
    client.roundtrip();
    let size = client.state.configured.unwrap().1;
    let _buffer = client.draw(&surface, size);
    client.roundtrip();
    let told = client.state.configures;
    for on in [false, true] {
        compositor.send(Request::ScreenPower(on));
        wait_for("the newer window told", || {
            (new.suspended.load(Ordering::Relaxed) != on).then_some(())
        });
        client.roundtrip();
        assert_eq!(client.state.configures, told, "screen on: {on}");
    }
}

#[test]
fn windows_are_told_the_server_decorates_them() {
    let compositor = Compositor::start("1280x800");
    let mut client = Client::connect(&compositor);
    let qh = client.queue.handle();
    let manager: ZxdgDecorationManagerV1 = client.bind(1);
    let (surface, toplevel) = client.window("test.decorated");
    let decoration = manager.get_toplevel_decoration(&toplevel, &qh, ());
    decoration.set_mode(Mode::ClientSide);
    surface.commit();
    client.until("configure", |s| s.configured.is_some());
    assert_eq!(
        client.state.decoration,
        Some(Mode::ServerSide),
        "asked for client side, told server side"
    );
}

#[test]
fn a_sync_subsurface_gets_back_the_buffers_its_later_commits_replaced() {
    let compositor = Compositor::start("1280x800");
    let mut client = Client::connect(&compositor);
    let qh = client.queue.handle();
    let (surface, _toplevel) = client.window("test.subsurface");
    surface.commit();
    client.until("configure", |s| s.configured.is_some());
    let size = client.state.configured.unwrap().1;
    client.draw(&surface, size);
    let wl_compositor: wl_compositor::WlCompositor = client.bind(4);
    let subcompositor: wl_subcompositor::WlSubcompositor = client.bind(1);
    let child = wl_compositor.create_surface(&qh, ());
    let subsurface = subcompositor.get_subsurface(&child, &surface, &qh, ());
    subsurface.set_sync();
    // As GTK's GL area under a window that waits for its next frame before it commits: the
    // driver draws on, and runs out of buffers unless the replaced ones come back.
    let buffers: Vec<_> = (0..4).map(|_| client.draw(&child, (32, 32))).collect();
    client.roundtrip();
    let released: Vec<_> = buffers
        .iter()
        .filter(|b| client.state.released.contains(b))
        .collect();
    assert_eq!(
        released,
        buffers[..3].iter().collect::<Vec<_>>(),
        "each buffer a later commit replaced comes back; the last waits for the parent"
    );
}

#[test]
fn task_bars_list_activate_and_close_windows() {
    let compositor = Compositor::start("1280x800");
    let a = compositor.window("test.a");
    let _b = compositor.window("test.b");
    let mut client = Client::connect(&compositor);
    let _wlr: ZwlrForeignToplevelManagerV1 = client.bind(3);
    let _ext: ExtForeignToplevelListV1 = client.bind(1);
    client.until("both windows listed", |s| {
        s.wlr
            .iter()
            .filter(|(_, t)| t.app_id.starts_with("test."))
            .count()
            == 2
            && s.ext.len() == 2
    });
    let app = |s: &State, id: &str| {
        s.wlr
            .iter()
            .find(|(_, t)| t.app_id == id)
            .unwrap()
            .1
            .clone()
    };
    assert!(
        app(&client.state, "test.b").activated && !app(&client.state, "test.a").activated,
        "the focused window is the activated one"
    );
    assert!(client.state.ext.iter().any(|(_, t)| t.app_id == "test.a"));

    let seat: wl_seat::WlSeat = client.bind(1);
    let handle = client
        .state
        .wlr
        .iter()
        .find(|(_, t)| t.app_id == "test.a")
        .unwrap()
        .0
        .clone();
    handle.activate(&seat);
    client.until("a activated", |s| {
        s.wlr
            .iter()
            .any(|(_, t)| t.app_id == "test.a" && t.activated)
    });
    assert_eq!(compositor.focused_app().as_deref(), Some("test.a"));

    handle.close();
    client.roundtrip();
    wait_for("a closes", || {
        a.closed.load(Ordering::Relaxed).then_some(())
    });
    client.until("a gone from the lists", |s| {
        s.wlr.iter().any(|(_, t)| t.app_id == "test.a" && t.closed)
            && s.ext.iter().any(|(_, t)| t.app_id == "test.a" && t.closed)
    });
}

#[test]
fn idle_is_heard_after_quiet_and_ends_with_input() {
    let compositor = Compositor::start("1280x800");
    let mut client = Client::connect(&compositor);
    let qh = client.queue.handle();
    let notifier: ExtIdleNotifierV1 = client.bind(2);
    let seat: wl_seat::WlSeat = client.bind(1);
    let _n = notifier.get_idle_notification(300, &seat, &qh, ());
    client.until("idled", |s| s.idle == ["idled"]);
    compositor.pointer_by(5.0, 0.0);
    client.until("resumed", |s| s.idle == ["idled", "resumed"]);
    client.until("idle again", |s| s.idle.len() >= 3);
    assert_eq!(client.state.idle, ["idled", "resumed", "idled"]);
}

#[test]
fn an_idle_inhibitor_let_go_is_heard_without_waiting_for_input() {
    for quits in [false, true] {
        let compositor = Compositor::new("1280x800")
            .config("version = 1\n[display]\nidle_off_min = 0\n")
            .start();
        compositor.send(Request::Power(subline_ipc::PowerHook::Ac(false)));
        let suspends = || compositor.state().power.suspends;
        let mut client = Client::connect(&compositor);
        let qh = client.queue.handle();
        let wl: wl_compositor::WlCompositor = client.bind(4);
        let manager: ZwpIdleInhibitManagerV1 = client.bind(1);
        let surface = wl.create_surface(&qh, ());
        let inhibitor = manager.create_inhibitor(&surface, &qh, ());
        client.roundtrip();
        compositor.advance(2400.0);
        assert_eq!(suspends(), 0, "held off");
        // Sleep soon after, by the compositor's own timer: moving its clock on would be the event
        // that tells it.
        compositor.configure(
            "version = 1\n[display]\nidle_off_min = 0\n[power]\nsuspend_idle_min_battery = 0.02\n",
        );
        if quits {
            drop(client);
        } else {
            inhibitor.destroy();
            client.roundtrip();
        }
        wait_for("idle sleep after it let go", || {
            (suspends() == 1).then_some(())
        });
    }
}

#[test]
fn clipboard_managers_set_and_read_the_clipboard() {
    let compositor = Compositor::start("1280x800");
    let mut setter = Client::connect(&compositor);
    let qh = setter.queue.handle();
    let manager: ExtDataControlManagerV1 = setter.bind(1);
    let seat: wl_seat::WlSeat = setter.bind(1);
    let source = manager.create_data_source(&qh, ());
    source.offer("text/plain;charset=utf-8".into());
    let device = manager.get_data_device(&seat, &qh, ());
    device.set_selection(Some(&source));
    setter.roundtrip();

    let mut reader = Client::connect(&compositor);
    let qh = reader.queue.handle();
    let manager: ExtDataControlManagerV1 = reader.bind(1);
    let seat: wl_seat::WlSeat = reader.bind(1);
    let _device = manager.get_data_device(&seat, &qh, ());
    reader.until("the selection", |s| s.selection.is_some());
    let offer = reader.state.selection.clone().unwrap();
    let mimes = reader
        .state
        .offers
        .iter()
        .find(|(o, _)| *o == offer)
        .map(|(_, m)| m.clone())
        .unwrap_or_default();
    assert!(
        mimes.iter().any(|m| m == "text/plain;charset=utf-8"),
        "{mimes:?}"
    );

    let (mut rx, tx) = std::io::pipe().unwrap();
    offer.receive("text/plain;charset=utf-8".into(), tx.as_fd());
    drop(tx);
    reader.roundtrip();
    // The shell's history asks the setter for the text too: the setter answers until the
    // reader has heard its own answer to the end.
    let read = std::thread::spawn(move || {
        let mut text = String::new();
        std::io::Read::read_to_string(&mut rx, &mut text).unwrap();
        text
    });
    setter.until("the reader's text sent", |_| read.is_finished());
    assert_eq!(read.join().unwrap(), "copied by a clipboard manager");
}

/// What a clipboard manager makes the primary selection, the focused window can paste with the
/// middle button; a manager reads it back too.
#[test]
fn the_primary_selection_goes_between_apps_and_managers() {
    let compositor = Compositor::start("1280x800");
    let (mut app, _surface, seat) = keyed_window(&compositor, "test.app");
    let qh = app.queue.handle();
    let primary: ZwpPrimarySelectionDeviceManagerV1 = app.bind(1);
    let _device = primary.get_device(&seat, &qh, ());
    app.until("the keyboard", |s| s.keyboard_enter.is_some());
    app.roundtrip();

    let mut setter = Client::connect(&compositor);
    let qh = setter.queue.handle();
    let manager: ExtDataControlManagerV1 = setter.bind(1);
    let seat: wl_seat::WlSeat = setter.bind(1);
    let source = manager.create_data_source(&qh, ());
    source.offer("text/plain;charset=utf-8".into());
    let device = manager.get_data_device(&seat, &qh, ());
    device.set_primary_selection(Some(&source));
    setter.roundtrip();

    app.until("the primary selection", |s| s.primary.is_some());
    let offer = app.state.primary.clone().unwrap();
    let (mut rx, tx) = std::io::pipe().unwrap();
    offer.receive("text/plain;charset=utf-8".into(), tx.as_fd());
    drop(tx);
    app.roundtrip();
    setter.until("asked to send", |s| !s.sent.is_empty());
    let mut text = String::new();
    std::io::Read::read_to_string(&mut rx, &mut text).unwrap();
    assert_eq!(text, "copied by a clipboard manager");

    let mut reader = Client::connect(&compositor);
    let qh = reader.queue.handle();
    let manager: ExtDataControlManagerV1 = reader.bind(1);
    let seat: wl_seat::WlSeat = reader.bind(1);
    let _device = manager.get_data_device(&seat, &qh, ());
    reader.until("a manager sees it", |s| s.control_primary.is_some());
}

/// A window that inhibits the shortcuts gets Super+C itself; the system's keys stay the shell's.
#[test]
fn an_inhibitor_takes_the_shortcuts_while_it_lives() {
    const SUPER: u32 = 125;
    const C: u32 = 46;
    let compositor = Compositor::start("1280x800");
    let (mut app, surface, seat) = keyed_window(&compositor, "test.vm");
    app.until("the keyboard", |s| s.keyboard_enter.is_some());
    let press = |compositor: &Compositor| {
        for (code, pressed) in [(SUPER, true), (C, true), (C, false), (SUPER, false)] {
            compositor.send(Request::Key { code, pressed });
        }
    };
    let qh = app.queue.handle();
    let manager: ZwpKeyboardShortcutsInhibitManagerV1 = app.bind(1);
    let inhibitor = manager.inhibit_shortcuts(&surface, &seat, &qh, ());
    app.until("granted", |s| s.inhibited == Some(true));
    press(&compositor);
    app.until("the keys", |s| s.keys.contains(&C));
    assert!(
        !compositor.state().control_center,
        "the shortcut is the window's"
    );

    inhibitor.destroy();
    app.roundtrip();
    app.state.keys.clear();
    press(&compositor);
    wait_for("the shortcut again", || {
        compositor.state().control_center.then_some(())
    });
    app.roundtrip();
    assert!(!app.state.keys.contains(&C));
}

/// A raw client with one window, mapped, and its keyboard.
fn keyed_window(
    compositor: &Compositor,
    app_id: &str,
) -> (Client, wl_surface::WlSurface, wl_seat::WlSeat) {
    let mut client = Client::connect(compositor);
    let qh = client.queue.handle();
    let seat: wl_seat::WlSeat = client.bind(5);
    let _keyboard = seat.get_keyboard(&qh, ());
    let (surface, _toplevel) = client.window(app_id);
    surface.commit();
    client.until("configure", |s| s.configured.is_some());
    let size = client.state.configured.unwrap().1;
    client.draw(&surface, size);
    client.roundtrip();
    (client, surface, seat)
}

/// An xdg-activation token asked for by `client` for `surface`, with `serial` if any.
fn token(
    client: &mut Client,
    surface: &wl_surface::WlSurface,
    seat: &wl_seat::WlSeat,
    serial: Option<u32>,
) -> String {
    let qh = client.queue.handle();
    let activation: XdgActivationV1 = client.bind(1);
    let token = activation.get_activation_token(&qh, ());
    if let Some(serial) = serial {
        token.set_serial(serial, seat);
    }
    token.set_surface(surface);
    token.commit();
    client.state.token = None;
    client.until("token", |s| s.token.is_some());
    client.state.token.take().unwrap()
}

fn activate(client: &mut Client, token: String, surface: &wl_surface::WlSurface) {
    let activation: XdgActivationV1 = client.bind(1);
    activation.activate(token, surface);
    client.roundtrip();
}

/// A link clicked in the focused app brings the browser forward with the app's token; an app
/// in the background cannot bring itself forward, with no serial or one from before it lost the
/// keyboard.
#[test]
fn only_the_app_with_the_keyboard_hands_out_tokens_that_activate() {
    let compositor = Compositor::start("1280x800");
    let (mut browser, page, _) = keyed_window(&compositor, "test.browser");
    wait_for("the browser focused", || {
        (compositor.focused_app()? == "test.browser").then_some(())
    });
    let (mut chat, room, chat_seat) = keyed_window(&compositor, "test.chat");
    wait_for("the chat focused", || {
        (compositor.focused_app()? == "test.chat").then_some(())
    });
    chat.until("chat keyboard", |s| s.keyboard_enter.is_some());
    let entered = chat.state.keyboard_enter.unwrap();

    let link = token(&mut chat, &room, &chat_seat, Some(entered));
    activate(&mut browser, link, &page);
    wait_for("the browser forward", || {
        (compositor.focused_app()? == "test.browser").then_some(())
    });

    let stale = token(&mut chat, &room, &chat_seat, Some(entered));
    activate(&mut chat, stale, &room);
    let none = token(&mut chat, &room, &chat_seat, None);
    activate(&mut chat, none, &room);
    std::thread::sleep(Duration::from_millis(200));
    assert_eq!(
        compositor.focused_app().as_deref(),
        Some("test.browser"),
        "the chat in the background stays there"
    );
}

/// An app in the background that calls its window without the right to waits for attention, until
/// the keyboard goes to it.
#[test]
fn a_window_called_without_the_right_asks_for_attention() {
    let compositor = Compositor::start("1280x800");
    let (mut chat, room, chat_seat) = keyed_window(&compositor, "test.chat");
    wait_for("the chat focused", || {
        (compositor.focused_app()? == "test.chat").then_some(())
    });
    let chat_id = compositor.state().focused_window.unwrap();
    let (_browser, _page, _) = keyed_window(&compositor, "test.browser");
    wait_for("the browser focused", || {
        (compositor.focused_app()? == "test.browser").then_some(())
    });
    assert!(compositor.state().attention.is_empty());

    let none = token(&mut chat, &room, &chat_seat, None);
    activate(&mut chat, none, &room);
    wait_for("the chat waits", || {
        (compositor.state().attention == [chat_id]).then_some(())
    });
    assert_eq!(
        compositor.focused_app().as_deref(),
        Some("test.browser"),
        "it does not come forward"
    );

    compositor.action(subline_ipc::Action::FocusLeft);
    wait_for("the chat focused", || {
        (compositor.focused_app()? == "test.chat").then_some(())
    });
    wait_for("seen", || {
        compositor.state().attention.is_empty().then_some(())
    });
}

/// The notifications tab lists the windows waiting for attention above the notifications; the
/// arrows and Enter go to one on another grid and focus it.
#[test]
fn the_notifications_tab_goes_to_a_window_waiting_for_attention() {
    let compositor = Compositor::start("1280x800");
    let (mut chat, room, chat_seat) = keyed_window(&compositor, "test.chat");
    wait_for("the chat focused", || {
        (compositor.focused_app()? == "test.chat").then_some(())
    });
    compositor.send(Request::send_to_grid(2));
    compositor.send(Request::grid(1));
    let (_browser, _page, _) = keyed_window(&compositor, "test.browser");
    wait_for("the browser focused", || {
        (compositor.focused_app()? == "test.browser").then_some(())
    });
    let none = token(&mut chat, &room, &chat_seat, None);
    activate(&mut chat, none, &room);
    wait_for("the chat waits", || {
        (compositor.state().attention.len() == 1).then_some(())
    });

    compositor.wait_still();
    compositor.keep("attention-strip");
    compositor.action(subline_ipc::Action::Notifications);
    compositor.send(Request::KeyTap { code: 108 });
    compositor.wait_still();
    compositor.keep("attention");
    compositor.send(Request::KeyTap { code: 28 });
    wait_for("the chat focused", || {
        (compositor.focused_app()? == "test.chat").then_some(())
    });
    let state = compositor.state();
    assert_eq!(state.displays[0].grid, 2, "on its grid");
    assert!(state.attention.is_empty());
}

/// With `attention.raise` a window called without the right comes forward all the same.
#[test]
fn with_attention_raise_a_window_comes_forward_anyway() {
    let compositor = Compositor::new("1280x800")
        .config("version = 1\n[attention]\nraise = true\n")
        .start();
    let (mut chat, room, chat_seat) = keyed_window(&compositor, "test.chat");
    wait_for("the chat focused", || {
        (compositor.focused_app()? == "test.chat").then_some(())
    });
    let (_browser, _page, _) = keyed_window(&compositor, "test.browser");
    wait_for("the browser focused", || {
        (compositor.focused_app()? == "test.browser").then_some(())
    });
    let none = token(&mut chat, &room, &chat_seat, None);
    activate(&mut chat, none, &room);
    wait_for("the chat forward", || {
        (compositor.focused_app()? == "test.chat").then_some(())
    });
    assert!(compositor.state().attention.is_empty());
}

/// With `attention.swipe` a row swiped sideways leaves the list; the window stays where it is.
#[test]
fn with_attention_swipe_a_row_swiped_away_leaves() {
    let compositor = Compositor::new("1280x800")
        .config("version = 1\n[attention]\nswipe = true\n")
        .start();
    let (mut chat, room, chat_seat) = keyed_window(&compositor, "test.chat");
    wait_for("the chat focused", || {
        (compositor.focused_app()? == "test.chat").then_some(())
    });
    let (_browser, _page, _) = keyed_window(&compositor, "test.browser");
    wait_for("the browser focused", || {
        (compositor.focused_app()? == "test.browser").then_some(())
    });
    let none = token(&mut chat, &room, &chat_seat, None);
    activate(&mut chat, none, &room);
    wait_for("the chat waits", || {
        (compositor.state().attention.len() == 1).then_some(())
    });
    compositor.action(subline_ipc::Action::Notifications);
    compositor.wait_still();
    // The row lies under the tab header and "Attention", at y 130 to 174 of 800.
    let swipe: Vec<_> = (0..12)
        .map(|i| (i * 8000, 0.4 + i as f64 * 0.03, 152.0 / 800.0))
        .collect();
    compositor.replay_finger(&swipe);
    wait_for("swiped away", || {
        compositor.state().attention.is_empty().then_some(())
    });
    assert_eq!(compositor.focused_app().as_deref(), Some("test.browser"));
}

/// With `notifications.find_by_pid` a notification with nothing to do goes to a window of the
/// process that sent it, whatever its app is called.
#[test]
fn with_find_by_pid_a_notification_goes_to_its_senders_window() {
    let bus = common::Bus::start();
    let compositor = Compositor::new("1280x800")
        .args(&["--notifications"])
        .envs(&[(
            "DBUS_SESSION_BUS_ADDRESS",
            std::path::Path::new(&bus.address),
        )])
        .config("version = 1\n[notifications]\nfind_by_pid = true\n")
        .start();
    let (_sender, _surface, _) = keyed_window(&compositor, "test.sender");
    wait_for("the sender focused", || {
        (compositor.focused_app()? == "test.sender").then_some(())
    });
    compositor.action(subline_ipc::Action::Home);
    wait_for("home", || {
        (compositor.state().view == subline_ipc::View::Home).then_some(())
    });

    let conn = zbus::blocking::connection::Builder::address(bus.address.as_str())
        .unwrap()
        .build()
        .unwrap();
    let notify = || {
        conn.call_method(
            Some("org.freedesktop.Notifications"),
            "/org/freedesktop/Notifications",
            Some("org.freedesktop.Notifications"),
            "Notify",
            &(
                "Somebody",
                0u32,
                "",
                "Hello",
                "",
                Vec::<String>::new(),
                std::collections::HashMap::<String, zbus::zvariant::Value>::new(),
                -1i32,
            ),
        )
        .ok()
    };
    wait_for("notified", notify);
    wait_for("listed", || {
        (compositor.state().notification_list.len() == 1).then_some(())
    });
    compositor.action(subline_ipc::Action::Notifications);
    compositor.wait_still();
    compositor.send(Request::KeyTap { code: 28 });
    wait_for("its window", || {
        (compositor.state().view == subline_ipc::View::Cell
            && compositor.focused_app()? == "test.sender")
            .then_some(())
    });
}

/// Home's icon for `id`, tapped.
fn tap_home_app(compositor: &Compositor, id: &str) {
    if compositor.state().view != subline_ipc::View::Home {
        compositor.action(subline_ipc::Action::Home);
    }
    wait_for("home", || {
        (compositor.state().view == subline_ipc::View::Home).then_some(())
    });
    compositor.wait_still();
    let apps = match compositor.send(Request::HomeApps) {
        Response::HomeApps(apps) => apps,
        other => panic!("unexpected {other:?}"),
    };
    let [x, y, w, h] = apps
        .iter()
        .find(|a| a.id == id)
        .expect("the app among home's icons")
        .rect;
    compositor.tap(compositor.at_px(((x + w / 2) as f64, (y + h / 2) as f64)));
}

/// An app that keeps one window, opened again from home, hands the token it was started with
/// to its running self, whose window comes forward; one marked SingleMainWindow is not started
/// at all. With `launch.raise` off no token is handed over.
#[test]
fn opening_a_running_app_brings_its_window_forward() {
    let compositor = Compositor::start("952x1520");
    let apps = compositor.data_home().join("applications");
    std::fs::create_dir_all(&apps).unwrap();
    let env = compositor.dir().join("env");
    let started = compositor.dir().join("started");
    std::fs::write(apps.join("test.single.desktop"), format!("[Desktop Entry]\nType=Application\nName=AAA Single\nExec=sh -c \"env > {0}.part && mv {0}.part {0}\"\n", env.display())).unwrap();
    std::fs::write(apps.join("test.one.desktop"), format!("[Desktop Entry]\nType=Application\nName=AAB One\nExec=touch {}\nSingleMainWindow=true\n", started.display())).unwrap();
    let (mut single, window, _) = keyed_window(&compositor, "test.single");
    let (_one, _, _) = keyed_window(&compositor, "test.one");
    let _b = TestWindow::open(&compositor.wayland, "test.b", 0xff808080);
    wait_for("b focused", || {
        (compositor.focused_app()? == "test.b").then_some(())
    });
    let token_of = |env: &std::path::Path| {
        std::fs::read_to_string(env).ok().map(|t| {
            t.lines()
                .find_map(|l| l.strip_prefix("XDG_ACTIVATION_TOKEN="))
                .map(str::to_owned)
        })
    };

    tap_home_app(&compositor, "test.single");
    let token = wait_for("the launch", || token_of(&env)).expect("a token handed over");
    activate(&mut single, token, &window);
    wait_for("its window forward", || {
        (compositor.focused_app()? == "test.single"
            && compositor.state().view == subline_ipc::View::Cell)
            .then_some(())
    });

    tap_home_app(&compositor, "test.one");
    wait_for("the one window forward", || {
        (compositor.focused_app()? == "test.one"
            && compositor.state().view == subline_ipc::View::Cell)
            .then_some(())
    });
    compositor.wait_still();
    assert!(!started.exists(), "SingleMainWindow is not started again");

    compositor.configure("[launch]\nraise = false\n");
    std::fs::remove_file(&env).unwrap();
    tap_home_app(&compositor, "test.single");
    assert_eq!(
        wait_for("the launch", || token_of(&env)),
        None,
        "no token when off"
    );
}

/// Opened from the home of an empty drawer, an app that brings its running window forward has it
/// in the drawer.
#[test]
fn a_running_app_opened_in_an_empty_drawer_comes_into_it() {
    let compositor = Compositor::start("952x1520");
    let apps = compositor.data_home().join("applications");
    std::fs::create_dir_all(&apps).unwrap();
    let env = compositor.dir().join("env");
    std::fs::write(apps.join("test.single.desktop"), format!("[Desktop Entry]\nType=Application\nName=AAA Single\nExec=sh -c \"env > {0}.part && mv {0}.part {0}\"\n", env.display())).unwrap();
    let (mut single, window, _) = keyed_window(&compositor, "test.single");
    let _b = TestWindow::open(&compositor.wayland, "test.b", 0xff808080);
    compositor.wait_still();
    compositor.send(Request::Perform("drawer".into()));
    compositor.wait_still();
    let single_app = wait_for("the app in the drawer", || {
        match compositor.send(Request::HomeApps) {
            Response::HomeApps(apps) => apps.into_iter().find(|a| a.id == "test.single"),
            _ => None,
        }
    });
    compositor.tap_rect(single_app.rect);
    let token = wait_for("the launch", || {
        let env = std::fs::read_to_string(&env).ok()?;
        env.lines()
            .find_map(|l| l.strip_prefix("XDG_ACTIVATION_TOKEN="))
            .map(str::to_owned)
    });
    activate(&mut single, token, &window);
    wait_for("its window in the drawer", || {
        let state = compositor.state();
        let held = state.drawers.iter().find(|d| d.open)?.window.clone()?;
        (held.app_id.as_deref() == Some("test.single")).then_some(())
    });
}

#[test]
fn a_locked_pointer_stays_and_its_window_hears_the_motion() {
    let compositor = Compositor::start("1280x800");
    let mut client = Client::connect(&compositor);
    let qh = client.queue.handle();
    let seat: wl_seat::WlSeat = client.bind(5);
    let pointer = seat.get_pointer(&qh, ());
    let constraints: ZwpPointerConstraintsV1 = client.bind(1);
    let relative: ZwpRelativePointerManagerV1 = client.bind(1);
    let _relative = relative.get_relative_pointer(&pointer, &qh, ());
    let (surface, _toplevel) = client.window("test.game");
    surface.commit();
    client.until("configure", |s| s.configured.is_some());
    let size = client.state.configured.unwrap().1;
    client.draw(&surface, size);
    client.roundtrip();
    wait_for("the game focused", || {
        (compositor.focused_app()? == "test.game").then_some(())
    });
    compositor.wait_still();
    let [x, y] = compositor.outputs().pointer;
    compositor.pointer_by(640.0 - x, 400.0 - y);
    client.until("pointer enter", |s| s.entered);

    let _lock = constraints.lock_pointer(&surface, &pointer, None, Lifetime::Persistent, &qh, ());
    surface.commit();
    client.until("locked", |s| s.locked);
    let before = compositor.outputs().pointer;
    compositor.pointer_by(40.0, -25.0);
    client.until("relative motion", |s| s.relative == (40.0, -25.0));
    assert_eq!(
        compositor.outputs().pointer,
        before,
        "the pointer stays where it was locked"
    );
}

impl Dispatch<wl_registry::WlRegistry, GlobalListContents> for State {
    fn event(
        _: &mut Self,
        _: &wl_registry::WlRegistry,
        _: wl_registry::Event,
        _: &GlobalListContents,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}

impl Dispatch<xdg_wm_base::XdgWmBase, ()> for State {
    fn event(
        _: &mut Self,
        wm: &xdg_wm_base::XdgWmBase,
        event: xdg_wm_base::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let xdg_wm_base::Event::Ping { serial } = event {
            wm.pong(serial);
        }
    }
}

impl Dispatch<xdg_surface::XdgSurface, ()> for State {
    fn event(
        state: &mut Self,
        xdg: &xdg_surface::XdgSurface,
        event: xdg_surface::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let xdg_surface::Event::Configure { serial } = event {
            xdg.ack_configure(serial);
            state.configures += 1;
            let size = state.configured.map_or((640, 480), |c| c.1);
            state.configured = Some((serial, size));
        }
    }
}

impl Dispatch<xdg_toplevel::XdgToplevel, ()> for State {
    fn event(
        state: &mut Self,
        _: &xdg_toplevel::XdgToplevel,
        event: xdg_toplevel::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let xdg_toplevel::Event::Configure { width, height, .. } = event
            && width > 0
            && height > 0
        {
            state.configured = Some((state.configured.map_or(0, |c| c.0), (width, height)));
        }
    }
}

impl Dispatch<ZxdgToplevelDecorationV1, ()> for State {
    fn event(
        state: &mut Self,
        _: &ZxdgToplevelDecorationV1,
        event: zxdg_toplevel_decoration_v1::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let zxdg_toplevel_decoration_v1::Event::Configure {
            mode: WEnum::Value(mode),
        } = event
        {
            state.decoration = Some(mode);
        }
    }
}

impl Dispatch<ZwlrForeignToplevelManagerV1, ()> for State {
    fn event(
        state: &mut Self,
        _: &ZwlrForeignToplevelManagerV1,
        event: zwlr_foreign_toplevel_manager_v1::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let zwlr_foreign_toplevel_manager_v1::Event::Toplevel { toplevel } = event {
            state.wlr.push((toplevel, Toplevel::default()));
        }
    }

    event_created_child!(State, ZwlrForeignToplevelManagerV1, [zwlr_foreign_toplevel_manager_v1::EVT_TOPLEVEL_OPCODE => (ZwlrForeignToplevelHandleV1, ())]);
}

impl Dispatch<ZwlrForeignToplevelHandleV1, ()> for State {
    fn event(
        state: &mut Self,
        handle: &ZwlrForeignToplevelHandleV1,
        event: zwlr_foreign_toplevel_handle_v1::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        let Some((_, t)) = state.wlr.iter_mut().find(|(h, _)| h == handle) else {
            return;
        };
        match event {
            zwlr_foreign_toplevel_handle_v1::Event::Title { title } => t.title = title,
            zwlr_foreign_toplevel_handle_v1::Event::AppId { app_id } => t.app_id = app_id,
            zwlr_foreign_toplevel_handle_v1::Event::State { state } => {
                let activated = zwlr_foreign_toplevel_handle_v1::State::Activated as u32;
                t.activated = state
                    .as_chunks::<4>()
                    .0
                    .iter()
                    .any(|s| u32::from_ne_bytes(*s) == activated);
            }
            zwlr_foreign_toplevel_handle_v1::Event::Closed => t.closed = true,
            _ => {}
        }
    }
}

impl Dispatch<ExtForeignToplevelListV1, ()> for State {
    fn event(
        state: &mut Self,
        _: &ExtForeignToplevelListV1,
        event: ext_foreign_toplevel_list_v1::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let ext_foreign_toplevel_list_v1::Event::Toplevel { toplevel } = event {
            state.ext.push((toplevel, Toplevel::default()));
        }
    }

    event_created_child!(State, ExtForeignToplevelListV1, [ext_foreign_toplevel_list_v1::EVT_TOPLEVEL_OPCODE => (ExtForeignToplevelHandleV1, ())]);
}

impl Dispatch<ExtForeignToplevelHandleV1, ()> for State {
    fn event(
        state: &mut Self,
        handle: &ExtForeignToplevelHandleV1,
        event: ext_foreign_toplevel_handle_v1::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        let Some((_, t)) = state.ext.iter_mut().find(|(h, _)| h == handle) else {
            return;
        };
        match event {
            ext_foreign_toplevel_handle_v1::Event::Title { title } => t.title = title,
            ext_foreign_toplevel_handle_v1::Event::AppId { app_id } => t.app_id = app_id,
            ext_foreign_toplevel_handle_v1::Event::Closed => t.closed = true,
            _ => {}
        }
    }
}

impl Dispatch<ExtIdleNotificationV1, ()> for State {
    fn event(
        state: &mut Self,
        _: &ExtIdleNotificationV1,
        event: ext_idle_notification_v1::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        match event {
            ext_idle_notification_v1::Event::Idled => state.idle.push("idled"),
            ext_idle_notification_v1::Event::Resumed => state.idle.push("resumed"),
            _ => {}
        }
    }
}

impl Dispatch<wl_pointer::WlPointer, ()> for State {
    fn event(
        state: &mut Self,
        _: &wl_pointer::WlPointer,
        event: wl_pointer::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let wl_pointer::Event::Enter { .. } = event {
            state.entered = true;
        }
    }
}

impl Dispatch<wl_keyboard::WlKeyboard, ()> for State {
    fn event(
        state: &mut Self,
        _: &wl_keyboard::WlKeyboard,
        event: wl_keyboard::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        match event {
            wl_keyboard::Event::Enter { serial, .. } => state.keyboard_enter = Some(serial),
            wl_keyboard::Event::Key {
                key,
                state: WEnum::Value(wl_keyboard::KeyState::Pressed),
                ..
            } => state.keys.push(key),
            _ => {}
        }
    }
}

impl Dispatch<XdgActivationTokenV1, ()> for State {
    fn event(
        state: &mut Self,
        _: &XdgActivationTokenV1,
        event: xdg_activation_token_v1::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let xdg_activation_token_v1::Event::Done { token } = event {
            state.token = Some(token);
        }
    }
}

impl Dispatch<ZwpLockedPointerV1, ()> for State {
    fn event(
        state: &mut Self,
        _: &ZwpLockedPointerV1,
        event: zwp_locked_pointer_v1::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        match event {
            zwp_locked_pointer_v1::Event::Locked => state.locked = true,
            zwp_locked_pointer_v1::Event::Unlocked => state.locked = false,
            _ => {}
        }
    }
}

impl Dispatch<ZwpRelativePointerV1, ()> for State {
    fn event(
        state: &mut Self,
        _: &ZwpRelativePointerV1,
        event: zwp_relative_pointer_v1::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let zwp_relative_pointer_v1::Event::RelativeMotion { dx, dy, .. } = event {
            state.relative.0 += dx;
            state.relative.1 += dy;
        }
    }
}

impl Dispatch<ExtDataControlDeviceV1, ()> for State {
    fn event(
        state: &mut Self,
        _: &ExtDataControlDeviceV1,
        event: ext_data_control_device_v1::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        match event {
            ext_data_control_device_v1::Event::DataOffer { id } => {
                state.offers.push((id, Vec::new()))
            }
            ext_data_control_device_v1::Event::Selection { id } => state.selection = id,
            ext_data_control_device_v1::Event::PrimarySelection { id } => {
                state.control_primary = id
            }
            _ => {}
        }
    }

    event_created_child!(State, ExtDataControlDeviceV1, [ext_data_control_device_v1::EVT_DATA_OFFER_OPCODE => (ExtDataControlOfferV1, ())]);
}

impl Dispatch<ExtDataControlOfferV1, ()> for State {
    fn event(
        state: &mut Self,
        offer: &ExtDataControlOfferV1,
        event: ext_data_control_offer_v1::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let ext_data_control_offer_v1::Event::Offer { mime_type } = event
            && let Some((_, mimes)) = state.offers.iter_mut().find(|(o, _)| o == offer)
        {
            mimes.push(mime_type);
        }
    }
}

impl Dispatch<ExtDataControlSourceV1, ()> for State {
    fn event(
        state: &mut Self,
        _: &ExtDataControlSourceV1,
        event: ext_data_control_source_v1::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let ext_data_control_source_v1::Event::Send { mime_type, fd } = event {
            std::io::Write::write_all(
                &mut std::fs::File::from(fd),
                b"copied by a clipboard manager",
            )
            .unwrap();
            state.sent.push(mime_type);
        }
    }
}

impl Dispatch<ZwpPrimarySelectionDeviceV1, ()> for State {
    fn event(
        state: &mut Self,
        _: &ZwpPrimarySelectionDeviceV1,
        event: zwp_primary_selection_device_v1::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        match event {
            zwp_primary_selection_device_v1::Event::DataOffer { offer } => {
                state.primary_offers.push(offer)
            }
            zwp_primary_selection_device_v1::Event::Selection { id } => state.primary = id,
            _ => {}
        }
    }

    event_created_child!(State, ZwpPrimarySelectionDeviceV1, [zwp_primary_selection_device_v1::EVT_DATA_OFFER_OPCODE => (ZwpPrimarySelectionOfferV1, ())]);
}

impl Dispatch<ZwpKeyboardShortcutsInhibitorV1, ()> for State {
    fn event(
        state: &mut Self,
        _: &ZwpKeyboardShortcutsInhibitorV1,
        event: zwp_keyboard_shortcuts_inhibitor_v1::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        match event {
            zwp_keyboard_shortcuts_inhibitor_v1::Event::Active => state.inhibited = Some(true),
            zwp_keyboard_shortcuts_inhibitor_v1::Event::Inactive => state.inhibited = Some(false),
            _ => {}
        }
    }
}

macro_rules! ignore {
    ($($t:ty),*) => {$(
        impl Dispatch<$t, ()> for State {
            fn event(_: &mut Self, _: &$t, _: <$t as Proxy>::Event, _: &(), _: &Connection, _: &QueueHandle<Self>) {}
        }
    )*};
}

ignore!(
    wl_compositor::WlCompositor,
    wl_surface::WlSurface,
    wl_seat::WlSeat,
    wl_shm::WlShm,
    wl_shm_pool::WlShmPool,
    wl_subcompositor::WlSubcompositor,
    wl_subsurface::WlSubsurface,
    ZxdgDecorationManagerV1,
    ExtIdleNotifierV1,
    ZwpIdleInhibitManagerV1,
    ZwpIdleInhibitorV1,
    ExtDataControlManagerV1,
    ZwpPrimarySelectionDeviceManagerV1,
    ZwpPrimarySelectionOfferV1,
    ZwpKeyboardShortcutsInhibitManagerV1,
    ZwpPointerConstraintsV1,
    ZwpRelativePointerManagerV1,
    XdgActivationV1
);

impl Dispatch<wl_buffer::WlBuffer, ()> for State {
    fn event(
        state: &mut Self,
        buffer: &wl_buffer::WlBuffer,
        event: wl_buffer::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let wl_buffer::Event::Release = event {
            state.released.push(buffer.clone());
        }
    }
}

impl Dispatch<WpSecurityContextManagerV1, ()> for State {
    fn event(
        _: &mut Self,
        _: &WpSecurityContextManagerV1,
        _: <WpSecurityContextManagerV1 as Proxy>::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}

impl Dispatch<WpSecurityContextV1, ()> for State {
    fn event(
        _: &mut Self,
        _: &WpSecurityContextV1,
        _: <WpSecurityContextV1 as Proxy>::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}

#[test]
fn kept_awake_idle_is_not_heard() {
    let compositor = Compositor::start("1280x800");
    compositor.action(subline_ipc::Action::KeepAwake);
    assert!(compositor.state().power.keep_awake);
    let mut client = Client::connect(&compositor);
    let qh = client.queue.handle();
    let notifier: ExtIdleNotifierV1 = client.bind(2);
    let seat: wl_seat::WlSeat = client.bind(1);
    let after = Duration::from_millis(500);
    let _n = notifier.get_idle_notification(after.as_millis() as u32, &seat, &qh, ());
    client.roundtrip();
    std::thread::sleep(Duration::from_millis(1200));
    client.roundtrip();
    assert!(client.state.idle.is_empty(), "{:?}", client.state.idle);
    let let_go = Instant::now();
    compositor.action(subline_ipc::Action::KeepAwake);
    client.until("idled after it was let go", |s| s.idle == ["idled"]);
    assert!(let_go.elapsed() >= after, "counted from then");
}
