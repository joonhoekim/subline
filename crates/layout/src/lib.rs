//! The window model: a grid of screen-sized cells in rows and columns, each tiled as binary
//! splits, and the form a session saves it in. Generic over the window, it knows no compositor
//! and no backend.

pub mod arrangement;
pub mod bsp;
pub mod cell_at;
pub mod main_tiles;
pub mod preset;
pub mod session;
pub mod tiling;

use subline_grid::Grid;

use crate::{
    bsp::{Dir, Rect},
    main_tiles::Spot,
};
pub use crate::{
    cell_at::CellAt,
    main_tiles::{MainNew, MainRule, MainSide},
    tiling::{TileMode, TileShape, Tiling},
};

/// How the cells of a grid split their tiles, from the settings.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Policy {
    /// The way of the cells that were not given one of their own.
    pub mode: TileMode,
    pub main: MainRule,
    /// The main tile's share in a cell that has had none yet.
    pub main_share: f64,
}

/// The space kept clear around tiles, in px.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Gaps {
    /// Between two tiles.
    pub tile: i32,
    /// Between a tile and the edge of what the cell's tiles are given.
    pub edge: i32,
}

impl Gaps {
    /// What a tile gives up of the gap to the tile before it, and to the one after.
    fn halves(self) -> (i32, i32) {
        (self.tile / 2, self.tile - self.tile / 2)
    }
}

impl Default for Policy {
    fn default() -> Self {
        Self {
            mode: TileMode::default(),
            main: MainRule::default(),
            main_share: 2.0 / 3.0,
        }
    }
}

/// A grid cell: its tiles, and their windows in the tiles' order. `maximized`: the focused tile
/// fills the cell, the others behind it.
#[derive(Debug)]
pub struct Cell<W> {
    windows: Vec<W>,
    active: usize,
    tiles: Tiling<W>,
    maximized: bool,
    /// Its way of splitting was chosen for it: it no longer follows the policy's.
    own_mode: bool,
    /// The main tile's share since the cell first had one; kept while it is empty or split
    /// another way.
    main_share: Option<f64>,
    /// Which laying out of its tiles this is.
    revision: u64,
}

/// A number no laying out of any cell has had.
fn next_revision() -> u64 {
    static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
}

impl<W> Cell<W> {
    fn new(policy: Policy) -> Self {
        Self {
            windows: Vec::new(),
            active: 0,
            tiles: Tiling::empty(policy.mode, policy.main_share, policy.main),
            maximized: false,
            own_mode: false,
            main_share: None,
            revision: next_revision(),
        }
    }
}

impl<W> Cell<W> {
    pub fn windows(&self) -> &[W] {
        &self.windows
    }

    pub fn active_tile(&self) -> usize {
        self.active
    }

    pub fn active_window(&self) -> Option<&W> {
        self.windows.get(self.active)
    }

    pub fn tiles(&self) -> &Tiling<W> {
        &self.tiles
    }

    pub fn maximized(&self) -> bool {
        self.maximized
    }

    pub fn mode(&self) -> TileMode {
        self.tiles.mode()
    }

    /// Another number whenever its tiles are added, taken out, moved among themselves or split
    /// another way, and one no other cell of any grid has: what was told of the tiles' splits
    /// under one number says nothing under another. A share changing leaves it, and so does a
    /// window taking another's tile as it is, and the policy's side for the main tile, which
    /// turns the first share into the rest's: whoever changes that lets lines go first.
    pub fn revision(&self) -> u64 {
        self.revision
    }

    /// The way of splitting chosen for this cell, if one was.
    pub fn own_mode(&self) -> Option<TileMode> {
        self.own_mode.then(|| self.tiles.mode())
    }

    /// Focus moving to another tile lets a maximized one go.
    fn set_active(&mut self, index: usize) {
        if index != self.active {
            self.maximized = false;
        }
        self.active = index;
    }

    /// Each tile's rectangle in `area`, the maximized one filling it.
    fn tile_rects(&self, area: Rect) -> Vec<Rect> {
        let mut rects = self.tiles.rects(area);
        if self.maximized
            && let Some(r) = rects.get_mut(self.active)
        {
            *r = area;
        }
        rects
    }
}

impl<W: Clone> Cell<W> {
    fn without(&self, floating: impl Fn(&W) -> bool) -> Option<Tiling<W>> {
        let mut tiles = None;
        for (i, w) in self.windows.iter().enumerate().rev() {
            if floating(w) {
                tiles.get_or_insert_with(|| self.tiles.clone()).remove(i);
            }
        }
        tiles
    }

    fn sync(&mut self) {
        self.windows = self.tiles.leaves().into_iter().cloned().collect();
        self.revision = next_revision();
        self.remember_share();
        self.active = self.active.min(self.windows.len().saturating_sub(1));
    }

    /// The focused tile shares its place with `window`, which takes the focus.
    fn tile_add(&mut self, window: W) {
        self.maximized = false;
        self.active = self.tiles.add(self.active, window);
        self.sync();
    }

    /// A cell that has a main tile keeps the share it has.
    fn remember_share(&mut self) {
        if !self.windows.is_empty()
            && let Some(share) = self.tiles.main_share()
        {
            self.main_share = Some(share);
        }
    }

    /// The same tiles split the `mode` way; the focus stays on its window.
    fn set_mode(&mut self, mode: TileMode, policy: Policy) -> bool {
        if self.tiles.mode() == mode {
            return false;
        }
        let share = self.main_share.unwrap_or(policy.main_share);
        let tiles = std::mem::take(&mut self.tiles);
        (self.tiles, self.active) = tiles.into_mode(mode, self.active, share, policy.main);
        self.maximized = false;
        self.sync();
        true
    }

    fn tile_remove(&mut self, index: usize) -> Option<W> {
        let (window, heir) = self.tiles.remove(index)?;
        if index == self.active {
            self.maximized = false;
            self.active = heir;
        } else if index < self.active {
            self.active -= 1;
        }
        self.sync();
        Some(window)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Placement {
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
    /// The whole grid cell, which moves apart as one when the overview spreads the cells.
    pub cell: Rect,
}

impl Placement {
    #[inline]
    pub fn rect(&self) -> Rect {
        Rect::new(self.x, self.y, self.width, self.height)
    }
}

/// Where a window is put by hand: trading places with a tile, beside one on a side, sharing one
/// as a new window would, or into a cell.
#[derive(Debug, Clone, PartialEq)]
pub enum Landing<W> {
    Swap(W),
    Beside(W, Dir),
    Share(W),
    Into(usize),
    /// This place among the tiles of a cell in their order, those from there on moving back;
    /// counted without the window itself if it is in that cell.
    At {
        cell: usize,
        index: usize,
    },
}

/// Where on a tile something is held over it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Zone {
    Middle,
    Side(Dir),
}

/// A grid's arrangement of windows: screen-sized cells in rows and columns, numbered row by
/// row, each holding tiles.
#[derive(Debug)]
pub struct Layout<W> {
    cells: Vec<Cell<W>>,
    active: usize,
    rows: usize,
    columns: usize,
    /// A cell's size as last laid out, for finding the tiles beside each other.
    cell: (i32, i32),
    gaps: Gaps,
    policy: Policy,
}

impl<W> Default for Layout<W> {
    fn default() -> Self {
        Self {
            cells: vec![Cell::new(Policy::default())],
            active: 0,
            rows: 1,
            columns: 1,
            cell: (1600, 1000),
            gaps: Gaps::default(),
            policy: Policy::default(),
        }
    }
}

/// A tile's share of its split steps through these.
const SHARES: [f64; 3] = [1.0 / 3.0, 1.0 / 2.0, 2.0 / 3.0];

impl<W: PartialEq + Clone> Layout<W> {
    pub fn cells(&self) -> &[Cell<W>] {
        &self.cells
    }

    pub fn current_cell(&self) -> usize {
        self.active
    }

    /// Rows and columns.
    pub fn grid(&self) -> (usize, usize) {
        (self.rows, self.columns)
    }

    /// Row and column of cell `index`.
    pub fn cell_of(&self, index: usize) -> (usize, usize) {
        Grid::from(self.grid()).cell_of(index)
    }

    /// What a cell's tiles divide among them: the cell less the gap at its edge, and half a
    /// gap between tiles further out all round, which every tile gives back (`shown`). The
    /// tiles' parts meet edge to edge, a gap or none: the tiles beside each other, the lines
    /// between them and their shares are told from these.
    fn cell_area(&self) -> Rect {
        let (near, far) = self.gaps.halves();
        let (w, h) = self.cell;
        let (edge_x, edge_y) = (self.gaps.edge.min(w / 4), self.gaps.edge.min(h / 4));
        Rect {
            x: edge_x - near,
            y: edge_y - near,
            w: w - 2 * edge_x + near + far,
            h: h - 2 * edge_y + near + far,
        }
    }

    /// A tile's part of the cell as it shows: less half the gap between tiles on each side, and
    /// no more than a quarter of its length, so a small tile keeps most of itself.
    fn shown(&self, part: Rect) -> Rect {
        let (near, far) = self.gaps.halves();
        // A part at the cell's edge reaches past it by what it was to give back there: that
        // much it has given already, and the quarter is of what is left of it.
        let (cw, ch) = self.cell;
        // A part wholly past the cell (a tile smaller than what it was to give back) keeps a
        // pixel at the edge.
        let within = |from: i32, length: i32, cell: i32| {
            let start = from.clamp(0, (cell - 1).max(0));
            (
                start,
                (from + length).clamp((start + length.min(1)).min(cell), cell),
            )
        };
        let (x0, x1) = within(part.x, part.w, cw);
        let (y0, y1) = within(part.y, part.h, ch);
        let (near_x, far_x) = (
            (near - (x0 - part.x)).max(0),
            (far - (part.x + part.w - x1)).max(0),
        );
        let (near_y, far_y) = (
            (near - (y0 - part.y)).max(0),
            (far - (part.y + part.h - y1)).max(0),
        );
        let part = Rect {
            x: x0,
            y: y0,
            w: x1 - x0,
            h: y1 - y0,
        };
        let (left, right) = (near_x.min(part.w / 4), far_x.min(part.w / 4));
        let (top, bottom) = (near_y.min(part.h / 4), far_y.min(part.h / 4));
        Rect {
            x: part.x + left,
            y: part.y + top,
            w: part.w - left - right,
            h: part.h - top - bottom,
        }
    }

