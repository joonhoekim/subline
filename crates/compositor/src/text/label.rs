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
use super::scripts::{Han, is_bopomofo, is_sign, is_tall, is_tone, marks_script};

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
        let (mut named, own) = self.attrs_family(face);
        if let Some(script) = marks_script(text).filter(|_| face == Face::Shell) {
            named = self.mark_family(script);
        }
        let family = named.as_deref().map_or(own, Family::Name);
        let attrs = Attrs::new().family(family).weight(weight);
        match self.signs(text, face) {
            Some((signs, runs)) => {
                let signs = attrs.clone().family(Family::Name(&signs));
                let runs = runs
                    .into_iter()
                    .map(|(run, sign)| (run, if sign { signs.clone() } else { attrs.clone() }));
                buffer.set_rich_text(runs, &attrs, Shaping::Advanced, None);
            }
            None => buffer.set_text(text, &attrs, Shaping::Advanced, None),
        }
        buffer.shape_until_scroll(&mut self.fonts, false);
        // A font of Chinese characters has its Latin letters lower than the shell's.
        if is_tall(text) || matches!(face, Face::Han(_)) {
            let past = self.past_line(&buffer, block.lines.max(1));
            if past > 0 {
                // Both sides grow, so that a label placed by its middle stays on its baseline.
                buffer.set_metrics(Metrics::new(size, line_h + 2.0 * past as f32));
                buffer.shape_until_scroll(&mut self.fonts, false);
            }
        }
        let (w, lines) = buffer
            .layout_runs()
            .take(block.lines.max(1))
            .fold((0.0f32, 0), |(w, n), run| (w.max(run.line_w), n + 1));
        (buffer, w, lines)
    }

    /// The family of the signs in `text` that go with Chinese characters, and `text` in runs of
    /// them (true) and of the rest; none where the text's own font draws them all.
    fn signs<'a>(&mut self, text: &'a str, face: Face) -> Option<(String, Vec<(&'a str, bool)>)> {
        if face != Face::Shell || !text.chars().any(|c| is_sign(c) || is_bopomofo(c)) {
            return None;
        }
        let tones = text.chars().any(is_bopomofo);
        let own = self.attrs_family(Face::Shell).1;
        let mut runs: Vec<(usize, bool)> = Vec::new();
        for (at, c) in text.char_indices() {
            let sign = tones && is_tone(c) || is_sign(c) && !self.has(own, [c]);
            if runs.last().is_none_or(|(_, last)| *last != sign) {
                runs.push((at, sign));
            }
        }
        if !runs.iter().any(|(_, sign)| *sign) {
            return None;
        }
        let name = self
            .attrs_family(Face::Han(Han::beside(text, self.session)))
            .0?;
        let ends = runs.iter().skip(1).map(|(at, _)| *at).chain([text.len()]);
        let runs = runs
            .iter()
            .zip(ends)
            .map(|((from, sign), to)| (&text[*from..to], *sign))
            .collect();
        Some((name, runs))
    }

    /// How far (pixels) the glyphs of the first `lines` lines reach past their line, above or
    /// below, whichever is more.
    fn past_line(&mut self, buffer: &Buffer, lines: usize) -> i32 {
        let mut past = 0;
        for run in buffer.layout_runs().take(lines) {
            let (top, bottom) = (run.line_top as i32, (run.line_top + run.line_height) as i32);
            for glyph in run.glyphs {
                let at = glyph.physical((0.0, run.line_y), 1.0);
                if let Some(image) = self.cache.get_image(&mut self.fonts, at.cache_key) {
                    let from = at.y - image.placement.top;
                    let to = from + image.placement.height as i32;
                    past = past.max(top - from).max(to - bottom);
                }
            }
        }
        past
    }

    pub fn measure(&mut self, text: &str, size: f32, block: Block) -> Size<i32, Logical> {
        let (buffer, w, lines) = self.shape(text, size, block, Face::Shell);
        let line = buffer.metrics().line_height;
        Size::from((w.ceil() as i32, lines.max(1) as i32 * line as i32))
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
        // The joiner, the variation selectors and the tags only say how the others go together.
        let drawn = emoji.chars().filter(
            |c| !matches!(c, '\u{200d}' | '\u{fe00}'..='\u{fe0f}' | '\u{e0000}'..='\u{e007f}'),
        );
        self.has(Family::Name(&name), drawn)
    }

    /// The text's pixels (Argb8888, premultiplied) and how many across and down; `size` and
    /// `block.width` are in them.
    fn pixels(
        &mut self,
        text: &str,
        size: f32,
        block: Block,
        face: Face,
        color: [u8; 4],
    ) -> (Vec<u8>, (i32, i32)) {
        let (mut buffer, w, lines) = self.shape(text, size, block, face);
        let width = (w.ceil() as i32).max(1);
        let height = ((lines.max(1) as f32 * buffer.metrics().line_height) as i32).max(1);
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
        (pixels, (width, height))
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
        let scaled = Block {
            width: (block.width as f64 * scale).round() as i32,
            ..block
        };
        let (pixels, (width, height)) = self.pixels(text, size * scale as f32, scaled, face, color);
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::text::over_circle;

    /// A line per script, with the font it is expected in where Noto's are installed.
    const LINES: [(&str, Face, &str, &str); 36] = [
        (
            "Latin",
            Face::Shell,
            "Hamburg \u{c5}\u{c9}\u{1ea4}\u{1ec6}\u{1ed6} g\u{1ef5}",
            "",
        ),
        (
            "Cyrillic",
            Face::Shell,
            "\u{41f}\u{440}\u{438}\u{432}\u{435}\u{442}, \u{457}\u{436}\u{430}\u{43a}",
            "",
        ),
        (
            "Greek",
            Face::Shell,
            "\u{39a}\u{3b1}\u{3bb}\u{3b7}\u{3bc}\u{3ad}\u{3c1}\u{3b1}",
            "",
        ),
        (
            "Hangul",
            Face::Shell,
            "\u{c548}\u{b155}\u{d558}\u{c138}\u{c694}, \u{300c}\u{d55c}\u{ae00}\u{300d}",
            "",
        ),
        (
            "Kana",
            Face::Shell,
            "\u{3053}\u{3093}\u{306b}\u{3061}\u{306f}\u{3002}\u{30b9}\u{30fc}",
            "",
        ),
        (
            "Han, session",
            Face::Shell,
            "\u{76f4}\u{9aa8}\u{4ee4}\u{904d}\u{6f22}\u{3001}",
            "Noto Sans CJK SC",
        ),
        (
            "Han, Japanese",
            Face::Han(Han::Japanese),
            "\u{76f4}\u{9aa8}\u{4ee4}\u{904d}\u{6f22}\u{3001}\u{3002}\u{ff0c}\u{ff1f}",
            "Noto Sans CJK JP",
        ),
        (
            "Han, simplified",
            Face::Han(Han::Simplified),
            "\u{76f4}\u{9aa8}\u{4ee4}\u{904d}\u{6c49}\u{3001}\u{3002}\u{ff0c}\u{ff1f}",
            "Noto Sans CJK SC",
        ),
        (
            "Han, traditional",
            Face::Han(Han::Traditional),
            "\u{76f4}\u{9aa8}\u{4ee4}\u{904d}\u{6f22}\u{3001}\u{3002}\u{ff0c}\u{ff1f}",
            "Noto Sans CJK TC",
        ),
        (
            "Han, Hong Kong",
            Face::Han(Han::HongKong),
            "\u{76f4}\u{9aa8}\u{4ee4}\u{904d}\u{6f22}\u{3001}\u{3002}\u{ff0c}\u{ff1f}",
            "Noto Sans CJK HK",
        ),
        (
            "Han, Korean",
            Face::Han(Han::Korean),
            "\u{76f4}\u{9aa8}\u{4ee4}\u{904d}\u{6f22}\u{3001}\u{3002}\u{ff0c}\u{ff1f}",
            "Noto Sans CJK KR",
        ),
        (
            "Bopomofo",
            Face::Shell,
            "\u{3113}\u{3128}\u{2c7} \u{310b}\u{3127}\u{2cb} \u{3107}\u{311a}\u{2d9}",
            "",
        ),
        (
            "Bopomofo tones",
            Face::Han(Han::Traditional),
            "\u{2c7}\u{2cb}\u{2ca}\u{2d9}",
            "Noto Sans CJK TC",
        ),
        (
            "Arabic",
            Face::Shell,
            "\u{645}\u{631}\u{62d}\u{628}\u{627} \u{628}\u{650}\u{633}\u{652}\u{645}\u{650}",
            "Noto Sans Arabic",
        ),
        ("Arabic mark", Face::Shell, "\u{64e}", "Noto Sans Arabic"),
        (
            "Urdu",
            Face::Shell,
            "\u{627}\u{631}\u{62f}\u{648} \u{6a9}\u{6cc}",
            "Noto Sans Arabic",
        ),
        (
            "Hebrew",
            Face::Shell,
            "\u{5e9}\u{5c1}\u{5b8}\u{5dc}\u{5d5}\u{5b9}\u{5dd}",
            "Noto Sans Hebrew",
        ),
        (
            "Thai",
            Face::Shell,
            "\u{e17}\u{e35}\u{e48}\u{e19}\u{e35}\u{e48} \u{e1b}\u{e4a}\u{e36}\u{e01}",
            "Noto Sans Thai",
        ),
        ("Thai mark", Face::Shell, "\u{e48}", "Noto Sans Thai"),
        (
            "Lao",
            Face::Shell,
            "\u{eaa}\u{eb0}\u{e9a}\u{eb2}\u{e8d}\u{e94}\u{eb5}",
            "Noto Sans Lao",
        ),
        ("Lao mark", Face::Shell, "\u{ec8}", "Noto Sans Lao"),
        (
            "Khmer",
            Face::Shell,
            "\u{179f}\u{17bd}\u{179f}\u{17d2}\u{178f}\u{17b8} \u{179f}\u{17d2}\u{178f}\u{17d2}\u{179a}\u{17b8}",
            "Noto Sans Khmer",
        ),
        (
            "Myanmar",
            Face::Shell,
            "\u{1019}\u{1004}\u{103a}\u{1039}\u{1002}\u{101c}\u{102c}\u{1015}\u{102b} \u{1000}\u{102d}\u{102f}\u{1036}",
            "Noto Sans Myanmar",
        ),
        (
            "Devanagari",
            Face::Shell,
            "\u{928}\u{92e}\u{938}\u{94d}\u{924}\u{947} \u{930}\u{94d}\u{915}\u{940}",
            "Noto Sans Devanagari",
        ),
        (
            "Bengali",
            Face::Shell,
            "\u{9a8}\u{9ae}\u{9b8}\u{9cd}\u{995}\u{9be}\u{9b0}",
            "Noto Sans Bengali",
        ),
        (
            "Gurmukhi",
            Face::Shell,
            "\u{a38}\u{a24}\u{a3f} \u{a38}\u{a4d}\u{a30}\u{a40}",
            "Noto Sans Gurmukhi",
        ),
        (
            "Gujarati",
            Face::Shell,
            "\u{aa8}\u{aae}\u{ab8}\u{acd}\u{aa4}\u{ac7}",
            "Noto Sans Gujarati",
        ),
        (
            "Oriya",
            Face::Shell,
            "\u{b28}\u{b2e}\u{b38}\u{b4d}\u{b15}\u{b3e}\u{b30}",
            "Noto Sans Oriya",
        ),
        (
            "Tamil",
            Face::Shell,
            "\u{bb5}\u{ba3}\u{b95}\u{bcd}\u{b95}\u{bae}\u{bcd}",
            "Noto Sans Tamil",
        ),
        (
            "Telugu",
            Face::Shell,
            "\u{c28}\u{c2e}\u{c38}\u{c4d}\u{c15}\u{c3e}\u{c30}\u{c02}",
            "Noto Sans Telugu",
        ),
        (
            "Kannada",
            Face::Shell,
            "\u{ca8}\u{cae}\u{cb8}\u{ccd}\u{c95}\u{cbe}\u{cb0}",
            "Noto Sans Kannada",
        ),
        (
            "Malayalam",
            Face::Shell,
            "\u{d28}\u{d2e}\u{d38}\u{d4d}\u{d15}\u{d3e}\u{d30}\u{d02}",
            "Noto Sans Malayalam",
        ),
        (
            "Sinhala",
            Face::Shell,
            "\u{d86}\u{dba}\u{dd4}\u{db6}\u{ddd}\u{dc0}\u{db1}\u{dca}",
            "Noto Sans Sinhala",
        ),
        (
            "Ethiopic",
            Face::Shell,
            "\u{1230}\u{120b}\u{121d}",
            "Noto Sans Ethiopic",
        ),
        (
            "Georgian",
            Face::Shell,
            "\u{10d2}\u{10d0}\u{10db}\u{10d0}\u{10e0}\u{10ef}\u{10dd}\u{10d1}\u{10d0}",
            "Noto Sans Georgian",
        ),
        (
            "Tibetan",
            Face::Shell,
            "\u{f56}\u{f40}\u{fb2}\u{f0b}\u{f64}\u{f72}\u{f66}",
            "Noto Serif Tibetan",
        ),
    ];

    /// The families `text` is drawn in, and whether a character has no glyph.
    fn drawn_in(raster: &mut Text, text: &str, face: Face) -> (Vec<String>, bool) {
        let (buffer, ..) = raster.shape(text, 40.0, LINE, face);
        let mut families = Vec::new();
        let mut missing = false;
        for glyph in buffer.layout_runs().flat_map(|run| run.glyphs) {
            missing |= glyph.glyph_id == 0;
            let face = raster.fonts.db().face(glyph.font_id);
            let name = face.map_or(String::new(), |f| f.families[0].0.clone());
            if !families.contains(&name) {
                families.push(name);
            }
        }
        (families, missing)
    }

    fn installed(raster: &Text, name: &str) -> bool {
        let mut faces = raster.fonts.db().faces();
        faces.any(|f| f.families.iter().any(|(n, _)| n == name))
    }

    #[test]
    fn a_script_is_drawn_in_its_font() {
        let mut raster = Text::new("en-US".into());
        for (what, face, text, family) in LINES {
            if !family.is_empty() && !installed(&raster, family) {
                eprintln!("skipped {what}: no {family}");
                continue;
            }
            let (families, missing) = drawn_in(&mut raster, &over_circle(text), face);
            if !family.is_empty() {
                assert!(families.iter().any(|f| f == family), "{what}: {families:?}");
                assert!(!missing, "{what}: a character has no glyph in {families:?}");
            }
        }
    }

    #[test]
    fn a_tone_after_bopomofo_is_from_its_font() {
        let mut raster = Text::new("zh-TW".into());
        let Some(name) = raster.attrs_family(Face::Han(Han::Traditional)).0 else {
            return eprintln!("skipped: no font of traditional characters");
        };
        let (families, _) = drawn_in(&mut raster, "\u{3113}\u{3128}\u{2c7}", Face::Shell);
        assert_eq!(families, [name]);
    }

    #[test]
    fn tall_letters_are_not_cut_and_others_keep_their_line() {
        let mut raster = Text::default();
        for (what, face, text, family) in LINES {
            if family.is_empty() || !is_tall(text) {
                continue;
            }
            if !installed(&raster, family) {
                eprintln!("skipped {what}: no {family}");
                continue;
            }
            let (buffer, ..) = raster.shape(&over_circle(text), 40.0, LINE, face);
            assert!(
                buffer.metrics().line_height >= 50.0,
                "{what}: no less than a line"
            );
            assert_eq!(raster.past_line(&buffer, 1), 0, "{what} is cut");
        }
        for text in ["\u{c5}\u{1ea4}gy", "\u{d55c}\u{ae00}", "\u{6f22}"] {
            assert_eq!(raster.measure(text, 40.0, LINE).h, 50, "{text}");
        }
    }

    #[test]
    fn latin_letters_of_a_chinese_font_are_not_cut() {
        let mut raster = Text::default();
        for han in [Han::Japanese, Han::HongKong] {
            let (buffer, ..) = raster.shape("hoeng gong", 14.0, LINE, Face::Han(han));
            assert_eq!(raster.past_line(&buffer, 1), 0, "{han:?}");
        }
    }

    #[test]
    fn a_mark_over_its_circle_is_seen() {
        let mut raster = Text::default();
        for (mark, family) in [
            ("\u{e48}", "Noto Sans Thai"),
            ("\u{ec8}", "Noto Sans Lao"),
            ("\u{64e}", "Noto Sans Arabic"),
        ] {
            if !installed(&raster, family) {
                eprintln!("skipped: no {family}");
                continue;
            }
            let ink = |raster: &mut Text, text: &str| {
                let (pixels, _) = raster.pixels(text, 40.0, LINE, Face::Shell, [255; 4]);
                pixels
                    .iter()
                    .skip(3)
                    .step_by(4)
                    .filter(|a| **a > 128)
                    .count()
            };
            let circle = ink(&mut raster, "\u{25cc}");
            assert!(ink(&mut raster, &over_circle(mark)) > circle, "{family}");
        }
    }

    /// A line per script, to SUBLINE_CHECK_SHOTS: run by hand.
    #[test]
    #[ignore]
    fn every_script_in_a_picture() {
        let dir = std::path::PathBuf::from(
            std::env::var_os("SUBLINE_CHECK_SHOTS").expect("SUBLINE_CHECK_SHOTS"),
        );
        std::fs::create_dir_all(&dir).unwrap();
        let mut raster = Text::default();
        const ROW: i32 = 90;
        const COLUMNS: i32 = 2;
        let (w, h) = (
            640 * COLUMNS,
            ROW * (LINES.len() as u32).div_ceil(COLUMNS as u32) as i32,
        );
        let mut picture =
            image::RgbaImage::from_pixel(w as u32, h as u32, image::Rgba([30, 30, 30, 255]));
        for (i, (what, face, text, _)) in LINES.into_iter().enumerate() {
            let cell = (i as i32 % COLUMNS * 640, i as i32 / COLUMNS * ROW);
            let text = over_circle(text);
            let (families, missing) = drawn_in(&mut raster, &text, face);
            let (buffer, ..) = raster.shape(&text, 40.0, LINE, face);
            println!("{what}: {} past its line", raster.past_line(&buffer, 1));
            let about = format!(
                "{what}: {}{}",
                families.join(", "),
                if missing { " MISSING" } else { "" }
            );
            for (text, size, face, x) in
                [(&*about, 13.0, Face::Shell, 8), (&*text, 40.0, face, 330)]
            {
                let (pixels, (pw, ph)) = raster.pixels(text, size, LINE, face, [255; 4]);
                let y0 = cell.1 + (ROW - ph) / 2;
                for (n, p) in pixels.as_chunks::<4>().0.iter().enumerate() {
                    let (x, y) = (cell.0 + x + n as i32 % pw, y0 + n as i32 / pw);
                    if x < w && (0..h).contains(&y) {
                        let v = p[3].max(if n as i32 / pw == 0 || n as i32 / pw == ph - 1 {
                            60
                        } else {
                            30
                        });
                        picture.put_pixel(x as u32, y as u32, image::Rgba([v, v, v, 255]));
                    }
                }
            }
        }
        picture.save(dir.join("scripts.png")).unwrap();
    }
}
