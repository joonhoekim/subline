use std::{
    fs::File,
    os::{fd::AsFd, fd::AsRawFd, unix::net::UnixStream},
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicU32, Ordering},
    },
    thread::JoinHandle,
};

use smithay::reexports::gbm::{self, BufferObject, BufferObjectFlags, Format};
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
};
use wayland_client::{
    Connection, Dispatch, QueueHandle,
    globals::registry_queue_init,
    protocol::{wl_buffer::WlBuffer, wl_output, wl_surface},
};
use wayland_protocols::wp::linux_dmabuf::zv1::client::{
    zwp_linux_buffer_params_v1::{self, ZwpLinuxBufferParamsV1},
    zwp_linux_dmabuf_v1::{self, ZwpLinuxDmabufV1},
};

/// The first render node there is, as `subline --gpu` picks it.
pub fn render_node() -> Option<PathBuf> {
    let mut nodes: Vec<PathBuf> = std::fs::read_dir("/dev/dri")
        .ok()?
        .filter_map(|e| Some(e.ok()?.path()))
        .filter(|p| {
            p.file_name()
                .and_then(|n| n.to_str())
                .is_some_and(|n| n.starts_with("renderD"))
        })
        .collect();
    nodes.sort();
    let node = nodes.into_iter().next()?;
    File::options()
        .read(true)
        .write(true)
        .open(&node)
        .ok()
        .map(|_| node)
}

