//! A minimal outside input method (as fcitx5 is to subline): input-method-v2 with a keyboard
//! grab and a popup, and a virtual keyboard to give keys back to the app.

use std::{
    os::unix::fs::FileExt,
    os::{
        fd::{AsFd, AsRawFd, OwnedFd},
        unix::net::UnixStream,
    },
    path::Path,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicU32, Ordering},
    },
    thread::JoinHandle,
};

use smithay_client_toolkit::shm::{Shm, ShmHandler, slot::SlotPool};
use wayland_client::{
    Connection, Dispatch, QueueHandle, WEnum, event_created_child,
    globals::{GlobalListContents, registry_queue_init},
    protocol::{
        wl_compositor::WlCompositor, wl_registry::WlRegistry, wl_seat::WlSeat, wl_shm,
        wl_surface::WlSurface,
    },
};
use wayland_protocols_misc::{
    zwp_input_method_v2::client::{
        zwp_input_method_keyboard_grab_v2::{self, ZwpInputMethodKeyboardGrabV2},
        zwp_input_method_manager_v2::ZwpInputMethodManagerV2,
        zwp_input_method_v2::{self, ZwpInputMethodV2},
        zwp_input_popup_surface_v2::{self, ZwpInputPopupSurfaceV2},
    },
    zwp_virtual_keyboard_v1::client::{
        zwp_virtual_keyboard_manager_v1::ZwpVirtualKeyboardManagerV1,
        zwp_virtual_keyboard_v1::ZwpVirtualKeyboardV1,
    },
};
use wayland_protocols_wlr::foreign_toplevel::v1::client::{
    zwlr_foreign_toplevel_handle_v1::{self, ZwlrForeignToplevelHandleV1},
    zwlr_foreign_toplevel_manager_v1::{self, ZwlrForeignToplevelManagerV1},
};

