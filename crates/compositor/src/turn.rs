//! The rotation animation (11장), as Android does it: the screen as it was and the new layout
//! turn together as one rigid body, each at its own size and never scaled, from where the old one
//! stood on the panel to upright; corners outside the panel are cut off. The old screen fades out
//! early over the new one beneath. Measured from KWin, Android and ChromeOS (2026-10-08): none of
//! them scale the content, and scaling is what made our earlier tries look like a zoom pop.
//! GLES only.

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

/// Android's 90° rotation length; a half turn takes 100 ms more [잠정].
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

// Every pixel of the screen: what the texture, turned by `angle` about the screen's center at
// its own size, shows there.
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
const SETTLE_LIMIT: std::time::Duration = std::time::Duration::from_millis(300);

/// A CSS-style cubic Bézier easing through (0, 0), (x1, y1), (x2, y2), (1, 1), at `x` in 0..1.
fn bezier(x1: f64, y1: f64, x2: f64, y2: f64, x: f64) -> f64 {
    let curve = |a: f64, b: f64, t: f64| 3.0 * a * t * (1.0 - t).powi(2) + 3.0 * b * t * t * (1.0 - t) + t.powi(3);
    let (mut lo, mut hi) = (0.0, 1.0);
    for _ in 0..30 {
        let mid = (lo + hi) / 2.0;
        if curve(x1, x2, mid) < x { lo = mid } else { hi = mid }
    }
    curve(y1, y2, (lo + hi) / 2.0)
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
        Ok(Self { texture, old_size, live: None, from: degrees.to_radians(), captured: Instant::now(), start: None })
    }

    /// Starts the turn once `settled` (every window redrawn at the new size) or the wait is over.
    pub fn begin_when(&mut self, settled: bool, now: Instant) {
        if self.start.is_none() && (settled || now.duration_since(self.captured) > SETTLE_LIMIT) {
            self.start = Some(now);
        }
    }

    /// Time through the turn, 0..1; 0 until it begins.
    fn time(&self, now: Instant) -> f64 {
        let Some(start) = self.start else { return 0.0 };
        let length = QUARTER_TURN + if self.from.abs() > 2.0 { 0.1 } else { 0.0 };
        (now.duration_since(start).as_secs_f64() / length).min(1.0)
    }

    pub fn is_done(&self, now: Instant) -> bool {
        self.time(now) >= 1.0
    }

    /// Draws the new layout (`elements`, for an output of `size` at `scale`) into the live
    /// texture, then returns both layers as they stand now: the capture over the live layout.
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

        let t = self.time(now);
        // Fast at first, a long settle (Android's screen_rotation interpolator).
        let angle = (self.from * (1.0 - bezier(0.2, 0.0, 0.0, 1.0, t))) as f32;
        // Ease-in: the old screen stays nearly whole at first, then goes.
        let old_alpha = 1.0 - bezier(0.57, 0.0, 0.71, 0.43, (t / FADE_BY).min(1.0));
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
        Ok([layer(&self.texture, old, old_alpha), layer(&live, screen, 1.0)])
    }
}
