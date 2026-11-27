//! Connectors: which are connected, what each is (its EDID and modes), and driving one with a
//! CRTC.

use std::time::Duration;

use smithay::{
    backend::{
        allocator::{
            Fourcc, Modifier,
            format::FormatSet,
            gbm::{GbmAllocator, GbmBufferFlags},
        },
        drm::{
            DrmDevice, DrmDeviceFd,
            compositor::DrmCompositor,
            exporter::gbm::{GbmFramebufferExporter, NodeFilter},
        },
    },
    output::{Mode, Output},
    reexports::{
        calloop::timer::{TimeoutAction, Timer},
        drm::control::{self, Device as _, ModeTypeFlags, connector, crtc},
    },
    utils::Transform,
};

use super::Udev;
use crate::{
    backend::make_output,
    displays,
    outputs::{Head, HeadTarget, Proving},
    state::{State, Subline},
    turn::Turn,
};

pub type Compositor =
    DrmCompositor<GbmAllocator<DrmDeviceFd>, GbmFramebufferExporter<DrmDeviceFd>, (), DrmDeviceFd>;

/// A connected connector and the drm modes its head's modes stand for.
#[derive(Clone)]
pub struct Connector {
    handle: connector::Handle,
    name: String,
    modes: Vec<control::Mode>,
    probed: Vec<control::Mode>,
}

/// One display: a connector driven by a CRTC.
pub struct Surface {
    pub connector: connector::Handle,
    pub crtc: crtc::Handle,
    pub output: Output,
    pub compositor: Compositor,
    /// The screen is off (DPMS); the next frame after it comes back is drawn whole.
    pub blanked: bool,
    pub turn: Option<Turn>,
    pub color: crate::color::drm::Crtc,
    pub feedback: Option<crate::gpu::Feedback>,
    /// A mode set and not yet shown: the kernel's test can pass with a buffer the frames do not
    /// use, so the first frame is what says it fits.
    pub proving: Option<Proving>,
    /// The leaner layout it is drawn in, the one gbm picks not fitting: 0 none, n `LEAN[n - 1]`.
    pub lean: usize,
    /// What `display.vrr` was when it was last put to the CRTC; none since the compositor was made.
    pub vrr: Option<bool>,
}

impl Surface {
    /// The session is back: what the CRTC shows is not known.
    pub fn reset(&mut self) {
        if let Err(err) = self.compositor.reset_state() {
            tracing::warn!(?err, "drm reset");
        }
        self.color.forget();
    }
}

/// Brings the heads in line with the connectors: monitors plugged in become heads (the built-in
/// panel first) and those unplugged lose theirs, with their surfaces; then the set plugged in
/// gets its arrangement. A connector without modes yet (a USB-C adapter still reading the EDID)
/// waits for the next change.
pub fn scan(state: &mut State) {
    let (gone, removed, added, updated) = {
        let State { backend, sub } = state;
        let crate::backend::Backend::Udev(backend) = backend else {
            return;
        };
        let state = &*sub;
        let Ok(resources) = backend.drm.resource_handles() else {
            return;
        };
        let mut connected: Vec<(connector::Handle, connector::Info)> = resources
            .connectors()
            .iter()
            .filter_map(|c| Some((*c, backend.drm.get_connector(*c, true).ok()?)))
            .filter(|(_, info)| {
                info.state() == connector::State::Connected && !info.modes().is_empty()
            })
            .collect();
        connected.sort_by_key(|(_, info)| {
            !displays::is_builtin(&format!(
                "{}-{}",
                info.interface().as_str(),
                info.interface_id()
            ))
        });

        let mut gone = Vec::new();
        for i in (0..backend.surfaces.len()).rev() {
            if !connected
                .iter()
                .any(|(c, _)| *c == backend.surfaces[i].connector)
            {
                let mut surface = backend.surfaces.remove(i);
                let _ = surface.compositor.clear();
                backend.stages.shader.forget(&surface.output);
                tracing::info!(name = surface.output.name(), "display unplugged");
                gone.push(surface.output);
            }
        }
        let removed: Vec<String> = backend
            .connectors
            .iter()
            .filter(|c| !connected.iter().any(|(h, _)| *h == c.handle))
            .map(|c| c.name.clone())
            .collect();
        backend
            .connectors
            .retain(|c| connected.iter().any(|(h, _)| *h == c.handle));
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
            backend.connectors.push(Connector {
                handle: *handle,
                name: head.name.clone(),
                modes,
                probed: info.modes().to_vec(),
            });
            added.push(head);
        }
        (gone, removed, added, updated)
    };
    let changed = !removed.is_empty() || !added.is_empty();
    let fewer = !gone.is_empty();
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
    if fewer {
        state.backend.retile();
    }
    // A USB-C display reports its first modes before its link is up; the full list comes later.
    if rescan {
        let _ = state.loop_handle.insert_source(
            Timer::from_duration(Duration::from_secs(2)),
            |_, _, state| {
                scan(state);
                TimeoutAction::Drop
            },
        );
    }
}

