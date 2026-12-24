use cosmic_text::{Attrs, Buffer, Color, Family, Metrics, Shaping, Weight, Wrap};
use smithay::{
    backend::{
        allocator::Fourcc,
        renderer::element::{
            Kind,
            memory::{MemoryRenderBuffer, MemoryRenderBufferRenderElement},
        },
    },
    utils::{Logical, Point, Rectangle, Size, Transform},
};

use super::faces::{Face, Text};
use super::raster::haloed;

/// Text wrapped to `width` (logical) and cut after `lines` lines.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Block {
    pub width: i32,
    pub lines: usize,
    pub bold: bool,
}

pub const LINE: Block = Block {
    width: 0,
    lines: 1,
    bold: false,
};

/// What a text is drawn in.
pub(super) struct Look {
    pub color: [u8; 4],
    /// Premultiplied; a soft shadow around the glyphs where it has any alpha.
    pub halo: [u8; 4],
    pub face: Face,
}

pub struct Label {
    pub(super) buffer: MemoryRenderBuffer,
    pub(super) pixels: (i32, i32),
    pub size: Size<i32, Logical>,
    /// How far (logical) a halo reaches past `size` on every side.
    pub(super) pad: i32,
}

impl Label {
    pub(super) fn area(&self) -> i64 {
        self.pixels.0 as i64 * self.pixels.1 as i64
    }

    /// The label at `loc` (logical). The whole buffer is the source: it holds `scale` times the
    /// logical size in pixels, and leaving `src` out would crop it to its top-left part.
    pub fn element<R>(
        &self,
        renderer: &mut R,
        loc: Point<i32, Logical>,
        scale: f64,
        alpha: f32,
    ) -> Option<MemoryRenderBufferRenderElement<R>>
    where
        R: crate::bake::Bake,
    {
        let src = Rectangle::from_size((self.pixels.0 as f64, self.pixels.1 as f64).into());
        let (loc, size) = (
            loc - Point::from((self.pad, self.pad)),
            self.size + Size::from((2 * self.pad, 2 * self.pad)),
        );
        MemoryRenderBufferRenderElement::from_buffer(
            renderer,
            loc.to_f64().to_physical(scale),
            &self.buffer,
            Some(alpha),
            Some(src),
            Some(size),
            Kind::Unspecified,
        )
        .ok()
    }
}

impl Label {
    /// The picture stretched to `size` (logical), for shapes that would otherwise be drawn anew
    /// at every size of a zoom.
    pub fn element_sized<R>(
        &self,
        renderer: &mut R,
        loc: Point<i32, Logical>,
        size: Size<i32, Logical>,
        scale: f64,
        alpha: f32,
    ) -> Option<MemoryRenderBufferRenderElement<R>>
    where
        R: crate::bake::Bake,
    {
        let src = Rectangle::from_size((self.pixels.0 as f64, self.pixels.1 as f64).into());
        MemoryRenderBufferRenderElement::from_buffer(
            renderer,
            loc.to_f64().to_physical(scale),
            &self.buffer,
            Some(alpha),
            Some(src),
            Some(size),
            Kind::Unspecified,
        )
        .ok()
    }
}

impl Label {
    /// The rows `rows` (buffer pixels) of the picture, at `loc`, `size` big (logical).
    pub fn element_rows<R>(
        &self,
        renderer: &mut R,
        rows: std::ops::Range<i32>,
        loc: Point<i32, Logical>,
        size: Size<i32, Logical>,
        scale: f64,
        alpha: f32,
    ) -> Option<MemoryRenderBufferRenderElement<R>>
    where
        R: crate::bake::Bake,
    {
        let src = Rectangle::new(
            (0.0, rows.start as f64).into(),
            (self.pixels.0 as f64, (rows.end - rows.start) as f64).into(),
        );
        MemoryRenderBufferRenderElement::from_buffer(
            renderer,
            loc.to_f64().to_physical(scale),
            &self.buffer,
            Some(alpha),
            Some(src),
            Some(size),
            Kind::Unspecified,
        )
        .ok()
    }

