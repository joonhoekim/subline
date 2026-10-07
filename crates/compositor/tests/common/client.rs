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
    shell::{
        WaylandSurface,
        xdg::{
            XdgShell,
            window::{Window, WindowConfigure, WindowDecorations, WindowHandler},
        },
    },
    shm::{Shm, ShmHandler, slot::SlotPool},
};
use wayland_client::{
    Connection, QueueHandle,
    globals::registry_queue_init,
    protocol::{wl_output, wl_shm, wl_surface},
};

/// A solid-color xdg toplevel on its own thread; it redraws at every configured size.
pub struct TestWindow {
    pub drawn_width: Arc<AtomicU32>,
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl TestWindow {
    pub fn open(wayland_socket: &Path, app_id: &str, color: u32) -> Self {
        let stream = UnixStream::connect(wayland_socket).expect("connect to subline");
        let drawn_width = Arc::new(AtomicU32::new(0));
        let stop = Arc::new(AtomicBool::new(false));
        let (app_id, width, stop2) = (app_id.to_owned(), drawn_width.clone(), stop.clone());
        let thread = std::thread::spawn(move || run(stream, &app_id, color, width, stop2));
        Self { drawn_width, stop, thread: Some(thread) }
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
    shm: Shm,
    pool: SlotPool,
    window: Window,
    color: u32,
    drawn_width: Arc<AtomicU32>,
}

fn run(stream: UnixStream, app_id: &str, color: u32, drawn_width: Arc<AtomicU32>, stop: Arc<AtomicBool>) {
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
        pool: SlotPool::new(64 * 64 * 4, &shm).unwrap(),
        shm,
        window,
        color,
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
        let (buffer, canvas) = self
            .pool
            .create_buffer(width as i32, height as i32, width as i32 * 4, wl_shm::Format::Argb8888)
            .unwrap();
        for px in canvas.chunks_exact_mut(4) {
            px.copy_from_slice(&self.color.to_le_bytes());
        }
        let surface = self.window.wl_surface();
        buffer.attach_to(surface).unwrap();
        surface.damage_buffer(0, 0, width as i32, height as i32);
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
    registry_handlers![OutputState];
}

delegate_registry!(State);
smithay_client_toolkit::delegate_dispatch2!(State);
