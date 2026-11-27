//! Minimal screen capture clients, as grim is: wlr-screencopy and ext-image-copy-capture into
//! shm buffers backed by a file the test reads back, or, once `use_dmabuf`, into linear dmabufs
//! from the render node when they are offered, as wf-recorder and the portal take them.

use std::{
    fs::File,
    os::{fd::AsFd, fd::AsRawFd, unix::fs::FileExt, unix::net::UnixStream},
    path::Path,
    time::{Duration, Instant},
};

use smithay::reexports::gbm::{self, BufferObject, BufferObjectFlags};
use wayland_client::{
    Connection, Dispatch, EventQueue, QueueHandle, WEnum, event_created_child,
    globals::{GlobalList, GlobalListContents, registry_queue_init},
    protocol::{wl_buffer, wl_output, wl_registry, wl_shm, wl_shm_pool},
};
use wayland_protocols::ext::{
    foreign_toplevel_list::v1::client::{
        ext_foreign_toplevel_handle_v1::{self, ExtForeignToplevelHandleV1},
        ext_foreign_toplevel_list_v1::{self, ExtForeignToplevelListV1},
    },
    image_capture_source::v1::client::{
        ext_foreign_toplevel_image_capture_source_manager_v1::ExtForeignToplevelImageCaptureSourceManagerV1,
        ext_image_capture_source_v1::ExtImageCaptureSourceV1,
        ext_output_image_capture_source_manager_v1::ExtOutputImageCaptureSourceManagerV1,
    },
    image_copy_capture::v1::client::{
        ext_image_copy_capture_frame_v1::{self, ExtImageCopyCaptureFrameV1},
        ext_image_copy_capture_manager_v1::{ExtImageCopyCaptureManagerV1, Options},
        ext_image_copy_capture_session_v1::{self, ExtImageCopyCaptureSessionV1},
    },
};
use wayland_protocols::wp::linux_dmabuf::zv1::client::{
    zwp_linux_buffer_params_v1::{self, ZwpLinuxBufferParamsV1},
    zwp_linux_dmabuf_v1::ZwpLinuxDmabufV1,
};
use wayland_protocols_wlr::screencopy::v1::client::{
    zwlr_screencopy_frame_v1::{self, ZwlrScreencopyFrameV1},
    zwlr_screencopy_manager_v1::ZwlrScreencopyManagerV1,
};

/// A copied image: `width` × `height` pixels, each B G R X as wl_shm's xrgb8888 lays them.
pub struct Copy {
    pub width: usize,
    pub height: usize,
    pub stride: usize,
    pub bgrx: Vec<u8>,
    /// Damage reported, (x, y, w, h).
    pub damage: Vec<(u32, u32, u32, u32)>,
    /// Copied into a dmabuf rather than shm.
    pub dmabuf: bool,
}

impl Copy {
    pub fn pixel(&self, (x, y): (usize, usize)) -> [u8; 3] {
        let at = y * self.stride + x * 4;
        [self.bgrx[at + 2], self.bgrx[at + 1], self.bgrx[at]]
    }
}

#[derive(Default)]
struct State {
    outputs: Vec<(wl_output::WlOutput, String)>,
    /// The buffer offered: format, width, height, stride.
    buffer: Option<(wl_shm::Format, u32, u32, u32)>,
    buffer_done: bool,
    /// ext sessions' constraints.
    size: Option<(u32, u32)>,
    formats: Vec<wl_shm::Format>,
    constraints_done: bool,
    /// wlr's dmabuf offer: fourcc, width, height.
    dma_offer: Option<(u32, u32, u32)>,
    /// ext sessions' dmabuf device was named, and the formats with their modifiers.
    dma_device: bool,
    dma_formats: Vec<(u32, Vec<u64>)>,
    damage: Vec<(u32, u32, u32, u32)>,
    ready: bool,
    failed: bool,
    /// Toplevels listed, with their app ids.
    toplevels: Vec<(ExtForeignToplevelHandleV1, String)>,
}

