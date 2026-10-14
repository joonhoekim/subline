use std::time::Instant;

use smithay::{
    desktop::Window,
    backend::renderer::{
        ImportAll, ImportMem, Renderer,
        element::{
            Kind,
            solid::{SolidColorBuffer, SolidColorRenderElement},
        },
    },
    utils::{Logical, Point, Rectangle},
};
use subline_ipc::{Action, View};

use crate::theme::{ACCENT, FONT_SMALL, WHITE};
use crate::{
    ipc::ipc_window,
    render::ShellElement,
    layout::Mode,
    panel::PanelKind,
    shell::TopZone,
    state::Subline,
    status::{Piece, Status},
    surfaces::{Cx, Draw, Here},
};

pub const STRIP_H: i32 = 32;
const PAD: i32 = 16;
const STRIP_BG: [f32; 4] = [0.0, 0.0, 0.0, 1.0];
// Premultiplied alpha.
const ICON: i32 = 20;
const ICON_GAP: i32 = 8;
const SHOWN_BG: [f32; 4] = [0.20, 0.21, 0.24, 1.0];
const FOCUS_BAR: [f32; 4] = [0.80, 0.80, 0.80, 1.0];
const DOT: [f32; 4] = [0.75, 0.75, 0.75, 1.0];
const HOME_D: i32 = 16;
const HOME_RING: i32 = 2;
const HOME_RING_COLOR: [u8; 4] = [191, 191, 191, 255];
const HOME_HOLE: [u8; 4] = [0, 0, 0, 255];
/// Past the last of the left's targets, what still counts as a click on it.
const CLICK_PAD: f64 = 5.0;
/// A workspace's box in the strip, and between boxes.
const BOX: i32 = 20;
const BOX_GAP: i32 = 4;
const BOXES: usize = 9;
const BOX_CURRENT: [u8; 4] = [210, 210, 210, 255];
const BOX_IDLE: [u8; 4] = [60, 62, 68, 255];
const CELL_USED: [u8; 4] = [120, 122, 128, 255];
/// A grid cell's square in the strip at most, and between squares.
const CELL_MAX: i32 = 7;
const CELL_GAP: i32 = 2;
const BOX_TEXT_CURRENT: [u8; 4] = [20, 20, 20, 255];
/// The tray's dot, while an item asks for attention; a finger takes it this much wider.
const TRAY_DOT: i32 = 8;
const TRAY_HIT: i32 = 10;
/// The badge with the number of the grid the display shows.
const GRID_BG: [u8; 4] = [78, 82, 94, 255];