    pub fn gaps(&self) -> Gaps {
        self.gaps
    }

    /// The gaps the next layout leaves.
    pub fn set_gaps(&mut self, gaps: Gaps) -> bool {
        let gaps = Gaps {
            tile: gaps.tile.max(0),
            edge: gaps.edge.max(0),
        };
        std::mem::replace(&mut self.gaps, gaps) != gaps
    }

    pub fn policy(&self) -> Policy {
        self.policy
    }

    /// The cells that follow the policy are split its way; those with a main tile take its rule.
    pub fn set_policy(&mut self, policy: Policy) -> bool {
        if policy == self.policy {
            return false;
        }
        self.policy = policy;
        for cell in &mut self.cells {
            cell.tiles.set_main_rule(policy.main);
            if !cell.own_mode {
                cell.set_mode(policy.mode, policy);
            }
            if cell.windows.is_empty() && cell.main_share.is_none() {
                cell.tiles = Tiling::empty(cell.tiles.mode(), policy.main_share, policy.main);
            }
        }
        true
    }

    /// The current cell is split the next way: its own way, unless that is the policy's, which
    /// it then follows again.
    pub fn cycle_tile_mode(&mut self) -> TileMode {
        let mode = self.cells[self.active].mode().next();
        self.set_cell_mode(self.active, (mode != self.policy.mode).then_some(mode));
        mode
    }

    /// Cell `index` split `mode`'s way as its own, or following the policy again.
    pub fn set_cell_mode(&mut self, index: usize, mode: Option<TileMode>) -> bool {
        let policy = self.policy;
        let Some(cell) = self.cells.get_mut(index) else {
            return false;
        };
        cell.own_mode = mode.is_some();
        cell.set_mode(mode.unwrap_or(policy.mode), policy)
    }

    /// The cell `dx` columns and `dy` rows from the current one, if there is one.
    pub fn cell_beside(&self, dx: isize, dy: isize) -> Option<usize> {
        Grid::from(self.grid()).beside(self.active, dx, dy)
    }

    fn cell_towards(&self, dir: Dir) -> Option<usize> {
        let (dx, dy) = dir.delta();
        self.cell_beside(dx, dy)
    }

    /// Each cell keeps its place relative to the middle if it is still there; the others go into
    /// the nearest one kept, after what is there.
    pub fn set_grid(&mut self, rows: usize, columns: usize) {
        let (rows, columns) = (rows.max(1), columns.max(1));
        if (rows, columns) == self.grid() {
            return;
        }
        let before = Grid::from(self.grid());
        let focused = self.active_window().cloned();
        let target = |i: usize| Grid::new(rows, columns).cell_from(i, Some(before));
        let policy = self.policy;
        let mut cells: Vec<Cell<W>> = (0..rows * columns).map(|_| Cell::new(policy)).collect();
        // The cells that keep their place go first, with their own ways of splitting; the
        // others' windows join them.
        let stays = |i: usize| before.cell_from(target(i), Some(Grid::new(rows, columns))) == i;
        let (staying, leaving): (Vec<_>, Vec<_>) = std::mem::take(&mut self.cells)
            .into_iter()
            .enumerate()
            .partition(|(i, _)| stays(*i));
        for (i, ws) in staying {
            cells[target(i)] = Cell {
                maximized: false,
                ..ws
            };
        }
        for (i, ws) in leaving {
            let cell = &mut cells[target(i)];
            if cell.windows.is_empty() && !cell.own_mode && !ws.windows.is_empty() {
                *cell = Cell {
                    maximized: false,
                    own_mode: false,
                    ..ws
                };
                cell.set_mode(policy.mode, policy);
                continue;
            }
            for window in ws.windows {
                cell.tile_add(window);
            }
        }
        self.cells = cells;
        self.active = target(self.active);
        (self.rows, self.columns) = (rows, columns);
        if let Some(window) = focused {
            self.focus_window(&window);
        }
    }

    pub fn active_is_empty(&self) -> bool {
        self.cells[self.active].windows.is_empty()
    }

    pub fn active_window(&self) -> Option<&W> {
        self.cells[self.active].active_window()
    }

    pub fn windows(&self) -> impl Iterator<Item = &W> {
        self.cells.iter().flat_map(|ws| ws.windows.iter())
    }

    /// The tiles filling their cells, in front of the others there.
    pub fn maximized_windows(&self) -> impl Iterator<Item = &W> {
        self.cells
            .iter()
            .filter(|ws| ws.maximized)
            .filter_map(|ws| ws.active_window())
    }

    /// Sharing the focused tile of the current cell.
    pub fn add_window(&mut self, window: W) {
        self.cells[self.active].tile_add(window);
    }

    /// A cell's tiles within it as they show, in order, a maximized one filling it.
    pub fn tile_rects(&self, cell: &Cell<W>) -> Vec<Rect> {
        self.tile_rects_with(cell, |_| None)
    }

    /// Floating windows keep their places in the split for when they return. Remove them
    /// from a copy for this pass only. Both tilings preserve leaf order on removal.
    pub fn tile_rects_with(
        &self,
        cell: &Cell<W>,
        floating: impl Fn(&W) -> Option<Rect>,
    ) -> Vec<Rect> {
        let area = self.cell_area();
        let mut floats = cell
            .windows
            .iter()
            .enumerate()
            .filter_map(|(i, w)| floating(w).map(|r| (i, r)))
            .peekable();
        let mut rects: Vec<_> = if floats.peek().is_some() {
            let mut tiles = cell.tiles.clone();
            let floats = floats.collect::<Vec<_>>();
            for &(i, _) in floats.iter().rev() {
                tiles.remove(i);
            }
            let mut parts = tiles.rects(area);
            for part in &mut parts {
                *part = self.shown(*part);
            }
            for (i, rect) in floats {
                parts.insert(i, rect);
            }
            parts
        } else {
            cell.tiles
                .rects(area)
                .into_iter()
                .map(|r| self.shown(r))
                .collect()
        };
        if cell.maximized {
            rects[cell.active] = self.shown(area);
        }
        rects
    }

    /// How far a line reaches as it shows, along itself in the cell: between the gaps at its
    /// ends, where the parts it lies between reach half a gap further.
    pub fn seam_span(&self, seam: &bsp::Seam) -> (i32, i32) {
        let shown = self.shown(seam.area);
        match seam.side_by_side {
            true => (shown.y, shown.y + shown.h),
            false => (shown.x, shown.x + shown.w),
        }
    }

    /// The tile of cell `index` whose part of the cell holds the point (`x`, `y`) of the cell,
    /// in a gap or not; on a line between two, the later one.
    pub fn part_at(&self, index: usize, x: i32, y: i32) -> Option<usize> {
        self.part_at_with(index, x, y, |_| false)
    }

    pub fn part_at_with(
        &self,
        index: usize,
        x: i32,
        y: i32,
        floating: impl Fn(&W) -> bool,
    ) -> Option<usize> {
        let cell = self.cells.get(index)?;
        if cell.maximized {
            return Some(cell.active);
        }
        let area = self.cell_area();
        let (x, y) = (
            x.clamp(area.x, area.x + area.w - 1),
            y.clamp(area.y, area.y + area.h - 1),
        );
        let split = cell.without(&floating);
        let i = split
            .as_ref()
            .unwrap_or(&cell.tiles)
            .rects(area)
            .iter()
            .position(|r| x >= r.x && x < r.x + r.w && y >= r.y && y < r.y + r.h)?;
        if split.is_none() {
            return Some(i);
        }
        cell.windows
            .iter()
            .enumerate()
            .filter(|(_, w)| !floating(w))
            .nth(i)
            .map(|(i, _)| i)
    }

    /// A cell's tiles as the parts of it they have, without the gaps, from the corner of what
    /// they divide: what a picture of the shares draws.
    pub fn tile_parts(&self, cell: &Cell<W>) -> Vec<Rect> {
        let area = self.cell_area();
        cell.tile_rects(area)
            .into_iter()
            .map(|part| Rect {
                x: part.x - area.x,
                y: part.y - area.y,
                ..part
            })
            .collect()
    }

    /// `window` moved into cell `cell` (past the last, the last) as a new window there would go.
    pub fn place(&mut self, window: &W, cell: usize) {
        self.remove_window(window);
        let cell = cell.min(self.cells.len() - 1);
        self.cells[cell].tile_add(window.clone());
    }

    /// `windows` (none for one that cannot be had) into cell `index` after what it holds: in
    /// `shape`, its way of splitting the cell's own with `own`, with the `active`-th focused;
    /// else each as a new window goes.
    pub fn fill_cell(
        &mut self,
        index: usize,
        windows: &[Option<W>],
        shape: Option<&TileShape>,
        active: usize,
        own: bool,
    ) {
        for window in windows.iter().flatten() {
            self.place(window, index);
        }
        if let Some(shape) = shape.filter(|_| windows.iter().any(Option::is_some)) {
            self.restore_cell(index, shape, windows, active, own);
        }
    }

    /// `window`, in cell `index`, is the one the cell shows focused; the grid's view stays.
    pub fn set_cell_active(&mut self, index: usize, window: &W) -> bool {
        let Some(at) = self
            .cells
            .get(index)
            .and_then(|c| c.windows.iter().position(|w| w == window))
        else {
            return false;
        };
        self.cells[index].set_active(at);
        true
    }

    /// Cell `index`'s tiles laid out again as `shape`, filled with `windows` in order; those not
    /// in the cell give their place up, and any other window there is added after. The focus
    /// goes to the `active`-th, or the nearest before it that is there.
    pub(crate) fn restore_cell(
        &mut self,
        index: usize,
        shape: &TileShape,
        windows: &[Option<W>],
        active: usize,
        own: bool,
    ) {
        let policy = self.policy;
        let Some(ws) = self.cells.get_mut(index) else {
            return;
        };
        let present: Vec<Option<W>> = windows
            .iter()
            .map(|w| w.clone().filter(|w| ws.windows.contains(w)))
            .collect();
        let others: Vec<W> = ws
            .windows
            .iter()
            .filter(|w| !present.contains(&Some((*w).clone())))
            .cloned()
            .collect();
        let focus = present
            .iter()
            .take(active + 1)
            .filter(|w| w.is_some())
            .count()
            .saturating_sub(1);
        ws.tiles = Tiling::from_shape(shape, &mut present.into_iter(), policy.main);
        ws.active = focus;
        ws.maximized = false;
        ws.sync();
        ws.own_mode = own;
        if !own {
            ws.set_mode(policy.mode, policy);
        }
        for window in others {
            ws.tile_add(window);
        }
    }