pub struct Capturer {
    conn: Connection,
    queue: EventQueue<State>,
    state: State,
    shm: wl_shm::WlShm,
    wlr: Option<ZwlrScreencopyManagerV1>,
    ext: Option<(
        ExtImageCopyCaptureManagerV1,
        ExtOutputImageCaptureSourceManagerV1,
    )>,
    globals: GlobalList,
    dma: Option<(gbm::Device<File>, ZwpLinuxDmabufV1)>,
    /// Copies ask for the cursor drawn in, as wf-recorder and the portal's embedded cursor do.
    pub cursor: bool,
}

/// Where a copy is made.
enum Target {
    Shm(File, u32),
    Dma(BufferObject<()>),
}

impl Capturer {
    pub fn connect(wayland: &Path) -> Self {
        let conn = Connection::from_socket(UnixStream::connect(wayland).unwrap()).unwrap();
        let (globals, queue) = registry_queue_init::<State>(&conn).unwrap();
        let qh = queue.handle();
        let shm = globals.bind(&qh, 1..=1, ()).unwrap();
        let wlr = globals.bind(&qh, 1..=3, ()).ok();
        let ext = globals
            .bind::<ExtImageCopyCaptureManagerV1, _, _>(&qh, 1..=1, ())
            .ok()
            .zip(globals.bind(&qh, 1..=1, ()).ok());
        let mut capturer = Self {
            conn,
            queue,
            state: State::default(),
            shm,
            wlr,
            ext,
            globals,
            dma: None,
            cursor: false,
        };
        capturer.bind_outputs();
        capturer
    }

    /// Binds the displays there are now, as names they go by.
    pub fn bind_outputs(&mut self) {
        self.queue.roundtrip(&mut self.state).unwrap();
        let qh = self.queue.handle();
        let globals = self
            .globals
            .contents()
            .clone_list()
            .into_iter()
            .filter(|g| g.interface == "wl_output");
        self.state.outputs = globals
            .map(|g| {
                (
                    self.globals
                        .registry()
                        .bind(g.name, g.version.min(4), &qh, ()),
                    String::new(),
                )
            })
            .collect();
        self.queue.roundtrip(&mut self.state).unwrap();
    }

    /// Copies go into dmabufs from the render node when the compositor offers them.
    pub fn use_dmabuf(&mut self) {
        let node = super::dmabuf::render_node().expect("a render node");
        let gbm =
            gbm::Device::new(File::options().read(true).write(true).open(node).unwrap()).unwrap();
        let dmabuf = self
            .globals
            .bind(&self.queue.handle(), 3..=3, ())
            .expect("zwp_linux_dmabuf_v1");
        self.dma = Some((gbm, dmabuf));
    }

    /// The last copy was refused, rather than not coming in time.
    pub fn failed(&self) -> bool {
        self.state.failed
    }

    pub fn has_wlr(&self) -> bool {
        self.wlr.is_some()
    }

    fn output(&self, name: &str) -> wl_output::WlOutput {
        self.state
            .outputs
            .iter()
            .find(|(_, n)| n == name)
            .unwrap_or_else(|| panic!("no output {name}"))
            .0
            .clone()
    }