    /// The columns `cols` (buffer pixels) of the picture, at `loc`, `size` big (logical).
    pub fn element_columns<R>(
        &self,
        renderer: &mut R,
        cols: std::ops::Range<i32>,
        loc: Point<i32, Logical>,
        size: Size<i32, Logical>,
        scale: f64,
        alpha: f32,
    ) -> Option<MemoryRenderBufferRenderElement<R>>
    where
        R: crate::bake::Bake,
    {
        let src = Rectangle::new(
            (cols.start as f64, 0.0).into(),
            ((cols.end - cols.start) as f64, self.pixels.1 as f64).into(),
        );
        MemoryRenderBufferRenderElement::from_buffer(
            renderer,
            loc.to_f64().to_physical(scale),
            &self.buffer,
            Some(alpha),
            Some(src),
            Some(size),
            Kind::Unspecified,
        )
        .ok()
    }

    /// Its width in buffer pixels.
    pub fn pixel_width(&self) -> i32 {
        self.pixels.0
    }

    /// Its height in buffer pixels.
    pub fn pixel_height(&self) -> i32 {
        self.pixels.1
    }
}

impl Text {
    /// `size` and `block.width` are in the pixels the text is shaped for.
    fn shape(&mut self, text: &str, size: f32, block: Block, face: Face) -> (Buffer, f32, usize) {
        // cosmic-text never returns from a size of zero or less.
        let size = size.max(1.0);
        let line_h = (size * 1.25).ceil();
        let mut buffer = Buffer::new(&mut self.fonts, Metrics::new(size, line_h));
        let wrap = block.width > 0;
        buffer.set_wrap(if wrap { Wrap::WordOrGlyph } else { Wrap::None });
        buffer.set_size(wrap.then_some(block.width as f32), None);
        let weight = if block.bold {
            Weight::BOLD
        } else {
            Weight::NORMAL
        };
        let joined;
        let text = if wrap {
            joined = keep_words(text);
            &joined
        } else {
            text
        };
        let (named, own) = self.attrs_family(face);
        let family = named.as_deref().map_or(own, Family::Name);
        buffer.set_text(
            text,
            &Attrs::new().family(family).weight(weight),
            Shaping::Advanced,
            None,
        );
        buffer.shape_until_scroll(&mut self.fonts, false);
        let (w, lines) = buffer
            .layout_runs()
            .take(block.lines.max(1))
            .fold((0.0f32, 0), |(w, n), run| (w.max(run.line_w), n + 1));
        (buffer, w, lines)
    }

    pub fn measure(&mut self, text: &str, size: f32, block: Block) -> Size<i32, Logical> {
        let (_, w, lines) = self.shape(text, size, block, Face::Shell);
        Size::from((
            w.ceil() as i32,
            lines.max(1) as i32 * (size * 1.25).ceil() as i32,
        ))
    }

    /// Whether emoji come out in colour: there is a font of them, in a format swash draws.
    pub(super) fn emoji_drawn(&mut self) -> bool {
        if self.attrs_family(Face::Emoji).0.is_none() {
            return false;
        }
        let (mut buffer, ..) = self.shape("\u{1f600}", 16.0, LINE, Face::Emoji);
        let mut colour = false;
        buffer.draw(
            &mut self.fonts,
            &mut self.cache,
            Color::rgb(255, 255, 255),
            |_, _, _, _, c| colour |= c.a() > 0 && !(c.r() == c.g() && c.g() == c.b()),
        );
        colour
    }

    /// Whether the emoji font has the characters of `emoji`: one newer than the font has none.
    pub(super) fn emoji_has(&mut self, emoji: &str) -> bool {
        let Some(name) = self.attrs_family(Face::Emoji).0 else {
            return false;
        };
        let db = self.fonts.db();
        let face = db
            .faces()
            .find(|f| f.families.iter().any(|(n, _)| *n == name))
            .map(|f| (f.id, f.weight));
        let Some(font) = face.and_then(|(id, weight)| self.fonts.get_font(id, weight)) else {
            return false;
        };
        let characters = font.as_swash().charmap();
        // The joiner, the variation selectors and the tags only say how the others go together.
        emoji
            .chars()
            .filter(
                |c| !matches!(c, '\u{200d}' | '\u{fe00}'..='\u{fe0f}' | '\u{e0000}'..='\u{e007f}'),
            )
            .all(|c| characters.map(c) != 0)
    }