pub struct StripLayout {
    /// Home's circle, filled while home is shown.
    pub home: Rectangle<i32, Logical>,
    pub workspaces: Vec<(Rectangle<i32, Logical>, bool)>,
    /// In grid mode the workspaces are the grid's cells drawn small in their places, without
    /// numbers: whether each has windows.
    pub cells: Option<Vec<bool>>,
    pub icons: Vec<StripIcon>,
    /// Columns cut off at either end.
    pub more: (bool, bool),
    /// Keeps its place while the panel comes out over it, so nothing moves under the finger.
    pub count: Option<(Rectangle<i32, Logical>, usize)>,
    /// After the count, while a tray item asks for attention.
    pub tray: Option<Rectangle<i32, Logical>>,
    /// Which grid the display shows, beside its cells, while there is more than one.
    pub grid: Option<(Rectangle<i32, Logical>, usize)>,
    pub status: Rectangle<i32, Logical>,
    /// Zone boundaries: left of the first is home, right of the second control center.
    pub bounds: (f64, f64),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StripTarget {
    Home,
    Grid,
    Cells,
}

pub struct StripIcon {
    pub rect: Rectangle<i32, Logical>,
    pub window: Window,
    pub shown: bool,
    pub focused: bool,
}

#[derive(Default)]
pub struct Strip {
    solids: Vec<SolidColorBuffer>,
}

/// What the strip shows besides the display's own layout.
#[derive(Debug, Clone)]
pub struct StripFacts {
    pub status: Status,
    /// Notifications kept.
    pub notes: usize,
    /// Grids there are.
    pub grids: usize,
    /// A tray item asks for attention.
    pub attention: bool,
}

impl Strip {
    pub fn layout(cx: &Cx, facts: &StripFacts, status_w: i32) -> StripLayout {
        let view = cx.viewport;
        let layout = cx.layout;
        let y = view.loc.y + (STRIP_H - ICON) / 2;
        let home = Rectangle::new((view.loc.x + PAD, y).into(), (ICON, ICON).into());
        let status = Rectangle::new((view.loc.x + view.size.w - PAD - status_w, view.loc.y).into(), (status_w, STRIP_H).into());
        // The empty workspace kept at the bottom is not shown, unless it is the current one.
        let active = layout.active_workspace();
        let count = match layout.mode() {
            Mode::Fixed(count) => count,
            Mode::Grid { .. } => 0,
            Mode::Dynamic => (layout.workspaces().len().saturating_sub(1)).max(active + 1).max(1),
        }
        .min(BOXES);
        let after_home = home.loc.x + home.size.w + 10;
        let badge = (facts.grids > 1).then(|| (Rectangle::new((after_home, view.loc.y + (STRIP_H - BOX) / 2).into(), (BOX, BOX).into()), cx.grid + 1));
        let boxes_x = after_home + badge.map_or(0, |_| BOX + 6);
        let boxes_y = view.loc.y + (STRIP_H - BOX) / 2;
        let mut workspaces: Vec<_> = (0..count as i32)
            .map(|i| (Rectangle::new((boxes_x + i * (BOX + BOX_GAP), boxes_y).into(), (BOX, BOX).into()), i as usize == active))
            .collect();
        let cells = layout.grid().map(|(rows, columns)| {
            let (rows, columns) = (rows as i32, columns as i32);
            let room = STRIP_H - 8;
            let side = ((room - (rows - 1) * CELL_GAP) / rows).min((room - (columns - 1) * CELL_GAP) / columns).clamp(2, CELL_MAX);
            let top = view.loc.y + (STRIP_H - rows * side - (rows - 1) * CELL_GAP) / 2;
            workspaces = (0..rows * columns)
                .map(|i| {
                    let at = (boxes_x + (i % columns) * (side + CELL_GAP), top + (i / columns) * (side + CELL_GAP));
                    (Rectangle::new(at.into(), (side, side).into()), i as usize == active)
                })
                .collect();
            layout.workspaces().iter().map(|ws| !ws.columns().is_empty()).collect()
        });
        let left_end = workspaces.last().map_or(boxes_x, |(r, _)| r.loc.x + r.size.w);

        let notes = facts.notes;
        let count_w = if notes > 0 { BOX.max(8 + 7 * notes.to_string().len() as i32) } else { 0 };
        let count_gap = if count_w > 0 { 2 * ICON_GAP } else { 0 };
        let dot_w = if facts.attention { TRAY_DOT + 2 * ICON_GAP } else { 0 };

        let ws = &layout.workspaces()[layout.active_workspace()];
        let columns = if cx.settings.flag("strip.ribbon_icons") { ws.columns() } else { &[] };
        let room = (status.loc.x - left_end - 4 * PAD - count_w - count_gap - dot_w).max(0);
        let fit = ((room + ICON_GAP) / (ICON + ICON_GAP)).max(1) as usize;
        let active = ws.active_column();
        let first = active.saturating_sub(fit / 2).min(columns.len().saturating_sub(fit));
        let shown_cols = &columns[first..columns.len().min(first + fit)];
        let ribbon_w = cx.work_area().size.w;
        let mut x_on_ribbon = -layout.view_x();
        for c in &columns[..first] {
            x_on_ribbon += c.width.pixels(ribbon_w);
        }
        // A cell's tiles are all on screen together.
        let grid = cells.is_some();
        let n = shown_cols.len() as i32;
        let width = n * ICON + (n - 1).max(0) * ICON_GAP;
        let gap = if n > 0 { count_gap } else { 0 };
        let left = view.loc.x + (view.size.w - width - gap - count_w - dot_w) / 2;
        let count = (count_w > 0).then(|| (Rectangle::new((left + width + gap, boxes_y).into(), (count_w, BOX).into()), notes));
        let after = left + width + gap + count_w;
        let tray = facts.attention.then(|| Rectangle::new((after + if n > 0 || count_w > 0 { 2 * ICON_GAP } else { 0 }, view.loc.y + (STRIP_H - TRAY_DOT) / 2).into(), (TRAY_DOT, TRAY_DOT).into()));
        let icons: Vec<StripIcon> = shown_cols
            .iter()
            .zip(0..)
            .map(|(c, i)| {
                let w = c.width.pixels(ribbon_w);
                let shown = grid || x_on_ribbon < ribbon_w && x_on_ribbon + w > 0;
                x_on_ribbon += w;
                StripIcon {
                    rect: Rectangle::new((left + i * (ICON + ICON_GAP), y).into(), (ICON, ICON).into()),
                    window: c.window.clone(),
                    shown,
                    focused: first + i as usize == active,
                }
            })
            .collect();
        let center = (view.loc.x + view.size.w / 2) as f64;
        let (from, to) = match (icons.first(), icons.last()) {
            (Some(a), Some(b)) => (a.rect.loc.x as f64, (b.rect.loc.x + ICON) as f64),
            _ => (center, center),
        };
        let (from, to) = match count {
            Some((r, _)) => (from.min(r.loc.x as f64), (r.loc.x + r.size.w) as f64),
            None => (from, to),
        };
        let (from, to) = match tray {
            Some(r) => (from.min(r.loc.x as f64), (r.loc.x + r.size.w) as f64),
            None => (from, to),
        };
        let bounds = ((left_end as f64 + from) / 2.0, (to + status.loc.x as f64) / 2.0);
        let more = (first > 0, first + shown_cols.len() < columns.len());
        StripLayout { home, workspaces, cells, icons, more, count, tray, grid: badge, status, bounds }
    }

