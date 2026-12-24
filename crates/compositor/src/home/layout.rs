use smithay::utils::{Logical, Point, Rectangle};

use super::{
    GROUP_END, GROUP_GAP, GROUP_NAME_GAP, GROUP_OUT, GROUP_RADIUS, GROUP_TITLE, Group, HEAD_H,
    Home, ICON, SLOT,
};
use crate::theme::{ROW_TALL, SPACE_L, SPACE_M, SPACE_S};
use crate::tile::TileLayout;

/// Between the frequent apps and every app, a rule in the middle.
const RULE_GAP: i32 = SPACE_M;
const WIDGET_H: i32 = 168;
const SEARCH: (i32, i32) = (480, 44);
const SEARCH_TOP: i32 = 106;
/// The date's top under the clock's.
pub const DATE_TOP: i32 = 70;

pub(super) struct Slot {
    pub(super) icon: Rectangle<i32, Logical>,
    pub(super) label: Point<i32, Logical>,
    pub(super) app: usize,
}

/// A category's box on the grid: its name, starting at `name_x` on the box's top line.
pub(super) struct GroupBox {
    pub(super) name: String,
    pub(super) rect: Rectangle<i32, Logical>,
    pub(super) name_x: i32,
}

/// A found row: where, and which of `HomeFacts::found`.
pub(super) struct Line {
    pub(super) rect: Rectangle<i32, Logical>,
    pub(super) found: usize,
}

/// What the keys pick: a slot or a row, by its place in the sheet.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) enum Pick {
    Slot(usize),
    Line(usize),
}

/// Home's scrolling part laid out at an offset: the apps' slots (the frequent ones first), the
/// rows found, the titles over them, the rule under the frequent apps, and in the keys' order
/// what can be picked with the line of the sheet it is on.
pub(super) struct Sheet {
    pub(super) slots: Vec<Slot>,
    /// The categories' boxes and names.
    pub(super) boxes: Vec<GroupBox>,
    pub(super) lines: Vec<Line>,
    pub(super) heads: Vec<(String, Point<i32, Logical>)>,
    pub(super) rule: Option<Rectangle<i32, Logical>>,
    pub(super) picks: Vec<(Pick, usize)>,
    /// What it scrolls in.
    pub(super) area: Rectangle<i32, Logical>,
    /// How far up it scrolls at most.
    pub(super) min: f64,
    pub(super) height: i32,
}

impl Sheet {
    fn slot_hit(slot: &Slot) -> Rectangle<i32, Logical> {
        Rectangle::new(
            slot.icon.loc - Point::from(((SLOT.0 - ICON) / 2, 8)),
            SLOT.into(),
        )
    }

    /// Where pick `at` is, on the screen.
    pub(super) fn rect(&self, at: usize) -> Option<Rectangle<i32, Logical>> {
        match self.picks.get(at)?.0 {
            Pick::Slot(i) => Some(Self::slot_hit(self.slots.get(i)?)),
            Pick::Line(i) => Some(self.lines.get(i)?.rect),
        }
    }

    /// The plate behind pick `at`.
    pub(super) fn plate(&self, at: usize) -> Option<Rectangle<i32, Logical>> {
        match self.picks.get(at)?.0 {
            Pick::Slot(i) => {
                let icon = self.slots.get(i)?.icon;
                Some(Rectangle::new(
                    icon.loc - Point::from(((SLOT.0 - ICON) / 2 - 6, 6)),
                    (SLOT.0 - 12, SLOT.1 - 18).into(),
                ))
            }
            Pick::Line(i) => Some(self.lines.get(i)?.rect),
        }
    }

    pub(super) fn pick_at(&self, pos: Point<f64, Logical>) -> Option<usize> {
        if !self.area.to_f64().contains(pos) {
            return None;
        }
        (0..self.picks.len()).find(|&at| self.rect(at).is_some_and(|r| r.to_f64().contains(pos)))
    }

    /// From the content's top, the span of everything that shows in the area at `offset` (the
    /// sheet laid out at none): what of the grid's bands is drawn.
    pub(super) fn showing(&self, offset: i32) -> Option<(i32, i32)> {
        let top = self.area.loc.y;
        let spans = self
            .slots
            .iter()
            .map(|c| {
                let r = Self::slot_hit(c);
                (r.loc.y, r.loc.y + r.size.h)
            })
            .chain(
                self.lines
                    .iter()
                    .map(|l| (l.rect.loc.y, l.rect.loc.y + l.rect.size.h)),
            )
            .chain(self.heads.iter().map(|(_, p)| (p.y, p.y + HEAD_H)))
            .chain(self.boxes.iter().map(|b| {
                (
                    b.rect.loc.y - GROUP_TITLE / 2,
                    b.rect.loc.y + b.rect.size.h + 1,
                )
            }))
            .chain(
                self.rule
                    .iter()
                    .map(|r| (r.loc.y - RULE_GAP, r.loc.y + RULE_GAP)),
            )
            .map(|(a, b)| (a - top, b - top))
            .filter(|(a, b)| a + offset < self.area.size.h && b + offset > 0);
        spans.fold(None, |span, (a, b)| {
            Some(span.map_or((a, b), |(x, y): (i32, i32)| (x.min(a), y.max(b))))
        })
    }