/// A connector as a head: its EDID, its modes (progressive, each size and refresh once) and
/// the drm modes they stand for.
fn head_of(
    backend: &Udev,
    state: &Subline,
    handle: connector::Handle,
    info: &connector::Info,
) -> (Head, Vec<control::Mode>) {
    let name = format!("{}-{}", info.interface().as_str(), info.interface_id());
    let builtin = displays::is_builtin(&name);
    let mut drm_modes: Vec<control::Mode> = Vec::new();
    for m in info.modes() {
        if m.flags().contains(control::ModeFlags::INTERLACE)
            || drm_modes.iter().any(|d| Mode::from(*d) == Mode::from(*m))
        {
            continue;
        }
        drm_modes.push(*m);
    }
    if drm_modes.is_empty() {
        drm_modes = info.modes().to_vec();
    }
    let preferred = drm_modes
        .iter()
        .position(|m| m.mode_type().contains(ModeTypeFlags::PREFERRED))
        .unwrap_or(0);
    let (w_mm, h_mm) = info.size().unwrap_or((0, 0));
    let (w_mm, h_mm) = displays::real_size_mm(
        Mode::from(drm_modes[preferred]).size.into(),
        (w_mm as i32, h_mm as i32),
    );
    let (make, model, serial) = match edid(&backend.drm, handle) {
        Some(e) => e,
        None if builtin => ("subline".into(), "panel".into(), "0".into()),
        None => ("Unknown".into(), "Unknown".into(), String::new()),
    };
    let (scale, transform) = match builtin {
        true => {
            let px = Mode::from(drm_modes[preferred]).size;
            (
                state
                    .builtin_scale((px.w, px.h), (w_mm, h_mm))
                    .unwrap_or(backend.scale),
                crate::transform::rotation_transform(state.rotation.current),
            )
        }
        false => (
            displays::guess_scale(drm_modes[preferred].size().0 as i32, w_mm),
            Transform::Normal,
        ),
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
        place: blob(&backend.drm, handle, b"PATH").and_then(|path| mst_place(&path)),
    };
    (head, drm_modes)
}

/// Drives a connector in `mode`: a free CRTC and a compositor for it.
fn connect(
    backend: &mut Udev,
    connector: &Connector,
    mode: control::Mode,
    head: &Head,
    target: &HeadTarget,
) -> Result<Surface, Box<dyn std::error::Error>> {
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

    let output = make_output(head, target);
    let (compositor, feedback, lean) =
        compositor(backend, crtc, connector.handle, mode, &output, 0)?;
    let color = crate::color::drm::Crtc::new(&backend.drm, crtc);
    let proving = Some(Proving {
        mode: Mode::from(mode),
        before: None,
    });
    Ok(Surface {
        connector: connector.handle,
        crtc,
        output,
        compositor,
        blanked: false,
        turn: None,
        color,
        feedback,
        proving,
        lean,
        vrr: None,
    })
}

/// Leaner layouts than the one gbm picks, in the order a display falls back to them: they take
/// less display buffer (i915 gen9 parts one out among its pipes by their widths, and beside a 4K
/// monitor a 4K panel's compressed Y-tiled plane gets too little), X-tiled still drawn quicker
/// than linear. One the GPU does not list is passed over.
const LEAN: [Modifier; 2] = [Modifier::I915_x_tiled, Modifier::Linear];

