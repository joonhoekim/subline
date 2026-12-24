use std::time::Instant;

use smithay::{
    desktop::Window,
    utils::{Logical, Point, Rectangle},
};
use subline_ipc::{Action, View};

use crate::look::{Role, role, role_f32};
use crate::theme::{SPACE_L, SPACE_S, SPACE_XS};
use crate::{
    look::pal,
    theme::{FONT_LABEL, FONT_SMALL},
};
use crate::{
    panel::PanelKind,
    render::ShellElement,
    shell::TopZone,
    state::Subline,
    status::{Piece, Status},
    surfaces::{Cx, Draw, Here},
    tile::{Tile, TileLayout},
};

pub const TOP_BAR_H: i32 = 32;
const ICON: i32 = 20;
const HOME_D: i32 = 16;
const HOME_RING: i32 = 2;
/// Past the last of the left's targets, what still counts as a click on it.
const CLICK_PAD: f64 = 5.0;
/// The wheel over the sound's glyph steps the volume no more often than this: a touchpad sends
/// many small scrolls.
const WHEEL_STEP: std::time::Duration = std::time::Duration::from_millis(60);
/// A grid's number's box in the top bar.
const BOX: i32 = 20;
/// A grid cell's square in the top bar at most, and between squares.
const CELL_MAX: i32 = 7;
const CELL_GAP: i32 = 2;
/// The tray's dot, while an item asks for attention; a finger takes it this much wider.
const TRAY_DOT: i32 = 8;
const TRAY_HIT: i32 = 10;
/// "+k" for the display's grids left out.
const MORE_W: i32 = 24;
/// The chip's small picture.
const CHIP_ICON: i32 = 14;
/// The most the chip's "+N" tells.
const CHIP_MORE: usize = 9;

