//! A display's frame on the device: its elements (under a rotation's turn, when one is on) to
//! its CRTC, and the pageflip that shows it.

use std::time::Instant;

use smithay::{
    backend::{
        drm::{VrrSupport, compositor::FrameFlags},
        renderer::element::{Element, Kind},
    },
    output::Output,
    reexports::drm::control::crtc,
};

use super::Udev;
use crate::{
    backend::{Outcome, Rendered},
    gpu::{GpuFrame, GpuStages},
    render::clear,
    rotation::Rotation,
    state::Subline,
};

impl Udev {
    /// The screen off: `output`'s CRTC shows nothing, once.
    pub fn blank(&mut self, output: &Output) {
        if !self.drm.is_active() {
            return;
        }
        let Some(surface) = self.surfaces.iter_mut().find(|s| &s.output == output) else {
            return;
        };
        if !surface.blanked {
            surface.blanked = true;
            if let Err(err) = surface.compositor.clear() {
                tracing::warn!(?err, "screen off");
            }
        }
    }

    /// The frame on its way to `crtc` was shown: whose it was.
    pub fn frame_submitted(&mut self, crtc: crtc::Handle) -> Option<Output> {
        let surface = self.surfaces.iter_mut().find(|s| s.crtc == crtc)?;
        if let Err(err) = surface.compositor.frame_submitted() {
            tracing::warn!(?err, "frame submit");
        }
        Some(surface.output.clone())
    }

    pub fn capture_turn(&mut self, sub: &mut Subline, output: &Output, to: Rotation) {
        let Udev {
            surfaces, renderer, ..
        } = self;
        let Some(surface) = surfaces.iter_mut().find(|s| &s.output == output) else {
            return;
        };
        if let Some(capture) = GpuStages::capture_turn(renderer, sub, output, to) {
            surface.turn = Some(capture);
        }
    }

    /// Queues a frame of `output` for its next vblank. With nothing new it sends nothing, and the
    /// kernel stretches the panel's refresh (idle VFP).
    pub fn render(&mut self, sub: &mut Subline, output: &Output) -> Rendered {
        if !self.drm.is_active() {
            return Rendered::skipped();
        }
        let Udev {
            surfaces,
            renderer,
            stages,
            drm,
            ..
        } = self;
        let Some(surface) = surfaces.iter_mut().find(|s| &s.output == output) else {
            return Rendered::skipped();
        };
        if surface.blanked {
            surface.blanked = false;
            surface.compositor.reset_buffers();
        }
        // Variable refresh follows the settings where the connector can (always, or only while
        // a pen is near its display); the kernel then shows each frame as it is queued, within
        // the panel's range.
        let vrr = sub.vrr_now(output);
        if surface.vrr != Some(vrr) {
            surface.vrr = Some(vrr);
            let made = match surface.compositor.vrr_supported(surface.connector) {
                Ok(VrrSupport::NotSupported) | Err(_) => None,
                Ok(_) => match surface.compositor.use_vrr(vrr) {
                    Ok(()) => Some(vrr),
                    Err(err) => {
                        tracing::warn!(name = output.name(), ?err, "variable refresh");
                        None
                    }
                },
            };
            tracing::info!(name = output.name(), vrr = ?made, "variable refresh");
            crate::outputs::vrr_set(output, made);
        }
        let grade = sub.color.grade(sub.frame);
        surface.color.apply(
            drm,
            &grade,
            sub.color.ramp(output),
            sub.color.is_fading(sub.frame),
            Instant::now(),
        );
        let GpuFrame {
            elements,
            build,
            shading,
            offscreen,
        } = stages.frame(renderer, sub, output, &mut surface.turn);
        let rendering = Instant::now();
        let mut submit = None;
        let mut states = None;
        let mut scanout = Default::default();
        // A client's buffer may scan out on the primary plane in its own format (10-bit video on
        // AMD). While the view moves its planes would change every frame, which on AMD takes two
        // vblanks each: everything is drawn until it rests.
        let flags = match sub.view_moving(output) {
            true => FrameFlags::ALLOW_CURSOR_PLANE_SCANOUT,
            false => FrameFlags::DEFAULT | FrameFlags::ALLOW_PRIMARY_PLANE_SCANOUT_ANY,
        };
        let outcome = match surface
            .compositor
            .render_frame(renderer, &elements, clear(), flags)
        {
            Ok(frame) if !frame.is_empty => {
                scanout = crate::perf::Scanout::of(
                    elements
                        .iter()
                        .filter(|e| e.kind() != Kind::Cursor)
                        .map(|e| e.id()),
                    &frame.states,
                );
                states = Some(offscreen.unwrap_or(frame.states));
                let queueing = Instant::now();
                match surface.compositor.queue_frame(()) {
                    Ok(()) => {
                        surface.proving = None;
                        submit = Some(queueing.elapsed());
                        Outcome::Submitted
                    }
                    Err(err) => {
                        tracing::warn!(?err, "queue frame");
                        surface.compositor.reset_buffers();
                        match surface.proving.take() {
                            Some(proving) => sub.display_unfit(output, proving),
                            None => sub.frame_failed(output),
                        }
                        Outcome::Empty
                    }
                }
            }
            Ok(_) => Outcome::Empty,
            Err(err) => {
                tracing::warn!(?err, "render frame");
                surface.compositor.reset_buffers();
                sub.frame_failed(output);
                Outcome::Empty
            }
        };
        let render = shading + rendering.elapsed() - submit.unwrap_or_default();
        Rendered {
            outcome,
            build,
            render: Some(render),
            submit,
            elements: elements.len(),
            states,
            turning: surface.turn.is_some(),
            scanout,
            feedback: surface.feedback.clone(),
        }
    }
}
