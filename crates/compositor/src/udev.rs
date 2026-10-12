//! The device itself: KMS on the first GPU, libinput for touch and keys, a libseat
//! session for both. One connected connector, its preferred mode.

use std::{cell::RefCell, path::PathBuf, rc::Rc, time::Duration};

use smithay::{
    backend::{
        allocator::{
            Fourcc,
            gbm::{GbmAllocator, GbmBufferFlags, GbmDevice},
        },
        drm::{
            DrmDevice, DrmDeviceFd, DrmEvent,
            compositor::{DrmCompositor, FrameFlags},
            exporter::gbm::{GbmFramebufferExporter, NodeFilter},
        },
        egl::{EGLContext, EGLDevice, EGLDisplay},
        input::InputEvent,
        libinput::{LibinputInputBackend, LibinputSessionInterface},
        renderer::{ImportDma, gles::GlesRenderer},
        session::{Event as SessionEvent, Session, libseat::LibSeatSession},
        udev::{all_gpus, primary_gpu},
    },
    output::{Mode, Output, PhysicalProperties, Scale, Subpixel},
    reexports::{
        calloop::{
            EventLoop, ping,
            timer::{TimeoutAction, Timer},
        },
        drm::control::{Device as _, ModeTypeFlags, connector},
        input::Libinput,
        rustix::fs::OFlags,
    },
    utils::DeviceFd,
    wayland::dmabuf::DmabufFeedbackBuilder,
};

use crate::{gesture::Rotation, render::{CLEAR, ShellElement}, state::Subline, turn::Turn};

smithay::backend::renderer::element::render_elements! {
    DrmElement<=GlesRenderer>;
    Shell = ShellElement<GlesRenderer>,
    Turn = smithay::backend::renderer::gles::element::TextureShaderElement,
}

type Compositor = DrmCompositor<GbmAllocator<DrmDeviceFd>, GbmFramebufferExporter<DrmDeviceFd>, (), DrmDeviceFd>;

struct Backend {
    session: LibSeatSession,
    drm: DrmDevice,
    compositor: Compositor,
    renderer: GlesRenderer,
    output: Output,
    libinput: Libinput,
    queued: bool,
    /// A retry is scheduled after a frame with nothing to draw.
    retry: bool,
    /// The screen is off (DPMS); the next frame after it comes back is drawn whole.
    blanked: bool,
    turn: Option<Turn>,
    last_frame: Option<std::time::Instant>,
    turn_program: smithay::backend::renderer::gles::GlesTexProgram,
}