/// A compositor driving `crtc` in `mode` in the leanest layout it needs, from `lean` on (0: the
/// one gbm picks, n: `LEAN[n - 1]`), and that layout.
fn compositor(
    backend: &mut Udev,
    crtc: crtc::Handle,
    connector: connector::Handle,
    mode: control::Mode,
    output: &Output,
    lean: usize,
) -> Result<(Compositor, Option<crate::gpu::Feedback>, usize), Box<dyn std::error::Error>> {
    let render_formats = backend
        .renderer
        .egl_context()
        .dmabuf_render_formats()
        .clone();
    let mut tries: Vec<(FormatSet, usize)> = Vec::new();
    if lean == 0 {
        tries.push((render_formats.clone(), 0));
    }
    for (i, modifier) in LEAN.iter().enumerate().filter(|(i, _)| i + 1 >= lean) {
        let only: FormatSet = render_formats
            .iter()
            .filter(|f| f.modifier == *modifier)
            .copied()
            .collect();
        if only.iter().next().is_some() {
            tries.push((only, i + 1));
        }
    }
    let last = tries.len().checked_sub(1).ok_or("no formats to try")?;
    for (i, (formats, lean)) in tries.into_iter().enumerate() {
        let drm_surface = backend.drm.create_surface(crtc, mode, &[connector])?;
        let feedback = crate::gpu::Feedback::for_surface(
            &backend.renderer,
            backend.drm.device_id(),
            &drm_surface,
        );
        let allocator = GbmAllocator::new(
            backend.gbm.clone(),
            GbmBufferFlags::RENDERING | GbmBufferFlags::SCANOUT,
        );
        let exporter = GbmFramebufferExporter::new(backend.gbm.clone(), NodeFilter::All);
        match DrmCompositor::new(
            output,
            drm_surface,
            None,
            allocator,
            exporter,
            [Fourcc::Argb8888, Fourcc::Xrgb8888],
            formats,
            backend.drm.cursor_size(),
            Some(backend.gbm.clone()),
        ) {
            Ok(compositor) => {
                if lean > 0 {
                    tracing::warn!(name = output.name(), mode = ?mode.size(), layout = ?LEAN[lean - 1], "display drawn in leaner buffers: the ones gbm picks do not fit");
                }
                return Ok((compositor, feedback, lean));
            }
            Err(err) if i == last => return Err(err.into()),
            Err(err) => {
                tracing::info!(name = output.name(), mode = ?mode.size(), %err, "display: buffers failed; a leaner layout next")
            }
        }
    }
    unreachable!()
}

/// Turning displays on and off and changing modes, one connector at a time: the others,
/// the panel among them, go on as they were.
impl Udev {
    pub fn enable(&mut self, head: &Head, target: &HeadTarget) -> Result<Output, String> {
        let connector = self
            .connectors
            .iter()
            .find(|c| c.name == head.name)
            .cloned()
            .ok_or("not connected")?;
        let mode = connector
            .modes
            .iter()
            .copied()
            .find(|m| Mode::from(*m) == target.mode)
            .ok_or("no such mode")?;
        let surface = connect(self, &connector, mode, head, target).map_err(|e| e.to_string())?;
        let output = surface.output.clone();
        self.surfaces.push(surface);
        Ok(output)
    }

    pub fn color_hardware(&self, output: &Output) -> crate::color::Hardware {
        self.surfaces
            .iter()
            .find(|s| &s.output == output)
            .map_or_else(Default::default, |s| s.color.hardware())
    }

    pub fn disable(&mut self, name: &str) {
        let Some(i) = self.surfaces.iter().position(|s| s.output.name() == name) else {
            return;
        };
        let mut surface = self.surfaces.remove(i);
        let _ = surface.compositor.clear();
        self.stages.shader.forget(&surface.output);
    }

