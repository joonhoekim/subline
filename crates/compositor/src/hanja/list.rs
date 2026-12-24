//! The Hanja list as it lies by the text cursor: nine Hanja a page with their meanings, or a
//! grid of special characters nine across, the numbers that choose, and the page's place among
//! them all.

use smithay::{
    output::Output,
    utils::{Logical, Point, Rectangle, Size},
};
use subline_gesture::TouchEvent;
use subline_hanja::Candidate;
use subline_ipc::{HanjaRow, HanjaState};

use super::{Items, List};
use crate::{
    look::pal,
    protocols::input_method::TextCursor,
    render::ShellElement,
    state::Subline,
    surfaces::Here,
    text::{Block, Face, Han},
    theme::{FONT, FONT_SMALL, RADIUS, ROW, SPACE_M, SPACE_S, SPACE_XS},
};

/// A word of four characters and their meanings fits.
const WIDTH: i32 = 420;
const FOOT_H: i32 = 36;
/// The numbered: rows of Hanja, or the characters across.
const NUMBERED: usize = 9;
const SYMBOL_ROWS: usize = 6;
/// Fewer rows than this are not worth paging: the list lies over the text instead.
const LEAST_ROWS: i32 = 3;
const HANJA: f32 = 22.0;
/// The number's column in a row of Hanja.
const NUMBER_W: i32 = 28;
/// A cell's number, over the character.
const NUMBER_FONT: f32 = 10.0;

/// How a page is laid out.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Shape {
    pub cols: usize,
    pub rows: usize,
}

impl Shape {
    fn per_page(self) -> usize {
        self.cols * self.rows
    }

    pub fn page(self, at: usize) -> usize {
        at / self.per_page()
    }

    /// What number `nth` (from 0) chooses while `at` is chosen: a row on its page, or a character
    /// in its row.
    pub fn nth(self, at: usize, nth: usize) -> Option<usize> {
        let (start, len) = match self.cols {
            1 => (self.page(at) * self.rows, self.rows),
            cols => (at / cols * cols, cols),
        };
        (nth < len).then_some(start + nth)
    }

