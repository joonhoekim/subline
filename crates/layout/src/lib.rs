//! The window model: workspaces of columns along a ribbon, or a grid of cells tiled as binary
//! splits, and the form a session saves it in. Generic over the window, it knows no compositor
//! and no backend.

pub mod bsp;
pub mod session;

use serde::{Deserialize, Serialize};
use subline_grid::Grid;

use crate::bsp::{Dir, Node, Rect, Shape};

/// Saved by name in the session file.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ColumnWidth {
    Third,
    Half,
    TwoThirds,
    FiveSixths,
    Full,
}

impl ColumnWidth {
    pub fn next(self) -> Self {
        match self {
            Self::Third => Self::Half,
            Self::Half => Self::TwoThirds,
            Self::TwoThirds | Self::FiveSixths => Self::Full,
            Self::Full => Self::Third,
        }
    }

    fn sixths(self) -> i32 {
        match self {
            Self::Third => 2,
            Self::Half => 3,
            Self::TwoThirds => 4,
            Self::FiveSixths => 5,
            Self::Full => 6,
        }
    }

    /// A sixth of the screen wider or narrower, between a third and the whole.
    pub fn step(self, delta: i32) -> Option<Self> {
        [Self::Third, Self::Half, Self::TwoThirds, Self::FiveSixths, Self::Full].into_iter().find(|w| w.sixths() == self.sixths() + delta)
    }

    pub fn pixels(self, view_width: i32) -> i32 {
        view_width * self.sixths() / 6
    }
}

#[derive(Debug)]
pub struct Column<W> {
    pub window: W,
    pub width: ColumnWidth,
}

/// A workspace's windows: columns along a ribbon, or in grid mode a cell's tiles, which then
/// also stand in the columns, in the tiles' order. `maximized`: the focused tile fills the cell,
/// the others behind it.
/// A workspace of the ribbon, or in grid mode a cell: the grid keeps its cells as workspaces, row
/// by row, so code for either mode walks the same list.
#[derive(Debug)]
pub struct Workspace<W> {
    columns: Vec<Column<W>>,
    active: usize,
    view_x: i32,
    tiles: Option<Node<W>>,
    maximized: bool,
}

impl<W> Default for Workspace<W> {
    fn default() -> Self {
        Self { columns: Vec::new(), active: 0, view_x: 0, tiles: None, maximized: false }
    }
}

impl<W> Workspace<W> {
    pub fn columns(&self) -> &[Column<W>] {
        &self.columns
    }

    pub fn active_column(&self) -> usize {
        self.active
    }

    pub fn tiles(&self) -> Option<&Node<W>> {
        self.tiles.as_ref()
    }

    pub fn maximized(&self) -> bool {
        self.maximized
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
        let mut rects = self.tiles.as_ref().map(|t| t.rects(area)).unwrap_or_default();
        if self.maximized
            && let Some(r) = rects.get_mut(self.active)
        {
            *r = area;
        }
        rects
    }

    fn column_x(&self, index: usize, view_width: i32) -> i32 {
        self.columns[..index].iter().map(|c| c.width.pixels(view_width)).sum()
    }

    fn scroll_to_active(&mut self, view_width: i32) {
        if self.columns.is_empty() {
            self.view_x = 0;
            return;
        }
        let x = self.column_x(self.active, view_width);
        let w = self.columns[self.active].width.pixels(view_width);
        if x < self.view_x {
            self.view_x = x;
        } else if x + w > self.view_x + view_width {
            self.view_x = x + w - view_width;
        }
        let total = self.column_x(self.columns.len(), view_width);
        self.view_x = self.view_x.clamp(0, (total - view_width).max(0));
    }
}

impl<W: Clone> Workspace<W> {
    fn sync(&mut self) {
        self.columns = self.tiles.iter().flat_map(|t| t.leaves()).map(|w| Column { window: w.clone(), width: ColumnWidth::Full }).collect();
        self.active = self.active.min(self.columns.len().saturating_sub(1));
        self.view_x = 0;
    }

    /// The focused tile shares its place with `window`, which takes the focus.
    fn tile_add(&mut self, window: W) {
        self.maximized = false;
        self.tiles = Some(match self.tiles.take() {
            None => {
                self.active = 0;
                Node::Leaf(window)
            }
            Some(tiles) => {
                let (tiles, index) = tiles.split(self.active, window);
                self.active = index;
                tiles
            }
        });
        self.sync();
    }

    fn tile_remove(&mut self, index: usize) -> Option<W> {
        let (rest, window, heir) = self.tiles.take()?.remove(index);
        self.tiles = rest;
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
    /// On the row a horizontal move slides; the rows above and below keep their own scroll.
    pub scrolls: bool,
    /// What moves apart as one when the overview spreads the workspaces: the column itself, or
    /// the whole grid cell.
    pub cell: Rect,
}

impl Placement {
    #[inline]
    pub fn rect(&self) -> Rect {
        Rect::new(self.x, self.y, self.width, self.height)
    }
}

/// Where a window is put by hand: in grid mode trading places with a tile, beside one on a
/// side, sharing one as a new window would, or into a cell; on a ribbon at a column's place.
#[derive(Debug, Clone, PartialEq)]
pub enum Landing<W> {
    Swap(W),
    Beside(W, Dir),
    Share(W),
    Into(usize),
    Column { workspace: usize, column: usize },
}

/// What `fit_min` did to a tile.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Fit {
    /// Nothing to do: it already was that large, or the window has no tile.
    Already,
    Grew,
    /// Still smaller on some axis, grown or not: no split could give enough.
    Short,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    /// Workspaces stack downward with an empty one kept at the bottom; emptied ones are dropped
    /// when left.
    Dynamic,
    /// Exactly that many, empty or not.
    Fixed(usize),
    /// Screen-sized cells in rows and columns, numbered row by row, each holding tiles.
    Grid { rows: usize, columns: usize },
}

/// A grid's arrangement of windows: workspaces in a ribbon, or cells in rows and columns.
#[derive(Debug)]
pub struct Layout<W> {
    workspaces: Vec<Workspace<W>>,
    active: usize,
    mode: Mode,
    /// A grid cell's size as last laid out, for finding the tiles beside each other.
    cell: (i32, i32),
}

impl<W> Default for Layout<W> {
    fn default() -> Self {
        Self { workspaces: vec![Workspace::default()], active: 0, mode: Mode::Dynamic, cell: (1600, 1000) }
    }
}

/// Leaf `index` of `tiles` in `area` grown to at least `min`, split by split, as far as `least`
/// lets the others go.
fn fit_leaf<W>(tiles: &mut Node<W>, index: usize, area: Rect, min: (i32, i32), least: &impl Fn(&W) -> (i32, i32)) -> Fit {
    let short = |r: Rect, by: i32| r.w + by < min.0 || r.h + by < min.1;
    let mut grew = false;
    for _ in 0..2 * tiles.len() {
        let Some(leaf) = tiles.rects(area).get(index).copied() else { return Fit::Already };
        if !short(leaf, 0) || !tiles.grow_to(index, area, leaf, min, least) {
            break;
        }
        grew = true;
    }
    if short(tiles.rects(area)[index], 1) {
        Fit::Short
    } else if grew {
        Fit::Grew
    } else {
        Fit::Already
    }
}

/// A tile's share of its split steps through these.
const SHARES: [f64; 3] = [1.0 / 3.0, 1.0 / 2.0, 2.0 / 3.0];

impl<W: PartialEq + Clone> Layout<W> {
    pub fn workspaces(&self) -> &[Workspace<W>] {
        &self.workspaces
    }

    pub fn active_workspace(&self) -> usize {
        self.active
    }

    pub fn mode(&self) -> Mode {
        self.mode
    }

    /// Rows and columns, in grid mode.
    pub fn grid(&self) -> Option<(usize, usize)> {
        match self.mode {
            Mode::Grid { rows, columns } => Some((rows, columns)),
            _ => None,
        }
    }

    /// Empty workspaces stay and show home: fixed and grid.
    pub fn kept(&self) -> bool {
        self.mode != Mode::Dynamic
    }

    /// Row and column of workspace `index`; outside grid mode each workspace is a row.
    pub fn cell_of(&self, index: usize) -> (usize, usize) {
        match self.grid() {
            Some(grid) => Grid::from(grid).cell_of(index),
            None => (index, 0),
        }
    }

    fn cell_area(&self) -> Rect {
        Rect { x: 0, y: 0, w: self.cell.0, h: self.cell.1 }
    }

    /// In grid mode, the cell `dx` columns and `dy` rows from the current one, if there is one.
    pub fn cell_beside(&self, dx: isize, dy: isize) -> Option<usize> {
        Grid::from(self.grid()?).beside(self.active, dx, dy)
    }

    fn cell_towards(&self, dir: Dir) -> Option<usize> {
        let (dx, dy) = dir.delta();
        self.cell_beside(dx, dy)
    }

    /// Fixed counts keep that many workspaces: those past it give their windows to the last one
    /// kept, in order, and missing ones are added empty. A grid with fewer rows or columns moves
    /// the windows of the cells that go into the nearest cell kept. Going back to stacking
    /// normalizes.
    pub fn set_mode(&mut self, mode: Mode) {
        let mode = match mode {
            Mode::Fixed(count) => Mode::Fixed(count.max(1)),
            Mode::Grid { rows, columns } => Mode::Grid { rows: rows.max(1), columns: columns.max(1) },
            Mode::Dynamic => Mode::Dynamic,
        };
        if mode == self.mode {
            return;
        }
        if let Mode::Grid { rows, columns } = mode {
            self.to_grid(rows, columns);
            return;
        }
        for ws in &mut self.workspaces {
            ws.tiles = None;
            ws.maximized = false;
        }
        self.mode = mode;
        let Mode::Fixed(count) = mode else {
            self.normalize();
            return;
        };
        if self.workspaces.len() > count {
            let mut at = self.workspaces[count - 1].columns.len();
            let (mut moved, mut focus) = (Vec::new(), None);
            for (i, ws) in self.workspaces.drain(count..).enumerate() {
                if count + i == self.active && !ws.columns.is_empty() {
                    focus = Some(at + ws.active);
                }
                at += ws.columns.len();
                moved.extend(ws.columns);
            }
            let last = &mut self.workspaces[count - 1];
            if let Some(focus) = focus {
                last.active = focus;
            } else if last.columns.is_empty() {
                last.active = 0;
            }
            last.columns.extend(moved);
            self.active = self.active.min(count - 1);
        }
        self.workspaces.resize_with(count, Workspace::default);
    }

