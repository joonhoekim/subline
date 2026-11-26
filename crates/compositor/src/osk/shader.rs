//! A keyboard skin's shaders: `background`, a pixel shader that paints the panel behind the keys,
//! and `keys`, a texture shader the keys' and labels' pictures are drawn through. They take what
//! a screen shader takes, across the keyboard, and a few things of the keyboard's own. GLES only:
//! where a renderer has no shaders, or one does not compile, the keyboard is drawn as the skin
//! has it without them.

use std::{cell::RefCell, collections::HashMap, sync::Arc};

use smithay::{
    backend::renderer::{
        element::{Element, Id, Kind, RenderElement, UnderlyingStorage},
        gles::{
            GlesError, GlesFrame, GlesPixelProgram, GlesRenderer, GlesTexProgram, Uniform,
            UniformName, UniformType,
        },
        utils::{CommitCounter, DamageSet, OpaqueRegions},
    },
    utils::{Buffer, Physical, Point, Rectangle, Scale, Size, Transform, user_data::UserDataMap},
};

use crate::{bake::Bake, user_shader::Prepared};

/// As many presses as a keyboard shader is told of.
pub const PRESSES: usize = 32;
/// As many keys under fingers.
pub const PRESSED: usize = 8;

/// A shader of the skin, prepared, under the key its program is kept by.
#[derive(Debug, Clone)]
pub struct Shader {
    pub key: u64,
    pub prepared: Arc<Prepared>,
}

impl Shader {
    pub fn new(mut prepared: Prepared, texture: bool) -> Self {
        use std::hash::{Hash, Hasher};
        // `v_texcoord` is y up as a screen shader has it; the keyboard's pictures are not kept
        // upside down as the screen's frame is, so what reads them reads them turned back.
        if texture {
            let at = "#define v_texcoord vec2(v_coords.x, 1.0 - v_coords.y)\n";
            prepared.glsl = prepared.glsl.replacen(
                at,
                &format!("{at}#define texture2D(s, p) texture2D(s, vec2((p).x, 1.0 - (p).y))\n"),
                1,
            );
        }
        let mut h = std::collections::hash_map::DefaultHasher::new();
        (texture, &prepared.glsl).hash(&mut h);
        Self {
            key: h.finish(),
            prepared: Arc::new(prepared),
        }
    }
}

/// What a frame tells the keyboard's shaders. Positions are 0..1 across the keyboard's panel, y
/// up as `v_texcoord`.
#[derive(Debug, Clone, Default)]
pub struct Inputs {
    pub time: f32,
    /// The panel's size in pixels.
    pub size: (f32, f32),
    pub reveal: f32,
    /// The latest press first: where, and how many seconds ago.
    pub presses: Vec<((f32, f32), f32)>,
    /// The keys under fingers: left, bottom, width, height.
    pub pressed: Vec<[f32; 4]>,
}

pub fn uniform_names() -> Vec<UniformName<'static>> {
    let mut names = vec![
        UniformName::new("time", UniformType::_1f),
        UniformName::new("screen_size", UniformType::_2f),
        UniformName::new("subline_texture_size", UniformType::_2f),
        UniformName::new("subline_osk_size", UniformType::_2f),
        UniformName::new("subline_osk_reveal", UniformType::_1f),
        UniformName::new("subline_osk_layer", UniformType::_1f),
        UniformName::new("subline_osk_pressed_count", UniformType::_1i),
    ];
    for i in 0..PRESSES {
        names.push(UniformName::new(
            format!("pointer_pressed_positions[{i}]"),
            UniformType::_2f,
        ));
        names.push(UniformName::new(
            format!("pointer_pressed_times[{i}]"),
            UniformType::_1f,
        ));
    }
    for i in 0..PRESSED {
        names.push(UniformName::new(
            format!("subline_osk_pressed[{i}]"),
            UniformType::_4f,
        ));
    }
    names
}