    /// The same place a page on or back, or the last there is; `at` where there is no page there.
    pub fn page_by(self, at: usize, pages: isize, last: usize) -> usize {
        let page = self.page(at).checked_add_signed(pages);
        match page.filter(|page| *page <= self.page(last)) {
            Some(page) => (page * self.per_page() + at % self.per_page()).min(last),
            None => at,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Hit {
    Item(usize),
    /// The foot's arrows: a page back or on.
    Page(isize),
}

/// The finger or the mouse on the list.
#[derive(Debug, Clone, Copy)]
pub(super) struct Held {
    slot: u32,
    hit: Option<Hit>,
}

/// The list where it lies.
struct Placed {
    output: Output,
    panel: Rectangle<i32, Logical>,
    shape: Shape,
    /// The first on the page, and past the last.
    from: usize,
    to: usize,
    pages: usize,
}

impl Placed {
    fn cell(&self, index: usize) -> Rectangle<i32, Logical> {
        let at = (index - self.from) as i32;
        let cols = self.shape.cols as i32;
        let size = Size::from(((self.panel.size.w - 2 * SPACE_S) / cols, ROW));
        let loc = Point::from((at % cols * size.w, at / cols * size.h));
        Rectangle::new(self.panel.loc + Point::from((SPACE_S, SPACE_S)) + loc, size)
    }

    /// The arrows at the two ends of the foot.
    fn arrow(&self, on: bool) -> Rectangle<i32, Logical> {
        let y = self.panel.loc.y + self.panel.size.h - FOOT_H;
        let x = match on {
            true => self.panel.loc.x + self.panel.size.w - ROW - SPACE_S,
            false => self.panel.loc.x + SPACE_S,
        };
        Rectangle::new((x, y).into(), (ROW, FOOT_H).into())
    }

    fn hit(&self, pos: Point<f64, Logical>) -> Option<Hit> {
        let on = |r: Rectangle<i32, Logical>| r.to_f64().contains(pos);
        if self.pages > 1 && (on(self.arrow(false)) || on(self.arrow(true))) {
            return Some(Hit::Page(if on(self.arrow(true)) { 1 } else { -1 }));
        }
        (self.from..self.to)
            .find(|&i| on(self.cell(i)))
            .map(Hit::Item)
    }
}

/// Where a list of `count` lies in `room` by `cursor`: under it, over it where there is more
/// room, with fewer rows where neither has enough.
fn lay(
    count: usize,
    symbols: bool,
    cursor: Rectangle<i32, Logical>,
    room: Rectangle<i32, Logical>,
) -> (Rectangle<i32, Logical>, Shape) {
    let (cols, most, width) = match symbols {
        true => (NUMBERED, SYMBOL_ROWS, NUMBERED as i32 * ROW + 2 * SPACE_S),
        false => (1, NUMBERED, WIDTH),
    };
    let foot = |rows: usize| if count > cols * rows { FOOT_H } else { 0 };
    let height = |rows: usize| rows as i32 * ROW + 2 * SPACE_S + foot(rows);
    let end = room.loc.y + room.size.h;
    let under = end - (cursor.loc.y + cursor.size.h) - SPACE_XS;
    let over = cursor.loc.y - room.loc.y - SPACE_XS;
    let full = most.min(count.div_ceil(cols)).max(1);
    let down = height(full) <= under || under >= over;
    let most_h = under.max(over);
    let mut rows = full;
    while rows as i32 > LEAST_ROWS && height(rows) > most_h {
        rows -= 1;
    }
    let size = Size::from((width.min(room.size.w), height(rows)));
    let y = match down {
        true => cursor.loc.y + cursor.size.h + SPACE_XS,
        false => cursor.loc.y - SPACE_XS - size.h,
    };
    let at = Point::from((
        cursor
            .loc
            .x
            .min(room.loc.x + room.size.w - size.w)
            .max(room.loc.x),
        y.min(end - size.h).max(room.loc.y),
    ));
    (Rectangle::new(at, size), Shape { cols, rows })
}

/// What a row says of a word: the meaning and reading of its character, or of each of them.
fn about(word: &Candidate) -> String {
    let one = word.hanja.chars().count() == 1;
    let each = word.hanja.chars().zip(word.hangul.chars());
    let told = each.map(
        |(hanja, reading)| match subline_hanja::meaning(hanja, reading) {
            None => reading.to_string(),
            Some(meaning) if one => meaning.to_owned(),
            // The first of several is enough to tell it by.
            Some(meaning) => meaning
                .split(',')
                .next()
                .unwrap_or(meaning)
                .trim()
                .to_owned(),
        },
    );
    told.collect::<Vec<_>>().join(" · ")
}

impl Subline {
    fn hanja_placed(&self) -> Option<Placed> {
        let list = self.hanja.list.as_ref()?;
        let TextCursor { output, at, room } = self.text_cursor_place()?;
        let count = list.items.len();
        let symbols = matches!(list.items, Items::Symbols(_));
        let (panel, shape) = lay(count, symbols, at, room);
        let from = shape.page(list.chosen) * shape.per_page();
        Some(Placed {
            output,
            panel,
            shape,
            from,
            to: (from + shape.per_page()).min(count),
            pages: count.div_ceil(shape.per_page()),
        })
    }

    pub(super) fn hanja_shape(&self) -> Option<Shape> {
        self.hanja_placed().map(|p| p.shape)
    }

    /// The list goes where there is nothing left to choose for.
    pub fn hanja_tick(&mut self) {
        if self.hanja.list.is_some() && (!self.typing() || self.hanja_placed().is_none()) {
            self.hanja_close();
        }
    }

    pub fn hanja_covers(&self, here: &Here, pos: Point<f64, Logical>) -> bool {
        self.hanja_placed()
            .is_some_and(|p| p.output == here.output && p.panel.to_f64().contains(pos))
    }

    pub fn hanja_claims(&self, here: &Here, event: TouchEvent) -> bool {
        let held = self.hanja.list.as_ref().and_then(|l| l.held);
        match event {
            TouchEvent::Down { x, y, .. } => self.hanja_covers(here, here.at(x, y)),
            TouchEvent::Motion { slot, .. } | TouchEvent::Up { slot } => {
                held.is_some_and(|h| h.slot == slot)
            }
            TouchEvent::Frame => false,
            TouchEvent::Cancel => held.is_some(),
        }
    }

    pub fn hanja_touch(&mut self, here: &Here, event: TouchEvent) {
        let hit = |s: &Self, x, y| s.hanja_placed().and_then(|p| p.hit(here.at(x, y)));
        let held = self.hanja.list.as_ref().and_then(|l| l.held);
        let held = match event {
            TouchEvent::Down { slot, x, y } => Some(Held {
                slot,
                hit: hit(self, x, y),
            }),
            // Off what it landed on, lifting there does nothing.
            TouchEvent::Motion { slot, x, y } => {
                let now = hit(self, x, y);
                held.map(|h| Held {
                    slot,
                    hit: h.hit.filter(|hit| Some(*hit) == now),
                })
            }
            TouchEvent::Up { .. } => {
                match held.and_then(|h| h.hit) {
                    Some(Hit::Item(index)) => return self.hanja_pick(index),
                    Some(Hit::Page(pages)) => self.hanja_page(pages),
                    None => {}
                }
                None
            }
            TouchEvent::Cancel => None,
            TouchEvent::Frame => return,
        };
        if let Some(list) = &mut self.hanja.list {
            list.held = held;
        }
        self.request_redraw();
    }

    fn hanja_page(&mut self, pages: isize) {
        let shape = self.hanja_shape();
        if let (Some(shape), Some(list)) = (shape, &mut self.hanja.list) {
            list.chosen = shape.page_by(list.chosen, pages, list.items.len() - 1);
            self.request_redraw();
        }
    }

    /// The wheel turns the pages.
    pub fn hanja_wheel(&mut self, delta: Point<f64, Logical>) {
        if delta.y != 0.0 {
            self.hanja_page(if delta.y > 0.0 { 1 } else { -1 });
        }
    }

    pub fn hanja_elements<R>(
        &mut self,
        here: &Here,
        renderer: &mut R,
        scale: f64,
    ) -> Vec<ShellElement<R>>
    where
        R: crate::bake::Bake,
    {
        let Some(placed) = self.hanja_placed().filter(|p| p.output == here.output) else {
            return Vec::new();
        };
        let Some(List {
            items,
            chosen,
            held,
            ..
        }) = &self.hanja.list
        else {
            return Vec::new();
        };
        let (chosen, pressed) = (*chosen, held.and_then(|h| h.hit));
        let paint = &mut self.paint;
        let mut elements = Vec::new();
        let mut every = usize::MAX;
        let number = Block {
            width: 0,
            lines: 1,
            bold: false,
        };
        for index in placed.from..placed.to {
            let cell = placed.cell(index);
            let middle = |h: i32| cell.loc.y + (cell.size.h - h) / 2;
            match items {
                Items::Words(words) => {
                    let nth = (index - placed.from + 1).to_string();
                    let label = paint.block(&nth, FONT_SMALL, pal().dim, scale, number);
                    let at = (cell.loc.x + SPACE_S, middle(label.size.h));
                    elements.extend(label.shell(renderer, at.into(), scale, 1.0));
                    let mut x = cell.loc.x + NUMBER_W;
                    let end = cell.loc.x + cell.size.w - SPACE_S;
                    let word = &words[index];
                    let hanja = paint.faced(
                        word.hanja,
                        HANJA,
                        pal().white,
                        scale,
                        Face::Han(Han::Korean),
                        &mut every,
                    );
                    if let Some(label) = hanja {
                        let at = (x, middle(label.size.h));
                        elements.extend(label.shell(renderer, at.into(), scale, 1.0));
                        x += label.size.w + SPACE_M;
                    }
                    let about = paint.fit(&about(word), FONT, (end - x).max(0));
                    let label = paint.label(&about, FONT, pal().muted, scale);
                    let at = (x, middle(label.size.h));
                    elements.extend(label.shell(renderer, at.into(), scale, 1.0));
                }
                Items::Symbols(symbols) => {
                    let text = symbols[index].to_string();
                    let label = paint.label(&text, HANJA, pal().white, scale);
                    let at = label.centered_in(cell);
                    elements.extend(label.shell(renderer, at, scale, 1.0));
                    if index / placed.shape.cols == chosen / placed.shape.cols {
                        let nth = (index % placed.shape.cols + 1).to_string();
                        let label = paint.block(&nth, NUMBER_FONT, pal().dim, scale, number);
                        let at = cell.loc + Point::from((SPACE_XS, 1));
                        elements.extend(label.shell(renderer, at, scale, 1.0));
                    }
                }
            }
            if index == chosen || pressed == Some(Hit::Item(index)) {
                let back = paint.rounded(cell.size, RADIUS / 2, pal().raised, scale);
                elements.extend(back.shell(renderer, cell.loc, scale, 1.0));
            }
        }
        if placed.pages > 1 {
            let page = placed.shape.page(chosen);
            let foot = Rectangle::new(
                (
                    placed.panel.loc.x,
                    placed.panel.loc.y + placed.panel.size.h - FOOT_H,
                )
                    .into(),
                (placed.panel.size.w, FOOT_H).into(),
            );
            let text = format!("{} / {}", page + 1, placed.pages);
            for (text, rect, there) in [
                (text.as_str(), foot, true),
                ("‹", placed.arrow(false), page > 0),
                ("›", placed.arrow(true), page + 1 < placed.pages),
            ] {
                let color = if there { pal().muted } else { pal().track };
                let label = paint.label(text, FONT, color, scale);
                let at = label.centered_in(rect);
                elements.extend(label.shell(renderer, at, scale, 1.0));
            }
        }
        let back = paint.rounded(placed.panel.size, RADIUS, pal().panel_bg, scale);
        elements.extend(back.shell(renderer, placed.panel.loc, scale, 1.0));
        elements
    }

    /// The open list, for IPC.
    pub fn hanja_state(&self) -> Option<HanjaState> {
        let placed = self.hanja_placed()?;
        let list = self.hanja.list.as_ref()?;
        let origin = self.space.output_geometry(&placed.output)?.loc;
        let rows = (placed.from..placed.to).map(|index| {
            let rect = placed.cell(index);
            let (text, about) = match &list.items {
                Items::Words(words) => (words[index].hanja.to_owned(), about(&words[index])),
                Items::Symbols(symbols) => (symbols[index].to_string(), String::new()),
            };
            HanjaRow {
                text,
                about,
                chosen: index == list.chosen,
                rect: [
                    rect.loc.x - origin.x,
                    rect.loc.y - origin.y,
                    rect.size.w,
                    rect.size.h,
                ],
            }
        });
        Some(HanjaState {
            page: placed.shape.page(list.chosen) + 1,
            pages: placed.pages,
            rows: rows.collect(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rect(x: i32, y: i32, w: i32, h: i32) -> Rectangle<i32, Logical> {
        Rectangle::new((x, y).into(), (w, h).into())
    }

    #[test]
    fn it_lies_under_the_cursor_or_over_it_and_never_out_of_the_room() {
        let room = rect(0, 32, 1280, 768);
        let (under, shape) = lay(20, false, rect(100, 100, 0, 20), room);
        assert_eq!(under.loc, (100, 120 + SPACE_XS).into());
        assert_eq!((shape.cols, shape.rows), (1, NUMBERED));
        let (over, _) = lay(20, false, rect(1200, 700, 0, 20), room);
        assert_eq!(over.loc.y + over.size.h, 700 - SPACE_XS);
        assert_eq!(over.loc.x + over.size.w, 1280);
        let (three, shape) = lay(3, false, rect(100, 100, 0, 20), room);
        assert_eq!((three.size.h, shape.rows), (3 * ROW + 2 * SPACE_S, 3));
        // Over the on-screen keyboard: fewer rows, all of them in the room.
        let low = rect(0, 32, 1280, 400);
        let (cut, shape) = lay(20, false, rect(100, 200, 0, 20), low);
        assert!(shape.rows < NUMBERED && low.contains_rect(cut), "{cut:?}");
    }

    #[test]
    fn numbers_and_pages_go_by_the_shape() {
        let list = Shape { cols: 1, rows: 9 };
        assert_eq!(list.nth(10, 0), Some(9));
        assert_eq!(list.page_by(3, 1, 20), 12);
        assert_eq!(list.page_by(12, 1, 20), 20, "the last there is");
        assert_eq!(list.page_by(20, 1, 20), 20);
        assert_eq!(list.page_by(3, -1, 20), 3);
        let grid = Shape { cols: 9, rows: 6 };
        assert_eq!(grid.nth(10, 0), Some(9), "in the chosen one's row");
        assert_eq!(grid.nth(10, 9), None);
    }
}
