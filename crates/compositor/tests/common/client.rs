use std::{
    os::{fd::AsRawFd, unix::net::UnixStream},
    path::Path,
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicU32, Ordering},
    },
    thread::JoinHandle,
};

use smithay_client_toolkit::{
    compositor::{CompositorHandler, CompositorState},
    delegate_registry,
    output::{OutputHandler, OutputState},
    registry::{ProvidesRegistryState, RegistryState},
    registry_handlers,
    seat::{Capability, SeatHandler, SeatState, touch::TouchHandler},
    shell::{
        WaylandSurface,
        xdg::{
            XdgShell, XdgSurface,
            window::{Window, WindowConfigure, WindowDecorations, WindowHandler},
        },
    },
    shm::{Shm, ShmHandler, slot::SlotPool},
};
use wayland_protocols::wp::presentation_time::client::{wp_presentation::WpPresentation, wp_presentation_feedback::{self, WpPresentationFeedback}};
use wayland_protocols::wp::pointer_gestures::zv1::client::{
    zwp_pointer_gesture_hold_v1::{self, ZwpPointerGestureHoldV1},
    zwp_pointer_gesture_pinch_v1::{self, ZwpPointerGesturePinchV1},
    zwp_pointer_gesture_swipe_v1::{self, ZwpPointerGestureSwipeV1},
    zwp_pointer_gestures_v1::{self, ZwpPointerGesturesV1},
};
use wayland_protocols::wp::text_input::zv3::client::{
    zwp_text_input_manager_v3::{self, ZwpTextInputManagerV3},
    zwp_text_input_v3::{self, ZwpTextInputV3},
};
use wayland_client::{
    Connection, QueueHandle,
    globals::registry_queue_init,
    protocol::{wl_callback, wl_keyboard, wl_output, wl_pointer, wl_seat, wl_shm, wl_surface, wl_touch},
};

/// What the compositor typed into this window: text-input-v3 text and wl_keyboard keys.
#[derive(Default)]
pub struct TextLog {
    pub committed: std::sync::Mutex<String>,
    pub preedit: std::sync::Mutex<String>,
    pub entered: AtomicBool,
    /// (evdev code, pressed)
    pub keys: std::sync::Mutex<Vec<(u32, bool)>>,
    /// The depressed modifiers last told.
    pub mods: AtomicU32,
}

#[derive(Default)]
pub struct TouchLog {
    pub downs: AtomicU32,
    pub motions: AtomicU32,
    pub ups: AtomicU32,
    pub cancels: AtomicU32,
}

/// What the pointer did on this window.
#[derive(Default)]
pub struct PointerLog {
    /// Buttons pressed.
    pub buttons: AtomicU32,
    /// Wheel events.
    pub scrolls: AtomicU32,
    /// How far they scrolled down, all told, in thousandths of a pixel.
    pub scrolled: std::sync::atomic::AtomicI64,
    /// Touchpad gestures begun (pointer-gestures): swipes, pinches, holds.
    pub swipes: AtomicU32,
    pub pinches: AtomicU32,
    pub holds: AtomicU32,
    /// The last pinch scale heard, in thousandths.
    pub pinch_scale: AtomicU32,
    /// Where the pointer was last heard on the window, surface-local.
    pub at: std::sync::Mutex<(f64, f64)>,
}

/// What the window asks of the compositor next.
pub enum Ask {
    /// Fullscreen, on the output of that name if one is given.
    Fullscreen(Option<String>),
    Unfullscreen,
    /// A round trip: the flag is set once the compositor answered it.
    Sync(Arc<AtomicBool>),
    /// A new title, as a page's changes.
    Title(String),
    /// A second window of no app_id and no parent, with this title: a browser's video window.
    Second(String),
    /// That second window (or the dialog) goes.
    CloseSecond,
    /// The text input's cursor rectangle: x, y, width, height, surface-local.
    Cursor(i32, i32, i32, i32),
    /// Configures are heard but not drawn until `Draw`, as a slow app's.
    Hold,
    /// The last configure held is drawn, and those after it as they come.
    Draw,
}

