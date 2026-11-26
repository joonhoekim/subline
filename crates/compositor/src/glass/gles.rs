//! Glass on the GPU. For each slot, back to front, the elements behind it are drawn again into a
//! texture around it (at half size when it blurs), blurred down and up again (dual Kawase), then
//! drawn as the panel through its material: bent toward the edge, tinted, lit along the rim, its
//! corners cut. The slot and its fill give way to that picture. A slot behind another is drawn
//! first, so glass shows through glass.

use std::{cell::RefCell, rc::Rc};

use smithay::{
    backend::{
        allocator::Fourcc,
        renderer::{
            Bind, Color32F, Frame, Offscreen, Renderer, Texture,
            element::{Element, Id, Kind, RenderElement, texture::TextureRenderElement},
            gles::{
                GlesError, GlesRenderer, GlesTexProgram, GlesTexture, Uniform, UniformName,
                UniformType,
            },
        },
    },
    utils::{Buffer, Physical, Point, Rectangle, Size, Transform},
};
use subline_look::Material;

use super::GlassSlot;
use crate::render::{ShellElement, clear};

const DOWN: &str = r#"
#version 100
//_DEFINES_
precision highp float;
uniform sampler2D tex;
uniform float alpha;
varying vec2 v_coords;
uniform vec2 halfpixel;
uniform vec2 texel;
uniform float offset;

vec4 at(vec2 uv) {
    return texture2D(tex, clamp(uv, texel * 0.5, 1.0 - texel * 0.5));
}

void main() {
    vec2 d = halfpixel * offset;
    vec4 sum = at(v_coords) * 4.0;
    sum += at(v_coords - d);
    sum += at(v_coords + d);
    sum += at(v_coords + vec2(d.x, -d.y));
    sum += at(v_coords - vec2(d.x, -d.y));
    gl_FragColor = sum / 8.0;
}
"#;

const UP: &str = r#"
#version 100
//_DEFINES_
precision highp float;
uniform sampler2D tex;
uniform float alpha;
varying vec2 v_coords;
uniform vec2 halfpixel;
uniform vec2 texel;
uniform float offset;

vec4 at(vec2 uv) {
    return texture2D(tex, clamp(uv, texel * 0.5, 1.0 - texel * 0.5));
}

void main() {
    vec2 d = halfpixel * offset;
    vec4 sum = at(v_coords + vec2(-d.x * 2.0, 0.0));
    sum += at(v_coords + vec2(-d.x, d.y)) * 2.0;
    sum += at(v_coords + vec2(0.0, d.y * 2.0));
    sum += at(v_coords + vec2(d.x, d.y)) * 2.0;
    sum += at(v_coords + vec2(d.x * 2.0, 0.0));
    sum += at(v_coords + vec2(d.x, -d.y)) * 2.0;
    sum += at(v_coords + vec2(0.0, -d.y * 2.0));
    sum += at(v_coords + vec2(-d.x, -d.y)) * 2.0;
    gl_FragColor = sum / 12.0;
}
"#;

/// `v_coords` runs over the panel's part of the texture behind it, which reaches `margin` past
/// each edge; y goes down. What is bent in comes from within `seen`, the display's part of it.
const MATERIAL: &str = r#"
#version 100
//_DEFINES_
precision highp float;
uniform sampler2D tex;
uniform float alpha;
varying vec2 v_coords;
uniform vec2 size;
uniform vec2 behind;
uniform float margin;
uniform vec4 seen;
uniform float radius;
uniform vec4 clip;
uniform vec4 tint;
uniform float refraction;
uniform float rim;
uniform float liquid;

float box(vec2 p, vec2 b, float r) {
    vec2 q = abs(p) - b + r;
    return length(max(q, 0.0)) + min(max(q.x, q.y), 0.0) - r;
}

void main() {
    vec2 p = v_coords * behind - margin;
    vec2 b = size * 0.5;
    vec2 c = p - b;
    float r = min(radius, min(b.x, b.y));
    float d = box(c, b, r);
    vec2 n = vec2(box(c + vec2(1.0, 0.0), b, r) - box(c - vec2(1.0, 0.0), b, r), box(c + vec2(0.0, 1.0), b, r) - box(c - vec2(0.0, 1.0), b, r));
    n = n / max(length(n), 1e-4);
    float band = max(refraction * 2.5, 1.0);
    float t = clamp(1.0 + d / band, 0.0, 1.0);
    vec2 bent = p + n * refraction * t * t * liquid;
    vec2 texel = 1.0 / behind;
    vec2 from = clamp(bent + margin, seen.xy, seen.zw);
    vec3 under = texture2D(tex, clamp(from / behind, texel * 0.5, 1.0 - texel * 0.5)).rgb;
    vec3 col = tint.rgb + under * (1.0 - tint.a);
    float facing = max(dot(n, normalize(vec2(-0.55, -1.0))), 0.0);
    float edge = 1.0 - smoothstep(0.0, 1.5, -d);
    float glow = rim * (edge * (0.3 + 0.7 * facing) + liquid * 0.22 * t * t * facing);
    col += glow * (1.0 - col * 0.6);
    vec2 inside = clamp(min(p - clip.xy, clip.zw - p) + 0.5, 0.0, 1.0);
    float cover = clamp(0.5 - d, 0.0, 1.0) * inside.x * inside.y;
    gl_FragColor = vec4(col * cover, cover) * alpha;
}
"#;