    /// The pick on the next line up (`down` false) or down, as near across as that line goes.
    pub(super) fn step(&self, at: usize, down: bool) -> usize {
        let Some(&(_, line)) = self.picks.get(at) else {
            return at;
        };
        let col = self.picks[..at]
            .iter()
            .rev()
            .take_while(|(_, l)| *l == line)
            .count();
        let to = if down {
            line + 1
        } else {
            match line.checked_sub(1) {
                Some(l) => l,
                None => return at,
            }
        };
        let on: Vec<usize> = (0..self.picks.len())
            .filter(|&i| self.picks[i].1 == to)
            .collect();
        on.get(col).or(on.last()).copied().unwrap_or(at)
    }

    fn put_slots(&mut self, apps: &[usize], left: i32, top: i32, columns: i32, line: usize) {
        for (i, &app) in apps.iter().enumerate() {
            let (col, row) = (i as i32 % columns, i as i32 / columns);
            let x = left + col * SLOT.0 + (SLOT.0 - ICON) / 2;
            let y = top + row * SLOT.1 + 8;
            self.picks
                .push((Pick::Slot(self.slots.len()), line + row as usize));
            self.slots.push(Slot {
                icon: Rectangle::new((x, y).into(), (ICON, ICON).into()),
                label: (x + ICON / 2, y + ICON + 6).into(),
                app,
            });
        }
    }
}

/// What home shows that is not its own: the search typed, the field's state, and where the
/// on-screen keyboard's top is while it is up.
#[derive(Debug, Clone, PartialEq)]
pub struct HomeFacts {
    pub query: String,
    /// The search field is focused, and whether its text is selected.
    pub field: Option<bool>,
    pub keys: Option<i32>,
    /// `appearance.text_scale`.
    pub text: f64,
    /// What the keys picked, by its place in the keys' order.
    pub chosen: Option<usize>,
    /// What the search found besides apps.
    pub found: Vec<crate::found::Found>,
    /// The frequent apps' row, without a search.
    pub frequent: Vec<usize>,
    /// The apps under their categories, shown without a search; none for one grid by name.
    pub groups: Vec<Group>,
    /// Whether the categories are on, when there are any to turn on: the button by the search.
    pub categorize: Option<bool>,
    pub panel: Option<Panel>,
    /// Where it is scrolled to.
    pub offset: f64,
}

/// Home where it does not have the whole display.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Panel {
    /// Over windows, this part of the display wide and high.
    Share(f64, f64),
    /// In an empty drawer, which lies here.
    In(Rectangle<i32, Logical>),
}

/// Where home's parts sit under its top at a text size: the date, the search field and the
/// grid, moved down as the text above them grows; never closer than at size 1.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Widget {
    pub date: i32,
    pub search_top: i32,
    pub search_h: i32,
    pub grid: i32,
}

pub fn widget(text: f64) -> Widget {
    let px = |v: i32| (v as f64 * text.max(1.0)).round() as i32;
    Widget {
        date: px(DATE_TOP),
        search_top: px(SEARCH_TOP),
        search_h: px(SEARCH.1),
        grid: px(WIDGET_H),
    }
}

/// Home as a panel this part of the display wide and high, when it is set to be one and comes
/// over the windows of the cell at hand in `layout`; an empty cell's home is the cell's.
pub fn panel(settings: &subline_config::Settings, layout: &TileLayout) -> Option<(f64, f64)> {
    if settings.choice("home.style") != "window" {
        return None;
    }
    (!layout.cells()[layout.current_cell()].windows().is_empty()).then(|| {
        (
            settings.number("home.window_width"),
            settings.number("home.window_height"),
        )
    })
}

/// Where home lays itself out on a display: the whole of it, under the top bar and over the dock,
/// or a panel in its middle over the windows, without the clock.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Frame {
    /// What home is drawn in.
    pub view: Rectangle<i32, Logical>,
    /// Where its parts start under `view`'s top.
    pub(super) top: i32,
    /// Where the grid ends, the keyboard aside.
    end: i32,
    pub panel: bool,
    /// On what is there already, a drawer: no card of its own and nothing dimmed around it.
    pub bare: bool,
}