    pub fn remove_window(&mut self, window: &W) -> bool {
        for ws in &mut self.cells {
            if let Some(index) = ws.windows.iter().position(|w| w == window) {
                ws.tile_remove(index);
                return true;
            }
        }
        false
    }

    /// `new` stands where `old` stood: its cell and tile.
    pub fn replace_window(&mut self, old: &W, new: W) -> bool {
        let Some(at) = self.locate(old) else {
            return false;
        };
        self.set_window_at(at, new);
        true
    }

    /// `a` and `b` trade places, each taking the other's cell and tile.
    pub(crate) fn swap_windows(&mut self, a: &W, b: &W) -> bool {
        let Some(at_a) = self.locate(a) else {
            return false;
        };
        let Some(at_b) = self.locate(b) else {
            return false;
        };
        self.set_window_at(at_a, b.clone());
        self.set_window_at(at_b, a.clone());
        true
    }

    fn set_window_at(&mut self, (w, c): (usize, usize), window: W) {
        let ws = &mut self.cells[w];
        if let Some(leaf) = ws.tiles.leaf_mut(c) {
            *leaf = window.clone();
        }
        ws.windows[c] = window;
    }

    pub fn focus_window(&mut self, window: &W) -> bool {
        let Some((wi, index)) = self.locate(window) else {
            return false;
        };
        self.cells[wi].set_active(index);
        self.active = wi;
        true
    }

    /// Where a swipe goes: the next cell whatever its tiles, with the one focused there.
    pub fn go(&mut self, dir: Dir) -> bool {
        match self.cell_towards(dir) {
            Some(cell) => {
                self.active = cell;
                true
            }
            None => false,
        }
    }

    /// The tile beside, or past the cell's edge the next cell: the tile at the edge come in
    /// through, level with the one left.
    pub fn focus(&mut self, dir: Dir) -> bool {
        let area = self.cell_area();
        let sideways = matches!(dir, Dir::Left | Dir::Right);
        let ws = &mut self.cells[self.active];
        let mut along = if sideways {
            area.h as f64 / 2.0
        } else {
            area.w as f64 / 2.0
        };
        if !ws.tiles.is_empty() {
            let rects = ws.tiles.rects(area);
            if let Some(next) = subline_grid::neighbor(&rects, ws.active, dir) {
                ws.set_active(next);
                return true;
            }
            let r = rects[ws.active];
            along = if sideways {
                r.y as f64 + r.h as f64 / 2.0
            } else {
                r.x as f64 + r.w as f64 / 2.0
            };
        }
        let Some(target) = self.cell_towards(dir) else {
            return false;
        };
        self.active = target;
        let to = &mut self.cells[target];
        // A maximized tile covers its whole cell: that is the one come into.
        if !to.maximized
            && !to.tiles.is_empty()
            && let Some(entered) = subline_grid::entered(&to.tiles.rects(area), area, dir, along)
        {
            to.active = entered;
        }
        true
    }

    /// The focused tile trades places with the one beside it, or past the cell's edge goes into
    /// the next cell, sharing the tile focused there; the focus goes with it.
    pub fn move_tile(&mut self, dir: Dir) -> bool {
        let area = self.cell_area();
        let target = self.cell_towards(dir);
        let ws = &mut self.cells[self.active];
        if ws.tiles.is_empty() {
            return false;
        }
        if let Some(next) = subline_grid::neighbor(&ws.tiles.rects(area), ws.active, dir) {
            ws.tiles.swap(ws.active, next);
            ws.active = next;
            ws.maximized = false;
            ws.sync();
            return true;
        }
        let Some(target) = target else { return false };
        let Some(window) = ws.tile_remove(ws.active) else {
            return false;
        };
        self.cells[target].tile_add(window);
        self.active = target;
        true
    }

    /// Goes to cell `index` (0-based, row by row), if there is one.
    pub fn go_to_cell(&mut self, index: usize) -> bool {
        if index >= self.cells.len() || index == self.active {
            return false;
        }
        self.active = index;
        true
    }

    /// The focused tile's next share of its split.
    pub fn cycle_share(&mut self) -> bool {
        let ws = &mut self.cells[self.active];
        let Some(share) = ws.tiles.share(ws.active) else {
            return false;
        };
        let next = SHARES
            .into_iter()
            .find(|s| *s > share + 1e-6)
            .unwrap_or(SHARES[0]);
        let changed = ws.tiles.set_share(ws.active, next);
        ws.remember_share();
        changed
    }

    /// A sixth more or less of the focused tile's split.
    pub fn resize_active(&mut self, delta: i32) -> bool {
        let ws = &mut self.cells[self.active];
        let Some(share) = ws.tiles.share(ws.active) else {
            return false;
        };
        let changed = ws
            .tiles
            .set_share(ws.active, ((share * 6.0).round() + delta as f64) / 6.0);
        ws.remember_share();
        changed
    }

    /// The focused tile fills its cell, or goes back to its place in the split.
    pub fn toggle_maximize(&mut self) -> bool {
        let ws = &mut self.cells[self.active];
        if !ws.maximized && ws.tiles.len() < 2 {
            return false;
        }
        ws.maximized = !ws.maximized;
        true
    }

    /// The lines between cell `index`'s tiles, in the cell; none while one is maximized.
    pub fn seams(&self, index: usize) -> Vec<bsp::Seam> {
        match self.cells.get(index) {
            Some(ws) if !ws.maximized => ws.tiles.seams(self.cell_area()),
            _ => Vec::new(),
        }
    }

    /// A drag on a visible split changes the ratio in the original tree.
    pub fn seams_with(&self, index: usize, floating: impl Fn(&W) -> bool) -> Vec<bsp::Seam> {
        let Some(cell) = self.cells.get(index).filter(|c| !c.maximized) else {
            return Vec::new();
        };
        let Some(tiles) = cell.without(&floating) else {
            return self.seams(index);
        };
        let mut seams = tiles.seams(self.cell_area());
        if let Tiling::Bsp(Some(root)) = &cell.tiles {
            let mut kept = Vec::new();
            root.kept_splits(&floating, &mut kept);
            for (seam, (index, _)) in seams
                .iter_mut()
                .zip(kept.iter().enumerate().filter(|(_, keep)| **keep))
            {
                seam.kind = bsp::SeamKind::Split(index);
            }
        }
        seams
    }

    pub fn seam_ratio(&mut self, index: usize, split: usize) -> Option<f64> {
        self.cells.get_mut(index)?.tiles.ratio(split)
    }

    pub fn set_seam_ratio(&mut self, index: usize, split: usize, ratio: f64) -> bool {
        let Some(ws) = self.cells.get_mut(index) else {
            return false;
        };
        let changed = ws.tiles.set_ratio(split, ratio);
        ws.remember_share();
        changed
    }

    /// The cell and the tile `window` is in.
    pub fn locate(&self, window: &W) -> Option<(usize, usize)> {
        self.cells.iter().enumerate().find_map(|(wi, ws)| {
            ws.windows
                .iter()
                .position(|w| w == window)
                .map(|ti| (wi, ti))
        })
    }

    /// Where `lifted`, or a new window if none, lands held over `zone` of `target`'s tile; None
    /// where nothing would change. The same outcome is always the same landing.
    pub fn landing(&self, lifted: Option<&W>, target: &W, zone: Zone) -> Option<Landing<W>> {
        if lifted == Some(target) {
            return None;
        }
        let (cell, at) = self.locate(target)?;
        let middle = || match lifted {
            Some(_) => Landing::Swap(target.clone()),
            None => Landing::Share(target.clone()),
        };
        let tiles = &self.cells[cell].tiles;
        let spot = match zone {
            Zone::Middle => Spot::Middle,
            Zone::Side(dir) => match tiles.spot(at, dir, self.cell_area()) {
                None => return Some(Landing::Beside(target.clone(), dir)),
                Some(spot) => spot,
            },
        };
        let Some(rule) = tiles.main_rule() else {
            return Some(middle());
        };
        // The lifted tile's place there: the places are counted without it.
        let from = lifted
            .and_then(|w| self.locate(w))
            .filter(|(c, _)| *c == cell)
            .map(|(_, i)| i);
        let index = match spot {
            Spot::Before(i) => i - usize::from(from.is_some_and(|p| p < i)),
            Spot::Middle => match (lifted, from) {
                // Trading places with the tile next in order is taking its place.
                (Some(_), Some(p)) if p.abs_diff(at) == 1 => at,
                (Some(_), _) => return Some(middle()),
                // A new window goes where the rule puts it, whichever tile it is held over.
                (None, _) => match rule.new {
                    MainNew::Rest => tiles.len(),
                    MainNew::Main => 0,
                },
            },
        };
        (from != Some(index)).then_some(Landing::At { cell, index })
    }

