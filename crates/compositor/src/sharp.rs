//! Windows drawn at another size than their own (the overview, a zoom on its way) through a
//! Catmull-Rom filter. The GPU's linear filter blends each pixel's neighbours and softens text
//! even a hair off 1:1; this keeps edges. GLES only (`display.sharp_scaling`); the CPU draws
//! them as they are.

use smithay::{
    backend::renderer::{
        ImportAll, Texture,
        element::{
            Element, Id, Kind, RenderElement, UnderlyingStorage,
            surface::{WaylandSurfaceRenderElement, WaylandSurfaceTexture},
        },
        gles::{
            GlesError, GlesFrame, GlesRenderer, GlesTexProgram, Uniform, UniformName, UniformType,
        },
        utils::{CommitCounter, DamageSet, OpaqueRegions},
    },
    utils::{Buffer, Physical, Point, Rectangle, Scale, Transform, user_data::UserDataMap},
};

use crate::bake::Bake;

/// Nine bilinear reads in place of sixteen texels (the weights of each middle pair folded into
/// one read between them). Its negative lobes can overshoot, so it is clamped to premultiplied.
const SHADER: &str = r#"
#version 100

//_DEFINES_

#if defined(EXTERNAL)
#extension GL_OES_EGL_image_external : require
#endif

precision highp float;
#if defined(EXTERNAL)
uniform samplerExternalOES tex;
#else
uniform sampler2D tex;
#endif

uniform float alpha;
varying vec2 v_coords;
uniform vec2 texel;

#if defined(DEBUG_FLAGS)
uniform float tint;
#endif

void main() {
    vec2 pos = v_coords / texel;
    vec2 c = floor(pos - 0.5) + 0.5;
    vec2 f = pos - c;
    vec2 w0 = f * (-0.5 + f * (1.0 - 0.5 * f));
    vec2 w1 = 1.0 + f * f * (-2.5 + 1.5 * f);
    vec2 w2 = f * (0.5 + f * (2.0 - 1.5 * f));
    vec2 w3 = f * f * (-0.5 + 0.5 * f);
    vec2 w12 = w1 + w2;
    vec2 t0 = (c - 1.0) * texel;
    vec2 t12 = (c + w2 / w12) * texel;
    vec2 t3 = (c + 2.0) * texel;

    vec4 color =
        (texture2D(tex, vec2(t0.x, t0.y)) * w0.x + texture2D(tex, vec2(t12.x, t0.y)) * w12.x + texture2D(tex, vec2(t3.x, t0.y)) * w3.x) * w0.y
        + (texture2D(tex, vec2(t0.x, t12.y)) * w0.x + texture2D(tex, vec2(t12.x, t12.y)) * w12.x + texture2D(tex, vec2(t3.x, t12.y)) * w3.x) * w12.y
        + (texture2D(tex, vec2(t0.x, t3.y)) * w0.x + texture2D(tex, vec2(t12.x, t3.y)) * w12.x + texture2D(tex, vec2(t3.x, t3.y)) * w3.x) * w3.y;

#if defined(NO_ALPHA)
    color = vec4(clamp(color.rgb, 0.0, 1.0), 1.0) * alpha;
#else
    float a = clamp(color.a, 0.0, 1.0);
    color = vec4(clamp(color.rgb, 0.0, a), a) * alpha;
#endif

#if defined(DEBUG_FLAGS)
    if (tint == 1.0)
        color = vec4(0.0, 0.2, 0.0, 0.2) + color * 0.8;
#endif

    gl_FragColor = color;
}
"#;

/// The program, kept on the GL context; None where it did not compile.
struct Program(Option<GlesTexProgram>);

/// Whether `renderer` can draw sharply, compiling the program the first time.
pub fn ready(renderer: &mut GlesRenderer) -> bool {
    if renderer
        .egl_context()
        .user_data()
        .get::<Program>()
        .is_none()
    {
        let program = renderer
            .compile_custom_texture_shader(SHADER, &[UniformName::new("texel", UniformType::_2f)])
            .inspect_err(|err| {
                tracing::warn!(
                    ?err,
                    "sharp scaling: does not compile, windows scale linearly"
                )
            })
            .ok();
        renderer
            .egl_context()
            .user_data()
            .insert_if_missing(|| Program(program));
    }
    renderer
        .egl_context()
        .user_data()
        .get::<Program>()
        .is_some_and(|p| p.0.is_some())
}