/// Home on a display showing `view`, or in `panel`.
pub fn frame(
    view: Rectangle<i32, Logical>,
    insets: crate::state::Insets,
    band: i32,
    panel: Option<Panel>,
) -> Frame {
    let dock = crate::dock::height(band);
    let (w, h) = match panel {
        None => {
            return Frame {
                view,
                top: insets.top,
                end: view.loc.y + view.size.h - dock - 8,
                panel: false,
                bare: false,
            };
        }
        Some(Panel::In(rect)) => {
            return Frame {
                view: rect,
                top: 0,
                end: rect.loc.y + rect.size.h - SPACE_S,
                panel: true,
                bare: true,
            };
        }
        Some(Panel::Share(w, h)) => (w, h),
    };
    let area = Rectangle::<i32, Logical>::new(
        (view.loc.x, view.loc.y + insets.top).into(),
        (view.size.w, (view.size.h - insets.top - dock).max(0)).into(),
    );
    let w = ((view.size.w as f64 * w).round() as i32)
        .max(3 * SLOT.0 + 2 * SPACE_L)
        .min(area.size.w);
    let h = ((view.size.h as f64 * h).round() as i32).min(area.size.h);
    let rect = Rectangle::new(
        (
            area.loc.x + (area.size.w - w) / 2,
            area.loc.y + (area.size.h - h) / 2,
        )
            .into(),
        (w, h).into(),
    );
    Frame {
        view: rect,
        top: 0,
        end: rect.loc.y + rect.size.h - SPACE_L,
        panel: true,
        bare: false,
    }
}

impl Frame {
    /// Where the search field and the grid start under the top: under the clock and the date,
    /// or at the panel's top.
    fn parts(&self, text: f64) -> Widget {
        let widget = widget(text);
        match self.panel {
            true => Widget {
                date: 0,
                search_top: 0,
                search_h: widget.search_h,
                grid: widget.search_h + SPACE_L,
            },
            false => widget,
        }
    }

    /// Where the grid ends: above the dock or the panel's end, or the keyboard.
    pub(super) fn bottom(&self, keys: Option<i32>) -> i32 {
        keys.map_or(self.end, |top| top.min(self.end))
    }

    pub(super) fn columns(&self) -> i32 {
        ((self.view.size.w - 2 * SPACE_L) / SLOT.0).max(if self.bare { 1 } else { 3 })
    }
}

pub(super) fn search_box(frame: &Frame, text: f64) -> Rectangle<i32, Logical> {
    let view = frame.view;
    let w = SEARCH.0.min(view.size.w - 2 * SPACE_L);
    let widget = frame.parts(text);
    Rectangle::new(
        (
            view.loc.x + (view.size.w - w) / 2,
            view.loc.y + frame.top + SPACE_L + widget.search_top,
        )
            .into(),
        (w, widget.search_h).into(),
    )
}

/// The button at the search field's right end that turns the categories on and off.
pub(super) fn categories_button(frame: &Frame, text: f64) -> Rectangle<i32, Logical> {
    let field = search_box(frame, text);
    let side = field.size.h - 8;
    Rectangle::new(
        (field.loc.x + field.size.w - 4 - side, field.loc.y + 4).into(),
        (side, side).into(),
    )
}