    /// `window` put where `drop` says; it keeps the focus and its cell becomes the current one.
    /// False if nothing would change.
    pub fn drop_window(&mut self, window: &W, drop: &Landing<W>) -> bool {
        let Some((from, at)) = self.locate(window) else {
            return false;
        };
        match drop {
            Landing::Swap(target) => {
                let Some((to, ti)) = self.locate(target).filter(|_| target != window) else {
                    return false;
                };
                if from == to {
                    let ws = &mut self.cells[to];
                    ws.tiles.swap(at, ti);
                } else {
                    *self.cells[from].tiles.leaf_mut(at).expect("tile") = target.clone();
                    *self.cells[to].tiles.leaf_mut(ti).expect("tile") = window.clone();
                    self.cells[from].maximized = false;
                    self.cells[from].sync();
                }
                let ws = &mut self.cells[to];
                ws.maximized = false;
                ws.active = ti;
                ws.sync();
                self.active = to;
                true
            }
            Landing::Beside(target, dir) => {
                if target == window || self.locate(target).is_none() {
                    return false;
                }
                self.cells[from].tile_remove(at);
                let (to, ti) = self.locate(target).expect("still there");
                let area = self.cell_area();
                let ws = &mut self.cells[to];
                ws.active = ws.tiles.add_beside(ti, window.clone(), *dir, area);
                ws.maximized = false;
                ws.sync();
                self.active = to;
                true
            }
            Landing::Share(target) => {
                if target == window || self.locate(target).is_none() {
                    return false;
                }
                self.cells[from].tile_remove(at);
                let (to, ti) = self.locate(target).expect("still there");
                let ws = &mut self.cells[to];
                ws.active = ti;
                ws.tile_add(window.clone());
                self.active = to;
                true
            }
            Landing::At { cell, index } => {
                if *cell >= self.cells.len() || (*cell == from && *index == at) {
                    return false;
                }
                self.cells[from].tile_remove(at);
                let ws = &mut self.cells[*cell];
                ws.active = ws.tiles.insert(*index, window.clone());
                ws.maximized = false;
                ws.sync();
                self.active = *cell;
                true
            }
            Landing::Into(cell) => {
                if *cell == from || *cell >= self.cells.len() {
                    return false;
                }
                self.cells[from].tile_remove(at);
                self.cells[*cell].tile_add(window.clone());
                self.active = *cell;
                true
            }
        }
    }

    /// The cell and the place in it (cell coordinates) `window`, or a new window if none, would
    /// take if dropped as `drop` says.
    pub fn drop_rect(&self, window: Option<&W>, drop: &Landing<W>) -> Option<(usize, Rect)> {
        self.drop_part(window, drop)
            .map(|(cell, part)| (cell, self.shown(part)))
    }

    fn drop_part(&self, window: Option<&W>, drop: &Landing<W>) -> Option<(usize, Rect)> {
        let area = self.cell_area();
        let from = window.and_then(|w| self.locate(w));
        // The cell's tiles with the window taken out, if it is there; the target's place in them.
        let without = |cell: usize, target: &W| -> Option<(Tiling<Option<W>>, usize)> {
            let mut tiles = self.cells[cell].tiles.clone().map(&mut |w| Some(w));
            if let Some((wi, at)) = from
                && wi == cell
            {
                tiles.remove(at)?;
            }
            let index = tiles
                .leaves()
                .iter()
                .position(|w| w.as_ref() == Some(target))?;
            Some((tiles, index))
        };
        match drop {
            Landing::Swap(target) => {
                let (cell, ti) = self.locate(target)?;
                Some((cell, *self.cells[cell].tiles.rects(area).get(ti)?))
            }
            Landing::Beside(target, dir) => {
                let (cell, _) = self.locate(target)?;
                let (mut tiles, ti) = without(cell, target)?;
                let index = tiles.add_beside(ti, None, *dir, area);
                Some((cell, tiles.rects(area)[index]))
            }
            Landing::Share(target) => {
                let (cell, _) = self.locate(target)?;
                let (mut tiles, ti) = without(cell, target)?;
                let index = tiles.add(ti, None);
                Some((cell, tiles.rects(area)[index]))
            }
            Landing::At { cell, index } => {
                let mut tiles = self.cells.get(*cell)?.tiles.clone().map(&mut |w| Some(w));
                if let Some((c, at)) = from
                    && c == *cell
                {
                    tiles.remove(at)?;
                }
                let index = tiles.insert(*index, None);
                Some((*cell, *tiles.rects(area).get(index)?))
            }
            Landing::Into(cell) => {
                let ws = self.cells.get(*cell)?;
                if ws.tiles.is_empty() {
                    return Some((*cell, area));
                }
                let mut tiles = ws.tiles.clone().map(&mut |w| Some(w));
                let index = tiles.add(ws.active, None);
                Some((*cell, tiles.rects(area)[index]))
            }
        }
    }

    /// Every cell a view apart with its windows in `area`, the part of the view the shell leaves
    /// them.
    pub fn arrange(
        &mut self,
        view_width: i32,
        view_height: i32,
        area: Rect,
    ) -> Vec<(&W, Placement)> {
        self.arrange_with(view_width, view_height, area, |_| None)
    }

    /// Like `arrange`, with the cell-relative positions of windows above the split.
    pub fn arrange_with(
        &mut self,
        view_width: i32,
        view_height: i32,
        area: Rect,
        floating: impl Fn(&W) -> Option<Rect>,
    ) -> Vec<(&W, Placement)> {
        self.cell = (area.w, area.h);
        let columns = self.columns;
        let (ar, ac) = self.cell_of(self.active);
        self.cells
            .iter()
            .enumerate()
            .flat_map(|(i, ws)| {
                let (r, c) = ((i / columns) as i32, (i % columns) as i32);
                let cell = Rect {
                    x: (c - ac as i32) * view_width + area.x,
                    y: (r - ar as i32) * view_height + area.y,
                    w: area.w,
                    h: area.h,
                };
                let rects = self.tile_rects_with(ws, &floating);
                ws.windows.iter().zip(rects).map(move |(window, t)| {
                    (
                        window,
                        Placement {
                            x: cell.x + t.x,
                            y: cell.y + t.y,
                            width: t.w,
                            height: t.h,
                            cell,
                        },
                    )
                })
            })
            .collect()
    }

    /// A cell beside the current one that way.
    pub fn has_cell(&self, dir: Dir) -> bool {
        self.cell_towards(dir).is_some()
    }

    /// What every operation must leave true.
    #[cfg(any(test, debug_assertions))]
    pub fn check(&self) -> Result<(), String> {
        let n = self.cells.len();
        if self.active >= n {
            return Err(format!("active cell {} of {n}", self.active));
        }
        if n != self.rows * self.columns {
            return Err(format!(
                "{n} cells in a {}x{} grid",
                self.rows, self.columns
            ));
        }
        let windows: Vec<&W> = self.windows().collect();
        if (1..windows.len()).any(|i| windows[..i].contains(&windows[i])) {
            return Err("a window in two places".into());
        }
        for (i, ws) in self.cells.iter().enumerate() {
            if !ws.windows.is_empty() && ws.active >= ws.windows.len() {
                return Err(format!(
                    "cell {i}: active tile {} of {}",
                    ws.active,
                    ws.windows.len()
                ));
            }
            if !ws.own_mode && ws.mode() != self.policy.mode {
                return Err(format!(
                    "cell {i}: {:?} without it being its own",
                    ws.mode()
                ));
            }
            if ws.tiles.main_rule().is_some_and(|r| r != self.policy.main) {
                return Err(format!("cell {i}: a main tile by another rule"));
            }
            if ws.maximized && ws.tiles.is_empty() {
                return Err(format!("cell {i}: maximized without tiles"));
            }
            let leaves = ws.tiles.leaves();
            if leaves.len() != ws.windows.len()
                || leaves.iter().zip(&ws.windows).any(|(l, w)| *l != w)
            {
                return Err(format!("cell {i}: windows out of step with the tiles"));
            }
            ws.tiles
                .check(self.cell_area())
                .map_err(|e| format!("cell {i}: {e}"))?;
            let (w, h) = self.cell;
            if let Some(t) = self.tile_rects(ws).iter().find(|t| {
                t.w < 0 || t.h < 0 || t.x < 0 || t.y < 0 || t.x + t.w > w || t.y + t.h > h
            }) {
                return Err(format!(
                    "cell {i}: tile {t:?} shows outside its {w}x{h} cell"
                ));
            }
        }
        Ok(())
    }
}
#[cfg(test)]
mod tests {

    use super::*;

    const WHOLE: Rect = Rect {
        x: 0,
        y: 0,
        w: 1200,
        h: 800,
    };

    fn order(r: &Layout<u32>, ws: usize) -> Vec<u32> {
        r.cells()[ws].windows().to_vec()
    }

    #[test]
    fn a_grid_keeps_its_cells_in_the_area() {
        let mut r: Layout<u32> = Layout::default();
        r.set_grid(2, 2);
        r.add_window(1);
        let area = Rect {
            x: 10,
            y: 32,
            w: 1180,
            h: 760,
        };
        let placed: Vec<_> = r
            .arrange(1200, 800, area)
            .iter()
            .map(|(_, p)| (p.rect(), p.cell))
            .collect();
        assert_eq!(placed, [(area, area)]);
    }

    fn grid(rows: usize, columns: usize) -> Layout<u32> {
        let mut r = Layout::default();
        r.set_grid(rows, columns);
        r.go_to_cell(0);
        r.arrange(1200, 800, WHOLE);
        r
    }

    fn rects(r: &mut Layout<u32>) -> Vec<(u32, Rect)> {
        r.arrange(1200, 800, WHOLE)
            .into_iter()
            .map(|(w, p)| (*w, p.rect()))
            .collect()
    }

    #[test]
    fn a_window_placed_goes_into_its_cell_or_past_the_last_into_the_last() {
        let mut r = grid(1, 3);
        r.add_window(1);
        r.add_window(2);
        r.place(&1, 2);
        assert_eq!((order(&r, 0), order(&r, 2)), (vec![2], vec![1]));
        r.place(&2, 7);
        assert_eq!(order(&r, 2), [1, 2], "sharing the tile focused there");
        assert!(r.active_is_empty(), "the focus stays where it was");
    }

    #[test]
    fn a_grid_of_cells_each_split_by_the_windows_it_gets() {
        let mut r = grid(3, 3);
        assert_eq!(r.cells().len(), 9);
        assert!(r.go_to_cell(4));
        assert_eq!(r.cell_of(4), (1, 1));
        r.add_window(1);
        assert_eq!(
            rects(&mut r),
            [(1, Rect::new(0, 0, 1200, 800))],
            "the first fills the cell"
        );
        r.add_window(2);
        r.add_window(3);
        assert_eq!(
            rects(&mut r),
            [
                (1, Rect::new(0, 0, 600, 800)),
                (2, Rect::new(600, 0, 600, 400)),
                (3, Rect::new(600, 400, 600, 400))
            ]
        );
        assert_eq!(r.active_window(), Some(&3));
        assert_eq!(r.cells().len(), 9, "nothing is added or moved elsewhere");

        r.go_to_cell(5);
        r.add_window(4);
        let placed = rects(&mut r);
        assert!(
            placed.contains(&(1, Rect::new(-1200, 0, 600, 800))),
            "the cell to the left, a screen away: {placed:?}"
        );
        assert!(placed.contains(&(4, Rect::new(0, 0, 1200, 800))));

        r.go_to_cell(4);
        r.focus_window(&2);
        r.remove_window(&2);
        assert_eq!(
            r.active_window(),
            Some(&3),
            "the sibling takes the space and the focus"
        );
        assert!(rects(&mut r).contains(&(3, Rect::new(600, 0, 600, 800))));
        r.remove_window(&1);
        r.remove_window(&3);
        assert!(r.active_is_empty());
        assert_eq!(r.cells().len(), 9, "an emptied cell stays");
    }