    /// As measured for a hit rather than drawn.
    pub fn layout_measured(cx: &Cx, facts: &StripFacts, paint: &mut crate::text::Paint) -> StripLayout {
        Self::layout(cx, facts, facts.status.width(paint))
    }

    /// `along` is 0..1 across the screen.
    pub fn zone_at(cx: &Cx, layout: &StripLayout, along: f64) -> TopZone {
        let view = cx.viewport;
        let x = view.loc.x as f64 + along * view.size.w as f64;
        if x < layout.bounds.0 {
            TopZone::Left
        } else if x > layout.bounds.1 {
            TopZone::Right
        } else {
            TopZone::Center { x }
        }
    }

    /// Each of the left's targets runs to halfway to the next; the screen's edge is home's.
    pub fn target_at(cx: &Cx, layout: &StripLayout, x: f64) -> Option<StripTarget> {
        let span = |r: Rectangle<i32, Logical>| (r.loc.x as f64, (r.loc.x + r.size.w) as f64);
        let mut targets = vec![(StripTarget::Home, span(layout.home))];
        if let Some((rect, _)) = layout.grid {
            targets.push((StripTarget::Grid, span(rect)));
        }
        if let (Some((first, _)), Some((last, _))) = (layout.workspaces.first(), layout.workspaces.last()) {
            targets.push((StripTarget::Cells, (first.loc.x as f64, (last.loc.x + last.size.w) as f64)));
        }
        let mut from = cx.viewport.loc.x as f64;
        for (i, &(target, (_, right))) in targets.iter().enumerate() {
            let to = targets.get(i + 1).map_or(right + CLICK_PAD, |(_, (left, _))| (right + left) / 2.0);
            if (from..to).contains(&x) {
                return Some(target);
            }
            from = to;
        }
        None
    }

    /// Within half a gap.
    pub fn window_at(layout: &StripLayout, x: f64) -> Option<Window> {
        layout
            .icons
            .iter()
            .map(|i| (((i.rect.loc.x + ICON / 2) as f64 - x).abs(), &i.window))
            .filter(|(d, _)| *d <= (ICON + ICON_GAP) as f64 / 2.0)
            .min_by(|a, b| a.0.total_cmp(&b.0))
            .map(|(_, w)| w.clone())
    }

    pub fn count_at(layout: &StripLayout, x: f64) -> bool {
        layout.count.is_some_and(|(r, _)| (r.loc.x as f64..=(r.loc.x + r.size.w) as f64).contains(&x))
    }

