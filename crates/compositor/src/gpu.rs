//! A display's frame as the GPU draws it, the same on the device and on a headless GPU: the
//! shell's elements, under a rotation's turn when one is on, through the screen shader when one
//! is on. Clients' dmabufs, for their windows and for screen copies, are offered for the render
//! node that draws them.

use std::time::{Duration, Instant};

use smithay::{
    backend::{
        egl::EGLDevice,
        renderer::{
            ImportDma,
            element::RenderElementStates,
            gles::{GlesRenderer, GlesTexProgram},
        },
    },
    output::Output,
    wayland::dmabuf::{DmabufFeedback, DmabufFeedbackBuilder},
};

use crate::{rotation::Rotation, state::Subline, turn::Turn};

smithay::backend::renderer::element::render_elements! {
    pub GpuElement<=GlesRenderer>;
    Shell = crate::render::OutputElement<GlesRenderer>,
    Turn = smithay::backend::renderer::gles::element::TextureShaderElement,
    Shaded = crate::shader::ShaderElement,
}

/// What every display drawn by one GLES renderer shares: the turn's program and the screen
/// shader's offscreen frames.
pub struct GpuStages {
    turn_program: GlesTexProgram,
    pub shader: crate::shader::ShaderStage,
}

/// A frame's elements and what making them took.
pub struct GpuFrame {
    pub elements: Vec<GpuElement>,
    pub build: Duration,
    /// Drawing the frame offscreen for the screen shader, which counts as rendering.
    pub shading: Duration,
    /// What became of each element when the shader drew them offscreen.
    pub offscreen: Option<RenderElementStates>,
}

impl GpuStages {
    pub fn new(renderer: &mut GlesRenderer) -> Result<Self, Box<dyn std::error::Error>> {
        Ok(Self {
            turn_program: crate::turn::program(renderer)?,
            shader: Default::default(),
        })
    }

    /// `output` as it stands before it turns to `to`, for the turn to start from.
    pub fn capture_turn(
        renderer: &mut GlesRenderer,
        sub: &mut Subline,
        output: &Output,
        to: Rotation,
    ) -> Option<Turn> {
        let scale = output.current_scale().fractional_scale();
        Turn::capture(renderer, sub, output, scale, to)
            .inspect_err(|err| tracing::warn!(?err, "rotation capture"))
            .ok()
    }

    /// `output`'s elements; `turn` is the rotation being animated on it, dropped once done.
    pub fn frame(
        &mut self,
        renderer: &mut GlesRenderer,
        sub: &mut Subline,
        output: &Output,
        turn: &mut Option<Turn>,
    ) -> GpuFrame {
        let scale = output.current_scale().fractional_scale();
        let now = Instant::now();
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
        let size = sub
            .space
            .output_geometry(output)
            .map_or_else(Default::default, |g| g.size);
        let started = Instant::now();
        let shell = sub.output_elements(renderer, output, scale, subline_ipc::Rendition::AsShown);
        let build = started.elapsed();
        let elements: Vec<GpuElement> = match turn
            .as_mut()
            .map(|t| t.elements(renderer, &self.turn_program, size, scale, &shell, now))
        {
            Some(Ok(layers)) => layers.into_iter().map(GpuElement::Turn).collect(),
            Some(Err(err)) => {
                tracing::warn!(?err, "rotation layers");
                *turn = None;
                shell.into_iter().map(GpuElement::Shell).collect()
            }
            None => shell.into_iter().map(GpuElement::Shell).collect(),
        };
        let shading = Instant::now();
        let pass = sub.shader_pass(output, scale);
        let (elements, offscreen) =
            match self.shader.apply(renderer, pass, output, scale, &elements) {
                Some((shaded, states)) => (vec![GpuElement::Shaded(shaded)], Some(states)),
                None => (elements, None),
            };
        if let Some(compiled) = self.shader.compiled.take() {
            sub.shader_compiled(&compiled);
        }
        GpuFrame {
            elements,
            build,
            shading: shading.elapsed(),
            offscreen,
        }
    }
}

/// Clients may hand over buffers they drew on the renderer's GPU. v5, not v6: GTK 4.18 binds v6
/// and crashes without its main_device event.
pub fn dmabuf_global(
    sub: &mut Subline,
    renderer: &GlesRenderer,
) -> Result<(), Box<dyn std::error::Error>> {
    let render_node = EGLDevice::device_for_display(renderer.egl_context().display())?
        .try_get_render_node()?
        .ok_or("no render node")?;
    let feedback =
        DmabufFeedbackBuilder::new(render_node.dev_id(), renderer.dmabuf_formats()).build()?;
    sub.protocols
        .dmabuf
        .create_global_with_filter_and_default_feedback_and_version::<Subline, _>(
            &sub.display_handle,
            &feedback,
            |_| true,
            5,
        );
    sub.captures.dma = crate::capture::dma_constraints(render_node, renderer);
    Ok(())
}

/// What a client drawing a surface on one display is told of buffers: the render node's formats,
/// and, while the surface is on a plane or could be, first the formats the display's planes scan.
#[derive(Clone)]
pub struct Feedback {
    pub render: DmabufFeedback,
    pub scanout: DmabufFeedback,
}

impl Feedback {
    /// For the CRTC of `surface` on the DRM device `device`.
    pub fn for_surface(
        renderer: &GlesRenderer,
        device: libc::dev_t,
        surface: &smithay::backend::drm::DrmSurface,
    ) -> Option<Self> {
        use smithay::{backend::allocator::format::FormatSet, reexports::wayland_protocols::wp::linux_dmabuf::zv1::server::zwp_linux_dmabuf_feedback_v1::TrancheFlags};
        let node = EGLDevice::device_for_display(renderer.egl_context().display())
            .ok()?
            .try_get_render_node()
            .ok()??;
        let formats = renderer.dmabuf_formats();
        let planes = surface.planes();
        let scanned: FormatSet = surface
            .plane_info()
            .formats
            .iter()
            .chain(planes.overlay.iter().flat_map(|p| p.formats.iter()))
            .filter(|f| formats.contains(f))
            .copied()
            .collect();
        let builder = DmabufFeedbackBuilder::new(node.dev_id(), formats);
        let render = builder.clone().build().ok()?;
        let scanout = builder
            .add_preference_tranche(device, TrancheFlags::Scanout, scanned, 3..=6)
            .build()
            .ok()?;
        Some(Self { render, scanout })
    }
}