    /// A display draws in the next leaner layout from its next frame, its CRTC left lit (its first
    /// frame failed, on trial again then, or another display wants its share of the display
    /// buffer); false if it has none leaner left.
    pub fn redo_lean(&mut self, output: &Output, proving: Option<Proving>) -> bool {
        let gbm = self.gbm.clone();
        let formats = self.renderer.egl_context().dmabuf_render_formats().clone();
        let Some(surface) = self.surfaces.iter_mut().find(|s| &s.output == output) else {
            return false;
        };
        for lean in surface.lean + 1..=LEAN.len() {
            let modifier = LEAN[lean - 1];
            for code in [Fourcc::Argb8888, Fourcc::Xrgb8888] {
                if !formats
                    .iter()
                    .any(|f| f.code == code && f.modifier == modifier)
                {
                    continue;
                }
                let allocator = GbmAllocator::new(
                    gbm.clone(),
                    GbmBufferFlags::RENDERING | GbmBufferFlags::SCANOUT,
                );
                if surface
                    .compositor
                    .set_format(allocator, code, [modifier])
                    .is_ok()
                {
                    surface.lean = lean;
                    surface.proving = proving;
                    tracing::warn!(name = output.name(), layout = ?modifier, "display drawn in leaner buffers from now");
                    return true;
                }
            }
        }
        tracing::warn!(name = output.name(), "display: no leaner layout left");
        false
    }

    /// Displays in a leaner layout go back to the one gbm picks, their CRTCs lit; on trial, so
    /// one whose first frame fails turns lean again. For when a display went away and left the
    /// display buffer to them.
    pub fn retile(&mut self) {
        let gbm = self.gbm.clone();
        let formats = self.renderer.egl_context().dmabuf_render_formats().clone();
        for surface in self.surfaces.iter_mut().filter(|s| s.lean > 0) {
            let mode = Mode::from(surface.compositor.pending_mode());
            for code in [Fourcc::Argb8888, Fourcc::Xrgb8888] {
                let modifiers: Vec<Modifier> = formats
                    .iter()
                    .filter(|f| f.code == code)
                    .map(|f| f.modifier)
                    .collect();
                let allocator = GbmAllocator::new(
                    gbm.clone(),
                    GbmBufferFlags::RENDERING | GbmBufferFlags::SCANOUT,
                );
                if surface
                    .compositor
                    .set_format(allocator, code, modifiers)
                    .is_ok()
                {
                    surface.lean = 0;
                    surface.proving = Some(Proving {
                        mode,
                        before: Some(mode),
                    });
                    tracing::info!(
                        name = surface.output.name(),
                        "display drawn in the buffers gbm picks again"
                    );
                    break;
                }
            }
        }
    }

    pub fn set_mode(&mut self, output: &Output, mode: Mode) -> Result<(), String> {
        let name = output.name();
        let drm_mode = self
            .connectors
            .iter()
            .find(|c| c.name == name)
            .and_then(|c| c.modes.iter().copied().find(|m| Mode::from(*m) == mode))
            .ok_or("no such mode")?;
        let i = self
            .surfaces
            .iter()
            .position(|s| s.output.name() == name)
            .ok_or("not shown")?;
        let old = self.surfaces[i].compositor.pending_mode();
        if drm_mode == old {
            return Ok(());
        }
        // `use_mode` tests with a linear dumb buffer, which can fit where the frames' buffers do
        // not; a compositor made anew tests with those. Its plane is free once the old one is gone.
        let Surface {
            connector,
            crtc,
            output: shown,
            compositor: before,
            turn,
            mut color,
            ..
        } = self.surfaces.remove(i);
        drop(before);
        color.forget();
        let (result, made) = match compositor(self, crtc, connector, drm_mode, &shown, 0) {
            Ok(made) => (Ok(()), Some(made)),
            Err(err) => (
                Err(err.to_string()),
                compositor(self, crtc, connector, old, &shown, 0).ok(),
            ),
        };
        let Some((compositor, feedback, lean)) = made else {
            tracing::error!(
                name,
                "display lost: neither its new mode nor the one before came back"
            );
            return Err(format!(
                "{}; the mode before failed too",
                result.err().unwrap_or_default()
            ));
        };
        let proving = result.is_ok().then_some(Proving {
            mode,
            before: Some(Mode::from(old)),
        });
        self.surfaces.insert(
            i,
            Surface {
                connector,
                crtc,
                output: shown,
                compositor,
                blanked: false,
                turn,
                color,
                feedback,
                proving,
                lean,
                vrr: None,
            },
        );
        if result.is_ok() {
            output.change_current_state(Some(mode), None, None, None);
            tracing::info!(name, mode = ?drm_mode.size(), refresh = drm_mode.vrefresh(), "display mode");
        }
        result
    }
}