impl Inputs {
    /// The uniforms for drawing `layer` (0 the panel or keys, 1 the labels).
    pub fn uniforms(&self, layer: f32) -> Vec<Uniform<'static>> {
        let mut u = vec![
            Uniform::new("time", self.time),
            Uniform::new("screen_size", self.size),
            Uniform::new("subline_texture_size", self.size),
            Uniform::new("subline_osk_size", self.size),
            Uniform::new("subline_osk_reveal", self.reveal),
            Uniform::new("subline_osk_layer", layer),
            Uniform::new(
                "subline_osk_pressed_count",
                self.pressed.len().min(PRESSED) as i32,
            ),
        ];
        for i in 0..PRESSES {
            let (at, age) = self
                .presses
                .get(i)
                .copied()
                .unwrap_or(((-1.0, -1.0), 1000.0));
            u.push(Uniform::new(format!("pointer_pressed_positions[{i}]"), at));
            u.push(Uniform::new(format!("pointer_pressed_times[{i}]"), age));
        }
        for i in 0..PRESSED {
            let r = self.pressed.get(i).copied().unwrap_or([0.0; 4]);
            u.push(Uniform::new(
                format!("subline_osk_pressed[{i}]"),
                (r[0], r[1], r[2], r[3]),
            ));
        }
        u
    }
}

/// The programs compiled on a GL context, by key: a texture or a pixel one, or why it did not.
#[derive(Default)]
struct Programs(RefCell<HashMap<u64, Result<Program, String>>>);

#[derive(Clone)]
enum Program {
    Texture(GlesTexProgram),
    Pixel(GlesPixelProgram),
}

/// Compiles `shader` on `renderer` the first time: whether it can be drawn with, or why not.
pub fn compile(renderer: &mut GlesRenderer, shader: &Shader, texture: bool) -> Result<(), String> {
    renderer
        .egl_context()
        .user_data()
        .insert_if_missing(Programs::default);
    let known = renderer
        .egl_context()
        .user_data()
        .get::<Programs>()
        .and_then(|p| p.0.borrow().get(&shader.key).cloned());
    let compiled = match known {
        Some(known) => known,
        None => {
            let glsl = &shader.prepared.glsl;
            let made = match texture {
                true => renderer
                    .compile_custom_texture_shader(glsl, &uniform_names())
                    .map(Program::Texture),
                false => renderer
                    .compile_custom_pixel_shader(
                        glsl.strip_prefix("#version 100\n").unwrap_or(glsl),
                        &uniform_names(),
                    )
                    .map(Program::Pixel),
            };
            let made = made.map_err(|e| e.to_string());
            if let Err(why) = &made {
                tracing::warn!(
                    why,
                    "keyboard shader: does not compile, the keyboard is drawn without it"
                );
            }
            renderer
                .egl_context()
                .user_data()
                .get::<Programs>()
                .expect("inserted")
                .0
                .borrow_mut()
                .insert(shader.key, made.clone());
            made
        }
    };
    compiled.map(|_| ())
}

fn program(frame: &GlesFrame<'_, '_>, key: u64) -> Option<Program> {
    frame
        .egl_context()
        .user_data()
        .get::<Programs>()?
        .0
        .borrow()
        .get(&key)?
        .clone()
        .ok()
}