/// `draw` with the sharp program as the frame's texture program.
pub fn draw<'a, 'b>(
    frame: &mut GlesFrame<'a, 'b>,
    texel: [f32; 2],
    draw: impl FnOnce(&mut GlesFrame<'a, 'b>) -> Result<(), GlesError>,
) -> Result<(), GlesError> {
    let Some(program) = frame
        .egl_context()
        .user_data()
        .get::<Program>()
        .and_then(|p| p.0.clone())
    else {
        return draw(frame);
    };
    frame.override_default_tex_program(program, vec![Uniform::new("texel", (texel[0], texel[1]))]);
    let drawn = draw(frame);
    frame.clear_tex_program_override();
    drawn
}

/// One texel of `element`'s picture in texture coordinates; None for a solid colour.
pub fn texel<R: ImportAll>(element: &WaylandSurfaceRenderElement<R>) -> Option<[f32; 2]> {
    let WaylandSurfaceTexture::Texture(texture) = element.texture() else {
        return None;
    };
    let size = texture.size();
    (size.w > 0 && size.h > 0).then(|| [1.0 / size.w as f32, 1.0 / size.h as f32])
}

/// `inner` drawn through the sharp filter where the renderer has it. Under its own id, so a
/// window that comes to it or leaves it (a zoom landing at 1:1, the setting turned) is drawn again
/// though nothing else of it changed.
pub struct Sharp<E> {
    inner: E,
    texel: [f32; 2],
    id: Id,
}

const NAMESPACE: usize = 0x5348_4152;

impl<E: Element> Sharp<E> {
    pub fn new(inner: E, texel: [f32; 2]) -> Self {
        let id = inner.id().namespaced(NAMESPACE);
        Self { inner, texel, id }
    }
}

impl<E: Element> Element for Sharp<E> {
    fn id(&self) -> &Id {
        &self.id
    }
    fn current_commit(&self) -> CommitCounter {
        self.inner.current_commit()
    }
    fn location(&self, scale: Scale<f64>) -> Point<i32, Physical> {
        self.inner.location(scale)
    }
    fn src(&self) -> Rectangle<f64, Buffer> {
        self.inner.src()
    }
    fn transform(&self) -> Transform {
        self.inner.transform()
    }
    fn geometry(&self, scale: Scale<f64>) -> Rectangle<i32, Physical> {
        self.inner.geometry(scale)
    }
    fn damage_since(
        &self,
        scale: Scale<f64>,
        commit: Option<CommitCounter>,
    ) -> DamageSet<i32, Physical> {
        self.inner.damage_since(scale, commit)
    }
    fn opaque_regions(&self, scale: Scale<f64>) -> OpaqueRegions<i32, Physical> {
        self.inner.opaque_regions(scale)
    }
    fn alpha(&self) -> f32 {
        self.inner.alpha()
    }
    fn kind(&self) -> Kind {
        self.inner.kind()
    }
}

impl<R: Bake, E: RenderElement<R>> RenderElement<R> for Sharp<E> {
    fn draw(
        &self,
        frame: &mut R::Frame<'_, '_>,
        src: Rectangle<f64, Buffer>,
        dst: Rectangle<i32, Physical>,
        damage: &[Rectangle<i32, Physical>],
        opaque_regions: &[Rectangle<i32, Physical>],
        cache: Option<&UserDataMap>,
    ) -> Result<(), R::Error> {
        R::sharply(frame, self.texel, |frame| {
            self.inner
                .draw(frame, src, dst, damage, opaque_regions, cache)
        })
    }

    fn underlying_storage(&self, renderer: &mut R) -> Option<UnderlyingStorage<'_>> {
        self.inner.underlying_storage(renderer)
    }
}
