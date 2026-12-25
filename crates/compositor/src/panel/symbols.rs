//! The symbols panel: what is typed to look for one, the groups to jump to, every symbol group
//! after group in one grid, and the name of the one chosen under it. The arrows choose, Tab goes
//! to the next group, Enter or a tap types it, Esc closes.

use std::ops::Range;
use std::rc::Rc;
use std::time::Instant;

use smithay::{
    input::keyboard::{Keysym, ModifiersState},
    utils::{Logical, Point, Rectangle, Size},
};
use subline_i18n::tr;
use subline_ipc::{ControlHit, SymbolCell, SymbolsState};
use subline_symbols::{Group, Symbol};

use super::{PageId, PageInput, PageKit, Panel};
use crate::{
    control_center::MARGIN,
    input::POINTER_SLOT,
    look::pal,
    motion::Scroller,
    render::ShellElement,
    surfaces::{Cx, Draw, Fx},
    symbols::{After, Section, SectionKind, SymbolFacts},
    text::{Block, Face, LINE, Paint},
    theme::{FONT, FONT_LABEL, FONT_SMALL, GIVE, RADIUS, ROW, SPACE_M, SPACE_S, SPACE_XL},
    touch::TouchTrack,
};

const COLS: i32 = 10;
pub(super) const HEAD_H: i32 = 48;
const FOOT_H: i32 = 36;
const TITLE_H: i32 = 30;
const ROWS: i32 = 7;
/// A symbol's font size, and an emoji's: the emoji font fills its square.
const SYMBOL: f32 = 22.0;
const EMOJI: f32 = 24.0;
/// Symbols not drawn before that one frame draws.
const NEW: usize = 20;

fn title(kind: SectionKind) -> String {
    match kind {
        SectionKind::Recent => tr!("symbols-recent"),
        SectionKind::Found => String::new(),
        SectionKind::Group(group) => match group {
            Group::Smileys => tr!("symbols-smileys"),
            Group::People => tr!("symbols-people"),
            Group::Animals => tr!("symbols-animals"),
            Group::Food => tr!("symbols-food"),
            Group::Travel => tr!("symbols-travel"),
            Group::Activities => tr!("symbols-activities"),
            Group::Objects => tr!("symbols-objects"),
            Group::Signs => tr!("symbols-signs"),
            Group::Flags => tr!("symbols-flags"),
            Group::Punctuation => tr!("symbols-punctuation"),
            Group::Arrows => tr!("symbols-arrows"),
            Group::Shapes => tr!("symbols-shapes"),
            Group::Math => tr!("symbols-math"),
            Group::Currency => tr!("symbols-currency"),
            Group::Units => tr!("symbols-units"),
            Group::Enclosed => tr!("symbols-enclosed"),
            Group::Greek => tr!("symbols-greek"),
            Group::Lines => tr!("symbols-lines"),
            Group::Other => tr!("symbols-other"),
        },
    }
}

fn name(kind: SectionKind) -> &'static str {
    match kind {
        SectionKind::Recent => "recent",
        SectionKind::Found => "found",
        SectionKind::Group(group) => group.name(),
    }
}

/// The symbol a group's button shows.
fn mark(group: Group) -> &'static str {
    match group {
        Group::Smileys => "😀",
        Group::People => "👋",
        Group::Animals => "🐶",
        Group::Food => "🍎",
        Group::Travel => "🚗",
        Group::Activities => "⚽",
        Group::Objects => "💡",
        Group::Signs => "💯",
        Group::Flags => "🏁",
        Group::Punctuation => "※",
        Group::Arrows => "→",
        Group::Shapes => "★",
        Group::Math => "√",
        Group::Currency => "₩",
        Group::Units => "℃",
        Group::Enclosed => "①",
        Group::Greek => "Ω",
        Group::Lines => "┼",
        Group::Other => "☎",
    }
}

fn face(group: Group) -> (Face, f32) {
    if group.emoji() {
        (Face::Emoji, EMOJI)
    } else {
        (Face::Shell, SYMBOL)
    }
}

fn cols(cx: &Cx) -> i32 {
    ((cx.viewport.size.w - 2 * MARGIN - 2 * SPACE_S) / ROW).clamp(1, COLS)
}