    /// Each cell keeps its place relative to the middle if it is still there; the others go into
    /// the nearest one kept,
    /// after what is there. From a ribbon the workspaces fill the cells row by row.
    fn to_grid(&mut self, rows: usize, columns: usize) {
        let before = self.grid().map(Grid::from);
        let focused = self.active_window().cloned();
        let target = |i: usize| Grid::new(rows, columns).cell_from(i, before);
        let mut cells: Vec<Workspace<W>> = (0..rows * columns).map(|_| Workspace::default()).collect();
        for (i, ws) in std::mem::take(&mut self.workspaces).into_iter().enumerate() {
            let cell = &mut cells[target(i)];
            let fresh = cell.columns.is_empty();
            if fresh && ws.tiles.is_some() {
                *cell = Workspace { tiles: ws.tiles, active: ws.active, ..Workspace::default() };
                cell.sync();
                continue;
            }
            for column in ws.columns {
                cell.tile_add(column.window);
            }
            if fresh {
                cell.active = ws.active.min(cell.columns.len().saturating_sub(1));
            }
        }
        self.workspaces = cells;
        self.active = target(self.active);
        self.mode = Mode::Grid { rows, columns };
        if let Some(window) = focused {
            self.focus_window(&window);
        }
    }

    pub fn active_is_empty(&self) -> bool {
        self.workspaces[self.active].columns.is_empty()
    }

    pub fn active_window(&self) -> Option<&W> {
        let ws = &self.workspaces[self.active];
        ws.columns.get(ws.active).map(|c| &c.window)
    }

    pub fn windows(&self) -> impl Iterator<Item = &W> {
        self.workspaces.iter().flat_map(|ws| ws.columns.iter().map(|c| &c.window))
    }

    /// The tiles filling their cells, in front of the others there.
    pub fn maximized_windows(&self) -> impl Iterator<Item = &W> {
        self.workspaces.iter().filter(|ws| ws.maximized).filter_map(|ws| ws.columns.get(ws.active).map(|c| &c.window))
    }

    /// Right of the current column, or in grid mode sharing the focused tile.
    pub fn add_window(&mut self, window: W, width: ColumnWidth) {
        let grid = self.grid().is_some();
        let ws = &mut self.workspaces[self.active];
        if grid {
            ws.tile_add(window);
            return;
        }
        let index = if ws.columns.is_empty() { 0 } else { ws.active + 1 };
        ws.columns.insert(index, Column { window, width });
        ws.active = index;
        self.normalize();
    }

    /// A cell's tiles within it, in order, a maximized one filling it; none outside grid mode.
    pub fn tile_rects(&self, cell: &Workspace<W>) -> Vec<Rect> {
        cell.tile_rects(self.cell_area())
    }

    /// In grid mode, the place within the current cell a new window would get.
    pub fn incoming_tile(&self) -> Option<Rect> {
        self.grid()?;
        let ws = &self.workspaces[self.active];
        let Some(tiles) = &ws.tiles else { return Some(self.cell_area()) };
        let (split, index) = tiles.clone().split(ws.active, ws.columns[ws.active].window.clone());
        split.rects(self.cell_area()).get(index).copied()
    }

    /// `window` moved to `column` of `workspace` at `width`; with `new`, into a workspace of
    /// its own put in at that index, the others moving down. In grid mode, into cell
    /// `workspace` as a new window there would go.
    pub fn place(&mut self, window: &W, workspace: usize, column: usize, width: ColumnWidth, new: bool) {
        self.remove_window(window);
        // The empty one at the bottom stays at the bottom; fixed ones end at the last.
        let workspace = workspace.min(self.workspaces.len() - 1);
        if self.grid().is_some() {
            self.workspaces[workspace].tile_add(window.clone());
            return;
        }
        if new && self.mode == Mode::Dynamic && !self.workspaces[workspace].columns.is_empty() {
            self.workspaces.insert(workspace, Workspace::default());
            if self.active >= workspace {
                self.active += 1;
            }
        }
        let ws = &mut self.workspaces[workspace];
        let index = column.min(ws.columns.len());
        ws.columns.insert(index, Column { window: window.clone(), width });
        self.normalize();
    }

    /// Cell `index`'s tiles laid out again as `shape`, filled with `windows` in order; those not
    /// in the cell give their place up, and any other window there is added after. The focus
    /// goes to the `active`-th, or the nearest before it that is there.
    pub fn restore_cell(&mut self, index: usize, shape: &Shape, windows: &[Option<W>], active: usize) {
        if self.grid().is_none() || index >= self.workspaces.len() {
            return;
        }
        let ws = &mut self.workspaces[index];
        let present: Vec<Option<W>> = windows.iter().map(|w| w.clone().filter(|w| ws.columns.iter().any(|c| &c.window == w))).collect();
        let others: Vec<W> = ws.columns.iter().map(|c| c.window.clone()).filter(|w| !present.contains(&Some(w.clone()))).collect();
        let focus = present.iter().take(active + 1).filter(|w| w.is_some()).count().saturating_sub(1);
        ws.tiles = Node::from_shape(shape, &mut present.into_iter());
        ws.active = focus;
        ws.maximized = false;
        ws.sync();
        for window in others {
            ws.tile_add(window);
        }
    }

    pub fn set_width(&mut self, window: &W, width: ColumnWidth) {
        if self.grid().is_some() {
            return;
        }
        if let Some(column) = self.workspaces.iter_mut().flat_map(|ws| ws.columns.iter_mut()).find(|c| &c.window == window) {
            column.width = width;
        }
    }

    pub fn remove_window(&mut self, window: &W) -> bool {
        for ws in &mut self.workspaces {
            if let Some(index) = ws.columns.iter().position(|c| &c.window == window) {
                if ws.tiles.is_some() {
                    ws.tile_remove(index);
                    return true;
                }
                ws.columns.remove(index);
                if index <= ws.active {
                    ws.active = ws.active.saturating_sub(1);
                }
                self.normalize();
                return true;
            }
        }
        false
    }

    pub fn focus_window(&mut self, window: &W) -> bool {
        for (wi, ws) in self.workspaces.iter_mut().enumerate() {
            if let Some(index) = ws.columns.iter().position(|c| &c.window == window) {
                ws.set_active(index);
                self.active = wi;
                self.normalize();
                return true;
            }
        }
        false
    }

    /// The next column; in grid mode the tile beside, or past the cell's edge the next cell.
    pub fn focus_column(&mut self, delta: isize) -> bool {
        if self.grid().is_some() {
            return Dir::from_delta(delta, 0).is_some_and(|dir| self.focus_towards(dir));
        }
        let ws = &mut self.workspaces[self.active];
        let Some(target) = ws.active.checked_add_signed(delta) else {
            return false;
        };
        if target >= ws.columns.len() {
            return false;
        }
        ws.active = target;
        true
    }

    /// The next workspace; in grid mode the tile above or below, or past the cell's edge the
    /// next cell.
    pub fn focus_workspace(&mut self, delta: isize) -> bool {
        if self.grid().is_some() {
            return Dir::from_delta(0, delta).is_some_and(|dir| self.focus_towards(dir));
        }
        let Some(target) = self.active.checked_add_signed(delta) else {
            return false;
        };
        if target >= self.workspaces.len() {
            return false;
        }
        self.active = target;
        self.normalize();
        true
    }

    /// Where a swipe goes: the next column or workspace, or in grid mode the next cell whatever
    /// its tiles, with the one focused there.
    pub fn go(&mut self, horizontal: bool, delta: isize) -> bool {
        if self.grid().is_none() {
            return if horizontal { self.focus_column(delta) } else { self.focus_workspace(delta) };
        }
        let (dx, dy) = if horizontal { (delta, 0) } else { (0, delta) };
        match self.cell_beside(dx, dy) {
            Some(cell) => {
                self.active = cell;
                true
            }
            None => false,
        }
    }

    /// Going into the next cell, the tile at the edge come in through, level with the one left.
    fn focus_towards(&mut self, dir: Dir) -> bool {
        let area = self.cell_area();
        let sideways = matches!(dir, Dir::Left | Dir::Right);
        let ws = &mut self.workspaces[self.active];
        let mut along = if sideways { area.h as f64 / 2.0 } else { area.w as f64 / 2.0 };
        if let Some(tiles) = &ws.tiles {
            let rects = tiles.rects(area);
            if let Some(next) = subline_grid::neighbor(&rects, ws.active, dir) {
                ws.set_active(next);
                return true;
            }
            let r = rects[ws.active];
            along = if sideways { r.y as f64 + r.h as f64 / 2.0 } else { r.x as f64 + r.w as f64 / 2.0 };
        }
        let Some(target) = self.cell_towards(dir) else { return false };
        self.active = target;
        let to = &mut self.workspaces[target];
        // A maximized tile covers its whole cell: that is the one come into.
        if let Some(entered) = to.tiles.as_ref().filter(|_| !to.maximized).and_then(|t| subline_grid::entered(&t.rects(area), area, dir, along)) {
            to.active = entered;
        }
        true
    }