    pub fn tray_at(layout: &StripLayout, x: f64) -> bool {
        layout.tray.is_some_and(|r| ((r.loc.x - TRAY_HIT) as f64..=(r.loc.x + r.size.w + TRAY_HIT) as f64).contains(&x))
    }

    /// A click on the strip: on the left home's circle, the grid's number or its cells, each only
    /// where it is; beside the windows the notifications; elsewhere what a tap at the top edge
    /// there does. None off the strip.
    pub fn click(cx: &Cx, facts: &StripFacts, paint: &mut crate::text::Paint, reserve: i32, pos: Point<f64, Logical>) -> Option<StripClick> {
        let view = cx.viewport.to_f64();
        if !view.contains(pos) || pos.y >= view.loc.y + reserve as f64 {
            return None;
        }
        let layout = Self::layout_measured(cx, facts, paint);
        let zone = Self::zone_at(cx, &layout, (pos.x - view.loc.x) / view.size.w);
        if zone == TopZone::Left {
            return Some(StripClick::Left(Self::target_at(cx, &layout, pos.x)));
        }
        // A mouse cannot pull the notifications down: a click beside the windows opens them.
        if let TopZone::Center { x } = zone
            && Self::tray_at(&layout, x)
        {
            return Some(StripClick::Tray);
        }
        if let TopZone::Center { x } = zone
            && Self::window_at(&layout, x).is_none()
        {
            return Some(StripClick::Notifications);
        }
        Some(StripClick::Edge(zone))
    }