    /// `size` is the font size in logical pixels; the buffer is drawn at `scale` for sharpness.
    pub(super) fn render(
        &mut self,
        text: &str,
        size: f32,
        scale: f64,
        block: Block,
        Look { color, halo, face }: Look,
    ) -> Label {
        let px = size * scale as f32;
        let scaled = Block {
            width: (block.width as f64 * scale).round() as i32,
            ..block
        };
        let (mut buffer, w, lines) = self.shape(text, px, scaled, face);
        let width = (w.ceil() as i32).max(1);
        let height = ((lines.max(1) as f32 * (px * 1.25).ceil()) as i32).max(1);
        let mut pixels = vec![0u8; (width * height * 4) as usize];
        let [r, g, b, a] = color;
        buffer.draw(
            &mut self.fonts,
            &mut self.cache,
            Color::rgba(r, g, b, a),
            |x, y, w, h, c| {
                for dy in 0..h as i32 {
                    for dx in 0..w as i32 {
                        let (px_x, px_y) = (x + dx, y + dy);
                        if px_x < 0 || px_y < 0 || px_x >= width || px_y >= height {
                            continue;
                        }
                        let i = ((px_y * width + px_x) * 4) as usize;
                        let alpha = c.a() as u32;
                        if alpha <= pixels[i + 3] as u32 {
                            continue;
                        }
                        // Argb8888 is B, G, R, A in memory, premultiplied.
                        pixels[i] = (c.b() as u32 * alpha / 255) as u8;
                        pixels[i + 1] = (c.g() as u32 * alpha / 255) as u8;
                        pixels[i + 2] = (c.r() as u32 * alpha / 255) as u8;
                        pixels[i + 3] = alpha as u8;
                    }
                }
            },
        );

        let logical = Size::from((
            (width as f64 / scale).round() as i32,
            (height as f64 / scale).round() as i32,
        ));
        if halo[3] == 0 {
            let buffer = MemoryRenderBuffer::from_slice(
                &pixels,
                Fourcc::Argb8888,
                (width, height),
                1,
                Transform::Normal,
                None,
            );
            return Label {
                buffer,
                pixels: (width, height),
                size: logical,
                pad: 0,
            };
        }
        let pad = (size * 0.3).ceil().max(2.0) as i32;
        let (pixels, (width, height)) = haloed(
            &pixels,
            (width, height),
            (pad as f64 * scale).round() as i32,
            halo,
        );
        let buffer = MemoryRenderBuffer::from_slice(
            &pixels,
            Fourcc::Argb8888,
            (width, height),
            1,
            Transform::Normal,
            None,
        );
        Label {
            buffer,
            pixels: (width, height),
            size: logical,
            pad,
        }
    }
}

/// Korean wraps between words, not syllables: a word joiner holds each word's syllables
/// together (a word longer than the line still breaks, by glyph).
fn keep_words(text: &str) -> String {
    let hangul = |c: char| ('\u{ac00}'..='\u{d7a3}').contains(&c);
    let mut out = String::with_capacity(text.len() * 2);
    let mut prev = None;
    for c in text.chars() {
        if prev.is_some_and(hangul) && hangul(c) {
            out.push('\u{2060}');
        }
        out.push(c);
        prev = Some(c);
    }
    out
}

impl Label {
    /// Argb8888 pixels (premultiplied) shown `size` big (logical).
    pub fn from_pixels(bgra: &[u8], pixels: (i32, i32), size: Size<i32, Logical>) -> Self {
        let buffer = MemoryRenderBuffer::from_slice(
            bgra,
            Fourcc::Argb8888,
            pixels,
            1,
            Transform::Normal,
            None,
        );
        Label {
            buffer,
            pixels,
            size,
            pad: 0,
        }
    }

    /// An SVG drawn `size` big (logical, its view box) at `scale`.
    pub fn from_svg(svg: &str, size: Size<i32, Logical>, scale: f64) -> Self {
        let (w, h) = (
            ((size.w as f64 * scale).round() as u32).max(1),
            ((size.h as f64 * scale).round() as u32).max(1),
        );
        let mut pixmap = resvg::tiny_skia::Pixmap::new(w, h).expect("svg size");
        if let Ok(tree) = resvg::usvg::Tree::from_str(svg, &Default::default()) {
            let (kx, ky) = (w as f32 / size.w as f32, h as f32 / size.h as f32);
            resvg::render(
                &tree,
                resvg::tiny_skia::Transform::from_scale(kx, ky),
                &mut pixmap.as_mut(),
            );
        }
        let bgra: Vec<u8> = pixmap
            .data()
            .as_chunks::<4>()
            .0
            .iter()
            .flat_map(|p| [p[2], p[1], p[0], p[3]])
            .collect();
        Label::from_pixels(&bgra, (w as i32, h as i32), size)
    }
}
