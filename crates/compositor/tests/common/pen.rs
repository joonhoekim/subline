//! A window that takes the pen (tablet-v2) and inks: a dot for each sample, committed as the
//! sample comes or, like a toolkit, at its next frame callback, each commit asking when it was
//! shown. What the compositor told it and when each sample reached the screen are kept for the
//! test.

use std::{
    os::{
        fd::{AsFd, AsRawFd, FromRawFd, OwnedFd},
        unix::net::UnixStream,
    },
    path::Path,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    thread::JoinHandle,
    time::Duration,
};

use smithay_client_toolkit::{
    compositor::{CompositorHandler, CompositorState},
    delegate_registry,
    output::{OutputHandler, OutputState},
    registry::{ProvidesRegistryState, RegistryState},
    registry_handlers,
    seat::{Capability, SeatHandler, SeatState},
    shell::{
        WaylandSurface,
        xdg::{
            XdgShell,
            window::{Window, WindowConfigure, WindowDecorations, WindowHandler},
        },
    },
    shm::{Shm, ShmHandler},
};
use wayland_client::{
    Connection, Proxy, QueueHandle, event_created_child,
    globals::registry_queue_init,
    protocol::{wl_buffer, wl_callback, wl_output, wl_seat, wl_shm, wl_shm_pool, wl_surface},
};
use wayland_protocols::wp::{
    presentation_time::client::{
        wp_presentation::WpPresentation,
        wp_presentation_feedback::{self, WpPresentationFeedback},
    },
    tablet::zv2::client::{
        zwp_tablet_manager_v2::ZwpTabletManagerV2,
        zwp_tablet_pad_v2::ZwpTabletPadV2,
        zwp_tablet_seat_v2::{self, ZwpTabletSeatV2},
        zwp_tablet_tool_v2::{self, ZwpTabletToolV2},
        zwp_tablet_v2::{self, ZwpTabletV2},
    },
};

/// What a tool told the window, in the order it came. Tools are numbered as they were added.
#[derive(Debug, Clone, PartialEq)]
pub enum Told {
    TabletAdded(String),
    TabletRemoved(String),
    ToolAdded { tool: usize, eraser: bool },
    ToolRemoved(usize),
    In(usize),
    Out(usize),
    Down(usize),
    Up(usize),
    Motion(usize, f64, f64),
    Pressure(usize, u32),
    Tilt(usize, f64, f64),
    Button(usize, u32, bool),
    Frame(usize),
}

/// A motion with the tip down, which the window inked.
#[derive(Debug, Clone, Copy)]
pub struct Sample {
    /// Surface-local.
    pub at: (f64, f64),
    /// When it was heard and when the frame holding its dot was shown, on the monotonic clock.
    pub heard: Duration,
    pub shown: Option<Duration>,
}

#[derive(Default)]
pub struct PenLog {
    pub told: Vec<Told>,
    pub samples: Vec<Sample>,
    /// The window's size, once its first buffer is in.
    pub drawn: Option<(u32, u32)>,
    /// Frame callbacks (true) and commits said to be shown (false), as they came.
    pub heard: Vec<bool>,
}

#[derive(Clone, Copy, Default)]
pub struct PenSpec {
    /// Inks at the frame callback after a sample, as a toolkit does; at once without it.
    pub framed: bool,
    /// Inks a dot at every frame callback, pen or no pen, after taking this long [ms] to draw it:
    /// an app that animates, as fast as it is.
    pub animates: Option<u64>,
    /// Fills the display, whatever else is on it.
    pub fullscreen: bool,
    /// Gives the tool a cursor of this colour, `1` px square with the hotspot in its middle, when it comes into range.
    pub cursor: Option<(u32, i32)>,
}