    /// Dispatches until `done` or the time is up.
    fn until(&mut self, timeout: Duration, done: impl Fn(&State) -> bool) -> bool {
        let deadline = Instant::now() + timeout;
        while !done(&self.state) {
            let left = deadline.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return false;
            }
            self.queue.flush().unwrap();
            if let Some(guard) = self.queue.prepare_read() {
                let mut pfd = libc::pollfd {
                    fd: guard.connection_fd().as_raw_fd(),
                    events: libc::POLLIN,
                    revents: 0,
                };
                // Safety: one valid pollfd for the duration of the call.
                if unsafe { libc::poll(&mut pfd, 1, left.as_millis().min(50) as i32) } > 0 {
                    let _ = guard.read();
                }
            }
            self.queue.dispatch_pending(&mut self.state).unwrap();
        }
        true
    }

    fn shm_buffer(
        &self,
        format: wl_shm::Format,
        w: u32,
        h: u32,
        stride: u32,
    ) -> (Target, wl_buffer::WlBuffer) {
        static N: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
        let path = std::env::temp_dir().join(format!(
            "subline-capture-{}-{}",
            std::process::id(),
            N.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
        ));
        let file = File::options()
            .read(true)
            .write(true)
            .create(true)
            .truncate(true)
            .open(&path)
            .unwrap();
        let _ = std::fs::remove_file(&path);
        let len = stride * h;
        file.set_len(len as u64).unwrap();
        let qh = self.queue.handle();
        let pool = self.shm.create_pool(file.as_fd(), len as i32, &qh, ());
        let buffer = pool.create_buffer(0, w as i32, h as i32, stride as i32, format, &qh, ());
        pool.destroy();
        (Target::Shm(file, stride), buffer)
    }

    /// A linear dmabuf in `fourcc`, if `modifiers` (when given) has the one it came with.
    fn dma_buffer(
        &self,
        fourcc: u32,
        w: u32,
        h: u32,
        modifiers: Option<&[u64]>,
    ) -> Option<(Target, wl_buffer::WlBuffer)> {
        let (gbm, dmabuf) = self.dma.as_ref()?;
        let format = gbm::Format::try_from(fourcc).ok()?;
        let bo = gbm
            .create_buffer_object::<()>(
                w,
                h,
                format,
                BufferObjectFlags::LINEAR | BufferObjectFlags::RENDERING,
            )
            .ok()?;
        let modifier: u64 = bo.modifier().into();
        if modifiers.is_some_and(|m| !m.contains(&modifier)) {
            return None;
        }
        let qh = self.queue.handle();
        let params = dmabuf.create_params(&qh, ());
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
            fourcc,
            zwp_linux_buffer_params_v1::Flags::empty(),
            &qh,
            (),
        );
        params.destroy();
        Some((Target::Dma(bo), buffer))
    }

    fn read(&self, target: &Target, w: u32, h: u32) -> Copy {
        let damage = self.state.damage.clone();
        match target {
            Target::Shm(file, stride) => {
                let mut bgrx = vec![0; (stride * h) as usize];
                file.read_exact_at(&mut bgrx, 0).unwrap();
                Copy {
                    width: w as usize,
                    height: h as usize,
                    stride: *stride as usize,
                    bgrx,
                    damage,
                    dmabuf: false,
                }
            }
            Target::Dma(bo) => {
                let (bgrx, stride) = bo
                    .map(0, 0, w, h, |m| (m.buffer().to_vec(), m.stride()))
                    .unwrap();
                Copy {
                    width: w as usize,
                    height: h as usize,
                    stride: stride as usize,
                    bgrx,
                    damage,
                    dmabuf: true,
                }
            }
        }
    }

    /// The display named through wlr-screencopy, or `region` of it (logical x, y, w, h); with
    /// `damage`, once something changed since the last such copy. `None` if it failed or did not
    /// come in time.
    pub fn screencopy(
        &mut self,
        output: &str,
        region: Option<(i32, i32, i32, i32)>,
        damage: bool,
        timeout: Duration,
    ) -> Option<Copy> {
        let qh = self.queue.handle();
        let manager = self.wlr.clone().expect("zwlr_screencopy_manager_v1");
        let output = self.output(output);
        let cursor = self.cursor.into();
        let frame = match region {
            None => manager.capture_output(cursor, &output, &qh, ()),
            Some((x, y, w, h)) => {
                manager.capture_output_region(cursor, &output, x, y, w, h, &qh, ())
            }
        };
        self.state.buffer = None;
        self.state.dma_offer = None;
        self.state.buffer_done = false;
        self.state.ready = false;
        self.state.failed = false;
        self.state.damage.clear();
        assert!(
            self.until(Duration::from_secs(5), |s| s.buffer_done || s.failed),
            "no buffer offered"
        );
        if self.state.failed {
            return None;
        }
        let (format, w, h, stride) = self.state.buffer.unwrap();
        let dma = self
            .state
            .dma_offer
            .and_then(|(fourcc, w, h)| self.dma_buffer(fourcc, w, h, None));
        let (target, buffer) = dma.unwrap_or_else(|| self.shm_buffer(format, w, h, stride));
        if damage {
            frame.copy_with_damage(&buffer);
        } else {
            frame.copy(&buffer);
        }
        let done = self.until(timeout, |s| s.ready || s.failed);
        frame.destroy();
        buffer.destroy();
        let _ = self.conn.flush();
        (done && self.state.ready).then(|| self.read(&target, w, h))
    }

    /// The display named through ext-image-copy-capture, `frames` copies in one session; each
    /// after the first waits for damage.
    pub fn image_copy(
        &mut self,
        output: &str,
        frames: usize,
        timeout: Duration,
    ) -> Vec<Option<Copy>> {
        let qh = self.queue.handle();
        let (_, sources) = self.ext.clone().expect("ext_image_copy_capture_manager_v1");
        let output = self.output(output);
        let source = sources.create_source(&output, &qh, ());
        self.copy_source(source, frames, timeout)
    }

    /// The window with `app_id` through ext-image-copy-capture, found in ext-foreign-toplevel-list.
    pub fn window_copy(
        &mut self,
        app_id: &str,
        frames: usize,
        timeout: Duration,
    ) -> Vec<Option<Copy>> {
        self.state.toplevels.clear();
        let qh = self.queue.handle();
        let list: ExtForeignToplevelListV1 = self
            .globals
            .bind(&qh, 1..=1, ())
            .expect("ext_foreign_toplevel_list_v1");
        let sources: ExtForeignToplevelImageCaptureSourceManagerV1 = self
            .globals
            .bind(&qh, 1..=1, ())
            .expect("toplevel capture sources");
        assert!(
            self.until(Duration::from_secs(5), |s| s
                .toplevels
                .iter()
                .any(|(_, a)| a == app_id)),
            "{app_id} listed"
        );
        let handle = self
            .state
            .toplevels
            .iter()
            .find(|(_, a)| a == app_id)
            .unwrap()
            .0
            .clone();
        let source = sources.create_source(&handle, &qh, ());
        let copies = self.copy_source(source, frames, timeout);
        list.stop();
        copies
    }

    fn copy_source(
        &mut self,
        source: ExtImageCaptureSourceV1,
        frames: usize,
        timeout: Duration,
    ) -> Vec<Option<Copy>> {
        let qh = self.queue.handle();
        let (manager, _) = self.ext.clone().expect("ext_image_copy_capture_manager_v1");
        let options = if self.cursor {
            Options::PaintCursors
        } else {
            Options::empty()
        };
        let session = manager.create_session(&source, options, &qh, ());
        self.state.constraints_done = false;
        self.state.formats.clear();
        self.state.dma_device = false;
        self.state.dma_formats.clear();
        assert!(
            self.until(Duration::from_secs(5), |s| s.constraints_done),
            "no constraints"
        );
        let (w, h) = self.state.size.unwrap();
        let format = *self
            .state
            .formats
            .iter()
            .find(|f| **f == wl_shm::Format::Xrgb8888)
            .expect("xrgb8888");
        let xrgb = u32::from_le_bytes(*b"XR24");
        let dma = self
            .state
            .dma_device
            .then(|| self.state.dma_formats.iter().find(|(f, _)| *f == xrgb))
            .flatten()
            .and_then(|(f, m)| self.dma_buffer(*f, w, h, Some(m)));
        let (target, buffer) = dma.unwrap_or_else(|| self.shm_buffer(format, w, h, w * 4));
        let mut copies = Vec::new();
        for _ in 0..frames {
            self.state.ready = false;
            self.state.failed = false;
            self.state.damage.clear();
            let frame = session.create_frame(&qh, ());
            frame.attach_buffer(&buffer);
            frame.damage_buffer(0, 0, w as i32, h as i32);
            frame.capture();
            // The first copy of a session comes at once; only a later one waits for damage.
            let wait = if copies.is_empty() {
                timeout.max(Duration::from_secs(5))
            } else {
                timeout
            };
            let done = self.until(wait, |s| s.ready || s.failed);
            copies.push((done && self.state.ready).then(|| self.read(&target, w, h)));
            frame.destroy();
        }
        session.destroy();
        source.destroy();
        buffer.destroy();
        let _ = self.conn.flush();
        copies
    }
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