pub fn init(
    event_loop: &mut EventLoop<Subline>,
    state: &mut Subline,
    rotation: Rotation,
    scale: f64,
) -> Result<(), Box<dyn std::error::Error>> {
    let (mut session, session_events) = LibSeatSession::new()?;
    let seat = session.seat();
    let path: PathBuf = match primary_gpu(&seat)? {
        Some(path) => path,
        None => all_gpus(&seat)?.into_iter().next().ok_or("no GPU")?,
    };
    tracing::info!(?path, seat, "drm device");
    let fd = session.open(&path, OFlags::RDWR | OFlags::CLOEXEC | OFlags::NOCTTY | OFlags::NONBLOCK)?;
    let fd = DrmDeviceFd::new(DeviceFd::from(fd));
    let (mut drm, drm_events) = DrmDevice::new(fd.clone(), true)?;
    let gbm = GbmDevice::new(fd)?;
    // Safety: the display lives as long as the renderer that owns its context.
    let display = unsafe { EGLDisplay::new(gbm.clone())? };
    let context = EGLContext::new(&display)?;
    let mut renderer = unsafe { GlesRenderer::new(context)? };
    let turn_program = crate::turn::program(&mut renderer)?;

    let resources = drm.resource_handles()?;
    let (connector, info) = resources
        .connectors()
        .iter()
        .filter_map(|c| Some((*c, drm.get_connector(*c, false).ok()?)))
        .find(|(_, info)| info.state() == connector::State::Connected)
        .ok_or("no connected display")?;
    let mode = info
        .modes()
        .iter()
        .find(|m| m.mode_type().contains(ModeTypeFlags::PREFERRED))
        .or_else(|| info.modes().first())
        .copied()
        .ok_or("display has no modes")?;
    let crtc = info
        .encoders()
        .iter()
        .filter_map(|e| drm.get_encoder(*e).ok())
        .flat_map(|e| resources.filter_crtcs(e.possible_crtcs()))
        .next()
        .ok_or("no CRTC for the display")?;
    tracing::info!(?connector, mode = ?mode.size(), refresh = mode.vrefresh(), "display");

    let (w_mm, h_mm) = info.size().unwrap_or((0, 0));
    let output = Output::new(
        format!("{:?}-{}", info.interface(), info.interface_id()),
        PhysicalProperties {
            size: (w_mm as i32, h_mm as i32).into(),
            subpixel: Subpixel::Unknown,
            make: "subline".into(),
            model: "panel".into(),
            serial_number: "0".into(),
        },
    );
    let _global = output.create_global::<Subline>(&state.display_handle);
    let output_mode = Mode::from(mode);
    let transform = rotation.output_transform();
    output.change_current_state(Some(output_mode), Some(transform), Some(Scale::Fractional(scale)), Some((0, 0).into()));
    output.set_preferred(output_mode);
    state.space.map_output(&output, (0, 0));
    state.rotation.current = rotation;
    state.haptics = crate::haptics::Haptics::open();
    state.relayout();

    let surface = drm.create_surface(crtc, mode, &[connector])?;
    let allocator = GbmAllocator::new(gbm.clone(), GbmBufferFlags::RENDERING | GbmBufferFlags::SCANOUT);
    let exporter = GbmFramebufferExporter::new(gbm.clone(), NodeFilter::All);
    let render_formats = renderer.egl_context().dmabuf_render_formats().clone();
    let compositor = DrmCompositor::new(
        &output,
        surface,
        None,
        allocator,
        exporter,
        [Fourcc::Argb8888, Fourcc::Xrgb8888],
        render_formats,
        drm.cursor_size(),
        Some(gbm),
    )?;

    let mut libinput = Libinput::new_with_udev::<LibinputSessionInterface<LibSeatSession>>(session.clone().into());
    libinput.udev_assign_seat(&seat).map_err(|()| "libinput could not take the seat")?;

    let backend = Rc::new(RefCell::new(Backend {
        session,
        drm,
        compositor,
        renderer,
        output,
        libinput: libinput.clone(),
        queued: false,
        last_frame: None,
        retry: false,
        blanked: false,
        turn: None,
        turn_program,
    }));
    state.rotation.can_animate = true;
    state.cursor.drawn = true;
    let handle = event_loop.handle();

    let b = backend.clone();
    handle.insert_source(LibinputInputBackend::new(libinput), move |event, _, state| {
        match &event {
            InputEvent::DeviceAdded { device } => state.input_device_added(device.clone()),
            InputEvent::DeviceRemoved { device } => state.input_device_removed(device),
            _ => {}
        }
        state.process_input_event(event);
        let mut backend = b.borrow_mut();
        if let Some(vt) = state.vt_request.take()
            && let Err(err) = backend.session.change_vt(vt)
        {
            tracing::warn!(vt, ?err, "VT switch failed");
        }
    })?;

    let b = backend.clone();
    handle.insert_source(drm_events, move |event, _, state| match event {
        DrmEvent::VBlank(_) => {
            {
                let mut backend = b.borrow_mut();
                backend.queued = false;
                if let Err(err) = backend.compositor.frame_submitted() {
                    tracing::warn!(?err, "frame submit");
                }
            }
            state.perf.shown(std::time::Instant::now());
            render(&b, state);
        }
        DrmEvent::Error(err) => tracing::error!(?err, "drm"),
    })?;

    let b = backend.clone();
    handle.insert_source(session_events, move |event, _, state| match event {
        SessionEvent::PauseSession => {
            let mut backend = b.borrow_mut();
            backend.libinput.suspend();
            backend.drm.pause();
            backend.queued = false;
        }
        SessionEvent::ActivateSession => {
            {
                let mut backend = b.borrow_mut();
                if backend.libinput.resume().is_err() {
                    tracing::warn!("libinput resume failed");
                }
                if let Err(err) = backend.drm.activate(false) {
                    tracing::warn!(?err, "drm activate");
                }
                if let Err(err) = backend.compositor.reset_state() {
                    tracing::warn!(?err, "drm reset");
                }
            }
            render(&b, state);
        }
    })?;

    // Clients render on the GPU and hand over dmabufs. v5, not v6: GTK 4.18 binds v6 and crashes
    // without its main_device event (smithay fork, docs/smithay-fork.md).
    let render_node = EGLDevice::device_for_display(backend.borrow().renderer.egl_context().display())?
        .try_get_render_node()?
        .ok_or("no render node")?;
    let formats = backend.borrow().renderer.dmabuf_formats();
    let feedback = DmabufFeedbackBuilder::new(render_node.dev_id(), formats).build()?;
    state.dmabuf_state.create_global_with_filter_and_default_feedback_and_version::<Subline, _>(
        &state.display_handle,
        &feedback,
        |_| true,
        5,
    );
    let b = backend.clone();
    state.dmabuf_import = Some(Box::new(move |dmabuf| b.borrow_mut().renderer.import_dmabuf(dmabuf, None).is_ok()));

    let (ping, wake) = ping::make_ping()?;
    let b = backend.clone();
    handle.insert_source(wake, move |(), _, state| render(&b, state))?;
    state.redraw = Some(ping);
    // The strip's clock turns over each minute.
    let clock = state.redraw.clone();
    handle.insert_source(Timer::from_duration(Duration::from_secs(20)), move |_, _, _| {
        clock.as_ref().inspect(|p| p.ping());
        TimeoutAction::ToDuration(Duration::from_secs(20))
    })?;
    if let Err(err) = crate::rotation::watch(&state.loop_handle) {
        tracing::warn!(%err, "no accelerometer; auto-rotate is off");
    }
    render(&backend, state);
    Ok(())
}