/// An xdg toplevel whose buffers are dmabufs from the GPU's allocator, as a GPU app hands them
/// over. Filled by the CPU through a linear mapping: what is tested is the compositor's import.
/// `animate` redraws at every frame callback in the next shade, as a video does.
pub struct DmabufWindow {
    /// Buffers committed.
    pub commits: Arc<AtomicU32>,
    /// The compositor refused a buffer.
    pub failed: Arc<AtomicBool>,
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl DmabufWindow {
    /// None where there is no render node to allocate on.
    pub fn open(wayland_socket: &Path, app_id: &str, color: u32, animate: bool) -> Option<Self> {
        let node = render_node()?;
        let stream = UnixStream::connect(wayland_socket).expect("connect to subline");
        let (commits, failed, stop) = (
            Arc::new(AtomicU32::new(0)),
            Arc::new(AtomicBool::new(false)),
            Arc::new(AtomicBool::new(false)),
        );
        let (commits2, failed2, stop2, app_id) = (
            commits.clone(),
            failed.clone(),
            stop.clone(),
            app_id.to_owned(),
        );
        let thread = std::thread::spawn(move || {
            run(
                stream, &node, &app_id, color, animate, commits2, failed2, stop2,
            )
        });
        Some(Self {
            commits,
            failed,
            stop,
            thread: Some(thread),
        })
    }
}

impl Drop for DmabufWindow {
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
    gbm: gbm::Device<File>,
    dmabuf: ZwpLinuxDmabufV1,
    window: Window,
    color: u32,
    animate: bool,
    shade: u32,
    size: (u32, u32),
    buffers: Vec<(BufferObject<()>, WlBuffer)>,
    next: usize,
    commits: Arc<AtomicU32>,
    failed: Arc<AtomicBool>,
}

#[allow(clippy::too_many_arguments)]
fn run(
    stream: UnixStream,
    node: &Path,
    app_id: &str,
    color: u32,
    animate: bool,
    commits: Arc<AtomicU32>,
    failed: Arc<AtomicBool>,
    stop: Arc<AtomicBool>,
) {
    let gbm = gbm::Device::new(File::options().read(true).write(true).open(node).unwrap()).unwrap();
    let conn = Connection::from_socket(stream).unwrap();
    let (globals, mut queue) = registry_queue_init::<State>(&conn).unwrap();
    let qh = queue.handle();
    let compositor = CompositorState::bind(&globals, &qh).unwrap();
    let xdg = XdgShell::bind(&globals, &qh).unwrap();
    let dmabuf: ZwpLinuxDmabufV1 = globals.bind(&qh, 3..=3, ()).expect("zwp_linux_dmabuf_v1");
    let window = xdg.create_window(compositor.create_surface(&qh), WindowDecorations::None, &qh);
    window.set_app_id(app_id);
    window.commit();
    let mut state = State {
        registry: RegistryState::new(&globals),
        output: OutputState::new(&globals, &qh),
        gbm,
        dmabuf,
        window,
        color,
        animate,
        shade: 0,
        size: (0, 0),
        buffers: Vec::new(),
        next: 0,
        commits,
        failed,
    };
    while !stop.load(Ordering::Relaxed) {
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

impl State {
    /// Two buffers at the configured size, so one can be drawn while the other is shown.
    fn allocate(&mut self, qh: &QueueHandle<Self>) {
        for (_, buffer) in self.buffers.drain(..) {
            buffer.destroy();
        }
        let (w, h) = self.size;
        for _ in 0..2 {
            let bo = self
                .gbm
                .create_buffer_object::<()>(
                    w,
                    h,
                    Format::Argb8888,
                    BufferObjectFlags::LINEAR | BufferObjectFlags::RENDERING,
                )
                .unwrap();
            let params = self.dmabuf.create_params(qh, ());
            let modifier: u64 = bo.modifier().into();
            params.add(
                bo.fd().unwrap().as_fd(),
                0,
                bo.offset(0),
                bo.stride(),
                (modifier >> 32) as u32,
                modifier as u32,
            );
            let buffer = params.create_immed(
                w as i32,
                h as i32,
                Format::Argb8888 as u32,
                zwp_linux_buffer_params_v1::Flags::empty(),
                qh,
                (),
            );
            params.destroy();
            self.buffers.push((bo, buffer));
        }
    }

    fn draw(&mut self, qh: &QueueHandle<Self>) {
        let (w, h) = self.size;
        let i = self.next;
        self.next = (self.next + 1) % self.buffers.len();
        let shade = (self.shade % 64) * 2;
        let color = self.color.wrapping_add(shade | shade << 8);
        let (bo, buffer) = &mut self.buffers[i];
        let row: Vec<u8> = (0..w).flat_map(|_| color.to_le_bytes()).collect();
        let filled = bo.map_mut(0, 0, w, h, |map| {
            let stride = map.stride() as usize;
            for line in map.buffer_mut().chunks_mut(stride) {
                line[..row.len()].copy_from_slice(&row);
            }
        });
        if filled.is_err() {
            self.failed.store(true, Ordering::Relaxed);
            return;
        }
        let surface = self.window.wl_surface();
        surface.attach(Some(buffer), 0, 0);
        surface.damage_buffer(0, 0, w as i32, h as i32);
        if self.animate {
            surface.frame(
                qh,
                smithay_client_toolkit::compositor::FrameCallbackData(surface.clone()),
            );
        }
        surface.commit();
        self.shade += 1;
        self.commits.fetch_add(1, Ordering::Relaxed);
    }
}

impl WindowHandler for State {
    fn request_close(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &Window) {}

    fn configure(
        &mut self,
        _: &Connection,
        qh: &QueueHandle<Self>,
        _: &Window,
        configure: WindowConfigure,
        _: u32,
    ) {
        let size = (
            configure.new_size.0.map_or(256, |v| v.get()),
            configure.new_size.1.map_or(256, |v| v.get()),
        );
        if size != self.size || self.buffers.is_empty() {
            self.size = size;
            self.allocate(qh);
        }
        self.draw(qh);
    }
}

impl CompositorHandler for State {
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
    fn frame(&mut self, _: &Connection, qh: &QueueHandle<Self>, _: &wl_surface::WlSurface, _: u32) {
        if self.animate {
            self.draw(qh);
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

impl OutputHandler for State {
    fn output_state(&mut self) -> &mut OutputState {
        &mut self.output
    }
    fn new_output(&mut self, _: &Connection, _: &QueueHandle<Self>, _: wl_output::WlOutput) {}
    fn update_output(&mut self, _: &Connection, _: &QueueHandle<Self>, _: wl_output::WlOutput) {}
    fn output_destroyed(&mut self, _: &Connection, _: &QueueHandle<Self>, _: wl_output::WlOutput) {}
}

impl ProvidesRegistryState for State {
    fn registry(&mut self) -> &mut RegistryState {
        &mut self.registry
    }
    registry_handlers![OutputState];
}

impl Dispatch<ZwpLinuxDmabufV1, ()> for State {
    fn event(
        _: &mut Self,
        _: &ZwpLinuxDmabufV1,
        _: zwp_linux_dmabuf_v1::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}

impl Dispatch<ZwpLinuxBufferParamsV1, ()> for State {
    fn event(
        state: &mut Self,
        _: &ZwpLinuxBufferParamsV1,
        event: zwp_linux_buffer_params_v1::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let zwp_linux_buffer_params_v1::Event::Failed = event {
            state.failed.store(true, Ordering::Relaxed);
        }
    }
}

impl Dispatch<WlBuffer, ()> for State {
    fn event(
        _: &mut Self,
        _: &WlBuffer,
        _: <WlBuffer as wayland_client::Proxy>::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}

delegate_registry!(State);
smithay_client_toolkit::delegate_dispatch2!(State);
