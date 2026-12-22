//! Moves shown: a small map of the grid for a moment after the cell or grid changes, its lit
//! cell where the screen is; the grid left fading under the grid come to; the edge lit when a
//! move finds no cell beyond.

use std::time::{Duration, Instant};

use smithay::{
    desktop::Window,
    utils::{Logical, Point, Rectangle, Size},
};

use subline_ipc::View;

use crate::look::{Role, role};
use crate::theme::{SPACE_L, SPACE_S};
use crate::{
    bsp::Dir,
    feedback::Cue,
    look::pal,
    motion::{Motion, SETTLED, SETTLED_PX, Slide},
    render::ShellElement,
    state::Subline,
    surfaces::Here,
    surfaces::{Cx, Draw},
    tile::TileLayout,
};

const CELL_W: f64 = 34.0;
const CELL_GAP: i32 = 5;
const NUMBER_W: i32 = 26;
const RADIUS: i32 = 14;
const CELL_RADIUS: i32 = 3;
const NUMBER_FONT: f32 = 22.0;
/// The map's bottom, down the work area.
const DOWN: f64 = 0.82;
/// How far a map of another grid comes in from.
const SIDE: f64 = 14.0;
/// The grid come to grows from this when its number is later, shrinks from its inverse.
const LEAN: f64 = 0.94;

/// What a change of cell or grid looked like.
type Seen = (usize, usize, (usize, usize));

#[derive(Debug, Default)]
pub struct MoveMap {
    seen: Option<Seen>,
    presence: Slide,
    side: Slide,
    /// When the screen came to rest, while shown.
    rest: Option<Instant>,
    woken: Option<Instant>,
    /// Times it came up.
    pub shows: u64,
}

/// The map as drawn: the grid, its rows and columns, where the lit cell is (in cells, from the
/// top left), the panel, the cells' squares and how much of it shows.
#[derive(Debug, Clone, PartialEq)]
pub struct MapView {
    pub grid: usize,
    pub shape: (usize, usize),
    pub lit: (f64, f64),
    pub rect: Rectangle<i32, Logical>,
    pub number: Rectangle<i32, Logical>,
    pub cells: Vec<Rectangle<i32, Logical>>,
    pub cell: Size<i32, Logical>,
    pub alpha: f64,
}

/// What a display's map is told each tick.
pub struct Now<'a> {
    pub grid: usize,
    pub layout: &'a TileLayout,
    pub motion: &'a (Motion, Motion),
    /// It may show: on, not in the overview or under a modal.
    pub allowed: bool,
    pub hold: Duration,
    pub omega: f64,
}

impl MoveMap {
    /// Shows for a change of cell or grid, or while a finger holds the screen between cells;
    /// goes `hold` after the screen came to rest. When to be woken to go, if it waits.
    pub fn tick(&mut self, now: Instant, n: Now) -> Option<Instant> {
        let shape = n.layout.grid();
        let key = (n.grid, n.layout.current_cell(), shape);
        let last = self.seen.replace(key);
        if !n.allowed {
            *self = Self {
                seen: self.seen,
                shows: self.shows,
                ..Self::default()
            };
            return None;
        }
        let held =
            matches!(n.motion.0, Motion::Drag { .. }) || matches!(n.motion.1, Motion::Drag { .. });
        let changed = last.is_some_and(|l| l != key);
        if changed || held {
            if self.presence.target < 0.5 {
                self.shows += 1;
                self.presence.aim(1.0, now, n.omega);
            }
            self.rest = None;
        }
        if let Some(l) = last.filter(|l| l.0 != n.grid && !crate::motion::reduced()) {
            let from = if n.grid > l.0 { SIDE } else { -SIDE };
            self.side = Slide {
                target: 0.0,
                motion: Motion::Drag {
                    offset: from + self.side.value(now),
                },
            };
            self.side.motion.release(0.0, now, n.omega);
        }
        let mut wake = None;
        if self.presence.target > 0.5 {
            let moving = n.motion.0.is_moving() || n.motion.1.is_moving();
            if moving {
                self.rest = None;
            } else {
                let end = *self.rest.get_or_insert(now) + n.hold;
                if now >= end {
                    self.presence.aim(0.0, now, n.omega);
                } else if self.woken != Some(end) {
                    self.woken = Some(end);
                    wake = Some(end);
                }
            }
        }
        self.presence.settled(now, SETTLED);
        self.side.settled(now, SETTLED_PX);
        wake
    }

