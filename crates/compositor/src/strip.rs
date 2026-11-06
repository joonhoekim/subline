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

use crate::{theme::FONT_SMALL, look::pal};
use crate::{
    ipc::ipc_window,
    render::ShellElement,
    layout::{Layout, Mode},
    panel::PanelKind,
    shell::TopZone,
    state::Subline,
    status::{Piece, Status},
    surfaces::{Cx, Draw, Here},
};
use crate::look::{Role, role, role_f32};

pub const STRIP_H: i32 = 32;
const PAD: i32 = 16;
// Premultiplied alpha.
const ICON: i32 = 20;
const ICON_GAP: i32 = 8;
const HOME_D: i32 = 16;
const HOME_RING: i32 = 2;
/// Past the last of the left's targets, what still counts as a click on it.
const CLICK_PAD: f64 = 5.0;
/// A workspace's box in the strip, and between boxes.
const BOX: i32 = 20;
const BOX_GAP: i32 = 4;
const BOXES: usize = 9;
/// A grid cell's square in the strip at most, and between squares.
const CELL_MAX: i32 = 7;
const CELL_GAP: i32 = 2;
/// The tray's dot, while an item asks for attention; a finger takes it this much wider.
const TRAY_DOT: i32 = 8;
const TRAY_HIT: i32 = 10;
/// Between a grid's number and its cells, and between one grid and the next.
const BADGE_GAP: i32 = 6;
const GRID_GAP: i32 = 10;
/// "+k" for the display's grids left out.
const MORE_W: i32 = 24;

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
    /// The display's other grids beside it, by number, with `strip.grid_map` all.
    pub others: Vec<OtherGrid>,
    /// The display's grids no room was left for.
    pub grids_more: Option<(Rectangle<i32, Logical>, usize)>,
    pub status: Rectangle<i32, Logical>,
    /// The monitor's readings, first on the right.
    pub monitor: Option<Rectangle<i32, Logical>>,
    /// The clipboard's button, after them.
    pub clipboard: Option<Rectangle<i32, Logical>>,
    /// Zone boundaries: left of the first is home, right of the second control center.
    pub bounds: (f64, f64),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StripTarget {
    Home,
    Grid,
    Cells,
    /// Another grid of the display's, counted from 0.
    Other(usize),
}

/// Another grid of the display's in the strip: its number, and its cells unless short of room.
pub struct OtherGrid {
    pub grid: usize,
    pub badge: Rectangle<i32, Logical>,
    /// Each cell's square and whether it has windows.
    pub cells: Vec<(Rectangle<i32, Logical>, bool)>,
}

/// A grid as the strip may show it.
#[derive(Debug, Clone)]
pub struct GridFacts {
    pub grid: usize,
    /// The display it is on.
    pub display: Option<usize>,
    /// Rows and columns, in grid mode.
    pub size: Option<(usize, usize)>,
    /// Whether each cell has windows.
    pub used: Vec<bool>,
}

/// A grid's squares' side in the strip.
fn cell_side(rows: i32, columns: i32) -> i32 {
    let room = STRIP_H - 8;
    ((room - (rows - 1) * CELL_GAP) / rows).min((room - (columns - 1) * CELL_GAP) / columns).clamp(2, CELL_MAX)
}

fn map_width((rows, columns): (usize, usize)) -> i32 {
    let columns = columns as i32;
    columns * cell_side(rows as i32, columns) + (columns - 1) * CELL_GAP
}

/// The squares of a grid's cells from `x`, centred in the strip from `top`.
pub(crate) fn cells_at(x: i32, top: i32, (rows, columns): (usize, usize)) -> Vec<Rectangle<i32, Logical>> {
    let (rows, columns) = (rows as i32, columns as i32);
    let side = cell_side(rows, columns);
    let y = top + (STRIP_H - rows * side - (rows - 1) * CELL_GAP) / 2;
    (0..rows * columns).map(|i| Rectangle::new((x + (i % columns) * (side + CELL_GAP), y + (i / columns) * (side + CELL_GAP)).into(), (side, side).into())).collect()
}

