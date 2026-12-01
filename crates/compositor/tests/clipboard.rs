//! The clipboard history: what an app copies is kept and chosen again from the clipboard
//! panel, a password manager's secret is not, and the text outlives the app that copied it.

mod common;

use std::{
    os::{fd::AsFd, fd::AsRawFd, unix::net::UnixStream},
    sync::atomic::Ordering,
    time::{Duration, Instant},
};

use common::{Compositor, wait_for};
use subline_ipc::{Action, ClipboardEntry, ClipboardState, PowerHook, Request, Response};
use wayland_client::{
    Connection, Dispatch, EventQueue, Proxy, QueueHandle, WEnum, event_created_child,
    globals::{GlobalList, GlobalListContents, registry_queue_init},
    protocol::{
        wl_buffer, wl_compositor, wl_data_device, wl_data_device_manager, wl_data_offer,
        wl_data_source, wl_keyboard, wl_registry, wl_seat, wl_shm, wl_shm_pool, wl_surface,
    },
};
use wayland_protocols::{
    ext::data_control::v1::client::{
        ext_data_control_device_v1::{self, ExtDataControlDeviceV1},
        ext_data_control_manager_v1::ExtDataControlManagerV1,
        ext_data_control_offer_v1::ExtDataControlOfferV1,
        ext_data_control_source_v1::{self, ExtDataControlSourceV1},
    },
    xdg::shell::client::{xdg_surface, xdg_toplevel, xdg_wm_base},
};

const HINT: &str = "x-kde-passwordManagerHint";
const TEXT: &str = "text/plain;charset=utf-8";

#[derive(Default)]
struct State {
    configured: Option<(i32, i32)>,
    /// wl_keyboard.enter heard, and keys pressed while it had the keyboard.
    entered: usize,
    keys: Vec<u32>,
    /// What each source copied holds.
    sources: Vec<(wl_data_source::WlDataSource, String)>,
    /// The types the compositor asked the sources for.
    asked: Vec<String>,
    control: Vec<(ExtDataControlSourceV1, String)>,
    selection: Option<ExtDataControlOfferV1>,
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

    fn until(&mut self, what: &str, mut done: impl FnMut(&State) -> bool) {
        let deadline = Instant::now() + Duration::from_secs(5);
        while !done(&self.state) {
            assert!(Instant::now() < deadline, "timed out waiting for {what}");
            self.pump();
        }
    }

    /// Hears what came, answering what asks to be.
    fn pump(&mut self) {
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

    fn roundtrip(&mut self) {
        self.queue.roundtrip(&mut self.state).unwrap();
    }
}

/// A window of `app_id` that has the keyboard and copies through its data device.
struct App {
    client: Client,
    device: wl_data_device::WlDataDevice,
    manager: wl_data_device_manager::WlDataDeviceManager,
    _surface: wl_surface::WlSurface,
}

impl App {
    fn open(compositor: &Compositor, app_id: &str) -> Self {
        let mut client = Client::connect(compositor);
        let qh = client.queue.handle();
        let seat: wl_seat::WlSeat = client.bind(5);
        let _keyboard = seat.get_keyboard(&qh, ());
        let manager: wl_data_device_manager::WlDataDeviceManager = client.bind(3);
        let device = manager.get_data_device(&seat, &qh, ());
        let compositor_global: wl_compositor::WlCompositor = client.bind(4);
        let wm: xdg_wm_base::XdgWmBase = client.bind(1);
        let surface = compositor_global.create_surface(&qh, ());
        let xdg = wm.get_xdg_surface(&surface, &qh, ());
        let toplevel = xdg.get_toplevel(&qh, ());
        toplevel.set_app_id(app_id.into());
        surface.commit();
        client.until("configure", |s| s.configured.is_some());
        let (w, h) = client.state.configured.unwrap();
        let shm: wl_shm::WlShm = client.bind(1);
        let file = tempfile();
        file.set_len((w * h * 4) as u64).unwrap();
        let pool = shm.create_pool(file.as_fd(), w * h * 4, &qh, ());
        let buffer = pool.create_buffer(0, w, h, w * 4, wl_shm::Format::Xrgb8888, &qh, ());
        pool.destroy();
        surface.attach(Some(&buffer), 0, 0);
        surface.damage_buffer(0, 0, w, h);
        surface.commit();
        client.until("the keyboard", |s| s.entered > 0);
        Self {
            client,
            device,
            manager,
            _surface: surface,
        }
    }