    pub fn animating(&self) -> bool {
        self.presence.motion.is_moving() || self.side.motion.is_moving()
    }

    /// Where it is drawn on a display with `viewport` and `area` for windows, the screen off
    /// its rest by `motion`; none while it does not show.
    pub fn view(
        &self,
        now: Instant,
        grid: usize,
        layout: &TileLayout,
        motion: &(Motion, Motion),
        viewport: Rectangle<i32, Logical>,
        area: Rectangle<i32, Logical>,
    ) -> Option<MapView> {
        let alpha = self.presence.value(now).clamp(0.0, 1.0);
        let (rows, columns) = layout.grid();
        if alpha < 0.01 {
            return None;
        }
        let aspect = viewport.size.w as f64 / viewport.size.h.max(1) as f64;
        let cell = Size::from((
            CELL_W.round() as i32,
            (CELL_W / aspect).round().max(4.0) as i32,
        ));
        let map_w = columns as i32 * cell.w + (columns as i32 - 1) * CELL_GAP;
        let map_h = rows as i32 * cell.h + (rows as i32 - 1) * CELL_GAP;
        let size = Size::from((
            2 * SPACE_L + NUMBER_W + SPACE_S + map_w,
            2 * SPACE_L + map_h.max(30),
        ));
        let side = self.side.value(now).round() as i32;
        let loc = Point::from((
            area.loc.x + (area.size.w - size.w) / 2,
            area.loc.y + (area.size.h as f64 * DOWN).round() as i32 - size.h,
        ));
        let top = loc.y + (size.h - map_h) / 2;
        let left = loc.x + SPACE_L + NUMBER_W + SPACE_S + side;
        let cells = (0..rows * columns)
            .map(|i| {
                Rectangle::new(
                    (
                        left + (i % columns) as i32 * (cell.w + CELL_GAP),
                        top + (i / columns) as i32 * (cell.h + CELL_GAP),
                    )
                        .into(),
                    cell,
                )
            })
            .collect();
        let (r, c) = layout.cell_of(layout.current_cell());
        let dx = motion.0.value(now) / viewport.size.w.max(1) as f64;
        let dy = motion.1.value(now) / viewport.size.h.max(1) as f64;
        let lit = (
            (c as f64 - dx).clamp(0.0, columns as f64 - 1.0),
            (r as f64 - dy).clamp(0.0, rows as f64 - 1.0),
        );
        let number = Rectangle::new(
            (loc.x + SPACE_L + side, loc.y + (size.h - 30) / 2).into(),
            (NUMBER_W, 30).into(),
        );
        Some(MapView {
            grid,
            shape: (rows, columns),
            lit,
            rect: Rectangle::new(loc, size),
            number,
            cells,
            cell,
            alpha,
        })
    }