/// Which of the display's other grids show and whether with their cells: all with cells when
/// they fit in `room` beside the current one's `current` width, else numbers only, as many as fit
/// by number with room left for "+k".
fn fit_others(others: &[&GridFacts], current: i32, room: i32) -> (usize, bool) {
    let full: i32 = current + others.iter().map(|o| GRID_GAP + BOX + BADGE_GAP + o.size.map_or(0, map_width)).sum::<i32>();
    if full <= room {
        return (others.len(), true);
    }
    let mut used = current;
    let mut kept = 0;
    for i in 0..others.len() {
        let more = if i + 1 < others.len() { GRID_GAP + MORE_W } else { 0 };
        if used + GRID_GAP + BOX + more > room {
            break;
        }
        used += GRID_GAP + BOX;
        kept += 1;
    }
    (kept, false)
}

pub struct StripIcon {
    pub rect: Rectangle<i32, Logical>,
    pub window: Window,
    pub shown: bool,
    pub focused: bool,
    /// It asks for attention.
    pub waiting: bool,
}

#[derive(Default)]
pub struct Strip {
    solids: Vec<SolidColorBuffer>,
    /// Where the monitor's readings were last drawn, from the display's left: x and width.
    pub monitor: Option<(i32, i32)>,
    /// Where the clipboard's button was last drawn, the same way.
    pub clipboard: Option<(i32, i32)>,
}

/// The strip's left: home's circle, then the display's grids or the workspaces' boxes.
struct Left {
    home: Rectangle<i32, Logical>,
    workspaces: Vec<(Rectangle<i32, Logical>, bool)>,
    cells: Option<Vec<bool>>,
    grid: Option<(Rectangle<i32, Logical>, usize)>,
    others: Vec<OtherGrid>,
    grids_more: Option<(Rectangle<i32, Logical>, usize)>,
    /// Where the last of it ends.
    end: i32,
}

fn left(here: &Here, layout: &Layout<Window>, settings: &subline_config::Settings, facts: &StripFacts) -> Left {
    let view = here.viewport;
    let y = view.loc.y + (STRIP_H - ICON) / 2;
    let home = Rectangle::new((view.loc.x + PAD, y).into(), (ICON, ICON).into());
    // The empty workspace kept at the bottom is not shown, unless it is the current one.
    let active = layout.active_workspace();
    let count = match layout.mode() {
        Mode::Fixed(count) => count,
        Mode::Grid { .. } => 0,
        Mode::Dynamic => (layout.workspaces().len().saturating_sub(1)).max(active + 1).max(1),
    }
    .min(BOXES);
    let after_home = home.loc.x + home.size.w + 10;
    let boxes_y = view.loc.y + (STRIP_H - BOX) / 2;
    let others: Vec<&GridFacts> = match layout.grid() {
        Some(_) if settings.choice("strip.grid_map") == "all" => facts.maps.iter().filter(|m| m.grid != here.grid && m.display == Some(here.display) && m.size.is_some()).collect(),
        _ => Vec::new(),
    };
    let badge_w = if facts.grids > 1 { BOX + BADGE_GAP } else { 0 };
    let current_w = badge_w + layout.grid().map_or(0, map_width);
    let (kept, with_cells) = fit_others(&others, current_w, view.loc.x + view.size.w / 3 - after_home);
    let mut x = after_home;
    let mut here_x = after_home;
    let mut placed: Vec<(usize, Option<&GridFacts>)> = others.iter().take(kept).map(|o| (o.grid, Some(*o))).chain([(here.grid, None)]).collect();
    placed.sort_by_key(|(grid, _)| *grid);
    let mut others_shown = Vec::new();
    for (grid, other) in placed {
        match other {
            None => {
                here_x = x;
                x += current_w + GRID_GAP;
            }
            Some(o) => {
                let badge = Rectangle::new((x, boxes_y).into(), (BOX, BOX).into());
                let cells = match (with_cells, o.size) {
                    (true, Some(size)) => cells_at(x + BOX + BADGE_GAP, view.loc.y, size).into_iter().zip(0..).map(|(r, i)| (r, o.used.get(i).copied().unwrap_or(false))).collect(),
                    _ => Vec::new(),
                };
                x = cells.last().map_or(x + BOX, |(r, _)| r.loc.x + r.size.w) + GRID_GAP;
                others_shown.push(OtherGrid { grid, badge, cells });
            }
        }
    }
    let grids_more = (kept < others.len()).then(|| (Rectangle::new((x, boxes_y).into(), (MORE_W, BOX).into()), others.len() - kept));
    let badge = (facts.grids > 1).then(|| (Rectangle::new((here_x, boxes_y).into(), (BOX, BOX).into()), here.grid + 1));
    let boxes_x = here_x + badge_w;
    let mut workspaces: Vec<_> = (0..count as i32)
        .map(|i| (Rectangle::new((boxes_x + i * (BOX + BOX_GAP), boxes_y).into(), (BOX, BOX).into()), i as usize == active))
        .collect();
    let cells = layout.grid().map(|size| {
        workspaces = cells_at(boxes_x, view.loc.y, size).into_iter().zip(0..).map(|(r, i)| (r, i == active)).collect();
        layout.workspaces().iter().map(|ws| !ws.columns().is_empty()).collect()
    });
    let end = |r: Rectangle<i32, Logical>| r.loc.x + r.size.w;
    let left_end = [
        workspaces.last().map_or(boxes_x, |(r, _)| end(*r)),
        others_shown.last().map_or(0, |o| end(o.cells.last().map_or(o.badge, |(r, _)| *r))),
        grids_more.map_or(0, |(r, _)| end(r)),
    ]
    .into_iter()
    .max()
    .unwrap_or(boxes_x);
    Left { home, workspaces, cells, grid: badge, others: others_shown, grids_more, end: left_end }
}