    /// The focused tile trades places with the one beside it, or past the cell's edge goes into
    /// the next cell, sharing the tile focused there; the focus goes with it.
    fn move_towards(&mut self, dir: Dir) -> bool {
        let area = self.cell_area();
        let target = self.cell_towards(dir);
        let ws = &mut self.workspaces[self.active];
        let Some(tiles) = &mut ws.tiles else { return false };
        if let Some(next) = subline_grid::neighbor(&tiles.rects(area), ws.active, dir) {
            tiles.swap(ws.active, next);
            ws.active = next;
            ws.maximized = false;
            ws.sync();
            return true;
        }
        let Some(target) = target else { return false };
        let Some(window) = ws.tile_remove(ws.active) else { return false };
        self.workspaces[target].tile_add(window);
        self.active = target;
        true
    }

    pub fn move_column(&mut self, delta: isize) -> bool {
        if self.grid().is_some() {
            return Dir::from_delta(delta, 0).is_some_and(|dir| self.move_towards(dir));
        }
        let ws = &mut self.workspaces[self.active];
        let Some(target) = ws.active.checked_add_signed(delta).filter(|&t| t < ws.columns.len()) else {
            return false;
        };
        ws.columns.swap(ws.active, target);
        ws.active = target;
        true
    }

    /// Takes the active column to the workspace `delta` away, beside that workspace's active
    /// column, and goes with it. In grid mode the tile goes up or down as `move_column` goes
    /// sideways.
    pub fn move_column_to_workspace(&mut self, delta: isize) -> bool {
        if self.grid().is_some() {
            return Dir::from_delta(0, delta).is_some_and(|dir| self.move_towards(dir));
        }
        let Some(target) = self.active.checked_add_signed(delta).filter(|&t| t < self.workspaces.len()) else {
            return false;
        };
        let ws = &mut self.workspaces[self.active];
        if ws.columns.is_empty() {
            return false;
        }
        let column = ws.columns.remove(ws.active);
        ws.active = ws.active.min(ws.columns.len().saturating_sub(1));
        let to = &mut self.workspaces[target];
        let index = if to.columns.is_empty() { 0 } else { to.active + 1 };
        to.columns.insert(index, column);
        to.active = index;
        self.active = target;
        self.normalize();
        true
    }

    /// Goes to workspace `index` (0-based; grid cells row by row), if there is one.
    pub fn focus_workspace_at(&mut self, index: usize) -> bool {
        if index >= self.workspaces.len() || index == self.active {
            return false;
        }
        self.active = index;
        self.normalize();
        true
    }

    /// The next width preset; in grid mode the focused tile's next share of its split.
    pub fn cycle_active_width(&mut self) -> bool {
        let ws = &mut self.workspaces[self.active];
        if let Some(tiles) = &mut ws.tiles {
            let Some(share) = tiles.share(ws.active) else { return false };
            let next = SHARES.into_iter().find(|s| *s > share + 1e-6).unwrap_or(SHARES[0]);
            return tiles.set_share(ws.active, next);
        }
        let Some(column) = ws.columns.get_mut(ws.active) else {
            return false;
        };
        column.width = column.width.next();
        true
    }

    /// A sixth of the screen wider or narrower; in grid mode a sixth more or less of the
    /// focused tile's split.
    pub fn resize_active(&mut self, delta: i32) -> bool {
        let ws = &mut self.workspaces[self.active];
        if let Some(tiles) = &mut ws.tiles {
            let Some(share) = tiles.share(ws.active) else { return false };
            return tiles.set_share(ws.active, ((share * 6.0).round() + delta as f64) / 6.0);
        }
        let Some(column) = ws.columns.get_mut(ws.active) else {
            return false;
        };
        match column.width.step(delta) {
            Some(width) => {
                column.width = width;
                true
            }
            None => false,
        }
    }

    /// In grid mode the focused tile fills its cell, or goes back to its place in the split.
    pub fn toggle_maximize(&mut self) -> bool {
        let ws = &mut self.workspaces[self.active];
        let tiles = ws.tiles.as_ref().map_or(0, |t| t.len());
        if !ws.maximized && tiles < 2 {
            return false;
        }
        ws.maximized = !ws.maximized;
        true
    }

    /// In grid mode, `window`'s tile grown to at least `min` (px of the cell as last laid out),
    /// each axis by the nearest split that way that can still move, no other tile made smaller
    /// than `least` says.
    pub fn fit_min(&mut self, window: &W, min: (i32, i32), least: impl Fn(&W) -> (i32, i32)) -> Fit {
        let area = self.cell_area();
        let Some((cell, index)) = self.locate(window) else { return Fit::Already };
        let ws = &mut self.workspaces[cell];
        let Some(tiles) = &mut ws.tiles else { return Fit::Already };
        fit_leaf(tiles, index, area, min, &least)
    }

    /// In grid mode, every tiled window's tile grown to what `min` says it needs, in a cell of
    /// `cell` px, none taken below that of another; true if a tile grew.
    pub fn fit_mins(&mut self, cell: (i32, i32), min: impl Fn(&W) -> (i32, i32)) -> bool {
        if self.grid().is_none() {
            return false;
        }
        self.cell = cell;
        let windows: Vec<W> = self.workspaces.iter().filter(|ws| ws.columns.len() > 1).flat_map(|ws| ws.columns.iter().map(|c| c.window.clone())).collect();
        let mut grew = false;
        for window in windows {
            let need = min(&window);
            if need != (0, 0) {
                grew |= self.fit_min(&window, need, &min) == Fit::Grew;
            }
        }
        grew
    }

    /// In grid mode, whether cell `index` (at the size last laid out) cannot give each of its
    /// windows what `min` says it needs, however its splits move.
    pub fn cramped(&self, index: usize, min: impl Fn(&W) -> (i32, i32)) -> bool {
        let Some(ws) = self.workspaces.get(index).filter(|ws| ws.columns.len() > 1) else { return false };
        let Some(mut tiles) = ws.tiles.clone() else { return false };
        let area = self.cell_area();
        let needs: Vec<(i32, i32)> = ws.columns.iter().map(|c| min(&c.window)).collect();
        for (i, &need) in needs.iter().enumerate() {
            fit_leaf(&mut tiles, i, area, need, &min);
        }
        tiles.rects(area).iter().zip(&needs).any(|(r, need)| r.w + 1 < need.0 || r.h + 1 < need.1)
    }

    /// In grid mode, the first empty cell after `from`, going on from the first after the last.
    pub fn empty_cell_after(&self, from: usize) -> Option<usize> {
        self.grid()?;
        let n = self.workspaces.len();
        (1..n).map(|k| (from + k) % n).find(|&i| self.workspaces[i].columns.is_empty())
    }

    /// The lines between cell `index`'s tiles, in the cell; none while one is maximized.
    pub fn seams(&self, index: usize) -> Vec<bsp::Seam> {
        match self.workspaces.get(index) {
            Some(ws) if !ws.maximized => ws.tiles.as_ref().map(|t| t.seams(self.cell_area())).unwrap_or_default(),
            _ => Vec::new(),
        }
    }

    pub fn seam_ratio(&mut self, index: usize, split: usize) -> Option<f64> {
        self.workspaces.get_mut(index)?.tiles.as_mut()?.ratio(split)
    }

    pub fn set_seam_ratio(&mut self, index: usize, split: usize, ratio: f64) -> bool {
        self.workspaces.get_mut(index).and_then(|ws| ws.tiles.as_mut()).is_some_and(|t| t.set_ratio(split, ratio))
    }

    /// The workspace and column (in grid mode the tile) `window` is in.
    pub fn locate(&self, window: &W) -> Option<(usize, usize)> {
        self.workspaces.iter().enumerate().find_map(|(wi, ws)| ws.columns.iter().position(|c| &c.window == window).map(|ci| (wi, ci)))
    }

    /// `window` put where `drop` says; it keeps the focus and its workspace or cell becomes the
    /// current one. False if nothing would change.
    pub fn drop_window(&mut self, window: &W, drop: &Landing<W>) -> bool {
        let Some((from, at)) = self.locate(window) else { return false };
        let grid = self.grid().is_some();
        match drop {
            Landing::Swap(target) => {
                let Some((to, ti)) = self.locate(target).filter(|_| target != window) else { return false };
                if !grid {
                    self.workspaces[from].columns[at].window = target.clone();
                    self.workspaces[to].columns[ti].window = window.clone();
                    self.workspaces[to].active = ti;
                    self.active = to;
                    self.normalize();
                    return true;
                }
                if from == to {
                    let ws = &mut self.workspaces[to];
                    ws.tiles.as_mut().expect("tiles").swap(at, ti);
                } else {
                    *self.workspaces[from].tiles.as_mut().and_then(|t| t.leaf_mut(at)).expect("tile") = target.clone();
                    *self.workspaces[to].tiles.as_mut().and_then(|t| t.leaf_mut(ti)).expect("tile") = window.clone();
                    self.workspaces[from].maximized = false;
                    self.workspaces[from].sync();
                }
                let ws = &mut self.workspaces[to];
                ws.maximized = false;
                ws.active = ti;
                ws.sync();
                self.active = to;
                true
            }
            Landing::Beside(target, dir) => {
                if !grid || target == window || self.locate(target).is_none() {
                    return false;
                }
                self.workspaces[from].tile_remove(at);
                let (to, ti) = self.locate(target).expect("still there");
                let area = self.cell_area();
                let ws = &mut self.workspaces[to];
                let tiles = ws.tiles.take().expect("tiles");
                let flip = dir.horizontal() != bsp::side_by_side(&tiles.rects(area)[ti], false);
                let (tiles, index) = tiles.split_with(ti, window.clone(), dir.first(), flip);
                ws.tiles = Some(tiles);
                ws.maximized = false;
                ws.active = index;
                ws.sync();
                self.active = to;
                true
            }
            Landing::Share(target) => {
                if !grid || target == window || self.locate(target).is_none() {
                    return false;
                }
                self.workspaces[from].tile_remove(at);
                let (to, ti) = self.locate(target).expect("still there");
                let ws = &mut self.workspaces[to];
                ws.active = ti;
                ws.tile_add(window.clone());
                self.active = to;
                true
            }
            Landing::Into(cell) => {
                if !grid || *cell == from || *cell >= self.workspaces.len() {
                    return false;
                }
                self.workspaces[from].tile_remove(at);
                self.workspaces[*cell].tile_add(window.clone());
                self.active = *cell;
                true
            }
            Landing::Column { workspace, column } => {
                let to = (*workspace).min(self.workspaces.len() - 1);
                let index = if to == from && at < *column { column - 1 } else { *column };
                if grid || (to == from && index == at) {
                    return false;
                }
                let ws = &mut self.workspaces[from];
                let moved = ws.columns.remove(at);
                if at < ws.active || ws.active >= ws.columns.len() {
                    ws.active = ws.active.saturating_sub(1);
                }
                let ws = &mut self.workspaces[to];
                let index = index.min(ws.columns.len());
                ws.columns.insert(index, moved);
                ws.active = index;
                self.active = to;
                self.normalize();
                true
            }
        }
    }