    /// `out`: how far the notifications panel is out; `home_up`: home's own grid is up.
    pub fn render<R>(&mut self, cx: &Cx, draw: &mut Draw<R>, facts: &StripFacts, out: f64, home_up: bool) -> Vec<ShellElement<R>>
    where
        R: Renderer + ImportAll + ImportMem,
        R::TextureId: Clone + Send + 'static,
    {
        let Draw { renderer, paint, icons, scale } = draw;
        let (renderer, scale) = (&mut **renderer, *scale);
        let view = cx.viewport;
        let (status, status_w) = facts.status.place(paint, view.loc.y, STRIP_H);
        let layout = Self::layout(cx, facts, status_w);

        let mut elements = Vec::new();
        let mut solids: Vec<(Rectangle<i32, Logical>, [f32; 4])> = Vec::new();
        for icon in &layout.icons {
            let app_id = ipc_window(&icon.window).app_id;
            let px = (ICON as f64 * scale).round() as u32;
            match app_id.as_deref().and_then(|id| icons.get(id, px).ready()) {
                Some(i) => elements.extend(i.shell(renderer, icon.rect, scale, 1.0)),
                None => solids.push((icon.rect, crate::icons::app_color(app_id.as_deref()))),
            }
            if icon.focused {
                let bar = Rectangle::new((icon.rect.loc.x, view.loc.y + STRIP_H - 4).into(), (ICON, 2).into());
                solids.push((bar, FOCUS_BAR));
            }
        }
        if let Some((rect, n)) = layout.grid {
            let label = paint.block(&n.to_string(), FONT_SMALL + 1.0, WHITE, scale, crate::text::Block { width: 0, lines: 1, bold: true });
            elements.extend(label.shell(renderer, label.centered_in(rect), scale, 1.0));
            let shape = paint.rounded(rect.size, 5, GRID_BG, scale);
            elements.extend(shape.shell(renderer, rect.loc, scale, 1.0));
        }
        for (i, (rect, current)) in layout.workspaces.iter().enumerate().filter(|_| layout.cells.is_none()) {
            let color = if *current { BOX_TEXT_CURRENT } else { WHITE };
            elements.extend(crate::draw::centered(paint, renderer, &(i + 1).to_string(), FONT_SMALL, color, *rect, scale, 1.0));
        }
        for (i, (rect, current)) in layout.workspaces.iter().enumerate() {
            let used = layout.cells.as_ref().is_some_and(|cells| cells[i]);
            let color = if *current { BOX_CURRENT } else if used { CELL_USED } else { BOX_IDLE };
            let radius = if layout.cells.is_some() { 2 } else { 5 };
            let shape = paint.rounded(rect.size, radius, color, scale);
            elements.extend(shape.shell(renderer, rect.loc, scale, 1.0));
        }
        if let Some((rect, n)) = layout.count.filter(|_| out < 1.0) {
            let alpha = (1.0 - out) as f32;
            elements.extend(crate::draw::pill(paint, renderer, &n.to_string(), FONT_SMALL, WHITE, ACCENT, rect, scale, alpha));
        }
        if let Some(rect) = layout.tray.filter(|_| out < 1.0) {
            elements.extend(paint.rounded(rect.size, TRAY_DOT / 2, crate::theme::AMBER, scale).shell(renderer, rect.loc, scale, (1.0 - out) as f32));
        }
        let shown: Vec<_> = layout.icons.iter().filter(|i| i.shown).map(|i| i.rect).collect();
        if let (Some(a), Some(b)) = (shown.first(), shown.last()) {
            let pad = ICON_GAP / 2;
            solids.push((Rectangle::new((a.loc.x - pad, a.loc.y - pad).into(), (b.loc.x + ICON - a.loc.x + 2 * pad, ICON + 2 * pad).into()), SHOWN_BG));
        }
        for (more, x) in [(layout.more.0, layout.icons.first().map(|i| i.rect.loc.x - ICON_GAP)), (layout.more.1, layout.icons.last().map(|i| i.rect.loc.x + ICON + ICON_GAP - 3))] {
            if let (true, Some(x)) = (more, x) {
                solids.push((Rectangle::new((x, view.loc.y + STRIP_H / 2 - 1).into(), (3, 3).into()), DOT));
            }
        }
        let circle = Rectangle::new(layout.home.loc + Point::from(((ICON - HOME_D) / 2, (ICON - HOME_D) / 2)), (HOME_D, HOME_D).into());
        if !home_up {
            let hole = Rectangle::new(circle.loc + Point::from((HOME_RING, HOME_RING)), (HOME_D - 2 * HOME_RING, HOME_D - 2 * HOME_RING).into());
            let shape = paint.rounded(hole.size, hole.size.w / 2, HOME_HOLE, scale);
            elements.extend(shape.shell(renderer, hole.loc, scale, 1.0));
        }
        let shape = paint.rounded(circle.size, HOME_D / 2, HOME_RING_COLOR, scale);
        elements.extend(shape.shell(renderer, circle.loc, scale, 1.0));
        for (piece, rect) in status {
            let label = match piece {
                Piece::Glyph(glyph) => paint.glyph(glyph, scale),
                Piece::Text(text, font, color) => paint.label(text, font, color, scale),
            };
            elements.extend(label.shell(renderer, rect.loc + Point::from((layout.status.loc.x, 0)), scale, 1.0));
        }
        solids.push((Rectangle::new(view.loc, (view.size.w, STRIP_H).into()), STRIP_BG));
        self.solids.resize_with(solids.len(), || SolidColorBuffer::new((1, 1), [0.0; 4]));
        for ((rect, color), buffer) in solids.into_iter().zip(self.solids.iter_mut()) {
            buffer.update(rect.size, color);
            elements.push(ShellElement::Solid(SolidColorRenderElement::from_buffer(
                buffer,
                rect.loc.to_physical_precise_round(scale),
                scale,
                1.0,
                Kind::Unspecified,
            )));
        }
        elements
    }
}

/// What a click on the strip does.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum StripClick {
    Left(Option<StripTarget>),
    Notifications,
    /// The tray's dot.
    Tray,
    Edge(TopZone),
}

impl Subline {
    // TODO: the hidden setting, where nothing is reserved and a top-edge pull peeks the strip.
    pub fn strip_reserve(&self) -> i32 {
        if self.settings.flag("shell.strip") { STRIP_H } else { 0 }
    }

    pub fn strip_facts(&self) -> StripFacts {
        StripFacts { status: Status::new(&self.providers, crate::time::clock(), self.screencast.since().is_some()), notes: self.notes.list.len(), grids: self.grid_count(), attention: self.providers.tray.attention() }
    }