#[derive(Clone)]
struct Programs {
    down: GlesTexProgram,
    up: GlesTexProgram,
    material: GlesTexProgram,
}

impl Programs {
    fn compile(renderer: &mut GlesRenderer) -> Result<Self, GlesError> {
        let blur = || {
            [
                UniformName::new("halfpixel", UniformType::_2f),
                UniformName::new("texel", UniformType::_2f),
                UniformName::new("offset", UniformType::_1f),
            ]
        };
        let material = [
            UniformName::new("size", UniformType::_2f),
            UniformName::new("behind", UniformType::_2f),
            UniformName::new("margin", UniformType::_1f),
            UniformName::new("seen", UniformType::_4f),
            UniformName::new("radius", UniformType::_1f),
            UniformName::new("clip", UniformType::_4f),
            UniformName::new("tint", UniformType::_4f),
            UniformName::new("refraction", UniformType::_1f),
            UniformName::new("rim", UniformType::_1f),
            UniformName::new("liquid", UniformType::_1f),
        ];
        Ok(Self {
            down: renderer.compile_custom_texture_shader(DOWN, &blur())?,
            up: renderer.compile_custom_texture_shader(UP, &blur())?,
            material: renderer.compile_custom_texture_shader(MATERIAL, &material)?,
        })
    }
}

/// What the renderer keeps for glass: the programs (none if they do not compile) and the
/// textures, handed out again each frame.
struct Gl {
    programs: Option<Programs>,
    free: Vec<GlesTexture>,
    used: Vec<GlesTexture>,
}

/// As many textures as are kept between frames.
const KEPT: usize = 32;

impl Gl {
    fn texture(
        &mut self,
        renderer: &mut GlesRenderer,
        size: Size<i32, Physical>,
    ) -> Result<GlesTexture, GlesError> {
        let texture = match self
            .free
            .iter()
            .position(|t| t.size() == (size.w, size.h).into())
        {
            Some(i) => self.free.swap_remove(i),
            None => renderer.create_buffer(Fourcc::Abgr8888, (size.w, size.h).into())?,
        };
        self.used.push(texture.clone());
        Ok(texture)
    }
}

fn gl(renderer: &mut GlesRenderer) -> Rc<RefCell<Gl>> {
    if let Some(gl) = renderer.egl_context().user_data().get::<Rc<RefCell<Gl>>>() {
        return gl.clone();
    }
    let programs = Programs::compile(renderer)
        .inspect_err(|err| tracing::warn!(?err, "glass: does not compile, drawn plain"))
        .ok();
    let gl = Rc::new(RefCell::new(Gl {
        programs,
        free: Vec::new(),
        used: Vec::new(),
    }));
    renderer
        .egl_context()
        .user_data()
        .insert_if_missing(|| gl.clone());
    gl
}

/// Each slot in `elements` (front first) filled with the glass picture of what is behind it, on
/// the display that shows `view`.
pub fn fill(
    renderer: &mut GlesRenderer,
    elements: &mut Vec<ShellElement<GlesRenderer>>,
    view: Rectangle<i32, Physical>,
) {
    if !elements.iter().any(|e| matches!(e, ShellElement::Glass(_))) {
        return;
    }
    let gl = gl(renderer);
    let mut gl = gl.borrow_mut();
    let gl = &mut *gl;
    gl.free.append(&mut gl.used);
    gl.free.truncate(KEPT);
    let programs = gl.programs.clone();
    for i in (0..elements.len()).rev() {
        let ShellElement::Glass(slot) = &elements[i] else {
            continue;
        };
        let slot = slot.clone();
        let fill = (i + 1 + slot.covers).min(elements.len());
        let drawn = match &programs {
            Some(programs) => draw(renderer, gl, programs, &slot, &elements[fill..], view)
                .inspect_err(|err| tracing::warn!(?err, "glass: drawn plain"))
                .ok(),
            None => None,
        };
        match drawn {
            Some(texture) => {
                // Without `src` the element takes the logical size for the whole of a texture
                // that is in physical pixels, and at a scale over 1 shows only its top left.
                let src = Rectangle::from_size(
                    (slot.geometry.size.w as f64, slot.geometry.size.h as f64).into(),
                );
                let element = TextureRenderElement::from_static_texture(
                    Id::new(),
                    renderer.context_id(),
                    slot.geometry.loc.to_f64(),
                    texture,
                    1,
                    Transform::Normal,
                    Some(slot.alpha),
                    Some(src),
                    Some(slot.rect.size),
                    None,
                    Kind::Unspecified,
                );
                elements.splice(i..fill, [ShellElement::Baked(element)]);
            }
            None => {
                elements.remove(i);
            }
        }
    }
}