/// The groups' buttons take the rows they need for as many as there can be, so the panel's
/// size stays while it is out.
fn groups_h(cols: i32) -> i32 {
    (Group::ALL.len() as i32 + 1 + cols - 1) / cols * ROW
}

pub(super) fn size(cx: &Cx) -> Size<i32, Logical> {
    let cols = cols(cx);
    let fixed = HEAD_H + groups_h(cols) + FOOT_H;
    let room = cx.viewport.size.h - cx.insets.top - 2 * MARGIN - fixed;
    Size::from((
        cols * ROW + 2 * SPACE_S,
        fixed + (room / ROW).clamp(1, ROWS) * ROW,
    ))
}

/// Where a section's title and cells are, from the top of the grid.
struct Placed {
    top: i32,
    title: i32,
    /// Its symbols, counted through all the sections.
    range: Range<usize>,
}

struct Grid {
    cols: usize,
    sections: Vec<Placed>,
    height: i32,
}

impl Grid {
    fn of(facts: &SymbolFacts, cols: i32) -> Self {
        let (mut top, mut first) = (0, 0);
        let sections = facts
            .sections
            .iter()
            .map(|section| {
                let count = section.items.len();
                let title = match section.kind {
                    SectionKind::Found => 0,
                    SectionKind::Recent | SectionKind::Group(_) => TITLE_H,
                };
                let placed = Placed {
                    top,
                    title,
                    range: first..first + count,
                };
                top += title + (count as i32 + cols - 1) / cols * ROW;
                first += count;
                placed
            })
            .collect();
        Self {
            cols: cols as usize,
            sections,
            height: top,
        }
    }

    fn count(&self) -> usize {
        self.sections.last().map_or(0, |s| s.range.end)
    }

    fn section_of(&self, index: usize) -> usize {
        self.sections
            .iter()
            .position(|s| s.range.contains(&index))
            .unwrap_or(0)
    }

    fn cell(&self, index: usize) -> Rectangle<i32, Logical> {
        let Some(section) = self.sections.get(self.section_of(index)) else {
            return Rectangle::default();
        };
        let at = index - section.range.start;
        Rectangle::new(
            (
                (at % self.cols) as i32 * ROW,
                section.top + section.title + (at / self.cols) as i32 * ROW,
            )
                .into(),
            (ROW, ROW).into(),
        )
    }

    fn at(&self, pos: Point<f64, Logical>) -> Option<usize> {
        let section = self
            .sections
            .iter()
            .rev()
            .find(|s| pos.y >= (s.top + s.title) as f64)?;
        let col = (pos.x / ROW as f64).floor();
        if !(0.0..self.cols as f64).contains(&col) {
            return None;
        }
        let row = (pos.y - (section.top + section.title) as f64) / ROW as f64;
        let index = section.range.start + row as usize * self.cols + col as usize;
        section.range.contains(&index).then_some(index)
    }