/// The grids a layout shows, as the IPC state tells them, from the display's left edge `left`.
fn shown(layout: &Left, left: i32) -> (Vec<subline_ipc::StripGrid>, usize) {
    let mut grids: Vec<subline_ipc::StripGrid> = layout
        .others
        .iter()
        .map(|o| {
            let last = o.cells.last().map_or(o.badge, |(r, _)| *r);
            subline_ipc::StripGrid { number: o.grid + 1, x: o.badge.loc.x - left, width: last.loc.x + last.size.w - o.badge.loc.x, cells: !o.cells.is_empty(), current: false }
        })
        .collect();
    let first = layout.grid.map(|(r, _)| r).or(layout.workspaces.first().map(|(r, _)| *r));
    let last = layout.workspaces.last().map(|(r, _)| *r).or(first);
    if let (Some(first), Some(last), Some(cells)) = (first, last, &layout.cells) {
        let number = layout.grid.map_or(0, |(_, n)| n);
        grids.push(subline_ipc::StripGrid { number, x: first.loc.x - left, width: last.loc.x + last.size.w - first.loc.x, cells: !cells.is_empty(), current: true });
    }
    grids.sort_by_key(|g| g.x);
    (grids, layout.grids_more.map_or(0, |(_, k)| k))
}

/// What the strip shows besides the display's own layout.
#[derive(Debug, Clone)]
pub struct StripFacts {
    pub status: Status,
    /// Notifications kept.
    pub notes: usize,
    /// Grids there are.
    pub grids: usize,
    /// Every grid there is.
    pub maps: Vec<GridFacts>,
    /// A tray item asks for attention.
    pub attention: bool,
    /// Windows that ask for attention.
    pub waiting: Vec<Window>,
}

