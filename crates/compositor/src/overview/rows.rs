use std::rc::Rc;

use smithay::utils::{Logical, Rectangle};
use subline_gesture::Axis;
use subline_ipc::View;

use super::{DISPLAY_W, ROW_CLOSE_D, ROW_GAP, ROW_H, ROW_MARGIN, ROW_PAD, ROW_TEXT_GAP, TARGET_MM};
use crate::geom::around;
use crate::scene::Scene;
use crate::theme::FONT_BODY;
use crate::{geom::inside, tile::Tile};

const ROW_MIN_W: i32 = 180;
const ROW_MAX_W: i32 = 220;

pub(crate) struct CellRow {
    pub index: usize,
    pub tiles: Vec<Tile>,
    pub(super) title: String,
    pub row: Rectangle<i32, Logical>,
    pub(super) close: Rectangle<f64, Logical>,
    pub(super) hit: Rectangle<f64, Logical>,
    pub(super) current: bool,
}

/// A grid's button; `new` is the one that makes grid `grid`.
#[derive(Clone)]
pub(crate) struct Chip {
    pub grid: usize,
    pub new: bool,
    pub rect: Rectangle<i32, Logical>,
}

/// A display's row of grid buttons: the display, the row, its buttons.
pub(crate) type GridRow = (usize, Rectangle<i32, Logical>, Vec<Chip>);

/// What the overview's rows of grid buttons show: which display is this one, each display's
/// name and grids, and the number a new grid would get.
pub struct GridFacts {
    pub here: usize,
    pub names: Vec<String>,
    pub owned: Vec<Vec<usize>>,
    pub next: Option<usize>,
    /// Grids with windows, and grids a display shows.
    pub used: Vec<usize>,
    pub shown: Vec<usize>,
}