/// What the input method heard.
#[derive(Default)]
pub struct ImLog {
    pub active: AtomicBool,
    pub unavailable: AtomicBool,
    pub dones: AtomicU32,
    /// (evdev code, pressed) through the keyboard grab.
    pub keys: Mutex<Vec<(u32, bool)>>,
    /// The grab's events in the order they came.
    pub grabbed: Mutex<Vec<Grabbed>>,
    /// The texts around the cursor it was told, in order.
    pub surrounding: Mutex<Vec<String>>,
    /// Whom it composes for and which window has the keyboard, in the order it was told.
    pub places: Mutex<Vec<Told>>,
    /// Keymaps given to the grab.
    pub keymaps: AtomicU32,
    /// The text cursor, popup-local, last told to the popup.
    pub rectangle: Mutex<Option<(i32, i32, i32, i32)>>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Told {
    Activated,
    /// The state of a window.
    Window,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Grabbed {
    Keymap,
    /// evdev code, pressed
    Key(u32, bool),
    /// The layout the modifiers came with.
    Group(u32),
}

enum Command {
    /// For the state of that count of done events, else the last.
    Text {
        state: Option<u32>,
        commit: Option<String>,
        preedit: Option<String>,
    },
    Forward {
        code: u32,
        pressed: bool,
    },
    Popup {
        width: i32,
        height: i32,
        color: u32,
    },
    Ungrab,
}

pub struct InputMethod {
    pub log: Arc<ImLog>,
    commands: Arc<Mutex<Vec<Command>>>,
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl InputMethod {
    pub fn connect(wayland_socket: &Path) -> Self {
        let stream = UnixStream::connect(wayland_socket).expect("connect to subline");
        let log = Arc::new(ImLog::default());
        let commands = Arc::new(Mutex::new(Vec::new()));
        let stop = Arc::new(AtomicBool::new(false));
        let (log2, commands2, stop2) = (log.clone(), commands.clone(), stop.clone());
        let thread = std::thread::spawn(move || run(stream, log2, commands2, stop2));
        Self {
            log,
            commands,
            stop,
            thread: Some(thread),
        }
    }

    /// Commits the text and preedit as one state (commit_string, set_preedit_string, commit).
    pub fn text(&self, commit: Option<&str>, preedit: Option<&str>) {
        self.text_for(None, commit, preedit);
    }

    /// The same, answering the state it knew after `state` done events.
    pub fn text_for(&self, state: Option<u32>, commit: Option<&str>, preedit: Option<&str>) {
        self.commands.lock().unwrap().push(Command::Text {
            state,
            commit: commit.map(str::to_owned),
            preedit: preedit.map(str::to_owned),
        });
    }

    /// Gives a key back to the app through the virtual keyboard.
    pub fn forward(&self, code: u32, pressed: bool) {
        self.commands
            .lock()
            .unwrap()
            .push(Command::Forward { code, pressed });
    }

    /// Lets the keyboard go, as fcitx5 does when deactivated.
    pub fn ungrab(&self) {
        self.commands.lock().unwrap().push(Command::Ungrab);
    }

    pub fn popup(&self, width: i32, height: i32, color: u32) {
        self.commands.lock().unwrap().push(Command::Popup {
            width,
            height,
            color,
        });
    }
}

impl Drop for InputMethod {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

struct State {
    log: Arc<ImLog>,
    shm: Shm,
    keymap: Option<(OwnedFd, u32)>,
}

fn run(
    stream: UnixStream,
    log: Arc<ImLog>,
    commands: Arc<Mutex<Vec<Command>>>,
    stop: Arc<AtomicBool>,
) {
    let conn = Connection::from_socket(stream).unwrap();
    let (globals, mut queue) = registry_queue_init::<State>(&conn).unwrap();
    let qh = queue.handle();
    let seat: WlSeat = globals.bind(&qh, 1..=7, ()).unwrap();
    let compositor: WlCompositor = globals.bind(&qh, 4..=6, ()).unwrap();
    let manager: ZwpInputMethodManagerV2 = globals
        .bind(&qh, 1..=1, ())
        .expect("zwp_input_method_manager_v2");
    let vk_manager: ZwpVirtualKeyboardManagerV1 = globals
        .bind(&qh, 1..=1, ())
        .expect("zwp_virtual_keyboard_manager_v1");
    let _windows: ZwlrForeignToplevelManagerV1 = globals
        .bind(&qh, 1..=1, ())
        .expect("zwlr_foreign_toplevel_manager_v1");
    let shm = Shm::bind(&globals, &qh).unwrap();
    let mut pool = SlotPool::new(64 * 64 * 4, &shm).unwrap();
    let im = manager.get_input_method(&seat, &qh, ());
    let mut grab = Some(im.grab_keyboard(&qh, ()));
    let vk = vk_manager.create_virtual_keyboard(&seat, &qh, ());
    let mut vk_ready = false;
    let mut popups: Vec<(WlSurface, ZwpInputPopupSurfaceV2)> = Vec::new();
    let mut state = State {
        log: log.clone(),
        shm,
        keymap: None,
    };
    let started = std::time::Instant::now();
    while !stop.load(Ordering::Relaxed) {
        if !vk_ready && let Some((fd, size)) = state.keymap.take() {
            vk.keymap(1, fd.as_fd(), size);
            vk_ready = true;
        }
        for command in std::mem::take(&mut *commands.lock().unwrap()) {
            match command {
                Command::Text {
                    state,
                    commit,
                    preedit,
                } => {
                    if let Some(text) = commit {
                        im.commit_string(text);
                    }
                    if let Some(text) = preedit {
                        let end = text.len() as i32;
                        im.set_preedit_string(text, end, end);
                    }
                    im.commit(state.unwrap_or_else(|| log.dones.load(Ordering::Relaxed)));
                }
                Command::Forward { code, pressed } => {
                    assert!(vk_ready, "the virtual keyboard has no keymap yet");
                    vk.key(started.elapsed().as_millis() as u32, code, pressed as u32);
                }
                Command::Ungrab => {
                    if let Some(grab) = grab.take() {
                        grab.release();
                    }
                }
                Command::Popup {
                    width,
                    height,
                    color,
                } => {
                    let surface = compositor.create_surface(&qh, ());
                    let popup = im.get_input_popup_surface(&surface, &qh, ());
                    let (buffer, canvas) = pool
                        .create_buffer(width, height, width * 4, wl_shm::Format::Argb8888)
                        .unwrap();
                    for px in canvas.as_chunks_mut::<4>().0.iter_mut() {
                        px.copy_from_slice(&color.to_le_bytes());
                    }
                    buffer.attach_to(&surface).unwrap();
                    surface.damage_buffer(0, 0, width, height);
                    surface.commit();
                    popups.push((surface, popup));
                }
            }
        }
        queue.flush().unwrap();
        if let Some(guard) = queue.prepare_read() {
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
        if queue.dispatch_pending(&mut state).is_err() {
            break;
        }
    }
    // Safety: shutting down a socket we own; it is not used afterwards.
    unsafe { libc::shutdown(conn.backend().poll_fd().as_raw_fd(), libc::SHUT_RDWR) };
}

impl ShmHandler for State {
    fn shm_state(&mut self) -> &mut Shm {
        &mut self.shm
    }
}

impl Dispatch<WlRegistry, GlobalListContents> for State {
    fn event(
        _: &mut Self,
        _: &WlRegistry,
        _: <WlRegistry as wayland_client::Proxy>::Event,
        _: &GlobalListContents,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}

macro_rules! ignore {
    ($($t:ty),*) => {$(
        impl Dispatch<$t, ()> for State {
            fn event(_: &mut Self, _: &$t, _: <$t as wayland_client::Proxy>::Event, _: &(), _: &Connection, _: &QueueHandle<Self>) {}
        }
    )*};
}
ignore!(
    WlSeat,
    WlCompositor,
    WlSurface,
    ZwpInputMethodManagerV2,
    ZwpVirtualKeyboardManagerV1,
    ZwpVirtualKeyboardV1
);

impl Dispatch<ZwpInputMethodV2, ()> for State {
    fn event(
        state: &mut Self,
        _: &ZwpInputMethodV2,
        event: zwp_input_method_v2::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        match event {
            zwp_input_method_v2::Event::Activate => {
                state.log.places.lock().unwrap().push(Told::Activated);
                state.log.active.store(true, Ordering::Relaxed)
            }
            zwp_input_method_v2::Event::Deactivate => {
                state.log.active.store(false, Ordering::Relaxed)
            }
            zwp_input_method_v2::Event::Done => {
                state.log.dones.fetch_add(1, Ordering::Relaxed);
            }
            zwp_input_method_v2::Event::SurroundingText { text, .. } => {
                state.log.surrounding.lock().unwrap().push(text)
            }
            zwp_input_method_v2::Event::Unavailable => {
                state.log.unavailable.store(true, Ordering::Relaxed)
            }
            _ => {}
        }
    }
}

impl Dispatch<ZwpInputMethodKeyboardGrabV2, ()> for State {
    fn event(
        state: &mut Self,
        _: &ZwpInputMethodKeyboardGrabV2,
        event: zwp_input_method_keyboard_grab_v2::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        match event {
            zwp_input_method_keyboard_grab_v2::Event::Keymap { fd, size, .. } => {
                let mut text = vec![0; size as usize];
                let _ = std::fs::File::from(fd.try_clone().unwrap()).read_at(&mut text, 0);
                let text = String::from_utf8_lossy(&text);
                assert!(text.contains("xkb_keymap"), "a keymap");
                state.keymap = Some((fd, size));
                state.log.grabbed.lock().unwrap().push(Grabbed::Keymap);
                state.log.keymaps.fetch_add(1, Ordering::Relaxed);
            }
            zwp_input_method_keyboard_grab_v2::Event::Key {
                key,
                state: key_state,
                ..
            } => {
                let pressed = key_state
                    == WEnum::Value(wayland_client::protocol::wl_keyboard::KeyState::Pressed);
                let grabbed = Grabbed::Key(key, pressed);
                state.log.grabbed.lock().unwrap().push(grabbed);
                state.log.keys.lock().unwrap().push((key, pressed));
            }
            zwp_input_method_keyboard_grab_v2::Event::Modifiers { group, .. } => {
                let grabbed = Grabbed::Group(group);
                state.log.grabbed.lock().unwrap().push(grabbed);
            }
            _ => {}
        }
    }
}

impl Dispatch<ZwlrForeignToplevelManagerV1, ()> for State {
    fn event(
        _: &mut Self,
        _: &ZwlrForeignToplevelManagerV1,
        _: zwlr_foreign_toplevel_manager_v1::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }

    event_created_child!(State, ZwlrForeignToplevelManagerV1, [zwlr_foreign_toplevel_manager_v1::EVT_TOPLEVEL_OPCODE => (ZwlrForeignToplevelHandleV1, ())]);
}

impl Dispatch<ZwlrForeignToplevelHandleV1, ()> for State {
    fn event(
        state: &mut Self,
        _: &ZwlrForeignToplevelHandleV1,
        event: zwlr_foreign_toplevel_handle_v1::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let zwlr_foreign_toplevel_handle_v1::Event::State { .. } = event {
            state.log.places.lock().unwrap().push(Told::Window);
        }
    }
}

impl Dispatch<ZwpInputPopupSurfaceV2, ()> for State {
    fn event(
        state: &mut Self,
        _: &ZwpInputPopupSurfaceV2,
        event: zwp_input_popup_surface_v2::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let zwp_input_popup_surface_v2::Event::TextInputRectangle {
            x,
            y,
            width,
            height,
        } = event
        {
            *state.log.rectangle.lock().unwrap() = Some((x, y, width, height));
        }
    }
}

smithay_client_toolkit::delegate_dispatch2!(State);
