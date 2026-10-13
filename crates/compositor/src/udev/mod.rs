//! The device itself: KMS on the first GPU, libinput for touch and keys, a libseat session for
//! both. Every connected connector is a display with a CRTC and a compositor of its own
//! (`connectors.rs`); monitors come and go as udev tells. Its frames are drawn as common code
//! asks (`render.rs`).

mod connectors;
mod render;

use std::{path::PathBuf, time::Duration};

use smithay::{
    backend::{
        allocator::gbm::GbmDevice,
        drm::{DrmDevice, DrmDeviceFd, DrmEvent, DrmEventTime},
        egl::{EGLContext, EGLDevice, EGLDisplay},
        input::InputEvent,
        libinput::{LibinputInputBackend, LibinputSessionInterface},
        renderer::{ImportDma, gles::GlesRenderer},
        session::{Event as SessionEvent, Session, libseat::LibSeatSession},
        udev::{UdevBackend, UdevEvent, all_gpus, primary_gpu},
    },
    reexports::{
        calloop::{
            EventLoop,
            timer::{TimeoutAction, Timer},
        },
        input::Libinput,
        rustix::fs::OFlags,
        wayland_protocols::wp::presentation_time::server::wp_presentation_feedback,
    },
    utils::DeviceFd,
    wayland::dmabuf::DmabufFeedbackBuilder,
};

use crate::{
    backend::Backend,
    frame::Shown,
    rotation::Rotation,
    state::{State, Subline},
};

use connectors::Surface;

pub struct Udev {
    session: LibSeatSession,
    drm: DrmDevice,
    gbm: GbmDevice<DrmDeviceFd>,
    renderer: GlesRenderer,
    libinput: Libinput,
    turn_program: smithay::backend::renderer::gles::GlesTexProgram,
    shader: crate::shader::Stage,
    /// The built-in panel's scale at start.
    scale: f64,
    surfaces: Vec<Surface>,
    connectors: Vec<connectors::Connector>,
}

fn udev(state: &mut State) -> Option<&mut Udev> {
    match &mut state.backend {
        Backend::Udev(udev) => Some(udev),
        _ => None,
    }
}

/// Where the backend runs: the session's seat and its first GPU unless told otherwise. A second
/// instance on a virtual card (tools/drm-check.sh) names both, under libseat's noop backend.
#[derive(Default)]
pub struct Place {
    pub device: Option<PathBuf>,
    pub seat: Option<String>,
}