    #[test]
    fn keys_go_tile_by_tile_then_into_the_next_cell() {
        let mut r = grid(3, 3);
        r.go_to_cell(4);
        for w in 1..=3 {
            r.add_window(w);
        }
        r.go_to_cell(5);
        r.add_window(4);
        r.add_window(5);
        r.go_to_cell(3);
        r.add_window(6);
        r.go_to_cell(4);
        r.focus_window(&1);

        assert!(r.focus(Dir::Right));
        assert_eq!(
            r.active_window(),
            Some(&2),
            "the upper of the two on the right"
        );
        assert!(r.focus(Dir::Down));
        assert_eq!(r.active_window(), Some(&3));
        assert!(r.focus(Dir::Right), "past the cell's right edge");
        assert_eq!(
            (r.current_cell(), r.active_window()),
            (5, Some(&4)),
            "4 has the left half of the next cell"
        );
        assert!(r.focus(Dir::Right));
        assert_eq!(r.active_window(), Some(&5));
        assert!(!r.focus(Dir::Right), "nothing right of the last column");

        assert!(r.focus(Dir::Left));
        assert!(r.focus(Dir::Left));
        assert_eq!(
            (r.current_cell(), r.active_window()),
            (4, Some(&2)),
            "coming back at the upper half's height"
        );
        assert!(r.focus(Dir::Left));
        assert!(r.focus(Dir::Left));
        assert_eq!((r.current_cell(), r.active_window()), (3, Some(&6)));
        assert!(r.focus(Dir::Up), "up into an empty cell");
        assert_eq!((r.current_cell(), r.active_window()), (0, None));
        assert!(!r.focus(Dir::Up));
        assert!(!r.focus(Dir::Left));
    }

    #[test]
    fn swipes_go_cell_by_cell_whatever_the_tiles() {
        let mut r = grid(3, 3);
        r.go_to_cell(4);
        r.add_window(1);
        r.add_window(2);
        r.focus_window(&1);
        assert!(r.has_cell(Dir::Right));
        assert!(r.go(Dir::Right));
        assert_eq!(r.current_cell(), 5);
        assert!(!r.has_cell(Dir::Right), "the grid ends");
        assert!(!r.go(Dir::Right));
        assert!(r.go(Dir::Down));
        assert_eq!(r.current_cell(), 8);
        assert!(!r.has_cell(Dir::Down));
        assert!(!r.go(Dir::Down));
        r.go(Dir::Up);
        r.go(Dir::Left);
        assert_eq!(r.active_window(), Some(&1), "a cell keeps its focus");
    }

    #[test]
    fn moving_a_tile_swaps_within_and_splits_its_way_into_the_next_cell() {
        let mut r = grid(3, 3);
        r.go_to_cell(4);
        r.add_window(1);
        r.add_window(2);
        assert!(r.move_tile(Dir::Left));
        assert_eq!(order(&r, 4), [2, 1], "traded places");
        assert_eq!(r.active_window(), Some(&2));
        r.go_to_cell(5);
        r.add_window(3);
        r.focus_window(&1);
        assert!(r.move_tile(Dir::Right), "past the edge");
        assert_eq!(r.current_cell(), 5);
        assert_eq!(order(&r, 5), [3, 1]);
        assert_eq!(r.active_window(), Some(&1));
        assert!(
            rects(&mut r).contains(&(1, Rect::new(600, 0, 600, 800))),
            "it shares the tile focused there"
        );
        assert_eq!(order(&r, 4), [2]);
        assert!(r.move_tile(Dir::Down));
        assert_eq!(
            (r.current_cell(), order(&r, 8)),
            (8, vec![1]),
            "down into the empty cell, filling it"
        );
        assert!(!r.move_tile(Dir::Down), "nothing below the last row");
        assert!(!r.move_tile(Dir::Right));
        r.go_to_cell(0);
        assert!(
            !r.move_tile(Dir::Right),
            "an empty cell has nothing to move"
        );
    }

    #[test]
    fn a_tiles_share_steps_like_widths() {
        let mut r = grid(1, 1);
        r.add_window(1);
        assert!(!r.cycle_share(), "a lone tile has no split");
        r.add_window(2);
        let width = |r: &mut Layout<u32>| rects(r).iter().find(|(w, _)| *w == 2).unwrap().1.w;
        assert!(r.cycle_share());
        assert_eq!(width(&mut r), 800, "a half becomes two thirds");
        r.cycle_share();
        assert_eq!(width(&mut r), 400, "then a third");
        assert!(r.resize_active(-1));
        assert_eq!(width(&mut r), 200, "a sixth");
        assert!(!r.resize_active(-1), "no less");
        r.resize_active(1);
        r.resize_active(1);
        assert_eq!(width(&mut r), 600);
    }

    #[test]
    fn a_smaller_grid_keeps_the_middle_and_moves_the_rest_to_the_nearest_cell() {
        let mut r = grid(3, 3);
        for (cell, w) in [(0, 1), (2, 2), (4, 3), (8, 4), (8, 5), (7, 6)] {
            r.go_to_cell(cell);
            r.add_window(w);
        }
        r.focus_window(&4);
        r.set_grid(1, 3);
        assert_eq!(r.cells().len(), 3);
        assert_eq!(order(&r, 0), [1]);
        assert_eq!(
            order(&r, 1),
            [3, 6],
            "the middle row stays; the cells above and below join it"
        );
        assert_eq!(order(&r, 2), [2, 4, 5]);
        assert_eq!(
            (r.current_cell(), r.active_window()),
            (2, Some(&4)),
            "the focused window keeps the focus"
        );
        r.set_grid(3, 3);
        assert_eq!(order(&r, 4), [3, 6], "back in the middle");
        assert!(order(&r, 1).is_empty());
    }

    #[test]
    fn a_maximized_tile_fills_its_cell_until_focus_or_a_new_window_lets_it_go() {
        let mut r = grid(1, 3);
        r.add_window(1);
        assert!(!r.toggle_maximize(), "a lone tile fills its cell already");
        r.add_window(2);
        assert!(r.toggle_maximize());
        assert!(r.cells()[0].maximized());
        assert!(rects(&mut r).contains(&(2, Rect::new(0, 0, 1200, 800))));
        assert!(
            rects(&mut r).contains(&(1, Rect::new(0, 0, 600, 800))),
            "the other stays behind in its place"
        );
        assert!(
            r.seams(0).is_empty(),
            "no lines to drag while it is maximized"
        );
        assert!(r.toggle_maximize());
        assert!(
            rects(&mut r).contains(&(2, Rect::new(600, 0, 600, 800))),
            "back in the split"
        );
        r.toggle_maximize();
        r.focus(Dir::Left);
        assert!(
            !r.cells()[0].maximized(),
            "focus going to another tile lets it go"
        );
        r.toggle_maximize();
        r.add_window(3);
        assert!(!r.cells()[0].maximized(), "so does a new window");
        r.toggle_maximize();
        r.focus(Dir::Right);
        assert!(
            r.cells()[1].tiles().is_empty(),
            "past the edge into the next cell"
        );
        r.focus(Dir::Left);
        assert!(!r.cells()[0].maximized());
    }

    #[test]
    fn dropping_a_tile_swaps_puts_it_beside_or_moves_it_to_a_cell() {
        let mut r = grid(1, 3);
        r.add_window(1);
        r.add_window(2);
        assert!(r.drop_window(&1, &Landing::Swap(2)));
        assert_eq!(order(&r, 0), [2, 1]);
        assert_eq!(r.active_window(), Some(&1), "the moved one keeps the focus");
        assert!(
            !r.drop_window(&1, &Landing::Swap(1)),
            "onto itself: nothing"
        );

        assert_eq!(
            r.drop_rect(Some(&1), &Landing::Beside(2, Dir::Down)),
            Some((
                0,
                Rect {
                    x: 0,
                    y: 400,
                    w: 1200,
                    h: 400
                }
            )),
            "2 alone fills the cell, 1 goes under it"
        );
        assert!(r.drop_window(&1, &Landing::Beside(2, Dir::Down)));
        assert_eq!(order(&r, 0), [2, 1]);
        assert_eq!(
            rects(&mut r),
            [
                (2, Rect::new(0, 0, 1200, 400)),
                (1, Rect::new(0, 400, 1200, 400))
            ]
        );
        assert!(r.drop_window(&2, &Landing::Beside(1, Dir::Left)));
        assert_eq!(
            rects(&mut r),
            [
                (2, Rect::new(0, 0, 600, 800)),
                (1, Rect::new(600, 0, 600, 800))
            ]
        );

        assert_eq!(
            r.drop_rect(Some(&1), &Landing::Into(2)),
            Some((
                2,
                Rect {
                    x: 0,
                    y: 0,
                    w: 1200,
                    h: 800
                }
            ))
        );
        assert!(r.drop_window(&1, &Landing::Into(2)));
        assert_eq!(
            (r.current_cell(), order(&r, 0), order(&r, 2)),
            (2, vec![2], vec![1])
        );
        assert!(
            !r.drop_window(&1, &Landing::Into(2)),
            "into its own cell: nothing"
        );

        r.add_window(3);
        assert!(r.drop_window(&2, &Landing::Swap(1)), "across cells");
        assert_eq!((order(&r, 0), order(&r, 2)), (vec![1], vec![2, 3]));
        assert_eq!((r.current_cell(), r.active_window()), (2, Some(&2)));
        assert_eq!(
            r.drop_rect(None, &Landing::Share(3)),
            Some((
                2,
                Rect {
                    x: 600,
                    y: 400,
                    w: 600,
                    h: 400
                }
            )),
            "a new window shares as it would"
        );
        assert!(r.drop_window(&1, &Landing::Share(3)));
        assert_eq!(order(&r, 2), [2, 3, 1]);
    }