impl Home {
    /// Home's scrolling part on a display showing `view`, scrolled by `offset`: what was found
    /// first (an answer, a command), the frequent apps over a rule, the apps, then the windows and
    /// settings found under their titles.
    pub(super) fn sheet(&mut self, frame: &Frame, facts: &HomeFacts, offset: f64) -> Sheet {
        let view = frame.view;
        let shown = self.shown(&facts.query);
        let columns = frame.columns();
        let width = columns * SLOT.0;
        let left = view.loc.x + (view.size.w - width) / 2;
        let top = view.loc.y + frame.top + SPACE_L + frame.parts(facts.text).grid;
        let bottom = frame.bottom(facts.keys);
        // A short display (800x600 at scale 2) leaves the apps no room under the clock.
        let area = Rectangle::new(
            (view.loc.x, top).into(),
            (view.size.w, (bottom - top).max(0)).into(),
        );
        let mut sheet = Sheet {
            slots: Vec::new(),
            boxes: Vec::new(),
            lines: Vec::new(),
            heads: Vec::new(),
            rule: None,
            picks: Vec::new(),
            area,
            min: 0.0,
            height: 0,
        };
        let top = top + offset.round() as i32;
        let (mut y, mut line) = (0, 0);
        let row = |y: i32| {
            Rectangle::<i32, Logical>::new(
                (left + SPACE_S, top + y).into(),
                (width - 2 * SPACE_S, ROW_TALL).into(),
            )
        };
        let found = |first: bool| {
            facts
                .found
                .iter()
                .enumerate()
                .filter(move |(_, f)| f.kind.first() == first)
        };
        for (i, _) in found(true) {
            sheet.picks.push((Pick::Line(sheet.lines.len()), line));
            sheet.lines.push(Line {
                rect: row(y),
                found: i,
            });
            (y, line) = (y + ROW_TALL, line + 1);
        }
        if y > 0 {
            y += SPACE_S;
        }
        if facts.query.is_empty() && !facts.frequent.is_empty() {
            let frequent = &facts.frequent[..facts.frequent.len().min(columns as usize)];
            sheet.put_slots(frequent, left, top + y, columns, line);
            (y, line) = (y + SLOT.1, line + 1);
            sheet.rule = Some(Rectangle::new(
                (left + SPACE_S, top + y + RULE_GAP / 2).into(),
                (width - 2 * SPACE_S, 1).into(),
            ));
            y += RULE_GAP;
        }
        let rows = |n: usize| (n as i32 + columns - 1) / columns;
        if facts.query.is_empty() && !facts.groups.is_empty() {
            for group in &facts.groups {
                let line_y = top + y + GROUP_TITLE / 2;
                y += GROUP_TITLE;
                sheet.put_slots(&group.apps, left, top + y, columns, line);
                let rows = rows(group.apps.len());
                (y, line) = (y + rows * SLOT.1 + GROUP_END, line + rows as usize);
                // A little wider than the slots, whose names reach their edges.
                let rect = Rectangle::new(
                    (left - GROUP_OUT, line_y).into(),
                    (width + 2 * GROUP_OUT, top + y - line_y).into(),
                );
                sheet.boxes.push(GroupBox {
                    name: group.name.clone(),
                    rect,
                    name_x: rect.loc.x + GROUP_RADIUS + GROUP_NAME_GAP,
                });
                y += GROUP_GAP;
            }
        } else {
            sheet.put_slots(&shown, left, top + y, columns, line);
            let rows = rows(shown.len());
            (y, line) = (y + rows * SLOT.1, line + rows as usize);
        }
        let mut heading = None;
        for (i, f) in found(false) {
            let head = f.kind.heading();
            if head.is_some() && head != heading {
                sheet.heads.push((
                    head.clone().unwrap_or_default(),
                    Point::from((left + 16, top + y + 10)),
                ));
                y += HEAD_H;
                heading = head;
            }
            sheet.picks.push((Pick::Line(sheet.lines.len()), line));
            sheet.lines.push(Line {
                rect: row(y),
                found: i,
            });
            (y, line) = (y + ROW_TALL, line + 1);
        }
        sheet.height = y;
        sheet.min = (area.size.h - y).min(0) as f64;
        sheet
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        look::pal,
        theme::{FONT_BODY, FONT_CLOCK, FONT_DATE, FONT_LABEL},
    };

    #[test]
    fn the_clock_date_and_search_do_not_overlap_at_any_text_size() {
        let mut paint = crate::text::Paint::default();
        for text in [0.8, 1.0, 1.25, 1.5, 1.6] {
            paint.set_text_scale(text);
            let h = |paint: &mut crate::text::Paint, s: &str, font| {
                paint.label(s, font, pal().white, 1.0).size.h
            };
            let (clock, date, search) = (
                h(&mut paint, "09:41", FONT_CLOCK),
                h(&mut paint, "10월 13일 화요일", FONT_DATE),
                h(&mut paint, "앱 검색", FONT_BODY),
            );
            let w = widget(text);
            assert!(
                clock <= w.date,
                "{text}: the clock ({clock}) reaches the date ({})",
                w.date
            );
            assert!(
                w.date + date <= w.search_top,
                "{text}: the date reaches the search field"
            );
            assert!(
                search <= w.search_h,
                "{text}: the search text is taller than its field"
            );
            assert!(
                w.search_top + w.search_h < w.grid,
                "{text}: the field reaches the grid"
            );
            let label = h(&mut paint, "App", FONT_LABEL);
            assert!(
                8 + ICON + 6 + label <= SLOT.1,
                "{text}: an app's name reaches the next row"
            );
        }
        assert_eq!(widget(1.0), widget(0.8), "never closer than at size 1");
    }
}
