//! The device itself: KMS on the first GPU, libinput for touch and keys, a libseat session for
//! both. Every connected connector is a display with a CRTC, a compositor and a frame loop of its
//! own; monitors come and go as udev tells.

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
        udev::{UdevBackend, UdevEvent, all_gpus, primary_gpu},
    },
    output::{Mode, Output, PhysicalProperties, Scale, Subpixel},
    reexports::{
        calloop::{
            EventLoop, ping,
            timer::{TimeoutAction, Timer},
        },
        drm::control::{self, Device as _, ModeTypeFlags, connector, crtc},
        input::Libinput,
        rustix::fs::OFlags,
    },
    utils::{DeviceFd, Transform},
    wayland::dmabuf::DmabufFeedbackBuilder,
};

use crate::{
    gesture::Rotation,
    outputs::{Head, Target},
    render::CLEAR,
    screens,
    state::Subline,
    turn::Turn,
};

smithay::backend::renderer::element::render_elements! {
    DrmElement<=GlesRenderer>;
    Shell = crate::render::OutputElement<GlesRenderer>,
    Turn = smithay::backend::renderer::gles::element::TextureShaderElement,
}

type Compositor = DrmCompositor<GbmAllocator<DrmDeviceFd>, GbmFramebufferExporter<DrmDeviceFd>, (), DrmDeviceFd>;

struct Backend {
    session: LibSeatSession,
    drm: DrmDevice,
    gbm: GbmDevice<DrmDeviceFd>,
    renderer: GlesRenderer,
    libinput: Libinput,
    turn_program: smithay::backend::renderer::gles::GlesTexProgram,
    /// The built-in panel's scale at start.
    scale: f64,
    surfaces: Vec<Surface>,
    connectors: Vec<Connector>,
}

/// A connected connector and the drm modes its head's modes stand for.
#[derive(Clone)]
struct Connector {
    handle: connector::Handle,
    name: String,
    modes: Vec<control::Mode>,
    probed: Vec<control::Mode>,
}

/// One display: a connector driven by a CRTC.
struct Surface {
    connector: connector::Handle,
    crtc: crtc::Handle,
    output: Output,
    compositor: Compositor,
    queued: bool,
    /// A retry is scheduled after a frame with nothing to draw.
    retry: bool,
    /// The screen is off (DPMS); the next frame after it comes back is drawn whole.
    blanked: bool,
    turn: Option<Turn>,
    last_frame: Option<std::time::Instant>,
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

    state.rotation.current = rotation;
    state.haptics = crate::haptics::Haptics::open();
    let backend = Rc::new(RefCell::new(Backend {
        session,
        drm,
        gbm,
        renderer,
        libinput: libinput.clone(),
        turn_program,
        scale,
        surfaces: Vec::new(),
        connectors: Vec::new(),
    }));
    state.outputs.backend = Some(Box::new(Outputs(backend.clone())));
    scan(&backend, state);
    if backend.borrow().surfaces.is_empty() {
        return Err("no connected display".into());
    }
    state.rotation.can_animate = true;
    state.cursor.drawn = true;
    state.libinput = true;
    let handle = event_loop.handle();

    let b = backend.clone();
    handle.insert_source(LibinputInputBackend::new(libinput), move |event, _, state| {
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
        let mut backend = b.borrow_mut();
        if let Some(vt) = state.vt_request.take()
            && let Err(err) = backend.session.change_vt(vt)
        {
            tracing::warn!(vt, ?err, "VT switch failed");
        }
    })?;

    let b = backend.clone();
    handle.insert_source(drm_events, move |event, _, state| match event {
        DrmEvent::VBlank(crtc) => {
            let output = {
                let mut backend = b.borrow_mut();
                let Some(surface) = backend.surfaces.iter_mut().find(|s| s.crtc == crtc) else { return };
                surface.queued = false;
                if let Err(err) = surface.compositor.frame_submitted() {
                    tracing::warn!(?err, "frame submit");
                }
                surface.output.clone()
            };
            state.perf_shown(&output, std::time::Instant::now());
            render(&b, state, crtc);
        }
        DrmEvent::Error(err) => tracing::error!(?err, "drm"),
    })?;

    let b = backend.clone();
    handle.insert_source(UdevBackend::new(&seat)?, move |event, _, state| {
        if let UdevEvent::Changed { device_id: changed } = event
            && changed == device_id
        {
            scan(&b, state);
            render_all(&b, state);
        }
    })?;

