use std::collections::{HashMap, hash_map::Entry};

use smithay::utils::{Logical, Size};

use super::faces::{Face, Text};
use super::label::Look;
use super::raster::{ring, ring_corner, rounded};
use super::{Block, Corner, LINE, Label};
use crate::status::Glyph;

/// Every label and shape the shell draws, rasterized once, and every block it measures, measured
/// once, kept while it is in use: an entry no display used in its last frame is dropped at a
/// frame's end, so text that changes (the clock, a search, a message) does not pile up. What is drawn once and
/// kept as pixels elsewhere (home, the keyboard) is held instead, by its owner, until that owner lets it go. The few big
/// shapes and figures used last (the overview's empty cells) stay a while unused, being slow to rasterize.
#[derive(Default)]
pub struct Paint {
    text: Text,
    labels: HashMap<LabelKey, (Label, u64)>,
    shapes: HashMap<ShapeKey, (Label, u64)>,
    rings: HashMap<RingKey, (Label, u64)>,
    sizes: HashMap<MeasureKey, (Size<i32, Logical>, u64)>,
    /// By glyph, scale and the look's generation: glyphs are drawn in its colours.
    glyphs: HashMap<(Glyph, u64, u64), (Label, u64)>,
    figures: HashMap<(u64, u64), (Label, u64)>,
    frame: u64,
    /// Each display's last frame, by name: what it used then is kept until it draws again.
    drawn: Vec<(String, u64)>,
    holding: Option<PaintHold>,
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
    /// `Text::emoji_drawn`, once asked.
    emoji: Option<bool>,
}

/// The kinds of `Paint::rasters`: labels (text), shapes (and rings), status glyphs, figures, and
/// texts measured.
pub const RASTER_KINDS: [&str; 5] = ["labels", "shapes", "glyphs", "figures", "measures"];

/// A label's text and look; sizes and scales in hundredths.
#[derive(PartialEq, Eq, Hash)]
struct LabelKey {
    text: String,
    size: u32,
    color: [u8; 4],
    scale: u64,
    block: Block,
    halo: [u8; 4],
    face: Face,
}

/// A rounded rectangle; the scale in hundredths.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
struct ShapeKey {
    w: i32,
    h: i32,
    radius: i32,
    color: [u8; 4],
    scale: u64,
}

/// A ring by shape and line width, and which corner alone, or none for the whole ring.
#[derive(PartialEq, Eq, Hash)]
struct RingKey {
    shape: ShapeKey,
    width: i32,
    corner: Option<Corner>,
}

/// A text measured; the size in hundredths.
#[derive(PartialEq, Eq, Hash)]
struct MeasureKey {
    text: String,
    size: u32,
    block: Block,
}

/// A big picture kept unused a while, by its cache's key.
#[derive(PartialEq)]
enum Spare {
    Shape(ShapeKey),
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
pub enum PaintHold {
    Home,
    Osk,
}

impl PaintHold {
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
        self.emoji = None;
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
        let face = Face::Shell;
        self.looking(text, size, scale, block, Look { color, halo, face })
    }

