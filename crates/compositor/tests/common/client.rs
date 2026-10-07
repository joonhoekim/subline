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
use wayland_client::{
    Connection, QueueHandle,
    globals::registry_queue_init,
    protocol::{wl_output, wl_seat, wl_shm, wl_surface, wl_touch},
};

#[derive(Default)]
pub struct TouchLog {
    pub downs: AtomicU32,
    pub motions: AtomicU32,
    pub ups: AtomicU32,
    pub cancels: AtomicU32,
}

/// A solid-color xdg toplevel on its own thread; it redraws at every configured size.
pub struct TestWindow {
    pub drawn_width: Arc<AtomicU32>,
    pub touch: Arc<TouchLog>,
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
        let stream = UnixStream::connect(wayland_socket).expect("connect to subline");
        let drawn_width = Arc::new(AtomicU32::new(0));
        let touch = Arc::new(TouchLog::default());
        let stop = Arc::new(AtomicBool::new(false));
        let (app_id, width, log, stop2) = (app_id.to_owned(), drawn_width.clone(), touch.clone(), stop.clone());
        let thread = std::thread::spawn(move || run(stream, &app_id, color, shadow, width, log, stop2));
        Self { drawn_width, touch, stop, thread: Some(thread) }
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
    touch: Arc<TouchLog>,
    shm: Shm,
    pool: SlotPool,
    window: Window,
    color: u32,
    shadow: i32,
    drawn_width: Arc<AtomicU32>,
}

fn run(
    stream: UnixStream,
    app_id: &str,
    color: u32,
    shadow: i32,
    drawn_width: Arc<AtomicU32>,
    touch: Arc<TouchLog>,
    stop: Arc<AtomicBool>,
) {
    let conn = Connection::from_socket(stream).unwrap();
    let (globals, mut queue) = registry_queue_init::<State>(&conn).unwrap();
    let qh = queue.handle();
    let compositor = CompositorState::bind(&globals, &qh).unwrap();
    let xdg = XdgShell::bind(&globals, &qh).unwrap();
    let shm = Shm::bind(&globals, &qh).unwrap();
    let window = xdg.create_window(compositor.create_surface(&qh), WindowDecorations::None, &qh);
    window.set_app_id(app_id);
    window.commit();
    let mut state = State {
        registry: RegistryState::new(&globals),
        output: OutputState::new(&globals, &qh),
        seat: SeatState::new(&globals, &qh),
        wl_touch: None,
        touch,
        pool: SlotPool::new(64 * 64 * 4, &shm).unwrap(),
        shm,
        window,
        color,
        shadow,
        drawn_width,
    };
    while !stop.load(Ordering::Relaxed) {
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
}

impl State {
    fn draw(&mut self, width: u32, height: u32) {
        let m = self.shadow;
        let (bw, bh) = (width as i32 + 2 * m, height as i32 + 2 * m);
        let (buffer, canvas) = self.pool.create_buffer(bw, bh, bw * 4, wl_shm::Format::Argb8888).unwrap();
        for px in canvas.chunks_exact_mut(4) {
            px.copy_from_slice(&self.color.to_le_bytes());
        }
        let surface = self.window.wl_surface();
        buffer.attach_to(surface).unwrap();
        surface.damage_buffer(0, 0, bw, bh);
        if m > 0 {
            self.window.set_window_geometry(m as u32, m as u32, width, height);
        }
        self.window.commit();
        self.drawn_width.store(width, Ordering::Relaxed);
    }
}

impl WindowHandler for State {
    fn request_close(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &Window) {}

    fn configure(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &Window, configure: WindowConfigure, _: u32) {
        let width = configure.new_size.0.map_or(256, |v| v.get());
        let height = configure.new_size.1.map_or(256, |v| v.get());
        self.draw(width, height);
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
    fn frame(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &wl_surface::WlSurface, _: u32) {}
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
        _: u32,
        _: u32,
        _: wl_surface::WlSurface,
        _: i32,
        _: (f64, f64),
    ) {
        self.touch.downs.fetch_add(1, Ordering::Relaxed);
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

delegate_registry!(State);
smithay_client_toolkit::delegate_dispatch2!(State);