impl Scene<'_> {
    /// The current row is where a swipe would land while one is held. A grid's cells are listed
    /// row by row, a gap between the grid's rows; a list too long for the screen goes on in
    /// another column beside it.
    pub(crate) fn cell_rows(&self) -> Rc<Vec<CellRow>> {
        if let Some(rows) = self.overview.rows.get(self.stamp, &()) {
            return rows;
        }
        self.overview
            .rows
            .put(self.stamp, (), Rc::new(self.cell_rows_now()))
    }

    fn cell_rows_now(&self) -> Vec<CellRow> {
        if !self.settings.flag("overview.list") {
            return Vec::new();
        }
        let view = self.viewport;
        let area = inside(self.insets, view);
        let layout = self.layout;
        let all = layout.cells();
        let titles: Vec<String> = (0..all.len())
            .map(|i| crate::empty::cell_name(self.settings, self.grid, i))
            .collect();
        let text_w = titles.iter().map(|t| text_width(t)).max().unwrap_or(0);
        let width = (ROW_PAD + ROW_CLOSE_D + ROW_TEXT_GAP + text_w + 2 * ROW_PAD)
            .clamp(ROW_MIN_W, ROW_MAX_W);
        let n = all.len() as i32;
        let room = area.size.h - 2 * (ROW_H + 3 * ROW_GAP);
        let per_column = ((room + ROW_GAP) / (ROW_H + ROW_GAP)).max(1);
        let group = match layout.grid() {
            (_, columns) if n <= per_column => columns,
            _ => usize::MAX,
        };
        let gaps = |i: usize| (i / group) as i32 * 2 * ROW_GAP;
        let shown = n.min(per_column);
        let height =
            shown * ROW_H + (shown - 1).max(0) * ROW_GAP + gaps(all.len().saturating_sub(1));
        let top = area.loc.y + (area.size.h - height) / 2;
        let landing = self.drag.and_then(|drag| {
            let (dx, dy) = if drag.axis == Axis::Horizontal {
                (drag.landing, 0)
            } else {
                (0, drag.landing)
            };
            layout.cell_beside(dx, dy)
        });
        let current = landing
            .unwrap_or(layout.current_cell())
            .min(all.len().saturating_sub(1));
        all.iter()
            .zip(titles)
            .enumerate()
            .map(|(i, (ws, title))| {
                let (column, line) = (i as i32 / per_column, i as i32 % per_column);
                let y = top + line * (ROW_H + ROW_GAP) + gaps(i);
                let row = Rectangle::new(
                    (view.loc.x + ROW_MARGIN + column * (width + ROW_MARGIN), y).into(),
                    (width, ROW_H).into(),
                );
                let close = Rectangle::new(
                    (row.loc.x + ROW_PAD, y + (ROW_H - ROW_CLOSE_D) / 2).into(),
                    (ROW_CLOSE_D, ROW_CLOSE_D).into(),
                )
                .to_f64();
                let mut hit = around(close, self.mm(TARGET_MM));
                hit.loc.x = hit.loc.x.max(view.loc.x as f64);
                let tiles = ws.windows().to_vec();
                CellRow {
                    index: i,
                    tiles,
                    title,
                    row,
                    close,
                    hit,
                    current: i == current,
                }
            })
            .collect()
    }

    /// A row of grid buttons for each display, this one's first, under the list's settings row
    /// (or, without the list, at the bottom left beside the dock and up from there). This
    /// display's row ends with a button for a new grid. A tap shows that grid on its display,
    /// a tile let go on a button goes into that grid, and a button dragged onto another
    /// display's row gives the grid to that display. With several displays each row starts
    /// with the display's name.
    pub(crate) fn grid_rows(&self, facts: impl FnOnce() -> Option<GridFacts>) -> Rc<Vec<GridRow>> {
        if let Some(rows) = self.overview.grids.get(self.stamp, &()) {
            return rows;
        }
        let rows = match (self.view == View::Overview).then(facts).flatten() {
            Some(facts) => self.grid_rows_now(&facts),
            None => Vec::new(),
        };
        self.overview.grids.put(self.stamp, (), Rc::new(rows))
    }

    fn grid_rows_now(&self, facts: &GridFacts) -> Vec<GridRow> {
        let view = self.viewport;
        let here = facts.here;
        let count = facts.owned.len() as i32;
        let bottom = view.loc.y + view.size.h;
        let step = ROW_H + ROW_GAP;
        let (x, y, down) = match self.settings_row() {
            Some(settings) => (
                settings.loc.x,
                (settings.loc.y + ROW_H + 3 * ROW_GAP)
                    .min(bottom - ROW_MARGIN - count * step + ROW_GAP),
                true,
            ),
            None => (
                view.loc.x + ROW_MARGIN,
                bottom - (crate::dock::height(self.band) + ROW_H) / 2,
                false,
            ),
        };
        let named = if count > 1 { DISPLAY_W + ROW_GAP } else { 0 };
        std::iter::once(here)
            .chain((0..facts.owned.len()).filter(|&i| i != here))
            .enumerate()
            .map(|(r, display)| {
                let y = if down {
                    y + r as i32 * step
                } else {
                    y - r as i32 * step
                };
                let new = facts.next.filter(|_| display == here);
                let chips: Vec<Chip> = facts.owned[display]
                    .iter()
                    .map(|&g| (g, false))
                    .chain(new.map(|g| (g, true)))
                    .enumerate()
                    .map(|(n, (grid, new))| Chip {
                        grid,
                        new,
                        rect: Rectangle::new(
                            (x + named + n as i32 * step, y).into(),
                            (ROW_H, ROW_H).into(),
                        ),
                    })
                    .collect();
                let width = (named + chips.len().max(1) as i32 * step - ROW_GAP).max(ROW_MAX_W);
                (
                    display,
                    Rectangle::new((x, y).into(), (width, ROW_H).into()),
                    chips,
                )
            })
            .collect()
    }

    pub(crate) fn settings_row(&self) -> Option<Rectangle<i32, Logical>> {
        if self.view != View::Overview {
            return None;
        }
        let last = self.cell_rows().last()?.row;
        Some(Rectangle::new(
            (last.loc.x, last.loc.y + ROW_H + 3 * ROW_GAP).into(),
            last.size,
        ))
    }
}

/// An estimate that holds still: wide for Hangul, narrower for Latin.
fn text_width(text: &str) -> i32 {
    (text
        .chars()
        .map(|c| if c.is_ascii() { 0.6 } else { 1.0 })
        .sum::<f64>()
        * FONT_BODY as f64)
        .ceil() as i32
}
