use std::collections::HashMap;

use cosmic_text::{
    Attrs, Buffer, Color, Family, FontSystem, Metrics, Shaping, SwashCache, Weight, Wrap,
};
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

use crate::status::Glyph;

struct Text {
    fonts: FontSystem,
    cache: SwashCache,
    mono: bool,
}

impl Default for Text {
    fn default() -> Self {
        let mut db = cosmic_text::fontdb::Database::new();
        db.load_system_fonts();
        db.set_monospace_family("Noto Sans Mono");
        db.set_sans_serif_family("Open Sans");
        db.set_serif_family("DejaVu Serif");
        families(&mut db, system_family);
        monospaced_only(&mut db, &system_monospaced());
        let locale = sys_locale::get_locale().unwrap_or_else(|| "en-US".into());
        Self {
            fonts: FontSystem::new_with_locale_and_db(locale, db),
            cache: SwashCache::new(),
            mono: false,
        }
    }
}

/// The first families of fontconfig's order for monospace.
fn system_monospaced() -> Vec<String> {
    let Ok(out) = std::process::Command::new("fc-match")
        .args(["-s", "-f", "%{family[0]}\\n", "monospace"])
        .stdin(std::process::Stdio::null())
        .output()
    else {
        return Vec::new();
    };
    let mut names: Vec<String> = Vec::new();
    for name in String::from_utf8_lossy(&out.stdout).lines() {
        if names.len() == MONOSPACED_KEPT {
            break;
        }
        if !name.is_empty() && !names.iter().any(|n| n == name) {
            names.push(name.to_owned());
        }
    }
    names
}

const MONOSPACED_KEPT: usize = 4;

/// Only the monospace family and `keep` stay monospaced. cosmic-text opens, and keeps open, every
/// monospaced face to rank them for a word its monospace family can't show whole.
fn monospaced_only(db: &mut cosmic_text::fontdb::Database, keep: &[String]) {
    let mono = db
        .family_name(&cosmic_text::fontdb::Family::Monospace)
        .to_owned();
    let kept = |f: &cosmic_text::fontdb::FaceInfo| {
        f.families
            .iter()
            .any(|(n, _)| *n == mono || keep.contains(n))
    };
    let others: Vec<_> = db
        .faces()
        .filter(|f| f.monospaced && !kept(f))
        .cloned()
        .collect();
    for mut face in others {
        db.remove_face(face.id);
        face.monospaced = false;
        db.push_face_info(face);
    }
}

/// The family fontconfig gives for `alias`: its rules (bindings, priorities, conditions) are more
/// than the font database reads of them.
fn system_family(alias: &str) -> Option<String> {
    let out = std::process::Command::new("fc-match")
        .args(["-f", "%{family[0]}", alias])
        .stdin(std::process::Stdio::null())
        .output()
        .ok()?;
    let name = String::from_utf8(out.stdout).ok()?.trim().to_owned();
    (out.status.success() && !name.is_empty()).then_some(name)
}

/// Text is in the system's sans-serif and monospace (`system` answers for each), where the
/// database has them. cosmic-text otherwise asks for families of its own by name; where its
/// monospaced one is missing, the first monospaced family there is, or text falls back to a
/// proportional one.
fn families(db: &mut cosmic_text::fontdb::Database, system: impl Fn(&str) -> Option<String>) {
    let have = |db: &cosmic_text::fontdb::Database, name: &str| {
        db.faces()
            .any(|f| f.families.iter().any(|(n, _)| n == name))
    };
    if let Some(name) = system("sans-serif").filter(|n| have(db, n)) {
        db.set_sans_serif_family(name);
    }
    if let Some(name) = system("monospace").filter(|n| have(db, n)) {
        db.set_monospace_family(name);
        return;
    }
    let wanted = db
        .family_name(&cosmic_text::fontdb::Family::Monospace)
        .to_owned();
    if have(db, &wanted) {
        return;
    }
    let found = db
        .faces()
        .filter(|f| f.monospaced && !f.post_script_name.contains("Emoji"))
        .filter_map(|f| f.families.first().map(|(n, _)| n.clone()))
        .min();
    if let Some(name) = found {
        db.set_monospace_family(name);
    }
}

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

pub struct Label {
    buffer: MemoryRenderBuffer,
    pixels: (i32, i32),
    pub size: Size<i32, Logical>,
    /// How far (logical) a halo reaches past `size` on every side.
    pad: i32,
}