pub struct PenWindow {
    pub log: Arc<Mutex<PenLog>>,
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl PenWindow {
    pub fn open(wayland_socket: &Path, app_id: &str, color: u32, spec: PenSpec) -> Self {
        let stream = UnixStream::connect(wayland_socket).expect("connect to subline");
        let log = Arc::new(Mutex::new(PenLog::default()));
        let stop = Arc::new(AtomicBool::new(false));
        let thread = {
            let (app_id, log, stop) = (app_id.to_owned(), log.clone(), stop.clone());
            std::thread::spawn(move || run(stream, &app_id, color, spec, log, stop))
        };
        let window = Self {
            log,
            stop,
            thread: Some(thread),
        };
        until("the pen window's first buffer", || {
            window.log.lock().unwrap().drawn
        });
        window
    }

    pub fn told(&self) -> Vec<Told> {
        self.log.lock().unwrap().told.clone()
    }

    pub fn samples(&self) -> Vec<Sample> {
        self.log.lock().unwrap().samples.clone()
    }

    /// Forgets what was told and inked so far.
    pub fn clear(&self) {
        let mut log = self.log.lock().unwrap();
        log.told.clear();
        log.samples.clear();
        log.heard.clear();
    }
}

impl Drop for PenWindow {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

/// A stroke drawn in real time: a circle about the display's middle, `hz` samples a second for
/// `secs`, the pen brought in and put down before and taken away after. Each motion's time from
/// its stamp to the vblank that showed its dot [ms], once all are shown.
/// `pen` sends an event (what, where on the display 0..1, pressure) and says when, as
/// `monotonic` tells it [us].
pub fn circle(
    pen: &dyn Fn(subline_ipc::PenKind, (f64, f64), f64) -> u64,
    window: &PenWindow,
    hz: f64,
    secs: f64,
) -> Vec<f64> {
    use subline_ipc::PenKind;
    let before = window.samples().len();
    let at = |i: usize| {
        let a = i as f64 / hz * std::f64::consts::TAU;
        (0.5 + 0.12 * a.cos(), 0.5 + 0.12 * a.sin())
    };
    pen(PenKind::In, at(0), 0.0);
    pen(PenKind::Down, at(0), 0.5);
    let started = std::time::Instant::now();
    let n = (hz * secs) as usize;
    let mut stamps = Vec::with_capacity(n);
    for i in 1..=n {
        if let Some(wait) = Duration::from_secs_f64(i as f64 / hz).checked_sub(started.elapsed()) {
            std::thread::sleep(wait);
        }
        stamps.push(pen(PenKind::Motion, at(i), 0.5));
    }
    pen(PenKind::Up, at(n), 0.0);
    pen(PenKind::Out, at(n), 0.0);
    let samples = until("every sample shown", || {
        Some(window.samples())
            .filter(|s| s.len() >= before + n && s.iter().all(|s| s.shown.is_some()))
    });
    // The tip's own motion comes first; the motions follow in the order they were sent.
    let motions = &samples[samples.len() - n..];
    stamps
        .iter()
        .zip(motions)
        .map(|(stamp, s)| (s.shown.unwrap().as_micros() as f64 - *stamp as f64) / 1000.0)
        .collect()
}

fn until<T>(what: &str, mut f: impl FnMut() -> Option<T>) -> T {
    let deadline = std::time::Instant::now() + Duration::from_secs(10);
    loop {
        if let Some(v) = f() {
            return v;
        }
        assert!(
            std::time::Instant::now() < deadline,
            "timed out waiting for {what}"
        );
        std::thread::sleep(Duration::from_millis(10));
    }
}

pub fn monotonic() -> Duration {
    let mut ts = libc::timespec {
        tv_sec: 0,
        tv_nsec: 0,
    };
    // Safety: a valid timespec to fill.
    unsafe { libc::clock_gettime(libc::CLOCK_MONOTONIC, &mut ts) };
    Duration::new(ts.tv_sec as u64, ts.tv_nsec as u32)
}

/// A shared-memory buffer drawn into in place: only the dot's rectangle changes between commits.
struct Canvas {
    buffer: wl_buffer::WlBuffer,
    map: *mut u8,
    len: usize,
    size: (i32, i32),
}

impl Canvas {
    fn new(shm: &Shm, qh: &QueueHandle<State>, (w, h): (i32, i32), color: u32) -> Self {
        let len = (w * h * 4) as usize;
        // Safety: a new anonymous file of `len` bytes, mapped whole and kept until the canvas goes.
        let (fd, map) = unsafe {
            let fd = libc::memfd_create(c"subline-pen".as_ptr(), libc::MFD_CLOEXEC);
            assert!(
                fd >= 0 && libc::ftruncate(fd, len as libc::off_t) == 0,
                "memfd"
            );
            let map = libc::mmap(
                std::ptr::null_mut(),
                len,
                libc::PROT_READ | libc::PROT_WRITE,
                libc::MAP_SHARED,
                fd,
                0,
            );
            assert!(map != libc::MAP_FAILED, "mmap");
            (OwnedFd::from_raw_fd(fd), map.cast::<u8>())
        };
        let pool = shm.wl_shm().create_pool(fd.as_fd(), len as i32, qh, ());
        let buffer = pool.create_buffer(0, w, h, w * 4, wl_shm::Format::Argb8888, qh, ());
        pool.destroy();
        let canvas = Self {
            buffer,
            map,
            len,
            size: (w, h),
        };
        canvas.fill((0, 0, w, h), color);
        canvas
    }