    /// The strip of the display at hand, as measured for a hit.
    fn strip_layout_now(&mut self) -> Option<StripLayout> {
        let here = self.here_at_hand()?;
        let facts = self.strip_facts();
        Some(self.parts(&here, |p| Strip::layout_measured(&p.cx, &facts, p.paint)))
    }

    /// `along` is 0..1 across the screen.
    pub fn top_zone_at(&mut self, along: f64) -> TopZone {
        let Some(here) = self.here_at_hand() else { return TopZone::Right };
        let facts = self.strip_facts();
        self.parts(&here, |p| {
            let layout = Strip::layout_measured(&p.cx, &facts, p.paint);
            Strip::zone_at(&p.cx, &layout, along)
        })
    }

    /// A click on the strip, on this display.
    pub fn strip_click(&mut self, pos: Point<f64, Logical>) -> bool {
        let Some(here) = self.here_at_hand() else { return false };
        if self.strip_covered(here.display) {
            return false;
        }
        let (facts, reserve) = (self.strip_facts(), self.strip_reserve());
        let Some(click) = self.parts(&here, |p| Strip::click(&p.cx, &facts, p.paint, reserve, pos)) else { return false };
        match click {
            StripClick::Left(target) => {
                if let Some(target) = target {
                    self.strip_open(target);
                }
            }
            StripClick::Notifications => {
                let open = !self.desk().shell.panel.is_open(PanelKind::Notifications);
                self.displays.desk_mut().shell.panel.settle(PanelKind::Notifications, open, Instant::now(), self.recognizer.config.spring_omega);
                self.request_redraw();
            }
            StripClick::Tray => {
                self.panel_open_tab(crate::panel::PageId::Tray);
                self.request_redraw();
            }
            StripClick::Edge(zone) => {
                self.top_zone = Some(zone);
                self.edge_outcome(subline_gesture::EdgeOutcome::Tap);
            }
        }
        true
    }

    /// The circle goes home, the cells to the overview and the grid's number a step further out
    /// to the whole grid; clicking the one whose view is up leaves it.
    fn strip_open(&mut self, target: StripTarget) {
        let overview = self.desk().shell.view == View::Overview;
        let whole = overview && self.desk().shell.whole;
        match target {
            StripTarget::Home => self.shell_action(Action::Home),
            StripTarget::Grid if whole => self.set_view(View::Ribbon),
            StripTarget::Grid if self.whole_stage() => self.set_whole(),
            StripTarget::Grid | StripTarget::Cells if overview && (!whole || self.overview_fits()) => self.set_view(View::Ribbon),
            StripTarget::Grid | StripTarget::Cells => self.set_view(View::Overview),
        }
        tracing::debug!(?target, shell = ?self.desk().shell, "strip click");
    }

    /// Within half a gap.
    pub fn strip_window_at(&mut self, x: f64) -> Option<Window> {
        Strip::window_at(&self.strip_layout_now()?, x)
    }

    pub fn strip_count_at(&mut self, x: f64) -> bool {
        self.strip_layout_now().is_some_and(|l| Strip::count_at(&l, x))
    }

    pub fn strip_tray_at(&mut self, x: f64) -> bool {
        self.strip_layout_now().is_some_and(|l| Strip::tray_at(&l, x))
    }

    /// The strip of display `here`, as drawn.
    pub fn strip_elements<R>(&mut self, here: &Here, renderer: &mut R, scale: f64) -> Vec<ShellElement<R>>
    where
        R: Renderer + ImportAll + ImportMem,
        R::TextureId: Clone + Send + 'static,
    {
        if self.strip_reserve() == 0 || self.strip_covered(here.display) {
            return Vec::new();
        }
        let facts = self.strip_facts();
        let panel = &self.displays.list[here.display].desk.shell.panel;
        let out = if panel.shown(PanelKind::Notifications) { panel.reveal(here.frame).min(1.0) } else { 0.0 };
        let desk = &self.displays.list[here.display].desk;
        let layout = self.grids.get(here.grid);
        let home_up = desk.shell.view == View::Home && !desk.empty.shown(crate::empty::applies(desk.shell.view, layout, self.empty_content()));
        self.parts(here, |p| p.desk.strip.render(&p.cx, &mut crate::surfaces::draw!(p, renderer, scale), &facts, out, home_up))
    }
}
