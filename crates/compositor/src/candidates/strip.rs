//! The candidates in one row over the on-screen keyboard's keys, scrolled sideways.

use std::time::Instant;

use smithay::utils::{Logical, Point, Rectangle};

use super::TEXT;
use crate::{
    draw::cropped,
    look::Role,
    motion::Scroller,
    render::ShellElement,
    state::Subline,
    theme::{GIVE, RADIUS, ROW, SPACE_M, SPACE_S, SPACE_XS},
};

const HEIGHT: i32 = ROW;
/// The widest a candidate is, of the strip: another always shows beside it.
const WIDEST: f64 = 0.8;

#[derive(Default)]
pub(super) struct Strip {
    pub scroll: Scroller,
    /// Where each candidate begins and how wide it is, from the first's left.
    cells: Vec<Cell>,
    width: i32,
    laid: Option<Laid>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Cell {
    x: i32,
    w: i32,
}

/// What the cells were laid out for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Laid {
    generation: u64,
    count: usize,
    width: i32,
    text_scale: u32,
}

/// Cells side by side for texts so wide, on a strip `width` wide.
fn cells(texts: impl Iterator<Item = i32>, width: i32) -> Vec<Cell> {
    let widest = ((width as f64 * WIDEST) as i32).max(ROW);
    let mut x = SPACE_S;
    texts
        .map(|text| {
            let w = (text + 2 * SPACE_M).clamp(ROW, widest);
            let cell = Cell { x, w };
            x += w;
            cell
        })
        .collect()
}

impl Strip {
    fn end(&self) -> i32 {
        self.cells.last().map_or(0, |c| c.x + c.w + SPACE_S)
    }

    fn fit(&mut self, cells: Vec<Cell>, width: i32) {
        (self.cells, self.width) = (cells, width);
        let max = f64::from(self.end() - width);
        self.scroll.fit(0.0, max, f64::from(width) * GIVE);
    }

    /// Scrolls no further than it must for `index` to be whole in sight, some of the next too.
    fn show(&mut self, index: usize, now: Instant, omega: f64) {
        if let Some(cell) = self.cells.get(index) {
            let lo = f64::from(cell.x + cell.w + ROW - self.width);
            let hi = f64::from(cell.x - ROW);
            // One nearly as wide as the strip has its beginning in sight.
            self.scroll.show(lo.min(hi), hi, now, omega);
        }
    }

    pub fn tick(&mut self, now: Instant) {
        self.scroll.slide.settled(now, crate::motion::SETTLED_PX);
    }

    /// Less than another stripful is left past what shows.
    pub fn near_end(&self) -> bool {
        self.scroll.slide.target + 2.0 * f64::from(self.width) > f64::from(self.end())
    }

    /// Each in sight on the strip at `strip`, and where.
    pub fn places(
        &self,
        strip: Rectangle<i32, Logical>,
    ) -> impl Iterator<Item = (usize, Rectangle<i32, Logical>)> + '_ {
        let left = strip.loc.x - self.scroll.value(Instant::now()).round() as i32;
        self.cells
            .iter()
            .map(move |c| {
                let at = (left + c.x, strip.loc.y);
                Rectangle::new(at.into(), (c.w, strip.size.h).into())
            })
            .enumerate()
            .filter(move |(_, cell)| cell.overlaps(strip))
    }

    pub fn at(&self, strip: Rectangle<i32, Logical>, pos: Point<f64, Logical>) -> Option<usize> {
        self.places(strip)
            .find(|(_, cell)| cell.to_f64().contains(pos))
            .map(|(index, _)| index)
    }
}

impl Subline {
    /// What the strip takes of the keyboard's height.
    pub fn candidates_strip_height(&self) -> i32 {
        if self.candidates_strip_wanted() {
            HEIGHT
        } else {
            0
        }
    }

    pub(super) fn candidates_strip_rect(&self) -> Option<Rectangle<i32, Logical>> {
        let (_, keyboard) = self.osk_rect()?;
        let h = self.candidates_strip_height().min(keyboard.size.h);
        Some(Rectangle::new(keyboard.loc, (keyboard.size.w, h).into()))
    }

    /// Lays the cells out where they are not yet for what there is; a new list has its focused
    /// one brought in sight.
    pub(super) fn candidates_strip_lay(&mut self) {
        let shown = self.candidates_view() == Some(subline_ipc::CandidatesView::Strip);
        let strip = self.candidates_strip_rect().filter(|_| shown);
        let (Some(open), Some(strip)) = (&self.candidates.open, strip) else {
            self.candidates.strip.laid = None;
            return;
        };
        let laid = Laid {
            generation: self.candidates.generation,
            count: open.items.len(),
            width: strip.size.w,
            text_scale: self.paint.text_scale().to_bits(),
        };
        let before = self.candidates.strip.laid.replace(laid);
        if before == Some(laid) {
            return;
        }
        let paint = &mut self.paint;
        let texts = open.items.iter().map(|item| paint.width(&item.text, TEXT));
        let cells = cells(texts, strip.size.w);
        self.candidates.strip.fit(cells, strip.size.w);
        if before.is_none_or(|b| b.generation != laid.generation)
            && let Some(focus) = open.focus
        {
            let omega = self.recognizer.config.spring_omega;
            self.candidates.strip.show(focus, Instant::now(), omega);
        }
    }

