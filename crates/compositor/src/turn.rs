//! Rotation animation as Android does it: old capture and new layout turn together, unscaled
//! (scaling looked like a zoom pop), from the old angle to upright. GLES only.

use std::time::Instant;

use smithay::{
    backend::{
        allocator::Fourcc,
        renderer::{
            Bind, Offscreen, Renderer,
            damage::OutputDamageTracker,
            element::{Id, Kind, texture::TextureRenderElement},
            gles::{
                GlesError, GlesRenderer, GlesTexProgram, GlesTexture, Uniform, UniformName,
                UniformType, element::TextureShaderElement,
            },
        },
    },
    output::Output,
    utils::{Logical, Physical, Size, Transform},
};

use crate::{
    motion::{self, Curve, Ease},
    render::clear,
    rotation::Rotation,
    state::Subline,
};

/// Android's 90° rotation length; a half turn takes 100 ms more.
const QUARTER_TURN: f64 = 0.283;
/// The old screen is gone by this fraction of the turn.
const FADE_BY: f64 = 0.45;

const SHADER: &str = r#"
#version 100
//_DEFINES_
precision highp float;
uniform sampler2D tex;
uniform float alpha;
varying vec2 v_coords;
uniform float angle;
uniform vec2 screen;
uniform vec2 tex_size;

void main() {
    vec2 d = v_coords * screen - screen * 0.5;
    float c = cos(angle);
    float s = sin(angle);
    vec2 q = vec2(c * d.x + s * d.y, -s * d.x + c * d.y);
    vec2 uv = (q + tex_size * 0.5) / tex_size;
    if (uv.x < 0.0 || uv.x > 1.0 || uv.y < 0.0 || uv.y > 1.0) {
        gl_FragColor = vec4(0.0);
        return;
    }
    gl_FragColor = texture2D(tex, uv) * alpha;
}
"#;

pub fn program(renderer: &mut GlesRenderer) -> Result<GlesTexProgram, GlesError> {
    renderer.compile_custom_texture_shader(
        SHADER,
        &[
            UniformName::new("angle", UniformType::_1f),
            UniformName::new("screen", UniformType::_2f),
            UniformName::new("tex_size", UniformType::_2f),
        ],
    )
}

pub struct Turn {
    texture: GlesTexture,
    old_size: Size<i32, Physical>,
    /// The new layout, drawn into this each frame; created at the first frame after the turn.
    live: Option<(GlesTexture, Size<i32, Physical>)>,
    /// Where the capture starts, relative to the new upright, in radians.
    from: f64,
    captured: Instant,
    /// When the turn began: once every window has drawn itself at the new size, or after
    /// `SETTLE_LIMIT`, so the new layout is not caught mid-resize.
    start: Option<Instant>,
}

const SETTLE_LIMIT: std::time::Duration = std::time::Duration::from_millis(300);

impl Turn {
    /// Captures the screen as it stands, before the output turns from `state.rotation.current` to `to`.
    pub fn capture(
        renderer: &mut GlesRenderer,
        state: &mut Subline,
        output: &Output,
        scale: f64,
        to: Rotation,
    ) -> Result<Self, GlesError> {
        let mode = output.current_mode().unwrap().size;
        let old_size = output.current_transform().transform_size(mode);
        let elements =
            state.output_elements(renderer, output, scale, subline_ipc::Rendition::AsShown);
        let mut texture: GlesTexture =
            renderer.create_buffer(Fourcc::Abgr8888, (old_size.w, old_size.h).into())?;
        {
            let mut target = renderer.bind(&mut texture)?;
            let mut damage = OutputDamageTracker::new(old_size, scale, Transform::Normal);
            damage
                .render_output(renderer, &mut target, 0, &elements, clear())
                .map_err(|_| GlesError::FramebufferBindingError)?;
        }
        let mut degrees = (state.rotation.current.degrees() - to.degrees()) as f64;
        if degrees > 180.0 {
            degrees -= 360.0;
        } else if degrees <= -180.0 {
            degrees += 360.0;
        }
        Ok(Self {
            texture,
            old_size,
            live: None,
            from: degrees.to_radians(),
            captured: Instant::now(),
            start: None,
        })
    }

    pub fn begin_when(&mut self, settled: bool, now: Instant) {
        if self.start.is_none() && (settled || now.duration_since(self.captured) > SETTLE_LIMIT) {
            self.start = Some(now);
        }
    }

    /// Seconds since it began; 0 until then.
    fn elapsed(&self, now: Instant) -> f64 {
        self.start.map_or(0.0, |start| {
            now.saturating_duration_since(start).as_secs_f64()
        })
    }

    fn length(&self) -> f64 {
        QUARTER_TURN + if self.from.abs() > 2.0 { 0.1 } else { 0.0 }
    }

    pub fn is_done(&self, now: Instant) -> bool {
        motion::timed(self.elapsed(now)) >= self.length()
    }

    /// Draws the new layout into the live texture and returns the capture over it, as they stand now.
    pub fn elements<E>(
        &mut self,
        renderer: &mut GlesRenderer,
        program: &GlesTexProgram,
        size: Size<i32, Logical>,
        scale: f64,
        elements: &[E],
        now: Instant,
    ) -> Result<[TextureShaderElement; 2], GlesError>
    where
        E: smithay::backend::renderer::element::RenderElement<GlesRenderer>,
    {
        let physical = size.to_f64().to_physical(scale).to_i32_round();
        if self.live.as_ref().is_none_or(|l| l.1 != physical) {
            let texture: GlesTexture =
                renderer.create_buffer(Fourcc::Abgr8888, (physical.w, physical.h).into())?;
            self.live = Some((texture, physical));
        }
        let (live, _) = self.live.as_mut().unwrap();
        {
            let mut target = renderer.bind(live)?;
            let mut damage = OutputDamageTracker::new(physical, scale, Transform::Normal);
            damage
                .render_output(renderer, &mut target, 0, elements, clear())
                .map_err(|_| GlesError::FramebufferBindingError)?;
        }
        let live = live.clone();

        let (elapsed, length) = (self.elapsed(now), self.length());
        // Fast at first, a long settle (Android's screen_rotation interpolator).
        let turned = Ease {
            curve: Curve::Bezier([0.2, 0.0, 0.0, 1.0]),
            seconds: length,
        }
        .at(elapsed)
        .0;
        let angle = (self.from * (1.0 - turned)) as f32;
        let old_alpha = 1.0
            - Ease {
                curve: Curve::Bezier([0.57, 0.0, 0.71, 0.43]),
                seconds: length * FADE_BY,
            }
            .at(elapsed)
            .0;
        let screen = physical.to_f64();
        let old = self.old_size.to_f64();
        let layer = |texture: &GlesTexture, tex_size: Size<f64, Physical>, alpha: f64| {
            // A new id each frame: the uniforms change, which damage tracking cannot see.
            let inner = TextureRenderElement::from_static_texture(
                Id::new(),
                renderer.context_id(),
                (0.0, 0.0),
                texture.clone(),
                1,
                Transform::Normal,
                Some(alpha as f32),
                None,
                Some(size),
                None,
                Kind::Unspecified,
            );
            TextureShaderElement::new(
                inner,
                program.clone(),
                vec![
                    Uniform::new("angle", angle),
                    Uniform::new("screen", (screen.w as f32, screen.h as f32)),
                    Uniform::new("tex_size", (tex_size.w as f32, tex_size.h as f32)),
                ],
            )
        };
        Ok([
            layer(&self.texture, old, old_alpha),
            layer(&live, screen, 1.0),
        ])
    }
}