pub struct TopBarLayout {
    /// Home's circle, filled while home is shown.
    pub home: Rectangle<i32, Logical>,
    /// The grid's cells drawn small in their places, and whether each is the current one.
    pub boxes: Vec<(Rectangle<i32, Logical>, bool)>,
    /// Whether each cell has windows.
    pub cells: Vec<bool>,
    pub icons: Vec<TopBarIcon>,
    /// Columns cut off at either end.
    pub more: (bool, bool),
    /// What is under way, before the count; it keeps its place as the count does.
    pub chip: Option<Rectangle<i32, Logical>>,
    /// Keeps its place while the panel comes out over it, so nothing moves under the finger.
    pub count: Option<(Rectangle<i32, Logical>, usize)>,
    /// After the count, while a tray item asks for attention.
    pub tray: Option<Rectangle<i32, Logical>>,
    /// Which grid the display shows, beside its cells, while there is more than one.
    pub grid: Option<(Rectangle<i32, Logical>, usize)>,
    /// The display's other grids beside it, by number, with `top_bar.grid_map` all.
    pub others: Vec<OtherGrid>,
    /// The display's grids no room was left for.
    pub grids_more: Option<(Rectangle<i32, Logical>, usize)>,
    pub status: Rectangle<i32, Logical>,
    /// The monitor's readings, first on the right.
    pub monitor: Option<Rectangle<i32, Logical>>,
    /// The clipboard's button, after them.
    pub clipboard: Option<Rectangle<i32, Logical>>,
    /// The SSH mark, where it shows.
    pub ssh: Option<Rectangle<i32, Logical>>,
    /// The input language's, where it shows.
    pub language: Option<Rectangle<i32, Logical>>,
    /// Zone boundaries: left of the first is home, right of the second control center.
    pub bounds: (f64, f64),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TopBarTarget {
    Home,
    Grid,
    Cells,
    /// Another grid of the display's, counted from 0.
    Other(usize),
}

/// Another grid of the display's in the top bar: its number, and its cells unless short of room.
pub struct OtherGrid {
    pub grid: usize,
    pub badge: Rectangle<i32, Logical>,
    /// Each cell's square and whether it has windows.
    pub cells: Vec<(Rectangle<i32, Logical>, bool)>,
}

/// A grid as the top bar may show it.
#[derive(Debug, Clone)]
pub struct GridFacts {
    pub grid: usize,
    /// The display it is on.
    pub display: Option<usize>,
    /// Rows and columns.
    pub size: (usize, usize),
    /// Whether each cell has windows.
    pub used: Vec<bool>,
}

/// A grid's squares' side in the top bar.
fn cell_side(rows: i32, columns: i32) -> i32 {
    let room = TOP_BAR_H - 8;
    ((room - (rows - 1) * CELL_GAP) / rows)
        .min((room - (columns - 1) * CELL_GAP) / columns)
        .clamp(2, CELL_MAX)
}

fn map_width((rows, columns): (usize, usize)) -> i32 {
    let columns = columns as i32;
    columns * cell_side(rows as i32, columns) + (columns - 1) * CELL_GAP
}

/// The squares of a grid's cells from `x`, centred in the top bar from `top`.
pub(crate) fn cells_at(
    x: i32,
    top: i32,
    (rows, columns): (usize, usize),
) -> Vec<Rectangle<i32, Logical>> {
    let (rows, columns) = (rows as i32, columns as i32);
    let side = cell_side(rows, columns);
    let y = top + (TOP_BAR_H - rows * side - (rows - 1) * CELL_GAP) / 2;
    (0..rows * columns)
        .map(|i| {
            Rectangle::new(
                (
                    x + (i % columns) * (side + CELL_GAP),
                    y + (i / columns) * (side + CELL_GAP),
                )
                    .into(),
                (side, side).into(),
            )
        })
        .collect()
}

/// Which of the display's other grids show and whether with their cells: all with cells when
/// they fit in `room` beside the current one's `current` width, else numbers only, as many as fit
/// by number with room left for "+k".
fn fit_others(others: &[&GridFacts], current: i32, room: i32) -> (usize, bool) {
    let full: i32 = current
        + others
            .iter()
            .map(|o| SPACE_S + BOX + SPACE_XS + map_width(o.size))
            .sum::<i32>();
    if full <= room {
        return (others.len(), true);
    }
    let mut used = current;
    let mut kept = 0;
    for i in 0..others.len() {
        let more = if i + 1 < others.len() {
            SPACE_S + MORE_W
        } else {
            0
        };
        if used + SPACE_S + BOX + more > room {
            break;
        }
        used += SPACE_S + BOX;
        kept += 1;
    }
    (kept, false)
}

pub struct TopBarIcon {
    pub rect: Rectangle<i32, Logical>,
    pub tile: Tile,
    /// The app of a tile still without its window.
    pub app: Option<String>,
    pub focused: bool,
    /// It asks for attention.
    pub waiting: bool,
}

#[derive(Default)]
pub struct TopBar {
    solids: crate::draw::Solids,
    /// Where the monitor's readings were last drawn, from the display's left: x and width.
    pub monitor: Option<(i32, i32)>,
    /// Where the clipboard's button was last drawn, the same way.
    pub clipboard: Option<(i32, i32)>,
    /// What a click opens among the status glyphs as last drawn, the same way.
    pub spots: Vec<(crate::status::Spot, i32, i32)>,
    /// Where the SSH mark was last drawn, from the display's corner.
    pub ssh: Option<Rectangle<i32, Logical>>,
    pub ssh_menu: crate::ssh_menu::SshMenu,
}

/// The top bar's left: home's circle, then the display's grids.
struct Left {
    home: Rectangle<i32, Logical>,
    boxes: Vec<(Rectangle<i32, Logical>, bool)>,
    cells: Vec<bool>,
    grid: Option<(Rectangle<i32, Logical>, usize)>,
    others: Vec<OtherGrid>,
    grids_more: Option<(Rectangle<i32, Logical>, usize)>,
    /// Where the last of it ends.
    end: i32,
}

fn left(
    here: &Here,
    layout: &TileLayout,
    settings: &subline_config::Settings,
    facts: &TopBarFacts,
) -> Left {
    let view = here.viewport;
    let y = view.loc.y + (TOP_BAR_H - ICON) / 2;
    let home = Rectangle::new((view.loc.x + SPACE_L, y).into(), (ICON, ICON).into());
    let active = layout.current_cell();
    let after_home = home.loc.x + home.size.w + SPACE_S;
    let boxes_y = view.loc.y + (TOP_BAR_H - BOX) / 2;
    let others: Vec<&GridFacts> = match settings.choice("top_bar.grid_map") {
        "all" => facts
            .maps
            .iter()
            .filter(|m| m.grid != here.grid && m.display == Some(here.display))
            .collect(),
        _ => Vec::new(),
    };
    let badge_w = if facts.grids > 1 { BOX + SPACE_XS } else { 0 };
    let current_w = badge_w + map_width(layout.grid());
    let (kept, with_cells) = fit_others(
        &others,
        current_w,
        view.loc.x + view.size.w / 3 - after_home,
    );
    let mut x = after_home;
    let mut here_x = after_home;
    let mut placed: Vec<(usize, Option<&GridFacts>)> = others
        .iter()
        .take(kept)
        .map(|o| (o.grid, Some(*o)))
        .chain([(here.grid, None)])
        .collect();
    placed.sort_by_key(|(grid, _)| *grid);
    let mut others_shown = Vec::new();
    for (grid, other) in placed {
        match other {
            None => {
                here_x = x;
                x += current_w + SPACE_S;
            }
            Some(o) => {
                let badge = Rectangle::new((x, boxes_y).into(), (BOX, BOX).into());
                let cells = match with_cells {
                    true => cells_at(x + BOX + SPACE_XS, view.loc.y, o.size)
                        .into_iter()
                        .zip(0..)
                        .map(|(r, i)| (r, o.used.get(i).copied().unwrap_or(false)))
                        .collect(),
                    false => Vec::new(),
                };
                x = cells.last().map_or(x + BOX, |(r, _)| r.loc.x + r.size.w) + SPACE_S;
                others_shown.push(OtherGrid { grid, badge, cells });
            }
        }
    }
    let grids_more = (kept < others.len()).then(|| {
        (
            Rectangle::new((x, boxes_y).into(), (MORE_W, BOX).into()),
            others.len() - kept,
        )
    });
    let badge = (facts.grids > 1).then(|| {
        (
            Rectangle::new((here_x, boxes_y).into(), (BOX, BOX).into()),
            here.grid + 1,
        )
    });
    let boxes_x = here_x + badge_w;
    let boxes: Vec<_> = cells_at(boxes_x, view.loc.y, layout.grid())
        .into_iter()
        .zip(0..)
        .map(|(r, i)| (r, i == active))
        .collect();
    let cells = layout
        .cells()
        .iter()
        .map(|ws| !ws.windows().is_empty())
        .collect();
    let end = |r: Rectangle<i32, Logical>| r.loc.x + r.size.w;
    let left_end = [
        boxes.last().map_or(boxes_x, |(r, _)| end(*r)),
        others_shown
            .last()
            .map_or(0, |o| end(o.cells.last().map_or(o.badge, |(r, _)| *r))),
        grids_more.map_or(0, |(r, _)| end(r)),
    ]
    .into_iter()
    .max()
    .unwrap_or(boxes_x);
    Left {
        home,
        boxes,
        cells,
        grid: badge,
        others: others_shown,
        grids_more,
        end: left_end,
    }
}

/// The grids a layout shows, as the IPC state tells them, from the display's left edge `left`.
fn shown(layout: &Left, left: i32) -> (Vec<subline_ipc::TopBarGrid>, usize) {
    let mut grids: Vec<subline_ipc::TopBarGrid> = layout
        .others
        .iter()
        .map(|o| {
            let last = o.cells.last().map_or(o.badge, |(r, _)| *r);
            subline_ipc::TopBarGrid {
                number: Some(o.grid + 1),
                x: o.badge.loc.x - left,
                width: last.loc.x + last.size.w - o.badge.loc.x,
                cells: !o.cells.is_empty(),
                current: false,
            }
        })
        .collect();
    let first = layout
        .grid
        .map(|(r, _)| r)
        .or(layout.boxes.first().map(|(r, _)| *r));
    let last = layout.boxes.last().map(|(r, _)| *r).or(first);
    if let (Some(first), Some(last)) = (first, last) {
        let number = layout.grid.map(|(_, n)| n);
        grids.push(subline_ipc::TopBarGrid {
            number,
            x: first.loc.x - left,
            width: last.loc.x + last.size.w - first.loc.x,
            cells: !layout.cells.is_empty(),
            current: true,
        });
    }
    grids.sort_by_key(|g| g.x);
    (grids, layout.grids_more.map_or(0, |(_, k)| k))
}

/// What the top bar shows besides the display's own layout.
#[derive(Debug, Clone)]
pub struct TopBarFacts {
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
    /// The tiles still without their window, with their apps.
    pub coming: Vec<(u64, String)>,
    /// What is under way, while `top_bar.ongoing` shows it.
    pub chip: Option<crate::ongoing::Chip>,
}

/// How wide the chip is: as its widest reading needs, so it keeps its width as the time goes.
fn chip_w(paint: &mut crate::text::Paint) -> i32 {
    let text = crate::ongoing::chip_widest()
        .iter()
        .map(|t| crate::draw::tabular_width(paint, t, FONT_SMALL))
        .max()
        .unwrap_or(0);
    let more = crate::draw::tabular_width(paint, &format!("+{CHIP_MORE}"), FONT_SMALL);
    SPACE_S + CHIP_ICON + SPACE_XS + text + SPACE_XS + more + SPACE_S
}

/// Whether `x` is on `r`, taken as wide as a finger needs.
fn wide_at(r: Rectangle<i32, Logical>, x: f64) -> bool {
    let centre = r.loc.x as f64 + r.size.w as f64 / 2.0;
    let half = r.size.w.max(crate::theme::ROW) as f64 / 2.0;
    (centre - half..=centre + half).contains(&x)
}

impl TopBar {
    /// `status_w`: the right side as measured.
    pub fn layout(
        cx: &Cx,
        facts: &TopBarFacts,
        status_w: crate::status::Width,
        chip_w: i32,
    ) -> TopBarLayout {
        let crate::status::Width {
            width: status_w,
            monitor: monitor_w,
            clipboard: clip,
            ssh,
            language,
        } = status_w;
        let view = cx.viewport;
        let layout = cx.layout;
        let y = view.loc.y + (TOP_BAR_H - ICON) / 2;
        let boxes_y = view.loc.y + (TOP_BAR_H - BOX) / 2;
        let status = Rectangle::new(
            (view.loc.x + view.size.w - SPACE_L - status_w, view.loc.y).into(),
            (status_w, TOP_BAR_H).into(),
        );
        let monitor =
            (monitor_w > 0).then(|| Rectangle::new(status.loc, (monitor_w, TOP_BAR_H).into()));
        let at = |(x, w): (i32, i32)| {
            Rectangle::new(
                (status.loc.x + x, status.loc.y).into(),
                (w, TOP_BAR_H).into(),
            )
        };
        let (clipboard, ssh, language) = (clip.map(at), ssh.map(at), language.map(at));
        let Left {
            home,
            boxes,
            cells,
            grid: badge,
            others,
            grids_more,
            end: left_end,
        } = left(cx, layout, cx.settings, facts);

        let notes = facts.notes;
        let count_w = if notes > 0 {
            BOX.max(8 + 7 * notes.to_string().len() as i32)
        } else {
            0
        };
        let count_gap = if count_w > 0 { 2 * SPACE_S } else { 0 };
        let chip_w = if facts.chip.is_some() { chip_w } else { 0 };
        let chip_gap = if chip_w > 0 { 2 * SPACE_S } else { 0 };
        let ws = &layout.cells()[layout.current_cell()];
        let windows: &[Tile] = if cx.settings.flag("top_bar.window_icons") {
            ws.windows()
        } else {
            &[]
        };
        let away = facts
            .waiting
            .iter()
            .any(|w| !windows.iter().any(|t| t.window() == Some(w)));
        let dot = facts.attention || away;
        let dot_w = if dot { TRAY_DOT + 2 * SPACE_S } else { 0 };
        let room = (status.loc.x
            - left_end
            - 4 * SPACE_L
            - chip_w
            - chip_gap
            - count_w
            - count_gap
            - dot_w)
            .max(0);
        let fit = ((room + SPACE_S) / (ICON + SPACE_S)).max(1) as usize;
        let active = ws.active_tile();
        let first = active
            .saturating_sub(fit / 2)
            .min(windows.len().saturating_sub(fit));
        let shown_cols = &windows[first..windows.len().min(first + fit)];
        let n = shown_cols.len() as i32;
        let width = n * ICON + (n - 1).max(0) * SPACE_S;
        // Each of the chip and the count after what is before it, a gap between.
        let lead = |x: i32| if x > 0 { x + 2 * SPACE_S } else { x };
        let chip_x = lead(width);
        let chip_end = if chip_w > 0 { chip_x + chip_w } else { width };
        let count_x = lead(chip_end);
        let group = if count_w > 0 {
            count_x + count_w
        } else {
            chip_end
        };
        let left = view.loc.x + (view.size.w - group - dot_w) / 2;
        let chip = (chip_w > 0)
            .then(|| Rectangle::new((left + chip_x, boxes_y).into(), (chip_w, BOX).into()));
        let count = (count_w > 0).then(|| {
            (
                Rectangle::new((left + count_x, boxes_y).into(), (count_w, BOX).into()),
                notes,
            )
        });
        let after = left + group;
        let tray = dot.then(|| {
            Rectangle::new(
                (
                    after + if group > 0 { 2 * SPACE_S } else { 0 },
                    view.loc.y + (TOP_BAR_H - TRAY_DOT) / 2,
                )
                    .into(),
                (TRAY_DOT, TRAY_DOT).into(),
            )
        });
        let icons: Vec<TopBarIcon> = shown_cols
            .iter()
            .zip(0..)
            .map(|(w, i)| TopBarIcon {
                rect: Rectangle::new((left + i * (ICON + SPACE_S), y).into(), (ICON, ICON).into()),
                tile: w.clone(),
                app: facts
                    .coming
                    .iter()
                    .find(|(id, _)| Tile::Coming(*id) == *w)
                    .map(|(_, app)| app.clone()),
                focused: first + i as usize == active,
                waiting: w.window().is_some_and(|w| facts.waiting.contains(w)),
            })
            .collect();
        let center = (view.loc.x + view.size.w / 2) as f64;
        let (from, to) = match (icons.first(), icons.last()) {
            (Some(a), Some(b)) => (a.rect.loc.x as f64, (b.rect.loc.x + ICON) as f64),
            _ => (center, center),
        };
        let (from, to) = match chip {
            Some(r) => (from.min(r.loc.x as f64), (r.loc.x + r.size.w) as f64),
            None => (from, to),
        };
        let (from, to) = match count {
            Some((r, _)) => (from.min(r.loc.x as f64), (r.loc.x + r.size.w) as f64),
            None => (from, to),
        };
        let (from, to) = match tray {
            Some(r) => (from.min(r.loc.x as f64), (r.loc.x + r.size.w) as f64),
            None => (from, to),
        };
        let bounds = (
            (left_end as f64 + from) / 2.0,
            (to + status.loc.x as f64) / 2.0,
        );
        let more = (first > 0, first + shown_cols.len() < windows.len());
        TopBarLayout {
            home,
            boxes,
            cells,
            icons,
            more,
            chip,
            count,
            tray,
            grid: badge,
            others,
            grids_more,
            status,
            monitor,
            clipboard,
            ssh,
            language,
            bounds,
        }
    }