    /// Over the keyboard's panel, under what comes up from its keys.
    pub fn candidates_strip_elements<R>(
        &mut self,
        renderer: &mut R,
        scale: f64,
    ) -> Vec<ShellElement<R>>
    where
        R: crate::bake::Bake,
    {
        if self.candidates_view() != Some(subline_ipc::CandidatesView::Strip) {
            return Vec::new();
        }
        let Some(strip) = self.candidates_strip_rect() else {
            return Vec::new();
        };
        let ink = self.osk_color(Role::OskKeyText);
        let plate = self.osk_color(Role::OskKey);
        let under = self.osk_color(Role::OskPressed);
        let pressed = self.candidates_pressed();
        let Some(open) = &self.candidates.open else {
            return Vec::new();
        };
        let paint = &mut self.paint;
        let mut elements = Vec::new();
        for (index, cell) in self.candidates.strip.places(strip) {
            let Some(item) = open.items.get(index) else {
                continue;
            };
            let text = paint.fit(&item.text, TEXT, cell.size.w - 2 * SPACE_M);
            let label = paint.label_in(&text, TEXT, ink, scale, open.look.face);
            let at = label.centered_in(cell);
            elements.extend(label.shell(renderer, at, scale, 1.0));
            let color = if pressed == Some(super::Hit::Item(index)) {
                under
            } else if open.focus == Some(index) {
                plate
            } else {
                continue;
            };
            let inset = Point::from((0, SPACE_XS));
            let size = cell.size - (inset + inset).to_size();
            let back = paint.rounded(size, RADIUS / 2, color, scale);
            elements.extend(back.shell(renderer, cell.loc + inset, scale, 1.0));
        }
        cropped(elements, strip.to_physical_precise_round(scale), scale)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const WIDTH: i32 = 400;

    fn strip(count: usize) -> Strip {
        let mut strip = Strip::default();
        strip.fit(cells(std::iter::repeat_n(56, count), WIDTH), WIDTH);
        strip
    }

    fn rect() -> Rectangle<i32, Logical> {
        Rectangle::new((100, 500).into(), (WIDTH, HEIGHT).into())
    }

    fn later(now: Instant) -> Instant {
        now + std::time::Duration::from_secs(5)
    }

    #[test]
    fn a_cell_is_never_too_narrow_to_touch_nor_the_whole_strip() {
        let laid = cells([4, 100, 5000].into_iter(), WIDTH);
        let widths: Vec<i32> = laid.iter().map(|c| c.w).collect();
        assert_eq!(widths, [ROW, 100 + 2 * SPACE_M, 320]);
        assert_eq!(laid[2].x, SPACE_S + widths[0] + widths[1]);
    }

    #[test]
    fn the_focused_one_is_brought_in_sight_and_no_further() {
        let now = Instant::now();
        let mut strip = strip(20);
        strip.show(1, now, 20.0);
        assert_eq!(strip.scroll.slide.target, 0.0, "in sight already");
        strip.show(10, now, 20.0);
        let cell = strip.cells[10];
        let target = strip.scroll.slide.target;
        assert_eq!(target, f64::from(cell.x + cell.w + ROW - WIDTH));
        strip.show(9, now, 20.0);
        assert_eq!(strip.scroll.slide.target, target);
        strip.show(19, now, 20.0);
        assert_eq!(strip.scroll.slide.target, f64::from(strip.end() - WIDTH));
    }

    #[test]
    fn a_wide_one_shows_its_beginning() {
        let mut strip = Strip::default();
        strip.fit(cells([300, 5000, 300].into_iter(), WIDTH), WIDTH);
        strip.show(1, Instant::now(), 20.0);
        let x = f64::from(strip.cells[1].x);
        assert!(strip.scroll.slide.target <= x);
        assert!(strip.scroll.slide.target + f64::from(WIDTH) > x + 300.0);
    }

    #[test]
    fn a_finger_finds_what_is_scrolled_under_it() {
        let mut strip = strip(20);
        let at = |x: i32| Point::from((f64::from(100 + x), 520.0));
        assert_eq!(strip.at(rect(), at(SPACE_S + 1)), Some(0));
        assert_eq!(strip.at(rect(), at(2)), None, "before the first");
        strip.scroll.drag(160.0);
        assert_eq!(strip.at(rect(), at(SPACE_S + 1)), Some(2));
        assert_eq!(strip.at(rect(), (110.0, 560.0).into()), None, "on the keys");
        assert_eq!(strip.places(rect()).next().map(|(i, _)| i), Some(1));
    }

    #[test]
    fn it_glides_within_its_ends_and_more_is_wanted_near_them() {
        let config = subline_gesture::Config::default();
        let mut strip = strip(20);
        assert!(!strip.near_end());
        let now = Instant::now();
        strip.scroll.drag(200.0);
        strip.scroll.release(100_000.0, now, &config);
        assert!(strip.near_end());
        let end = strip.scroll.value(later(now));
        assert!((end - f64::from(strip.end() - WIDTH)).abs() < 1.0, "{end}");
        assert!(self::strip(3).near_end(), "all in sight");
    }
}