    /// Copies `text`, offered as plain text and, if `secret`, with a password manager's hint.
    fn copy(&mut self, text: &str, secret: bool) {
        let qh = self.client.queue.handle();
        let source = self.manager.create_data_source(&qh, ());
        source.offer(TEXT.into());
        source.offer("text/plain".into());
        if secret {
            source.offer(HINT.into());
        }
        self.device.set_selection(Some(&source), 0);
        self.client.state.sources.push((source, text.to_owned()));
        self.client.roundtrip();
    }

    /// Serves the clipboard until `done`.
    fn serve(&mut self, what: &str, done: impl FnMut(&State) -> bool) {
        self.client.until(what, done);
    }
}

fn tempfile() -> std::fs::File {
    static N: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
    let path = std::env::temp_dir().join(format!(
        "subline-clip-{}-{}",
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

fn list(c: &Compositor) -> Vec<ClipboardEntry> {
    match c.send(Request::ClipboardList) {
        Response::Clipboard(entries) => entries,
        other => panic!("unexpected {other:?}"),
    }
}

fn texts(c: &Compositor) -> Vec<String> {
    list(c).into_iter().map(|e| e.text).collect()
}

fn panel(c: &Compositor) -> ClipboardState {
    c.state().clipboard.unwrap()
}

fn key(c: &Compositor, code: u32) {
    c.send(Request::KeyTap { code });
}

/// What the clipboard holds, as a clipboard manager reads it.
fn clipboard_text(c: &Compositor) -> String {
    String::from_utf8(clipboard_read(c, TEXT)).unwrap()
}

fn clipboard_read(c: &Compositor, mime: &str) -> Vec<u8> {
    let mut reader = Client::connect(c);
    let qh = reader.queue.handle();
    let manager: ExtDataControlManagerV1 = reader.bind(1);
    let seat: wl_seat::WlSeat = reader.bind(1);
    let _device = manager.get_data_device(&seat, &qh, ());
    reader.until("the selection", |s| s.selection.is_some());
    let offer = reader.state.selection.clone().unwrap();
    let (mut rx, tx) = std::io::pipe().unwrap();
    offer.receive(mime.into(), tx.as_fd());
    drop(tx);
    reader.roundtrip();
    let mut bytes = Vec::new();
    std::io::Read::read_to_end(&mut rx, &mut bytes).unwrap();
    bytes
}

#[test]
fn what_an_app_copies_is_kept_and_chosen_again() {
    let c = Compositor::start("952x1520");
    let mut app = App::open(&c, "test.copier");
    app.copy("first", false);
    app.serve("first kept", |_| texts(&c) == ["first"]);
    app.copy("second", false);
    app.serve("second kept", |_| texts(&c) == ["second", "first"]);
    app.copy("first", false);
    app.serve("the same text rises", |_| texts(&c) == ["first", "second"]);
    let entries = list(&c);
    assert_eq!(
        entries[0].app_id.as_deref(),
        Some("test.copier"),
        "the window that copied"
    );
    c.send(Request::ClipboardPick(1));
    assert_eq!(texts(&c), ["second", "first"], "a pick goes to the top");
    assert_eq!(clipboard_text(&c), "second");
    assert_eq!(
        texts(&c),
        ["second", "first"],
        "what the shell puts on the clipboard is not recorded again"
    );
}

#[test]
fn a_copy_is_kept_while_nothing_is_drawn() {
    let c = Compositor::start("952x1520");
    c.wait_still();
    let mut tool = Client::connect(&c);
    let qh = tool.queue.handle();
    let manager: ExtDataControlManagerV1 = tool.bind(1);
    let seat: wl_seat::WlSeat = tool.bind(1);
    let device = manager.get_data_device(&seat, &qh, ());
    let source = manager.create_data_source(&qh, ());
    source.offer(TEXT.into());
    device.set_selection(Some(&source));
    tool.state.control.push((source, "from a tool".to_owned()));
    tool.roundtrip();
    tool.until("a tool's copy kept", |_| texts(&c) == ["from a tool"]);
}

#[test]
fn a_password_managers_secret_is_not_kept() {
    let c = Compositor::start("952x1520");
    let mut app = App::open(&c, "test.keepass");
    app.copy("hunter2", true);
    app.serve("the hint asked for", |s| s.asked.iter().any(|m| m == HINT));
    for _ in 0..20 {
        app.client.pump();
    }
    assert!(texts(&c).is_empty(), "{:?}", texts(&c));
    app.copy("not a secret", false);
    app.serve("the plain text kept", |_| texts(&c) == ["not a secret"]);
}

#[test]
fn ignored_apps_and_the_lock_keep_nothing() {
    let c = Compositor::new("1280x800")
        .config("version = 1\n[clipboard]\nignore = \"org.keepassxc.*, test.ignored\"\n")
        .start();
    let mut app = App::open(&c, "test.ignored");
    app.copy("from an ignored app", false);
    app.copy("again", false);
    for _ in 0..20 {
        app.client.pump();
    }
    assert!(texts(&c).is_empty(), "{:?}", texts(&c));

    let mut tool = Client::connect(&c);
    let qh = tool.queue.handle();
    let manager: ExtDataControlManagerV1 = tool.bind(1);
    let seat: wl_seat::WlSeat = tool.bind(1);
    let device = manager.get_data_device(&seat, &qh, ());
    let copy = |tool: &mut Client, text: &str| {
        let source = manager.create_data_source(&qh, ());
        source.offer(TEXT.into());
        device.set_selection(Some(&source));
        tool.state.control.push((source, text.to_owned()));
        tool.roundtrip();
    };
    copy(&mut tool, "from a tool");
    tool.until("a tool's copy kept", |_| texts(&c) == ["from a tool"]);
    assert_eq!(list(&c)[0].app_id, None, "a tool has no window");

    c.action(Action::Lock);
    wait_for("locked", || c.state().locked.then_some(()));
    copy(&mut tool, "while locked");
    for _ in 0..20 {
        tool.pump();
    }
    assert_eq!(texts(&c), ["from a tool"]);
    c.send(Request::Power(PowerHook::Unlock));
    wait_for("unlocked", || (!c.state().locked).then_some(()));
}

#[test]
fn the_text_outlives_the_app_that_copied_it() {
    let c = Compositor::start("952x1520");
    let mut app = App::open(&c, "test.leaving");
    app.copy("still here", false);
    app.serve("kept", |_| texts(&c) == ["still here"]);
    drop(app);
    wait_for("the app gone", || c.focused_app().is_none().then_some(()));
    assert_eq!(clipboard_text(&c), "still here");
}

#[test]
fn the_panel_filters_as_typed_and_keeps_the_keys_from_the_app() {
    let c = Compositor::start("952x1520");
    let mut app = App::open(&c, "test.paster");
    for t in ["안녕 세상", "another line", "안녕하세요"] {
        app.copy(t, false);
        app.serve(t, |_| texts(&c).first().is_some_and(|f| f == t));
    }
    let entered = app.client.state.entered;
    c.action(Action::Clipboard);
    wait_for("the panel out", || {
        Some(panel(&c)).filter(|p| p.open && p.rows.len() == 3)
    });
    assert!(panel(&c).rows[0].chosen, "the newest is picked");
    // The built-in input method types 2-bul Hangul: d k s is 안, still being composed.
    for code in [32, 37, 31] {
        key(&c, code);
    }
    let p = wait_for("filtered", || {
        Some(panel(&c)).filter(|p| p.filter == "안" && p.rows.len() == 2)
    });
    assert_eq!(p.rows.iter().map(|r| r.entry).collect::<Vec<_>>(), [0, 2]);
    key(&c, 108);
    wait_for("the next row picked", || {
        panel(&c)
            .rows
            .get(1)
            .is_some_and(|r| r.chosen)
            .then_some(())
    });
    // A key that types nothing in the filter is the panel's too.
    key(&c, 59);
    key(&c, 28);
    wait_for("closed", || (!panel(&c).open).then_some(()));
    assert_eq!(texts(&c)[0], "안녕 세상");
    for _ in 0..10 {
        app.client.pump();
    }
    assert!(
        app.client.state.keys.is_empty(),
        "the app heard {:?}",
        app.client.state.keys
    );
    assert_eq!(
        app.client.state.entered, entered,
        "the window kept the keyboard focus all along"
    );
    assert_eq!(c.focused_app().as_deref(), Some("test.paster"));
    assert_eq!(panel(&c).filter, "", "the filter goes with the panel");
    assert_eq!(clipboard_text(&c), "안녕 세상");
}

#[test]
fn a_finger_scrolls_the_rows_away_from_the_pick_and_a_key_brings_it_back() {
    let c = Compositor::start("952x1520");
    let mut app = App::open(&c, "test.copier");
    for i in 0..12 {
        let t = format!("line {i}");
        app.copy(&t, false);
        app.serve(&t, |_| texts(&c).first().is_some_and(|f| *f == t));
    }
    c.action(Action::Clipboard);
    let p = wait_for("the panel out", || {
        Some(panel(&c)).filter(|p| p.open && p.rows.len() == 8)
    });
    assert!(p.rows[0].chosen && p.rows[0].entry == 0);
    let mid = |r: [i32; 4]| c.at_px(((r[0] + r[2] / 2) as f64, (r[1] + r[3] / 2) as f64));
    c.replay_finger(&common::drag(mid(p.rows[6].rect), mid(p.rows[2].rect), 400));
    c.wait_still();
    let p = panel(&c);
    assert!(
        p.rows[0].entry >= 4,
        "the rows stay where the finger left them: {:?}",
        p.rows.iter().map(|r| r.entry).collect::<Vec<_>>()
    );
    assert!(
        p.rows.iter().all(|r| !r.chosen),
        "the pick is out of sight, where it was"
    );
    assert!(p.rows.last().unwrap().entry <= 11);

    key(&c, 108);
    c.wait_still();
    let p = panel(&c);
    assert_eq!(
        (p.rows[0].entry, p.rows[0].chosen),
        (1, true),
        "the arrow's pick comes into sight"
    );

    c.replay_finger(&common::drag(mid(p.rows[1].rect), mid(p.rows[6].rect), 400));
    c.wait_still();
    assert_eq!(
        panel(&c).rows[0].entry,
        0,
        "pulled past the top it comes back to it"
    );

    c.pointer_to(mid(panel(&c).rows[3].rect));
    c.send(Request::PointerAxis {
        dx: 0.0,
        dy: 5000.0,
    });
    c.wait_still();
    let p = panel(&c);
    assert!(p.open, "the wheel does not close the panel");
    assert_eq!(
        p.rows.last().unwrap().entry,
        11,
        "the wheel turns the list to its end"
    );
}

#[test]
fn a_fingers_tap_on_a_row_copies_it_and_closes_the_panel() {
    let c = Compositor::start("952x1520");
    let mut app = App::open(&c, "test.copier");
    for t in ["apple", "banana", "cherry"] {
        app.copy(t, false);
        app.serve(t, |_| texts(&c).first().is_some_and(|f| f == t));
    }
    c.action(Action::ControlCenter);
    c.cc();
    c.wait_still();
    c.cc_tap("button:clipboard");
    let p = wait_for("the history out", || {
        Some(panel(&c)).filter(|p| p.open && p.rows.len() == 3)
    });
    c.wait_still();
    let row = p.rows.iter().find(|r| r.text == "apple").unwrap();
    c.tap_rect(row.rect);
    wait_for("the panel closed", || (!panel(&c).open).then_some(()));
    assert_eq!(texts(&c), ["apple", "cherry", "banana"]);
    assert_eq!(clipboard_text(&c), "apple");
}

#[test]
fn the_panel_calls_no_keyboard_and_a_key_touched_types_its_filter() {
    let c = Compositor::start("952x1520");
    let mut app = App::open(&c, "test.paster");
    for t in ["apple", "banana"] {
        app.copy(t, false);
        app.serve(t, |_| texts(&c).first().is_some_and(|f| f == t));
    }
    c.action(Action::Clipboard);
    wait_for("the panel out", || {
        Some(panel(&c)).filter(|p| p.open && p.rows.len() == 2)
    });
    c.wait_still();
    assert!(!c.state().osk, "picking from the list needs no keyboard");
    c.action(Action::ToggleKeyboard);
    wait_for("the keyboard called", || c.state().osk.then_some(()));
    c.wait_still();
    // A key beside the panel is the keyboard's: the panel stays and filters.
    c.tap(common::keys::key_where(
        subline_osk_layout::Layer::Latin,
        |_, a| a == subline_osk_layout::Action::Char('b'),
    ));
    let p = wait_for("filtered by touch", || {
        Some(panel(&c)).filter(|p| !p.filter.is_empty())
    });
    assert!(p.open, "{p:?}");
}

#[test]
fn esc_closes_the_panel_and_clear_all_forgets() {
    let c = Compositor::start("952x1520");
    let mut app = App::open(&c, "test.clear");
    app.copy("one", false);
    app.serve("kept", |_| texts(&c) == ["one"]);
    c.action(Action::Clipboard);
    wait_for("the panel out", || panel(&c).open.then_some(()));
    key(&c, 1);
    wait_for("closed", || (!panel(&c).open).then_some(()));
    c.action(Action::Clipboard);
    let clear = wait_for("clear all", || panel(&c).clear.filter(|_| panel(&c).open));
    c.tap(c.at_px((
        clear[0] as f64 + clear[2] as f64 / 2.0,
        clear[1] as f64 + clear[3] as f64 / 2.0,
    )));
    wait_for("forgotten", || texts(&c).is_empty().then_some(()));
    assert!(panel(&c).open, "clearing leaves the panel out");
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
            state.configured.get_or_insert((640, 480));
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
            state.configured = Some((width, height));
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
            wl_keyboard::Event::Enter { .. } => state.entered += 1,
            wl_keyboard::Event::Key {
                key,
                state: WEnum::Value(wl_keyboard::KeyState::Pressed),
                ..
            } => state.keys.push(key),
            _ => {}
        }
    }
}

impl Dispatch<wl_data_source::WlDataSource, ()> for State {
    fn event(
        state: &mut Self,
        source: &wl_data_source::WlDataSource,
        event: wl_data_source::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let wl_data_source::Event::Send { mime_type, fd } = event
            && let Some((_, text)) = state.sources.iter().find(|(s, _)| s == source)
        {
            let body = if mime_type == HINT {
                "secret"
            } else {
                text.as_str()
            };
            let _ = std::io::Write::write_all(&mut std::fs::File::from(fd), body.as_bytes());
            state.asked.push(mime_type);
        }
    }
}

impl Dispatch<ExtDataControlSourceV1, ()> for State {
    fn event(
        state: &mut Self,
        source: &ExtDataControlSourceV1,
        event: ext_data_control_source_v1::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let ext_data_control_source_v1::Event::Send { fd, .. } = event
            && let Some((_, text)) = state.control.iter().find(|(s, _)| s == source)
        {
            let _ = std::io::Write::write_all(&mut std::fs::File::from(fd), text.as_bytes());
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
        if let ext_data_control_device_v1::Event::Selection { id } = event {
            state.selection = id;
        }
    }

    event_created_child!(State, ExtDataControlDeviceV1, [ext_data_control_device_v1::EVT_DATA_OFFER_OPCODE => (ExtDataControlOfferV1, ())]);
}

impl Dispatch<wl_data_device::WlDataDevice, ()> for State {
    fn event(
        _: &mut Self,
        _: &wl_data_device::WlDataDevice,
        _: wl_data_device::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }

    event_created_child!(State, wl_data_device::WlDataDevice, [wl_data_device::EVT_DATA_OFFER_OPCODE => (wl_data_offer::WlDataOffer, ())]);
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
    wl_buffer::WlBuffer,
    wl_data_device_manager::WlDataDeviceManager,
    wl_data_offer::WlDataOffer,
    ExtDataControlManagerV1,
    ExtDataControlOfferV1
);

#[test]
fn a_click_on_the_top_bars_button_opens_the_history() {
    let c = Compositor::new("1280x800").config("version = 1\n").start();
    c.wait_still();
    let (x, w) = wait_for("the clipboard's button drawn", || {
        c.state().displays[0].top_bar_clipboard
    });
    assert!(x > 640 && x + w < 1280, "on the right: {x} {w}");
    assert_eq!(
        c.state().status.first().map(String::as_str),
        Some("clipboard")
    );
    let [px, py] = c.outputs().pointer;
    c.pointer_by(x as f64 + w as f64 / 2.0 - px, 16.0 - py);
    c.click();
    wait_for("the history open", || panel(&c).open.then_some(()));
    c.click();
    wait_for("the history closed", || {
        (!panel(&c).open && !c.state().animating).then_some(())
    });

    c.configure("version = 1\n\n[clipboard]\nhistory = 0\n");
    wait_for("no button drawn", || {
        c.state().displays[0]
            .top_bar_clipboard
            .is_none()
            .then_some(())
    });
    assert!(!c.state().status.iter().any(|s| s == "clipboard"));
}

#[test]
fn control_centers_button_hands_over_to_the_history() {
    let c = Compositor::start("952x1520");
    c.action(Action::ControlCenter);
    c.cc();
    c.wait_still();
    c.cc_tap("button:clipboard");
    wait_for("the history in its place", || {
        (panel(&c).open && c.state().control.is_none()).then_some(())
    });
    key(&c, 1);
    wait_for("the history closed", || (!panel(&c).open).then_some(()));

    c.configure("version = 1\n\n[clipboard]\nhistory = 0\n");
    c.action(Action::ControlCenter);
    c.wait_still();
    assert!(
        !c.cc().hits.iter().any(|h| h.name == "button:clipboard"),
        "hidden while nothing is kept"
    );
}

#[test]
fn a_screenshot_goes_on_the_clipboard_too() {
    let home = std::env::temp_dir().join(format!("subline-clip-shot-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&home);
    std::fs::create_dir_all(&home).unwrap();
    let c = Compositor::new("952x1520").envs(&[("HOME", &home)]).start();
    c.send(Request::Action(subline_ipc::Action::Screenshot));
    wait_for("capture mode", || c.state().capture);
    key(&c, 28);
    wait_for("copied and told", || {
        c.state()
            .notification_list
            .iter()
            .any(|n| n.summary == "스크린샷을 클립보드에 복사했어요")
            .then_some(())
    });
    let png = clipboard_read(&c, "image/png");
    let info = png::Decoder::new(std::io::Cursor::new(png))
        .read_info()
        .unwrap()
        .info()
        .clone();
    assert_eq!((info.width, info.height), (952, 1520));
    assert!(texts(&c).is_empty(), "a picture is not kept in the history");
    let _ = std::fs::remove_dir_all(&home);
}