    /// As measured for a hit rather than drawn.
    pub fn layout_measured(
        cx: &Cx,
        facts: &TopBarFacts,
        paint: &mut crate::text::Paint,
    ) -> TopBarLayout {
        Self::layout(
            cx,
            facts,
            facts
                .status
                .width(paint, crate::status::room(cx.viewport.size.w)),
            chip_w(paint),
        )
    }

    /// `along` is 0..1 across the screen.
    pub fn zone_at(cx: &Cx, layout: &TopBarLayout, along: f64) -> TopZone {
        let view = cx.viewport;
        let x = view.loc.x as f64 + along * view.size.w as f64;
        if x < layout.bounds.0 {
            TopZone::Left { x }
        } else if x > layout.bounds.1 {
            TopZone::Right { x }
        } else {
            TopZone::Center { x }
        }
    }

    /// Each of the left's targets runs to halfway to the next; the screen's edge is home's.
    pub fn target_at(cx: &Cx, layout: &TopBarLayout, x: f64) -> Option<TopBarTarget> {
        let span = |r: Rectangle<i32, Logical>| (r.loc.x as f64, (r.loc.x + r.size.w) as f64);
        let mut targets = vec![(TopBarTarget::Home, span(layout.home))];
        if let Some((rect, _)) = layout.grid {
            targets.push((TopBarTarget::Grid, span(rect)));
        }
        if let (Some((first, _)), Some((last, _))) = (layout.boxes.first(), layout.boxes.last()) {
            targets.push((
                TopBarTarget::Cells,
                (first.loc.x as f64, (last.loc.x + last.size.w) as f64),
            ));
        }
        for other in &layout.others {
            let last = other.cells.last().map_or(other.badge, |(r, _)| *r);
            targets.push((
                TopBarTarget::Other(other.grid),
                (other.badge.loc.x as f64, (last.loc.x + last.size.w) as f64),
            ));
        }
        if let Some((rect, _)) = layout.grids_more {
            targets.push((TopBarTarget::Grid, span(rect)));
        }
        targets.sort_by(|a, b| a.1.0.total_cmp(&b.1.0));
        let mut from = cx.viewport.loc.x as f64;
        for (i, &(target, (_, right))) in targets.iter().enumerate() {
            let to = targets
                .get(i + 1)
                .map_or(right + CLICK_PAD, |(_, (left, _))| (right + left) / 2.0);
            if (from..to).contains(&x) {
                return Some(target);
            }
            from = to;
        }
        None
    }

