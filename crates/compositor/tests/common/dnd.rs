//! A window that drags and takes drops through wl_data_device, on its own thread: it starts a
//! drag from its last press or touch, offers plain text, and as a target accepts plain text,
//! reads it through the pipe and finishes. What it hears is in its `DndLog`.

use std::{
    io::{Read, Write},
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
    shm::{Shm, ShmHandler, slot::SlotPool},
};
use wayland_client::{
    Connection, Dispatch, QueueHandle, WEnum,
    globals::registry_queue_init,
    protocol::{
        wl_data_device::{self, WlDataDevice},
        wl_data_device_manager::{DndAction, WlDataDeviceManager},
        wl_data_offer::{self, WlDataOffer},
        wl_data_source::{self, WlDataSource},
        wl_output, wl_pointer, wl_seat, wl_shm, wl_surface, wl_touch,
    },
};

pub const TEXT: &str = "text/plain;charset=utf-8";

/// What the window heard, as a source and as a target.
#[derive(Default)]
pub struct DndLog {
    /// The serial of the last press of a button, and of the last touch down.
    pub press: AtomicU32,
    pub touch: AtomicU32,
    pub pointer_enters: AtomicU32,
    pub touch_cancels: AtomicU32,
    /// As a target: a drag came over the window, moved, left, was dropped.
    pub enters: AtomicU32,
    pub motions: AtomicU32,
    pub leaves: AtomicU32,
    pub drops: AtomicU32,
    /// The kinds the last drag that came offered.
    pub offered: Mutex<Vec<String>>,
    /// What came through the pipe of a drop.
    pub received: Mutex<Option<String>>,
    /// As a source: the target asked for the data, the drag was cancelled, dropped, finished.
    pub sends: AtomicU32,
    pub cancelled: AtomicU32,
    pub dropped: AtomicU32,
    pub finished: AtomicU32,
}

pub enum DndAsk {
    /// A drag of `payload` from the last touch (or else the last press), with a square icon of
    /// that colour if one is given.
    Drag {
        touch: bool,
        icon: Option<u32>,
        payload: String,
    },
    /// The source destroyed mid-drag, as an app that gave up.
    DropSource,
}

