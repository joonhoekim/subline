//! Clients of the desktop shell protocols, each on its own thread: a layer surface (a bar, an
//! overlay, a launcher) and a session lock, both drawing one colour and logging the input they get.

use std::{
    os::{fd::AsRawFd, unix::net::UnixStream},
    path::Path,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicU32, Ordering},
    },
    thread::JoinHandle,
};

use smithay_client_toolkit::{
    compositor::{CompositorHandler, CompositorState},
    output::{OutputHandler, OutputState},
    registry::SimpleGlobal,
    registry::{ProvidesRegistryState, RegistryState},
    registry_handlers,
    seat::{Capability, SeatHandler, SeatState, touch::TouchHandler},
    session_lock::{
        SessionLock, SessionLockHandler, SessionLockState, SessionLockSurface,
        SessionLockSurfaceConfigure,
    },
    shell::{
        WaylandSurface,
        wlr_layer::{LayerShell, LayerShellHandler, LayerSurface, LayerSurfaceConfigure},
        xdg::{
            XdgPositioner,
            popup::{Popup, PopupConfigure, PopupHandler},
        },
    },
    shm::{Shm, ShmHandler, slot::SlotPool},
};
use wayland_client::{
    Connection, QueueHandle,
    globals::registry_queue_init,
    protocol::{
        wl_callback, wl_keyboard, wl_output, wl_pointer, wl_seat, wl_shm, wl_surface, wl_touch,
    },
};
use wayland_protocols::xdg::shell::client::{xdg_positioner, xdg_wm_base};

use super::client::Synced;

pub use smithay_client_toolkit::shell::wlr_layer::{Anchor, KeyboardInteractivity, Layer};

/// What a shell client heard.
#[derive(Default)]
pub struct InputLog {
    pub touches: AtomicU32,
    /// (evdev code, pressed)
    pub keys: Mutex<Vec<(u32, bool)>>,
    pub keyboard_entered: AtomicBool,
    pub buttons: AtomicU32,
}

#[derive(Clone, Copy)]
pub struct LayerSpec {
    pub layer: Layer,
    pub anchor: Anchor,
    /// 0 along an axis it stretches across.
    pub size: (u32, u32),
    pub exclusive: i32,
    pub keyboard: KeyboardInteractivity,
    pub color: u32,
    /// Once configured it opens a 100×50 popup (white) below its middle, as a bar's menu.
    pub popup: bool,
}