    /// Within half a gap.
    pub fn tile_at(layout: &TopBarLayout, x: f64) -> Option<Tile> {
        layout
            .icons
            .iter()
            .map(|i| (((i.rect.loc.x + ICON / 2) as f64 - x).abs(), &i.tile))
            .filter(|(d, _)| *d <= (ICON + SPACE_S) as f64 / 2.0)
            .min_by(|a, b| a.0.total_cmp(&b.0))
            .map(|(_, w)| w.clone())
    }

    pub fn chip_at(layout: &TopBarLayout, x: f64) -> bool {
        layout
            .chip
            .is_some_and(|r| (r.loc.x as f64..=(r.loc.x + r.size.w) as f64).contains(&x))
    }

    pub fn count_at(layout: &TopBarLayout, x: f64) -> bool {
        layout
            .count
            .is_some_and(|(r, _)| (r.loc.x as f64..=(r.loc.x + r.size.w) as f64).contains(&x))
    }

    /// The SSH mark, taken as wide as a finger needs.
    pub fn ssh_at(layout: &TopBarLayout, x: f64) -> bool {
        layout.ssh.is_some_and(|r| wide_at(r, x))
    }

    pub fn tray_at(layout: &TopBarLayout, x: f64) -> bool {
        layout.tray.is_some_and(|r| {
            ((r.loc.x - TRAY_HIT) as f64..=(r.loc.x + r.size.w + TRAY_HIT) as f64).contains(&x)
        })
    }

    /// A click on the top bar: on the left home's circle, the grid's number or its cells, each only
    /// where it is; beside the windows the notifications; elsewhere what a tap at the top edge
    /// there does. None off the top bar.
    pub fn click(
        cx: &Cx,
        facts: &TopBarFacts,
        paint: &mut crate::text::Paint,
        reserve: i32,
        pos: Point<f64, Logical>,
    ) -> Option<TopBarClick> {
        let view = cx.viewport.to_f64();
        if !view.contains(pos) || pos.y >= view.loc.y + reserve as f64 {
            return None;
        }
        let layout = Self::layout_measured(cx, facts, paint);
        let zone = Self::zone_at(cx, &layout, (pos.x - view.loc.x) / view.size.w);
        if let TopZone::Left { .. } = zone {
            return Some(TopBarClick::Left(Self::target_at(cx, &layout, pos.x)));
        }
        // A mouse cannot pull the notifications down: a click beside the windows opens them.
        if matches!(zone, TopZone::Right { .. })
            && layout
                .monitor
                .is_some_and(|r| (r.loc.x as f64..=(r.loc.x + r.size.w) as f64).contains(&pos.x))
        {
            return Some(TopBarClick::Monitor);
        }
        if matches!(zone, TopZone::Right { .. })
            && layout.clipboard.is_some_and(|r| {
                (r.loc.x as f64 - CLICK_PAD..=(r.loc.x + r.size.w) as f64 + CLICK_PAD)
                    .contains(&pos.x)
            })
        {
            return Some(TopBarClick::Clipboard);
        }
        if let TopZone::Right { .. } = zone {
            let placed = facts
                .status
                .place(paint, 0, 0, crate::status::room(cx.viewport.size.w));
            let x = pos.x - layout.status.loc.x as f64;
            if let Some((spot, ..)) =
                crate::status::spots(&placed.pieces)
                    .into_iter()
                    .find(|(_, from, to)| {
                        (*from as f64 - CLICK_PAD..=*to as f64 + CLICK_PAD).contains(&x)
                    })
            {
                return Some(TopBarClick::Spot(spot));
            }
        }
        if let TopZone::Center { x } = zone
            && Self::tray_at(&layout, x)
        {
            return Some(TopBarClick::Tray);
        }
        if let TopZone::Center { x } = zone
            && Self::chip_at(&layout, x)
        {
            return Some(TopBarClick::Ongoing);
        }
        if let TopZone::Center { x } = zone
            && Self::tile_at(&layout, x).is_none()
        {
            return Some(TopBarClick::Notifications);
        }
        Some(TopBarClick::Edge(zone))
    }

