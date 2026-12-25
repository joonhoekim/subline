//! The candidates in a list by the text cursor: rows with a label and a note, or a grid of
//! characters, and the page's place among them all.

use smithay::{
    output::Output,
    utils::{Logical, Point, Rectangle, Size},
};
use subline_ime::Item;

use super::{Hit, Open, TEXT};
use crate::{
    look::pal,
    protocols::input_method::TextCursor,
    render::ShellElement,
    state::Subline,
    surfaces::{Here, SurfaceId},
    text::Block,
    theme::{FONT, FONT_SMALL, RADIUS, ROW, SPACE_M, SPACE_S, SPACE_XS},
};

/// A word of four characters and their meanings fits.
const WIDTH: i32 = 420;
const NARROWEST: i32 = 200;
const FOOT_H: i32 = 36;
/// Fewer rows than this are not worth paging: the list lies over the text instead.
const LEAST_ROWS: i32 = 3;
/// The label's column in a row.
const LABEL_W: i32 = 28;
/// A cell's label, over the character.
const CELL_FONT: f32 = 10.0;

/// How a page is laid out.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Shape {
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

/// The list where it lies.
pub(super) struct Placed {
    pub output: Output,
    pub panel: Rectangle<i32, Logical>,
    pub shape: Shape,
    /// The first on the page, and past the last.
    from: usize,
    to: usize,
    pub pages: usize,
    /// More there are than were given.
    more: bool,
}

/// What a list has to lay out.
struct Content {
    count: usize,
    more: bool,
    cols: usize,
    most: usize,
    width: i32,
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

    pub fn places(&self) -> impl Iterator<Item = (usize, Rectangle<i32, Logical>)> + '_ {
        (self.from..self.to).map(|index| (index, self.cell(index)))
    }

    /// Whether there is a foot, to turn pages by.
    fn foot(&self) -> bool {
        self.pages > 1 || self.more
    }

    pub fn hit(&self, pos: Point<f64, Logical>) -> Option<Hit> {
        let on = |r: Rectangle<i32, Logical>| r.to_f64().contains(pos);
        if self.foot() && (on(self.arrow(false)) || on(self.arrow(true))) {
            return Some(Hit::Page(if on(self.arrow(true)) { 1 } else { -1 }));
        }
        self.places()
            .find(|(_, cell)| on(*cell))
            .map(|(index, _)| Hit::Item(index))
    }
}

