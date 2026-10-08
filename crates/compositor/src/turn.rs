//! The rotation animation (11장): the screen as it was, captured just before the turn, rotates
//! from where it stood on the panel to the new upright, shrinks to fit the new shape and fades
//! into the new layout underneath, on a spring. GLES only.

use std::time::Instant;

use smithay::{
    backend::{
        allocator::Fourcc,
        renderer::{
            Bind, Offscreen, Renderer,
            damage::OutputDamageTracker,
            element::{Id, Kind, texture::TextureRenderElement},
            gles::{GlesError, GlesRenderer, GlesTexProgram, GlesTexture, Uniform, UniformName, UniformType, element::TextureShaderElement},
        },
    },
    output::Output,
    utils::{Logical, Physical, Size, Transform},
};

use crate::{gesture::TouchRotation, render::CLEAR, state::Subline};

/// Spring constant of the turn, a little softer than the shell's [잠정].
const OMEGA: f64 = 14.0;

const SHADER: &str = r#"
#version 100
//_DEFINES_
precision highp float;
uniform sampler2D tex;
uniform float alpha;
varying vec2 v_coords;
uniform float angle;
uniform float zoom;
uniform vec2 new_size;
uniform vec2 old_size;

void main() {
    vec2 d = v_coords * new_size - new_size * 0.5;
    float c = cos(angle);
    float s = sin(angle);
    vec2 q = vec2(c * d.x + s * d.y, -s * d.x + c * d.y) / zoom;
    vec2 uv = (q + old_size * 0.5) / old_size;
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
            UniformName::new("zoom", UniformType::_1f),
            UniformName::new("new_size", UniformType::_2f),
            UniformName::new("old_size", UniformType::_2f),
        ],
    )
}

pub struct Turn {
    texture: GlesTexture,
    /// The captured screen's size in pixels, upright as it was.
    old_size: Size<i32, Physical>,
    /// Where the capture starts, relative to the new upright, in radians.
    from: f64,
    start: Instant,
}

impl Turn {
    /// Captures the screen as it stands, before the output turns from `state.touch_rotation` to `to`.
    pub fn capture(
        renderer: &mut GlesRenderer,
        state: &mut Subline,
        output: &Output,
        scale: f64,
        to: TouchRotation,
    ) -> Result<Self, GlesError> {
        let mode = output.current_mode().unwrap().size;
        let old_size = output.current_transform().transform_size(mode);
        let elements = state.render_elements(renderer, scale);
        let mut texture: GlesTexture = renderer.create_buffer(Fourcc::Abgr8888, (old_size.w, old_size.h).into())?;
        {
            let mut target = renderer.bind(&mut texture)?;
            let mut damage = OutputDamageTracker::new(old_size, scale, Transform::Normal);
            damage.render_output(renderer, &mut target, 0, &elements, CLEAR).map_err(|_| GlesError::FramebufferBindingError)?;
        }
        let mut degrees = (state.touch_rotation.degrees() - to.degrees()) as f64;
        if degrees > 180.0 {
            degrees -= 360.0;
        } else if degrees <= -180.0 {
            degrees += 360.0;
        }
        Ok(Self { texture, old_size, from: degrees.to_radians(), start: Instant::now() })
    }

    /// 0 at the start, 1 at rest: a critically damped spring.
    fn progress(&self, now: Instant) -> f64 {
        let t = now.duration_since(self.start).as_secs_f64();
        1.0 - (1.0 + OMEGA * t) * (-OMEGA * t).exp()
    }

    pub fn is_done(&self, now: Instant) -> bool {
        self.progress(now) > 0.995
    }

    /// The capture as it stands now, over an output of `size` (logical) at `scale`.
    pub fn element(
        &self,
        renderer: &GlesRenderer,
        program: &GlesTexProgram,
        size: Size<i32, Logical>,
        scale: f64,
        now: Instant,
    ) -> TextureShaderElement {
        let e = self.progress(now);
        let new_size = size.to_f64().to_physical(scale);
        let old = self.old_size.to_f64();
        let fit = (new_size.w / old.w).min(new_size.h / old.h);
        let zoom = 1.0 + (fit - 1.0) * e;
        let angle = self.from * (1.0 - e);
        // A new id each frame: the uniforms change, which damage tracking cannot see.
        let inner = TextureRenderElement::from_static_texture(
            Id::new(),
            renderer.context_id(),
            (0.0, 0.0),
            self.texture.clone(),
            1,
            Transform::Normal,
            Some((1.0 - e) as f32),
            None,
            Some(size),
            None,
            Kind::Unspecified,
        );
        TextureShaderElement::new(
            inner,
            program.clone(),
            vec![
                Uniform::new("angle", angle as f32),
                Uniform::new("zoom", zoom as f32),
                Uniform::new("new_size", (new_size.w as f32, new_size.h as f32)),
                Uniform::new("old_size", (old.w as f32, old.h as f32)),
            ],
        )
    }
}