    /// In grid mode, the cell and the place in it (cell coordinates) `window`, or a new window
    /// if none, would take if dropped as `drop` says.
    pub fn drop_rect(&self, window: Option<&W>, drop: &Landing<W>) -> Option<(usize, Rect)> {
        self.grid()?;
        let area = self.cell_area();
        let from = window.and_then(|w| self.locate(w));
        // The cell's tiles with the window taken out, if it is there; the target's place in them.
        let without = |cell: usize, target: &W| -> Option<(Node<Option<W>>, usize)> {
            let tiles = self.workspaces[cell].tiles.clone()?.map(&mut |w| Some(w));
            let tiles = match from {
                Some((wi, at)) if wi == cell => tiles.remove(at).0?,
                _ => tiles,
            };
            let index = tiles.leaves().iter().position(|w| w.as_ref() == Some(target))?;
            Some((tiles, index))
        };
        match drop {
            Landing::Swap(target) => {
                let (cell, ti) = self.locate(target)?;
                Some((cell, self.workspaces[cell].tile_rects(area)[ti]))
            }
            Landing::Beside(target, dir) => {
                let (cell, _) = self.locate(target)?;
                let (tiles, ti) = without(cell, target)?;
                let flip = dir.horizontal() != bsp::side_by_side(&tiles.rects(area)[ti], false);
                let (tiles, index) = tiles.split_with(ti, None, dir.first(), flip);
                Some((cell, tiles.rects(area)[index]))
            }
            Landing::Share(target) => {
                let (cell, _) = self.locate(target)?;
                let (tiles, ti) = without(cell, target)?;
                let (tiles, index) = tiles.split(ti, None);
                Some((cell, tiles.rects(area)[index]))
            }
            Landing::Into(cell) => {
                let ws = self.workspaces.get(*cell)?;
                let Some(tiles) = &ws.tiles else { return Some((*cell, area)) };
                let (tiles, index) = tiles.clone().map(&mut |w| Some(w)).split(ws.active, None);
                Some((*cell, tiles.rects(area)[index]))
            }
            Landing::Column { .. } => None,
        }
    }

    /// Workspaces lie a screen apart with their windows in `area`, the part of the view the shell
    /// leaves them: on a ribbon the active workspace and its neighbors above and below, in grid
    /// mode every cell.
    pub fn arrange(&mut self, view_width: i32, view_height: i32, area: Rect) -> Vec<(&W, Placement)> {
        self.cell = (area.w, area.h);
        if let Some((_, columns)) = self.grid() {
            let cell_area = self.cell_area();
            let (ar, ac) = self.cell_of(self.active);
            return self
                .workspaces
                .iter()
                .enumerate()
                .flat_map(|(i, ws)| {
                    let (r, c) = ((i / columns) as i32, (i % columns) as i32);
                    let cell = Rect { x: (c - ac as i32) * view_width + area.x, y: (r - ar as i32) * view_height + area.y, w: area.w, h: area.h };
                    let rects = ws.tile_rects(cell_area);
                    ws.columns.iter().zip(rects).map(move |(column, t)| {
                        (&column.window, Placement { x: cell.x + t.x, y: cell.y + t.y, width: t.w, height: t.h, scrolls: true, cell })
                    })
                })
                .collect();
        }
        self.workspaces[self.active].scroll_to_active(area.w);
        let first = self.active.saturating_sub(1);
        let last = (self.active + 1).min(self.workspaces.len() - 1);
        let active = self.active as i32;
        self.workspaces[first..=last]
            .iter()
            .zip(first as i32..)
            .flat_map(|(ws, i)| {
                let y = (i - active) * view_height + area.y;
                let mut x = area.x - ws.view_x;
                ws.columns.iter().map(move |c| {
                    let width = c.width.pixels(area.w);
                    let cell = Rect { x, y, w: width, h: area.h };
                    let placement = Placement { x, y, width, height: area.h, scrolls: i == active, cell };
                    x += width;
                    (&c.window, placement)
                })
            })
            .collect()
    }

    /// Where the view rests: how far along its row (px) and which row. On a grid every row
    /// shares the horizontal position.
    pub fn rest(&self, view_width: i32) -> (i32, usize) {
        let (row, column) = self.cell_of(self.active);
        match self.grid() {
            Some(_) => (column as i32 * view_width, row),
            None => (self.workspaces[self.active].view_x, row),
        }
    }

    pub fn view_x(&self) -> i32 {
        self.workspaces[self.active].view_x
    }

    /// How far (px) a swipe goes to the next column, whose width is a share of `area_width`; in
    /// grid mode a whole cell, a view apart, if there is one.
    pub fn neighbor_step(&self, delta: isize, view_width: i32, area_width: i32) -> Option<i32> {
        if self.grid().is_some() {
            return self.cell_beside(delta, 0).map(|_| view_width);
        }
        let ws = &self.workspaces[self.active];
        ws.columns.get(ws.active.checked_add_signed(delta)?).map(|c| c.width.pixels(area_width))
    }

    /// A workspace above or below; in grid mode a cell.
    pub fn has_neighbor_workspace(&self, delta: isize) -> bool {
        if self.grid().is_some() {
            return self.cell_beside(0, delta).is_some();
        }
        self.active.checked_add_signed(delta).is_some_and(|i| i < self.workspaces.len())
    }

    /// What every operation must leave true.
    #[cfg(any(test, debug_assertions))]
    pub fn check(&self) -> Result<(), String> {
        let n = self.workspaces.len();
        if self.active >= n {
            return Err(format!("active workspace {} of {n}", self.active));
        }
        match self.mode {
            Mode::Fixed(count) if n != count => return Err(format!("{n} workspaces, fixed at {count}")),
            Mode::Grid { rows, columns } if n != rows * columns => return Err(format!("{n} cells in a {rows}x{columns} grid")),
            Mode::Dynamic if !self.workspaces[n - 1].columns.is_empty() => return Err("no empty workspace at the bottom".into()),
            Mode::Dynamic => {
                if let Some(i) = (0..n - 1).find(|&i| i != self.active && self.workspaces[i].columns.is_empty()) {
                    return Err(format!("empty workspace {i} left behind (active {})", self.active));
                }
            }
            _ => {}
        }
        let windows: Vec<&W> = self.windows().collect();
        if (1..windows.len()).any(|i| windows[..i].contains(&windows[i])) {
            return Err("a window in two places".into());
        }
        let grid = self.grid().is_some();
        for (i, ws) in self.workspaces.iter().enumerate() {
            if !ws.columns.is_empty() && ws.active >= ws.columns.len() {
                return Err(format!("workspace {i}: active column {} of {}", ws.active, ws.columns.len()));
            }
            if ws.maximized && ws.tiles.is_none() {
                return Err(format!("workspace {i}: maximized without tiles"));
            }
            match &ws.tiles {
                Some(_) if !grid => return Err(format!("workspace {i}: tiles outside grid mode")),
                None if grid && !ws.columns.is_empty() => return Err(format!("cell {i}: columns without tiles")),
                Some(tiles) => {
                    let leaves = tiles.leaves();
                    if leaves.len() != ws.columns.len() || leaves.iter().zip(&ws.columns).any(|(l, c)| *l != &c.window || c.width != ColumnWidth::Full) {
                        return Err(format!("cell {i}: columns out of step with the tiles"));
                    }
                    tiles.check(self.cell_area()).map_err(|e| format!("cell {i}: {e}"))?;
                }
                None => {}
            }
        }
        Ok(())
    }

    fn normalize(&mut self) {
        if self.mode != Mode::Dynamic {
            return;
        }
        let last = self.workspaces.len() - 1;
        let keep: Vec<bool> = (0..=last)
            .map(|i| !self.workspaces[i].columns.is_empty() || i == self.active || i == last)
            .collect();
        self.active -= keep[..self.active].iter().filter(|k| !**k).count();
        let mut keep = keep.into_iter();
        self.workspaces.retain(|_| keep.next().unwrap());
        if !self.workspaces.last().unwrap().columns.is_empty() {
            self.workspaces.push(Workspace::default());
        }
    }
}

#[cfg(test)]
mod fit_tests {
    use super::*;

