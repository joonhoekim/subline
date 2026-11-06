//! The window model: a grid of screen-sized cells in rows and columns, each tiled as binary
//! splits, and the form a session saves it in. Generic over the window, it knows no compositor
//! and no backend.

pub mod bsp;
pub mod session;

use subline_grid::Grid;

use crate::bsp::{Dir, Node, Rect, Shape};

/// A grid cell: its tiles, and their windows in the tiles' order. `maximized`: the focused tile
/// fills the cell, the others behind it. The grid keeps its cells as workspaces, row by row.
#[derive(Debug)]
pub struct Workspace<W> {
    windows: Vec<W>,
    active: usize,
    tiles: Option<Node<W>>,
    maximized: bool,
}

impl<W> Default for Workspace<W> {
    fn default() -> Self {
        Self { windows: Vec::new(), active: 0, tiles: None, maximized: false }
    }
}

impl<W> Workspace<W> {
    pub fn windows(&self) -> &[W] {
        &self.windows
    }

    pub fn active_tile(&self) -> usize {
        self.active
    }

    pub fn active_window(&self) -> Option<&W> {
        self.windows.get(self.active)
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
}

impl<W: Clone> Workspace<W> {
    fn sync(&mut self) {
        self.windows = self.tiles.iter().flat_map(|t| t.leaves()).cloned().collect();
        self.active = self.active.min(self.windows.len().saturating_sub(1));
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
}

/// A grid's arrangement of windows: screen-sized cells in rows and columns, numbered row by
/// row, each holding tiles.
#[derive(Debug)]
pub struct Layout<W> {
    workspaces: Vec<Workspace<W>>,
    active: usize,
    rows: usize,
    columns: usize,
    /// A cell's size as last laid out, for finding the tiles beside each other.
    cell: (i32, i32),
}

impl<W> Default for Layout<W> {
    fn default() -> Self {
        Self { workspaces: vec![Workspace::default()], active: 0, rows: 1, columns: 1, cell: (1600, 1000) }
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

    /// Rows and columns.
    pub fn grid(&self) -> (usize, usize) {
        (self.rows, self.columns)
    }

    /// Row and column of cell `index`.
    pub fn cell_of(&self, index: usize) -> (usize, usize) {
        Grid::from(self.grid()).cell_of(index)
    }

    fn cell_area(&self) -> Rect {
        Rect { x: 0, y: 0, w: self.cell.0, h: self.cell.1 }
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
        let mut cells: Vec<Workspace<W>> = (0..rows * columns).map(|_| Workspace::default()).collect();
        for (i, ws) in std::mem::take(&mut self.workspaces).into_iter().enumerate() {
            let cell = &mut cells[target(i)];
            if cell.windows.is_empty() {
                *cell = Workspace { tiles: ws.tiles, active: ws.active, ..Workspace::default() };
                cell.sync();
                continue;
            }
            for window in ws.windows {
                cell.tile_add(window);
            }
        }
        self.workspaces = cells;
        self.active = target(self.active);
        (self.rows, self.columns) = (rows, columns);
        if let Some(window) = focused {
            self.focus_window(&window);
        }
    }

    pub fn active_is_empty(&self) -> bool {
        self.workspaces[self.active].windows.is_empty()
    }

    pub fn active_window(&self) -> Option<&W> {
        self.workspaces[self.active].active_window()
    }

    pub fn windows(&self) -> impl Iterator<Item = &W> {
        self.workspaces.iter().flat_map(|ws| ws.windows.iter())
    }

    /// The tiles filling their cells, in front of the others there.
    pub fn maximized_windows(&self) -> impl Iterator<Item = &W> {
        self.workspaces.iter().filter(|ws| ws.maximized).filter_map(|ws| ws.active_window())
    }

    /// Sharing the focused tile of the current cell.
    pub fn add_window(&mut self, window: W) {
        self.workspaces[self.active].tile_add(window);
    }

    /// A cell's tiles within it, in order, a maximized one filling it.
    pub fn tile_rects(&self, cell: &Workspace<W>) -> Vec<Rect> {
        cell.tile_rects(self.cell_area())
    }

    /// The place within the current cell a new window would get.
    pub fn incoming_tile(&self) -> Rect {
        let ws = &self.workspaces[self.active];
        let Some(tiles) = &ws.tiles else { return self.cell_area() };
        let (split, index) = tiles.clone().split(ws.active, ws.windows[ws.active].clone());
        split.rects(self.cell_area()).get(index).copied().unwrap_or(self.cell_area())
    }

    /// `window` moved into cell `cell` (past the last, the last) as a new window there would go.
    pub fn place(&mut self, window: &W, cell: usize) {
        self.remove_window(window);
        let cell = cell.min(self.workspaces.len() - 1);
        self.workspaces[cell].tile_add(window.clone());
    }

    /// Cell `index`'s tiles laid out again as `shape`, filled with `windows` in order; those not
    /// in the cell give their place up, and any other window there is added after. The focus
    /// goes to the `active`-th, or the nearest before it that is there.
    pub fn restore_cell(&mut self, index: usize, shape: &Shape, windows: &[Option<W>], active: usize) {
        let Some(ws) = self.workspaces.get_mut(index) else { return };
        let present: Vec<Option<W>> = windows.iter().map(|w| w.clone().filter(|w| ws.windows.contains(w))).collect();
        let others: Vec<W> = ws.windows.iter().filter(|w| !present.contains(&Some((*w).clone()))).cloned().collect();
        let focus = present.iter().take(active + 1).filter(|w| w.is_some()).count().saturating_sub(1);
        ws.tiles = Node::from_shape(shape, &mut present.into_iter());
        ws.active = focus;
        ws.maximized = false;
        ws.sync();
        for window in others {
            ws.tile_add(window);
        }
    }

    pub fn remove_window(&mut self, window: &W) -> bool {
        for ws in &mut self.workspaces {
            if let Some(index) = ws.windows.iter().position(|w| w == window) {
                ws.tile_remove(index);
                return true;
            }
        }
        false
    }

    /// `new` stands where `old` stood: its cell and tile.
    pub fn replace_window(&mut self, old: &W, new: W) -> bool {
        let Some(at) = self.locate(old) else { return false };
        self.set_window_at(at, new);
        true
    }

    /// `a` and `b` trade places, each taking the other's cell and tile.
    pub fn swap_windows(&mut self, a: &W, b: &W) -> bool {
        let Some(at_a) = self.locate(a) else { return false };
        let Some(at_b) = self.locate(b) else { return false };
        self.set_window_at(at_a, b.clone());
        self.set_window_at(at_b, a.clone());
        true
    }

    fn set_window_at(&mut self, (w, c): (usize, usize), window: W) {
        let ws = &mut self.workspaces[w];
        if let Some(leaf) = ws.tiles.as_mut().and_then(|t| t.leaf_mut(c)) {
            *leaf = window.clone();
        }
        ws.windows[c] = window;
    }

    pub fn focus_window(&mut self, window: &W) -> bool {
        let Some((wi, index)) = self.locate(window) else { return false };
        self.workspaces[wi].set_active(index);
        self.active = wi;
        true
    }

    /// The tile beside, or past the cell's edge the next cell.
    pub fn focus_column(&mut self, delta: isize) -> bool {
        Dir::from_delta(delta, 0).is_some_and(|dir| self.focus_towards(dir))
    }

    /// The tile above or below, or past the cell's edge the next cell.
    pub fn focus_workspace(&mut self, delta: isize) -> bool {
        Dir::from_delta(0, delta).is_some_and(|dir| self.focus_towards(dir))
    }

    /// Where a swipe goes: the next cell whatever its tiles, with the one focused there.
    pub fn go(&mut self, horizontal: bool, delta: isize) -> bool {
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

    /// The focused tile sideways: see `move_towards`.
    pub fn move_column(&mut self, delta: isize) -> bool {
        Dir::from_delta(delta, 0).is_some_and(|dir| self.move_towards(dir))
    }

    /// The focused tile up or down: see `move_towards`.
    pub fn move_column_to_workspace(&mut self, delta: isize) -> bool {
        Dir::from_delta(0, delta).is_some_and(|dir| self.move_towards(dir))
    }

    /// Goes to cell `index` (0-based, row by row), if there is one.
    pub fn focus_workspace_at(&mut self, index: usize) -> bool {
        if index >= self.workspaces.len() || index == self.active {
            return false;
        }
        self.active = index;
        true
    }

    /// The focused tile's next share of its split.
    pub fn cycle_active_width(&mut self) -> bool {
        let ws = &mut self.workspaces[self.active];
        let Some(tiles) = &mut ws.tiles else { return false };
        let Some(share) = tiles.share(ws.active) else { return false };
        let next = SHARES.into_iter().find(|s| *s > share + 1e-6).unwrap_or(SHARES[0]);
        tiles.set_share(ws.active, next)
    }

    /// A sixth more or less of the focused tile's split.
    pub fn resize_active(&mut self, delta: i32) -> bool {
        let ws = &mut self.workspaces[self.active];
        let Some(tiles) = &mut ws.tiles else { return false };
        let Some(share) = tiles.share(ws.active) else { return false };
        tiles.set_share(ws.active, ((share * 6.0).round() + delta as f64) / 6.0)
    }

    /// The focused tile fills its cell, or goes back to its place in the split.
    pub fn toggle_maximize(&mut self) -> bool {
        let ws = &mut self.workspaces[self.active];
        let tiles = ws.tiles.as_ref().map_or(0, |t| t.len());
        if !ws.maximized && tiles < 2 {
            return false;
        }
        ws.maximized = !ws.maximized;
        true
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

    /// The cell and the tile `window` is in.
    pub fn locate(&self, window: &W) -> Option<(usize, usize)> {
        self.workspaces.iter().enumerate().find_map(|(wi, ws)| ws.windows.iter().position(|w| w == window).map(|ti| (wi, ti)))
    }

    /// `window` put where `drop` says; it keeps the focus and its cell becomes the current one.
    /// False if nothing would change.
    pub fn drop_window(&mut self, window: &W, drop: &Landing<W>) -> bool {
        let Some((from, at)) = self.locate(window) else { return false };
        match drop {
            Landing::Swap(target) => {
                let Some((to, ti)) = self.locate(target).filter(|_| target != window) else { return false };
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
                if target == window || self.locate(target).is_none() {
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
                if target == window || self.locate(target).is_none() {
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
                if *cell == from || *cell >= self.workspaces.len() {
                    return false;
                }
                self.workspaces[from].tile_remove(at);
                self.workspaces[*cell].tile_add(window.clone());
                self.active = *cell;
                true
            }
        }
    }

    /// The cell and the place in it (cell coordinates) `window`, or a new window if none, would
    /// take if dropped as `drop` says.
    pub fn drop_rect(&self, window: Option<&W>, drop: &Landing<W>) -> Option<(usize, Rect)> {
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
        }
    }

    /// Every cell a view apart with its windows in `area`, the part of the view the shell leaves
    /// them.
    pub fn arrange(&mut self, view_width: i32, view_height: i32, area: Rect) -> Vec<(&W, Placement)> {
        self.cell = (area.w, area.h);
        let columns = self.columns;
        let cell_area = self.cell_area();
        let (ar, ac) = self.cell_of(self.active);
        self.workspaces
            .iter()
            .enumerate()
            .flat_map(|(i, ws)| {
                let (r, c) = ((i / columns) as i32, (i % columns) as i32);
                let cell = Rect { x: (c - ac as i32) * view_width + area.x, y: (r - ar as i32) * view_height + area.y, w: area.w, h: area.h };
                let rects = ws.tile_rects(cell_area);
                ws.windows.iter().zip(rects).map(move |(window, t)| (window, Placement { x: cell.x + t.x, y: cell.y + t.y, width: t.w, height: t.h, cell }))
            })
            .collect()
    }

    /// Where the view rests: how far along its row (px) and which row; every row shares the
    /// horizontal position.
    pub fn rest(&self, view_width: i32) -> (i32, usize) {
        let (row, column) = self.cell_of(self.active);
        (column as i32 * view_width, row)
    }

    /// How far (px) a swipe goes to the cell beside, a view apart, if there is one.
    pub fn neighbor_step(&self, delta: isize, view_width: i32) -> Option<i32> {
        self.cell_beside(delta, 0).map(|_| view_width)
    }

    /// A cell above or below.
    pub fn has_neighbor_workspace(&self, delta: isize) -> bool {
        self.cell_beside(0, delta).is_some()
    }

    /// What every operation must leave true.
    #[cfg(any(test, debug_assertions))]
    pub fn check(&self) -> Result<(), String> {
        let n = self.workspaces.len();
        if self.active >= n {
            return Err(format!("active cell {} of {n}", self.active));
        }
        if n != self.rows * self.columns {
            return Err(format!("{n} cells in a {}x{} grid", self.rows, self.columns));
        }
        let windows: Vec<&W> = self.windows().collect();
        if (1..windows.len()).any(|i| windows[..i].contains(&windows[i])) {
            return Err("a window in two places".into());
        }
        for (i, ws) in self.workspaces.iter().enumerate() {
            if !ws.windows.is_empty() && ws.active >= ws.windows.len() {
                return Err(format!("cell {i}: active tile {} of {}", ws.active, ws.windows.len()));
            }
            if ws.maximized && ws.tiles.is_none() {
                return Err(format!("cell {i}: maximized without tiles"));
            }
            match &ws.tiles {
                None if !ws.windows.is_empty() => return Err(format!("cell {i}: windows without tiles")),
                Some(tiles) => {
                    let leaves = tiles.leaves();
                    if leaves.len() != ws.windows.len() || leaves.iter().zip(&ws.windows).any(|(l, w)| *l != w) {
                        return Err(format!("cell {i}: windows out of step with the tiles"));
                    }
                    tiles.check(self.cell_area()).map_err(|e| format!("cell {i}: {e}"))?;
                }
                None => {}
            }
        }
        Ok(())
    }
}
#[cfg(test)]
mod tests {

    use super::*;

    const WHOLE: Rect = Rect { x: 0, y: 0, w: 1200, h: 800 };

    fn order(r: &Layout<u32>, ws: usize) -> Vec<u32> {
        r.workspaces()[ws].windows().iter().copied().collect()
    }

    #[test]
    fn a_grid_keeps_its_cells_in_the_area() {
        let mut r: Layout<u32> = Layout::default();
        r.set_grid(2, 2);
        r.add_window(1);
        let area = Rect { x: 10, y: 32, w: 1180, h: 760 };
        let placed: Vec<_> = r.arrange(1200, 800, area).iter().map(|(_, p)| (p.rect(), p.cell)).collect();
        assert_eq!(placed, [(area, area)]);
    }

    fn grid(rows: usize, columns: usize) -> Layout<u32> {
        let mut r = Layout::default();
        r.set_grid(rows, columns);
        r.focus_workspace_at(0);
        r.arrange(1200, 800, WHOLE);
        r
    }

    fn rects(r: &mut Layout<u32>) -> Vec<(u32, Rect)> {
        r.arrange(1200, 800, WHOLE).into_iter().map(|(w, p)| (*w, p.rect())).collect()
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
        assert_eq!(r.workspaces().len(), 9);
        assert!(r.focus_workspace_at(4));
        assert_eq!(r.cell_of(4), (1, 1));
        r.add_window(1);
        assert_eq!(rects(&mut r), [(1, Rect::new(0, 0, 1200, 800))], "the first fills the cell");
        r.add_window(2);
        r.add_window(3);
        assert_eq!(rects(&mut r), [(1, Rect::new(0, 0, 600, 800)), (2, Rect::new(600, 0, 600, 400)), (3, Rect::new(600, 400, 600, 400))]);
        assert_eq!(r.active_window(), Some(&3));
        assert_eq!(r.workspaces().len(), 9, "nothing is added or moved elsewhere");

        r.focus_workspace_at(5);
        r.add_window(4);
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
            r.add_window(w);
        }
        r.focus_workspace_at(5);
        r.add_window(4);
        r.add_window(5);
        r.focus_workspace_at(3);
        r.add_window(6);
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
        r.add_window(1);
        r.add_window(2);
        r.focus_window(&1);
        assert_eq!(r.neighbor_step(1, 1600), Some(1600), "a view apart");
        assert!(r.go(true, 1));
        assert_eq!(r.active_workspace(), 5);
        assert!(r.neighbor_step(1, 1600).is_none(), "the grid ends");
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
        r.add_window(1);
        r.add_window(2);
        assert!(r.move_column(-1));
        assert_eq!(order(&r, 4), [2, 1], "traded places");
        assert_eq!(r.active_window(), Some(&2));
        r.focus_workspace_at(5);
        r.add_window(3);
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
        r.add_window(1);
        assert!(!r.cycle_active_width(), "a lone tile has no split");
        r.add_window(2);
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
            r.add_window(w);
        }
        r.focus_window(&4);
        r.set_grid(1, 3);
        assert_eq!(r.workspaces().len(), 3);
        assert_eq!(order(&r, 0), [1]);
        assert_eq!(order(&r, 1), [3, 6], "the middle row stays; the cells above and below join it");
        assert_eq!(order(&r, 2), [2, 4, 5]);
        assert_eq!((r.active_workspace(), r.active_window()), (2, Some(&4)), "the focused window keeps the focus");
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
        r.add_window(3);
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
        r.add_window(1);
        r.add_window(2);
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

        r.add_window(3);
        assert!(r.drop_window(&2, &Landing::Swap(1)), "across cells");
        assert_eq!((order(&r, 0), order(&r, 2)), (vec![1], vec![2, 3]));
        assert_eq!((r.active_workspace(), r.active_window()), (2, Some(&2)));
        assert_eq!(r.drop_rect(None, &Landing::Share(3)), Some((2, Rect { x: 600, y: 400, w: 600, h: 400 })), "a new window shares as it would");
        assert!(r.drop_window(&1, &Landing::Share(3)));
        assert_eq!(order(&r, 2), [2, 3, 1]);
    }

    #[test]
    fn a_cell_comes_back_in_its_saved_shape() {
        let mut r = grid(1, 3);
        for w in 1..=3 {
            r.add_window(w);
        }
        r.cycle_active_width();
        let shape = r.workspaces()[0].tiles().unwrap().shape();
        let mut back = grid(1, 3);
        back.add_window(3);
        back.add_window(9);
        back.add_window(1);
        back.restore_cell(0, &shape, &[Some(1), Some(2), Some(3)], 2);
        assert_eq!(order(&back, 0), [1, 3, 9], "2 is not back yet; 9 was not in it");
        assert_eq!(back.active_window(), Some(&9), "the one added after takes the focus");
        back.add_window(2);
        back.restore_cell(0, &shape, &[Some(1), Some(2), Some(3)], 2);
        let want = rects(&mut r);
        let got = rects(&mut back);
        assert_eq!(got[..2], want[..2], "as it was");
        assert_eq!(order(&back, 0), [1, 2, 3, 9], "9 shares the last");
    }

    fn any_grid(rng: &mut crate::bsp::tests::Rng) -> (usize, usize) {
        (1 + rng.below(3), 1 + rng.below(3))
    }

    #[test]
    fn operations_at_random_keep_the_model_whole() {
        let dirs = [Dir::Left, Dir::Right, Dir::Up, Dir::Down];
        for seed in 0..1000 {
            let mut rng = crate::bsp::tests::Rng::new(seed);
            let mut r: Layout<u32> = Layout::default();
            let (rows, columns) = any_grid(&mut rng);
            r.set_grid(rows, columns);
            let mut windows: Vec<u32> = Vec::new();
            let mut next = 0;
            for step in 0..150 {
                let pick = |rng: &mut crate::bsp::tests::Rng, windows: &[u32]| windows.get(rng.below(windows.len())).copied();
                let delta = if rng.chance(2) { -1 } else { 1 };
                let op = rng.below(20);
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
                    13 if rng.chance(4) => {
                        let (rows, columns) = any_grid(&mut rng);
                        r.set_grid(rows, columns);
                    }
                    14 | 15 => {
                        if let Some(w) = pick(&mut rng, &windows) {
                            r.place(&w, rng.below(r.workspaces().len() + 1));
                        }
                    }
                    16 | 17 => {
                        let (Some(w), Some(target)) = (pick(&mut rng, &windows), pick(&mut rng, &windows)) else { continue };
                        let landing = match rng.below(4) {
                            0 => Landing::Swap(target),
                            1 => Landing::Beside(target, dirs[rng.below(4)]),
                            2 => Landing::Share(target),
                            _ => Landing::Into(rng.below(r.workspaces().len() + 1)),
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
                            let mut cell: Vec<Option<u32>> = r.workspaces()[index].windows().iter().map(|w| Some(*w)).collect();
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