/// A window like a browser's picture in picture: a title from the start, the app's size limits,
/// and a press on it (a finger or the left button) asking to move the window.
#[derive(Clone, Default)]
pub struct Pip {
    pub title: Option<String>,
    pub min: Option<(i32, i32)>,
    pub max: Option<(i32, i32)>,
    pub moves: bool,
    /// Asks for the next frame each time it hears of one, as a video does.
    pub framed: bool,
    /// Columns three pixels wide, its colour and black by turns: what a filter softens first.
    pub striped: bool,
    /// Asks to be maximized before its first commit, as GTK does for a window it last saw so.
    pub maximized: bool,
}

/// A solid-color xdg toplevel on its own thread; it redraws at every configured size.
pub struct TestWindow {
    /// The last configure: width, height, fullscreen.
    pub configured: Arc<std::sync::Mutex<(u32, u32, bool)>>,
    ask: Arc<std::sync::Mutex<Option<Ask>>>,
    /// The width of the last buffer the compositor has taken in: set once it answered a sync sent
    /// after the commit, so a screenshot asked for afterwards shows it.
    pub drawn_width: Arc<AtomicU32>,
    /// The configure (width, height, fullscreen) of that buffer.
    pub drawn: Arc<std::sync::Mutex<(u32, u32, bool)>>,
    /// The compositor asked it to close; it does, like an app with nothing to save.
    pub closed: Arc<AtomicBool>,
    pub touch: Arc<TouchLog>,
    pub text: Arc<TextLog>,
    /// Frame callbacks heard, for a window that asks for one after each.
    pub frames: Arc<AtomicU32>,
    /// The last configure said it is suspended.
    pub suspended: Arc<AtomicBool>,
    /// Buffers the compositor said were shown (wp_presentation), for a window that asks.
    pub presented: Arc<AtomicU32>,
    pub pointer: Arc<PointerLog>,
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl TestWindow {
    pub fn open(wayland_socket: &Path, app_id: &str, color: u32) -> Self {
        Self::open_with_shadow(wayland_socket, app_id, color, 0)
    }

    /// Like weston-terminal: the buffer extends `shadow` px beyond the window geometry on every
    /// side and the default input region covers all of it.
    pub fn open_with_shadow(wayland_socket: &Path, app_id: &str, color: u32, shadow: i32) -> Self {
        Self::spawn(wayland_socket, app_id, color, shadow, false)
    }

    pub fn ask(&self, ask: Ask) {
        *self.ask.lock().unwrap() = Some(ask);
    }

    /// Asks, and waits until the window has taken the ask up (one waits at a time).
    pub fn ask_now(&self, ask: Ask) {
        self.ask(ask);
        super::wait_for("the ask taken", || self.ask.lock().unwrap().is_none().then_some(()));
    }

    pub fn configured(&self) -> (u32, u32, bool) {
        *self.configured.lock().unwrap()
    }

    pub fn drawn(&self) -> (u32, u32, bool) {
        *self.drawn.lock().unwrap()
    }

    /// Has heard every configure the compositor sent so far and drawn the last one, and the
    /// compositor has that buffer.
    pub fn caught_up(&self) {
        let done = Arc::new(AtomicBool::new(false));
        self.ask(Ask::Sync(done.clone()));
        super::wait_for("a round trip", || done.load(Ordering::Relaxed).then_some(()));
        super::wait_for("the last configure drawn", || (self.drawn() == self.configured()).then_some(()));
    }

    pub fn open_typing(wayland_socket: &Path, app_id: &str, color: u32) -> Self {
        Self::spawn(wayland_socket, app_id, color, 0, true)
    }

    /// A window and, once it is up, a 300x200 dialog of its own (set_parent).
    pub fn open_with_dialog(wayland_socket: &Path, app_id: &str, color: u32) -> Self {
        Self::spawn_full(wayland_socket, app_id, color, 0, false, Some((300, 200)), false, false)
    }

    /// The same with a dialog drawn at `size` until told one.
    pub fn open_with_dialog_of(wayland_socket: &Path, app_id: &str, color: u32, size: (u32, u32)) -> Self {
        Self::spawn_full(wayland_socket, app_id, color, 0, false, Some(size), false, false)
    }

    /// A window that, like a video player, asks for the next frame each time it hears of one and
    /// commits again with nothing new.
    pub fn open_framed(wayland_socket: &Path, app_id: &str, color: u32) -> Self {
        Self::spawn_full(wayland_socket, app_id, color, 0, false, None, true, false)
    }

    /// A window that asks to hear when each of its buffers is shown.
    pub fn open_with_feedback(wayland_socket: &Path, app_id: &str, color: u32) -> Self {
        Self::spawn_full(wayland_socket, app_id, color, 0, false, None, false, true)
    }

    /// A window set up as `pip` says, drawn at the size it chooses until told one.
    pub fn open_pip(wayland_socket: &Path, app_id: &str, color: u32, pip: Pip) -> Self {
        Self::spawn_with(wayland_socket, app_id, color, 0, false, None, false, false, pip)
    }

    fn spawn(wayland_socket: &Path, app_id: &str, color: u32, shadow: i32, typing: bool) -> Self {
        Self::spawn_full(wayland_socket, app_id, color, shadow, typing, None, false, false)
    }

    fn spawn_full(wayland_socket: &Path, app_id: &str, color: u32, shadow: i32, typing: bool, dialog: Option<(u32, u32)>, framed: bool, feedback: bool) -> Self {
        Self::spawn_with(wayland_socket, app_id, color, shadow, typing, dialog, framed, feedback, Pip::default())
    }

    #[allow(clippy::too_many_arguments)]
    fn spawn_with(wayland_socket: &Path, app_id: &str, color: u32, shadow: i32, typing: bool, dialog: Option<(u32, u32)>, framed: bool, feedback: bool, pip: Pip) -> Self {
        let stream = UnixStream::connect(wayland_socket).expect("connect to subline");
        let drawn_width = Arc::new(AtomicU32::new(0));
        let touch = Arc::new(TouchLog::default());
        let text = Arc::new(TextLog::default());
        let stop = Arc::new(AtomicBool::new(false));
        let closed = Arc::new(AtomicBool::new(false));
        let frames = Arc::new(AtomicU32::new(0));
        let suspended = Arc::new(AtomicBool::new(false));
        let presented = Arc::new(AtomicU32::new(0));
        let pointer = Arc::new(PointerLog::default());
        let configured = Arc::new(std::sync::Mutex::new((0, 0, false)));
        let drawn = Arc::new(std::sync::Mutex::new((0, 0, false)));
        let ask: Arc<std::sync::Mutex<Option<Ask>>> = Arc::default();
        let (app_id, width, log, text2, stop2, closed2, pointer2) =
            (app_id.to_owned(), drawn_width.clone(), touch.clone(), text.clone(), stop.clone(), closed.clone(), pointer.clone());
        let (configured2, ask2, drawn2) = (configured.clone(), ask.clone(), drawn.clone());
        let heard = (framed || pip.framed).then(|| frames.clone());
        let suspended2 = suspended.clone();
        let shown = feedback.then(|| presented.clone());
        let thread = std::thread::spawn(move || run(stream, &app_id, color, shadow, typing, dialog, heard, shown, width, log, text2, stop2, closed2, pointer2, configured2, ask2, drawn2, pip, suspended2));
        Self { configured, ask, drawn_width, drawn, closed, touch, text, frames, suspended, presented, pointer, stop, thread: Some(thread) }
    }
}

impl Drop for TestWindow {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

struct State {
    registry: RegistryState,
    output: OutputState,
    seat: SeatState,
    wl_touch: Option<wl_touch::WlTouch>,
    wl_keyboard: Option<wl_keyboard::WlKeyboard>,
    wl_pointer: Option<wl_pointer::WlPointer>,
    gestures: Option<ZwpPointerGesturesV1>,
    pointer: Arc<PointerLog>,
    touch: Arc<TouchLog>,
    text: Arc<TextLog>,
    text_input: Option<ZwpTextInputV3>,
    pending_text: (String, String),
    shm: Shm,
    pool: SlotPool,
    window: Window,
    dialog: Option<Window>,
    /// The size the dialog (or second window) draws at while the compositor gives none.
    dialog_size: (u32, u32),
    color: u32,
    shadow: i32,
    drawn_width: Arc<AtomicU32>,
    drawn: Arc<std::sync::Mutex<(u32, u32, bool)>>,
    closed: Arc<AtomicBool>,
    frames: Option<Arc<AtomicU32>>,
    framing: bool,
    suspended: Arc<AtomicBool>,
    presentation: Option<(WpPresentation, Arc<AtomicU32>)>,
    configured: Arc<std::sync::Mutex<(u32, u32, bool)>>,
    /// A press asks to move the window.
    moves: bool,
    striped: bool,
    /// The size to draw at while the compositor gives none.
    natural: (u32, u32),
    /// The app's minimum size: it draws no smaller, whatever it is told, as a toolkit does.
    min: (u32, u32),
    /// Configures are not drawn; the last one heard waits here.
    held: Option<Option<(u32, u32)>>,
}

#[allow(clippy::too_many_arguments)]
fn run(
    stream: UnixStream,
    app_id: &str,
    color: u32,
    shadow: i32,
    typing: bool,
    dialog: Option<(u32, u32)>,
    frames: Option<Arc<AtomicU32>>,
    presented: Option<Arc<AtomicU32>>,
    drawn_width: Arc<AtomicU32>,
    touch: Arc<TouchLog>,
    text: Arc<TextLog>,
    stop: Arc<AtomicBool>,
    closed: Arc<AtomicBool>,
    pointer: Arc<PointerLog>,
    configured: Arc<std::sync::Mutex<(u32, u32, bool)>>,
    ask: Arc<std::sync::Mutex<Option<Ask>>>,
    drawn: Arc<std::sync::Mutex<(u32, u32, bool)>>,
    pip: Pip,
    suspended: Arc<AtomicBool>,
) {
    let conn = Connection::from_socket(stream).unwrap();
    let (globals, mut queue) = registry_queue_init::<State>(&conn).unwrap();
    let qh = queue.handle();
    let compositor = CompositorState::bind(&globals, &qh).unwrap();
    let xdg = XdgShell::bind(&globals, &qh).unwrap();
    let shm = Shm::bind(&globals, &qh).unwrap();
    let window = xdg.create_window(compositor.create_surface(&qh), WindowDecorations::None, &qh);
    window.set_app_id(app_id);
    if let Some(title) = &pip.title {
        window.set_title(title.clone());
    }
    if let Some(min) = pip.min {
        window.set_min_size(Some((min.0 as u32, min.1 as u32)));
    }
    if let Some(max) = pip.max {
        window.set_max_size(Some((max.0 as u32, max.1 as u32)));
    }
    if pip.maximized {
        window.set_maximized();
    }
    window.commit();
    let dialog_size = dialog.unwrap_or((300, 200));
    let dialog = dialog.map(|_| {
        let d = xdg.create_window(compositor.create_surface(&qh), WindowDecorations::None, &qh);
        d.set_parent(Some(&window));
        d.set_app_id(app_id);
        d.commit();
        d
    });
    let mut state = State {
        registry: RegistryState::new(&globals),
        output: OutputState::new(&globals, &qh),
        seat: SeatState::new(&globals, &qh),
        wl_touch: None,
        wl_keyboard: None,
        wl_pointer: None,
        gestures: globals.bind(&qh, 1..=3, ()).ok(),
        pointer,
        touch,
        text,
        text_input: None,
        pending_text: Default::default(),
        pool: SlotPool::new(64 * 64 * 4, &shm).unwrap(),
        shm,
        window,
        dialog,
        dialog_size,
        color,
        shadow,
        drawn_width,
        drawn,
        closed,
        frames,
        framing: false,
        suspended,
        presentation: None,
        configured,
        moves: pip.moves,
        striped: pip.striped,
        natural: if pip.min.is_some() { (480, 270) } else { (256, 256) },
        min: pip.min.map_or((0, 0), |(w, h)| (w as u32, h as u32)),
        held: None,
    };
    if let Some(presented) = presented {
        state.presentation = Some((globals.bind(&qh, 1..=2, ()).expect("wp_presentation"), presented));
    }
    let manager: Option<ZwpTextInputManagerV3> = globals.bind(&qh, 1..=1, TextInputData).ok();
    if let (true, Some(manager), Some(seat)) = (typing, manager, state.seat.seats().next()) {
        state.text_input = Some(manager.get_text_input(&seat, &qh, TextInputData));
    }
    while !stop.load(Ordering::Relaxed) && !state.closed.load(Ordering::Relaxed) {
        match ask.lock().unwrap().take() {
            Some(Ask::Fullscreen(name)) => {
                let output = name.and_then(|n| state.output.outputs().find(|o| state.output.info(o).and_then(|i| i.name).as_deref() == Some(&n)));
                state.window.set_fullscreen(output.as_ref());
            }
            Some(Ask::Unfullscreen) => state.window.unset_fullscreen(),
            Some(Ask::Sync(done)) => Synced::then(&conn, &qh, move || done.store(true, Ordering::Relaxed)),
            Some(Ask::Title(title)) => state.window.set_title(title),
            Some(Ask::Cursor(x, y, w, h)) => {
                if let Some(input) = &state.text_input {
                    input.set_cursor_rectangle(x, y, w, h);
                    input.commit();
                }
            }
            Some(Ask::Second(title)) => {
                let second = xdg.create_window(compositor.create_surface(&qh), WindowDecorations::None, &qh);
                second.set_app_id("");
                second.set_title(title);
                second.commit();
                state.dialog = Some(second);
            }
            Some(Ask::CloseSecond) => state.dialog = None,
            Some(Ask::Hold) => state.held = Some(None),
            Some(Ask::Draw) => {
                if let Some(Some((w, h))) = state.held.take() {
                    state.draw(&conn, &qh, w, h);
                }
            }
            None => {}
        }
        queue.flush().unwrap();
        if let Some(guard) = queue.prepare_read() {
            let mut pfd = libc::pollfd { fd: guard.connection_fd().as_raw_fd(), events: libc::POLLIN, revents: 0 };
            // Safety: one valid pollfd for the duration of the call.
            if unsafe { libc::poll(&mut pfd, 1, 20) } > 0 {
                let _ = guard.read();
            }
        }
        if queue.dispatch_pending(&mut state).is_err() {
            break;
        }
    }
    // Asked to close, it takes its window down first, as an app does; stopped, it is gone at once.
    if state.closed.load(Ordering::Relaxed) {
        state.window.xdg_toplevel().destroy();
        let _ = conn.flush();
    }
    // The client's objects keep the connection alive among themselves; hang up like a client
    // that exits, so the compositor sees the window go.
    // Safety: shutting down a socket we own; it is not used afterwards.
    unsafe { libc::shutdown(conn.backend().poll_fd().as_raw_fd(), libc::SHUT_RDWR) };
}

impl State {
    /// Like a browser's picture in picture: whatever pressed it moves the window.
    fn move_from(&self, serial: u32) {
        if let (true, Some(seat)) = (self.moves, self.seat.seats().next()) {
            self.window.move_(&seat, serial);
        }
    }