    #[test]
    fn a_tile_too_small_for_its_window_grows_along_its_split() {
        let mut l: Layout<u32> = Layout::default();
        l.set_mode(Mode::Grid { rows: 1, columns: 1 });
        l.arrange(1200, 800, Rect::new(0, 0, 1200, 800));
        l.add_window(1, ColumnWidth::Full);
        l.add_window(2, ColumnWidth::Full);
        assert_eq!(l.fit_min(&2, (800, 100), |_| (0, 0)), Fit::Grew, "side by side: wider");
        let rects = l.tile_rects(&l.workspaces()[0]);
        assert!(rects[1].w >= 800 - 1, "{rects:?}");
        assert_eq!(l.fit_min(&2, (800, 100), |_| (0, 0)), Fit::Already);
        assert_eq!(l.fit_min(&2, (100, 900), |_| (0, 0)), Fit::Short, "taller than the cell: nothing gives");
        assert_eq!(l.fit_min(&2, (1150, 100), |_| (0, 0)), Fit::Short, "grown as far as the split allows, still short");
    }

    #[test]
    fn each_axis_grows_at_the_nearest_split_that_way() {
        let mut l: Layout<u32> = Layout::default();
        l.set_mode(Mode::Grid { rows: 1, columns: 1 });
        l.arrange(1200, 800, Rect::new(0, 0, 1200, 800));
        l.add_window(1, ColumnWidth::Full);
        l.add_window(2, ColumnWidth::Full);
        l.add_window(3, ColumnWidth::Full);
        // 1 | (2 over 3); 3 needs more width (the outer split) and height (the inner one). Kept
        // taller than wide, the right part still splits over and under.
        let before = l.tile_rects(&l.workspaces()[0]);
        assert_eq!(l.fit_min(&3, (700, 500), |_| (0, 0)), Fit::Grew, "{before:?}");
        let after = l.tile_rects(&l.workspaces()[0]);
        assert!(after[2].w >= 699 && after[2].h >= 499, "{after:?}");
    }

    #[test]
    fn every_cell_fits_its_windows_minimum_sizes_at_once() {
        let mut l: Layout<u32> = Layout::default();
        l.set_mode(Mode::Grid { rows: 1, columns: 3 });
        l.arrange(1200, 800, Rect::new(0, 0, 1200, 800));
        l.add_window(1, ColumnWidth::Full);
        l.add_window(2, ColumnWidth::Full);
        l.focus_workspace_at(1);
        l.add_window(3, ColumnWidth::Full);
        l.add_window(4, ColumnWidth::Full);
        let min = |w: &u32| match w {
            2 => (800, 0),
            3 => (500, 0),
            _ => (0, 0),
        };
        assert!(l.fit_mins((1200, 800), min));
        let widths = |l: &Layout<u32>, cell: usize| l.tile_rects(&l.workspaces()[cell]).iter().map(|r| r.w).collect::<Vec<_>>();
        assert!(widths(&l, 0)[1] >= 799, "{:?}", widths(&l, 0));
        assert_eq!(widths(&l, 1), [600, 600], "already fits");
        assert!(!l.fit_mins((1200, 800), min), "nothing more to give");
    }

    #[test]
    fn a_cell_is_cramped_when_no_split_can_give_each_its_minimum() {
        let mut l: Layout<u32> = Layout::default();
        l.set_mode(Mode::Grid { rows: 3, columns: 3 });
        l.arrange(1200, 800, Rect::new(0, 0, 1200, 800));
        l.focus_workspace_at(4);
        l.add_window(1, ColumnWidth::Full);
        l.add_window(2, ColumnWidth::Full);
        let min = |w: &u32| if *w == 2 { (800, 0) } else { (300, 0) };
        assert!(!l.cramped(4, min), "800 and 300 fit in 1200");
        assert_eq!(l.tile_rects(&l.workspaces()[4])[1].w, 600, "only looked: nothing moved");
        assert!(l.cramped(4, |_| (700, 0)));
        assert!(!l.cramped(3, |_| (700, 0)), "an empty cell is never cramped");
    }

    #[test]
    fn the_empty_cell_after_one_goes_round_the_grid() {
        let mut l: Layout<u32> = Layout::default();
        l.set_mode(Mode::Grid { rows: 3, columns: 3 });
        for (cell, window) in [(4, 1), (5, 2), (6, 3), (0, 4)] {
            l.focus_workspace_at(cell);
            l.add_window(window, ColumnWidth::Full);
        }
        assert_eq!(l.empty_cell_after(4), Some(7), "from the middle: the two after it are taken");
        l.focus_workspace_at(7);
        l.add_window(5, ColumnWidth::Full);
        l.focus_workspace_at(8);
        l.add_window(6, ColumnWidth::Full);
        assert_eq!(l.empty_cell_after(4), Some(1), "past the last, from the first");
        for (cell, window) in [(1, 7), (2, 8), (3, 9)] {
            l.focus_workspace_at(cell);
            l.add_window(window, ColumnWidth::Full);
        }
        assert_eq!(l.empty_cell_after(4), None);
    }

    #[test]
    fn a_tile_grows_no_further_than_its_neighbour_needs_to_stay() {
        let mut l: Layout<u32> = Layout::default();
        l.set_mode(Mode::Grid { rows: 1, columns: 1 });
        l.arrange(1200, 800, Rect::new(0, 0, 1200, 800));
        l.add_window(1, ColumnWidth::Full);
        l.add_window(2, ColumnWidth::Full);
        let least = |w: &u32| if *w == 1 { (400, 0) } else { (0, 0) };
        assert_eq!(l.fit_min(&2, (900, 100), least), Fit::Short, "1 keeps its 400");
        assert_eq!(l.tile_rects(&l.workspaces()[0]).iter().map(|r| r.w).collect::<Vec<_>>(), [400, 800]);
        // Both too wide for the cell: neither takes from the other, back and forth.
        let least = |w: &u32| if *w == 1 { (500, 0) } else { (800, 0) };
        assert_eq!(l.fit_min(&1, (500, 0), least), Fit::Short, "2 keeps its 800");
        let before = l.tile_rects(&l.workspaces()[0]);
        for _ in 0..3 {
            l.fit_min(&2, (800, 0), least);
            l.fit_min(&1, (700, 0), least);
        }
        assert_eq!(l.tile_rects(&l.workspaces()[0]), before);
    }
}

#[cfg(test)]
mod tests {

    use super::*;

    const WHOLE: Rect = Rect { x: 0, y: 0, w: 1200, h: 800 };

    fn ribbon(windows: &[u32]) -> Layout<u32> {
        let mut r = Layout::default();
        for &w in windows {
            r.add_window(w, ColumnWidth::Full);
        }
        r
    }

    fn order(r: &Layout<u32>, ws: usize) -> Vec<u32> {
        r.workspaces()[ws].columns().iter().map(|c| c.window).collect()
    }

    #[test]
    fn new_window_opens_right_of_active() {
        let mut r = ribbon(&[1, 2, 3]);
        r.focus_column(-2);
        r.add_window(4, ColumnWidth::Full);
        assert_eq!(order(&r, 0), [1, 4, 2, 3]);
        assert_eq!(r.active_window(), Some(&4));
    }

    #[test]
    fn empty_workspace_stays_at_bottom() {
        let mut r = ribbon(&[1]);
        assert_eq!(r.workspaces().len(), 2);
        assert!(r.focus_workspace(1));
        r.add_window(2, ColumnWidth::Full);
        assert_eq!(r.workspaces().len(), 3);
        assert!(r.workspaces()[2].columns().is_empty());
        assert!(!r.focus_workspace(2));
    }

    #[test]
    fn emptied_workspace_is_dropped_when_left() {
        let mut r = ribbon(&[1]);
        r.focus_workspace(1);
        r.add_window(2, ColumnWidth::Full);
        r.remove_window(&2);
        assert_eq!(r.workspaces().len(), 3);
        r.focus_workspace(-1);
        assert_eq!(r.workspaces().len(), 2);
        assert_eq!(r.active_workspace(), 0);
        assert_eq!(r.active_window(), Some(&1));
    }

    #[test]
    fn leaving_upper_empty_workspace_keeps_lower_active() {
        let mut r = ribbon(&[1]);
        r.focus_workspace(1);
        r.add_window(2, ColumnWidth::Full);
        r.focus_workspace(-1);
        r.remove_window(&1);
        assert_eq!(r.workspaces().len(), 3);
        r.focus_workspace(1);
        assert_eq!(r.workspaces().len(), 2);
        assert_eq!(r.active_workspace(), 0);
        assert_eq!(r.active_window(), Some(&2));
    }

    #[test]
    fn closing_keeps_other_widths_and_order() {
        let mut r = Layout::default();
        r.add_window(1, ColumnWidth::Third);
        r.add_window(2, ColumnWidth::TwoThirds);
        r.add_window(3, ColumnWidth::Half);
        r.focus_window(&2);
        r.remove_window(&2);
        assert_eq!(order(&r, 0), [1, 3]);
        let widths: Vec<_> = r.workspaces()[0].columns().iter().map(|c| c.width).collect();
        assert_eq!(widths, [ColumnWidth::Third, ColumnWidth::Half]);
        assert_eq!(r.active_window(), Some(&1), "back where it was opened from");
    }

    #[test]
    fn closing_the_first_column_focuses_the_next() {
        let mut r = ribbon(&[1, 2]);
        r.focus_window(&1);
        r.remove_window(&1);
        assert_eq!(r.active_window(), Some(&2));
    }

    #[test]
    fn closing_last_column_focuses_left_neighbor() {
        let mut r = ribbon(&[1, 2]);
        r.remove_window(&2);
        assert_eq!(r.active_window(), Some(&1));
    }

    #[test]
    fn focus_column_stops_at_ends() {
        let mut r = ribbon(&[1, 2]);
        assert!(!r.focus_column(1));
        assert!(r.focus_column(-1));
        assert!(!r.focus_column(-1));
        assert_eq!(r.active_window(), Some(&1));
    }

