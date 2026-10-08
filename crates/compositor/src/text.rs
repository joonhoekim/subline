use cosmic_text::{Attrs, Buffer, Color, Family, FontSystem, Metrics, Shaping, SwashCache};
use smithay::{
    backend::{
        allocator::Fourcc,
        renderer::{
            ImportMem, Renderer,
            element::{
                Kind,
                memory::{MemoryRenderBuffer, MemoryRenderBufferRenderElement},
            },
        },
    },
    utils::{Logical, Point, Rectangle, Size, Transform},
};

/// Shapes and rasterizes shell text (strip, control center, later the OSK) with system fonts.
pub struct Text {
    fonts: FontSystem,
    cache: SwashCache,
}

impl Default for Text {
    fn default() -> Self {
        Self { fonts: FontSystem::new(), cache: SwashCache::new() }
    }
}

/// A piece of text rendered into a buffer, redrawn only when its text, size or scale changes.
pub struct Label {
    key: (String, u32, u64),
    buffer: MemoryRenderBuffer,
    pixels: (i32, i32),
    pub size: Size<i32, Logical>,
}

impl Label {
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
        R: Renderer + ImportMem,
        R::TextureId: Clone + Send + 'static,
    {
        let src = Rectangle::from_size((self.pixels.0 as f64, self.pixels.1 as f64).into());
        MemoryRenderBufferRenderElement::from_buffer(
            renderer,
            loc.to_f64().to_physical(scale),
            &self.buffer,
            Some(alpha),
            Some(src),
            Some(self.size),
            Kind::Unspecified,
        )
        .ok()
    }
}

impl Text {
    /// Width in logical pixels of `text` at `size`, without rasterizing it.
    pub fn width(&mut self, text: &str, size: f32) -> i32 {
        let mut buffer = Buffer::new(&mut self.fonts, Metrics::new(size, (size * 1.25).ceil()));
        buffer.set_size(None, None);
        buffer.set_text(text, &Attrs::new().family(Family::SansSerif), Shaping::Advanced, None);
        buffer.shape_until_scroll(&mut self.fonts, false);
        buffer.layout_runs().map(|run| run.line_w).fold(0.0f32, f32::max).ceil() as i32
    }

    /// `size` is the font size in logical pixels; the buffer is drawn at `scale` for sharpness.
    pub fn label(&mut self, slot: &mut Option<Label>, text: &str, size: f32, color: [u8; 4], scale: f64) {
        let key = (text.to_owned(), u32::from_le_bytes(color), (size as f64 * scale * 100.0) as u64);
        if slot.as_ref().is_some_and(|l| l.key == key) {
            return;
        }
        let px = size * scale as f32;
        let mut buffer = Buffer::new(&mut self.fonts, Metrics::new(px, (px * 1.25).ceil()));
        buffer.set_size(None, None);
        buffer.set_text(text, &Attrs::new().family(Family::SansSerif), Shaping::Advanced, None);
        buffer.shape_until_scroll(&mut self.fonts, false);
        let (w, lines) = buffer.layout_runs().fold((0.0f32, 0), |(w, n), run| (w.max(run.line_w), n + 1));
        let width = (w.ceil() as i32).max(1);
        let height = ((lines.max(1) as f32 * (px * 1.25).ceil()) as i32).max(1);

        let mut pixels = vec![0u8; (width * height * 4) as usize];
        let [r, g, b, a] = color;
        buffer.draw(&mut self.fonts, &mut self.cache, Color::rgba(r, g, b, a), |x, y, w, h, c| {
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
        });

        let logical = Size::from(((width as f64 / scale).round() as i32, (height as f64 / scale).round() as i32));
        let buffer = MemoryRenderBuffer::from_slice(&pixels, Fourcc::Argb8888, (width, height), 1, Transform::Normal, None);
        *slot = Some(Label { key, buffer, pixels: (width, height), size: logical });
    }
}

/// A filled rounded rectangle (`radius` and `size` logical, `color` premultiplied RGBA), redrawn
/// only when one of them or the scale changes.
pub fn rounded(slot: &mut Option<Label>, size: Size<i32, Logical>, radius: i32, color: [u8; 4], scale: f64) {
    let key = (format!("rounded {}x{} r{radius}", size.w, size.h), u32::from_le_bytes(color), (scale * 100.0) as u64);
    if slot.as_ref().is_some_and(|l| l.key == key) {
        return;
    }
    let (w, h) = (((size.w as f64 * scale).round() as i32).max(1), ((size.h as f64 * scale).round() as i32).max(1));
    let r = (radius as f64 * scale).min(w.min(h) as f64 / 2.0);
    let mut pixels = vec![0u8; (w * h * 4) as usize];
    for y in 0..h {
        for x in 0..w {
            // Distance outside the corner circle, antialiased over one pixel.
            let (px, py) = (x as f64 + 0.5, y as f64 + 0.5);
            let dx = (r - px).max(px - (w as f64 - r)).max(0.0);
            let dy = (r - py).max(py - (h as f64 - r)).max(0.0);
            let coverage = (r + 0.5 - dx.hypot(dy)).clamp(0.0, 1.0);
            if coverage == 0.0 {
                continue;
            }
            let i = ((y * w + x) * 4) as usize;
            let [cr, cg, cb, ca] = color.map(|c| (c as f64 * coverage).round() as u8);
            pixels[i..i + 4].copy_from_slice(&[cb, cg, cr, ca]);
        }
    }
    let buffer = MemoryRenderBuffer::from_slice(&pixels, Fourcc::Argb8888, (w, h), 1, Transform::Normal, None);
    *slot = Some(Label { key, buffer, pixels: (w, h), size });
}