impl Strip {
    /// `status_w`: how wide the right side is, its readings first, and where in it the clipboard's
    /// button is.
    pub fn layout(cx: &Cx, facts: &StripFacts, (status_w, monitor_w, clip): (i32, i32, Option<(i32, i32)>)) -> StripLayout {
        let view = cx.viewport;
        let layout = cx.layout;
        let y = view.loc.y + (STRIP_H - ICON) / 2;
        let boxes_y = view.loc.y + (STRIP_H - BOX) / 2;
        let status = Rectangle::new((view.loc.x + view.size.w - PAD - status_w, view.loc.y).into(), (status_w, STRIP_H).into());
        let monitor = (monitor_w > 0).then(|| Rectangle::new(status.loc, (monitor_w, STRIP_H).into()));
        let clipboard = clip.map(|(x, w)| Rectangle::new((status.loc.x + x, status.loc.y).into(), (w, STRIP_H).into()));
        let Left { home, workspaces, cells, grid: badge, others, grids_more, end: left_end } = left(cx, layout, cx.settings, facts);

        let notes = facts.notes;
        let count_w = if notes > 0 { BOX.max(8 + 7 * notes.to_string().len() as i32) } else { 0 };
        let count_gap = if count_w > 0 { 2 * ICON_GAP } else { 0 };
        let ws = &layout.workspaces()[layout.active_workspace()];
        let columns = if cx.settings.flag("strip.ribbon_icons") { ws.columns() } else { &[] };
        let away = facts.waiting.iter().any(|w| !columns.iter().any(|c| c.window == *w));
        let dot = facts.attention || away;
        let dot_w = if dot { TRAY_DOT + 2 * ICON_GAP } else { 0 };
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
        let tray = dot.then(|| Rectangle::new((after + if n > 0 || count_w > 0 { 2 * ICON_GAP } else { 0 }, view.loc.y + (STRIP_H - TRAY_DOT) / 2).into(), (TRAY_DOT, TRAY_DOT).into()));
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
                    waiting: facts.waiting.contains(&c.window),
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
        StripLayout { home, workspaces, cells, icons, more, count, tray, grid: badge, others, grids_more, status, monitor, clipboard, bounds }
    }

    /// As measured for a hit rather than drawn.
    pub fn layout_measured(cx: &Cx, facts: &StripFacts, paint: &mut crate::text::Paint) -> StripLayout {
        Self::layout(cx, facts, facts.status.width(paint, crate::status::room(cx.viewport.size.w)))
    }