/// Queues a frame for the next vblank, whose event draws the next. With nothing new the loop
/// sleeps until `request_redraw`, and the kernel stretches the panel's refresh (idle VFP).
fn render(b: &Rc<RefCell<Backend>>, state: &mut Subline) {
    let mut backend = b.borrow_mut();
    if backend.queued || !backend.drm.is_active() {
        return;
    }
    if state.power.display_off {
        if !backend.blanked {
            backend.blanked = true;
            if let Err(err) = backend.compositor.clear() {
                tracing::warn!(?err, "screen off");
            }
        }
        return;
    }
    if backend.blanked {
        backend.blanked = false;
        backend.compositor.reset_buffers();
    }
    state.tick_motion();
    let scale = backend.output.current_scale().fractional_scale();
    let Backend { compositor, renderer, output, turn, turn_program, .. } = &mut *backend;
    if let Some(rotation) = state.rotation.request.take() {
        match Turn::capture(renderer, state, output, scale, rotation) {
            Ok(capture) => *turn = Some(capture),
            Err(err) => tracing::warn!(?err, "rotation capture"),
        }
        state.apply_rotation(rotation);
    }
    if let Some(path) = state.screenshot_request.take() {
        let result = state.screenshot_gles(renderer, output, scale, &path);
        state.screenshot_done(path, result);
    }
    let now = std::time::Instant::now();
    if let Some(t) = turn.as_mut() {
        t.begin_when(state.windows_settled(), now);
    }
    if turn.as_ref().is_some_and(|t| t.is_done(now)) {
        *turn = None;
    }
    state.rotation.turning = turn.is_some();
    let size = state.space.output_geometry(output).map_or_else(Default::default, |g| g.size);
    let started = std::time::Instant::now();
    let shell = state.render_elements(renderer, scale);
    let built = started.elapsed();
    let elements: Vec<DrmElement> = match turn.as_mut().map(|t| t.elements(renderer, turn_program, size, scale, &shell, now)) {
        Some(Ok(layers)) => layers.into_iter().map(DrmElement::Turn).collect(),
        Some(Err(err)) => {
            tracing::warn!(?err, "rotation layers");
            *turn = None;
            shell.into_iter().map(DrmElement::Shell).collect()
        }
        None => shell.into_iter().map(DrmElement::Shell).collect(),
    };
    let rendering = std::time::Instant::now();
    let mut submit = None;
    let queued = match compositor.render_frame(renderer, &elements, CLEAR, FrameFlags::DEFAULT) {
        Ok(frame) if !frame.is_empty => match (std::time::Instant::now(), compositor.queue_frame(())) {
            (queueing, Ok(())) => {
                submit = Some(queueing.elapsed());
                true
            }
            (_, Err(err)) => {
                tracing::warn!(?err, "queue frame");
                false
            }
        },
        Ok(_) => false,
        Err(err) => {
            tracing::warn!(?err, "render frame");
            false
        }
    };
    let rendered = rendering.elapsed() - submit.unwrap_or_default();
    backend.queued = queued;
    state.perf.frame(crate::perf::Presented { render: Some(rendered), submit, elements: elements.len(), queued });
    let gap = backend.last_frame.replace(now).map(|t| now - t);
    tracing::debug!(elements = elements.len(), build_us = built.as_micros() as u64, render_us = (started.elapsed() - built).as_micros() as u64, gap_ms = gap.map(|g| g.as_millis() as u64), queued, "frame");
    state.paint.end_frame();

    let output = backend.output.clone();
    for window in state.space.elements() {
        window.send_frame(&output, state.start_time.elapsed(), Some(Duration::ZERO), |_, _| Some(output.clone()));
    }
    state.space.refresh();
    state.popups.cleanup();
    let _ = state.display_handle.flush_clients();

    // A spring that moved less than a pixel this frame still has frames to go.
    if !queued && (state.is_animating() || state.rotation.turning) && !backend.retry {
        backend.retry = true;
        drop(backend);
        let b = b.clone();
        let _ = state.loop_handle.insert_source(Timer::from_duration(Duration::from_millis(8)), move |_, _, state| {
            b.borrow_mut().retry = false;
            render(&b, state);
            TimeoutAction::Drop
        });
    }
}
