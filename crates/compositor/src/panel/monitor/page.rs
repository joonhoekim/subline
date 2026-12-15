//! What a style puts the sheet on: the page's margins, how far down it is, and the pieces every
//! style shares.

use smithay::utils::{Logical, Point, Rectangle};
use subline_i18n::tr;

use super::{
    Item, Span, Trace,
    sheet::{Detail, Flow, Sheet, Space},
};
use crate::look::pal;
use crate::theme::{FONT_LABEL, FONT_SMALL, SPACE_L, SPACE_M, SPACE_S, SPACE_XS};

pub const BAR_H: i32 = 6;
const LINE_H: i32 = 18;
/// The least room a file system's name and what is left of it have side by side with another's,
/// and a card's ring and text: as many columns as have it.
const SPACE_W: i32 = 190;
const CARD_W: i32 = 130;
const HEAD_H: i32 = 22;
pub const TREND_H: i32 = 18;
/// Room kept at the right for traffic's two rates in labels' size, and the least a trend beside
/// them is drawn in.
const RATES_W: i32 = 216;
const TREND_W: i32 = 40;

/// Names and what is said besides a value. On glass one step brighter: what is under the panel
/// shows between the letters.
pub fn quiet() -> [u8; 4] {
    if crate::parts::see_through(pal().panel_bg) {
        pal().dim
    } else {
        pal().muted
    }
}

/// `n` things in rows of at most `most`, as even as they go, the fuller rows first.
pub fn rows_of(n: usize, most: usize) -> impl Iterator<Item = std::ops::Range<usize>> {
    let mut at = 0;
    let rows = n.div_ceil(most);
    (0..rows).map(move |r| {
        let start = at;
        at += (n - start).div_ceil(rows - r);
        start..at
    })
}

/// `n` boxes side by side from `x` across `w`, `gap` apart: where each starts and its width.
pub fn columns(x: i32, w: i32, n: usize, gap: i32) -> impl Iterator<Item = (i32, i32)> {
    let n = n.max(1) as i32;
    let each = (w - (n - 1) * gap) / n;
    (0..n).map(move |i| (x + i * (each + gap), each))
}

pub struct Page {
    pub x: i32,
    pub inner: i32,
    pub y: i32,
    top: i32,
    /// `appearance.text_scale`: lines are as much taller.
    text: f64,
    pub items: Vec<Item>,
}

impl Page {
    pub fn new(loc: Point<i32, Logical>, width: i32, text: f64) -> Self {
        Self {
            x: loc.x + SPACE_L,
            inner: width - 2 * SPACE_L,
            y: loc.y + SPACE_S,
            top: loc.y,
            text,
            items: Vec::new(),
        }
    }

    /// The page's height and what is on it.
    pub fn done(self) -> (i32, Vec<Item>) {
        (self.y + SPACE_L - self.top, self.items)
    }

    /// The page `by` narrower at either side and as much further down.
    pub fn inset(self, by: i32) -> Self {
        Self {
            x: self.x + by,
            inner: self.inner - 2 * by,
            y: self.y + by,
            ..self
        }
    }

    /// `h`, meant for text at its usual size, for the size it has.
    pub fn tall(&self, h: i32) -> i32 {
        (h as f64 * self.text.max(1.0)).round() as i32
    }

    /// How tall a line of small text is.
    pub fn line_h(&self) -> i32 {
        self.tall(LINE_H)
    }

    /// How many of `n` file systems fit side by side, at most two.
    pub fn spaces_across(&self, n: usize) -> usize {
        n.min((self.inner / self.tall(SPACE_W)).clamp(1, 2) as usize)
    }

    /// How many cards fit side by side, at most three.
    pub fn cards_across(&self) -> usize {
        (self.inner / self.tall(CARD_W)).clamp(1, 3) as usize
    }

    /// Full width, `h` tall, from where the page is.
    pub fn strip(&self, h: i32) -> Rectangle<i32, Logical> {
        Rectangle::new((self.x, self.y).into(), (self.inner, h).into())
    }

    /// A line of text across the page, `h` tall at the usual size; the page goes on under it.
    pub fn line(&mut self, h: i32, left: Vec<Span>, right: Vec<Span>) {
        let h = self.tall(h);
        self.text(self.x, self.inner, self.y + h / 2, left, right);
        self.y += h;
    }