/// Make, model and serial from the connector's EDID: the PNP id, the monitor name (or the product
/// code) and the serial string (or number).
fn edid(drm: &DrmDevice, connector: connector::Handle) -> Option<(String, String, String)> {
    parse_edid(&blob(drm, connector, b"EDID")?)
}

/// A connector's blob property `name`.
fn blob(drm: &DrmDevice, connector: connector::Handle, name: &[u8]) -> Option<Vec<u8>> {
    let props = drm.get_properties(connector).ok()?;
    let (handles, values) = props.as_props_and_values();
    let blob = handles.iter().zip(values).find_map(|(h, v)| {
        let info = drm.get_property(*h).ok()?;
        (info.name().to_bytes() == name)
            .then(|| info.value_type().convert_value(*v).as_blob())
            .flatten()
    })?;
    drm.get_property_blob(blob).ok()
}

/// An MST connector's place from its PATH (`mst:<root connector id>-<port>-<port>…`): the
/// ports only, as the root's id is the kernel's object number, not where the hub is plugged.
fn mst_place(path: &[u8]) -> Option<String> {
    let path = std::str::from_utf8(path).ok()?.trim_end_matches('\0');
    let (_, ports) = path.strip_prefix("mst:")?.split_once('-')?;
    (!ports.is_empty()).then(|| format!("mst-{ports}"))
}

fn parse_edid(data: &[u8]) -> Option<(String, String, String)> {
    if data.len() < 128 || data[..8] != [0, 255, 255, 255, 255, 255, 255, 0] {
        return None;
    }
    let id = u16::from_be_bytes([data[8], data[9]]);
    let make: String = [10, 5, 0]
        .iter()
        .map(|s| (b'A' - 1 + ((id >> s) & 0x1f) as u8) as char)
        .collect();
    let product = u16::from_le_bytes([data[10], data[11]]);
    let number = u32::from_le_bytes([data[12], data[13], data[14], data[15]]);
    let text = |tag: u8| {
        (0..4)
            .map(|i| &data[54 + i * 18..72 + i * 18])
            .find(|d| d[..3] == [0, 0, 0] && d[3] == tag)
            .map(|d| {
                let s: String = d[5..]
                    .iter()
                    .take_while(|&&c| c != b'\n' && c != 0)
                    .filter(|c| c.is_ascii_graphic() || **c == b' ')
                    .map(|&c| c as char)
                    .collect();
                s.trim().to_owned()
            })
    };
    let model = text(0xfc)
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| format!("0x{product:04x}"));
    let serial = text(0xff).filter(|s| !s.is_empty()).unwrap_or_else(|| {
        if number != 0 {
            number.to_string()
        } else {
            String::new()
        }
    });
    Some((make, model, serial))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_mst_place_is_its_ports() {
        assert_eq!(mst_place(b"mst:38-8\0").as_deref(), Some("mst-8"));
        assert_eq!(mst_place(b"mst:115-1-2").as_deref(), Some("mst-1-2"));
        assert_eq!(mst_place(b"mst:38"), None);
        assert_eq!(mst_place(b"other"), None);
    }

    #[test]
    fn reads_make_model_serial() {
        let mut edid = vec![0, 255, 255, 255, 255, 255, 255, 0];
        // "DEL": D=4, E=5, L=12.
        edid.extend_from_slice(&((4u16 << 10) | (5 << 5) | 12).to_be_bytes());
        edid.extend_from_slice(&0xa0b1u16.to_le_bytes());
        edid.extend_from_slice(&1234u32.to_le_bytes());
        edid.resize(54, 0);
        let descriptor = |tag: u8, text: &str| {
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
        assert_eq!(
            parse_edid(&edid),
            Some(("DEL".into(), "DELL U2720Q".into(), "ABC123".into()))
        );
        edid[54 + 3] = 0x10;
        edid[72 + 3] = 0x10;
        assert_eq!(
            parse_edid(&edid),
            Some(("DEL".into(), "0xa0b1".into(), "1234".into()))
        );
        assert_eq!(parse_edid(&edid[..100]), None);
        // a Realtek MST hub fills its name with NULs: none may reach wl_output
        edid[54 + 3] = 0xfc;
        edid[54 + 5..72].fill(0);
        assert_eq!(parse_edid(&edid).map(|e| e.1), Some("0xa0b1".into()));
    }
}