    let b = backend.clone();
    handle.insert_source(session_events, move |event, _, state| match event {
        SessionEvent::PauseSession => {
            let mut backend = b.borrow_mut();
            backend.libinput.suspend();
            backend.drm.pause();
            for surface in &mut backend.surfaces {
                surface.queued = false;
            }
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
                for surface in &mut backend.surfaces {
                    if let Err(err) = surface.compositor.reset_state() {
                        tracing::warn!(?err, "drm reset");
                    }
                }
            }
            // A monitor may have come or gone while another session had the screen.
            scan(&b, state);
            render_all(&b, state);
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
    handle.insert_source(wake, move |(), _, state| render_all(&b, state))?;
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
    render_all(&backend, state);
    Ok(())
}

/// Whether a touch goes nowhere: it lands on a display not shown, as the built-in panel when only
/// the monitor is on. Its moves and lift go with it.
fn touch_dropped(state: &mut Subline, event: &InputEvent<LibinputInputBackend>) -> bool {
    use smithay::backend::input::{Event, TouchEvent};
    match event {
        InputEvent::TouchDown { event } => {
            let dropped = state.touch_screen_of(&event.device()).is_none();
            if dropped {
                state.touch_dropped.push(event.slot());
            }
            dropped
        }
        InputEvent::TouchMotion { event } => state.touch_dropped.contains(&event.slot()),
        InputEvent::TouchUp { event } => {
            let before = state.touch_dropped.len();
            state.touch_dropped.retain(|s| *s != event.slot());
            state.touch_dropped.len() != before
        }
        InputEvent::TouchCancel { .. } => {
            state.touch_dropped.clear();
            false
        }
        _ => false,
    }
}

/// Brings the heads in line with the connectors: monitors plugged in become heads (the built-in
/// panel first) and those unplugged lose theirs, with their surfaces; then the set plugged in
/// gets its arrangement. A connector without modes yet (a USB-C adapter still reading the EDID)
/// waits for the next change.
fn scan(b: &Rc<RefCell<Backend>>, state: &mut Subline) {
    let (gone, removed, added, updated) = {
        let mut backend = b.borrow_mut();
        let Ok(resources) = backend.drm.resource_handles() else { return };
        let mut connected: Vec<(connector::Handle, connector::Info)> = resources
            .connectors()
            .iter()
            .filter_map(|c| Some((*c, backend.drm.get_connector(*c, true).ok()?)))
            .filter(|(_, info)| info.state() == connector::State::Connected && !info.modes().is_empty())
            .collect();
        connected.sort_by_key(|(_, info)| !screens::is_builtin(info.interface().as_str()));

        let mut gone = Vec::new();
        for i in (0..backend.surfaces.len()).rev() {
            if !connected.iter().any(|(c, _)| *c == backend.surfaces[i].connector) {
                let mut surface = backend.surfaces.remove(i);
                let _ = surface.compositor.clear();
                tracing::info!(name = surface.output.name(), "display unplugged");
                gone.push(surface.output);
            }
        }
        let removed: Vec<String> = backend.connectors.iter().filter(|c| !connected.iter().any(|(h, _)| *h == c.handle)).map(|c| c.name.clone()).collect();
        backend.connectors.retain(|c| connected.iter().any(|(h, _)| *h == c.handle));
        let mut added = Vec::new();
        let mut updated = Vec::new();
        for (handle, info) in &connected {
            if let Some(i) = backend.connectors.iter().position(|c| c.handle == *handle) {
                if backend.connectors[i].probed != info.modes() {
                    let (head, modes) = head_of(&backend, state, *handle, info);
                    backend.connectors[i].modes = modes;
                    backend.connectors[i].probed = info.modes().to_vec();
                    updated.push(head);
                }
                continue;
            }
            let (head, modes) = head_of(&backend, state, *handle, info);
            backend.connectors.push(Connector { handle: *handle, name: head.name.clone(), modes, probed: info.modes().to_vec() });
            added.push(head);
        }
        (gone, removed, added, updated)
    };
    let changed = !removed.is_empty() || !added.is_empty();
    for output in gone {
        state.remove_output(&output, false);
    }
    for name in removed {
        state.head_removed(&name);
    }
    for head in updated {
        state.head_modes_changed(head);
    }
    let rescan = !added.is_empty();
    for head in added {
        state.head_added(head);
    }
    if changed && let Err(err) = state.outputs_plugged() {
        tracing::warn!(%err, "displays");
    }
    // A USB-C display reports its first modes before its link is up; the full list comes later.
    if rescan {
        let b = b.clone();
        let _ = state.loop_handle.insert_source(Timer::from_duration(Duration::from_secs(2)), move |_, _, state| {
            scan(&b, state);
            TimeoutAction::Drop
        });
    }
}

/// A connector as a head: its EDID, its modes (progressive, each size and refresh once) and
/// the drm modes they stand for.
fn head_of(backend: &Backend, state: &Subline, handle: connector::Handle, info: &connector::Info) -> (Head, Vec<control::Mode>) {
    let name = format!("{}-{}", info.interface().as_str(), info.interface_id());
    let builtin = screens::is_builtin(&name);
    let mut drm_modes: Vec<control::Mode> = Vec::new();
    for m in info.modes() {
        if m.flags().contains(control::ModeFlags::INTERLACE) || drm_modes.iter().any(|d| Mode::from(*d) == Mode::from(*m)) {
            continue;
        }
        drm_modes.push(*m);
    }
    if drm_modes.is_empty() {
        drm_modes = info.modes().to_vec();
    }
    let preferred = drm_modes.iter().position(|m| m.mode_type().contains(ModeTypeFlags::PREFERRED)).unwrap_or(0);
    let (w_mm, h_mm) = info.size().unwrap_or((0, 0));
    let (w_mm, h_mm) = screens::real_size_mm(Mode::from(drm_modes[preferred]).size.into(), (w_mm as i32, h_mm as i32));
    let (make, model, serial) = match edid(&backend.drm, handle) {
        Some(e) => e,
        None if builtin => ("subline".into(), "panel".into(), "0".into()),
        None => ("Unknown".into(), "Unknown".into(), String::new()),
    };
    let (scale, transform) = match builtin {
        true => {
            let px = Mode::from(drm_modes[preferred]).size;
            (state.builtin_scale((px.w, px.h), (w_mm, h_mm)).unwrap_or(backend.scale), state.rotation.current.output_transform())
        }
        false => (screens::guess_scale(drm_modes[preferred].size().0 as i32, w_mm), Transform::Normal),
    };
    tracing::info!(name, make, model, serial, modes = drm_modes.len(), preferred = ?drm_modes[preferred].size(), "display connected");
    let head = Head {
        name,
        make,
        model,
        serial,
        size_mm: (w_mm, h_mm),
        modes: drm_modes.iter().map(|m| Mode::from(*m)).collect(),
        preferred,
        builtin,
        scale,
        transform,
        off: false,
    };
    (head, drm_modes)
}

/// Drives a connector in `mode`: a free CRTC and a compositor for it.
fn connect(backend: &mut Backend, connector: &Connector, mode: control::Mode, head: &Head, target: &Target) -> Result<Surface, Box<dyn std::error::Error>> {
    let resources = backend.drm.resource_handles()?;
    let info = backend.drm.get_connector(connector.handle, false)?;
    let used: Vec<crtc::Handle> = backend.surfaces.iter().map(|s| s.crtc).collect();
    let crtc = info
        .encoders()
        .iter()
        .filter_map(|e| backend.drm.get_encoder(*e).ok())
        .flat_map(|e| resources.filter_crtcs(e.possible_crtcs()))
        .find(|c| !used.contains(c))
        .ok_or("no free CRTC")?;
    tracing::info!(name = head.name, ?crtc, mode = ?mode.size(), refresh = mode.vrefresh(), "display");

    let output = Output::new(
        head.name.clone(),
        PhysicalProperties {
            size: head.size_mm.into(),
            subpixel: Subpixel::Unknown,
            make: head.make.clone(),
            model: head.model.clone(),
            serial_number: head.serial.clone(),
        },
    );
    output.change_current_state(Some(Mode::from(mode)), Some(target.transform), Some(Scale::Fractional(target.scale)), None);
    output.set_preferred(head.preferred_mode());

    let drm_surface = backend.drm.create_surface(crtc, mode, &[connector.handle])?;
    let allocator = GbmAllocator::new(backend.gbm.clone(), GbmBufferFlags::RENDERING | GbmBufferFlags::SCANOUT);
    let exporter = GbmFramebufferExporter::new(backend.gbm.clone(), NodeFilter::All);
    let render_formats = backend.renderer.egl_context().dmabuf_render_formats().clone();
    let compositor = DrmCompositor::new(
        &output,
        drm_surface,
        None,
        allocator,
        exporter,
        [Fourcc::Argb8888, Fourcc::Xrgb8888],
        render_formats,
        backend.drm.cursor_size(),
        Some(backend.gbm.clone()),
    )?;
    Ok(Surface { connector: connector.handle, crtc, output, compositor, queued: false, retry: false, blanked: false, turn: None, last_frame: None })
}

/// Turning displays on and off and changing modes, one connector at a time: the others,
/// the panel among them, go on as they were.
struct Outputs(Rc<RefCell<Backend>>);

impl crate::outputs::Backend for Outputs {
    fn enable(&mut self, _state: &mut Subline, head: &Head, target: &Target) -> Result<Output, String> {
        let mut backend = self.0.borrow_mut();
        let connector = backend.connectors.iter().find(|c| c.name == head.name).cloned().ok_or("not connected")?;
        let mode = connector.modes.iter().copied().find(|m| Mode::from(*m) == target.mode).ok_or("no such mode")?;
        let surface = connect(&mut backend, &connector, mode, head, target).map_err(|e| e.to_string())?;
        let output = surface.output.clone();
        backend.surfaces.push(surface);
        Ok(output)
    }

    fn disable(&mut self, _state: &mut Subline, name: &str) {
        let mut backend = self.0.borrow_mut();
        let Some(i) = backend.surfaces.iter().position(|s| s.output.name() == name) else { return };
        let mut surface = backend.surfaces.remove(i);
        let _ = surface.compositor.clear();
    }

    fn set_mode(&mut self, _state: &mut Subline, output: &Output, mode: Mode) -> Result<(), String> {
        let mut guard = self.0.borrow_mut();
        let backend = &mut *guard;
        let name = output.name();
        let drm_mode = backend.connectors.iter().find(|c| c.name == name).and_then(|c| c.modes.iter().copied().find(|m| Mode::from(*m) == mode)).ok_or("no such mode")?;
        let surface = backend.surfaces.iter_mut().find(|s| s.output.name() == name).ok_or("not shown")?;
        surface.compositor.use_mode(drm_mode).map_err(|e| e.to_string())?;
        surface.output.change_current_state(Some(mode), None, None, None);
        tracing::info!(name, mode = ?drm_mode.size(), refresh = drm_mode.vrefresh(), "display mode");
        Ok(())
    }
}

/// Make, model and serial from the connector's EDID: the PNP id, the monitor name (or the product
/// code) and the serial string (or number).
fn edid(drm: &DrmDevice, connector: connector::Handle) -> Option<(String, String, String)> {
    let props = drm.get_properties(connector).ok()?;
    let (handles, values) = props.as_props_and_values();
    let blob = handles.iter().zip(values).find_map(|(h, v)| {
        let info = drm.get_property(*h).ok()?;
        (info.name().to_bytes() == b"EDID").then(|| info.value_type().convert_value(*v).as_blob()).flatten()
    })?;
    parse_edid(&drm.get_property_blob(blob).ok()?)
}

fn parse_edid(data: &[u8]) -> Option<(String, String, String)> {
    if data.len() < 128 || data[..8] != [0, 255, 255, 255, 255, 255, 255, 0] {
        return None;
    }
    let id = u16::from_be_bytes([data[8], data[9]]);
    let make: String = [10, 5, 0].iter().map(|s| (b'A' - 1 + ((id >> s) & 0x1f) as u8) as char).collect();
    let product = u16::from_le_bytes([data[10], data[11]]);
    let number = u32::from_le_bytes([data[12], data[13], data[14], data[15]]);
    let text = |tag: u8| {
        (0..4).map(|i| &data[54 + i * 18..72 + i * 18]).find(|d| d[..3] == [0, 0, 0] && d[3] == tag).map(|d| {
            let s: String = d[5..].iter().take_while(|&&c| c != b'\n').map(|&c| c as char).collect();
            s.trim().to_owned()
        })
    };
    let model = text(0xfc).filter(|s| !s.is_empty()).unwrap_or_else(|| format!("0x{product:04x}"));
    let serial = text(0xff).filter(|s| !s.is_empty()).unwrap_or_else(|| if number != 0 { number.to_string() } else { String::new() });
    Some((make, model, serial))
}

fn render_all(b: &Rc<RefCell<Backend>>, state: &mut Subline) {
    let crtcs: Vec<crtc::Handle> = b.borrow().surfaces.iter().map(|s| s.crtc).collect();
    for crtc in crtcs {
        render(b, state, crtc);
    }
}

/// Queues a frame of one display for its next vblank, whose event draws the next. With nothing
/// new the loop sleeps until `request_redraw`, and the kernel stretches the panel's refresh
/// (idle VFP). The main display moves the animations along; the others only show.
fn render(b: &Rc<RefCell<Backend>>, state: &mut Subline, crtc: crtc::Handle) {
    let mut guard = b.borrow_mut();
    if !guard.drm.is_active() {
        return;
    }
    let Backend { surfaces, renderer, turn_program, .. } = &mut *guard;
    let Some(surface) = surfaces.iter_mut().find(|s| s.crtc == crtc) else { return };
    if surface.queued {
        return;
    }
    if state.power.display_off {
        if !surface.blanked {
            surface.blanked = true;
            if let Err(err) = surface.compositor.clear() {
                tracing::warn!(?err, "screen off");
            }
        }
        return;
    }
    if surface.blanked {
        surface.blanked = false;
        surface.compositor.reset_buffers();
    }
    let main = state.is_primary(&surface.output);
    let Surface { compositor, output, turn, .. } = surface;
    let scale = output.current_scale().fractional_scale();
    let now = std::time::Instant::now();
    if main {
        state.tick_motion();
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
        if let Some(t) = turn.as_mut() {
            t.begin_when(state.windows_settled(), now);
        }
        if turn.as_ref().is_some_and(|t| t.is_done(now)) {
            *turn = None;
        }
        state.rotation.turning = turn.is_some();
    }
    let size = state.space.output_geometry(output).map_or_else(Default::default, |g| g.size);
    let started = std::time::Instant::now();
    let shell = state.output_elements(renderer, output, scale);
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
    surface.queued = queued;
    let output = surface.output.clone();
    state.perf_frame(&output, crate::perf::Presented { render: Some(rendered), submit, elements: elements.len(), queued });
    let gap = surface.last_frame.replace(now).map(|t| now - t);
    tracing::debug!(output = output.name(), elements = elements.len(), build_us = built.as_micros() as u64, render_us = (started.elapsed() - built).as_micros() as u64, gap_ms = gap.map(|g| g.as_millis() as u64), queued, "frame");
    if !main {
        return;
    }
    state.paint.end_frame();

    for window in state.space.elements() {
        window.send_frame(&output, state.start_time.elapsed(), Some(Duration::ZERO), |_, _| Some(output.clone()));
    }
    state.space.refresh();
    state.popups.cleanup();
    let _ = state.display_handle.flush_clients();

    // A spring that moved less than a pixel this frame still has frames to go.
    if !queued && (state.is_animating() || state.rotation.turning) && !surface.retry {
        surface.retry = true;
        drop(guard);
        let b = b.clone();
        let _ = state.loop_handle.insert_source(Timer::from_duration(Duration::from_millis(8)), move |_, _, state| {
            if let Some(surface) = b.borrow_mut().surfaces.iter_mut().find(|s| s.crtc == crtc) {
                surface.retry = false;
            }
            render(&b, state, crtc);
            TimeoutAction::Drop
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_make_model_serial() {
        let mut edid = vec![0, 255, 255, 255, 255, 255, 255, 0];
        // "DEL": D=4, E=5, L=12.
        edid.extend_from_slice(&((4u16 << 10) | (5 << 5) | 12).to_be_bytes());
        edid.extend_from_slice(&0xa0b1u16.to_le_bytes());
        edid.extend_from_slice(&1234u32.to_le_bytes());
        edid.resize(54, 0);
        let mut descriptor = |tag: u8, text: &str| {
            let mut d = vec![0, 0, 0, tag, 0];
            d.extend_from_slice(text.as_bytes());
            d.push(b'\n');
            d.resize(18, b' ');
            d
        };
        let (name, serial) = (descriptor(0xfc, "DELL U2720Q"), descriptor(0xff, "ABC123"));
        edid.extend(name);
        edid.extend(serial);
        edid.resize(128, 0);
        assert_eq!(parse_edid(&edid), Some(("DEL".into(), "DELL U2720Q".into(), "ABC123".into())));
        edid[54 + 3] = 0x10;
        edid[72 + 3] = 0x10;
        assert_eq!(parse_edid(&edid), Some(("DEL".into(), "0xa0b1".into(), "1234".into())));
        assert_eq!(parse_edid(&edid[..100]), None);
    }
}