    /// `rows` down (up below 0) from `index`, in the same column, on into the sections around.
    fn down(&self, index: usize, rows: i32) -> usize {
        let mut section = self.section_of(index);
        let mut at = index - self.sections.get(section).map_or(0, |s| s.range.start);
        for _ in 0..rows.unsigned_abs() {
            let (len, col) = (self.sections[section].range.len(), at % self.cols);
            let last = (len - 1) / self.cols * self.cols;
            if rows > 0 {
                if at + self.cols < len {
                    at += self.cols;
                } else if at < last {
                    at = len - 1;
                } else if section + 1 < self.sections.len() {
                    section += 1;
                    at = col.min(self.sections[section].range.len() - 1);
                }
            } else if at >= self.cols {
                at -= self.cols;
            } else if section > 0 {
                section -= 1;
                let len = self.sections[section].range.len();
                at = ((len - 1) / self.cols * self.cols + col).min(len - 1);
            }
        }
        self.sections[section].range.start + at
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Hit {
    Cell(usize),
    Group(usize),
    /// The head, where a name is typed: it calls the keyboard.
    Head,
}

#[derive(Debug, Clone)]
struct SymbolTouch {
    track: TouchTrack,
    /// The scroll when it landed.
    from: f64,
    hit: Option<Hit>,
    scrolling: bool,
}

/// A display's symbols panel as it is shown and touched there.
#[derive(Debug, Default)]
pub struct SymbolView {
    chosen: usize,
    scroll: Scroller,
    filter: String,
    touch: Option<SymbolTouch>,
    /// Some in sight are still to be drawn.
    drawing: bool,
}

impl SymbolView {
    pub fn animating(&self) -> bool {
        self.scroll.slide.motion.is_moving() || self.drawing
    }

    pub(super) fn tick(&mut self, shown: bool, now: Instant) {
        self.drawing &= shown;
        self.scroll.slide.settled(now, crate::motion::SETTLED_PX);
    }
}

fn facts(kit: &PageKit) -> Rc<SymbolFacts> {
    kit.symbols.clone().unwrap_or_default()
}

fn symbol(facts: &SymbolFacts, grid: &Grid, index: usize) -> Option<&'static Symbol> {
    let section = grid.section_of(index);
    let first = grid.sections.get(section)?.range.start;
    facts.sections[section].items.get(index - first).copied()
}

/// The parts of the panel at `rect`.
struct Places {
    groups: Rectangle<i32, Logical>,
    list: Rectangle<i32, Logical>,
    foot: Rectangle<i32, Logical>,
}

impl Places {
    /// What is found has the groups' room too.
    fn of(rect: Rectangle<i32, Logical>, cols: i32, facts: &SymbolFacts) -> Self {
        let x = rect.loc.x + SPACE_S;
        let found = facts.sections.iter().any(|s| s.kind == SectionKind::Found);
        let groups_h = if found { 0 } else { groups_h(cols) };
        let groups = Rectangle::new(
            (x, rect.loc.y + HEAD_H).into(),
            (cols * ROW, groups_h).into(),
        );
        let top = groups.loc.y + groups_h;
        let bottom = rect.loc.y + rect.size.h - FOOT_H;
        Self {
            groups,
            list: Rectangle::new((x, top).into(), (cols * ROW, bottom - top).into()),
            foot: Rectangle::new((rect.loc.x, bottom).into(), (rect.size.w, FOOT_H).into()),
        }
    }

    fn group(&self, i: usize, cols: i32) -> Rectangle<i32, Logical> {
        let (i, cols) = (i as i32, cols.max(1));
        Rectangle::new(
            self.groups.loc + Point::from((i % cols * ROW, i / cols * ROW)),
            (ROW, ROW).into(),
        )
    }
}

impl Panel {
    /// Another filter chooses the first and shows the top.
    fn symbols_sync(&mut self, facts: &SymbolFacts, grid: &Grid, sight: i32) {
        let view = &mut self.symbols;
        if view.filter != facts.filter {
            view.filter.clone_from(&facts.filter);
            view.chosen = 0;
            view.scroll = Scroller::default();
        }
        view.chosen = view.chosen.min(grid.count().saturating_sub(1));
        view.scroll
            .fit(0.0, (grid.height - sight) as f64, sight as f64 * GIVE);
    }

    fn symbols_choose(&mut self, cx: &mut Cx, grid: &Grid, index: usize, sight: i32) {
        self.symbols.chosen = index;
        let cell = grid.cell(index);
        let above = grid
            .sections
            .iter()
            .find(|s| s.range.start == index)
            .map_or(0, |s| s.title);
        self.symbols.scroll.show(
            (cell.loc.y + ROW - sight) as f64,
            (cell.loc.y - above) as f64,
            Instant::now(),
            cx.config.spring_omega,
        );
        cx.redraw();
    }

    /// Section `i` at the top of the list, its first symbol chosen.
    fn symbols_go(&mut self, cx: &mut Cx, grid: &Grid, i: usize) {
        let Some(section) = grid.sections.get(i) else {
            return;
        };
        self.symbols.chosen = section.range.start;
        let top = section.top as f64;
        self.symbols
            .scroll
            .show(top, top, Instant::now(), cx.config.spring_omega);
        cx.redraw();
    }