    #[test]
    fn arrange_scrolls_minimally() {
        let mut r = Layout::default();
        r.add_window(1, ColumnWidth::Half);
        r.add_window(2, ColumnWidth::Half);
        r.add_window(3, ColumnWidth::Half);
        let xs = |r: &mut Layout<u32>| r.arrange(1200, 800, WHOLE).iter().map(|(_, p)| p.x).collect::<Vec<_>>();
        assert_eq!(xs(&mut r), [-600, 0, 600]);
        r.focus_column(-1);
        assert_eq!(xs(&mut r), [-600, 0, 600]);
        r.focus_column(-1);
        assert_eq!(xs(&mut r), [0, 600, 1200]);
    }

    #[test]
    fn arrange_pulls_columns_after_close() {
        let mut r = Layout::default();
        r.add_window(1, ColumnWidth::Half);
        r.add_window(2, ColumnWidth::Half);
        r.add_window(3, ColumnWidth::Half);
        r.arrange(1200, 800, WHOLE);
        r.remove_window(&3);
        let xs: Vec<_> = r.arrange(1200, 800, WHOLE).iter().map(|(_, p)| p.x).collect();
        assert_eq!(xs, [0, 600]);
    }

    #[test]
    fn arrange_keeps_windows_in_the_area() {
        let mut r = ribbon(&[1]);
        r.focus_workspace(1);
        r.add_window(2, ColumnWidth::Full);
        let area = Rect { x: 10, y: 32, w: 1180, h: 760 };
        let placed: Vec<_> = r.arrange(1200, 800, area).iter().map(|(w, p)| (**w, p.rect())).collect();
        assert_eq!(placed, [(1, Rect::new(10, -768, 1180, 760)), (2, Rect::new(10, 32, 1180, 760))]);
    }

    #[test]
    fn a_ribbon_beside_a_bar_scrolls_within_the_area() {
        let mut r = Layout::default();
        r.add_window(1, ColumnWidth::Half);
        r.add_window(2, ColumnWidth::Half);
        r.add_window(3, ColumnWidth::Half);
        let area = Rect { x: 200, y: 0, w: 1000, h: 800 };
        let spans = |r: &mut Layout<u32>| r.arrange(1200, 800, area).iter().map(|(_, p)| (p.x, p.x + p.width)).collect::<Vec<_>>();
        assert_eq!(spans(&mut r), [(-300, 200), (200, 700), (700, 1200)], "the last column rests at the right edge");
        assert_eq!(r.rest(1200).0, 500);
        assert_eq!(r.neighbor_step(-1, 1200, area.w), Some(500), "a column is a share of the area");
        r.focus_column(-1);
        r.focus_column(-1);
        assert_eq!(spans(&mut r), [(200, 700), (700, 1200), (1200, 1700)], "the first column from the bar's edge");
        assert_eq!(r.rest(1200).0, 0);
    }

    #[test]
    fn a_grid_keeps_its_cells_in_the_area() {
        let mut r: Layout<u32> = Layout::default();
        r.set_mode(Mode::Grid { rows: 2, columns: 2 });
        r.add_window(1, ColumnWidth::Full);
        let area = Rect { x: 10, y: 32, w: 1180, h: 760 };
        let placed: Vec<_> = r.arrange(1200, 800, area).iter().map(|(_, p)| (p.rect(), p.cell)).collect();
        assert_eq!(placed, [(area, area)]);
    }

    #[test]
    fn arrange_places_neighbor_workspaces_a_screen_apart() {
        let mut r = ribbon(&[1]);
        r.focus_workspace(1);
        r.add_window(2, ColumnWidth::Full);
        r.focus_workspace(-1);
        r.focus_workspace(1);
        let ys: Vec<_> = r.arrange(1200, 800, WHOLE).iter().map(|(w, p)| (**w, p.y)).collect();
        assert_eq!(ys, [(1, -800), (2, 0)]);
    }

    #[test]
    fn widening_and_narrowing_by_sixths() {
        let mut r = Layout::default();
        r.add_window(1, ColumnWidth::Half);
        assert!(r.resize_active(1));
        assert_eq!(r.workspaces()[0].columns()[0].width.pixels(1200), 800);
        for _ in 0..3 {
            r.resize_active(1);
        }
        assert_eq!(r.workspaces()[0].columns()[0].width, ColumnWidth::Full, "stops at the whole screen");
        for _ in 0..3 {
            r.resize_active(-1);
        }
        assert_eq!(r.workspaces()[0].columns()[0].width, ColumnWidth::Half, "three steps are half the screen");
        r.resize_active(-1);
        assert!(!r.resize_active(-1), "stops at a third");
    }

    #[test]
    fn width_cycles_through_presets() {
        let mut r = Layout::default();
        r.add_window(1, ColumnWidth::Third);
        let mut seen = vec![];
        for _ in 0..4 {
            r.cycle_active_width();
            seen.push(r.workspaces()[0].columns()[0].width);
        }
        assert_eq!(seen, [ColumnWidth::Half, ColumnWidth::TwoThirds, ColumnWidth::Full, ColumnWidth::Third]);
    }

    #[test]
    fn moving_columns_within_and_across_workspaces() {
        let mut r = ribbon(&[1, 2, 3]);
        assert!(r.move_column(-1));
        assert_eq!(order(&r, 0), [1, 3, 2]);
        assert_eq!(r.active_window(), Some(&3));
        assert!(r.move_column_to_workspace(1), "into the empty workspace below");
        assert_eq!(r.active_workspace(), 1);
        assert_eq!(r.active_window(), Some(&3));
        assert_eq!(r.workspaces().len(), 3, "a new empty one is kept at the bottom");
        assert!(r.focus_workspace_at(0));
        assert_eq!(order(&r, 0), [1, 2]);
        assert!(!r.focus_workspace_at(9));
    }

    fn fixed(count: usize) -> Layout<u32> {
        let mut r = Layout::default();
        r.set_mode(Mode::Fixed(count));
        r
    }

    #[test]
    fn fixed_workspaces_are_kept_empty() {
        let mut r = fixed(3);
        assert_eq!(r.workspaces().len(), 3);
        assert!(r.focus_workspace_at(1));
        r.add_window(1, ColumnWidth::Full);
        assert_eq!(r.workspaces().len(), 3, "no empty one is added below");
        r.remove_window(&1);
        assert!(r.focus_workspace(-1));
        assert_eq!(r.workspaces().len(), 3, "an emptied one is not dropped when left");
        assert!(r.active_is_empty());
        assert!(r.focus_workspace_at(2));
        assert_eq!(r.active_workspace(), 2);
    }

    #[test]
    fn fixed_workspaces_end() {
        let mut r = fixed(3);
        assert!(!r.focus_workspace(-1));
        assert!(!r.has_neighbor_workspace(-1));
        r.add_window(1, ColumnWidth::Full);
        assert!(!r.move_column_to_workspace(-1), "nothing above the first");
        r.focus_workspace_at(2);
        assert!(!r.focus_workspace(1));
        assert!(!r.has_neighbor_workspace(1));
        r.add_window(2, ColumnWidth::Full);
        assert!(!r.move_column_to_workspace(1), "nothing below the last");
        assert!(r.move_column_to_workspace(-1));
        assert_eq!(r.active_workspace(), 1);
        assert_eq!(r.workspaces().len(), 3);
        assert!(r.workspaces()[2].columns().is_empty());
    }

    #[test]
    fn fewer_fixed_workspaces_give_their_windows_to_the_last() {
        let mut r = fixed(4);
        r.add_window(1, ColumnWidth::Full);
        for (ws, w) in [(1, 2), (2, 3), (2, 4), (3, 5)] {
            r.focus_workspace_at(ws);
            r.add_window(w, ColumnWidth::Full);
        }
        r.set_mode(Mode::Fixed(2));
        assert_eq!(r.workspaces().len(), 2);
        assert_eq!(order(&r, 1), [2, 3, 4, 5]);
        assert_eq!(r.active_workspace(), 1);
        assert_eq!(r.active_window(), Some(&5), "the focused window keeps the focus");
        r.set_mode(Mode::Fixed(3));
        assert_eq!(r.workspaces().len(), 3);
        assert!(r.workspaces()[2].columns().is_empty());
    }

    #[test]
    fn switching_between_fixed_and_stacking() {
        let mut r = fixed(3);
        r.focus_workspace_at(2);
        r.add_window(1, ColumnWidth::Full);
        r.focus_workspace_at(0);
        r.set_mode(Mode::Dynamic);
        assert_eq!(r.workspaces().len(), 3, "the current empty one stays until left");
        r.focus_workspace(1);
        assert_eq!(r.workspaces().len(), 2);
        assert_eq!(order(&r, 0), [1]);
        assert!(r.workspaces()[1].columns().is_empty());
        r.focus_workspace(1);
        r.add_window(2, ColumnWidth::Full);
        r.focus_workspace(1);
        r.add_window(3, ColumnWidth::Full);
        assert_eq!(r.workspaces().len(), 4);
        r.set_mode(Mode::Fixed(2));
        assert_eq!(r.workspaces().len(), 2);
        assert_eq!(order(&r, 1), [2, 3]);
        assert_eq!(r.active_workspace(), 1);
        let mut r = ribbon(&[1]);
        r.set_mode(Mode::Fixed(3));
        assert_eq!(r.workspaces().len(), 3, "padded");
    }

    #[test]
    fn fixed_places_keep_their_index() {
        let mut r = fixed(3);
        r.add_window(1, ColumnWidth::Full);
        r.place(&1, 2, 0, ColumnWidth::Half, true);
        assert_eq!(r.workspaces().len(), 3);
        assert_eq!(order(&r, 2), [1]);
        r.add_window(2, ColumnWidth::Full);
        r.place(&2, 7, 5, ColumnWidth::Full, true);
        assert_eq!(order(&r, 2), [1, 2], "past the last: the last, at its end");
    }