    /// `out`: how far the notification center is out; `home_up`: home's own grid is up.
    pub fn render<R>(
        &mut self,
        cx: &Cx,
        draw: &mut Draw<R>,
        facts: &TopBarFacts,
        out: f64,
        home_up: bool,
    ) -> Vec<ShellElement<R>>
    where
        R: crate::bake::Bake,
    {
        let Draw {
            renderer,
            paint,
            icons,
            scale,
        } = draw;
        let (renderer, scale) = (&mut **renderer, *scale);
        let view = cx.viewport;
        let status = facts.status.place(
            paint,
            view.loc.y,
            TOP_BAR_H,
            crate::status::room(view.size.w),
        );
        let layout = Self::layout(cx, facts, status.width(), chip_w(paint));
        self.monitor = layout.monitor.map(|r| (r.loc.x - view.loc.x, r.size.w));
        self.clipboard = layout.clipboard.map(|r| (r.loc.x - view.loc.x, r.size.w));
        self.ssh = layout.ssh.map(|r| Rectangle::new(r.loc - view.loc, r.size));
        self.spots = crate::status::spots(&status.pieces)
            .into_iter()
            .map(|(spot, from, to)| (spot, layout.status.loc.x - view.loc.x + from, to - from))
            .collect();

        let mut elements = Vec::new();
        let mut solids: Vec<(Rectangle<i32, Logical>, [f32; 4])> = Vec::new();
        for icon in &layout.icons {
            let app_id = icon
                .tile
                .window()
                .map_or(icon.app.clone(), crate::state::window_app_id);
            let px = (ICON as f64 * scale).round() as u32;
            match app_id.as_deref().and_then(|id| icons.get(id, px).ready()) {
                Some(i) => elements.extend(i.shell(renderer, icon.rect, scale, 1.0)),
                None => solids.push((icon.rect, crate::icons::app_color(app_id.as_deref()))),
            }
            if icon.waiting {
                let mark = Rectangle::<i32, Logical>::new(
                    (
                        icon.rect.loc.x + ICON - TRAY_DOT / 2 - 1,
                        icon.rect.loc.y - TRAY_DOT / 2 + 1,
                    )
                        .into(),
                    (TRAY_DOT, TRAY_DOT).into(),
                );
                elements.extend(
                    paint
                        .rounded(mark.size, TRAY_DOT / 2, crate::look::pal().amber, scale)
                        .shell(renderer, mark.loc, scale, 1.0),
                );
            }
            if icon.focused {
                let bar = Rectangle::new(
                    (icon.rect.loc.x, view.loc.y + TOP_BAR_H - 4).into(),
                    (ICON, 2).into(),
                );
                solids.push((bar, role_f32(Role::TopBarFocusBar)));
            }
        }
        let lit = !layout.others.is_empty() || layout.grids_more.is_some();
        let badges = layout
            .grid
            .map(|(rect, n)| (rect, n.to_string(), lit))
            .into_iter();
        let badges = badges.chain(
            layout
                .others
                .iter()
                .map(|o| (o.badge, (o.grid + 1).to_string(), false)),
        );
        let badges = badges.chain(
            layout
                .grids_more
                .map(|(rect, k)| (rect, format!("+{k}"), false)),
        );
        for (rect, text, lit) in badges {
            let (fg, bg) = if lit {
                (
                    role(Role::TopBarBoxTextCurrent),
                    role(Role::TopBarBoxCurrent),
                )
            } else {
                (pal().white, role(Role::TopBarGridBg))
            };
            let label = paint.block(
                &text,
                FONT_SMALL + 1.0,
                fg,
                scale,
                crate::text::Block {
                    width: 0,
                    lines: 1,
                    bold: true,
                },
            );
            elements.extend(label.shell(renderer, label.centered_in(rect), scale, 1.0));
            let shape = paint.rounded(rect.size, 5, bg, scale);
            elements.extend(shape.shell(renderer, rect.loc, scale, 1.0));
        }
        for (rect, used) in layout.others.iter().flat_map(|o| &o.cells) {
            let shape = paint.rounded(
                rect.size,
                2,
                if *used {
                    role(Role::TopBarCellUsed)
                } else {
                    role(Role::TopBarBoxIdle)
                },
                scale,
            );
            elements.extend(shape.shell(renderer, rect.loc, scale, 1.0));
        }
        for (i, (rect, current)) in layout.boxes.iter().enumerate() {
            let used = layout.cells[i];
            let color = if *current {
                role(Role::TopBarBoxCurrent)
            } else if used {
                role(Role::TopBarCellUsed)
            } else {
                role(Role::TopBarBoxIdle)
            };
            let shape = paint.rounded(rect.size, 2, color, scale);
            elements.extend(shape.shell(renderer, rect.loc, scale, 1.0));
        }
        if let Some((rect, n)) = layout.count.filter(|_| out < 1.0) {
            let alpha = (1.0 - out) as f32;
            elements.extend(crate::draw::pill(
                paint,
                renderer,
                &n.to_string(),
                FONT_SMALL,
                pal().white,
                pal().accent,
                rect,
                scale,
                alpha,
            ));
        }
        if let (Some(rect), Some(chip)) = (layout.chip.filter(|_| out < 1.0), &facts.chip) {
            elements.extend(chip_elements(
                paint,
                icons,
                renderer,
                rect,
                chip,
                scale,
                (1.0 - out) as f32,
            ));
        }
        if let Some(rect) = layout.tray.filter(|_| out < 1.0) {
            elements.extend(
                paint
                    .rounded(rect.size, TRAY_DOT / 2, crate::look::pal().amber, scale)
                    .shell(renderer, rect.loc, scale, (1.0 - out) as f32),
            );
        }
        let shown: Vec<_> = layout.icons.iter().map(|i| i.rect).collect();
        if let (Some(a), Some(b)) = (shown.first(), shown.last()) {
            let pad = SPACE_XS;
            solids.push((
                Rectangle::new(
                    (a.loc.x - pad, a.loc.y - pad).into(),
                    (b.loc.x + ICON - a.loc.x + 2 * pad, ICON + 2 * pad).into(),
                ),
                role_f32(Role::TopBarShown),
            ));
        }
        for (more, x) in [
            (
                layout.more.0,
                layout.icons.first().map(|i| i.rect.loc.x - SPACE_S),
            ),
            (
                layout.more.1,
                layout
                    .icons
                    .last()
                    .map(|i| i.rect.loc.x + ICON + SPACE_S - 3),
            ),
        ] {
            if let (true, Some(x)) = (more, x) {
                solids.push((
                    Rectangle::new((x, view.loc.y + TOP_BAR_H / 2 - 1).into(), (3, 3).into()),
                    role_f32(Role::TopBarDot),
                ));
            }
        }
        let circle = Rectangle::new(
            layout.home.loc + Point::from(((ICON - HOME_D) / 2, (ICON - HOME_D) / 2)),
            (HOME_D, HOME_D).into(),
        );
        if !home_up {
            let hole = Rectangle::new(
                circle.loc + Point::from((HOME_RING, HOME_RING)),
                (HOME_D - 2 * HOME_RING, HOME_D - 2 * HOME_RING).into(),
            );
            let shape = paint.rounded(
                hole.size,
                hole.size.w / 2,
                role(Role::TopBarHomeHole),
                scale,
            );
            elements.extend(shape.shell(renderer, hole.loc, scale, 1.0));
        }
        let shape = paint.rounded(circle.size, HOME_D / 2, role(Role::TopBarHomeRing), scale);
        elements.extend(shape.shell(renderer, circle.loc, scale, 1.0));
        for (piece, rect) in status.pieces {
            let at = rect.loc + Point::from((layout.status.loc.x, 0));
            let label = match piece {
                Piece::Glyph(glyph) => paint.glyph(glyph, scale),
                Piece::Language(short) => {
                    let label = paint.label(&short.text, FONT_LABEL, pal().white, scale);
                    let loc = label.centered_in(Rectangle::new(at, rect.size));
                    elements.extend(label.shell(renderer, loc, scale, 1.0));
                    continue;
                }
                Piece::Text(text, font, color) => paint.label(text, font, color, scale),
                Piece::Frame => paint.ring(
                    rect.size,
                    crate::parts::radius(crate::status::FRAME_R).min(rect.size.h / 2),
                    crate::parts::edge(),
                    role(Role::TopBarMonitorEdge),
                    scale,
                ),
                Piece::Rule => {
                    solids.push((
                        Rectangle::new(at, rect.size),
                        role_f32(Role::TopBarMonitorEdge),
                    ));
                    continue;
                }
                Piece::Numeral(text, pitch, color) => {
                    elements.extend(crate::parts::numeral(
                        paint, renderer, text, pitch, color, at, scale, 1.0,
                    ));
                    continue;
                }
                Piece::Ssh(ssh) => {
                    let color = match ssh {
                        crate::status::Ssh::Connected => pal().amber,
                        crate::status::Ssh::Idle => pal().faint,
                    };
                    let letters = paint.block(
                        crate::status::SSH,
                        FONT_SMALL,
                        color,
                        scale,
                        crate::text::Block {
                            width: 0,
                            lines: 1,
                            bold: true,
                        },
                    );
                    let loc = letters.centered_in(Rectangle::new(at, rect.size));
                    elements.extend(letters.shell(renderer, loc, scale, 1.0));
                    paint.ring(
                        rect.size,
                        crate::parts::radius(crate::status::FRAME_R).min(rect.size.h / 2),
                        crate::parts::edge(),
                        color,
                        scale,
                    )
                }
            };
            elements.extend(label.shell(renderer, at, scale, 1.0));
        }
        solids.push((
            Rectangle::new(view.loc, (view.size.w, TOP_BAR_H).into()),
            role_f32(Role::TopBarBg),
        ));
        for (i, (rect, color)) in solids.into_iter().enumerate() {
            elements.push(ShellElement::Solid(
                self.solids.nth(i, rect, color, scale, 1.0),
            ));
        }
        elements
    }
}

/// The chip: its picture, what it reads in tabular digits, and "+N" at its right end, each in a
/// place kept for it.
fn chip_elements<R>(
    paint: &mut crate::text::Paint,
    icons: &mut crate::icons::Icons,
    renderer: &mut R,
    rect: Rectangle<i32, Logical>,
    chip: &crate::ongoing::Chip,
    scale: f64,
    alpha: f32,
) -> Vec<ShellElement<R>>
where
    R: crate::bake::Bake,
{
    use crate::ongoing::ChipMark;
    let mut elements = Vec::new();
    let icon = Rectangle::<i32, Logical>::new(
        (rect.loc.x + SPACE_S, rect.loc.y + (BOX - CHIP_ICON) / 2).into(),
        (CHIP_ICON, CHIP_ICON).into(),
    );
    let px = (CHIP_ICON as f64 * scale).round() as u32;
    let found = match &chip.mark {
        ChipMark::Timer => icons.named("alarm-symbolic", px).ready(),
        ChipMark::Stopwatch => icons.named("preferences-system-time-symbolic", px).ready(),
        ChipMark::App(app) => app.as_deref().and_then(|a| icons.get(a, px).ready()),
    };
    if let Some(i) = found {
        elements.extend(i.shell(renderer, icon, scale, alpha));
    }
    let h = paint.label("0", FONT_SMALL, pal().white, scale).size.h;
    let y = rect.loc.y + (BOX - h) / 2;
    if chip.more > 0 {
        let more = format!("+{}", chip.more.min(CHIP_MORE));
        let w = crate::draw::tabular_width(paint, &more, FONT_SMALL);
        elements.extend(crate::draw::tabular(
            paint,
            renderer,
            crate::draw::Figures {
                text: &more,
                font: FONT_SMALL,
                color: pal().dim_cool,
            },
            Point::from((rect.loc.x + rect.size.w - SPACE_S - w, y)),
            scale,
            alpha,
        ));
    }
    elements.extend(crate::draw::tabular(
        paint,
        renderer,
        crate::draw::Figures {
            text: &chip.text,
            font: FONT_SMALL,
            color: pal().white,
        },
        Point::from((icon.loc.x + CHIP_ICON + SPACE_XS, y)),
        scale,
        alpha,
    ));
    elements.extend(
        paint
            .rounded(rect.size, BOX / 2, pal().raised, scale)
            .shell(renderer, rect.loc, scale, alpha),
    );
    elements
}

/// What a click on the top bar does.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum TopBarClick {
    Left(Option<TopBarTarget>),
    Notifications,
    /// The chip of what is under way: the notification center on the tab it keeps.
    Ongoing,
    /// The tray's dot.
    Tray,
    /// The monitor's readings: a mouse opens the system tab, as a finger cannot.
    Monitor,
    /// The clipboard's button, for a mouse; a finger there opens the control center.
    Clipboard,
    /// A status glyph, for a mouse: where what it shows is changed.
    Spot(crate::status::Spot),
    Edge(TopZone),
}