    /// A line in `face`'s font.
    #[cfg_attr(
        not(test),
        expect(dead_code, reason = "for the keys and candidates of input languages")
    )]
    pub fn label_in(
        &mut self,
        text: &str,
        size: f32,
        color: [u8; 4],
        scale: f64,
        face: Face,
    ) -> &Label {
        let halo = [0; 4];
        self.looking(text, size, scale, LINE, Look { color, halo, face })
    }

    fn looking(&mut self, text: &str, size: f32, scale: f64, block: Block, look: Look) -> &Label {
        let key = LabelKey {
            text: text.to_owned(),
            size: (size * 100.0) as u32,
            color: look.color,
            scale: (scale * 100.0) as u64,
            block,
            halo: look.halo,
            face: look.face,
        };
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
            (raster.render(text, sized, scale, block, look), frame)
        });
        entry.1 = entry.1.max(frame);
        &entry.0
    }

    /// A line in `face`'s font. One not drawn yet is drawn only while `make` has any left, one
    /// taken for it: a screenful of new emoji takes longer than a frame.
    pub fn faced(
        &mut self,
        text: &str,
        size: f32,
        color: [u8; 4],
        scale: f64,
        face: Face,
        make: &mut usize,
    ) -> Option<&Label> {
        let key = LabelKey {
            text: text.to_owned(),
            size: (size * 100.0) as u32,
            color,
            scale: (scale * 100.0) as u64,
            block: LINE,
            halo: [0; 4],
            face,
        };
        let frame = self.stamp();
        let sized = self.sized(size);
        let Self {
            text: raster,
            labels,
            rasters,
            ..
        } = self;
        let entry = match labels.entry(key) {
            Entry::Occupied(entry) => entry.into_mut(),
            Entry::Vacant(entry) => {
                *make = make.checked_sub(1)?;
                rasters[0] += 1;
                let label = raster.render(
                    text,
                    sized,
                    scale,
                    LINE,
                    Look {
                        color,
                        halo: [0; 4],
                        face,
                    },
                );
                entry.insert((label, frame))
            }
        };
        entry.1 = entry.1.max(frame);
        Some(&entry.0)
    }

    /// Whether `emoji` comes out in colour here.
    pub fn emoji_drawn(&mut self, emoji: &str) -> bool {
        *self.emoji.get_or_insert_with(|| self.text.emoji_drawn()) && self.text.emoji_has(emoji)
    }

    /// The glyphs kept from drawing text are let go: a panel of thousands of emoji closed.
    pub fn glyphs_forget(&mut self) {
        self.text.cache = cosmic_text::SwashCache::new();
        self.dropped += TRIM_BYTES;
    }

    pub fn rounded(
        &mut self,
        size: Size<i32, Logical>,
        radius: i32,
        color: [u8; 4],
        scale: f64,
    ) -> &Label {
        let key = ShapeKey {
            w: size.w,
            h: size.h,
            radius,
            color,
            scale: (scale * 100.0) as u64,
        };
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
        let key = RingKey {
            shape: ShapeKey {
                w: size.w,
                h: size.h,
                radius,
                color,
                scale: (scale * 100.0) as u64,
            },
            width,
            corner: None,
        };
        let frame = self.stamp();
        let Self { rings, rasters, .. } = self;
        let entry = rings.entry(key).or_insert_with(|| {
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
        let key = RingKey {
            shape: ShapeKey {
                w: radius,
                h: radius,
                radius,
                color,
                scale: (scale * 100.0) as u64,
            },
            width,
            corner: Some(corner),
        };
        let frame = self.stamp();
        let Self { rings, rasters, .. } = self;
        let entry = rings.entry(key).or_insert_with(|| {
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
            .entry(MeasureKey {
                text: text.to_owned(),
                size: (size * 100.0) as u32,
                block,
            })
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
                (k.text.len() + std::mem::size_of::<(MeasureKey, (Size<i32, Logical>, u64))>())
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
    pub fn hold_begin(&mut self, hold: PaintHold) {
        self.release(hold);
        self.hold_more(hold);
    }

    /// From here until `hold_end` what is used is held by `hold`, as well as what it holds.
    pub fn hold_more(&mut self, hold: PaintHold) {
        self.holding = Some(hold);
    }

    /// What `hold` holds goes at the frame's end unless used.
    pub fn release(&mut self, hold: PaintHold) {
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
        self.holding.map_or(self.frame, PaintHold::stamp)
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
    use crate::text::Han;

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
    fn a_label_is_kept_for_each_face() {
        let mut paint = Paint::default();
        for han in [Han::Japanese, Han::Simplified, Han::Japanese] {
            paint.label_in("\u{76f4}", 20.0, [255; 4], 1.0, Face::Han(han));
        }
        assert_eq!(paint.labels.len(), 2);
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
