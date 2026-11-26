//! Shell pictures drawn once into a texture and shown from it until what they show changes.

use smithay::{
    backend::{
        allocator::Fourcc,
        renderer::{
            Bind, Color32F, ContextId, Frame, ImportAll, ImportMem, Offscreen, Renderer, Texture,
            element::{Element, Id, Kind, RenderElement, texture::TextureRenderElement},
            gles::{GlesRenderer, GlesTexture, Uniform},
            pixman::{PixmanRenderer, PixmanTexture},
            utils::RendererSurfaceState,
        },
    },
    reexports::pixman::Image,
    utils::{Logical, Physical, Point, Rectangle, Size, Transform},
};

use crate::render::ShellElement;

pub struct Baked<T: Texture, K> {
    key: K,
    context: ContextId<T>,
    texture: T,
    /// One per place it is drawn, new with each bake so that damage tracking sees the new picture.
    ids: Vec<Id>,
    _counted: crate::mem::Counted,
}

/// What a baked picture is of, as `subline msg mem` counts it.
pub trait Picture {
    const KIND: &'static str;
}

impl Picture for crate::wallpaper::Want {
    const KIND: &'static str = "background";
}

impl<T: Texture + Clone + Send + 'static, K: PartialEq> Baked<T, K> {
    pub fn shows(&self, key: &K, context: &ContextId<T>) -> bool {
        &self.key == key && &self.context == context
    }

    pub fn made_in(&self, context: &ContextId<T>) -> bool {
        &self.context == context
    }

    pub fn new(key: K, context: ContextId<T>, texture: T) -> Self
    where
        K: Picture,
    {
        let size = texture.size();
        let gpu = std::any::TypeId::of::<T>() != std::any::TypeId::of::<PixmanTexture>();
        let counted = crate::mem::Counted::new(K::KIND, gpu, size.w as u64 * size.h as u64 * 4);
        Self {
            key,
            context,
            texture,
            ids: Vec::new(),
            _counted: counted,
        }
    }

    pub fn key(&self) -> &K {
        &self.key
    }

    /// The `n`th place it is drawn this frame: at `loc`, `size` big, faded to `alpha`.
    pub fn element<R>(
        &mut self,
        n: usize,
        loc: Point<i32, Logical>,
        size: Size<i32, Logical>,
        scale: f64,
        alpha: f64,
    ) -> ShellElement<R>
    where
        R: Renderer<TextureId = T> + ImportAll + ImportMem,
    {
        let pixels = self.texture.size();
        let src = Rectangle::from_size((pixels.w as f64, pixels.h as f64).into());
        self.element_src(n, src, loc, size, scale, alpha)
    }

    /// The part `part` (logical, as baked at `scale`) drawn as the `n`th place, at `loc`.
    pub fn element_part<R>(
        &mut self,
        n: usize,
        part: Rectangle<i32, Logical>,
        loc: Point<i32, Logical>,
        scale: f64,
        alpha: f64,
    ) -> ShellElement<R>
    where
        R: Renderer<TextureId = T> + ImportAll + ImportMem,
    {
        let src = part.to_f64().to_physical(scale);
        let src = Rectangle::new(
            (src.loc.x, src.loc.y).into(),
            (src.size.w, src.size.h).into(),
        );
        self.element_src(n, src, loc, part.size, scale, alpha)
    }

    /// The texture's pixels `src` drawn as the `n`th place, at `loc`, `size` big.
    pub fn element_src<R>(
        &mut self,
        n: usize,
        src: Rectangle<f64, Logical>,
        loc: Point<i32, Logical>,
        size: Size<i32, Logical>,
        scale: f64,
        alpha: f64,
    ) -> ShellElement<R>
    where
        R: Renderer<TextureId = T> + ImportAll + ImportMem,
    {
        while self.ids.len() <= n {
            self.ids.push(Id::new());
        }
        ShellElement::Baked(TextureRenderElement::from_static_texture(
            self.ids[n].clone(),
            self.context.clone(),
            loc.to_physical_precise_round::<f64, i32>(scale).to_f64(),
            self.texture.clone(),
            1,
            Transform::Normal,
            Some(alpha as f32),
            Some(src),
            Some(size),
            None,
            Kind::Unspecified,
        ))
    }
}

/// A texture for each kind of renderer: the device's, and the headless screenshots'.
pub struct Textures<K> {
    gles: Option<Baked<GlesTexture, K>>,
    pixman: Option<Baked<PixmanTexture, K>>,
}

impl<K> Default for Textures<K> {
    fn default() -> Self {
        Self {
            gles: None,
            pixman: None,
        }
    }
}