/// Where a list lies in `room` by `cursor`: under it, over it where there is more
/// room, with fewer rows where neither has enough.
fn lay(
    content: &Content,
    cursor: Rectangle<i32, Logical>,
    room: Rectangle<i32, Logical>,
) -> (Rectangle<i32, Logical>, Shape) {
    let &Content {
        count,
        more,
        cols,
        most,
        width,
    } = content;
    let foot = |rows: usize| match more || count > cols * rows {
        true => FOOT_H,
        false => 0,
    };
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

/// As wide as its longest text wants, in characters as wide as they are high; with notes always
/// the same.
fn width(items: &[Item], cols: usize, text_scale: f32) -> i32 {
    if cols > 1 {
        return cols as i32 * ROW + 2 * SPACE_S;
    }
    if items.iter().any(|item| !item.note.is_empty()) {
        return WIDTH;
    }
    let longest = items.iter().map(|i| i.text.chars().count()).max();
    let text = longest.unwrap_or(0) as f32 * TEXT * text_scale;
    (text.ceil() as i32 + LABEL_W + 3 * SPACE_S).clamp(NARROWEST, WIDTH)
}

impl Subline {
    pub(super) fn candidates_placed(&self) -> Option<Placed> {
        let open = self.candidates.open.as_ref()?;
        let TextCursor { output, at, room } = self.candidates_cursor()?;
        let (count, cols) = (open.items.len(), open.look.cols);
        let content = Content {
            count,
            more: open.more,
            cols,
            most: open.page,
            width: width(&open.items, cols, self.paint.text_scale()),
        };
        let (panel, shape) = lay(&content, at, room);
        let from = shape.page(open.at) * shape.per_page();
        Some(Placed {
            output,
            panel,
            shape,
            from,
            to: (from + shape.per_page()).min(count),
            pages: count.div_ceil(shape.per_page()),
            more: open.more,
        })
    }

    /// The list's, while it is a list that shows.
    pub fn candidates_shape(&self) -> Option<Shape> {
        self.candidates_view()
            .filter(|view| *view == subline_ipc::CandidatesView::List)?;
        self.candidates_placed().map(|p| p.shape)
    }

    pub fn candidates_elements<R>(
        &mut self,
        here: &Here,
        id: SurfaceId,
        renderer: &mut R,
        scale: f64,
    ) -> Vec<ShellElement<R>>
    where
        R: crate::bake::Bake,
    {
        if !self.candidates_on(id) || self.candidates_shape().is_none() {
            return Vec::new();
        }
        let pressed = self.candidates_pressed();
        let Some(placed) = self.candidates_placed().filter(|p| p.output == here.output) else {
            return Vec::new();
        };
        let Some(open) = &self.candidates.open else {
            return Vec::new();
        };
        let Open {
            items, focus, look, ..
        } = open;
        let labelled = look.numbered || items.iter().any(|item| !item.label.is_empty());
        let cols = placed.shape.cols;
        let paint = &mut self.paint;
        let mut elements = Vec::new();
        let small = Block {
            width: 0,
            lines: 1,
            bold: false,
        };
        for (index, cell) in placed.places() {
            let item = &items[index];
            let middle = |h: i32| cell.loc.y + (cell.size.h - h) / 2;
            if cols > 1 {
                let label = paint.label_in(&item.text, TEXT, pal().white, scale, look.face);
                let at = label.centered_in(cell);
                elements.extend(label.shell(renderer, at, scale, 1.0));
                if focus.is_some_and(|focus| index / cols == focus / cols) {
                    let nth = (index % cols + 1).to_string();
                    let label = paint.block(&nth, CELL_FONT, pal().dim, scale, small);
                    let at = cell.loc + Point::from((SPACE_XS, 1));
                    elements.extend(label.shell(renderer, at, scale, 1.0));
                }
            } else {
                let mut x = cell.loc.x + SPACE_S;
                let end = cell.loc.x + cell.size.w - SPACE_S;
                if labelled {
                    let nth;
                    let text = if look.numbered {
                        nth = (index - placed.from + 1).to_string();
                        &nth
                    } else {
                        &item.label
                    };
                    let label = paint.block(text, FONT_SMALL, pal().dim, scale, small);
                    let at = (x, middle(label.size.h));
                    elements.extend(label.shell(renderer, at.into(), scale, 1.0));
                    x = cell.loc.x + LABEL_W;
                }
                let text = paint.fit(&item.text, TEXT, end - x);
                let label = paint.label_in(&text, TEXT, pal().white, scale, look.face);
                let at = (x, middle(label.size.h));
                elements.extend(label.shell(renderer, at.into(), scale, 1.0));
                x += label.size.w + SPACE_M;
                // A sliver of a note says nothing.
                if !item.note.is_empty() && end - x > LABEL_W {
                    let note = paint.fit(&item.note, FONT, end - x);
                    let label = paint.label_in(&note, FONT, pal().muted, scale, look.notes);
                    let at = (x, middle(label.size.h));
                    elements.extend(label.shell(renderer, at.into(), scale, 1.0));
                }
            }
            if *focus == Some(index) || pressed == Some(Hit::Item(index)) {
                let back = paint.rounded(cell.size, RADIUS / 2, pal().raised, scale);
                elements.extend(back.shell(renderer, cell.loc, scale, 1.0));
            }
        }
        if placed.foot() {
            let page = placed.shape.page(open.at);
            let foot = Rectangle::new(
                (
                    placed.panel.loc.x,
                    placed.panel.loc.y + placed.panel.size.h - FOOT_H,
                )
                    .into(),
                (placed.panel.size.w, FOOT_H).into(),
            );
            let more = if placed.more { "+" } else { "" };
            let text = format!("{} / {}{more}", page + 1, placed.pages);
            let on = page + 1 < placed.pages || placed.more;
            for (text, rect, there) in [
                (text.as_str(), foot, true),
                ("‹", placed.arrow(false), page > 0),
                ("›", placed.arrow(true), on),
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
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rect(x: i32, y: i32, w: i32, h: i32) -> Rectangle<i32, Logical> {
        Rectangle::new((x, y).into(), (w, h).into())
    }

    fn content(count: usize) -> Content {
        Content {
            count,
            more: false,
            cols: 1,
            most: 9,
            width: WIDTH,
        }
    }

    #[test]
    fn it_lies_under_the_cursor_or_over_it_and_never_out_of_the_room() {
        let room = rect(0, 32, 1280, 768);
        let (under, shape) = lay(&content(20), rect(100, 100, 0, 20), room);
        assert_eq!(under.loc, (100, 120 + SPACE_XS).into());
        assert_eq!((shape.cols, shape.rows), (1, 9));
        let (over, _) = lay(&content(20), rect(1200, 700, 0, 20), room);
        assert_eq!(over.loc.y + over.size.h, 700 - SPACE_XS);
        assert_eq!(over.loc.x + over.size.w, 1280);
        let (three, shape) = lay(&content(3), rect(100, 100, 0, 20), room);
        assert_eq!((three.size.h, shape.rows), (3 * ROW + 2 * SPACE_S, 3));
        // Over the on-screen keyboard: fewer rows, all of them in the room.
        let low = rect(0, 32, 1280, 400);
        let (cut, shape) = lay(&content(20), rect(100, 200, 0, 20), low);
        assert!(shape.rows < 9 && low.contains_rect(cut), "{cut:?}");
    }

    #[test]
    fn it_has_a_foot_as_long_as_there_are_more() {
        let room = rect(0, 32, 1280, 768);
        let more = Content {
            more: true,
            ..content(9)
        };
        let (panel, shape) = lay(&more, rect(100, 100, 0, 20), room);
        assert_eq!(shape.rows, 9);
        assert_eq!(panel.size.h, 9 * ROW + 2 * SPACE_S + FOOT_H);
    }

    #[test]
    fn it_is_as_wide_as_its_texts_and_with_notes_always_the_same() {
        let item = |text: &str, note: &str| Item {
            id: 0,
            text: text.into(),
            note: note.into(),
            label: String::new(),
        };
        assert_eq!(width(&[item("中", "")], 1, 1.0), NARROWEST);
        let some = width(&[item("中", ""), item(&"中".repeat(10), "")], 1, 1.0);
        assert!((NARROWEST + 1..WIDTH).contains(&some), "{some}");
        assert_eq!(width(&[item(&"中".repeat(40), "")], 1, 1.0), WIDTH);
        assert_eq!(width(&[item("中", "middle")], 1, 1.0), WIDTH);
        assert_eq!(width(&[item("※", "")], 9, 1.0), 9 * ROW + 2 * SPACE_S);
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