    fn grid(rows: usize, columns: usize) -> Layout<u32> {
        let mut r = Layout::default();
        r.set_mode(Mode::Grid { rows, columns });
        r.arrange(1200, 800, WHOLE);
        r
    }

    fn rects(r: &mut Layout<u32>) -> Vec<(u32, Rect)> {
        r.arrange(1200, 800, WHOLE).into_iter().map(|(w, p)| (*w, p.rect())).collect()
    }

    #[test]
    fn a_grid_of_cells_each_split_by_the_windows_it_gets() {
        let mut r = grid(3, 3);
        assert_eq!(r.workspaces().len(), 9);
        assert!(r.focus_workspace_at(4));
        assert_eq!(r.cell_of(4), (1, 1));
        r.add_window(1, ColumnWidth::Full);
        assert_eq!(rects(&mut r), [(1, Rect::new(0, 0, 1200, 800))], "the first fills the cell");
        r.add_window(2, ColumnWidth::Full);
        r.add_window(3, ColumnWidth::Full);
        assert_eq!(rects(&mut r), [(1, Rect::new(0, 0, 600, 800)), (2, Rect::new(600, 0, 600, 400)), (3, Rect::new(600, 400, 600, 400))]);
        assert_eq!(r.active_window(), Some(&3));
        assert_eq!(r.workspaces().len(), 9, "nothing is added or moved elsewhere");

        r.focus_workspace_at(5);
        r.add_window(4, ColumnWidth::Full);
        let placed = rects(&mut r);
        assert!(placed.contains(&(1, Rect::new(-1200, 0, 600, 800))), "the cell to the left, a screen away: {placed:?}");
        assert!(placed.contains(&(4, Rect::new(0, 0, 1200, 800))));

        r.focus_workspace_at(4);
        r.focus_window(&2);
        r.remove_window(&2);
        assert_eq!(r.active_window(), Some(&3), "the sibling takes the space and the focus");
        assert!(rects(&mut r).contains(&(3, Rect::new(600, 0, 600, 800))));
        r.remove_window(&1);
        r.remove_window(&3);
        assert!(r.active_is_empty());
        assert_eq!(r.workspaces().len(), 9, "an emptied cell stays");
    }

    #[test]
    fn keys_go_tile_by_tile_then_into_the_next_cell() {
        let mut r = grid(3, 3);
        r.focus_workspace_at(4);
        for w in 1..=3 {
            r.add_window(w, ColumnWidth::Full);
        }
        r.focus_workspace_at(5);
        r.add_window(4, ColumnWidth::Full);
        r.add_window(5, ColumnWidth::Full);
        r.focus_workspace_at(3);
        r.add_window(6, ColumnWidth::Full);
        r.focus_workspace_at(4);
        r.focus_window(&1);

        assert!(r.focus_column(1));
        assert_eq!(r.active_window(), Some(&2), "the upper of the two on the right");
        assert!(r.focus_workspace(1));
        assert_eq!(r.active_window(), Some(&3));
        assert!(r.focus_column(1), "past the cell's right edge");
        assert_eq!((r.active_workspace(), r.active_window()), (5, Some(&4)), "4 has the left half of the next cell");
        assert!(r.focus_column(1));
        assert_eq!(r.active_window(), Some(&5));
        assert!(!r.focus_column(1), "nothing right of the last column");

        assert!(r.focus_column(-1));
        assert!(r.focus_column(-1));
        assert_eq!((r.active_workspace(), r.active_window()), (4, Some(&2)), "coming back at the upper half's height");
        assert!(r.focus_column(-1));
        assert!(r.focus_column(-1));
        assert_eq!((r.active_workspace(), r.active_window()), (3, Some(&6)));
        assert!(r.focus_workspace(-1), "up into an empty cell");
        assert_eq!((r.active_workspace(), r.active_window()), (0, None));
        assert!(!r.focus_workspace(-1));
        assert!(!r.focus_column(-1));
    }

    #[test]
    fn swipes_go_cell_by_cell_whatever_the_tiles() {
        let mut r = grid(3, 3);
        r.focus_workspace_at(4);
        r.add_window(1, ColumnWidth::Full);
        r.add_window(2, ColumnWidth::Full);
        r.focus_window(&1);
        assert_eq!(r.neighbor_step(1, 1600, 1400), Some(1600), "a view apart");
        assert!(r.go(true, 1));
        assert_eq!(r.active_workspace(), 5);
        assert!(r.neighbor_step(1, 1600, 1400).is_none(), "the grid ends");
        assert!(!r.go(true, 1));
        assert!(r.go(false, 1));
        assert_eq!(r.active_workspace(), 8);
        assert!(!r.has_neighbor_workspace(1));
        assert!(!r.go(false, 1));
        r.go(false, -1);
        r.go(true, -1);
        assert_eq!(r.active_window(), Some(&1), "a cell keeps its focus");
        assert_eq!(r.rest(1200), (1200, 1), "the second column's place, on the second row");
    }

    #[test]
    fn moving_a_tile_swaps_within_and_splits_its_way_into_the_next_cell() {
        let mut r = grid(3, 3);
        r.focus_workspace_at(4);
        r.add_window(1, ColumnWidth::Full);
        r.add_window(2, ColumnWidth::Full);
        assert!(r.move_column(-1));
        assert_eq!(order(&r, 4), [2, 1], "traded places");
        assert_eq!(r.active_window(), Some(&2));
        r.focus_workspace_at(5);
        r.add_window(3, ColumnWidth::Full);
        r.focus_window(&1);
        assert!(r.move_column(1), "past the edge");
        assert_eq!(r.active_workspace(), 5);
        assert_eq!(order(&r, 5), [3, 1]);
        assert_eq!(r.active_window(), Some(&1));
        assert!(rects(&mut r).contains(&(1, Rect::new(600, 0, 600, 800))), "it shares the tile focused there");
        assert_eq!(order(&r, 4), [2]);
        assert!(r.move_column_to_workspace(1));
        assert_eq!((r.active_workspace(), order(&r, 8)), (8, vec![1]), "down into the empty cell, filling it");
        assert!(!r.move_column_to_workspace(1), "nothing below the last row");
        assert!(!r.move_column(1));
        r.focus_workspace_at(0);
        assert!(!r.move_column(1), "an empty cell has nothing to move");
    }