impl Subline {
    pub fn status_marks(&self) -> crate::status::Marks {
        let wanted = self.settings.text("top_bar.marks");
        let wanted = |mark: &str| wanted.split([',', ' ']).any(|w| w == mark);
        crate::status::Marks {
            recording: self.screencast.since().is_some(),
            remote: !self.protocols.remote_pointers.is_empty(),
            ssh: self.ssh_mark(),
            quiet: self.notes.quiet && wanted("quiet"),
            lock_held: self.settings.flag("lock.hold") && wanted("lock_held"),
            awake: self.settings.flag("power.keep_awake") && wanted("awake"),
            mic_muted: self.providers.audio.mic_muted == Some(true) && wanted("mic"),
            saver: self.saving() && wanted("saver"),
            hotspot: self.providers.network.hotspot == Some(true) && wanted("hotspot"),
            vpn: self.providers.network.vpn && wanted("vpn"),
            volume: wanted("volume"),
        }
    }

    pub fn top_bar_reserve(&self) -> i32 {
        if self.settings.flag("shell.top_bar") {
            TOP_BAR_H
        } else {
            0
        }
    }

    pub fn top_bar_facts(&self) -> TopBarFacts {
        let maps = self
            .grids
            .numbers()
            .map(|grid| {
                let layout = self.grids.get(grid);
                GridFacts {
                    grid,
                    display: self.owner_of_grid(grid),
                    size: layout.grid(),
                    used: layout
                        .cells()
                        .iter()
                        .map(|ws| !ws.windows().is_empty())
                        .collect(),
                }
            })
            .collect();
        TopBarFacts {
            status: Status::new(
                &self.providers,
                crate::time::clock(),
                self.status_marks(),
                (
                    self.top_bar_readings(),
                    crate::status::Frame::named(self.settings.choice("top_bar.monitor_frame")),
                ),
                self.top_bar_clipboard(),
                self.languages.mark(),
            ),
            notes: self.notes.list.len(),
            grids: self.grid_count(),
            maps,
            attention: self.providers.tray.attention(),
            waiting: self.attention.clone(),
            chip: self
                .settings
                .flag("top_bar.ongoing")
                .then(|| crate::ongoing::chip(&self.ongoing_rows(self.frame)))
                .flatten(),
            coming: self
                .launched
                .comings
                .iter()
                .filter(|c| !c.filled())
                .map(|c| (c.id, c.card.app.trim_end_matches(".desktop").to_owned()))
                .collect(),
        }
    }