/// Draws `content` into `kept`'s texture (reused when the size is the same) as showing `key`.
pub fn bake_into<R: Bake, K: PartialEq + Picture>(
    renderer: &mut R,
    kept: &mut Option<Baked<R::TextureId, K>>,
    key: K,
    size: Size<i32, Physical>,
    scale: f64,
    content: &[ShellElement<R>],
) -> bool {
    let context = renderer.context_id();
    let reuse = kept.take().map(|b| b.texture);
    match renderer.bake(reuse, size, scale, content) {
        Ok(texture) => {
            *kept = Some(Baked::new(key, context, texture));
            true
        }
        Err(err) => {
            tracing::warn!(err, "bake");
            false
        }
    }
}

/// A renderer shell pictures can be drawn into a texture with, and where that texture is kept for it.
pub trait Bake:
    Renderer<TextureId: Clone + Send + 'static> + ImportAll + ImportMem + Sized
{
    fn kept<K>(textures: &mut Textures<K>) -> &mut Option<Baked<Self::TextureId, K>>;
    fn bake(
        &mut self,
        reuse: Option<Self::TextureId>,
        size: Size<i32, Physical>,
        scale: f64,
        elements: &[ShellElement<Self>],
    ) -> Result<Self::TextureId, String>;
    /// The picture a surface taken from a window had, as this renderer can draw it: the one it
    /// imported, or for the CPU a copy of its pixels made when it was taken.
    fn kept_texture(
        &self,
        state: &RendererSurfaceState,
        pixels: Option<&PixmanTexture>,
    ) -> Option<Self::TextureId>;
    /// The glass slots among a frame's `elements` filled where this renderer can, from what is
    /// behind them within `view`; elsewhere their plain fills show.
    fn glass(&mut self, elements: &mut Vec<ShellElement<Self>>, view: Rectangle<i32, Physical>);
    /// Whether windows drawn at another size can go through [`crate::sharp`]'s filter.
    fn sharpens(&mut self) -> bool;
    /// `draw` through that filter, or as it is where there is none.
    fn sharply<'a, 'b>(
        frame: &mut Self::Frame<'a, 'b>,
        texel: [f32; 2],
        draw: impl FnOnce(&mut Self::Frame<'a, 'b>) -> Result<(), Self::Error>,
    ) -> Result<(), Self::Error>;
    /// A keyboard skin's shader compiled for this renderer the first time (a texture program, or
    /// a pixel one): whether it can be drawn with, or why not. None where there are no shaders.
    fn user_shader(
        &mut self,
        shader: &crate::osk::shader::Shader,
        texture: bool,
    ) -> Option<Result<(), String>>;
    /// `draw` through the texture program `key`, or as it is.
    fn through<'a, 'b>(
        frame: &mut Self::Frame<'a, 'b>,
        key: u64,
        uniforms: &[Uniform<'static>],
        draw: impl FnOnce(&mut Self::Frame<'a, 'b>) -> Result<(), Self::Error>,
    ) -> Result<(), Self::Error>;
    /// The pixel program `key` over `dst`, or nothing.
    fn shade(
        frame: &mut Self::Frame<'_, '_>,
        key: u64,
        uniforms: &[Uniform<'static>],
        dst: Rectangle<i32, Physical>,
        damage: &[Rectangle<i32, Physical>],
    ) -> Result<(), Self::Error>;
}

impl Bake for GlesRenderer {
    fn kept<K>(textures: &mut Textures<K>) -> &mut Option<Baked<GlesTexture, K>> {
        &mut textures.gles
    }

    fn bake(
        &mut self,
        reuse: Option<GlesTexture>,
        size: Size<i32, Physical>,
        scale: f64,
        elements: &[ShellElement<Self>],
    ) -> Result<GlesTexture, String> {
        let mut texture = match reuse.filter(|t| t.size() == (size.w, size.h).into()) {
            Some(texture) => texture,
            None => self
                .create_buffer(Fourcc::Abgr8888, (size.w, size.h).into())
                .map_err(|e| e.to_string())?,
        };
        {
            let mut target = self.bind(&mut texture).map_err(|e| e.to_string())?;
            draw_all(self, &mut target, size, scale, elements)?;
        }
        Ok(texture)
    }

    fn kept_texture(
        &self,
        state: &RendererSurfaceState,
        _pixels: Option<&PixmanTexture>,
    ) -> Option<GlesTexture> {
        state.texture::<GlesTexture>(self.context_id()).cloned()
    }

    fn glass(&mut self, elements: &mut Vec<ShellElement<Self>>, view: Rectangle<i32, Physical>) {
        crate::glass::gles::fill(self, elements, view);
    }

    fn sharpens(&mut self) -> bool {
        crate::sharp::ready(self)
    }

    fn sharply<'a, 'b>(
        frame: &mut Self::Frame<'a, 'b>,
        texel: [f32; 2],
        draw: impl FnOnce(&mut Self::Frame<'a, 'b>) -> Result<(), Self::Error>,
    ) -> Result<(), Self::Error> {
        crate::sharp::draw(frame, texel, draw)
    }

    fn user_shader(
        &mut self,
        shader: &crate::osk::shader::Shader,
        texture: bool,
    ) -> Option<Result<(), String>> {
        Some(crate::osk::shader::compile(self, shader, texture))
    }

    fn through<'a, 'b>(
        frame: &mut Self::Frame<'a, 'b>,
        key: u64,
        uniforms: &[Uniform<'static>],
        draw: impl FnOnce(&mut Self::Frame<'a, 'b>) -> Result<(), Self::Error>,
    ) -> Result<(), Self::Error> {
        crate::osk::shader::through(frame, key, uniforms, draw)
    }

    fn shade(
        frame: &mut Self::Frame<'_, '_>,
        key: u64,
        uniforms: &[Uniform<'static>],
        dst: Rectangle<i32, Physical>,
        damage: &[Rectangle<i32, Physical>],
    ) -> Result<(), Self::Error> {
        crate::osk::shader::shade(frame, key, uniforms, dst, damage)
    }
}

impl Bake for PixmanRenderer {
    fn kept<K>(textures: &mut Textures<K>) -> &mut Option<Baked<PixmanTexture, K>> {
        &mut textures.pixman
    }

    fn bake(
        &mut self,
        _reuse: Option<PixmanTexture>,
        size: Size<i32, Physical>,
        scale: f64,
        elements: &[ShellElement<Self>],
    ) -> Result<PixmanTexture, String> {
        let mut image: Image<'static, 'static> = self
            .create_buffer(Fourcc::Argb8888, (size.w, size.h).into())
            .map_err(|e| e.to_string())?;
        {
            let mut target = self.bind(&mut image).map_err(|e| e.to_string())?;
            draw_all(self, &mut target, size, scale, elements)?;
        }
        Ok(PixmanTexture::from(image))
    }

    fn kept_texture(
        &self,
        _state: &RendererSurfaceState,
        pixels: Option<&PixmanTexture>,
    ) -> Option<PixmanTexture> {
        pixels.cloned()
    }

    fn glass(&mut self, _elements: &mut Vec<ShellElement<Self>>, _view: Rectangle<i32, Physical>) {}

    fn sharpens(&mut self) -> bool {
        false
    }

    fn sharply<'a, 'b>(
        frame: &mut Self::Frame<'a, 'b>,
        _texel: [f32; 2],
        draw: impl FnOnce(&mut Self::Frame<'a, 'b>) -> Result<(), Self::Error>,
    ) -> Result<(), Self::Error> {
        draw(frame)
    }

    fn user_shader(
        &mut self,
        _: &crate::osk::shader::Shader,
        _: bool,
    ) -> Option<Result<(), String>> {
        None
    }

    fn through<'a, 'b>(
        frame: &mut Self::Frame<'a, 'b>,
        _: u64,
        _: &[Uniform<'static>],
        draw: impl FnOnce(&mut Self::Frame<'a, 'b>) -> Result<(), Self::Error>,
    ) -> Result<(), Self::Error> {
        draw(frame)
    }

    fn shade(
        _: &mut Self::Frame<'_, '_>,
        _: u64,
        _: &[Uniform<'static>],
        _: Rectangle<i32, Physical>,
        _: &[Rectangle<i32, Physical>],
    ) -> Result<(), Self::Error> {
        Ok(())
    }
}

/// `elements` (front to back) drawn whole onto a cleared `target`. A bake draws everything once,
/// so the damage tracker's work (each element's visible region under all those in front of it)
/// is not needed; it cost more than the drawing for home's couple of hundred elements.
fn draw_all<R>(
    renderer: &mut R,
    target: &mut R::Framebuffer<'_>,
    size: Size<i32, Physical>,
    scale: f64,
    elements: &[ShellElement<R>],
) -> Result<(), String>
where
    R: crate::bake::Bake,
{
    let output = Rectangle::from_size(size);
    let mut frame = renderer
        .render(target, size, Transform::Normal)
        .map_err(|e| format!("{e:?}"))?;
    frame
        .clear(Color32F::TRANSPARENT, &[output])
        .map_err(|e| format!("{e:?}"))?;
    for element in elements.iter().rev() {
        let dst = element.geometry(scale.into());
        let Some(mut visible) = dst.intersection(output) else {
            continue;
        };
        visible.loc -= dst.loc;
        element
            .draw(&mut frame, element.src(), dst, &[visible], &[], None)
            .map_err(|e| format!("{e:?}"))?;
    }
    // Later draws with the texture are ordered after this on the same context.
    let _sync = frame.finish().map_err(|e| format!("{e:?}"))?;
    Ok(())
}