    #[test]
    fn a_cell_comes_back_in_its_saved_shape() {
        let mut r = grid(1, 3);
        for w in 1..=3 {
            r.add_window(w);
        }
        r.cycle_share();
        let shape = r.cells()[0].tiles().shape().unwrap();
        let mut back = grid(1, 3);
        back.add_window(3);
        back.add_window(9);
        back.add_window(1);
        back.restore_cell(0, &shape, &[Some(1), Some(2), Some(3)], 2, false);
        assert_eq!(
            order(&back, 0),
            [1, 3, 9],
            "2 is not back yet; 9 was not in it"
        );
        assert_eq!(
            back.active_window(),
            Some(&9),
            "the one added after takes the focus"
        );
        back.add_window(2);
        back.restore_cell(0, &shape, &[Some(1), Some(2), Some(3)], 2, false);
        let want = rects(&mut r);
        let got = rects(&mut back);
        assert_eq!(got[..2], want[..2], "as it was");
        assert_eq!(order(&back, 0), [1, 2, 3, 9], "9 shares the last");
    }

    #[test]
    fn a_visible_seam_still_changes_the_original_split() {
        let mut r = Layout::default();
        for w in 1..=3 {
            r.add_window(w);
        }
        r.arrange(1200, 800, WHOLE);
        let floating = |w: &u32| *w == 1;
        let seams = r.seams_with(0, floating);
        assert_eq!(seams.len(), 1);
        assert_eq!(seams[0].kind, bsp::SeamKind::Split(1));
        assert!(r.set_seam_ratio(0, 1, 0.75));
        assert_eq!(r.seams_with(0, floating)[0].at, 900);
        assert_eq!(r.part_at_with(0, 899, 100, floating), Some(1));
        assert_eq!(r.part_at_with(0, 900, 100, floating), Some(2));
        assert_eq!(r.seams(0)[0].at, 600);
        assert_eq!(r.seam_ratio(0, 1), Some(0.75));
    }

    #[test]
    fn floating_leaves_keep_their_order_and_the_split_they_return_to() {
        for mode in [TileMode::Bsp, TileMode::Main] {
            let mut r = Layout::default();
            r.set_cell_mode(0, Some(mode));
            r.set_gaps(Gaps { tile: 9, edge: 6 });
            for w in 1..=3 {
                r.add_window(w);
            }
            let tiled = r
                .arrange(1200, 800, WHOLE)
                .into_iter()
                .map(|(w, p)| (*w, p.rect()))
                .collect::<Vec<_>>();
            for w in 4..=5 {
                r.add_window(w);
            }
            let split = r.tile_rects(&r.cells()[0]);
            let overlay = Rect::new(10, 20, 300, 180);
            let shown = r.arrange_with(1200, 800, WHOLE, |&w| (w >= 4).then_some(overlay));
            for (&w, p) in shown {
                if w >= 4 {
                    assert_eq!(p.rect(), overlay);
                } else {
                    assert!(tiled.contains(&(w, p.rect())));
                }
            }
            assert_eq!(r.tile_rects(&r.cells()[0]), split);
        }
    }

    fn main_cell(windows: u32) -> Layout<u32> {
        let mut r = Layout::default();
        r.arrange(1200, 800, WHOLE);
        for w in 1..=windows {
            r.add_window(w);
        }
        r.cycle_tile_mode();
        r
    }

    #[test]
    fn a_cell_given_a_main_tile_keeps_its_windows_and_puts_the_focused_one_first() {
        let mut r = main_cell(3);
        assert_eq!(r.cells()[0].mode(), TileMode::Main);
        assert_eq!(
            order(&r, 0),
            [3, 1, 2],
            "the focused window is the main tile"
        );
        assert_eq!(r.active_window(), Some(&3));
        assert_eq!(
            r.tile_rects(&r.cells()[0]),
            [
                Rect::new(0, 0, 800, 800),
                Rect::new(800, 0, 400, 400),
                Rect::new(800, 400, 400, 400)
            ]
        );
        r.add_window(4);
        assert_eq!(
            order(&r, 0),
            [3, 1, 2, 4],
            "a new window goes after the rest"
        );
        assert_eq!(r.active_window(), Some(&4));
        assert_eq!(r.tile_rects(&r.cells()[0])[0], Rect::new(0, 0, 800, 800));

        r.cycle_tile_mode();
        assert_eq!(r.cells()[0].mode(), TileMode::Bsp);
        assert_eq!(
            order(&r, 0),
            [3, 1, 2, 4],
            "split again as if opened in this order"
        );
        assert_eq!(r.active_window(), Some(&4));
        r.cycle_tile_mode();
        assert_eq!(order(&r, 0), [4, 3, 1, 2]);
        r.check().unwrap();
    }

    #[test]
    fn a_main_tile_cell_remembers_its_way_and_its_share_while_empty() {
        let mut r = main_cell(2);
        assert!(r.set_seam_ratio(0, 0, 0.5));
        r.remove_window(&1);
        r.remove_window(&2);
        assert_eq!(r.cells()[0].mode(), TileMode::Main);
        assert_eq!(r.cells()[0].own_mode(), Some(TileMode::Main));
        r.add_window(5);
        r.add_window(6);
        assert_eq!(r.cells()[0].tiles().share(0), Some(0.5));

        r.cycle_tile_mode();
        r.cycle_tile_mode();
        assert_eq!(
            r.cells()[0].tiles().share(0),
            Some(0.5),
            "split another way and back, the main tile has the share it had"
        );
    }

    #[test]
    fn cells_follow_the_policy_until_they_are_given_a_way_of_their_own() {
        let mut r = grid(1, 3);
        r.go_to_cell(1);
        r.add_window(1);
        r.add_window(2);
        r.go_to_cell(2);
        r.cycle_tile_mode();
        r.cycle_tile_mode();
        assert_eq!(
            r.cells()[2].own_mode(),
            None,
            "back at the policy's way, it follows the policy again"
        );
        r.go_to_cell(0);
        r.cycle_tile_mode();
        assert_eq!(r.cells()[0].own_mode(), Some(TileMode::Main));

        let main = Policy {
            mode: TileMode::Main,
            ..Policy::default()
        };
        assert!(r.set_policy(main));
        assert!(!r.set_policy(main));
        assert_eq!(
            r.cells().iter().map(Cell::mode).collect::<Vec<_>>(),
            [TileMode::Main, TileMode::Main, TileMode::Main]
        );
        assert!(r.set_policy(Policy::default()));
        assert_eq!(
            r.cells().iter().map(Cell::mode).collect::<Vec<_>>(),
            [TileMode::Main, TileMode::Bsp, TileMode::Bsp],
            "the cell given its own way keeps it"
        );
        assert!(r.set_policy(main));
        assert_eq!(
            order(&r, 1),
            [2, 1],
            "the focused window became the main tile"
        );
        r.check().unwrap();

        r.set_cell_mode(0, Some(TileMode::Bsp));
        r.set_cell_mode(0, None);
        assert_eq!(
            r.cells()[0].mode(),
            TileMode::Main,
            "following the policy again"
        );
        r.set_grid(3, 3);
        assert!(r.cells().iter().all(|c| c.mode() == TileMode::Main));
        r.check().unwrap();
    }

    #[test]
    fn a_smaller_grid_keeps_the_way_of_the_cells_that_stay() {
        let mut r = grid(3, 3);
        r.go_to_cell(4);
        for w in [1, 2, 3] {
            r.add_window(w);
        }
        r.cycle_tile_mode();
        r.set_seam_ratio(4, 0, 0.5);
        r.go_to_cell(0);
        r.add_window(9);
        r.set_grid(1, 1);
        assert_eq!(r.cells()[0].own_mode(), Some(TileMode::Main));
        assert_eq!(
            order(&r, 0),
            [3, 1, 2, 9],
            "the window of the cell that went joins the rest"
        );
        assert_eq!(r.cells()[0].tiles().share(0), Some(0.5));
        r.check().unwrap();

        let mut empty = grid(3, 3);
        empty.go_to_cell(4);
        empty.cycle_tile_mode();
        empty.go_to_cell(0);
        empty.add_window(9);
        empty.set_grid(1, 1);
        assert_eq!(
            empty.cells()[0].own_mode(),
            Some(TileMode::Main),
            "an empty cell that stays keeps its way too"
        );
        assert_eq!(order(&empty, 0), [9]);
        empty.check().unwrap();
    }

    #[test]
    fn a_main_tiles_share_outlasts_an_empty_cell_and_a_change_of_the_policy() {
        let mut r = main_cell(2);
        r.set_seam_ratio(0, 0, 0.5);
        r.remove_window(&1);
        r.remove_window(&2);
        r.set_policy(Policy {
            main_share: 1.0 / 3.0,
            ..Policy::default()
        });
        r.add_window(5);
        r.add_window(6);
        assert_eq!(r.cells()[0].tiles().share(0), Some(0.5));

        let mut fresh = grid(1, 3);
        fresh.cycle_tile_mode();
        fresh.set_policy(Policy {
            main_share: 1.0 / 3.0,
            ..Policy::default()
        });
        fresh.add_window(5);
        fresh.add_window(6);
        assert!(
            (fresh.cells()[0].tiles().share(0).unwrap() - 1.0 / 3.0).abs() < 1e-9,
            "a cell that has had no main tile yet starts from the policy's share"
        );
    }

    #[test]
    fn a_shape_laid_out_again_follows_the_policy_unless_it_is_the_cells_own() {
        let r = main_cell(2);
        let shape = r.cells()[0].tiles().shape().unwrap();
        let mut back = grid(1, 1);
        back.add_window(2);
        back.add_window(1);
        back.restore_cell(0, &shape, &[Some(2), Some(1)], 0, false);
        assert_eq!(back.cells()[0].mode(), TileMode::Bsp);
        assert_eq!(back.cells()[0].own_mode(), None);
        assert_eq!(order(&back, 0), [2, 1]);
        back.check().unwrap();

        back.set_cell_mode(0, None);
        back.set_policy(Policy {
            mode: TileMode::Main,
            ..Policy::default()
        });
        back.restore_cell(0, &shape, &[Some(2), Some(1)], 0, false);
        assert_eq!(back.cells()[0].own_mode(), None);
        assert_eq!(back.cells()[0].tiles().shape(), Some(shape));
    }