    fn symbols_hit(
        &self,
        facts: &SymbolFacts,
        grid: &Grid,
        places: &Places,
        pos: Point<f64, Logical>,
    ) -> Option<Hit> {
        if pos.y < places.groups.loc.y as f64 {
            return Some(Hit::Head);
        }
        if places.groups.to_f64().contains(pos) {
            return (0..facts.sections.len())
                .find(|&i| {
                    let button = places.group(i, grid.cols as i32);
                    button.to_f64().contains(pos)
                })
                .map(Hit::Group);
        }
        let list = places.list.to_f64();
        let scroll = self.symbols.scroll.value(Instant::now());
        list.contains(pos)
            .then(|| grid.at(pos - list.loc + Point::from((0.0, scroll))))
            .flatten()
            .map(Hit::Cell)
    }

    pub(super) fn symbols_input(
        &mut self,
        cx: &mut Cx,
        kit: &mut PageKit,
        paint: &mut Paint,
        input: PageInput,
    ) -> bool {
        let Some(rect) = self.page_rect(PageId::Symbols, cx, kit, paint) else {
            return false;
        };
        let (facts, cols) = (facts(kit), cols(cx));
        let grid = Grid::of(&facts, cols);
        let places = Places::of(rect, cols, &facts);
        let sight = places.list.size.h;
        self.symbols_sync(&facts, &grid, sight);
        match input {
            PageInput::Down { slot, pos } => {
                let hit = self.symbols_hit(&facts, &grid, &places, pos);
                let (from, gliding) = self.symbols.scroll.grab(Instant::now(), cx.mm(10.0));
                self.symbols.touch = Some(SymbolTouch {
                    track: TouchTrack::new(slot, pos, cx.config.velocity_window_us),
                    from,
                    hit: hit.filter(|_| !gliding),
                    scrolling: false,
                });
                cx.redraw();
                true
            }
            PageInput::Motion {
                t_us,
                pos,
                panel_moved,
            } => {
                let threshold = cx.mm(cx.config.move_threshold_mm);
                let listed = |p: Point<f64, Logical>| places.list.to_f64().contains(p);
                let view = &mut self.symbols;
                let Some(touch) = &mut view.touch else {
                    return false;
                };
                touch.track.last = pos;
                let d = touch.track.moved();
                if !touch.scrolling
                    && !panel_moved
                    && view.scroll.max > 0.0
                    && listed(touch.track.start)
                    && d.y.abs() > threshold
                    && d.y.abs() >= d.x.abs()
                {
                    touch.scrolling = true;
                }
                if touch.scrolling || d.x.hypot(d.y) > threshold {
                    touch.hit = None;
                }
                if !touch.scrolling {
                    return false;
                }
                let raw = touch.from - d.y;
                touch.track.velocity.push(t_us, raw);
                view.scroll.drag(raw);
                cx.redraw();
                true
            }
            PageInput::Up { panel_moved, .. } => {
                let Some(touch) = self.symbols.touch.take() else {
                    return false;
                };
                cx.redraw();
                let scroll = &mut self.symbols.scroll;
                if touch.scrolling {
                    let velocity = touch.track.velocity.velocity();
                    scroll.release(velocity, Instant::now(), cx.config);
                    return true;
                }
                scroll.settle(Instant::now(), cx.config.spring_omega);
                let Some(hit) = touch.hit.filter(|_| !panel_moved) else {
                    return false;
                };
                match hit {
                    Hit::Cell(index) => {
                        self.symbols.chosen = index;
                        let after = if touch.track.slot == POINTER_SLOT {
                            After::Close
                        } else {
                            After::Stay
                        };
                        if let Some(symbol) = symbol(&facts, &grid, index) {
                            cx.fx.push(Fx::SymbolPick(symbol, after));
                        }
                    }
                    Hit::Group(i) => self.symbols_go(cx, &grid, i),
                    Hit::Head => cx.fx.push(Fx::OskShow),
                }
                true
            }
            PageInput::Cancel => {
                self.symbols.touch = None;
                self.symbols
                    .scroll
                    .settle(Instant::now(), cx.config.spring_omega);
                true
            }
            PageInput::Scroll { delta, .. } => {
                if delta.y == 0.0 || self.symbols.touch.is_some() {
                    return false;
                }
                self.symbols
                    .scroll
                    .wheel(delta.y, Instant::now(), cx.config.spring_omega);
                cx.redraw();
                true
            }
            PageInput::Key { sym, mods } => {
                self.symbols_key(cx, &facts, &grid, sight, Pressed { sym, mods })
            }
            PageInput::KeyUp { .. } | PageInput::Secondary { .. } => false,
        }
    }

