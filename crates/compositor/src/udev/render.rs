//! A display's frame on the device: its elements (under a rotation's turn, when one is on) to
//! its CRTC, and the pageflip that shows it.

use std::time::Instant;

use smithay::{
    backend::{
        drm::compositor::FrameFlags,
        renderer::gles::GlesRenderer,
    },
    output::Output,
    reexports::drm::control::crtc,
};

use super::Udev;
use crate::{
    backend::{Outcome, Rendered},
    render::CLEAR,
    rotation::Rotation,
    state::Subline,
    turn::Turn,
};

smithay::backend::renderer::element::render_elements! {
    DrmElement<=GlesRenderer>;
    Shell = crate::render::OutputElement<GlesRenderer>,
    Turn = smithay::backend::renderer::gles::element::TextureShaderElement,
    Shaded = crate::shader::ShaderElement,
}

impl Udev {
    /// The frame on its way to `crtc` was shown: whose it was.
    pub fn frame_submitted(&mut self, crtc: crtc::Handle) -> Option<Output> {
        let surface = self.surfaces.iter_mut().find(|s| s.crtc == crtc)?;
        if let Err(err) = surface.compositor.frame_submitted() {
            tracing::warn!(?err, "frame submit");
        }
        Some(surface.output.clone())
    }

    pub fn capture_turn(&mut self, sub: &mut Subline, output: &Output, to: Rotation) {
        let Udev { surfaces, renderer, .. } = self;
        let Some(surface) = surfaces.iter_mut().find(|s| &s.output == output) else { return };
        let scale = output.current_scale().fractional_scale();
        match Turn::capture(renderer, sub, output, scale, to) {
            Ok(capture) => surface.turn = Some(capture),
            Err(err) => tracing::warn!(?err, "rotation capture"),
        }
    }

    /// Queues a frame of `output` for its next vblank. With nothing new it sends nothing, and the
    /// kernel stretches the panel's refresh (idle VFP).
    pub fn render(&mut self, sub: &mut Subline, output: &Output) -> Rendered {
        if !self.drm.is_active() {
            return Rendered::skipped();
        }
        let Udev { surfaces, renderer, turn_program, shader, .. } = self;
        let Some(surface) = surfaces.iter_mut().find(|s| &s.output == output) else { return Rendered::skipped() };
        if sub.power.display_off {
            if !surface.blanked {
                surface.blanked = true;
                if let Err(err) = surface.compositor.clear() {
                    tracing::warn!(?err, "screen off");
                }
            }
            return Rendered::skipped();
        }
        if surface.blanked {
            surface.blanked = false;
            surface.compositor.reset_buffers();
        }
        let scale = output.current_scale().fractional_scale();
        let now = Instant::now();
        let turn = &mut surface.turn;
        // The turn keeps a picture from before; it may show what the lock is to hide.
        if sub.lock_pending() {
            *turn = None;
        }
        if let Some(t) = turn.as_mut() {
            t.begin_when(sub.windows_settled(), now);
        }
        if turn.as_ref().is_some_and(|t| t.is_done(now)) {
            *turn = None;
        }
        let size = sub.space.output_geometry(output).map_or_else(Default::default, |g| g.size);
        let started = Instant::now();
        let shell = sub.output_elements(renderer, output, scale);
        let build = started.elapsed();
        let elements: Vec<DrmElement> = match turn.as_mut().map(|t| t.elements(renderer, turn_program, size, scale, &shell, now)) {
            Some(Ok(layers)) => layers.into_iter().map(DrmElement::Turn).collect(),
            Some(Err(err)) => {
                tracing::warn!(?err, "rotation layers");
                *turn = None;
                shell.into_iter().map(DrmElement::Shell).collect()
            }
            None => shell.into_iter().map(DrmElement::Shell).collect(),
        };
        let rendering = Instant::now();
        let pass = sub.shader_pass(output, scale);
        let (elements, offscreen) = match shader.apply(renderer, pass, output, scale, &elements) {
            Some((shaded, states)) => (vec![DrmElement::Shaded(shaded)], Some(states)),
            None => (elements, None),
        };
        let mut submit = None;
        let mut states = None;
        let outcome = match surface.compositor.render_frame(renderer, &elements, CLEAR, FrameFlags::DEFAULT) {
            Ok(frame) if !frame.is_empty => {
                states = Some(offscreen.unwrap_or(frame.states));
                let queueing = Instant::now();
                match surface.compositor.queue_frame(()) {
                    Ok(()) => {
                        submit = Some(queueing.elapsed());
                        Outcome::Submitted
                    }
                    Err(err) => {
                        tracing::warn!(?err, "queue frame");
                        surface.compositor.reset_buffers();
                        sub.frame_failed(output);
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
        let render = rendering.elapsed() - submit.unwrap_or_default();
        Rendered { outcome, build, render: Some(render), submit, elements: elements.len(), states, turning: surface.turn.is_some() }
    }
}