    pub fn text(&mut self, x: i32, w: i32, mid: i32, left: Vec<Span>, right: Vec<Span>) {
        self.items.push(Item::Text {
            x,
            w,
            mid,
            left,
            right,
        });
    }

    pub fn divider(&mut self) {
        self.items.push(Item::Fill {
            rect: self.strip(1),
            color: pal().raised,
        });
    }

    /// Every file system: what is left and how full it is, two across where there are several.
    pub fn spaces(&mut self, sheet: &Sheet, ink: [u8; 4]) {
        if sheet.spaces.is_empty() {
            return;
        }
        self.line(
            HEAD_H,
            vec![Span::new(tr!("monitor-storage"), FONT_LABEL, quiet())],
            vec![],
        );
        let line = self.line_h();
        let across = self.spaces_across(sheet.spaces.len());
        let columns: Vec<_> = columns(self.x, self.inner, across, SPACE_L).collect();
        for row in sheet.spaces.chunks(across) {
            for (s, &(x, w)) in row.iter().zip(&columns) {
                let (left, right) = space_line(s, pal().white, quiet());
                self.text(x, w, self.y + line / 2, left, right);
                self.items.push(Item::Bar {
                    rect: Rectangle::new((x, self.y + line + 2).into(), (w, BAR_H).into()),
                    fraction: s.share,
                    color: s.level.color(ink),
                });
            }
            self.y += line + 2 + BAR_H + SPACE_S;
        }
        self.y += SPACE_XS;
    }

    /// A row of traffic centred on `mid`: past a label `label_w` wide its last two minutes, both
    /// ways on one scale, then the rates in `size`.
    pub fn flow(&mut self, flow: &Flow, ink: [u8; 4], mid: i32, label_w: i32, size: f32) {
        let rates = (RATES_W as f32 * size / FONT_LABEL) as i32;
        let rates = self.tall(rates).min(self.inner - label_w);
        let trend = self.inner - label_w - rates - SPACE_M;
        if trend >= TREND_W {
            self.items.push(Item::Chart {
                rect: Rectangle::new(
                    (self.x + label_w, mid - TREND_H / 2).into(),
                    (trend, TREND_H).into(),
                ),
                lines: Trace::ways(flow.ways, ink),
            });
        }
        self.text(
            self.x + self.inner - rates,
            rates,
            mid,
            vec![],
            traffic(&flow.now, size, [pal().white, pal().dim]),
        );
    }

    /// The small readings, two to a line.
    pub fn details(&mut self, details: &[Detail]) {
        let line = self.line_h();
        let columns: Vec<_> = columns(self.x, self.inner, 2, SPACE_L).collect();
        for pair in details.chunks(2) {
            for (d, &(x, w)) in pair.iter().zip(&columns) {
                self.detail(d, x, w, self.y + line / 2);
            }
            self.y += line;
        }
    }

    pub fn detail(&mut self, d: &Detail, x: i32, w: i32, mid: i32) {
        self.text(
            x,
            w,
            mid,
            vec![Span::new(&d.name, FONT_SMALL, quiet())],
            vec![Span::new(&d.value, FONT_SMALL, d.level.color(pal().dim))],
        );
    }
}

/// A file system's name, then what is left of how much.
pub fn space_line(s: &Space, text: [u8; 4], quiet: [u8; 4]) -> (Vec<Span>, Vec<Span>) {
    (
        vec![Span::new(&s.name, FONT_LABEL, text)],
        vec![
            Span::new(&s.free, FONT_LABEL, text),
            Span::new(format!("/ {}", s.total), FONT_SMALL, quiet).after(SPACE_XS),
        ],
    )
}

/// A name and, fainter after it, what else there is to say.
pub fn named(name: &str, about: &str, quiet: [u8; 4]) -> Vec<Span> {
    let mut out = vec![Span::new(name, FONT_LABEL, quiet)];
    if !about.is_empty() {
        out.push(Span::new(about, FONT_SMALL, quiet).after(SPACE_S));
    }
    out
}

/// Traffic each way, or that there is none to tell; the second way dimmer, as its line is.
pub fn traffic(
    now: &Result<[String; 2], String>,
    size: f32,
    [first, second]: [[u8; 4]; 2],
) -> Vec<Span> {
    match now {
        Ok([a, b]) => vec![
            Span::new(a, size, first),
            Span::new(b, size, second).after(SPACE_M),
        ],
        Err(none) => vec![Span::new(none, size, second)],
    }
}