    pub fn render<R>(
        &self,
        cx: &Cx,
        draw: &mut Draw<R>,
        motion: &(Motion, Motion),
    ) -> Vec<ShellElement<R>>
    where
        R: crate::bake::Bake,
    {
        let Some(view) = self.view(
            cx.frame,
            cx.grid,
            cx.layout,
            motion,
            cx.viewport,
            cx.work_area(),
        ) else {
            return Vec::new();
        };
        let Draw {
            renderer,
            paint,
            scale,
            ..
        } = draw;
        let (renderer, scale) = (&mut **renderer, *scale);
        let alpha = view.alpha as f32;
        let mut elements = Vec::new();
        let label = paint.block(
            &(view.grid + 1).to_string(),
            NUMBER_FONT,
            pal().white,
            scale,
            crate::text::Block {
                width: 0,
                lines: 1,
                bold: true,
            },
        );
        elements.extend(label.shell(renderer, label.centered_in(view.number), scale, alpha));
        let [r, g, b] = cx.settings.accent();
        let first = view.cells[0].loc;
        let step = (view.cell.w + CELL_GAP, view.cell.h + CELL_GAP);
        let lit = Point::from((
            first.x + (view.lit.0 * step.0 as f64).round() as i32,
            first.y + (view.lit.1 * step.1 as f64).round() as i32,
        ));
        // The screen: a frame round the cell it is on, over the tiles.
        let ring = Size::from((view.cell.w + 2 * FRAME, view.cell.h + 2 * FRAME));
        elements.extend(
            paint
                .ring(ring, CELL_RADIUS + FRAME, FRAME, [r, g, b, 255], scale)
                .shell(renderer, lit - Point::from((FRAME, FRAME)), scale, alpha),
        );
        for (i, rect) in view.cells.iter().enumerate() {
            for tile in tiles_in(&**cx.layout, i, *rect) {
                elements.extend(
                    paint
                        .rounded(tile.size, CELL_RADIUS.min(2), role(Role::MovesUsed), scale)
                        .shell(renderer, tile.loc, scale, alpha),
                );
            }
            elements.extend(
                paint
                    .rounded(rect.size, CELL_RADIUS, role(Role::MovesIdle), scale)
                    .shell(renderer, rect.loc, scale, alpha),
            );
        }
        elements.extend(
            paint
                .rounded(view.rect.size, RADIUS, role(Role::MovesBg), scale)
                .shell(renderer, view.rect.loc, scale, alpha),
        );
        elements
    }
}

/// The frame of the cell the screen is on.
const FRAME: i32 = 2;

/// The lit edge's depth into the screen, in bands that fade inwards.
const GLOW_BANDS: i32 = 7;
const GLOW_BAND: i32 = 4;
/// A move with nowhere to go nudges the cells this share of the screen towards it.
const BUMP: f64 = 0.025;

/// The edge a move found no cell beyond, lit and fading.
#[derive(Debug)]
pub struct Blocked {
    pub dir: Dir,
    glow: Slide,
}

impl Blocked {
    fn new(dir: Dir, now: Instant, omega: f64) -> Self {
        let mut glow = Slide::at(1.0);
        glow.aim(0.0, now, omega);
        Self { dir, glow }
    }

    pub fn render<R>(&self, cx: &Cx, draw: &mut Draw<R>) -> Vec<ShellElement<R>>
    where
        R: crate::bake::Bake,
    {
        let lit = self.glow.value(cx.frame).clamp(0.0, 1.0);
        if lit < 0.01 {
            return Vec::new();
        }
        let Draw {
            renderer,
            paint,
            scale,
            ..
        } = draw;
        let (renderer, scale) = (&mut **renderer, *scale);
        let [r, g, b] = cx.settings.accent();
        // The work area's edges: the top bar and the keyboard are drawn over this surface.
        let view = cx.work_area();
        let (x0, y0, x1, y1) = (
            view.loc.x,
            view.loc.y,
            view.loc.x + view.size.w,
            view.loc.y + view.size.h,
        );
        (0..GLOW_BANDS)
            .filter_map(|i| {
                let d = i * GLOW_BAND;
                let rect: Rectangle<i32, Logical> = match self.dir {
                    Dir::Left => {
                        Rectangle::new((x0 + d, y0).into(), (GLOW_BAND, view.size.h).into())
                    }
                    Dir::Right => Rectangle::new(
                        (x1 - d - GLOW_BAND, y0).into(),
                        (GLOW_BAND, view.size.h).into(),
                    ),
                    Dir::Up => Rectangle::new((x0, y0 + d).into(), (view.size.w, GLOW_BAND).into()),
                    Dir::Down => Rectangle::new(
                        (x0, y1 - d - GLOW_BAND).into(),
                        (view.size.w, GLOW_BAND).into(),
                    ),
                };
                let fade = 1.0 - i as f64 / GLOW_BANDS as f64;
                paint.rounded(rect.size, 0, [r, g, b, 255], scale).shell(
                    renderer,
                    rect.loc,
                    scale,
                    (lit * 0.6 * fade * fade) as f32,
                )
            })
            .collect()
    }
}