    /// `along` is 0..1 across the screen.
    pub fn zone_at(cx: &Cx, layout: &StripLayout, along: f64) -> TopZone {
        let view = cx.viewport;
        let x = view.loc.x as f64 + along * view.size.w as f64;
        if x < layout.bounds.0 {
            TopZone::Left { x }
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
        for other in &layout.others {
            let last = other.cells.last().map_or(other.badge, |(r, _)| *r);
            targets.push((StripTarget::Other(other.grid), (other.badge.loc.x as f64, (last.loc.x + last.size.w) as f64)));
        }
        if let Some((rect, _)) = layout.grids_more {
            targets.push((StripTarget::Grid, span(rect)));
        }
        targets.sort_by(|a, b| a.1.0.total_cmp(&b.1.0));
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
        if let TopZone::Left { .. } = zone {
            return Some(StripClick::Left(Self::target_at(cx, &layout, pos.x)));
        }
        // A mouse cannot pull the notifications down: a click beside the windows opens them.
        if zone == TopZone::Right && layout.monitor.is_some_and(|r| (r.loc.x as f64..=(r.loc.x + r.size.w) as f64).contains(&pos.x)) {
            return Some(StripClick::Monitor);
        }
        if zone == TopZone::Right && layout.clipboard.is_some_and(|r| (r.loc.x as f64 - CLICK_PAD..=(r.loc.x + r.size.w) as f64 + CLICK_PAD).contains(&pos.x)) {
            return Some(StripClick::Clipboard);
        }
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
        let (status, status_w, monitor_w) = facts.status.place(paint, view.loc.y, STRIP_H, crate::status::room(view.size.w));
        let layout = Self::layout(cx, facts, (status_w, monitor_w, crate::status::clipboard_at(&status)));
        self.monitor = layout.monitor.map(|r| (r.loc.x - view.loc.x, r.size.w));
        self.clipboard = layout.clipboard.map(|r| (r.loc.x - view.loc.x, r.size.w));

        let mut elements = Vec::new();
        let mut solids: Vec<(Rectangle<i32, Logical>, [f32; 4])> = Vec::new();
        for icon in &layout.icons {
            let app_id = ipc_window(&icon.window).app_id;
            let px = (ICON as f64 * scale).round() as u32;
            match app_id.as_deref().and_then(|id| icons.get(id, px).ready()) {
                Some(i) => elements.extend(i.shell(renderer, icon.rect, scale, 1.0)),
                None => solids.push((icon.rect, crate::icons::app_color(app_id.as_deref()))),
            }
            if icon.waiting {
                let mark = Rectangle::<i32, Logical>::new((icon.rect.loc.x + ICON - TRAY_DOT / 2 - 1, icon.rect.loc.y - TRAY_DOT / 2 + 1).into(), (TRAY_DOT, TRAY_DOT).into());
                elements.extend(paint.rounded(mark.size, TRAY_DOT / 2, crate::look::pal().amber, scale).shell(renderer, mark.loc, scale, 1.0));
            }
            if icon.focused {
                let bar = Rectangle::new((icon.rect.loc.x, view.loc.y + STRIP_H - 4).into(), (ICON, 2).into());
                solids.push((bar, role_f32(Role::StripFocusBar)));
            }
        }
        let lit = !layout.others.is_empty() || layout.grids_more.is_some();
        let badges = layout.grid.map(|(rect, n)| (rect, n.to_string(), lit)).into_iter();
        let badges = badges.chain(layout.others.iter().map(|o| (o.badge, (o.grid + 1).to_string(), false)));
        let badges = badges.chain(layout.grids_more.map(|(rect, k)| (rect, format!("+{k}"), false)));
        for (rect, text, lit) in badges {
            let (fg, bg) = if lit { (role(Role::StripBoxTextCurrent), role(Role::StripBoxCurrent)) } else { (pal().white, role(Role::StripGridBg)) };
            let label = paint.block(&text, FONT_SMALL + 1.0, fg, scale, crate::text::Block { width: 0, lines: 1, bold: true });
            elements.extend(label.shell(renderer, label.centered_in(rect), scale, 1.0));
            let shape = paint.rounded(rect.size, 5, bg, scale);
            elements.extend(shape.shell(renderer, rect.loc, scale, 1.0));
        }
        for (rect, used) in layout.others.iter().flat_map(|o| &o.cells) {
            let shape = paint.rounded(rect.size, 2, if *used { role(Role::StripCellUsed) } else { role(Role::StripBoxIdle) }, scale);
            elements.extend(shape.shell(renderer, rect.loc, scale, 1.0));
        }
        for (i, (rect, current)) in layout.workspaces.iter().enumerate().filter(|_| layout.cells.is_none()) {
            let color = if *current { role(Role::StripBoxTextCurrent) } else { pal().white };
            elements.extend(crate::draw::centered(paint, renderer, &(i + 1).to_string(), FONT_SMALL, color, *rect, scale, 1.0));
        }
        for (i, (rect, current)) in layout.workspaces.iter().enumerate() {
            let used = layout.cells.as_ref().is_some_and(|cells| cells[i]);
            let color = if *current { role(Role::StripBoxCurrent) } else if used { role(Role::StripCellUsed) } else { role(Role::StripBoxIdle) };
            let radius = if layout.cells.is_some() { 2 } else { 5 };
            let shape = paint.rounded(rect.size, radius, color, scale);
            elements.extend(shape.shell(renderer, rect.loc, scale, 1.0));
        }
        if let Some((rect, n)) = layout.count.filter(|_| out < 1.0) {
            let alpha = (1.0 - out) as f32;
            elements.extend(crate::draw::pill(paint, renderer, &n.to_string(), FONT_SMALL, pal().white, pal().accent, rect, scale, alpha));
        }
        if let Some(rect) = layout.tray.filter(|_| out < 1.0) {
            elements.extend(paint.rounded(rect.size, TRAY_DOT / 2, crate::look::pal().amber, scale).shell(renderer, rect.loc, scale, (1.0 - out) as f32));
        }
        let shown: Vec<_> = layout.icons.iter().filter(|i| i.shown).map(|i| i.rect).collect();
        if let (Some(a), Some(b)) = (shown.first(), shown.last()) {
            let pad = ICON_GAP / 2;
            solids.push((Rectangle::new((a.loc.x - pad, a.loc.y - pad).into(), (b.loc.x + ICON - a.loc.x + 2 * pad, ICON + 2 * pad).into()), role_f32(Role::StripShown)));
        }
        for (more, x) in [(layout.more.0, layout.icons.first().map(|i| i.rect.loc.x - ICON_GAP)), (layout.more.1, layout.icons.last().map(|i| i.rect.loc.x + ICON + ICON_GAP - 3))] {
            if let (true, Some(x)) = (more, x) {
                solids.push((Rectangle::new((x, view.loc.y + STRIP_H / 2 - 1).into(), (3, 3).into()), role_f32(Role::StripDot)));
            }
        }
        let circle = Rectangle::new(layout.home.loc + Point::from(((ICON - HOME_D) / 2, (ICON - HOME_D) / 2)), (HOME_D, HOME_D).into());
        if !home_up {
            let hole = Rectangle::new(circle.loc + Point::from((HOME_RING, HOME_RING)), (HOME_D - 2 * HOME_RING, HOME_D - 2 * HOME_RING).into());
            let shape = paint.rounded(hole.size, hole.size.w / 2, role(Role::StripHomeHole), scale);
            elements.extend(shape.shell(renderer, hole.loc, scale, 1.0));
        }
        let shape = paint.rounded(circle.size, HOME_D / 2, role(Role::StripHomeRing), scale);
        elements.extend(shape.shell(renderer, circle.loc, scale, 1.0));
        for (piece, rect) in status {
            let at = rect.loc + Point::from((layout.status.loc.x, 0));
            let label = match piece {
                Piece::Glyph(glyph) => paint.glyph(glyph, scale),
                Piece::Text(text, font, color) => paint.label(text, font, color, scale),
                Piece::Reading(reading) => paint.label(&reading.text, FONT_SMALL, pal().dim_cool, scale),
                Piece::Numeral(text, pitch, color) => {
                    elements.extend(crate::parts::numeral(paint, renderer, text, pitch, color, at, scale, 1.0));
                    continue;
                }
            };
            elements.extend(label.shell(renderer, at, scale, 1.0));
        }
        solids.push((Rectangle::new(view.loc, (view.size.w, STRIP_H).into()), role_f32(Role::StripBg)));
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
    /// The monitor's readings: a mouse opens the system tab, as a finger cannot.
    Monitor,
    /// The clipboard's button, for a mouse; a finger there opens the control center.
    Clipboard,
    Edge(TopZone),
}

impl Subline {
    pub fn strip_reserve(&self) -> i32 {
        if self.settings.flag("shell.strip") { STRIP_H } else { 0 }
    }

    pub fn strip_facts(&self) -> StripFacts {
        let maps = self
            .grids
            .numbers()
            .map(|grid| {
                let layout = self.grids.get(grid);
                GridFacts { grid, display: self.owner_of_grid(grid), size: layout.grid(), used: layout.workspaces().iter().map(|ws| !ws.columns().is_empty()).collect() }
            })
            .collect();
        StripFacts {
            status: Status::new(&self.providers, crate::time::clock(), (self.screencast.since().is_some(), !self.remote_pointers.is_empty()), self.strip_readings(), self.strip_clipboard()),
            notes: self.notes.list.len(),
            grids: self.grid_count(),
            maps,
            attention: self.providers.tray.attention(),
            waiting: self.attention.clone(),
        }
    }

    /// The clipboard's button, while the history keeps something.
    pub fn strip_clipboard(&self) -> bool {
        self.settings.flag("strip.clipboard") && self.settings.number("clipboard.history") >= 1.0
    }

    /// The monitor's readings while `strip.monitor` is on and a sample has come.
    pub fn strip_readings(&self) -> Vec<crate::status::Reading> {
        let s = &self.settings;
        match &self.providers.monitor {
            Some(sample) if s.flag("strip.monitor") => crate::status::readings(sample, s.text("strip.monitor_items"), s.choice("monitor.sensors") != "none"),
            _ => Vec::new(),
        }
    }

    /// The strip of the display at hand, as measured for a hit.
    fn strip_layout_now(&mut self) -> Option<StripLayout> {
        let here = self.here_at_hand()?;
        let facts = self.strip_facts();
        Some(self.parts(&here, |p| Strip::layout_measured(&p.cx, &facts, p.paint)))
    }

    pub fn strip_shown_at_hand(&self) -> bool {
        self.strip_reserve() > 0 && self.here_at_hand().is_some_and(|here| !self.strip_covered(here.display))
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
                self.panel_open_dot();
                self.request_redraw();
            }
            StripClick::Monitor if self.panel_tabs(PanelKind::Notifications).contains(&crate::panel::PageId::Monitor) => {
                self.panel_open_tab(crate::panel::PageId::Monitor);
                self.request_redraw();
            }
            StripClick::Monitor => {
                self.top_zone = Some(TopZone::Right);
                self.edge_outcome(subline_gesture::EdgeOutcome::Tap, 0.0, 0.0);
            }
            StripClick::Clipboard => {
                self.clipboard_toggle();
                self.request_redraw();
            }
            StripClick::Edge(zone) => {
                self.top_zone = Some(zone);
                self.edge_outcome(subline_gesture::EdgeOutcome::Tap, 0.0, 0.0);
            }
        }
        true
    }