/// A layer surface drawn at whatever size it is configured to.
pub struct TestLayer {
    /// The size last configured and drawn, (0, 0) before.
    pub size: Arc<Mutex<(u32, u32)>>,
    pub input: Arc<InputLog>,
    pub frames: Arc<AtomicU32>,
    /// Its popup was configured and drawn.
    pub popup_drawn: Arc<AtomicBool>,
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl TestLayer {
    pub fn open(wayland_socket: &Path, spec: LayerSpec) -> Self {
        let stream = UnixStream::connect(wayland_socket).expect("connect to subline");
        let size = Arc::new(Mutex::new((0, 0)));
        let input = Arc::new(InputLog::default());
        let frames = Arc::new(AtomicU32::new(0));
        let stop = Arc::new(AtomicBool::new(false));
        let popup_drawn = Arc::new(AtomicBool::new(false));
        let (size2, input2, frames2, stop2, popup2) = (
            size.clone(),
            input.clone(),
            frames.clone(),
            stop.clone(),
            popup_drawn.clone(),
        );
        let thread = std::thread::spawn(move || {
            let conn = Connection::from_socket(stream).unwrap();
            let (globals, mut queue) = registry_queue_init::<Client>(&conn).unwrap();
            let qh = queue.handle();
            let compositor = CompositorState::bind(&globals, &qh).unwrap();
            let shell = LayerShell::bind(&globals, &qh).expect("zwlr_layer_shell_v1");
            let shm = Shm::bind(&globals, &qh).unwrap();
            let layer = shell.create_layer_surface(
                &qh,
                compositor.create_surface(&qh),
                spec.layer,
                Some("test"),
                None,
            );
            layer.set_anchor(spec.anchor);
            layer.set_size(spec.size.0, spec.size.1);
            layer.set_exclusive_zone(spec.exclusive);
            layer.set_keyboard_interactivity(spec.keyboard);
            layer.commit();
            let mut client = Client::new(&globals, &qh, shm, spec.color, input2);
            client.layer = Some(Shown {
                surface: layer,
                size: size2,
                frames: frames2,
            });
            if spec.popup {
                let wm_base: xdg_wm_base::XdgWmBase = globals
                    .bind(&qh, 1..=5, smithay_client_toolkit::globals::GlobalData)
                    .unwrap();
                let xdg = (
                    SimpleGlobal::from_bound(wm_base.clone()),
                    SimpleGlobal::from_bound(wm_base),
                );
                client.menu = Some(Menu {
                    xdg,
                    compositor,
                    popup: None,
                    drawn: popup2,
                });
            }
            run(&conn, &mut queue, &mut client, &stop2, |_| {});
        });
        Self {
            size,
            input,
            frames,
            popup_drawn,
            stop,
            thread: Some(thread),
        }
    }

    pub fn size(&self) -> (u32, u32) {
        *self.size.lock().unwrap()
    }
}

impl Drop for TestLayer {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

/// A screen locker: locks at once and covers every display it is told of with its colour.
pub struct TestLock {
    pub locked: Arc<AtomicBool>,
    /// The compositor refused or ended the lock.
    pub finished: Arc<AtomicBool>,
    /// Lock surfaces drawn.
    pub drawn: Arc<AtomicU32>,
    pub input: Arc<InputLog>,
    unlock: Arc<AtomicBool>,
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl TestLock {
    pub fn lock(wayland_socket: &Path, color: u32) -> Self {
        let stream = UnixStream::connect(wayland_socket).expect("connect to subline");
        let locked = Arc::new(AtomicBool::new(false));
        let finished = Arc::new(AtomicBool::new(false));
        let drawn = Arc::new(AtomicU32::new(0));
        let input = Arc::new(InputLog::default());
        let unlock = Arc::new(AtomicBool::new(false));
        let stop = Arc::new(AtomicBool::new(false));
        let (locked2, finished2, drawn2, input2, unlock2, stop2) = (
            locked.clone(),
            finished.clone(),
            drawn.clone(),
            input.clone(),
            unlock.clone(),
            stop.clone(),
        );
        let thread = std::thread::spawn(move || {
            let conn = Connection::from_socket(stream).unwrap();
            let (globals, mut queue) = registry_queue_init::<Client>(&conn).unwrap();
            let qh = queue.handle();
            let compositor = CompositorState::bind(&globals, &qh).unwrap();
            let shm = Shm::bind(&globals, &qh).unwrap();
            let manager = SessionLockState::new(&globals, &qh);
            let mut client = Client::new(&globals, &qh, shm, color, input2);
            // The outputs are known once the registry's first events are in.
            queue.roundtrip(&mut client).unwrap();
            let session = manager.lock(&qh).expect("ext_session_lock_manager_v1");
            client.lock = Some(LockState {
                compositor,
                session: session.clone(),
                surfaces: Vec::new(),
                locked: locked2,
                finished: finished2,
                drawn: drawn2,
            });
            run(&conn, &mut queue, &mut client, &stop2, |client| {
                if unlock2.swap(false, Ordering::Relaxed)
                    && let Some(lock) = &client.lock
                {
                    lock.session.unlock();
                    lock.locked.store(false, Ordering::Relaxed);
                }
            });
        });
        Self {
            locked,
            finished,
            drawn,
            input,
            unlock,
            stop,
            thread: Some(thread),
        }
    }

    pub fn unlock(&self) {
        self.unlock.store(true, Ordering::Relaxed);
    }

    /// Hangs up without unlocking, as a locker that crashed.
    pub fn crash(mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

impl Drop for TestLock {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

struct LockState {
    compositor: CompositorState,
    session: SessionLock,
    surfaces: Vec<SessionLockSurface>,
    locked: Arc<AtomicBool>,
    finished: Arc<AtomicBool>,
    drawn: Arc<AtomicU32>,
}

struct Client {
    registry: RegistryState,
    output: OutputState,
    seat: SeatState,
    shm: Shm,
    pool: SlotPool,
    color: u32,
    input: Arc<InputLog>,
    wl_touch: Option<wl_touch::WlTouch>,
    wl_keyboard: Option<wl_keyboard::WlKeyboard>,
    wl_pointer: Option<wl_pointer::WlPointer>,
    layer: Option<Shown>,
    menu: Option<Menu>,
    lock: Option<LockState>,
}

/// The layer surface, and where its thread tells the test its size and frames.
struct Shown {
    surface: LayerSurface,
    size: Arc<Mutex<(u32, u32)>>,
    frames: Arc<AtomicU32>,
}

struct Menu {
    /// xdg_wm_base as the positioner and the popup each ask for it.
    xdg: (
        SimpleGlobal<xdg_wm_base::XdgWmBase, 6>,
        SimpleGlobal<xdg_wm_base::XdgWmBase, 5>,
    ),
    compositor: CompositorState,
    popup: Option<Popup>,
    drawn: Arc<AtomicBool>,
}

impl Client {
    fn new(
        globals: &wayland_client::globals::GlobalList,
        qh: &QueueHandle<Self>,
        shm: Shm,
        color: u32,
        input: Arc<InputLog>,
    ) -> Self {
        Self {
            registry: RegistryState::new(globals),
            output: OutputState::new(globals, qh),
            seat: SeatState::new(globals, qh),
            pool: SlotPool::new(64 * 64 * 4, &shm).unwrap(),
            shm,
            color,
            input,
            wl_touch: None,
            wl_keyboard: None,
            wl_pointer: None,
            layer: None,
            menu: None,
            lock: None,
        }
    }

    fn fill(&mut self, surface: &wl_surface::WlSurface, w: u32, h: u32) {
        let (w, h) = (w.max(1) as i32, h.max(1) as i32);
        let (buffer, canvas) = self
            .pool
            .create_buffer(w, h, w * 4, wl_shm::Format::Argb8888)
            .unwrap();
        for px in canvas.as_chunks_mut::<4>().0.iter_mut() {
            px.copy_from_slice(&self.color.to_le_bytes());
        }
        buffer.attach_to(surface).unwrap();
        surface.damage_buffer(0, 0, w, h);
    }
}

fn run(
    conn: &Connection,
    queue: &mut wayland_client::EventQueue<Client>,
    client: &mut Client,
    stop: &AtomicBool,
    mut each: impl FnMut(&mut Client),
) {
    while !stop.load(Ordering::Relaxed) {
        each(client);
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
        if queue.dispatch_pending(client).is_err() {
            break;
        }
    }
    // Safety: shutting down a socket we own; it is not used afterwards.
    unsafe { libc::shutdown(conn.backend().poll_fd().as_raw_fd(), libc::SHUT_RDWR) };
}

impl LayerShellHandler for Client {
    fn closed(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &LayerSurface) {
        self.layer = None;
    }

    fn configure(
        &mut self,
        conn: &Connection,
        qh: &QueueHandle<Self>,
        layer: &LayerSurface,
        configure: LayerSurfaceConfigure,
        _: u32,
    ) {
        let (w, h) = (
            if configure.new_size.0 == 0 {
                64
            } else {
                configure.new_size.0
            },
            if configure.new_size.1 == 0 {
                64
            } else {
                configure.new_size.1
            },
        );
        let surface = layer.wl_surface().clone();
        surface.frame(
            qh,
            smithay_client_toolkit::compositor::FrameCallbackData(surface.clone()),
        );
        self.fill(&surface, w, h);
        layer.commit();
        if let Some(shown) = &self.layer {
            let size = shown.size.clone();
            Synced::then(conn, qh, move || *size.lock().unwrap() = (w, h));
        }
        if let Some(menu) = &mut self.menu
            && menu.popup.is_none()
        {
            let positioner = XdgPositioner::new(&menu.xdg.0).unwrap();
            positioner.set_size(100, 50);
            positioner.set_anchor_rect(0, 0, w as i32, h as i32);
            positioner.set_anchor(xdg_positioner::Anchor::Bottom);
            positioner.set_gravity(xdg_positioner::Gravity::Bottom);
            let popup = Popup::from_surface(
                None,
                &positioner,
                qh,
                menu.compositor.create_surface(qh),
                &menu.xdg.1,
            )
            .unwrap();
            layer.get_popup(popup.xdg_popup());
            popup.wl_surface().commit();
            menu.popup = Some(popup);
        }
    }
}

impl PopupHandler for Client {
    fn configure(
        &mut self,
        conn: &Connection,
        qh: &QueueHandle<Self>,
        popup: &Popup,
        config: PopupConfigure,
    ) {
        let (w, h) = (config.width.max(1) as u32, config.height.max(1) as u32);
        let surface = popup.wl_surface().clone();
        let color = std::mem::replace(&mut self.color, 0xffffffff);
        self.fill(&surface, w, h);
        self.color = color;
        surface.commit();
        if let Some(menu) = &self.menu {
            let drawn = menu.drawn.clone();
            Synced::then(conn, qh, move || drawn.store(true, Ordering::Relaxed));
        }
    }

    fn done(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &Popup) {}
}

impl SessionLockHandler for Client {
    fn locked(&mut self, _: &Connection, qh: &QueueHandle<Self>, session: SessionLock) {
        let Some(lock) = &mut self.lock else { return };
        lock.locked.store(true, Ordering::Relaxed);
        for output in self.output.outputs() {
            let surface = lock.compositor.create_surface(qh);
            lock.surfaces
                .push(session.create_lock_surface(surface, &output, qh));
        }
    }

    fn finished(&mut self, _: &Connection, _: &QueueHandle<Self>, _: SessionLock) {
        if let Some(lock) = &self.lock {
            lock.finished.store(true, Ordering::Relaxed);
        }
    }

    fn configure(
        &mut self,
        conn: &Connection,
        qh: &QueueHandle<Self>,
        surface: SessionLockSurface,
        configure: SessionLockSurfaceConfigure,
        _: u32,
    ) {
        let (w, h) = configure.new_size;
        let wl = surface.wl_surface().clone();
        self.fill(&wl, w, h);
        wl.commit();
        if let Some(lock) = &self.lock {
            let drawn = lock.drawn.clone();
            Synced::then(conn, qh, move || {
                drawn.fetch_add(1, Ordering::Relaxed);
            });
        }
    }
}

impl wayland_client::Dispatch<wl_callback::WlCallback, Synced> for Client {
    fn event(
        _: &mut Self,
        _: &wl_callback::WlCallback,
        event: wl_callback::Event,
        synced: &Synced,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        synced.done(event);
    }
}

impl CompositorHandler for Client {
    fn scale_factor_changed(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &wl_surface::WlSurface,
        _: i32,
    ) {
    }
    fn transform_changed(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &wl_surface::WlSurface,
        _: wl_output::Transform,
    ) {
    }
    fn frame(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &wl_surface::WlSurface, _: u32) {
        if let Some(shown) = &self.layer {
            shown.frames.fetch_add(1, Ordering::Relaxed);
        }
    }
    fn surface_enter(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &wl_surface::WlSurface,
        _: &wl_output::WlOutput,
    ) {
    }
    fn surface_leave(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &wl_surface::WlSurface,
        _: &wl_output::WlOutput,
    ) {
    }
}

impl OutputHandler for Client {
    fn output_state(&mut self) -> &mut OutputState {
        &mut self.output
    }
    fn new_output(&mut self, _: &Connection, _: &QueueHandle<Self>, _: wl_output::WlOutput) {}
    fn update_output(&mut self, _: &Connection, _: &QueueHandle<Self>, _: wl_output::WlOutput) {}
    fn output_destroyed(&mut self, _: &Connection, _: &QueueHandle<Self>, _: wl_output::WlOutput) {}
}

impl ShmHandler for Client {
    fn shm_state(&mut self) -> &mut Shm {
        &mut self.shm
    }
}

impl ProvidesRegistryState for Client {
    fn registry(&mut self) -> &mut RegistryState {
        &mut self.registry
    }
    registry_handlers![OutputState, SeatState];
}

impl SeatHandler for Client {
    fn seat_state(&mut self) -> &mut SeatState {
        &mut self.seat
    }
    fn new_seat(&mut self, _: &Connection, _: &QueueHandle<Self>, _: wl_seat::WlSeat) {}
    fn new_capability(
        &mut self,
        _: &Connection,
        qh: &QueueHandle<Self>,
        seat: wl_seat::WlSeat,
        capability: Capability,
    ) {
        if capability == Capability::Touch && self.wl_touch.is_none() {
            self.wl_touch = self.seat.get_touch(qh, &seat).ok();
        }
        if capability == Capability::Keyboard && self.wl_keyboard.is_none() {
            self.wl_keyboard = Some(seat.get_keyboard(qh, ShellKeyboard));
        }
        if capability == Capability::Pointer && self.wl_pointer.is_none() {
            self.wl_pointer = Some(seat.get_pointer(qh, ShellPointer));
        }
    }
    fn remove_capability(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: wl_seat::WlSeat,
        _: Capability,
    ) {
    }
    fn remove_seat(&mut self, _: &Connection, _: &QueueHandle<Self>, _: wl_seat::WlSeat) {}
}

impl TouchHandler for Client {
    fn down(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &wl_touch::WlTouch,
        _: u32,
        _: u32,
        _: wl_surface::WlSurface,
        _: i32,
        _: (f64, f64),
    ) {
        self.input.touches.fetch_add(1, Ordering::Relaxed);
    }
    fn up(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &wl_touch::WlTouch,
        _: u32,
        _: u32,
        _: i32,
    ) {
    }
    fn motion(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &wl_touch::WlTouch,
        _: u32,
        _: i32,
        _: (f64, f64),
    ) {
    }
    fn shape(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &wl_touch::WlTouch,
        _: i32,
        _: f64,
        _: f64,
    ) {
    }
    fn orientation(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &wl_touch::WlTouch,
        _: i32,
        _: f64,
    ) {
    }
    fn cancel(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &wl_touch::WlTouch) {}
}

struct ShellKeyboard;

impl wayland_client::Dispatch<wl_keyboard::WlKeyboard, ShellKeyboard> for Client {
    fn event(
        state: &mut Self,
        _: &wl_keyboard::WlKeyboard,
        event: wl_keyboard::Event,
        _: &ShellKeyboard,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        match event {
            wl_keyboard::Event::Key {
                key,
                state: key_state,
                ..
            } => {
                let pressed =
                    key_state == wayland_client::WEnum::Value(wl_keyboard::KeyState::Pressed);
                state.input.keys.lock().unwrap().push((key, pressed));
            }
            wl_keyboard::Event::Enter { .. } => {
                state.input.keyboard_entered.store(true, Ordering::Relaxed)
            }
            wl_keyboard::Event::Leave { .. } => {
                state.input.keyboard_entered.store(false, Ordering::Relaxed)
            }
            _ => {}
        }
    }
}

struct ShellPointer;

impl wayland_client::Dispatch<wl_pointer::WlPointer, ShellPointer> for Client {
    fn event(
        state: &mut Self,
        _: &wl_pointer::WlPointer,
        event: wl_pointer::Event,
        _: &ShellPointer,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let wl_pointer::Event::Button {
            state: wayland_client::WEnum::Value(wl_pointer::ButtonState::Pressed),
            ..
        } = event
        {
            state.input.buttons.fetch_add(1, Ordering::Relaxed);
        }
    }
}

smithay_client_toolkit::delegate_registry!(Client);
smithay_client_toolkit::delegate_dispatch2!(Client);