/// Cell `i`'s tiles as they lie, drawn within `rect` (a pixel in from its edge, a pixel apart).
pub fn tiles_in<W: PartialEq + Clone>(
    layout: &crate::layout::Layout<W>,
    i: usize,
    rect: Rectangle<i32, Logical>,
) -> Vec<Rectangle<i32, Logical>> {
    let Some(cell) = layout.cells().get(i) else {
        return Vec::new();
    };
    let tiles = layout.tile_parts(cell);
    // The tiles' parts fill what they divide: their extent is its size.
    let (cw, ch) = tiles
        .iter()
        .fold((1, 1), |(w, h), t| (w.max(t.x + t.w), h.max(t.y + t.h)));
    let inner = Rectangle::<i32, Logical>::new(
        (rect.loc.x + 2, rect.loc.y + 2).into(),
        (rect.size.w - 4, rect.size.h - 4).into(),
    );
    let x = |v: i32| inner.loc.x + (v as f64 * inner.size.w as f64 / cw as f64).round() as i32;
    let y = |v: i32| inner.loc.y + (v as f64 * inner.size.h as f64 / ch as f64).round() as i32;
    tiles
        .iter()
        .map(|t| {
            let (x0, y0, x1, y1) = (x(t.x), y(t.y), x(t.x + t.w), y(t.y + t.h));
            Rectangle::new(
                (x0 + 1, y0 + 1).into(),
                ((x1 - x0 - 2).max(1), (y1 - y0 - 2).max(1)).into(),
            )
        })
        .collect()
}

/// The grid a display left, still drawn where it was while the grid come to comes in over it.
#[derive(Debug)]
pub struct GridFade {
    /// Each window of the grid left and where its surface was in the space.
    pub left: Vec<(Window, Point<f64, Logical>)>,
    /// Towards a later grid.
    pub forward: bool,
    progress: Slide,
}

impl GridFade {
    pub fn new(
        left: Vec<(Window, Point<f64, Logical>)>,
        forward: bool,
        now: Instant,
        omega: f64,
    ) -> Self {
        let mut progress = Slide::at(0.0);
        progress.aim(1.0, now, omega);
        Self {
            left,
            forward,
            progress,
        }
    }

    /// 0 at the start, 1 when the grid come to is all there is.
    pub fn progress(&self, now: Instant) -> f64 {
        self.progress.value(now).clamp(0.0, 1.0)
    }

    /// How big the grid come to is drawn: from a little smaller (or larger) to its size; the
    /// same throughout while motion is reduced.
    pub fn lean(&self, now: Instant) -> f64 {
        if crate::motion::reduced() {
            return 1.0;
        }
        let from = if self.forward { LEAN } else { 1.0 / LEAN };
        from + (1.0 - from) * self.progress(now)
    }

    /// Whether it is over.
    pub fn tick(&mut self, now: Instant) -> bool {
        self.progress.settled(now, SETTLED)
    }
}

impl Subline {
    /// Display `here`'s map and fade along to `now`.
    pub fn moves_tick(&mut self, here: &Here, now: Instant) {
        let on = self.settings.flag("moves.map") && self.modal().is_none();
        let hold = Duration::from_millis(self.settings.number("moves.map_ms").round() as u64);
        let omega = self.recognizer.config.spring_omega;
        let Subline {
            displays, grids, ..
        } = self;
        let desk = &mut *displays.list[here.display].desk;
        let layout = grids.get(here.grid);
        let moves = &mut desk.moves;
        moves.overview =
            desk.shell.view == View::Overview || (moves.overview && desk.scene.camera.is_moving());
        let allowed = on && !moves.overview;
        let wake = desk.moves.map.tick(
            now,
            Now {
                grid: here.grid,
                layout,
                motion: &desk.scene.motion,
                allowed,
                hold,
                omega,
            },
        );
        if desk.moves.fade.as_mut().is_some_and(|f| f.tick(now)) {
            desk.moves.fade = None;
        }
        if desk
            .moves
            .blocked
            .as_mut()
            .is_some_and(|b| b.glow.settled(now, SETTLED))
        {
            desk.moves.blocked = None;
        }
        if let Some(at) = wake {
            self.wake_at(at);
        }
    }