impl Dispatch<wl_output::WlOutput, ()> for State {
    fn event(
        state: &mut Self,
        output: &wl_output::WlOutput,
        event: wl_output::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let wl_output::Event::Name { name } = event
            && let Some(o) = state.outputs.iter_mut().find(|(o, _)| o == output)
        {
            o.1 = name;
        }
    }
}

impl Dispatch<ZwlrScreencopyFrameV1, ()> for State {
    fn event(
        state: &mut Self,
        _: &ZwlrScreencopyFrameV1,
        event: zwlr_screencopy_frame_v1::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        match event {
            zwlr_screencopy_frame_v1::Event::Buffer {
                format: WEnum::Value(format),
                width,
                height,
                stride,
            } => {
                state.buffer.get_or_insert((format, width, height, stride));
            }
            zwlr_screencopy_frame_v1::Event::LinuxDmabuf {
                format,
                width,
                height,
            } => state.dma_offer = Some((format, width, height)),
            zwlr_screencopy_frame_v1::Event::BufferDone => state.buffer_done = true,
            zwlr_screencopy_frame_v1::Event::Damage {
                x,
                y,
                width,
                height,
            } => state.damage.push((x, y, width, height)),
            zwlr_screencopy_frame_v1::Event::Ready { .. } => state.ready = true,
            zwlr_screencopy_frame_v1::Event::Failed => state.failed = true,
            _ => {}
        }
    }
}