    /// The arrows, the page keys, Tab, Enter and Esc; what else is typed goes to the field.
    fn symbols_key(
        &mut self,
        cx: &mut Cx,
        facts: &SymbolFacts,
        grid: &Grid,
        sight: i32,
        Pressed { sym, mods }: Pressed,
    ) -> bool {
        let enter = matches!(sym, Keysym::Return | Keysym::KP_Enter);
        if mods.alt || mods.logo || (mods.ctrl && !enter) {
            return false;
        }
        if sym == Keysym::Escape {
            cx.fx.push(Fx::SymbolsClose);
            return true;
        }
        let (at, count) = (self.symbols.chosen, grid.count());
        let page = (sight / ROW - 1).max(1);
        let to = match sym {
            Keysym::Left => Some(at.saturating_sub(1)),
            Keysym::Right => Some(at + 1),
            Keysym::Up => (count > 0).then(|| grid.down(at, -1)),
            Keysym::Down => (count > 0).then(|| grid.down(at, 1)),
            Keysym::Page_Up => (count > 0).then(|| grid.down(at, -page)),
            Keysym::Page_Down => (count > 0).then(|| grid.down(at, page)),
            Keysym::Tab | Keysym::ISO_Left_Tab => {
                let (now, len) = (grid.section_of(at), grid.sections.len().max(1));
                let step = if sym == Keysym::Tab { 1 } else { len - 1 };
                self.symbols_go(cx, grid, (now + step) % len);
                return true;
            }
            _ if enter => {
                if let Some(symbol) = symbol(facts, grid, at) {
                    cx.fx.push(Fx::SymbolPick(symbol, After::Close));
                }
                return true;
            }
            _ => return false,
        };
        if let Some(to) = to.filter(|_| count > 0) {
            self.symbols_choose(cx, grid, to.min(count - 1), sight);
        }
        true
    }

    pub(super) fn symbols_elements<R>(
        &mut self,
        cx: &mut Cx,
        kit: &mut PageKit,
        draw: &mut Draw<R>,
        rect: Rectangle<i32, Logical>,
    ) -> Vec<ShellElement<R>>
    where
        R: crate::bake::Bake,
    {
        let (facts, cols) = (facts(kit), cols(cx));
        let grid = Grid::of(&facts, cols);
        let places = Places::of(rect, cols, &facts);
        self.symbols_sync(&facts, &grid, places.list.size.h);
        let scroll = self.symbols.scroll.value(cx.frame).round() as i32;
        let hovered = kit
            .pointer
            .filter(|p| places.list.to_f64().contains(*p))
            .and_then(|p| {
                grid.at(p - places.list.loc.to_f64() + Point::from((0.0, scroll as f64)))
            });
        let pressed = self.symbols.touch.as_ref().and_then(|t| t.hit);
        let mut make = NEW;
        let mut elements = head_elements(draw, rect, &facts.filter);
        let current = grid
            .sections
            .iter()
            .rposition(|s| s.top <= scroll + SPACE_XL)
            .unwrap_or(0);
        for (i, section) in facts.sections.iter().enumerate() {
            if section.kind == SectionKind::Found {
                continue;
            }
            let button = places.group(i, cols);
            let lit = i == current || pressed == Some(Hit::Group(i));
            elements.extend(group_elements(draw, section, button, lit, &mut make));
        }
        let shown = pressed
            .and_then(|hit| match hit {
                Hit::Cell(index) => Some(index),
                Hit::Group(_) | Hit::Head => None,
            })
            .or(hovered)
            .unwrap_or(self.symbols.chosen);
        elements.extend(foot_elements(draw, places.foot, &facts, &grid, shown));

        let mut cells = Vec::new();
        let list = places.list;
        let seen = scroll..scroll + list.size.h;
        for (section, placed) in facts.sections.iter().zip(&grid.sections) {
            if placed.title > 0 && placed.top < seen.end && placed.top + TITLE_H > seen.start {
                let label =
                    draw.paint
                        .label(&title(section.kind), FONT_SMALL, pal().dim, draw.scale);
                let at = list.loc
                    + Point::from((
                        SPACE_S,
                        placed.top - scroll + TITLE_H - label.size.h - SPACE_S / 2,
                    ));
                cells.extend(label.shell(draw.renderer, at, draw.scale, 1.0));
            }
            let first = placed.top + placed.title;
            let rows = placed.range.len().div_ceil(grid.cols);
            let from = ((seen.start - first) / ROW).clamp(0, rows as i32) as usize;
            let to = ((seen.end - first + ROW - 1) / ROW).clamp(0, rows as i32) as usize;
            let range = from * grid.cols..(to * grid.cols).min(placed.range.len());
            for at in range {
                let index = placed.range.start + at;
                let mut cell = grid.cell(index);
                cell.loc += list.loc - Point::from((0, scroll));
                let symbol = section.items[at];
                let (face, font) = face(symbol.group);
                let label =
                    draw.paint
                        .faced(symbol.text, font, pal().white, draw.scale, face, &mut make);
                if let Some(label) = label {
                    let at = label.centered_in(cell);
                    cells.extend(label.shell(draw.renderer, at, draw.scale, 1.0));
                }
                if index == shown || index == self.symbols.chosen {
                    let alpha = if index == shown { 1.0 } else { 0.5 };
                    cells.extend(
                        draw.paint
                            .rounded(cell.size, RADIUS / 2, pal().raised, draw.scale)
                            .shell(draw.renderer, cell.loc, draw.scale, alpha),
                    );
                }
            }
        }
        if grid.count() == 0 {
            let label = draw
                .paint
                .label(&tr!("symbols-none"), FONT, pal().dim, draw.scale);
            let row = Rectangle::new(list.loc, (list.size.w, ROW).into());
            cells.extend(label.shell(draw.renderer, label.centered_in(row), draw.scale, 1.0));
        }
        self.symbols.drawing = make == 0;
        if self.symbols.drawing {
            cx.redraw();
        }
        elements.extend(crate::draw::cropped(
            cells,
            list.to_physical_precise_round(draw.scale),
            draw.scale,
        ));
        elements
    }