pub fn init(event_loop: &mut EventLoop<'static, State>, sub: &mut Subline, place: Place, rotation: Rotation, scale: f64) -> Result<Backend, Box<dyn std::error::Error>> {
    let (mut session, session_events) = LibSeatSession::new()?;
    let seat = place.seat.unwrap_or_else(|| session.seat());
    // primary_gpu prefers a card with a render node: a virtual one (vkms) never wins over the
    // device's own.
    let path: PathBuf = match place.device {
        Some(path) => path,
        None => match primary_gpu(&seat)? {
            Some(path) => path,
            None => all_gpus(&seat)?.into_iter().next().ok_or("no GPU")?,
        },
    };
    tracing::info!(?path, seat, "drm device");
    let fd = session.open(&path, OFlags::RDWR | OFlags::CLOEXEC | OFlags::NOCTTY | OFlags::NONBLOCK)?;
    let fd = DrmDeviceFd::new(DeviceFd::from(fd));
    let (drm, drm_events) = DrmDevice::new(fd.clone(), true)?;
    let device_id = drm.device_id();
    let gbm = GbmDevice::new(fd)?;
    // Safety: the display lives as long as the renderer that owns its context.
    let display = unsafe { EGLDisplay::new(gbm.clone())? };
    let context = EGLContext::new(&display)?;
    let mut renderer = unsafe { GlesRenderer::new(context)? };
    let turn_program = crate::turn::program(&mut renderer)?;

    let mut libinput = Libinput::new_with_udev::<LibinputSessionInterface<LibSeatSession>>(session.clone().into());
    libinput.udev_assign_seat(&seat).map_err(|()| "libinput could not take the seat")?;

    sub.rotation.current = rotation;
    let handle = event_loop.handle();

    handle.insert_source(LibinputInputBackend::new(libinput.clone()), move |event, _, state| {
        if touch_dropped(state, &event) {
            return;
        }
        match &event {
            InputEvent::DeviceAdded { device } => state.input_device_added(device.clone()),
            InputEvent::DeviceRemoved { device } => state.input_device_removed(device),
            InputEvent::TouchDown { event } => state.touch_device = Some(smithay::backend::input::Event::device(event)),
            _ => {}
        }
        state.process_input_event(event);
        if let Some(vt) = state.vt_request.take()
            && let Some(udev) = udev(state)
            && let Err(err) = udev.session.change_vt(vt)
        {
            tracing::warn!(vt, ?err, "VT switch failed");
        }
    })?;

    handle.insert_source(drm_events, move |event, metadata, state| match event {
        DrmEvent::VBlank(crtc) => {
            let Some(output) = udev(state).and_then(|udev| udev.frame_submitted(crtc)) else { return };
            let shown = metadata.as_ref().and_then(|m| match m.time {
                DrmEventTime::Monotonic(time) if !time.is_zero() => Some(Shown {
                    time,
                    seq: m.sequence as u64,
                    flags: wp_presentation_feedback::Kind::Vsync | wp_presentation_feedback::Kind::HwClock | wp_presentation_feedback::Kind::HwCompletion,
                }),
                _ => None,
            });
            let shown = shown.unwrap_or_else(|| Shown { time: state.frames.clock.now().into(), seq: 0, flags: wp_presentation_feedback::Kind::Vsync });
            state.sub.frame_shown(&output, Some(shown));
        }
        DrmEvent::Error(err) => {
            tracing::error!(?err, "drm");
            // The flips on their way may never report back: start the displays over.
            if let Some(udev) = udev(state) {
                for surface in &mut udev.surfaces {
                    surface.reset();
                    surface.compositor.reset_buffers();
                }
            }
            state.frames_paused();
            state.request_redraw();
        }
    })?;

    handle.insert_source(UdevBackend::new(&seat)?, move |event, _, state| {
        if let UdevEvent::Changed { device_id: changed } = event
            && changed == device_id
        {
            connectors::scan(state);
            state.request_redraw();
        }
    })?;

    handle.insert_source(session_events, move |event, _, state| match event {
        SessionEvent::PauseSession => {
            if let Some(udev) = udev(state) {
                udev.libinput.suspend();
                udev.drm.pause();
            }
            state.frames_paused();
            state.keys.lost();
        }
        SessionEvent::ActivateSession => {
            if let Some(udev) = udev(state) {
                if udev.libinput.resume().is_err() {
                    tracing::warn!("libinput resume failed");
                }
                if let Err(err) = udev.drm.activate(false) {
                    tracing::warn!(?err, "drm activate");
                }
                for surface in &mut udev.surfaces {
                    surface.reset();
                }
            }
            // A monitor may have come or gone while another session had the screen.
            connectors::scan(state);
            state.request_redraw();
        }
    })?;

    // Clients render on the GPU and hand over dmabufs. v5, not v6: GTK 4.18 binds v6 and crashes
    // without its main_device event (smithay fork, docs/smithay-fork.md). A card without a render
    // node (vkms, drawn by Mesa's kms_swrast) leaves clients to shared memory.
    match EGLDevice::device_for_display(renderer.egl_context().display()).ok().and_then(|d| d.try_get_render_node().ok().flatten()) {
        Some(render_node) => {
            let feedback = DmabufFeedbackBuilder::new(render_node.dev_id(), renderer.dmabuf_formats()).build()?;
            sub.protocols.dmabuf.create_global_with_filter_and_default_feedback_and_version::<Subline, _>(&sub.display_handle, &feedback, |_| true, 5);
        }
        None => tracing::info!("no render node: clients draw in shared memory"),
    }

    // The strip's clock turns over each minute.
    handle.insert_source(Timer::from_duration(Duration::from_secs(20)), |_, _, state| {
        state.request_redraw();
        TimeoutAction::ToDuration(Duration::from_secs(20))
    })?;
    if let Err(err) = crate::rotation::watch(&handle) {
        tracing::warn!(%err, "no accelerometer; auto-rotate is off");
    }

    Ok(Backend::Udev(Box::new(Udev {
        session,
        drm,
        gbm,
        renderer,
        libinput,
        turn_program,
        shader: Default::default(),
        scale,
        surfaces: Vec::new(),
        connectors: Vec::new(),
    })))
}

/// The displays connected at start come on.
pub fn start(state: &mut State) -> Result<(), Box<dyn std::error::Error>> {
    connectors::scan(state);
    if udev(state).is_none_or(|udev| udev.surfaces.is_empty()) {
        return Err("no connected display".into());
    }
    state.request_redraw();
    Ok(())
}

/// Whether a touch goes nowhere: it lands on a display not shown, as the built-in panel when only
/// the monitor is on. Its moves and lift go with it; each touch device numbers its own slots.
fn touch_dropped(state: &mut Subline, event: &InputEvent<LibinputInputBackend>) -> bool {
    use smithay::backend::input::{Event, TouchEvent};
    match event {
        InputEvent::TouchDown { event } => {
            let dropped = state.touch_display_of(&event.device()).is_none();
            if dropped {
                state.touch_dropped.push((event.device(), event.slot()));
            }
            dropped
        }
        InputEvent::TouchMotion { event } => state.touch_dropped.contains(&(event.device(), event.slot())),
        InputEvent::TouchUp { event } => {
            let before = state.touch_dropped.len();
            let lifted = (event.device(), event.slot());
            state.touch_dropped.retain(|t| *t != lifted);
            state.touch_dropped.len() != before
        }
        InputEvent::TouchCancel { event } => {
            let device = event.device();
            state.touch_dropped.retain(|(d, _)| *d != device);
            false
        }
        _ => false,
    }
}

impl Udev {
    pub fn live(&self) -> bool {
        self.drm.is_active()
    }

    pub fn renderer(&mut self) -> &mut GlesRenderer {
        &mut self.renderer
    }

    pub fn import_dmabuf(&mut self, dmabuf: &smithay::backend::allocator::dmabuf::Dmabuf) -> bool {
        self.renderer.import_dmabuf(dmabuf, None).is_ok()
    }
}