    pub fn move_map_state(&self, i: usize) -> Option<subline_ipc::MoveMap> {
        let here = self.here(i)?;
        let desk = &self.displays.list[i].desk;
        let view = desk.moves.map.view(
            self.frame,
            here.grid,
            self.grids.get(here.grid),
            &desk.scene.motion,
            here.viewport,
            here.work_area(),
        )?;
        let rect = view.rect;
        Some(subline_ipc::MoveMap {
            number: view.grid + 1,
            rows: view.shape.0,
            columns: view.shape.1,
            lit: [
                (view.lit.0 * 1000.0).round() as i32,
                (view.lit.1 * 1000.0).round() as i32,
            ],
            rect: [
                rect.loc.x - here.viewport.loc.x,
                rect.loc.y - here.viewport.loc.y,
                rect.size.w,
                rect.size.h,
            ],
            alpha: (view.alpha * 1000.0).round() as u32,
        })
    }

    /// The display at hand's windows as they are drawn now, to fade out under another grid; none
    /// where its grid changes at once.
    pub fn moves_leaving(&self) -> Option<Vec<(Window, Point<f64, Logical>)>> {
        let desk = self.desk();
        if !self.settings.flag("moves.grid_fade")
            || desk.shell.view == View::Overview
            // Told by the last frame, which may have been the one it came to rest in.
            || (desk.moves.overview && desk.scene.camera.is_moving())
        {
            return None;
        }
        let view = self.viewport()?;
        let left = desk
            .scene
            .cells
            .iter()
            .filter_map(|(w, _)| {
                let g = self.space.element_geometry(w)?;
                g.overlaps(view)
                    .then(|| (w.clone(), (g.loc - w.geometry().loc).to_f64()))
            })
            .collect();
        Some(left)
    }

    /// The cell at hand has none beyond it towards `dir`: a tick, the edge lit (`moves.edge_glow`)
    /// and, for a move no finger is pushing (`bump`), the cells nudged that way and back.
    pub fn move_blocked(&mut self, dir: Dir, bump: bool) {
        tracing::debug!(?dir, bump, "move blocked");
        self.cue(Cue::Tick);
        let (now, omega) = (Instant::now(), self.recognizer.config.spring_omega);
        let glow = self.settings.flag("moves.edge_glow");
        let moves = &mut self.desk_mut().moves;
        moves.blocks += 1;
        if glow {
            moves.blocked = Some(Blocked::new(dir, now, omega / 2.0));
        }
        if bump && !crate::motion::reduced() {
            let (axis, towards) = crate::gesture::axis_of(dir);
            // Critically damped from rest, a spring thrown at v peaks at v / (omega e).
            let velocity =
                -(towards as f64) * BUMP * self.extent(axis) * omega * std::f64::consts::E;
            self.motion_mut(axis)
                .release_damped(velocity, now, omega, 1.0);
        }
        self.request_redraw();
    }

    /// Focus goes to the tile or cell towards `dir`, or the move finds no cell there.
    pub fn focus_towards(&mut self, dir: Dir) -> bool {
        let moved = self.layout_mut().focus(dir);
        if !moved {
            self.move_blocked(dir, true);
        }
        moved
    }

    /// The display at hand came from grid `from` to the grid it shows: what it left fades out.
    pub fn moves_fade(&mut self, left: Vec<(Window, Point<f64, Logical>)>, from: usize) {
        let forward = self.grid_at_hand() > from;
        let (now, omega) = (Instant::now(), self.recognizer.config.spring_omega);
        let moves = &mut self.desk_mut().moves;
        moves.fade = Some(GridFade::new(left, forward, now, omega));
        moves.fades += 1;
        self.request_redraw();
    }
}

/// A display's moves shown.
#[derive(Debug, Default)]
pub struct Moves {
    pub map: MoveMap,
    pub fade: Option<GridFade>,
    /// Times a grid faded in.
    pub fades: u64,
    /// The camera draws back for a move.
    pub dipping: bool,
    /// Times the camera began to draw back.
    pub dips: u64,
    pub blocked: Option<Blocked>,
    /// Times a move found no cell beyond.
    pub blocks: u64,
    /// In the overview, or on the way out of it.
    overview: bool,
}