impl Dispatch<ExtImageCopyCaptureSessionV1, ()> for State {
    fn event(
        state: &mut Self,
        _: &ExtImageCopyCaptureSessionV1,
        event: ext_image_copy_capture_session_v1::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        match event {
            ext_image_copy_capture_session_v1::Event::BufferSize { width, height } => {
                state.size = Some((width, height))
            }
            ext_image_copy_capture_session_v1::Event::ShmFormat {
                format: WEnum::Value(format),
            } => state.formats.push(format),
            ext_image_copy_capture_session_v1::Event::DmabufDevice { .. } => {
                state.dma_device = true
            }
            ext_image_copy_capture_session_v1::Event::DmabufFormat { format, modifiers } => {
                state.dma_formats.push((
                    format,
                    modifiers
                        .as_chunks::<8>()
                        .0
                        .iter()
                        .map(|m| u64::from_ne_bytes(*m))
                        .collect(),
                ));
            }
            ext_image_copy_capture_session_v1::Event::Done => state.constraints_done = true,
            ext_image_copy_capture_session_v1::Event::Stopped => state.failed = true,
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
            state.toplevels.push((toplevel, String::new()));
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
        if let ext_foreign_toplevel_handle_v1::Event::AppId { app_id } = event
            && let Some(t) = state.toplevels.iter_mut().find(|(h, _)| h == handle)
        {
            t.1 = app_id;
        }
    }
}

impl Dispatch<ExtImageCopyCaptureFrameV1, ()> for State {
    fn event(
        state: &mut Self,
        _: &ExtImageCopyCaptureFrameV1,
        event: ext_image_copy_capture_frame_v1::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        match event {
            ext_image_copy_capture_frame_v1::Event::Damage {
                x,
                y,
                width,
                height,
            } => state
                .damage
                .push((x as u32, y as u32, width as u32, height as u32)),
            ext_image_copy_capture_frame_v1::Event::Ready => state.ready = true,
            ext_image_copy_capture_frame_v1::Event::Failed { .. } => state.failed = true,
            _ => {}
        }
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
    wl_shm::WlShm,
    wl_shm_pool::WlShmPool,
    wl_buffer::WlBuffer,
    ZwlrScreencopyManagerV1,
    ExtImageCopyCaptureManagerV1,
    ExtOutputImageCaptureSourceManagerV1,
    ExtForeignToplevelImageCaptureSourceManagerV1,
    ExtImageCaptureSourceV1,
    ZwpLinuxDmabufV1,
    ZwpLinuxBufferParamsV1
);