pub struct DndWindow {
    pub log: Arc<DndLog>,
    /// The width of the last buffer drawn.
    pub drawn: Arc<AtomicU32>,
    ask: Arc<Mutex<Option<DndAsk>>>,
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl DndWindow {
    pub fn open(wayland_socket: &Path, app_id: &str, color: u32) -> Self {
        let stream = UnixStream::connect(wayland_socket).expect("connect to subline");
        let (log, drawn, ask, stop) = (
            Arc::new(DndLog::default()),
            Arc::new(AtomicU32::new(0)),
            Arc::new(Mutex::new(None)),
            Arc::new(AtomicBool::new(false)),
        );
        let (log2, drawn2, ask2, stop2, app_id) = (
            log.clone(),
            drawn.clone(),
            ask.clone(),
            stop.clone(),
            app_id.to_owned(),
        );
        let thread =
            std::thread::spawn(move || run(stream, &app_id, color, log2, drawn2, ask2, stop2));
        Self {
            log,
            drawn,
            ask,
            stop,
            thread: Some(thread),
        }
    }

    pub fn ask(&self, ask: DndAsk) {
        *self.ask.lock().unwrap() = Some(ask);
    }

    pub fn drag(&self, touch: bool, icon: Option<u32>, payload: &str) {
        self.ask(DndAsk::Drag {
            touch,
            icon,
            payload: payload.to_owned(),
        });
    }

    pub fn received(&self) -> Option<String> {
        self.log.received.lock().unwrap().clone()
    }

    pub fn count(counter: &AtomicU32) -> u32 {
        counter.load(Ordering::Relaxed)
    }
}

impl Drop for DndWindow {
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
    compositor: CompositorState,
    shm: Shm,
    pool: SlotPool,
    window: Window,
    color: u32,
    drawn: Arc<AtomicU32>,
    log: Arc<DndLog>,
    pointer: Option<wl_pointer::WlPointer>,
    touch: Option<wl_touch::WlTouch>,
    manager: WlDataDeviceManager,
    device: Option<WlDataDevice>,
    source: Option<(WlDataSource, String)>,
    icon: Option<wl_surface::WlSurface>,
    /// The offer of the drag over the window now, and the kinds offered for it so far.
    offer: Option<WlDataOffer>,
    kinds: Vec<String>,
}

fn run(
    stream: UnixStream,
    app_id: &str,
    color: u32,
    log: Arc<DndLog>,
    drawn: Arc<AtomicU32>,
    ask: Arc<Mutex<Option<DndAsk>>>,
    stop: Arc<AtomicBool>,
) {
    let conn = Connection::from_socket(stream).unwrap();
    let (globals, mut queue) = registry_queue_init::<State>(&conn).unwrap();
    let qh = queue.handle();
    let compositor = CompositorState::bind(&globals, &qh).unwrap();
    let xdg = XdgShell::bind(&globals, &qh).unwrap();
    let shm = Shm::bind(&globals, &qh).unwrap();
    let manager: WlDataDeviceManager = globals
        .bind(&qh, 3..=3, Manager)
        .expect("wl_data_device_manager");
    let window = xdg.create_window(compositor.create_surface(&qh), WindowDecorations::None, &qh);
    window.set_app_id(app_id);
    window.commit();
    let mut state = State {
        registry: RegistryState::new(&globals),
        output: OutputState::new(&globals, &qh),
        seat: SeatState::new(&globals, &qh),
        compositor,
        pool: SlotPool::new(64 * 64 * 4, &shm).unwrap(),
        shm,
        window,
        color,
        drawn,
        log,
        pointer: None,
        touch: None,
        manager,
        device: None,
        source: None,
        icon: None,
        offer: None,
        kinds: Vec::new(),
    };
    while !stop.load(Ordering::Relaxed) {
        if let Some(ask) = ask.lock().unwrap().take() {
            state.asked(ask, &qh);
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

impl State {
    fn asked(&mut self, ask: DndAsk, qh: &QueueHandle<Self>) {
        match ask {
            DndAsk::Drag {
                touch,
                icon,
                payload,
            } => {
                let Some(device) = &self.device else {
                    panic!("no data device")
                };
                let source = self.manager.create_data_source(qh, Source);
                source.offer(TEXT.to_owned());
                source.offer("text/plain".to_owned());
                source.set_actions(DndAction::Copy | DndAction::Move);
                let serial = if touch {
                    self.log.touch.load(Ordering::Relaxed)
                } else {
                    self.log.press.load(Ordering::Relaxed)
                };
                let icon = icon.map(|color| (self.compositor.create_surface(qh), color));
                device.start_drag(
                    Some(&source),
                    self.window.wl_surface(),
                    icon.as_ref().map(|(s, _)| s),
                    serial,
                );
                if let Some((surface, color)) = icon {
                    let (buffer, canvas) = self
                        .pool
                        .create_buffer(32, 32, 32 * 4, wl_shm::Format::Argb8888)
                        .unwrap();
                    for px in canvas.as_chunks_mut::<4>().0.iter_mut() {
                        px.copy_from_slice(&color.to_le_bytes());
                    }
                    buffer.attach_to(&surface).unwrap();
                    surface.damage_buffer(0, 0, 32, 32);
                    surface.commit();
                    self.icon = Some(surface);
                }
                self.source = Some((source, payload));
            }
            DndAsk::DropSource => {
                if let Some((source, _)) = self.source.take() {
                    source.destroy();
                }
            }
        }
    }

    fn draw(&mut self, width: u32, height: u32) {
        let (buffer, canvas) = self
            .pool
            .create_buffer(
                width as i32,
                height as i32,
                width as i32 * 4,
                wl_shm::Format::Argb8888,
            )
            .unwrap();
        for px in canvas.as_chunks_mut::<4>().0.iter_mut() {
            px.copy_from_slice(&self.color.to_le_bytes());
        }
        let surface = self.window.wl_surface();
        buffer.attach_to(surface).unwrap();
        surface.damage_buffer(0, 0, width as i32, height as i32);
        self.window.commit();
        self.drawn.store(width, Ordering::Relaxed);
    }
}

impl WindowHandler for State {
    fn request_close(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &Window) {}

    fn configure(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &Window,
        configure: WindowConfigure,
        _: u32,
    ) {
        let width = configure.new_size.0.map_or(256, |v| v.get());
        let height = configure.new_size.1.map_or(256, |v| v.get());
        self.draw(width, height);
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
    fn frame(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &wl_surface::WlSurface, _: u32) {}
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
        qh: &QueueHandle<Self>,
        seat: wl_seat::WlSeat,
        capability: Capability,
    ) {
        if self.device.is_none() {
            self.device = Some(self.manager.get_data_device(&seat, qh, Device));
        }
        if capability == Capability::Pointer && self.pointer.is_none() {
            self.pointer = Some(seat.get_pointer(qh, Pointer));
        }
        if capability == Capability::Touch && self.touch.is_none() {
            self.touch = Some(seat.get_touch(qh, Touch));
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

struct Manager;
struct Device;
struct Offer;
struct Source;
struct Pointer;
struct Touch;

impl Dispatch<WlDataDeviceManager, Manager> for State {
    fn event(
        _: &mut Self,
        _: &WlDataDeviceManager,
        _: <WlDataDeviceManager as wayland_client::Proxy>::Event,
        _: &Manager,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}

impl Dispatch<wl_pointer::WlPointer, Pointer> for State {
    fn event(
        state: &mut Self,
        _: &wl_pointer::WlPointer,
        event: wl_pointer::Event,
        _: &Pointer,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        match event {
            wl_pointer::Event::Enter { .. } => {
                state.log.pointer_enters.fetch_add(1, Ordering::Relaxed);
            }
            wl_pointer::Event::Button {
                serial,
                state: WEnum::Value(wl_pointer::ButtonState::Pressed),
                ..
            } => state.log.press.store(serial, Ordering::Relaxed),
            _ => {}
        }
    }
}

impl Dispatch<wl_touch::WlTouch, Touch> for State {
    fn event(
        state: &mut Self,
        _: &wl_touch::WlTouch,
        event: wl_touch::Event,
        _: &Touch,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        match event {
            wl_touch::Event::Down { serial, .. } => {
                state.log.touch.store(serial, Ordering::Relaxed)
            }
            wl_touch::Event::Cancel => {
                state.log.touch_cancels.fetch_add(1, Ordering::Relaxed);
            }
            _ => {}
        }
    }
}

impl Dispatch<WlDataDevice, Device> for State {
    fn event(
        state: &mut Self,
        _: &WlDataDevice,
        event: wl_data_device::Event,
        _: &Device,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        let log = state.log.clone();
        match event {
            wl_data_device::Event::DataOffer { .. } => state.kinds.clear(),
            wl_data_device::Event::Enter { serial, id, .. } => {
                log.enters.fetch_add(1, Ordering::Relaxed);
                *log.offered.lock().unwrap() = std::mem::take(&mut state.kinds);
                if let Some(offer) = id {
                    offer.accept(serial, Some(TEXT.to_owned()));
                    offer.set_actions(DndAction::Copy | DndAction::Move, DndAction::Copy);
                    state.offer = Some(offer);
                }
            }
            wl_data_device::Event::Motion { .. } => {
                log.motions.fetch_add(1, Ordering::Relaxed);
            }
            wl_data_device::Event::Leave => {
                log.leaves.fetch_add(1, Ordering::Relaxed);
                if let Some(offer) = state.offer.take() {
                    offer.destroy();
                }
            }
            wl_data_device::Event::Drop => {
                log.drops.fetch_add(1, Ordering::Relaxed);
                if let Some(offer) = state.offer.take() {
                    let (mut reader, writer) = std::io::pipe().unwrap();
                    offer.receive(TEXT.to_owned(), std::os::fd::AsFd::as_fd(&writer));
                    drop(writer);
                    offer.finish();
                    offer.destroy();
                    std::thread::spawn(move || {
                        let mut text = String::new();
                        let _ = reader.read_to_string(&mut text);
                        *log.received.lock().unwrap() = Some(text);
                    });
                }
            }
            wl_data_device::Event::Selection { id } => {
                if let Some(offer) = id {
                    offer.destroy();
                }
            }
            _ => {}
        }
    }

    wayland_client::event_created_child!(State, WlDataDevice, [
        wl_data_device::EVT_DATA_OFFER_OPCODE => (WlDataOffer, Offer),
    ]);
}

impl Dispatch<WlDataOffer, Offer> for State {
    fn event(
        state: &mut Self,
        _: &WlDataOffer,
        event: wl_data_offer::Event,
        _: &Offer,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let wl_data_offer::Event::Offer { mime_type } = event {
            state.kinds.push(mime_type);
        }
    }
}

impl Dispatch<WlDataSource, Source> for State {
    fn event(
        state: &mut Self,
        source: &WlDataSource,
        event: wl_data_source::Event,
        _: &Source,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        let log = &state.log;
        match event {
            wl_data_source::Event::Send { fd, .. } => {
                log.sends.fetch_add(1, Ordering::Relaxed);
                let payload = state
                    .source
                    .as_ref()
                    .map(|(_, p)| p.clone())
                    .unwrap_or_default();
                let _ = std::fs::File::from(fd).write_all(payload.as_bytes());
            }
            wl_data_source::Event::Cancelled => {
                log.cancelled.fetch_add(1, Ordering::Relaxed);
                source.destroy();
                state.source = None;
            }
            wl_data_source::Event::DndDropPerformed => {
                log.dropped.fetch_add(1, Ordering::Relaxed);
            }
            wl_data_source::Event::DndFinished => {
                log.finished.fetch_add(1, Ordering::Relaxed);
                source.destroy();
                state.source = None;
            }
            _ => {}
        }
    }
}

smithay_client_toolkit::delegate_registry!(State);
smithay_client_toolkit::delegate_dispatch2!(State);