    /// The panel as shown, for IPC.
    pub(crate) fn symbols_report(
        &mut self,
        cx: &Cx,
        kit: &mut PageKit,
        paint: &mut Paint,
    ) -> Option<SymbolsState> {
        let rect = self.page_rect(PageId::Symbols, cx, kit, paint)?;
        let (facts, cols) = (facts(kit), cols(cx));
        let grid = Grid::of(&facts, cols);
        let places = Places::of(rect, cols, &facts);
        self.symbols_sync(&facts, &grid, places.list.size.h);
        let at = |r: Rectangle<i32, Logical>| {
            let loc = r.loc - cx.viewport.loc;
            [loc.x, loc.y, r.size.w, r.size.h]
        };
        let scroll = self.symbols.scroll.value(Instant::now()).round() as i32;
        let cells = (0..grid.count())
            .filter_map(|index| {
                let mut cell = grid.cell(index);
                cell.loc += places.list.loc - Point::from((0, scroll));
                places.list.contains_rect(cell).then(|| SymbolCell {
                    text: symbol(&facts, &grid, index).map_or("", |s| s.text).into(),
                    chosen: index == self.symbols.chosen,
                    rect: at(cell),
                })
            })
            .collect();
        let groups = facts
            .sections
            .iter()
            .enumerate()
            .filter(|(_, s)| s.kind != SectionKind::Found)
            .map(|(i, s)| ControlHit {
                name: name(s.kind).to_owned(),
                rect: at(places.group(i, cols)),
            })
            .collect();
        Some(SymbolsState {
            filter: facts.filter.clone(),
            count: grid.count(),
            name: symbol(&facts, &grid, self.symbols.chosen)
                .map_or("", |s| s.ko)
                .to_owned(),
            groups,
            cells,
        })
    }
}

struct Pressed {
    sym: Keysym,
    mods: ModifiersState,
}

fn head_elements<R>(
    draw: &mut Draw<R>,
    rect: Rectangle<i32, Logical>,
    filter: &str,
) -> Vec<ShellElement<R>>
where
    R: crate::bake::Bake,
{
    let typing = !filter.is_empty();
    let block = Block {
        width: rect.size.w - 2 * SPACE_M - 6,
        lines: 1,
        bold: !typing,
    };
    let title;
    let text = if typing {
        filter
    } else {
        title = tr!("symbols-title");
        &title
    };
    let label = draw.paint.block(text, FONT, pal().white, draw.scale, block);
    let size = label.size;
    let at = rect.loc + Point::from((SPACE_M, (HEAD_H - size.h) / 2));
    let mut elements: Vec<_> = label
        .shell(draw.renderer, at, draw.scale, 1.0)
        .into_iter()
        .collect();
    if typing {
        let caret = draw
            .paint
            .rounded((2, 20).into(), 0, pal().accent, draw.scale);
        let at = rect.loc + Point::from((SPACE_M + size.w + 3, (HEAD_H - 20) / 2));
        elements.extend(caret.shell(draw.renderer, at, draw.scale, 1.0));
    } else {
        let hint = draw
            .paint
            .label(&tr!("symbols-hint"), FONT_SMALL, pal().dim, draw.scale);
        let at = rect.loc
            + Point::from((
                rect.size.w - SPACE_M - hint.size.w,
                (HEAD_H - hint.size.h) / 2,
            ));
        if at.x > rect.loc.x + SPACE_M + size.w + SPACE_M {
            elements.extend(hint.shell(draw.renderer, at, draw.scale, 1.0));
        }
    }
    elements
}

fn group_elements<R>(
    draw: &mut Draw<R>,
    section: &Section,
    button: Rectangle<i32, Logical>,
    lit: bool,
    make: &mut usize,
) -> Vec<ShellElement<R>>
where
    R: crate::bake::Bake,
{
    let color = if lit { pal().white } else { pal().dim };
    let alpha = if lit { 1.0 } else { 0.7 };
    let mut elements = Vec::new();
    let label = match section.kind {
        SectionKind::Group(group) => {
            let (face, _) = face(group);
            draw.paint
                .faced(mark(group), FONT + 2.0, color, draw.scale, face, make)
        }
        SectionKind::Recent | SectionKind::Found => {
            Some(
                draw.paint
                    .label(&title(section.kind), FONT_SMALL, color, draw.scale),
            )
        }
    };
    if let Some(label) = label {
        let at = label.centered_in(button);
        elements.extend(label.shell(draw.renderer, at, draw.scale, alpha));
    }
    if lit {
        let back = Rectangle::new(
            button.loc + Point::from((2, 4)),
            button.size - Size::from((4, 8)),
        );
        elements.extend(
            draw.paint
                .rounded(back.size, RADIUS / 2, pal().raised, draw.scale)
                .shell(draw.renderer, back.loc, draw.scale, 1.0),
        );
    }
    elements
}

/// The name of symbol `index`, in the shell's language and then in the other.
fn foot_elements<R>(
    draw: &mut Draw<R>,
    foot: Rectangle<i32, Logical>,
    facts: &SymbolFacts,
    grid: &Grid,
    index: usize,
) -> Vec<ShellElement<R>>
where
    R: crate::bake::Bake,
{
    let mut elements = Vec::new();
    let Some(symbol) = symbol(facts, grid, index) else {
        return elements;
    };
    let (first, second) = match subline_i18n::lang() {
        subline_i18n::Lang::Ko => (symbol.ko, symbol.en),
        subline_i18n::Lang::En => (symbol.en, symbol.ko),
    };
    let width = foot.size.w - 2 * SPACE_M;
    let first = draw.paint.fit(first, FONT_LABEL, width);
    let label = draw
        .paint
        .block(&first, FONT_LABEL, pal().white, draw.scale, LINE);
    let w = label.size.w;
    let at = foot.loc + Point::from((SPACE_M, (FOOT_H - label.size.h) / 2));
    elements.extend(label.shell(draw.renderer, at, draw.scale, 1.0));
    let left = width - w - SPACE_S;
    if left > 2 * SPACE_XL {
        let second = draw.paint.fit(second, FONT_SMALL, left);
        let label = draw.paint.label(&second, FONT_SMALL, pal().dim, draw.scale);
        let at = foot.loc + Point::from((SPACE_M + w + SPACE_S, (FOOT_H - label.size.h) / 2));
        elements.extend(label.shell(draw.renderer, at, draw.scale, 1.0));
    }
    elements
}