    /// The clipboard's button, while the history keeps something.
    pub fn top_bar_clipboard(&self) -> bool {
        self.settings.flag("top_bar.clipboard") && self.settings.number("clipboard.history") >= 1.0
    }

    /// The monitor's readings while `top_bar.monitor` is on and a sample has come.
    pub fn top_bar_readings(&self) -> Vec<crate::status::Reading> {
        let s = &self.settings;
        match &self.providers.monitor {
            Some(sample) if s.flag("top_bar.monitor") => crate::status::readings(
                sample,
                s.text("top_bar.monitor_items"),
                s.chosen::<subline_config::Sensors>("monitor.sensors")
                    == subline_config::Sensors::Auto,
            ),
            _ => Vec::new(),
        }
    }

    /// The top bar of the display at hand, as measured for a hit.
    fn top_bar_layout_now(&mut self) -> Option<TopBarLayout> {
        let here = self.here_at_hand()?;
        let facts = self.top_bar_facts();
        Some(self.parts(&here, |p| TopBar::layout_measured(&p.cx, &facts, p.paint)))
    }

    pub fn top_bar_shown_at_hand(&self) -> bool {
        self.top_bar_reserve() > 0
            && self
                .here_at_hand()
                .is_some_and(|here| !self.top_bar_covered(here.display))
    }

    /// `along` is 0..1 across the screen.
    pub fn top_zone_at(&mut self, along: f64) -> TopZone {
        let Some(here) = self.here_at_hand() else {
            return TopZone::Right { x: f64::INFINITY };
        };
        let facts = self.top_bar_facts();
        self.parts(&here, |p| {
            let layout = TopBar::layout_measured(&p.cx, &facts, p.paint);
            TopBar::zone_at(&p.cx, &layout, along)
        })
    }

    /// A click on the top bar, on this display.
    pub fn top_bar_click(&mut self, pos: Point<f64, Logical>) -> bool {
        let Some(here) = self.here_at_hand() else {
            return false;
        };
        if self.top_bar_covered(here.display) {
            return false;
        }
        let (facts, reserve) = (self.top_bar_facts(), self.top_bar_reserve());
        let Some(click) = self.parts(&here, |p| {
            TopBar::click(&p.cx, &facts, p.paint, reserve, pos)
        }) else {
            return false;
        };
        let ssh = TopBarClick::Spot(crate::status::Spot::Ssh);
        if click != ssh && self.ssh_menu_close() {
            return true;
        }
        self.gestures.top_closed_menu = false;
        match click {
            TopBarClick::Left(target) => {
                if let Some(target) = target {
                    self.top_bar_open(target);
                }
            }
            TopBarClick::Notifications => {
                let open = !self.desk().shell.panel.is_open(PanelKind::Notifications);
                self.displays.desk_mut().shell.panel.settle(
                    PanelKind::Notifications,
                    open,
                    Instant::now(),
                    self.recognizer.config.spring_omega,
                );
                self.request_redraw();
            }
            TopBarClick::Tray => {
                self.panel_open_dot();
                self.request_redraw();
            }
            TopBarClick::Ongoing => {
                let open = !self.desk().shell.panel.is_open(PanelKind::Notifications);
                self.displays.desk_mut().shell.panel.settle(
                    PanelKind::Notifications,
                    open,
                    Instant::now(),
                    self.recognizer.config.spring_omega,
                );
                self.request_redraw();
            }
            TopBarClick::Monitor
                if self
                    .panel_tabs(PanelKind::Notifications)
                    .contains(&crate::panel::PageId::Monitor) =>
            {
                self.panel_open_tab(crate::panel::PageId::Monitor);
                self.request_redraw();
            }
            TopBarClick::Monitor => {
                self.gestures.top_zone = Some(TopZone::Right { x: pos.x });
                self.edge_outcome(None, subline_ipc::EdgeOutcome::Tap, 0.0, 0.0);
            }
            TopBarClick::Clipboard => {
                self.clipboard_toggle();
                self.request_redraw();
            }
            TopBarClick::Spot(crate::status::Spot::Clock)
                if self
                    .panel_tabs(PanelKind::Notifications)
                    .contains(&crate::panel::PageId::Calendar) =>
            {
                self.panel_open_tab(crate::panel::PageId::Calendar);
                self.request_redraw();
            }
            TopBarClick::Spot(crate::status::Spot::Ssh) => self.ssh_menu_toggle(here.display),
            TopBarClick::Spot(crate::status::Spot::Language) => self.languages_next(),
            TopBarClick::Spot(spot) => {
                use crate::{control_center::Detail, status::Spot};
                let detail = match spot {
                    Spot::Sound => Some(Detail::Sound),
                    Spot::Wifi => Some(Detail::Wifi),
                    Spot::Hotspot => Some(Detail::Hotspot),
                    Spot::Bluetooth => Some(Detail::Bluetooth),
                    Spot::Vpn => Some(Detail::Vpn),
                    Spot::Power => Some(Detail::Power),
                    Spot::Mark | Spot::Ssh | Spot::Language | Spot::Clock => None,
                };
                self.cc_open_at(detail);
                self.request_redraw();
            }
            TopBarClick::Edge(zone) => {
                self.gestures.top_zone = Some(zone);
                self.edge_outcome(None, subline_ipc::EdgeOutcome::Tap, 0.0, 0.0);
            }
        }
        true
    }