    fn draw(&mut self, conn: &Connection, qh: &QueueHandle<Self>, width: u32, height: u32) {
        let m = self.shadow;
        let (bw, bh) = (width as i32 + 2 * m, height as i32 + 2 * m);
        let (buffer, canvas) = self.pool.create_buffer(bw, bh, bw * 4, wl_shm::Format::Argb8888).unwrap();
        for (i, px) in canvas.chunks_exact_mut(4).enumerate() {
            let black = self.striped && (i as i32 % bw) / 3 % 2 == 1;
            px.copy_from_slice(&if black { 0xff000000 } else { self.color }.to_le_bytes());
        }
        let surface = self.window.wl_surface();
        buffer.attach_to(surface).unwrap();
        surface.damage_buffer(0, 0, bw, bh);
        if m > 0 {
            self.window.set_window_geometry(m as u32, m as u32, width, height);
        }
        self.window.commit();
        let (configured, drawn, drawn_width) = (*self.configured.lock().unwrap(), self.drawn.clone(), self.drawn_width.clone());
        Synced::then(conn, qh, move || {
            *drawn.lock().unwrap() = configured;
            drawn_width.store(configured.0, Ordering::Relaxed);
        });
    }
}

impl WindowHandler for State {
    fn request_close(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &Window) {
        self.closed.store(true, Ordering::Relaxed);
    }