/// `draw` with the texture program `key` as the frame's, if it compiled.
pub fn through<'a, 'b>(
    frame: &mut GlesFrame<'a, 'b>,
    key: u64,
    uniforms: &[Uniform<'static>],
    draw: impl FnOnce(&mut GlesFrame<'a, 'b>) -> Result<(), GlesError>,
) -> Result<(), GlesError> {
    let Some(Program::Texture(program)) = program(frame, key) else {
        return draw(frame);
    };
    frame.override_default_tex_program(program, uniforms.to_vec());
    let drawn = draw(frame);
    frame.clear_tex_program_override();
    drawn
}

/// The pixel program `key` over `dst`, where `damage` says.
pub fn shade(
    frame: &mut GlesFrame<'_, '_>,
    key: u64,
    uniforms: &[Uniform<'static>],
    dst: Rectangle<i32, Physical>,
    damage: &[Rectangle<i32, Physical>],
) -> Result<(), GlesError> {
    let Some(Program::Pixel(program)) = program(frame, key) else {
        return Ok(());
    };
    let size = Size::from((dst.size.w, dst.size.h));
    frame.render_pixel_shader_to(
        &program,
        Rectangle::from_size((dst.size.w as f64, dst.size.h as f64).into()),
        dst,
        size,
        Some(damage),
        1.0,
        uniforms,
    )
}

/// `inner` (a picture of the keyboard) drawn through the keys' shader. Under its own id and
/// commit, which the keyboard moves on while its shader's time runs, so it is drawn again then.
pub struct Shaded<E> {
    inner: E,
    key: u64,
    uniforms: Arc<Vec<Uniform<'static>>>,
    id: Id,
    commit: CommitCounter,
}

const NAMESPACE: usize = 0x4f53_4b53;

impl<E: Element> Shaded<E> {
    pub fn new(
        inner: E,
        key: u64,
        uniforms: Arc<Vec<Uniform<'static>>>,
        commit: CommitCounter,
    ) -> Self {
        let id = inner.id().namespaced(NAMESPACE);
        Self {
            inner,
            key,
            uniforms,
            id,
            commit,
        }
    }
}

impl<E: Element> Element for Shaded<E> {
    fn id(&self) -> &Id {
        &self.id
    }
    fn current_commit(&self) -> CommitCounter {
        self.commit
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
        match commit == Some(self.commit) {
            true => DamageSet::default(),
            false => DamageSet::from_slice(&[Rectangle::from_size(self.geometry(scale).size)]),
        }
    }
    fn opaque_regions(&self, _: Scale<f64>) -> OpaqueRegions<i32, Physical> {
        OpaqueRegions::default()
    }
    fn alpha(&self) -> f32 {
        self.inner.alpha()
    }
    fn kind(&self) -> Kind {
        self.inner.kind()
    }
}

impl<R: Bake, E: RenderElement<R>> RenderElement<R> for Shaded<E> {
    fn draw(
        &self,
        frame: &mut R::Frame<'_, '_>,
        src: Rectangle<f64, Buffer>,
        dst: Rectangle<i32, Physical>,
        damage: &[Rectangle<i32, Physical>],
        opaque: &[Rectangle<i32, Physical>],
        cache: Option<&UserDataMap>,
    ) -> Result<(), R::Error> {
        R::through(frame, self.key, &self.uniforms, |frame| {
            self.inner.draw(frame, src, dst, damage, opaque, cache)
        })
    }

    fn underlying_storage(&self, _: &mut R) -> Option<UnderlyingStorage<'_>> {
        None
    }
}

/// The panel painted by the background's shader.
pub struct ShadedFill {
    id: Id,
    geometry: Rectangle<i32, Physical>,
    key: u64,
    uniforms: Arc<Vec<Uniform<'static>>>,
    commit: CommitCounter,
}

impl ShadedFill {
    pub fn new(
        id: Id,
        geometry: Rectangle<i32, Physical>,
        key: u64,
        uniforms: Arc<Vec<Uniform<'static>>>,
        commit: CommitCounter,
    ) -> Self {
        Self {
            id,
            geometry,
            key,
            uniforms,
            commit,
        }
    }
}

impl Element for ShadedFill {
    fn id(&self) -> &Id {
        &self.id
    }
    fn current_commit(&self) -> CommitCounter {
        self.commit
    }
    fn src(&self) -> Rectangle<f64, Buffer> {
        Rectangle::from_size((self.geometry.size.w as f64, self.geometry.size.h as f64).into())
    }
    fn geometry(&self, _: Scale<f64>) -> Rectangle<i32, Physical> {
        self.geometry
    }
    fn damage_since(
        &self,
        _: Scale<f64>,
        commit: Option<CommitCounter>,
    ) -> DamageSet<i32, Physical> {
        match commit == Some(self.commit) {
            true => DamageSet::default(),
            false => DamageSet::from_slice(&[Rectangle::from_size(self.geometry.size)]),
        }
    }
    fn opaque_regions(&self, _: Scale<f64>) -> OpaqueRegions<i32, Physical> {
        OpaqueRegions::default()
    }
    fn kind(&self) -> Kind {
        Kind::Unspecified
    }
}

impl<R: Bake> RenderElement<R> for ShadedFill {
    fn draw(
        &self,
        frame: &mut R::Frame<'_, '_>,
        _: Rectangle<f64, Buffer>,
        dst: Rectangle<i32, Physical>,
        damage: &[Rectangle<i32, Physical>],
        _: &[Rectangle<i32, Physical>],
        _: Option<&UserDataMap>,
    ) -> Result<(), R::Error> {
        R::shade(frame, self.key, &self.uniforms, dst, damage)
    }
}