    /// The wheel over the sound's glyph turns the volume, a step for a notch: true if it was
    /// over it. The top bar is no surface a finger goes to, so the wheel asks here first.
    pub fn top_bar_wheel(&mut self, pos: Point<f64, Logical>, delta: Point<f64, Logical>) -> bool {
        let Some(here) = self.here_at_hand() else {
            return false;
        };
        if self.top_bar_covered(here.display) {
            return false;
        }
        let (facts, reserve) = (self.top_bar_facts(), self.top_bar_reserve());
        if self.parts(&here, |p| {
            TopBar::click(&p.cx, &facts, p.paint, reserve, pos)
        }) != Some(TopBarClick::Spot(crate::status::Spot::Sound))
        {
            return false;
        }
        let now = Instant::now();
        if delta.y != 0.0
            && !self
                .top_bar_wheeled
                .is_some_and(|at| now.duration_since(at) < WHEEL_STEP)
        {
            self.top_bar_wheeled = Some(now);
            self.volume_key(if delta.y < 0.0 {
                crate::input::DeviceKey::VolumeUp
            } else {
                crate::input::DeviceKey::VolumeDown
            });
        }
        true
    }

    /// The circle goes home, the cells to the overview and the grid's number a step further out
    /// to the whole grid; clicking the one whose view is up leaves it. Another grid's number or
    /// cells show that grid here.
    pub fn top_bar_open(&mut self, target: TopBarTarget) {
        let overview = self.desk().shell.view == View::Overview;
        let whole = overview && self.desk().shell.whole;
        match target {
            TopBarTarget::Home => self.perform(Action::Home),
            TopBarTarget::Other(grid) => self.show_grid(grid),
            TopBarTarget::Grid if whole => self.set_view(View::Cell),
            TopBarTarget::Grid if self.whole_stage() => self.set_whole(),
            TopBarTarget::Grid | TopBarTarget::Cells
                if overview && (!whole || self.overview_fits()) =>
            {
                self.set_view(View::Cell)
            }
            TopBarTarget::Grid | TopBarTarget::Cells => self.set_view(View::Overview),
        }
        tracing::debug!(?target, shell = ?self.desk().shell, "top bar click");
    }

    /// The grids on the left of display `i`'s top bar, and how many it had no room for.
    pub fn top_bar_grids(&self, i: usize) -> (Vec<subline_ipc::TopBarGrid>, usize) {
        let Some(here) = self.here(i).filter(|_| self.top_bar_reserve() > 0) else {
            return Default::default();
        };
        shown(
            &left(
                &here,
                self.grids.get(here.grid),
                &self.settings,
                &self.top_bar_facts(),
            ),
            here.viewport.loc.x,
        )
    }

    pub fn top_bar_target_at(&mut self, x: f64) -> Option<TopBarTarget> {
        let here = self.here_at_hand()?;
        let facts = self.top_bar_facts();
        self.parts(&here, |p| {
            let layout = TopBar::layout_measured(&p.cx, &facts, p.paint);
            TopBar::target_at(&p.cx, &layout, x)
        })
    }

    /// Within half a gap.
    pub fn top_bar_tile_at(&mut self, x: f64) -> Option<Tile> {
        TopBar::tile_at(&self.top_bar_layout_now()?, x)
    }

    pub fn top_bar_chip_at(&mut self, x: f64) -> bool {
        self.top_bar_layout_now()
            .is_some_and(|l| TopBar::chip_at(&l, x))
    }

    /// The chip shows on some display's top bar.
    pub fn top_bar_ongoing_shown(&self) -> bool {
        self.top_bar_reserve() > 0
            && self.settings.flag("top_bar.ongoing")
            && (0..self.displays.list.len()).any(|d| !self.top_bar_covered(d))
    }

    /// The chip on the top bar at hand, for IPC: what it reads (and "+N"), where it is.
    pub fn top_bar_ongoing_state(&mut self) -> Option<subline_ipc::ButtonRect> {
        let here = self.here_at_hand()?;
        if self.top_bar_reserve() == 0 || self.top_bar_covered(here.display) {
            return None;
        }
        let facts = self.top_bar_facts();
        let chip = facts.chip.clone()?;
        let r = self
            .parts(&here, |p| TopBar::layout_measured(&p.cx, &facts, p.paint))
            .chip?;
        let origin = here.viewport.loc;
        Some(subline_ipc::ButtonRect {
            name: match chip.more {
                0 => chip.text,
                n => format!("{} +{n}", chip.text),
            },
            rect: [r.loc.x - origin.x, r.loc.y - origin.y, r.size.w, r.size.h],
        })
    }

    pub fn top_bar_count_at(&mut self, x: f64) -> bool {
        self.top_bar_layout_now()
            .is_some_and(|l| TopBar::count_at(&l, x))
    }

    /// The dot after the count: the windows asking for attention first, then the tray.
    pub fn panel_open_dot(&mut self) {
        if self.attention.is_empty() {
            self.panel_open_tab(crate::panel::PageId::Tray);
        } else {
            self.panel_open_notifications();
        }
    }

    pub fn top_bar_ssh_at(&mut self, x: f64) -> bool {
        self.top_bar_layout_now()
            .is_some_and(|l| TopBar::ssh_at(&l, x))
    }

    /// The input language's mark on the top bar at hand, taken as wide as a finger needs.
    pub fn top_bar_language_at(&mut self, x: f64) -> bool {
        self.top_bar_layout_now()
            .is_some_and(|l| l.language.is_some_and(|r| wide_at(r, x)))
    }

    pub fn top_bar_tray_at(&mut self, x: f64) -> bool {
        self.top_bar_layout_now()
            .is_some_and(|l| TopBar::tray_at(&l, x))
    }

    /// The top bar of display `here`, as drawn.
    pub fn top_bar_elements<R>(
        &mut self,
        here: &Here,
        renderer: &mut R,
        scale: f64,
    ) -> Vec<ShellElement<R>>
    where
        R: crate::bake::Bake,
    {
        if self.top_bar_reserve() == 0 || self.top_bar_covered(here.display) {
            return Vec::new();
        }
        let facts = self.top_bar_facts();
        let panel = &self.displays.list[here.display].desk.shell.panel;
        let out = if panel.shown(PanelKind::Notifications) {
            panel.reveal(here.frame).min(1.0)
        } else {
            0.0
        };
        let desk = &self.displays.list[here.display].desk;
        let layout = self.grids.get(here.grid);
        let home_up = desk.shell.view == View::Home
            && !desk.empty.shown(crate::empty::applies(
                desk.shell.view,
                layout,
                self.empty_content(),
            ));
        self.parts(here, |p| {
            p.desk.top_bar.render(
                &p.cx,
                &mut crate::surfaces::draw!(p, renderer, scale),
                &facts,
                out,
                home_up,
            )
        })
    }
}