    #[test]
    fn a_tiles_share_steps_like_widths() {
        let mut r = grid(1, 1);
        r.add_window(1, ColumnWidth::Full);
        assert!(!r.cycle_active_width(), "a lone tile has no split");
        r.add_window(2, ColumnWidth::Full);
        let width = |r: &mut Layout<u32>| rects(r).iter().find(|(w, _)| *w == 2).unwrap().1.w;
        assert!(r.cycle_active_width());
        assert_eq!(width(&mut r), 800, "a half becomes two thirds");
        r.cycle_active_width();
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
            r.focus_workspace_at(cell);
            r.add_window(w, ColumnWidth::Full);
        }
        r.focus_window(&4);
        r.set_mode(Mode::Grid { rows: 1, columns: 3 });
        assert_eq!(r.workspaces().len(), 3);
        assert_eq!(order(&r, 0), [1]);
        assert_eq!(order(&r, 1), [3, 6], "the middle row stays; the cells above and below join it");
        assert_eq!(order(&r, 2), [2, 4, 5]);
        assert_eq!((r.active_workspace(), r.active_window()), (2, Some(&4)), "the focused window keeps the focus");
        r.set_mode(Mode::Grid { rows: 3, columns: 3 });
        assert_eq!(order(&r, 4), [3, 6], "back in the middle");
        assert!(order(&r, 1).is_empty());
    }

    #[test]
    fn between_a_grid_and_ribbons() {
        let mut r = ribbon(&[1, 2]);
        r.focus_workspace(1);
        r.add_window(3, ColumnWidth::Half);
        r.set_mode(Mode::Grid { rows: 1, columns: 3 });
        assert_eq!(order(&r, 0), [1, 2]);
        assert_eq!(order(&r, 1), [3], "workspaces fill the cells row by row");
        assert_eq!(r.active_window(), Some(&3));
        r.set_mode(Mode::Fixed(3));
        assert_eq!(r.workspaces().len(), 3);
        assert_eq!(order(&r, 2), Vec::<u32>::new(), "the third cell was empty");
        assert_eq!(r.active_window(), Some(&3));
        r.focus_workspace_at(0);
        r.add_window(4, ColumnWidth::Half);
        assert_eq!(order(&r, 0), [1, 2, 4], "a ribbon again");
        assert_eq!(rects(&mut r).iter().filter(|(_, p)| p.y == 0).count(), 3);
    }

    #[test]
    fn a_maximized_tile_fills_its_cell_until_focus_or_a_new_window_lets_it_go() {
        let mut r = grid(1, 3);
        r.add_window(1, ColumnWidth::Full);
        assert!(!r.toggle_maximize(), "a lone tile fills its cell already");
        r.add_window(2, ColumnWidth::Full);
        assert!(r.toggle_maximize());
        assert!(r.workspaces()[0].maximized());
        assert!(rects(&mut r).contains(&(2, Rect::new(0, 0, 1200, 800))));
        assert!(rects(&mut r).contains(&(1, Rect::new(0, 0, 600, 800))), "the other stays behind in its place");
        assert!(r.seams(0).is_empty(), "no lines to drag while it is maximized");
        assert!(r.toggle_maximize());
        assert!(rects(&mut r).contains(&(2, Rect::new(600, 0, 600, 800))), "back in the split");
        r.toggle_maximize();
        r.focus_column(-1);
        assert!(!r.workspaces()[0].maximized(), "focus going to another tile lets it go");
        r.toggle_maximize();
        r.add_window(3, ColumnWidth::Full);
        assert!(!r.workspaces()[0].maximized(), "so does a new window");
        r.toggle_maximize();
        r.focus_column(1);
        assert!(r.workspaces()[1].tiles().is_none(), "past the edge into the next cell");
        r.focus_column(-1);
        assert!(!r.workspaces()[0].maximized());
    }

    #[test]
    fn dropping_a_tile_swaps_puts_it_beside_or_moves_it_to_a_cell() {
        let mut r = grid(1, 3);
        r.add_window(1, ColumnWidth::Full);
        r.add_window(2, ColumnWidth::Full);
        assert!(r.drop_window(&1, &Landing::Swap(2)));
        assert_eq!(order(&r, 0), [2, 1]);
        assert_eq!(r.active_window(), Some(&1), "the moved one keeps the focus");
        assert!(!r.drop_window(&1, &Landing::Swap(1)), "onto itself: nothing");

        assert_eq!(r.drop_rect(Some(&1), &Landing::Beside(2, Dir::Down)), Some((0, Rect { x: 0, y: 400, w: 1200, h: 400 })), "2 alone fills the cell, 1 goes under it");
        assert!(r.drop_window(&1, &Landing::Beside(2, Dir::Down)));
        assert_eq!(order(&r, 0), [2, 1]);
        assert_eq!(rects(&mut r), [(2, Rect::new(0, 0, 1200, 400)), (1, Rect::new(0, 400, 1200, 400))]);
        assert!(r.drop_window(&2, &Landing::Beside(1, Dir::Left)));
        assert_eq!(rects(&mut r), [(2, Rect::new(0, 0, 600, 800)), (1, Rect::new(600, 0, 600, 800))]);

        assert_eq!(r.drop_rect(Some(&1), &Landing::Into(2)), Some((2, Rect { x: 0, y: 0, w: 1200, h: 800 })));
        assert!(r.drop_window(&1, &Landing::Into(2)));
        assert_eq!((r.active_workspace(), order(&r, 0), order(&r, 2)), (2, vec![2], vec![1]));
        assert!(!r.drop_window(&1, &Landing::Into(2)), "into its own cell: nothing");

        r.add_window(3, ColumnWidth::Full);
        assert!(r.drop_window(&2, &Landing::Swap(1)), "across cells");
        assert_eq!((order(&r, 0), order(&r, 2)), (vec![1], vec![2, 3]));
        assert_eq!((r.active_workspace(), r.active_window()), (2, Some(&2)));
        assert_eq!(r.drop_rect(None, &Landing::Share(3)), Some((2, Rect { x: 600, y: 400, w: 600, h: 400 })), "a new window shares as it would");
        assert!(r.drop_window(&1, &Landing::Share(3)));
        assert_eq!(order(&r, 2), [2, 3, 1]);
    }

    #[test]
    fn dropping_a_column_moves_it_along_or_to_another_workspace() {
        let mut r = fixed(3);
        for w in [1, 2, 3] {
            r.add_window(w, ColumnWidth::Half);
        }
        assert!(r.drop_window(&3, &Landing::Column { workspace: 0, column: 0 }));
        assert_eq!(order(&r, 0), [3, 1, 2]);
        assert_eq!(r.active_window(), Some(&3));
        assert!(r.drop_window(&3, &Landing::Column { workspace: 0, column: 2 }), "before 2, counted before 3 left");
        assert_eq!(order(&r, 0), [1, 3, 2]);
        assert!(!r.drop_window(&3, &Landing::Column { workspace: 0, column: 2 }), "where it is");
        assert!(r.drop_window(&1, &Landing::Column { workspace: 2, column: 0 }));
        assert_eq!((order(&r, 0), order(&r, 2), r.active_workspace()), (vec![3, 2], vec![1], 2));
        assert!(r.drop_window(&2, &Landing::Swap(1)));
        assert_eq!((order(&r, 0), order(&r, 2)), (vec![3, 1], vec![2]));
        assert!(r.drop_rect(Some(&2), &Landing::Column { workspace: 0, column: 0 }).is_none());
    }

    #[test]
    fn a_cell_comes_back_in_its_saved_shape() {
        let mut r = grid(1, 3);
        for w in 1..=3 {
            r.add_window(w, ColumnWidth::Full);
        }
        r.cycle_active_width();
        let shape = r.workspaces()[0].tiles().unwrap().shape();
        let mut back = grid(1, 3);
        back.add_window(3, ColumnWidth::Full);
        back.add_window(9, ColumnWidth::Full);
        back.add_window(1, ColumnWidth::Full);
        back.restore_cell(0, &shape, &[Some(1), Some(2), Some(3)], 2);
        assert_eq!(order(&back, 0), [1, 3, 9], "2 is not back yet; 9 was not in it");
        assert_eq!(back.active_window(), Some(&9), "the one added after takes the focus");
        back.add_window(2, ColumnWidth::Full);
        back.restore_cell(0, &shape, &[Some(1), Some(2), Some(3)], 2);
        let want = rects(&mut r);
        let got = rects(&mut back);
        assert_eq!(got[..2], want[..2], "as it was");
        assert_eq!(order(&back, 0), [1, 2, 3, 9], "9 shares the last");
    }

    fn any_mode(rng: &mut crate::bsp::tests::Rng) -> Mode {
        match rng.below(3) {
            0 => Mode::Dynamic,
            1 => Mode::Fixed(1 + rng.below(4)),
            _ => Mode::Grid { rows: 1 + rng.below(3), columns: 1 + rng.below(3) },
        }
    }

    fn any_width(rng: &mut crate::bsp::tests::Rng) -> ColumnWidth {
        [ColumnWidth::Third, ColumnWidth::Half, ColumnWidth::TwoThirds, ColumnWidth::FiveSixths, ColumnWidth::Full][rng.below(5)]
    }

    #[test]
    fn operations_at_random_keep_the_model_whole() {
        let dirs = [Dir::Left, Dir::Right, Dir::Up, Dir::Down];
        for seed in 0..1000 {
            let mut rng = crate::bsp::tests::Rng::new(seed);
            let mut r: Layout<u32> = Layout::default();
            r.set_mode(any_mode(&mut rng));
            let mut windows: Vec<u32> = Vec::new();
            let mut next = 0;
            for step in 0..150 {
                let pick = |rng: &mut crate::bsp::tests::Rng, windows: &[u32]| windows.get(rng.below(windows.len())).copied();
                let delta = if rng.chance(2) { -1 } else { 1 };
                let op = rng.below(20);
                match op {
                    0..=2 if windows.len() < 10 => {
                        next += 1;
                        r.add_window(next, any_width(&mut rng));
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
                            assert_eq!(r.active_window(), Some(&w), "seed {seed} step {step}: focused");
                        }
                    }
                    6 => {
                        r.focus_column(delta);
                    }
                    7 => {
                        r.focus_workspace(delta);
                    }
                    8 => {
                        r.go(rng.chance(2), delta);
                    }
                    9 => {
                        r.move_column(delta);
                    }
                    10 => {
                        r.move_column_to_workspace(delta);
                    }
                    11 => {
                        r.focus_workspace_at(rng.below(r.workspaces().len() + 1));
                    }
                    12 => {
                        match rng.below(3) {
                            0 => r.cycle_active_width(),
                            1 => r.resize_active(delta as i32),
                            _ => r.toggle_maximize(),
                        };
                    }
                    13 if rng.chance(4) => r.set_mode(any_mode(&mut rng)),
                    14 => {
                        if let Some(w) = pick(&mut rng, &windows) {
                            r.set_width(&w, any_width(&mut rng));
                        }
                    }
                    15 => {
                        if let Some(w) = pick(&mut rng, &windows) {
                            let (ws, column) = (rng.below(r.workspaces().len() + 1), rng.below(4));
                            r.place(&w, ws, column, any_width(&mut rng), rng.chance(2));
                        }
                    }
                    16 | 17 => {
                        let (Some(w), Some(target)) = (pick(&mut rng, &windows), pick(&mut rng, &windows)) else { continue };
                        let landing = match rng.below(5) {
                            0 => Landing::Swap(target),
                            1 => Landing::Beside(target, dirs[rng.below(4)]),
                            2 => Landing::Share(target),
                            3 => Landing::Into(rng.below(r.workspaces().len() + 1)),
                            _ => Landing::Column { workspace: rng.below(r.workspaces().len() + 1), column: rng.below(4) },
                        };
                        let rect = r.drop_rect(Some(&w), &landing);
                        r.drop_window(&w, &landing);
                        if let Some((cell, _)) = rect {
                            assert!(cell < r.workspaces().len(), "seed {seed} step {step}: drop rect cell");
                        }
                    }
                    18 => {
                        let index = rng.below(r.workspaces().len());
                        let splits = r.seams(index).len();
                        r.set_seam_ratio(index, rng.below(splits + 1), rng.below(13) as f64 / 12.0);
                    }
                    19 => {
                        let index = rng.below(r.workspaces().len());
                        if let Some(shape) = r.workspaces()[index].tiles().map(|t| t.shape()) {
                            let mut cell: Vec<Option<u32>> = r.workspaces()[index].columns().iter().map(|c| Some(c.window)).collect();
                            cell.reverse();
                            if rng.chance(2) {
                                cell[0] = None;
                            }
                            let active = rng.below(cell.len());
                            r.restore_cell(index, &shape, &cell, active);
                        }
                    }
                    _ => {
                        let (w, h) = if rng.chance(2) { (1600, 1000) } else { (800, 1280) };
                        { let top = rng.below(2) as i32 * 40; r.arrange(w, h, crate::bsp::Rect { x: 0, y: top, w, h: h - top }); }
                    }
                }
                if let Err(err) = r.check() {
                    panic!("seed {seed} step {step} op {op}: {err}");
                }
                let mut held: Vec<u32> = r.windows().copied().collect();
                held.sort_unstable();
                assert_eq!(held, windows, "seed {seed} step {step} op {op}: the windows");
            }
        }
    }
}