impl Label {
    fn area(&self) -> i64 {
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
    fn shape(&mut self, text: &str, size: f32, block: Block) -> (Buffer, f32, usize) {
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
        let family = if self.mono {
            Family::Monospace
        } else {
            Family::SansSerif
        };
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
        let (_, w, lines) = self.shape(text, size, block);
        Size::from((
            w.ceil() as i32,
            lines.max(1) as i32 * (size * 1.25).ceil() as i32,
        ))
    }

    /// `size` is the font size in logical pixels; the buffer is drawn at `scale` for sharpness.
    /// A `halo` (premultiplied) with any alpha is a soft shadow of that colour around the glyphs.
    fn render(
        &mut self,
        text: &str,
        size: f32,
        color: [u8; 4],
        scale: f64,
        block: Block,
        halo: [u8; 4],
    ) -> Label {
        let px = size * scale as f32;
        let scaled = Block {
            width: (block.width as f64 * scale).round() as i32,
            ..block
        };
        let (mut buffer, w, lines) = self.shape(text, px, scaled);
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

/// The glyphs `pixels` (`w` by `h`, Argb8888 premultiplied) over their own shadow: their
/// coverage, spread a little and blurred over `pad` px, in `halo` (RGBA premultiplied).
fn haloed(pixels: &[u8], (w, h): (i32, i32), pad: i32, halo: [u8; 4]) -> (Vec<u8>, (i32, i32)) {
    let (pw, ph) = (w + 2 * pad, h + 2 * pad);
    let mut mask = vec![0f32; (pw * ph) as usize];
    for y in 0..h {
        for x in 0..w {
            mask[((y + pad) * pw + x + pad) as usize] =
                pixels[((y * w + x) * 4 + 3) as usize] as f32 / 255.0;
        }
    }
    let r = (pad / 2).max(1);
    for _ in 0..2 {
        blur(&mut mask, pw, ph, r, true);
        blur(&mut mask, pw, ph, r, false);
    }
    let mut out = vec![0u8; (pw * ph * 4) as usize];
    for y in 0..ph {
        for x in 0..pw {
            let i = (y * pw + x) as usize;
            let cover = (mask[i] * 5.0).min(1.0);
            let mut px = [halo[2], halo[1], halo[0], halo[3]].map(|c| c as f32 * cover);
            let (gx, gy) = (x - pad, y - pad);
            if gx >= 0 && gy >= 0 && gx < w && gy < h {
                let j = ((gy * w + gx) * 4) as usize;
                let a = pixels[j + 3] as f32 / 255.0;
                for (k, c) in px.iter_mut().enumerate() {
                    *c = pixels[j + k] as f32 + *c * (1.0 - a);
                }
            }
            out[i * 4..i * 4 + 4].copy_from_slice(&px.map(|c| c.round().min(255.0) as u8));
        }
    }
    (out, (pw, ph))
}

/// A box blur `r` px each way along rows (`across`) or columns, in place.
fn blur(mask: &mut [f32], w: i32, h: i32, r: i32, across: bool) {
    let (len, lines) = if across { (w, h) } else { (h, w) };
    let at = |line: i32, i: i32| {
        if across {
            (line * w + i) as usize
        } else {
            (i * w + line) as usize
        }
    };
    let mut row = vec![0f32; len as usize];
    let n = (2 * r + 1) as f32;
    for line in 0..lines {
        for i in 0..len {
            row[i as usize] = mask[at(line, i)];
        }
        let mut sum: f32 = (0..=r.min(len - 1)).map(|i| row[i as usize]).sum();
        for i in 0..len {
            mask[at(line, i)] = sum / n;
            if i + r + 1 < len {
                sum += row[(i + r + 1) as usize];
            }
            if i - r >= 0 {
                sum -= row[(i - r) as usize];
            }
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
            .chunks_exact(4)
            .flat_map(|p| [p[2], p[1], p[0], p[3]])
            .collect();
        Label::from_pixels(&bgra, (w as i32, h as i32), size)
    }
}

/// A filled rounded rectangle (`radius` and `size` logical, `color` premultiplied RGBA).
fn rounded(size: Size<i32, Logical>, radius: i32, color: [u8; 4], scale: f64) -> Label {
    let (w, h) = (
        ((size.w as f64 * scale).round() as i32).max(1),
        ((size.h as f64 * scale).round() as i32).max(1),
    );
    let pixels = rounded_pixels(w, h, radius as f64 * scale, color);
    let buffer = MemoryRenderBuffer::from_slice(
        &pixels,
        Fourcc::Argb8888,
        (w, h),
        1,
        Transform::Normal,
        None,
    );
    Label {
        buffer,
        pixels: (w, h),
        size,
        pad: 0,
    }
}

/// The outline of a rounded rectangle, `width` px wide, nothing inside it.
fn ring(size: Size<i32, Logical>, radius: i32, width: i32, color: [u8; 4], scale: f64) -> Label {
    let (w, h) = (
        ((size.w as f64 * scale).round() as i32).max(1),
        ((size.h as f64 * scale).round() as i32).max(1),
    );
    let pixels = ring_pixels(w, h, radius, width, color, scale);
    let buffer = MemoryRenderBuffer::from_slice(
        &pixels,
        Fourcc::Argb8888,
        (w, h),
        1,
        Transform::Normal,
        None,
    );
    Label {
        buffer,
        pixels: (w, h),
        size,
        pad: 0,
    }
}

/// A ring's pixels, `w` by `h`, in BGRA.
fn ring_pixels(w: i32, h: i32, radius: i32, width: i32, color: [u8; 4], scale: f64) -> Vec<u8> {
    let (r, e) = (radius as f64 * scale, (width as f64 * scale).max(1.0));
    let outer = rounded_pixels(w, h, r, [255; 4]);
    let mut pixels = vec![0u8; (w * h * 4) as usize];
    for y in 0..h {
        for x in 0..w {
            let i = ((y * w + x) * 4) as usize;
            let inner = coverage(
                x as f64 - e,
                y as f64 - e,
                w as f64 - 2.0 * e,
                h as f64 - 2.0 * e,
                (r - e).max(0.0),
            );
            let c = (outer[i + 3] as f64 / 255.0 - inner).max(0.0);
            let [cr, cg, cb, ca] = color.map(|v| (v as f64 * c).round() as u8);
            pixels[i..i + 4].copy_from_slice(&[cb, cg, cr, ca]);
        }
    }
    pixels
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Corner {
    TopLeft,
    TopRight,
    BottomLeft,
    BottomRight,
}

/// A ring twice `radius` square, cut to `corner`'s quarter.
fn ring_corner(corner: Corner, radius: i32, width: i32, color: [u8; 4], scale: f64) -> Label {
    let w = ((2 * radius) as f64 * scale).round().max(2.0) as i32;
    let h = w;
    let source = ring_pixels(w, h, radius, width, color, scale);
    let (qw, qh) = (w / 2, h / 2);
    let (x0, y0) = match corner {
        Corner::TopLeft => (0, 0),
        Corner::TopRight => (w - qw, 0),
        Corner::BottomLeft => (0, h - qh),
        Corner::BottomRight => (w - qw, h - qh),
    };
    let mut pixels = vec![0u8; (qw * qh * 4) as usize];
    for y in 0..qh {
        let from = (((y0 + y) * w + x0) * 4) as usize;
        pixels[(y * qw * 4) as usize..((y + 1) * qw * 4) as usize]
            .copy_from_slice(&source[from..from + (qw * 4) as usize]);
    }
    let buffer = MemoryRenderBuffer::from_slice(
        &pixels,
        Fourcc::Argb8888,
        (qw, qh),
        1,
        Transform::Normal,
        None,
    );
    Label {
        buffer,
        pixels: (qw, qh),
        size: (radius, radius).into(),
        pad: 0,
    }
}

/// How much of the pixel at (`x`, `y`) a rounded rectangle `w` by `h` from the origin covers.
fn coverage(x: f64, y: f64, w: f64, h: f64, r: f64) -> f64 {
    if w <= 0.0 || h <= 0.0 {
        return 0.0;
    }
    let (px, py) = (x + 0.5, y + 0.5);
    if px < 0.0 || py < 0.0 || px > w || py > h {
        return 0.0;
    }
    let r = r.min(w.min(h) / 2.0);
    let dx = (r - px).max(px - (w - r)).max(0.0);
    let dy = (r - py).max(py - (h - r)).max(0.0);
    (r + 0.5 - corner(dx, dy)).clamp(0.0, 1.0)
}

/// How far from the corner circle's middle: only the corners need the root, the edges and
/// the middle (most of a big shape) are a straight distance.
fn corner(dx: f64, dy: f64) -> f64 {
    if dx == 0.0 {
        dy
    } else if dy == 0.0 {
        dx
    } else {
        dx.hypot(dy)
    }
}

/// `w` by `h` Argb8888 pixels of a rounded rectangle with corners `radius` px.
fn rounded_pixels(w: i32, h: i32, radius: f64, color: [u8; 4]) -> Vec<u8> {
    let r = radius.min(w.min(h) as f64 / 2.0);
    let (wu, hu) = (w.max(0) as usize, h.max(0) as usize);
    let mut pixels = vec![0u8; wu * hu * 4];
    let outside = |p: f64, side: f64| (r - p).max(p - (side - r)).max(0.0);
    let tint = |coverage: f64| {
        let [cr, cg, cb, ca] = color.map(|c| (c as f64 * coverage).round() as u8);
        [cb, cg, cr, ca]
    };
    // Between the corners a row is one colour, and the rows between them are all the same.
    let dxs: Vec<f64> = (0..w).map(|x| outside(x as f64 + 0.5, w as f64)).collect();
    let middle = dxs
        .iter()
        .position(|&d| d == 0.0)
        .map(|a| (a, dxs.iter().rposition(|&d| d == 0.0).unwrap_or(a)));
    let mut straight: Option<usize> = None;
    for y in 0..hu {
        let dy = outside(y as f64 + 0.5, h as f64);
        let row = y * wu * 4;
        if dy == 0.0
            && let Some(first) = straight
        {
            pixels.copy_within(first..first + wu * 4, row);
            continue;
        }
        let mut last = (f64::NAN, [0u8; 4]);
        let mut x = 0;
        while x < wu {
            if let Some((a, b)) = middle.filter(|&(a, _)| x == a) {
                let coverage = (r + 0.5 - dy).clamp(0.0, 1.0);
                if coverage > 0.0 {
                    let px = tint(coverage);
                    pixels[row + a * 4..row + (b + 1) * 4]
                        .chunks_exact_mut(4)
                        .for_each(|p| p.copy_from_slice(&px));
                }
                x = b + 1;
                continue;
            }
            let coverage = (r + 0.5 - corner(dxs[x], dy)).clamp(0.0, 1.0);
            if coverage > 0.0 {
                if coverage != last.0 {
                    last = (coverage, tint(coverage));
                }
                pixels[row + x * 4..row + x * 4 + 4].copy_from_slice(&last.1);
            }
            x += 1;
        }
        if dy == 0.0 {
            straight = Some(row);
        }
    }
    pixels
}

/// Every label and shape the shell draws, rasterized once, and every block it measures, measured
/// once, kept while it is in use: an entry no display used in its last frame is dropped at a
/// frame's end, so text that changes (the clock, a search, a message) does not pile up. What is drawn once and
/// kept as pixels elsewhere (home, the keyboard) is held instead, by its owner, until that owner lets it go. The few big
/// shapes and figures used last (the overview's empty cells) stay a while unused, being slow to rasterize.
#[derive(Default)]
pub struct Paint {
    text: Text,
    labels: HashMap<(String, u32, [u8; 4], u64, Block, [u8; 4]), (Label, u64)>,
    shapes: HashMap<(i32, i32, i32, [u8; 4], u64), (Label, u64)>,
    /// By shape and line width, and which corner alone (`Corner`) or none for the whole ring.
    rings: HashMap<((i32, i32, i32, [u8; 4], u64), i32, Option<Corner>), (Label, u64)>,
    sizes: HashMap<(String, u32, Block), (Size<i32, Logical>, u64)>,
    /// By glyph, scale and the look's generation: glyphs are drawn in its colours.
    glyphs: HashMap<(Glyph, u64, u64), (Label, u64)>,
    figures: HashMap<(u64, u64), (Label, u64)>,
    frame: u64,
    /// Each display's last frame, by name: what it used then is kept until it draws again.
    drawn: Vec<(String, u64)>,
    holding: Option<Hold>,
    /// Bytes of pixels dropped since the allocator was last asked to give memory back.
    dropped: i64,
    /// A trim is waiting for the screen to rest.
    trim_asked: bool,
    /// How many big shapes have been rasterized.
    pub big_shape_bakes: u64,
    /// How many status glyphs have been rasterized.
    pub glyph_bakes: u64,
    /// How many figures (gauges, charts) have been rasterized.
    pub figure_bakes: u64,
    /// What the caches made anew, by `RASTER_KINDS`: their misses, counted for `perf`.
    pub rasters: [u64; 5],
    /// `appearance.text_scale`; 0 until set, as 1.
    text_scale: f32,
}

/// The kinds of `Paint::rasters`: labels (text), shapes (and rings), status glyphs, figures, and
/// texts measured.
pub const RASTER_KINDS: [&str; 5] = ["labels", "shapes", "glyphs", "figures", "measures"];

/// A big picture kept unused a while, by its cache's key.
#[derive(PartialEq)]
enum Spare {
    Shape((i32, i32, i32, [u8; 4], u64)),
    Figure((u64, u64)),
}

/// A shape is big from this many pixels on.
const BIG: i64 = 256 * 256;
/// The most big shapes and figures, and their bytes, kept unused.
const SPARE_SHAPES: usize = 6;
const SPARE_BYTES: i64 = 48 << 20;
/// Pixels dropped before the allocator gives back the free pages it keeps.
const TRIM_BYTES: i64 = 4 << 20;

/// Who holds what it drew once into a texture of its own.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Hold {
    Home,
    Osk,
}

impl Hold {
    /// The frame stamp of what it holds: never the current frame, never dropped.
    fn stamp(self) -> u64 {
        u64::MAX - self as u64
    }
}

impl Paint {
    /// Every text drawn and measured from now on is `scale` times its size; what was is let go.
    /// Whether it changed.
    pub fn set_text_scale(&mut self, scale: f64) -> bool {
        let scale = scale as f32;
        if self.text_scale == scale || (self.text_scale == 0.0 && scale == 1.0) {
            return false;
        }
        self.text_scale = scale;
        self.labels.clear();
        self.sizes.clear();
        true
    }

    /// The system's families changed: they are asked for again, and what was drawn is let go.
    pub fn fonts_changed(&mut self) {
        self.text = Text {
            mono: self.text.mono,
            ..Text::default()
        };
        self.labels.clear();
        self.sizes.clear();
    }

    /// Every text drawn and measured from now on is monospaced, or not; what was is let go.
    /// Whether it changed.
    pub fn set_mono(&mut self, mono: bool) -> bool {
        if self.text.mono == mono {
            return false;
        }
        self.text.mono = mono;
        self.labels.clear();
        self.sizes.clear();
        true
    }

    /// What text sizes are multiplied by.
    pub fn text_scale(&self) -> f32 {
        if self.text_scale == 0.0 {
            1.0
        } else {
            self.text_scale
        }
    }

    fn sized(&self, size: f32) -> f32 {
        if self.text_scale == 0.0 {
            size
        } else {
            size * self.text_scale
        }
    }

    pub fn label(&mut self, text: &str, size: f32, color: [u8; 4], scale: f64) -> &Label {
        self.block(text, size, color, scale, LINE)
    }

    pub fn block(
        &mut self,
        text: &str,
        size: f32,
        color: [u8; 4],
        scale: f64,
        block: Block,
    ) -> &Label {
        self.haloed(text, size, color, scale, block, [0; 4])
    }

    /// A label over a soft shadow in `halo` (premultiplied; its alpha the shadow's strength), for text on a
    /// picture of any brightness. It is drawn at its place like any label; the shadow reaches past.
    pub fn haloed(
        &mut self,
        text: &str,
        size: f32,
        color: [u8; 4],
        scale: f64,
        block: Block,
        halo: [u8; 4],
    ) -> &Label {
        let key = (
            text.to_owned(),
            (size * 100.0) as u32,
            color,
            (scale * 100.0) as u64,
            block,
            halo,
        );
        let frame = self.stamp();
        let sized = self.sized(size);
        let Self {
            text: raster,
            labels,
            rasters,
            ..
        } = self;
        let entry = labels.entry(key).or_insert_with(|| {
            rasters[0] += 1;
            (raster.render(text, sized, color, scale, block, halo), frame)
        });
        entry.1 = entry.1.max(frame);
        &entry.0
    }

    pub fn rounded(
        &mut self,
        size: Size<i32, Logical>,
        radius: i32,
        color: [u8; 4],
        scale: f64,
    ) -> &Label {
        let key = (size.w, size.h, radius, color, (scale * 100.0) as u64);
        let frame = self.stamp();
        let Self {
            shapes,
            big_shape_bakes,
            rasters,
            ..
        } = self;
        let entry = shapes.entry(key).or_insert_with(|| {
            rasters[1] += 1;
            let label = rounded(size, radius, color, scale);
            if label.area() >= BIG {
                *big_shape_bakes += 1;
            }
            (label, frame)
        });
        entry.1 = entry.1.max(frame);
        &entry.0
    }

    /// A rounded rectangle's outline alone, for a card whose fill lets what is under it show.
    pub fn ring(
        &mut self,
        size: Size<i32, Logical>,
        radius: i32,
        width: i32,
        color: [u8; 4],
        scale: f64,
    ) -> &Label {
        let key = (size.w, size.h, radius, color, (scale * 100.0) as u64);
        let frame = self.stamp();
        let Self { rings, rasters, .. } = self;
        let entry = rings.entry((key, width, None)).or_insert_with(|| {
            rasters[1] += 1;
            (ring(size, radius, width, color, scale), frame)
        });
        entry.1 = entry.1.max(frame);
        &entry.0
    }

    /// One corner of a ring `radius` round, `radius` square: with straight lines, a ring of any
    /// size that may leave a stretch out.
    pub fn ring_corner(
        &mut self,
        corner: Corner,
        radius: i32,
        width: i32,
        color: [u8; 4],
        scale: f64,
    ) -> &Label {
        let key = (radius, radius, radius, color, (scale * 100.0) as u64);
        let frame = self.stamp();
        let Self { rings, rasters, .. } = self;
        let entry = rings.entry((key, width, Some(corner))).or_insert_with(|| {
            rasters[1] += 1;
            (ring_corner(corner, radius, width, color, scale), frame)
        });
        entry.1 = entry.1.max(frame);
        &entry.0
    }

    pub fn glyph(&mut self, glyph: Glyph, scale: f64) -> &Label {
        let frame = self.stamp();
        let Self {
            glyphs,
            glyph_bakes,
            rasters,
            ..
        } = self;
        let entry = glyphs
            .entry((glyph, (scale * 100.0) as u64, crate::look::generation()))
            .or_insert_with(|| {
                *glyph_bakes += 1;
                rasters[2] += 1;
                (glyph.raster(scale), frame)
            });
        entry.1 = entry.1.max(frame);
        &entry.0
    }

    /// A picture drawn by `make` at `scale`, kept by `key`: whatever tells it from every other.
    pub fn figure(&mut self, key: u64, scale: f64, make: impl FnOnce() -> Label) -> &Label {
        let frame = self.stamp();
        let Self {
            figures,
            figure_bakes,
            rasters,
            ..
        } = self;
        let entry = figures
            .entry((key, (scale * 100.0) as u64))
            .or_insert_with(|| {
                *figure_bakes += 1;
                rasters[3] += 1;
                (make(), frame)
            });
        entry.1 = entry.1.max(frame);
        &entry.0
    }

    pub fn width(&mut self, text: &str, size: f32) -> i32 {
        self.measure(text, size, LINE).w
    }

    /// `text` cut with an ellipsis to fit `width` logical px at `size`.
    pub fn fit(&mut self, text: &str, size: f32, width: i32) -> String {
        if self.measure(text, size, LINE).w <= width {
            return text.to_owned();
        }
        let chars: Vec<char> = text.chars().collect();
        let cut = |n: usize| format!("{}…", chars[..n].iter().collect::<String>().trim_end());
        // The first `fits` characters fit with the ellipsis; `fits + 1` and more do not.
        let (mut fits, mut over) = (0, chars.len());
        while over - fits > 1 {
            let mid = (fits + over) / 2;
            if self.measure(&cut(mid), size, LINE).w <= width {
                fits = mid;
            } else {
                over = mid;
            }
        }
        cut(fits)
    }

    pub fn measure(&mut self, text: &str, size: f32, block: Block) -> Size<i32, Logical> {
        let frame = self.stamp();
        let sized = self.sized(size);
        let Self {
            text: raster,
            sizes,
            rasters,
            ..
        } = self;
        let entry = sizes
            .entry((text.to_owned(), (size * 100.0) as u32, block))
            .or_insert_with(|| {
                rasters[4] += 1;
                (raster.measure(text, sized, block), frame)
            });
        entry.1 = entry.1.max(frame);
        entry.0
    }

    /// The frame of the display `name` is done; `displays` are those there are.
    pub fn end_frame(&mut self, name: &str, displays: &[String]) {
        let now = self.frame;
        self.drawn
            .retain(|(n, _)| n != name && displays.contains(n));
        self.drawn.push((name.to_owned(), now));
        let frame = self.drawn.iter().map(|(_, f)| *f).min().unwrap_or(now);
        let kept = |stamp: u64| stamp >= frame;
        let mut dropped = 0;
        let mut keep = |e: &(Label, u64)| {
            if !kept(e.1) {
                dropped += e.0.area() * 4;
            }
            kept(e.1)
        };
        self.labels.retain(|_, e| keep(e));
        let shapes = self
            .shapes
            .iter()
            .filter(|(_, e)| !kept(e.1) && e.0.area() >= BIG)
            .map(|(k, e)| (Spare::Shape(*k), e.1, e.0.area() * 4));
        let figures = self
            .figures
            .iter()
            .filter(|(_, e)| !kept(e.1) && e.0.area() >= BIG)
            .map(|(k, e)| (Spare::Figure(*k), e.1, e.0.area() * 4));
        let mut spare: Vec<_> = shapes.chain(figures).collect();
        spare.sort_by_key(|s| std::cmp::Reverse(s.1));
        let mut bytes = 0;
        spare.retain(|s| {
            bytes += s.2;
            bytes <= SPARE_BYTES
        });
        spare.truncate(SPARE_SHAPES);
        self.shapes
            .retain(|k, e| spare.iter().any(|s| s.0 == Spare::Shape(*k)) || keep(e));
        self.rings.retain(|_, e| keep(e));
        self.glyphs.retain(|_, e| keep(e));
        self.figures
            .retain(|k, e| spare.iter().any(|s| s.0 == Spare::Figure(*k)) || keep(e));
        self.sizes.retain(|_, e| kept(e.1));
        self.dropped += dropped;
        self.frame += 1;
    }

    /// What each cache keeps, for `subline msg mem`: the measured sizes as their entries' bytes.
    pub fn memory(&self) -> Vec<subline_ipc::MemRow> {
        fn row<'a>(
            name: &str,
            entries: impl Iterator<Item = &'a (Label, u64)>,
        ) -> subline_ipc::MemRow {
            let (count, bytes) =
                entries.fold((0, 0), |(n, b), e| (n + 1, b + e.0.area() as u64 * 4));
            subline_ipc::MemRow {
                name: name.to_owned(),
                count,
                bytes,
                gpu: false,
            }
        }
        let sizes = self
            .sizes
            .keys()
            .map(|k| {
                (k.0.len()
                    + std::mem::size_of::<((String, u32, Block), (Size<i32, Logical>, u64))>())
                    as u64
            })
            .sum();
        vec![
            row("labels", self.labels.values()),
            row("shapes", self.shapes.values().chain(self.rings.values())),
            row("glyphs", self.glyphs.values()),
            row("figures", self.figures.values()),
            subline_ipc::MemRow {
                name: "text sizes".into(),
                count: self.sizes.len() as u64,
                bytes: sizes,
                gpu: false,
            },
        ]
    }

    /// Enough was dropped to give memory back, and nobody was told yet: once, until `trim`.
    pub fn trim_wanted(&mut self) -> bool {
        let wanted = self.dropped >= TRIM_BYTES && !self.trim_asked;
        self.trim_asked |= wanted;
        wanted
    }

    /// Gives the heap's free pages back; between frames, as it walks every arena.
    pub fn trim(&mut self) {
        self.dropped = 0;
        self.trim_asked = false;
        give_back();
    }

    /// From here until `hold_end` what is used is held by `hold`; what it held before and does
    /// not use now goes at the frame's end like the rest.
    pub fn hold_begin(&mut self, hold: Hold) {
        self.release(hold);
        self.hold_more(hold);
    }

    /// From here until `hold_end` what is used is held by `hold`, as well as what it holds.
    pub fn hold_more(&mut self, hold: Hold) {
        self.holding = Some(hold);
    }

    /// What `hold` holds goes at the frame's end unless used.
    pub fn release(&mut self, hold: Hold) {
        let (held, frame) = (hold.stamp(), self.frame);
        for e in self
            .labels
            .values_mut()
            .map(|e| &mut e.1)
            .chain(self.shapes.values_mut().map(|e| &mut e.1))
            .chain(self.sizes.values_mut().map(|e| &mut e.1))
            .chain(self.glyphs.values_mut().map(|e| &mut e.1))
            .chain(self.figures.values_mut().map(|e| &mut e.1))
        {
            if *e == held {
                *e = frame;
            }
        }
    }

    pub fn hold_end(&mut self) {
        self.holding = None;
    }

    fn stamp(&self) -> u64 {
        self.holding.map_or(self.frame, Hold::stamp)
    }
}

/// The heap's free pages back to the system: glibc keeps what is freed below its top.
fn give_back() {
    #[cfg(all(target_os = "linux", target_env = "gnu"))]
    // Safety: no arguments to get wrong; it only walks the allocator's own lists.
    unsafe {
        libc::malloc_trim(0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every pixel on its own, as the shape is defined.
    fn rounded_pixel_by_pixel(w: i32, h: i32, radius: f64, color: [u8; 4]) -> Vec<u8> {
        let r = radius.min(w.min(h) as f64 / 2.0);
        let mut pixels = vec![0u8; (w * h * 4) as usize];
        for y in 0..h {
            for x in 0..w {
                let (px, py) = (x as f64 + 0.5, y as f64 + 0.5);
                let dx = (r - px).max(px - (w as f64 - r)).max(0.0);
                let dy = (r - py).max(py - (h as f64 - r)).max(0.0);
                let coverage = (r + 0.5 - corner(dx, dy)).clamp(0.0, 1.0);
                let [cr, cg, cb, ca] = color.map(|c| (c as f64 * coverage).round() as u8);
                let i = ((y * w + x) * 4) as usize;
                pixels[i..i + 4].copy_from_slice(&[cb, cg, cr, ca]);
            }
        }
        pixels
    }

    #[test]
    fn a_rounded_shape_is_the_same_as_drawn_pixel_by_pixel() {
        let color = [200, 120, 40, 230];
        for (w, h, r) in [
            (1, 1, 0.0),
            (6, 6, 3.0),
            (40, 12, 6.0),
            (961, 36, 9.0),
            (37, 80, 12.5),
            (20, 20, 0.0),
            (5, 30, 40.0),
            (100, 3, 1.5),
        ] {
            assert_eq!(
                rounded_pixels(w, h, r, color),
                rounded_pixel_by_pixel(w, h, r, color),
                "{w}x{h} r{r}"
            );
        }
    }

    /// What `draw::rounded_slab` puts together: the ends of short shapes and a solid middle.
    #[test]
    fn a_rounded_shapes_ends_are_the_same_at_any_height() {
        let (w, r, color) = (40, 12.0, [33, 36, 41, 247]);
        let row = |p: &[u8], y: i32| p[(y * w * 4) as usize..((y + 1) * w * 4) as usize].to_vec();
        let top = rounded_pixels(w, 24, r, color);
        let bottom = rounded_pixels(w, 25, r, color);
        for h in [25, 26, 100] {
            let whole = rounded_pixels(w, h, r, color);
            for y in 0..12 {
                assert_eq!(row(&whole, y), row(&top, y), "top row {y} at {h}");
                assert_eq!(
                    row(&whole, h - 1 - y),
                    row(&bottom, 24 - y),
                    "bottom row {y} at {h}"
                );
            }
            for y in 12..h - 12 {
                assert!(
                    row(&whole, y).chunks(4).all(|p| p == [41, 36, 33, 247]),
                    "middle row {y} at {h} is solid"
                );
            }
        }
    }

    #[test]
    fn a_halo_reaches_past_the_text_and_leaves_its_size() {
        let mut paint = Paint::default();
        let plain = paint.label("Mm", 13.0, [255; 4], 1.0);
        let (size, pixels) = (plain.size, plain.pixels);
        let haloed = paint.haloed("Mm", 13.0, [255; 4], 1.0, LINE, [0, 0, 0, 180]);
        assert_eq!(haloed.size, size, "laid out as the text alone");
        let pad = haloed.pad;
        assert!(pad > 0 && haloed.pixels == (pixels.0 + 2 * pad, pixels.1 + 2 * pad));
        assert!(
            paint.haloed("Mm", 13.0, [255; 4], 1.0, LINE, [0; 4]).pad == 0,
            "no halo without alpha"
        );
    }

    #[test]
    fn text_is_in_the_systems_families_where_they_are_installed() {
        use cosmic_text::fontdb::Family;
        let mut db = FontSystem::new().into_locale_and_db().1;
        let (sans, mono) = (
            db.family_name(&Family::SansSerif).to_owned(),
            db.family_name(&Family::Monospace).to_owned(),
        );
        let Some(other) = db
            .faces()
            .filter_map(|f| f.families.first().map(|(n, _)| n.clone()))
            .find(|n| *n != sans && *n != mono)
        else {
            return;
        };
        families(&mut db, |alias| {
            Some(if alias == "monospace" {
                other.clone()
            } else {
                "none such".into()
            })
        });
        assert_eq!(db.family_name(&Family::Monospace), other);
        assert_eq!(
            db.family_name(&Family::SansSerif),
            sans,
            "one not installed is not taken"
        );
        families(&mut db, |alias| {
            (alias == "sans-serif").then(|| other.clone())
        });
        assert_eq!(db.family_name(&Family::SansSerif), other);
    }

    #[test]
    fn only_the_monospace_family_and_those_kept_stay_monospaced() {
        use cosmic_text::fontdb::Family;
        let mut db = FontSystem::new().into_locale_and_db().1;
        let mut names = db
            .faces()
            .filter(|f| f.monospaced)
            .filter_map(|f| f.families.first().map(|(n, _)| n.clone()))
            .collect::<Vec<_>>();
        names.sort();
        names.dedup();
        let [mono, kept, ..] = &names[..] else { return };
        db.set_monospace_family(mono);
        let faces = db.len();
        monospaced_only(&mut db, std::slice::from_ref(kept));
        assert_eq!(
            db.len(),
            faces,
            "the others are still there to fall back to"
        );
        assert!(
            db.faces()
                .filter(|f| f.monospaced)
                .all(|f| f.families.iter().any(|(n, _)| n == mono || n == kept))
        );
        assert!(db.faces().any(|f| f.monospaced && f.families[0].0 == *kept));
        assert_eq!(db.family_name(&Family::Monospace), mono);
    }

    #[test]
    fn monospaced_text_is_its_own() {
        let mut paint = Paint::default();
        let sans = paint.measure("iiii", 20.0, LINE).w;
        assert!(paint.set_mono(true) && !paint.set_mono(true));
        let mono = paint.measure("iiii", 20.0, LINE).w;
        assert_eq!(
            mono,
            paint.measure("WWWW", 20.0, LINE).w,
            "every letter as wide"
        );
        assert!(
            mono > sans,
            "narrow letters are wider monospaced: {mono} > {sans}"
        );
        assert!(paint.set_mono(false));
        assert_eq!(paint.measure("iiii", 20.0, LINE).w, sans);
    }

    #[test]
    fn big_shapes_stay_unused_a_while_and_no_more() {
        let mut paint = Paint::default();
        for i in 0..10 {
            paint.rounded((300 + i, 300).into(), 8, [1, 2, 3, 255], 1.0);
            paint.rounded((10, 10).into(), 2, [1, 2, 3, 255], 1.0);
            paint.end_frame("a", &["a".into()]);
            paint.end_frame("a", &["a".into()]);
        }
        assert_eq!(paint.big_shape_bakes, 10);
        assert_eq!(
            paint.shapes.len(),
            SPARE_SHAPES,
            "only the big ones used last, and no small one"
        );
        paint.rounded((309, 300).into(), 8, [1, 2, 3, 255], 1.0);
        paint.rounded((304, 300).into(), 8, [1, 2, 3, 255], 1.0);
        assert_eq!(paint.big_shape_bakes, 10);
        paint.rounded((303, 300).into(), 8, [1, 2, 3, 255], 1.0);
        assert_eq!(paint.big_shape_bakes, 11);
    }

    #[test]
    fn a_big_figure_stays_unused_a_while_and_a_small_one_does_not() {
        let mut paint = Paint::default();
        let pane = || Label::from_pixels(&vec![0; 300 * 300 * 4], (300, 300), (300, 300).into());
        let dot = || Label::from_pixels(&[0; 4 * 4 * 4], (4, 4), (4, 4).into());
        paint.figure(1, 1.0, pane);
        paint.figure(2, 1.0, dot);
        for _ in 0..3 {
            paint.end_frame("a", &["a".into()]);
        }
        paint.figure(1, 1.0, pane);
        paint.figure(2, 1.0, dot);
        assert_eq!(
            paint.figure_bakes, 3,
            "the pane was kept, the dot made again"
        );
    }
}