/// `r` (physical, relative to the texture's origin) at `1/down` size: its edges out to whole
/// pixels.
fn shrunk(r: Rectangle<i32, Physical>, down: i32) -> Rectangle<i32, Physical> {
    let (x0, y0) = (r.loc.x.div_euclid(down), r.loc.y.div_euclid(down));
    let (x1, y1) = (
        (r.loc.x + r.size.w + down - 1).div_euclid(down),
        (r.loc.y + r.size.h + down - 1).div_euclid(down),
    );
    Rectangle::new((x0, y0).into(), (x1 - x0, y1 - y0).into())
}

/// How many times the blur halves, and how far apart it samples, for a blur `radius` texels wide.
fn kawase(radius: f32) -> (u32, f32) {
    if radius < 0.5 {
        return (0, 0.0);
    }
    let steps = (radius / 1.5).log2().ceil().clamp(1.0, 4.0);
    (
        steps as u32,
        (radius / (1.5 * steps.exp2())).clamp(0.75, 3.0),
    )
}

fn draw(
    renderer: &mut GlesRenderer,
    gl: &mut Gl,
    programs: &Programs,
    slot: &GlassSlot,
    behind: &[ShellElement<GlesRenderer>],
    view: Rectangle<i32, Physical>,
) -> Result<GlesTexture, GlesError> {
    let scale = slot.scale;
    let liquid = slot.glass.material == Material::Liquid;
    let blur = slot.glass.blur * scale as f32;
    let refraction = if liquid {
        slot.glass.refraction * scale as f32
    } else {
        0.0
    };
    let down = if blur >= 4.0 { 2 } else { 1 };
    let margin = (((refraction + blur * 2.0).ceil() as i32 + down - 1) / down) * down;
    let g = slot.geometry;
    let outer = Rectangle::<i32, Physical>::new(
        g.loc - Point::from((margin, margin)),
        g.size + Size::from((2 * margin, 2 * margin)),
    );
    let size = shrunk(Rectangle::from_size(outer.size), down).size;

    let mut back = gl.texture(renderer, size)?;
    {
        let mut target = renderer.bind(&mut back)?;
        let mut frame = renderer.render(&mut target, size, Transform::Normal)?;
        let whole = Rectangle::from_size(size);
        let [r, g, b, a] = clear();
        frame.clear(Color32F::new(r, g, b, a), &[whole])?;
        for element in behind.iter().rev() {
            let at = element.geometry(scale.into());
            let Some(seen) = at.intersection(outer) else {
                continue;
            };
            let dst = shrunk(Rectangle::new(at.loc - outer.loc, at.size), down);
            let Some(mut damage) =
                shrunk(Rectangle::new(seen.loc - outer.loc, seen.size), down).intersection(whole)
            else {
                continue;
            };
            damage.loc -= dst.loc;
            element.draw(&mut frame, element.src(), dst, &[damage], &[], None)?;
        }
        let _ = frame.finish()?;
    }

    let (steps, offset) = kawase(blur / down as f32);
    let mut levels = vec![(back, size)];
    for _ in 0..steps {
        let (from, from_size) = levels.last().cloned().expect("the texture behind");
        let to_size = Size::from(((from_size.w / 2).max(1), (from_size.h / 2).max(1)));
        let mut to = gl.texture(renderer, to_size)?;
        pass(
            renderer,
            &from,
            from_size,
            &mut to,
            to_size,
            &programs.down,
            offset,
        )?;
        levels.push((to, to_size));
    }
    let mut blurred = levels.pop().expect("the texture behind");
    while let Some((_, to_size)) = levels.pop() {
        let mut to = gl.texture(renderer, to_size)?;
        pass(
            renderer,
            &blurred.0,
            blurred.1,
            &mut to,
            to_size,
            &programs.up,
            offset,
        )?;
        blurred = (to, to_size);
    }

    let mut out = gl.texture(renderer, g.size)?;
    {
        let mut target = renderer.bind(&mut out)?;
        let mut frame = renderer.render(&mut target, g.size, Transform::Normal)?;
        let whole = Rectangle::from_size(g.size);
        frame.clear(Color32F::TRANSPARENT, &[whole])?;
        let k = down as f64;
        let src = Rectangle::<f64, Buffer>::new(
            (margin as f64 / k, margin as f64 / k).into(),
            (g.size.w as f64 / k, g.size.h as f64 / k).into(),
        );
        // Where the display ends, the blur smears in what is past it: kept back from there.
        let seen = view.intersection(outer).unwrap_or(g);
        let smear = blur * 2.0;
        let (x0, y0) = (
            (seen.loc.x - outer.loc.x) as f32 + 0.5,
            (seen.loc.y - outer.loc.y) as f32 + 0.5,
        );
        let (x1, y1) = (x0 + seen.size.w as f32 - 1.0, y0 + seen.size.h as f32 - 1.0);
        let inward = |lo: f32, hi: f32, edge_lo: bool, edge_hi: bool| {
            let (lo, hi) = (
                if edge_lo { lo + smear } else { lo },
                if edge_hi { hi - smear } else { hi },
            );
            if lo < hi {
                (lo, hi)
            } else {
                ((lo + hi) / 2.0, (lo + hi) / 2.0)
            }
        };
        let ((x0, x1), (y0, y1)) = (
            inward(
                x0,
                x1,
                seen.loc.x > outer.loc.x,
                seen.loc.x + seen.size.w < outer.loc.x + outer.size.w,
            ),
            inward(
                y0,
                y1,
                seen.loc.y > outer.loc.y,
                seen.loc.y + seen.size.h < outer.loc.y + outer.size.h,
            ),
        );
        let clip = slot.clip.map_or((-1e6, -1e6, 1e6, 1e6), |c| {
            let (x, y) = ((c.loc.x - g.loc.x) as f32, (c.loc.y - g.loc.y) as f32);
            (x, y, x + c.size.w as f32, y + c.size.h as f32)
        });
        let uniforms = [
            Uniform::new("size", (g.size.w as f32, g.size.h as f32)),
            Uniform::new("behind", ((size.w * down) as f32, (size.h * down) as f32)),
            Uniform::new("margin", margin as f32),
            Uniform::new("seen", (x0, y0, x1, y1)),
            Uniform::new("radius", slot.radius),
            Uniform::new("clip", clip),
            Uniform::new(
                "tint",
                (slot.tint[0], slot.tint[1], slot.tint[2], slot.tint[3]),
            ),
            Uniform::new("refraction", refraction),
            Uniform::new("rim", slot.glass.rim),
            Uniform::new("liquid", if liquid { 1.0f32 } else { 0.0 }),
        ];
        frame.render_texture_from_to(
            &blurred.0,
            src,
            whole,
            &[whole],
            &[],
            Transform::Normal,
            1.0,
            Some(&programs.material),
            &uniforms,
        )?;
        let _ = frame.finish()?;
    }
    Ok(out)
}