impl Moves {
    pub fn animating(&self) -> bool {
        self.map.animating() || self.fade.is_some() || self.blocked.is_some()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn grid() -> TileLayout {
        let mut layout = TileLayout::default();
        layout.set_grid(3, 3);
        layout
    }

    #[test]
    fn a_cells_tiles_are_drawn_as_they_lie_within_it() {
        let mut layout: crate::layout::Layout<u32> = Default::default();
        layout.set_grid(3, 3);
        let at = layout.current_cell();
        layout.add_window(1);
        layout.add_window(2);
        layout.arrange(1600, 1000, crate::layout::bsp::Rect::new(0, 0, 1600, 1000));
        let cell = Rectangle::new((100, 50).into(), (34, 21).into());
        let tiles = tiles_in(&layout, at, cell);
        assert_eq!(tiles.len(), 2);
        let inside = |t: &Rectangle<i32, Logical>| {
            t.loc.x >= 102 && t.loc.y >= 52 && t.loc.x + t.size.w <= 132 && t.loc.y + t.size.h <= 69
        };
        assert!(tiles.iter().all(inside), "{tiles:?}");
        assert!(
            tiles[0].loc.x + tiles[0].size.w < tiles[1].loc.x,
            "side by side, apart: {tiles:?}"
        );
        assert!(
            tiles.iter().all(|t| t.size.h >= 13),
            "each the cell's height: {tiles:?}"
        );
        assert!(tiles_in(&layout, at + 1, cell).is_empty());
    }

    fn now<'a>(layout: &'a TileLayout, motion: &'a (Motion, Motion), grid: usize) -> Now<'a> {
        Now {
            grid,
            layout,
            motion,
            allowed: true,
            hold: Duration::from_millis(700),
            omega: 20.0,
        }
    }

    #[test]
    fn a_change_of_cell_brings_it_up_and_rest_sends_it_away() {
        let layout = grid();
        let still = (Motion::Still, Motion::Still);
        let mut map = MoveMap::default();
        let t = Instant::now();
        assert_eq!(
            map.tick(t, now(&layout, &still, 0)),
            None,
            "the first look is not a move"
        );
        assert_eq!(map.shows, 0);
        let mut moved = grid();
        moved.go_to_cell(5);
        let wake = map.tick(t, now(&moved, &still, 0));
        assert_eq!(map.shows, 1);
        assert_eq!(wake, Some(t + Duration::from_millis(700)), "woken to go");
        let later = t + Duration::from_millis(800);
        map.tick(later, now(&moved, &still, 0));
        assert!(
            map.presence.target < 0.5,
            "gone after it rested long enough"
        );
    }

    #[test]
    fn its_lit_cell_is_where_the_screen_is() {
        let mut layout = grid();
        layout.go_to_cell(5);
        let view = Rectangle::from_size((1000, 600).into());
        let mut map = MoveMap::default();
        let t = Instant::now();
        map.presence = Slide::at(1.0);
        let half = (Motion::Drag { offset: 500.0 }, Motion::Still);
        let v = map.view(t, 0, &layout, &half, view, view).unwrap();
        assert_eq!(v.lit, (1.5, 1.0), "half way back to the middle");
        let past = (Motion::Drag { offset: -900.0 }, Motion::Still);
        assert_eq!(
            map.view(t, 0, &layout, &past, view, view).unwrap().lit,
            (2.0, 1.0),
            "not past the grid's edge"
        );
        assert_eq!(v.cells.len(), 9);
        assert!(v.rect.loc.y + v.rect.size.h <= 492, "its bottom 82% down");
    }

    #[test]
    fn a_fade_leans_in_from_the_side_its_number_is_on() {
        let t = Instant::now();
        let forward = GridFade::new(Vec::new(), true, t, 20.0);
        assert!((forward.lean(t) - LEAN).abs() < 1e-6 && forward.progress(t) < 1e-6);
        let back = GridFade::new(Vec::new(), false, t, 20.0);
        assert!(back.lean(t) > 1.0);
        assert!((back.lean(t + Duration::from_secs(2)) - 1.0).abs() < 1e-3);
    }
}