    fn configure(&mut self, conn: &Connection, qh: &QueueHandle<Self>, window: &Window, configure: WindowConfigure, _: u32) {
        if self.dialog.as_ref() == Some(window) {
            let (w, h) = (configure.new_size.0.map_or(self.dialog_size.0, |v| v.get()), configure.new_size.1.map_or(self.dialog_size.1, |v| v.get()));
            let (buffer, canvas) = self.pool.create_buffer(w as i32, h as i32, w as i32 * 4, wl_shm::Format::Argb8888).unwrap();
            canvas.fill(0xff);
            // A red edge two pixels wide, so where the dialog ends can be seen.
            for (i, px) in canvas.chunks_exact_mut(4).enumerate() {
                let (x, y) = (i as u32 % w, i as u32 / w);
                if x < 2 || y < 2 || x >= w - 2 || y >= h - 2 {
                    px.copy_from_slice(&[0, 0, 0xff, 0xff]);
                }
            }
            buffer.attach_to(window.wl_surface()).unwrap();
            window.wl_surface().damage_buffer(0, 0, w as i32, h as i32);
            window.commit();
            return;
        }
        let width = configure.new_size.0.map_or(self.natural.0, |v| v.get());
        let height = configure.new_size.1.map_or(self.natural.1, |v| v.get());
        *self.configured.lock().unwrap() = (width, height, configure.is_fullscreen());
        let (width, height) = (width.max(self.min.0), height.max(self.min.1));
        self.suspended.store(configure.state.contains(smithay_client_toolkit::reexports::csd_frame::WindowState::SUSPENDED), Ordering::Relaxed);
        if self.frames.is_some() && !std::mem::replace(&mut self.framing, true) {
            let surface = self.window.wl_surface();
            surface.frame(qh, smithay_client_toolkit::compositor::FrameCallbackData(surface.clone()));
        }
        if let Some(held) = &mut self.held {
            *held = Some((width, height));
            return;
        }
        if let Some((presentation, presented)) = &self.presentation {
            presentation.feedback(self.window.wl_surface(), qh, presented.clone());
        }
        self.draw(conn, qh, width, height);
    }
}

impl CompositorHandler for State {
    fn scale_factor_changed(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &wl_surface::WlSurface, _: i32) {}
    fn transform_changed(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &wl_surface::WlSurface,
        _: wl_output::Transform,
    ) {
    }
    fn frame(&mut self, _: &Connection, qh: &QueueHandle<Self>, surface: &wl_surface::WlSurface, _: u32) {
        if let Some(frames) = &self.frames {
            frames.fetch_add(1, Ordering::Relaxed);
            surface.frame(qh, smithay_client_toolkit::compositor::FrameCallbackData(surface.clone()));
            surface.commit();
        }
    }
    fn surface_enter(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &wl_surface::WlSurface, _: &wl_output::WlOutput) {}
    fn surface_leave(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &wl_surface::WlSurface, _: &wl_output::WlOutput) {}
}

impl OutputHandler for State {
    fn output_state(&mut self) -> &mut OutputState {
        &mut self.output
    }
    fn new_output(&mut self, _: &Connection, _: &QueueHandle<Self>, _: wl_output::WlOutput) {}
    fn update_output(&mut self, _: &Connection, _: &QueueHandle<Self>, _: wl_output::WlOutput) {}
    fn output_destroyed(&mut self, _: &Connection, _: &QueueHandle<Self>, _: wl_output::WlOutput) {}
}

impl ShmHandler for State {
    fn shm_state(&mut self) -> &mut Shm {
        &mut self.shm
    }
}

impl ProvidesRegistryState for State {
    fn registry(&mut self) -> &mut RegistryState {
        &mut self.registry
    }
    registry_handlers![OutputState, SeatState];
}

impl SeatHandler for State {
    fn seat_state(&mut self) -> &mut SeatState {
        &mut self.seat
    }
    fn new_seat(&mut self, _: &Connection, _: &QueueHandle<Self>, _: wl_seat::WlSeat) {}
    fn new_capability(&mut self, _: &Connection, qh: &QueueHandle<Self>, seat: wl_seat::WlSeat, capability: Capability) {
        if capability == Capability::Touch && self.wl_touch.is_none() {
            self.wl_touch = self.seat.get_touch(qh, &seat).ok();
        }
        if capability == Capability::Keyboard && self.wl_keyboard.is_none() {
            self.wl_keyboard = Some(seat.get_keyboard(qh, KeyboardData));
        }
        if capability == Capability::Pointer && self.wl_pointer.is_none() {
            let pointer = seat.get_pointer(qh, PointerData);
            if let Some(gestures) = &self.gestures {
                gestures.get_swipe_gesture(&pointer, qh, ());
                gestures.get_pinch_gesture(&pointer, qh, ());
                if wayland_client::Proxy::version(gestures) >= 3 {
                    gestures.get_hold_gesture(&pointer, qh, ());
                }
            }
            self.wl_pointer = Some(pointer);
        }
    }
    fn remove_capability(&mut self, _: &Connection, _: &QueueHandle<Self>, _: wl_seat::WlSeat, _: Capability) {}
    fn remove_seat(&mut self, _: &Connection, _: &QueueHandle<Self>, _: wl_seat::WlSeat) {}
}

impl TouchHandler for State {
    fn down(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &wl_touch::WlTouch,
        serial: u32,
        _: u32,
        _: wl_surface::WlSurface,
        _: i32,
        _: (f64, f64),
    ) {
        self.touch.downs.fetch_add(1, Ordering::Relaxed);
        self.move_from(serial);
    }
    fn up(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &wl_touch::WlTouch, _: u32, _: u32, _: i32) {
        self.touch.ups.fetch_add(1, Ordering::Relaxed);
    }
    fn motion(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &wl_touch::WlTouch, _: u32, _: i32, _: (f64, f64)) {
        self.touch.motions.fetch_add(1, Ordering::Relaxed);
    }
    fn shape(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &wl_touch::WlTouch, _: i32, _: f64, _: f64) {}
    fn orientation(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &wl_touch::WlTouch, _: i32, _: f64) {}
    fn cancel(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &wl_touch::WlTouch) {
        self.touch.cancels.fetch_add(1, Ordering::Relaxed);
    }
}

struct KeyboardData;

impl wayland_client::Dispatch<wl_keyboard::WlKeyboard, KeyboardData> for State {
    fn event(state: &mut Self, _: &wl_keyboard::WlKeyboard, event: wl_keyboard::Event, _: &KeyboardData, _: &Connection, _: &QueueHandle<Self>) {
        match event {
            wl_keyboard::Event::Key { key, state: key_state, .. } => {
                let pressed = key_state == wayland_client::WEnum::Value(wl_keyboard::KeyState::Pressed);
                state.text.keys.lock().unwrap().push((key, pressed));
            }
            wl_keyboard::Event::Modifiers { mods_depressed, .. } => state.text.mods.store(mods_depressed, Ordering::Relaxed),
            _ => {}
        }
    }
}

struct PointerData;

impl wayland_client::Dispatch<wl_pointer::WlPointer, PointerData> for State {
    fn event(state: &mut Self, _: &wl_pointer::WlPointer, event: wl_pointer::Event, _: &PointerData, _: &Connection, _: &QueueHandle<Self>) {
        match event {
            wl_pointer::Event::Button { state: wayland_client::WEnum::Value(wl_pointer::ButtonState::Pressed), serial, .. } => {
                state.pointer.buttons.fetch_add(1, Ordering::Relaxed);
                state.move_from(serial);
            }
            wl_pointer::Event::Enter { surface_x, surface_y, .. } | wl_pointer::Event::Motion { surface_x, surface_y, .. } => {
                *state.pointer.at.lock().unwrap() = (surface_x, surface_y);
            }
            wl_pointer::Event::Axis { axis, value, .. } => {
                state.pointer.scrolls.fetch_add(1, Ordering::Relaxed);
                if axis == wayland_client::WEnum::Value(wl_pointer::Axis::VerticalScroll) {
                    state.pointer.scrolled.fetch_add((value * 1000.0).round() as i64, Ordering::Relaxed);
                }
            }
            _ => {}
        }
    }
}

impl wayland_client::Dispatch<ZwpPointerGesturesV1, ()> for State {
    fn event(_: &mut Self, _: &ZwpPointerGesturesV1, _: zwp_pointer_gestures_v1::Event, _: &(), _: &Connection, _: &QueueHandle<Self>) {}
}

impl wayland_client::Dispatch<ZwpPointerGestureSwipeV1, ()> for State {
    fn event(state: &mut Self, _: &ZwpPointerGestureSwipeV1, event: zwp_pointer_gesture_swipe_v1::Event, _: &(), _: &Connection, _: &QueueHandle<Self>) {
        if let zwp_pointer_gesture_swipe_v1::Event::Begin { .. } = event {
            state.pointer.swipes.fetch_add(1, Ordering::Relaxed);
        }
    }
}

impl wayland_client::Dispatch<ZwpPointerGesturePinchV1, ()> for State {
    fn event(state: &mut Self, _: &ZwpPointerGesturePinchV1, event: zwp_pointer_gesture_pinch_v1::Event, _: &(), _: &Connection, _: &QueueHandle<Self>) {
        match event {
            zwp_pointer_gesture_pinch_v1::Event::Begin { .. } => {
                state.pointer.pinches.fetch_add(1, Ordering::Relaxed);
            }
            zwp_pointer_gesture_pinch_v1::Event::Update { scale, .. } => state.pointer.pinch_scale.store((scale * 1000.0).round() as u32, Ordering::Relaxed),
            _ => {}
        }
    }
}

impl wayland_client::Dispatch<ZwpPointerGestureHoldV1, ()> for State {
    fn event(state: &mut Self, _: &ZwpPointerGestureHoldV1, event: zwp_pointer_gesture_hold_v1::Event, _: &(), _: &Connection, _: &QueueHandle<Self>) {
        if let zwp_pointer_gesture_hold_v1::Event::Begin { .. } = event {
            state.pointer.holds.fetch_add(1, Ordering::Relaxed);
        }
    }
}

struct TextInputData;

impl wayland_client::Dispatch<ZwpTextInputManagerV3, TextInputData> for State {
    fn event(_: &mut Self, _: &ZwpTextInputManagerV3, _: zwp_text_input_manager_v3::Event, _: &TextInputData, _: &Connection, _: &QueueHandle<Self>) {}
}

impl wayland_client::Dispatch<ZwpTextInputV3, TextInputData> for State {
    fn event(
        state: &mut Self,
        ti: &ZwpTextInputV3,
        event: zwp_text_input_v3::Event,
        _: &TextInputData,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        match event {
            zwp_text_input_v3::Event::Enter { .. } => {
                ti.enable();
                ti.commit();
                state.text.entered.store(true, Ordering::Relaxed);
            }
            zwp_text_input_v3::Event::PreeditString { text, .. } => state.pending_text.1 = text.unwrap_or_default(),
            zwp_text_input_v3::Event::CommitString { text } => state.pending_text.0 += &text.unwrap_or_default(),
            zwp_text_input_v3::Event::Done { .. } => {
                let (commit, preedit) = std::mem::take(&mut state.pending_text);
                state.text.committed.lock().unwrap().push_str(&commit);
                *state.text.preedit.lock().unwrap() = preedit;
            }
            _ => {}
        }
    }
}

/// What a client tells the test once the compositor has taken in everything sent before: a
/// wl_display.sync answers after the requests ahead of it, so a screenshot asked for afterwards
/// sees the buffer committed.
pub struct Synced(Box<dyn Fn() + Send + Sync>);

impl Synced {
    pub fn then<D>(conn: &Connection, qh: &QueueHandle<D>, f: impl Fn() + Send + Sync + 'static)
    where
        D: wayland_client::Dispatch<wl_callback::WlCallback, Synced> + 'static,
    {
        conn.display().sync(qh, Synced(Box::new(f)));
    }

    pub fn done(&self, event: wl_callback::Event) {
        if let wl_callback::Event::Done { .. } = event {
            (self.0)();
        }
    }
}

impl wayland_client::Dispatch<wl_callback::WlCallback, Synced> for State {
    fn event(_: &mut Self, _: &wl_callback::WlCallback, event: wl_callback::Event, synced: &Synced, _: &Connection, _: &QueueHandle<Self>) {
        synced.done(event);
    }
}

impl wayland_client::Dispatch<WpPresentation, ()> for State {
    fn event(_: &mut Self, _: &WpPresentation, _: <WpPresentation as wayland_client::Proxy>::Event, _: &(), _: &Connection, _: &QueueHandle<Self>) {}
}

impl wayland_client::Dispatch<WpPresentationFeedback, Arc<AtomicU32>> for State {
    fn event(_: &mut Self, _: &WpPresentationFeedback, event: wp_presentation_feedback::Event, presented: &Arc<AtomicU32>, _: &Connection, _: &QueueHandle<Self>) {
        if let wp_presentation_feedback::Event::Presented { .. } = event {
            presented.fetch_add(1, Ordering::Relaxed);
        }
    }
}

delegate_registry!(State);
smithay_client_toolkit::delegate_dispatch2!(State);