    /// The circle goes home, the cells to the overview and the grid's number a step further out
    /// to the whole grid; clicking the one whose view is up leaves it. Another grid's number or
    /// cells show that grid here.
    pub fn strip_open(&mut self, target: StripTarget) {
        let overview = self.desk().shell.view == View::Overview;
        let whole = overview && self.desk().shell.whole;
        match target {
            StripTarget::Home => self.shell_action(Action::Home),
            StripTarget::Other(grid) => self.show_grid(grid),
            StripTarget::Grid if whole => self.set_view(View::Ribbon),
            StripTarget::Grid if self.whole_stage() => self.set_whole(),
            StripTarget::Grid | StripTarget::Cells if overview && (!whole || self.overview_fits()) => self.set_view(View::Ribbon),
            StripTarget::Grid | StripTarget::Cells => self.set_view(View::Overview),
        }
        tracing::debug!(?target, shell = ?self.desk().shell, "strip click");
    }

    /// The grids on the left of display `i`'s strip, and how many it had no room for.
    pub fn strip_grids(&self, i: usize) -> (Vec<subline_ipc::StripGrid>, usize) {
        let Some(here) = self.here(i).filter(|_| self.strip_reserve() > 0) else { return Default::default() };
        shown(&left(&here, self.grids.get(here.grid), &self.settings, &self.strip_facts()), here.viewport.loc.x)
    }

    pub fn strip_target_at(&mut self, x: f64) -> Option<StripTarget> {
        let here = self.here_at_hand()?;
        let facts = self.strip_facts();
        self.parts(&here, |p| {
            let layout = Strip::layout_measured(&p.cx, &facts, p.paint);
            Strip::target_at(&p.cx, &layout, x)
        })
    }

    /// Within half a gap.
    pub fn strip_window_at(&mut self, x: f64) -> Option<Window> {
        Strip::window_at(&self.strip_layout_now()?, x)
    }

    pub fn strip_count_at(&mut self, x: f64) -> bool {
        self.strip_layout_now().is_some_and(|l| Strip::count_at(&l, x))
    }

    /// The dot after the count: the windows asking for attention first, then the tray.
    pub fn panel_open_dot(&mut self) {
        if self.attention.is_empty() {
            self.panel_open_tab(crate::panel::PageId::Tray);
        } else {
            self.panel_open_notifications();
        }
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