    #[test]
    fn a_cells_revision_tells_its_tiles_were_laid_out_anew_and_not_that_a_share_changed() {
        let mut r = grid(1, 3);
        let empty = r.cells()[0].revision();
        assert_ne!(empty, r.cells()[1].revision(), "no two cells share one");
        r.add_window(1);
        r.add_window(2);
        r.add_window(3);
        let three = r.cells()[0].revision();
        assert_ne!(three, empty);
        assert!(r.cycle_share());
        assert!(r.set_seam_ratio(0, 0, 1.0 / 3.0));
        assert_eq!(
            r.cells()[0].revision(),
            three,
            "a share is no new laying out"
        );

        r.remove_window(&3);
        r.add_window(4);
        let again = r.cells()[0].revision();
        assert_ne!(again, three, "as many tiles as before, laid out anew");
        assert!(r.move_tile(Dir::Left));
        assert_ne!(r.cells()[0].revision(), again, "two tiles traded places");
        let before = r.cells()[0].revision();
        r.cycle_tile_mode();
        assert_ne!(r.cells()[0].revision(), before);
        assert_ne!(r.cells()[1].revision(), r.cells()[0].revision());
    }

    #[test]
    fn keys_move_among_a_main_tile_and_the_rest_as_they_lie() {
        let mut r = main_cell(3);
        assert_eq!(r.active_window(), Some(&3));
        assert!(r.focus(Dir::Right));
        assert_eq!(r.active_window(), Some(&1));
        assert!(r.focus(Dir::Down));
        assert_eq!(r.active_window(), Some(&2));
        assert!(r.move_tile(Dir::Left));
        assert_eq!(
            order(&r, 0),
            [2, 1, 3],
            "traded with the main tile, it is the main tile"
        );
        assert_eq!(r.active_window(), Some(&2));

        assert!(r.cycle_share());
        assert!((r.cells()[0].tiles().share(0).unwrap() - 1.0 / 3.0).abs() < 1e-9);
        r.focus(Dir::Right);
        assert!(
            r.resize_active(1),
            "widening one of the rest narrows the main tile"
        );
        assert!((r.cells()[0].tiles().share(0).unwrap() - 1.0 / 6.0).abs() < 1e-9);
    }

    #[test]
    fn closing_a_main_tile_promotes_the_first_of_the_rest() {
        let mut r = main_cell(3);
        r.focus_window(&2);
        r.remove_window(&3);
        assert_eq!(order(&r, 0), [1, 2]);
        assert_eq!(
            r.active_window(),
            Some(&2),
            "the focus was elsewhere and stays"
        );
        r.focus_window(&1);
        r.remove_window(&1);
        assert_eq!(
            r.active_window(),
            Some(&2),
            "the new main tile takes a closed main tile's focus"
        );
    }

    #[test]
    fn a_tile_lands_on_a_side_of_a_main_tile_cell_as_a_place_in_its_order() {
        let mut r = main_cell(4);
        assert_eq!(order(&r, 0), [4, 1, 2, 3]);
        let at = |index| Some(Landing::At { cell: 0, index });
        let side = |d| Zone::Side(d);

        assert_eq!(
            r.landing(Some(&3), &4, side(Dir::Right)),
            at(1),
            "the rest's side"
        );
        assert_eq!(
            r.landing(Some(&3), &4, side(Dir::Left)),
            at(0),
            "as the main tile"
        );
        assert_eq!(r.landing(Some(&3), &4, side(Dir::Up)), at(0));
        assert_eq!(
            r.landing(Some(&1), &4, side(Dir::Right)),
            None,
            "already the first of the rest"
        );
        assert_eq!(r.landing(Some(&3), &1, side(Dir::Up)), at(1));
        assert_eq!(r.landing(Some(&3), &1, side(Dir::Down)), at(2));
        assert_eq!(
            r.landing(Some(&3), &2, side(Dir::Down)),
            None,
            "it is there already"
        );
        assert_eq!(r.landing(Some(&1), &3, side(Dir::Down)), at(3));
        assert_eq!(
            r.landing(Some(&3), &1, side(Dir::Right)),
            Some(Landing::Swap(1)),
            "no splitting that way: as on the middle"
        );
        assert_eq!(
            r.landing(Some(&2), &1, Zone::Middle),
            r.landing(Some(&2), &1, side(Dir::Up)),
            "trading with the tile next in order is taking its place"
        );
        assert_eq!(
            r.landing(Some(&4), &1, side(Dir::Up)),
            None,
            "the main tile stays the main tile"
        );
        assert_eq!(r.landing(Some(&4), &1, side(Dir::Down)), at(1));
        assert_eq!(
            r.landing(None, &1, Zone::Middle),
            at(4),
            "a new window goes after the rest"
        );
        assert_eq!(
            r.landing(None, &2, Zone::Middle),
            at(4),
            "whichever tile it is over"
        );
        assert_eq!(r.landing(None, &3, side(Dir::Down)), at(4));
        assert_eq!(r.landing(None, &3, side(Dir::Right)), at(4));
        assert_eq!(r.landing(None, &4, side(Dir::Left)), at(0));
        assert_eq!(r.landing(Some(&4), &4, Zone::Middle), None);

        assert!(r.drop_window(&3, &Landing::At { cell: 0, index: 0 }));
        assert_eq!(
            order(&r, 0),
            [3, 4, 1, 2],
            "the main tile before heads the rest"
        );
        assert_eq!(r.active_window(), Some(&3));
        assert!(!r.drop_window(&3, &Landing::At { cell: 0, index: 0 }));
        r.check().unwrap();
    }

    #[test]
    fn a_tile_from_another_cell_comes_into_a_main_tile_cell_from_any_side() {
        let mut r = grid(1, 3);
        r.go_to_cell(1);
        r.add_window(1);
        r.cycle_tile_mode();
        r.go_to_cell(0);
        r.add_window(7);
        assert_eq!(
            r.landing(Some(&7), &1, Zone::Side(Dir::Right)),
            Some(Landing::At { cell: 1, index: 1 })
        );
        let landing = r.landing(Some(&7), &1, Zone::Side(Dir::Left)).unwrap();
        assert_eq!(landing, Landing::At { cell: 1, index: 0 });
        assert_eq!(
            r.drop_rect(Some(&7), &landing),
            Some((1, Rect::new(0, 0, 800, 800)))
        );
        assert!(r.drop_window(&7, &landing));
        assert_eq!(order(&r, 1), [7, 1]);
        assert_eq!(r.current_cell(), 1);
        assert_eq!(
            r.landing(Some(&1), &7, Zone::Side(Dir::Up)),
            Some(Landing::At { cell: 1, index: 0 })
        );
    }

    #[test]
    fn binary_splits_land_as_they_did() {
        let mut r = grid(1, 1);
        r.add_window(1);
        r.add_window(2);
        assert_eq!(
            r.landing(Some(&1), &2, Zone::Middle),
            Some(Landing::Swap(2))
        );
        assert_eq!(r.landing(None, &2, Zone::Middle), Some(Landing::Share(2)));
        assert_eq!(
            r.landing(Some(&1), &2, Zone::Side(Dir::Up)),
            Some(Landing::Beside(2, Dir::Up))
        );
    }