    fn fill(&self, (x, y, w, h): (i32, i32, i32, i32), color: u32) {
        // Safety: the mapping is `len` bytes and lives as long as self; rows are clamped to it.
        let pixels = unsafe { std::slice::from_raw_parts_mut(self.map, self.len) };
        for row in y.max(0)..(y + h).min(self.size.1) {
            for col in x.max(0)..(x + w).min(self.size.0) {
                let i = ((row * self.size.0 + col) * 4) as usize;
                pixels[i..i + 4].copy_from_slice(&color.to_le_bytes());
            }
        }
    }
}

impl Drop for Canvas {
    fn drop(&mut self) {
        self.buffer.destroy();
        // Safety: the mapping made in `new`, unmapped once.
        unsafe { libc::munmap(self.map.cast(), self.len) };
    }
}

struct State {
    registry: RegistryState,
    output: OutputState,
    seat: SeatState,
    shm: Shm,
    window: Window,
    canvas: Option<Canvas>,
    color: u32,
    spec: PenSpec,
    presentation: WpPresentation,
    log: Arc<Mutex<PenLog>>,
    tools: Vec<ZwpTabletToolV2>,
    tablets: Vec<(ZwpTabletV2, String)>,
    cursor: Option<(wl_surface::WlSurface, Canvas)>,
    /// Samples heard and not yet inked; the motion of the tool frame being told.
    waiting: Vec<usize>,
    moved: Option<(f64, f64)>,
    /// The samples the last commit inked: those of a commit never shown go on to it, as their
    /// dots do.
    last: Inked,
    /// The tip touches: only then does it ink.
    down: bool,
    /// A frame callback is on its way.
    framing: bool,
    closed: bool,
}

fn run(
    stream: UnixStream,
    app_id: &str,
    color: u32,
    spec: PenSpec,
    log: Arc<Mutex<PenLog>>,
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
    if spec.fullscreen {
        window.set_fullscreen(None);
    }
    window.commit();
    let tablets: ZwpTabletManagerV2 = globals.bind(&qh, 1..=1, ()).expect("zwp_tablet_manager_v2");
    let cursor = spec.cursor.map(|(color, size)| {
        (
            compositor.create_surface(&qh),
            Canvas::new(&shm, &qh, (size, size), color),
        )
    });
    let mut state = State {
        registry: RegistryState::new(&globals),
        output: OutputState::new(&globals, &qh),
        seat: SeatState::new(&globals, &qh),
        shm,
        window,
        canvas: None,
        color,
        spec,
        presentation: globals.bind(&qh, 1..=2, ()).expect("wp_presentation"),
        log,
        tools: Vec::new(),
        tablets: Vec::new(),
        cursor,
        waiting: Vec::new(),
        moved: None,
        last: Default::default(),
        down: false,
        framing: false,
        closed: false,
    };
    queue.roundtrip(&mut state).unwrap();
    for seat in state.seat.seats() {
        tablets.get_tablet_seat(&seat, &qh, ());
    }
    while !stop.load(Ordering::Relaxed) && !state.closed {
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
    /// Inks the samples waiting and commits, asking when the frame is shown.
    fn ink(&mut self, qh: &QueueHandle<Self>) {
        let Some(canvas) = &self.canvas else { return };
        let samples = std::mem::take(&mut self.waiting);
        if samples.is_empty() {
            return;
        }
        let surface = self.window.wl_surface();
        {
            let log = self.log.lock().unwrap();
            for &i in &samples {
                let (x, y) = log.samples[i].at;
                let dot = (x as i32 - 2, y as i32 - 2, 5, 5);
                canvas.fill(dot, 0xff000000);
                surface.damage_buffer(dot.0, dot.1, dot.2, dot.3);
            }
        }
        surface.attach(Some(&canvas.buffer), 0, 0);
        self.last = Arc::new(Mutex::new(samples));
        self.presentation.feedback(surface, qh, self.last.clone());
        if self.spec.framed {
            self.framing = true;
            surface.frame(
                qh,
                smithay_client_toolkit::compositor::FrameCallbackData(surface.clone()),
            );
        }
        surface.commit();
    }

    /// An animating window's next dot, drawn as slowly as it is told to.
    fn animate(&mut self) {
        let Some(slow) = self.spec.animates else {
            return;
        };
        std::thread::sleep(Duration::from_millis(slow));
        let mut log = self.log.lock().unwrap();
        let n = log.samples.len() as f64;
        log.samples.push(Sample {
            at: (
                20.0 + (n * 7.0) % 200.0,
                20.0 + (n / 28.0).floor() * 7.0 % 200.0,
            ),
            heard: monotonic(),
            shown: None,
        });
        self.waiting.push(log.samples.len() - 1);
    }

    fn tool(&self, tool: &ZwpTabletToolV2) -> usize {
        self.tools
            .iter()
            .position(|t| t == tool)
            .unwrap_or(usize::MAX)
    }

    fn tell(&self, told: Told) {
        self.log.lock().unwrap().told.push(told);
    }
}

impl WindowHandler for State {
    fn request_close(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &Window) {
        self.closed = true;
    }

    fn configure(
        &mut self,
        conn: &Connection,
        qh: &QueueHandle<Self>,
        _: &Window,
        configure: WindowConfigure,
        _: u32,
    ) {
        let width = configure.new_size.0.map_or(256, |v| v.get());
        let height = configure.new_size.1.map_or(256, |v| v.get());
        if self
            .canvas
            .as_ref()
            .is_some_and(|c| c.size == (width as i32, height as i32))
        {
            return;
        }
        let canvas = Canvas::new(&self.shm, qh, (width as i32, height as i32), self.color);
        let surface = self.window.wl_surface();
        surface.attach(Some(&canvas.buffer), 0, 0);
        surface.damage_buffer(0, 0, width as i32, height as i32);
        self.window.commit();
        self.canvas = Some(canvas);
        if self.spec.animates.is_some() && !self.framing {
            self.spec.framed = true;
            self.animate();
            self.ink(qh);
        }
        // The answer comes after the compositor took the buffer in.
        conn.display().sync(qh, Drawn(width, height));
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
        self.framing = false;
        self.log.lock().unwrap().heard.push(true);
        self.animate();
        self.ink(qh);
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
    fn new_capability(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: wl_seat::WlSeat,
        _: Capability,
    ) {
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

impl wayland_client::Dispatch<ZwpTabletManagerV2, ()> for State {
    fn event(
        _: &mut Self,
        _: &ZwpTabletManagerV2,
        _: <ZwpTabletManagerV2 as Proxy>::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}

impl wayland_client::Dispatch<ZwpTabletSeatV2, ()> for State {
    fn event(
        state: &mut Self,
        _: &ZwpTabletSeatV2,
        event: zwp_tablet_seat_v2::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        match event {
            zwp_tablet_seat_v2::Event::TabletAdded { id } => {
                state.tablets.push((id, String::new()))
            }
            zwp_tablet_seat_v2::Event::ToolAdded { id } => state.tools.push(id),
            _ => {}
        }
    }

    event_created_child!(State, ZwpTabletSeatV2, [
        zwp_tablet_seat_v2::EVT_TABLET_ADDED_OPCODE => (ZwpTabletV2, ()),
        zwp_tablet_seat_v2::EVT_TOOL_ADDED_OPCODE => (ZwpTabletToolV2, ()),
        zwp_tablet_seat_v2::EVT_PAD_ADDED_OPCODE => (ZwpTabletPadV2, ()),
    ]);
}

impl wayland_client::Dispatch<ZwpTabletPadV2, ()> for State {
    fn event(
        _: &mut Self,
        _: &ZwpTabletPadV2,
        _: <ZwpTabletPadV2 as Proxy>::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}

impl wayland_client::Dispatch<ZwpTabletV2, ()> for State {
    fn event(
        state: &mut Self,
        tablet: &ZwpTabletV2,
        event: zwp_tablet_v2::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        let Some(i) = state.tablets.iter().position(|(t, _)| t == tablet) else {
            return;
        };
        match event {
            zwp_tablet_v2::Event::Name { name } => state.tablets[i].1 = name,
            zwp_tablet_v2::Event::Done => state.tell(Told::TabletAdded(state.tablets[i].1.clone())),
            zwp_tablet_v2::Event::Removed => {
                let (tablet, name) = state.tablets.remove(i);
                tablet.destroy();
                state.tell(Told::TabletRemoved(name));
            }
            _ => {}
        }
    }
}

impl wayland_client::Dispatch<ZwpTabletToolV2, ()> for State {
    fn event(
        state: &mut Self,
        tool: &ZwpTabletToolV2,
        event: zwp_tablet_tool_v2::Event,
        _: &(),
        _: &Connection,
        qh: &QueueHandle<Self>,
    ) {
        use zwp_tablet_tool_v2::Event;
        let n = state.tool(tool);
        match event {
            Event::Type { tool_type } => state.tell(Told::ToolAdded {
                tool: n,
                eraser: tool_type == wayland_client::WEnum::Value(zwp_tablet_tool_v2::Type::Eraser),
            }),
            Event::Removed => {
                state.tell(Told::ToolRemoved(n));
                tool.destroy();
            }
            Event::ProximityIn { serial, .. } => {
                state.tell(Told::In(n));
                if let Some((surface, canvas)) = &state.cursor {
                    surface.attach(Some(&canvas.buffer), 0, 0);
                    surface.damage_buffer(0, 0, canvas.size.0, canvas.size.1);
                    surface.commit();
                    tool.set_cursor(serial, Some(surface), canvas.size.0 / 2, canvas.size.1 / 2);
                }
            }
            Event::ProximityOut => {
                state.down = false;
                state.tell(Told::Out(n));
            }
            Event::Down { .. } => {
                state.down = true;
                state.tell(Told::Down(n));
            }
            Event::Up => {
                state.down = false;
                state.tell(Told::Up(n));
            }
            Event::Motion { x, y } => {
                state.moved = Some((x, y));
                state.tell(Told::Motion(n, x, y));
            }
            Event::Pressure { pressure } => state.tell(Told::Pressure(n, pressure)),
            Event::Tilt { tilt_x, tilt_y } => state.tell(Told::Tilt(n, tilt_x, tilt_y)),
            Event::Button {
                button,
                state: pressed,
                ..
            } => state.tell(Told::Button(
                n,
                button,
                pressed == wayland_client::WEnum::Value(zwp_tablet_tool_v2::ButtonState::Pressed),
            )),
            Event::Frame { .. } => {
                state.tell(Told::Frame(n));
                if let Some(at) = state.moved.take().filter(|_| state.down) {
                    let mut log = state.log.lock().unwrap();
                    log.samples.push(Sample {
                        at,
                        heard: monotonic(),
                        shown: None,
                    });
                    state.waiting.push(log.samples.len() - 1);
                    drop(log);
                    if !state.framing {
                        state.ink(qh);
                    }
                }
            }
            _ => {}
        }
    }
}

impl wayland_client::Dispatch<wl_shm_pool::WlShmPool, ()> for State {
    fn event(
        _: &mut Self,
        _: &wl_shm_pool::WlShmPool,
        _: wl_shm_pool::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}

impl wayland_client::Dispatch<wl_buffer::WlBuffer, ()> for State {
    fn event(
        _: &mut Self,
        _: &wl_buffer::WlBuffer,
        _: wl_buffer::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}

struct Drawn(u32, u32);

impl wayland_client::Dispatch<wl_callback::WlCallback, Drawn> for State {
    fn event(
        state: &mut Self,
        _: &wl_callback::WlCallback,
        event: wl_callback::Event,
        drawn: &Drawn,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let wl_callback::Event::Done { .. } = event {
            state.log.lock().unwrap().drawn = Some((drawn.0, drawn.1));
        }
    }
}

impl wayland_client::Dispatch<WpPresentation, ()> for State {
    fn event(
        _: &mut Self,
        _: &WpPresentation,
        _: <WpPresentation as Proxy>::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}

type Inked = Arc<Mutex<Vec<usize>>>;

/// The samples a commit inked hear when it was shown; one never shown leaves them to the last.
impl wayland_client::Dispatch<WpPresentationFeedback, Inked> for State {
    fn event(
        state: &mut Self,
        _: &WpPresentationFeedback,
        event: wp_presentation_feedback::Event,
        samples: &Inked,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        match event {
            wp_presentation_feedback::Event::Presented {
                tv_sec_hi,
                tv_sec_lo,
                tv_nsec,
                ..
            } => {
                let at = Duration::new(((tv_sec_hi as u64) << 32) | tv_sec_lo as u64, tv_nsec);
                let mut log = state.log.lock().unwrap();
                log.heard.push(false);
                for &i in samples.lock().unwrap().iter() {
                    if let Some(sample) = log.samples.get_mut(i) {
                        sample.shown.get_or_insert(at);
                    }
                }
            }
            wp_presentation_feedback::Event::Discarded if !Arc::ptr_eq(samples, &state.last) => {
                let passed = std::mem::take(&mut *samples.lock().unwrap());
                state.last.lock().unwrap().extend(passed);
            }
            _ => {}
        }
    }
}

delegate_registry!(State);
smithay_client_toolkit::delegate_dispatch2!(State);