/// `from` drawn over the whole of `to` through a blur step.
fn pass(
    renderer: &mut GlesRenderer,
    from: &GlesTexture,
    from_size: Size<i32, Physical>,
    to: &mut GlesTexture,
    size: Size<i32, Physical>,
    program: &GlesTexProgram,
    offset: f32,
) -> Result<(), GlesError> {
    let mut target = renderer.bind(to)?;
    let mut frame = renderer.render(&mut target, size, Transform::Normal)?;
    let whole = Rectangle::from_size(size);
    let uniforms = [
        Uniform::new("halfpixel", (0.5 / size.w as f32, 0.5 / size.h as f32)),
        Uniform::new(
            "texel",
            (1.0 / from_size.w as f32, 1.0 / from_size.h as f32),
        ),
        Uniform::new("offset", offset),
    ];
    frame.render_texture_from_to(
        from,
        Rectangle::from_size((from_size.w as f64, from_size.h as f64).into()),
        whole,
        &[whole],
        &[],
        Transform::Normal,
        1.0,
        Some(program),
        &uniforms,
    )?;
    let _ = frame.finish()?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_rectangle_shrinks_out_to_whole_pixels() {
        assert_eq!(
            shrunk(Rectangle::new((3, -3).into(), (5, 4).into()), 2),
            Rectangle::new((1, -2).into(), (3, 3).into())
        );
        assert_eq!(
            shrunk(Rectangle::new((2, 4).into(), (6, 2).into()), 1),
            Rectangle::new((2, 4).into(), (6, 2).into())
        );
    }

    #[test]
    fn a_wider_blur_halves_more_often() {
        assert_eq!(kawase(0.2).0, 0);
        let (small, large) = (kawase(3.0), kawase(30.0));
        assert!(small.0 >= 1 && large.0 > small.0 && large.0 <= 4);
    }
}