    #[test]
    fn a_main_tile_cell_comes_back_in_its_saved_shape() {
        let mut r = main_cell(3);
        r.set_seam_ratio(0, 0, 0.5);
        let shape = r.cells()[0].tiles().shape().unwrap();
        assert_eq!(serde_json::to_string(&shape).unwrap(), r#"{"main":0.5}"#);
        assert_eq!(
            serde_json::from_str::<TileShape>(r#"{"main":0.5}"#).unwrap(),
            shape
        );
        let bsp: TileShape =
            serde_json::from_str(r#"{"split":{"ratio":0.5,"first":"leaf","second":"leaf"}}"#)
                .unwrap();
        assert_eq!(
            bsp.mode(),
            TileMode::Bsp,
            "what was saved before reads as it did"
        );

        let mut back = grid(1, 1);
        for w in [3, 1, 2] {
            back.add_window(w);
        }
        back.restore_cell(0, &shape, &[Some(3), None, Some(2)], 2, true);
        assert_eq!(
            order(&back, 0),
            [3, 2, 1],
            "the window not saved there comes after"
        );
        assert_eq!(back.cells()[0].own_mode(), Some(TileMode::Main));
        assert_eq!(back.cells()[0].tiles().share(0), Some(0.5));
        back.check().unwrap();
    }

    #[test]
    fn gaps_stand_between_tiles_and_at_the_cells_edge_and_leave_the_shares_alone() {
        let mut r = grid(1, 3);
        r.add_window(1);
        r.add_window(2);
        assert!(r.set_gaps(Gaps { tile: 10, edge: 20 }));
        assert!(!r.set_gaps(Gaps { tile: 10, edge: 20 }));
        assert_eq!(
            r.tile_rects(&r.cells()[0]),
            [Rect::new(20, 20, 575, 760), Rect::new(605, 20, 575, 760)]
        );
        assert_eq!(
            rects(&mut r),
            [
                (1, Rect::new(20, 20, 575, 760)),
                (2, Rect::new(605, 20, 575, 760))
            ]
        );
        assert_eq!(
            r.tile_parts(&r.cells()[0]),
            [Rect::new(0, 0, 585, 770), Rect::new(585, 0, 585, 770)],
            "the parts the tiles have meet edge to edge"
        );
        let seam = r.seams(0)[0];
        assert_eq!(seam.at, 600, "the line is the middle of the gap");
        assert_eq!(r.cells()[0].tiles().share(0), Some(0.5));

        assert_eq!(
            r.part_at(0, 599, 400),
            Some(0),
            "in the gap, left of the line"
        );
        assert_eq!(
            r.part_at(0, 600, 400),
            Some(1),
            "on the line, the later tile"
        );
        assert_eq!(r.part_at(0, 3, 3), Some(0), "in the gap at the edge");
        assert!(
            r.focus(Dir::Left),
            "the tile across the gap is the tile beside"
        );
        assert_eq!(r.active_window(), Some(&1));
        assert!(r.move_tile(Dir::Right));
        assert_eq!(order(&r, 0), [2, 1]);

        assert!(r.toggle_maximize());
        assert_eq!(
            r.tile_rects(&r.cells()[0])[1],
            Rect::new(20, 20, 1160, 760),
            "a tile filling its cell keeps the gap at the edge"
        );
        r.toggle_maximize();
        assert_eq!(
            r.drop_rect(None, &Landing::Into(1)),
            Some((1, Rect::new(20, 20, 1160, 760)))
        );
        assert_eq!(
            r.drop_rect(Some(&1), &Landing::Beside(2, Dir::Up)),
            Some((0, Rect::new(20, 20, 1160, 375))),
            "a landing is shown with its gaps"
        );
        r.check().unwrap();

        r.set_gaps(Gaps { tile: 5, edge: 0 });
        assert_eq!(
            r.tile_rects(&r.cells()[0]),
            [Rect::new(0, 0, 598, 800), Rect::new(603, 0, 597, 800)],
            "an odd gap is five pixels still, and none at the edge"
        );
    }

    #[test]
    fn a_small_tile_at_an_edge_with_less_gap_than_between_tiles_is_still_there() {
        let mut r = main_cell(2);
        for w in 3..=43 {
            r.add_window(w);
        }
        r.set_gaps(Gaps { tile: 40, edge: 0 });
        let tiles = r.tile_rects(&r.cells()[0]);
        assert_eq!(
            r.tile_parts(&r.cells()[0])[1].h,
            20,
            "all of it past the cell"
        );
        assert!(tiles.iter().all(|t| t.w > 0 && t.h > 0), "{tiles:?}");
        assert_eq!(
            tiles[1].y, 0,
            "the first of the rest lies at the cell's edge"
        );
        let seam = r.seams(0)[0];
        assert_eq!(
            r.seam_span(&seam),
            (0, 800),
            "a line ends where its cell does"
        );
        r.check().unwrap();
    }

    #[test]
    fn a_small_tile_gives_a_gap_no_more_than_a_quarter_of_itself() {
        let mut r = main_cell(2);
        for w in 3..=40 {
            r.add_window(w);
        }
        r.set_gaps(Gaps { tile: 40, edge: 40 });
        let tiles = r.tile_rects(&r.cells()[0]);
        assert_eq!(tiles.len(), 40);
        assert!(
            tiles.iter().all(|t| t.w > 0 && t.h >= 9),
            "{:?}",
            tiles.last()
        );
        r.check().unwrap();
    }

    fn any_grid(rng: &mut crate::bsp::tests::Rng) -> (usize, usize) {
        (1 + rng.below(3), 1 + rng.below(3))
    }

    #[test]
    fn operations_at_random_keep_the_model_whole() {
        let dirs = [Dir::Left, Dir::Right, Dir::Up, Dir::Down];
        let mut landings = 0;
        for seed in 0..1000 {
            let mut rng = crate::bsp::tests::Rng::new(seed);
            let mut r: Layout<u32> = Layout::default();
            let (rows, columns) = any_grid(&mut rng);
            r.set_grid(rows, columns);
            let mut windows: Vec<u32> = Vec::new();
            let mut next = 0;
            for step in 0..150 {
                let pick = |rng: &mut crate::bsp::tests::Rng, windows: &[u32]| {
                    windows.get(rng.below(windows.len())).copied()
                };
                let dir = [Dir::Left, Dir::Right, Dir::Up, Dir::Down][rng.below(4)];
                let op = rng.below(24);
                match op {
                    0..=2 if windows.len() < 10 => {
                        next += 1;
                        r.add_window(next);
                        windows.push(next);
                    }
                    3 | 4 => {
                        if let Some(w) = pick(&mut rng, &windows) {
                            assert!(r.remove_window(&w));
                            windows.retain(|&x| x != w);
                        }
                    }
                    5 => {
                        if let Some(w) = pick(&mut rng, &windows) {
                            assert!(r.focus_window(&w));
                            assert_eq!(
                                r.active_window(),
                                Some(&w),
                                "seed {seed} step {step}: focused"
                            );
                        }
                    }
                    6 => {
                        r.focus(dir);
                    }
                    7 => {
                        r.go(dir);
                    }
                    8 | 9 => {
                        r.move_tile(dir);
                    }
                    10 => {
                        r.go(dir);
                    }
                    11 => {
                        r.go_to_cell(rng.below(r.cells().len() + 1));
                    }
                    12 => {
                        match rng.below(3) {
                            0 => r.cycle_share(),
                            1 => r.resize_active(if rng.chance(2) { -1 } else { 1 }),
                            _ => r.toggle_maximize(),
                        };
                    }
                    13 if rng.chance(4) => {
                        let (rows, columns) = any_grid(&mut rng);
                        r.set_grid(rows, columns);
                    }
                    14 | 15 => {
                        if let Some(w) = pick(&mut rng, &windows) {
                            r.place(&w, rng.below(r.cells().len() + 1));
                        }
                    }
                    16 | 17 => {
                        let (Some(w), Some(target)) =
                            (pick(&mut rng, &windows), pick(&mut rng, &windows))
                        else {
                            continue;
                        };
                        let landing = match rng.below(4) {
                            0 => Landing::Swap(target),
                            1 => Landing::Beside(target, dirs[rng.below(4)]),
                            2 => Landing::Share(target),
                            _ => Landing::Into(rng.below(r.cells().len() + 1)),
                        };
                        let rect = r.drop_rect(Some(&w), &landing);
                        let moved = r.drop_window(&w, &landing);
                        if let Some((cell, _)) = rect {
                            assert!(
                                cell < r.cells().len(),
                                "seed {seed} step {step}: drop rect cell"
                            );
                        }
                        if moved {
                            landings += 1;
                            let (cell, tile) = r.locate(&w).unwrap();
                            let landed = (cell, r.tile_rects(&r.cells()[cell])[tile]);
                            assert_eq!(
                                rect,
                                Some(landed),
                                "seed {seed} step {step}: {landing:?} of {w} lands where it was shown"
                            );
                        }
                    }
                    18 => {
                        let index = rng.below(r.cells().len());
                        let splits = r.seams(index).len();
                        r.set_seam_ratio(index, rng.below(splits + 1), rng.below(13) as f64 / 12.0);
                    }
                    19 => {
                        let index = rng.below(r.cells().len());
                        if let Some(shape) = r.cells()[index].tiles().shape() {
                            let mut cell: Vec<Option<u32>> = r.cells()[index]
                                .windows()
                                .iter()
                                .map(|w| Some(*w))
                                .collect();
                            cell.reverse();
                            if rng.chance(2) {
                                cell[0] = None;
                            }
                            let active = rng.below(cell.len());
                            r.restore_cell(index, &shape, &cell, active, rng.chance(2));
                        }
                    }
                    20 => {
                        r.go_to_cell(rng.below(r.cells().len()));
                        let before = order(&r, r.current_cell()).len();
                        let focused = r.active_window().copied();
                        r.cycle_tile_mode();
                        assert_eq!(order(&r, r.current_cell()).len(), before);
                        assert_eq!(
                            r.active_window().copied(),
                            focused,
                            "seed {seed} step {step}: the focus stays on its window"
                        );
                    }
                    21 if rng.chance(2) => {
                        r.set_gaps(Gaps {
                            tile: rng.below(4) as i32 * 7,
                            edge: rng.below(4) as i32 * 9,
                        });
                    }
                    21 => {
                        r.set_policy(Policy {
                            mode: TileMode::ALL[rng.below(2)],
                            main: MainRule {
                                side: [MainSide::First, MainSide::Last][rng.below(2)],
                                new: [MainNew::Rest, MainNew::Main][rng.below(2)],
                            },
                            main_share: (2 + rng.below(3)) as f64 / 6.0,
                        });
                    }
                    22 | 23 => {
                        let (Some(w), Some(target)) =
                            (pick(&mut rng, &windows), pick(&mut rng, &windows))
                        else {
                            continue;
                        };
                        let zone = match rng.below(5) {
                            4 => Zone::Middle,
                            side => Zone::Side(dirs[side]),
                        };
                        let Some(landing) = r.landing(Some(&w), &target, zone) else {
                            continue;
                        };
                        let before: Vec<Vec<u32>> =
                            (0..r.cells().len()).map(|i| order(&r, i)).collect();
                        let rect = r.drop_rect(Some(&w), &landing);
                        assert!(
                            r.drop_window(&w, &landing),
                            "seed {seed} step {step}: {landing:?} of {w} is a landing"
                        );
                        if matches!(landing, Landing::At { .. }) {
                            let after: Vec<Vec<u32>> =
                                (0..r.cells().len()).map(|i| order(&r, i)).collect();
                            assert_ne!(
                                before, after,
                                "seed {seed} step {step}: {landing:?} of {w} changes something"
                            );
                        }
                        landings += 1;
                        let (cell, tile) = r.locate(&w).unwrap();
                        assert_eq!(
                            rect,
                            Some((cell, r.tile_rects(&r.cells()[cell])[tile])),
                            "seed {seed} step {step}: {landing:?} of {w} lands where it was shown"
                        );
                    }
                    _ => {
                        let (w, h) = if rng.chance(2) {
                            (1600, 1000)
                        } else {
                            (800, 1280)
                        };
                        {
                            let top = rng.below(2) as i32 * 40;
                            r.arrange(
                                w,
                                h,
                                crate::bsp::Rect {
                                    x: 0,
                                    y: top,
                                    w,
                                    h: h - top,
                                },
                            );
                        }
                    }
                }
                if let Err(err) = r.check() {
                    panic!("seed {seed} step {step} op {op}: {err}");
                }
                let mut held: Vec<u32> = r.windows().copied().collect();
                held.sort_unstable();
                assert_eq!(
                    held, windows,
                    "seed {seed} step {step} op {op}: the windows"
                );
            }
        }
        assert!(
            landings > 1000,
            "drops compared with their preview: {landings}"
        );
    }

    #[test]
    fn a_swap_onto_a_maximized_tile_lands_where_it_was_shown() {
        let mut r = grid(1, 1);
        r.add_window(1);
        r.add_window(2);
        assert!(r.toggle_maximize());
        let shown = r.drop_rect(Some(&1), &Landing::Swap(2));
        assert!(r.drop_window(&1, &Landing::Swap(2)));
        let (cell, tile) = r.locate(&1).unwrap();
        assert_eq!(shown, Some((cell, r.tile_rects(&r.cells()[cell])[tile])));
    }
}
