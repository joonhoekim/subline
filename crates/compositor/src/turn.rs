//! The rotation animation (11장): the screen turns as one sheet. Its frame rotates from where it
//! stood on the panel to the new upright while its shape goes from the old proportions to the new;
//! inside it the screen as it was (captured just before the turn) fades into the new layout, drawn
//! into a texture each frame. On a spring. GLES only.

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

/// Spring constant of the turn, softer than the shell's [잠정].
const OMEGA: f64 = 11.0;

const SHADER: &str = r#"
#version 100
//_DEFINES_
precision highp float;
uniform sampler2D tex;
uniform float alpha;
varying vec2 v_coords;
uniform float angle;
uniform vec2 screen;
uniform vec2 sheet;
uniform vec2 tex_size;

// Every pixel of the screen: where it falls on the turning sheet, and what the texture shows
// there, scaled to cover the sheet without stretching.
void main() {
    vec2 d = v_coords * screen - screen * 0.5;
    float c = cos(angle);
    float s = sin(angle);
    vec2 q = vec2(c * d.x + s * d.y, -s * d.x + c * d.y);
    if (abs(q.x) > sheet.x * 0.5 || abs(q.y) > sheet.y * 0.5) {
        gl_FragColor = vec4(0.0);
        return;
    }
    float cover = max(sheet.x / tex_size.x, sheet.y / tex_size.y);
    vec2 uv = (q / cover + tex_size * 0.5) / tex_size;
    gl_FragColor = texture2D(tex, uv) * alpha;
}
"#;

pub fn program(renderer: &mut GlesRenderer) -> Result<GlesTexProgram, GlesError> {
    renderer.compile_custom_texture_shader(
        SHADER,
        &[
            UniformName::new("angle", UniformType::_1f),
            UniformName::new("screen", UniformType::_2f),
            UniformName::new("sheet", UniformType::_2f),
            UniformName::new("tex_size", UniformType::_2f),
        ],
    )
}

pub struct Turn {
    texture: GlesTexture,
    /// The captured screen's size in pixels, upright as it was.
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

/// The longest the turn waits for windows to redraw at the new size [잠정].
const SETTLE_LIMIT: std::time::Duration = std::time::Duration::from_millis(400);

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
        Ok(Self { texture, old_size, live: None, from: degrees.to_radians(), captured: Instant::now(), start: None })
    }

    /// Starts the turn once `settled` (every window redrawn at the new size) or the wait is over.
    pub fn begin_when(&mut self, settled: bool, now: Instant) {
        if self.start.is_none() && (settled || now.duration_since(self.captured) > SETTLE_LIMIT) {
            self.start = Some(now);
        }
    }

    /// 0 until it begins, 1 at rest: a critically damped spring.
    fn progress(&self, now: Instant) -> f64 {
        let Some(start) = self.start else { return 0.0 };
        let t = now.duration_since(start).as_secs_f64();
        1.0 - (1.0 + OMEGA * t) * (-OMEGA * t).exp()
    }

    pub fn is_done(&self, now: Instant) -> bool {
        self.progress(now) > 0.995
    }

    /// Draws the new layout (`elements`, for an output of `size` at `scale`) into the sheet's live
    /// texture, then returns the sheet as it stands now: the capture over the live layout.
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
            let texture: GlesTexture = renderer.create_buffer(Fourcc::Abgr8888, (physical.w, physical.h).into())?;
            self.live = Some((texture, physical));
        }
        let (live, _) = self.live.as_mut().unwrap();
        {
            let mut target = renderer.bind(live)?;
            let mut damage = OutputDamageTracker::new(physical, scale, Transform::Normal);
            damage.render_output(renderer, &mut target, 0, elements, CLEAR).map_err(|_| GlesError::FramebufferBindingError)?;
        }
        let live = live.clone();

        let e = self.progress(now);
        let screen = physical.to_f64();
        // At the start the sheet is the old screen, turned as it stood; at rest, the new one.
        let old = self.old_size.to_f64();
        let mut sheet = (old.w + (screen.w - old.w) * e, old.h + (screen.h - old.h) * e);
        let angle = self.from * (1.0 - e);
        // Turned, the sheet's bounding box grows; it shrinks to stay inside the panel, as on an
        // iPad (black corners mid-turn), and is full size at both ends.
        let (cos, sin) = (angle.cos().abs(), angle.sin().abs());
        let bounds = (sheet.0 * cos + sheet.1 * sin, sheet.0 * sin + sheet.1 * cos);
        let fit = (screen.w / bounds.0).min(screen.h / bounds.1).min(1.0);
        sheet = (sheet.0 * fit, sheet.1 * fit);
        let angle = angle as f32;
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
                    Uniform::new("sheet", (sheet.0 as f32, sheet.1 as f32)),
                    Uniform::new("tex_size", (tex_size.w as f32, tex_size.h as f32)),
                ],
            )
        };
        Ok([layer(&self.texture, old, 1.0 - e), layer(&live, screen, 1.0)])
    }
}
