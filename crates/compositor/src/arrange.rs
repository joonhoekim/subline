//! The arrangement document ([layout's arrangement](subline_layout::arrangement)) on the
//! compositor: `layout` tells the grids as they are, `arrange` lays them out as a document says,
//! all at once or not at all.

use std::collections::{HashMap, HashSet};

use subline_layout::{
    arrangement::{ArrangedGrid, ArrangedWindow, Arrangement, describe},
    session::Awaited,
};

use crate::{
    grids::MAX_GRIDS,
    state::{Subline, window_app_id, window_id, window_title},
    tile::Tile,
};

/// A document checked against the grids as they are, ready to lay out.
struct Plan {
    grids: Vec<PlannedGrid>,
}

struct PlannedGrid {
    grid: usize,
    size: (usize, usize),
    cells: Vec<PlannedCell>,
}

struct PlannedCell {
    index: usize,
    tiles: Vec<Planned>,
    shape: Option<subline_layout::TileShape>,
    /// Its way of splitting of its own, if it has one.
    mode: Option<subline_layout::TileMode>,
    active: Option<usize>,
}

enum Planned {
    There(Tile),
    Open(Awaited),
}

impl Subline {
    fn arranged_window(&self, tile: &Tile) -> ArrangedWindow {
        match tile {
            Tile::Window(window) => ArrangedWindow {
                id: Some(window_id(window)),
                app_id: window_app_id(window),
                title: window_title(window),
                pid: self.window_pid(window),
                fullscreen: self.is_fullscreen(window),
                ..ArrangedWindow::default()
            },
            Tile::Coming(id) => {
                let (app_id, command) = self.coming_app(*id).unzip();
                ArrangedWindow {
                    id: Some(*id),
                    app_id,
                    command: command.flatten(),
                    coming: true,
                    ..ArrangedWindow::default()
                }
            }
        }
    }

    fn arranged_grids(&self, only: Option<usize>) -> Vec<ArrangedGrid> {
        self.grids
            .numbers()
            .filter(|&g| only.is_none_or(|o| o == g))
            .map(|g| describe(g + 1, self.grids.get(g), |t| self.arranged_window(t)))
            .collect()
    }

    /// The revision of the arrangement: of every grid, whichever a document holds.
    fn arrangement_revision(&self) -> u64 {
        Arrangement {
            revision: None,
            grids: self.arranged_grids(None),
        }
        .placement()
    }

    /// Grid `grid` (from 1), else every grid, as it is.
    pub fn layout_doc(&self, grid: Option<usize>) -> Result<Arrangement, String> {
        let only = match grid {
            Some(n) if n == 0 || !self.grid_exists(n - 1) => return Err(format!("no grid {n}")),
            Some(n) => Some(n - 1),
            None => None,
        };
        Ok(Arrangement {
            revision: Some(self.arrangement_revision()),
            grids: self.arranged_grids(only),
        })
    }

    /// The grids `doc` holds laid out as it says; their arrangement then.
    pub fn arrange(&mut self, doc: Arrangement) -> Result<Arrangement, String> {
        let numbers = self.arrange_tiles(&doc)?;
        self.fullscreen_settle();
        self.grids_prune();
        self.shell_changed();
        self.relayout();
        self.session_changed();
        self.verify_invariants();
        let grids = self
            .arranged_grids(None)
            .into_iter()
            .filter(|g| numbers.contains(&(g.number - 1)))
            .collect();
        Ok(Arrangement {
            revision: Some(self.arrangement_revision()),
            grids,
        })
    }

    /// The tiles of the grids `doc` holds laid out as it says, and nothing else settled yet:
    /// the login lays the last session out before its grids go to their displays. The grids'
    /// numbers.
    /// Whether `doc` would be laid out now, changing nothing.
    pub fn arrange_check(&self, doc: &Arrangement) -> Result<(), String> {
        self.arrange_plan(doc).map(drop)
    }

    pub fn arrange_tiles(&mut self, doc: &Arrangement) -> Result<Vec<usize>, String> {
        let plan = self.arrange_plan(doc)?;
        let numbers = plan.grids.iter().map(|g| g.grid).collect();
        self.tiles_change_everywhere(|s| s.arrange_apply(plan))?;
        Ok(numbers)
    }

    /// Every tile there is, by its id, with its grid.
    fn tiles_by_id(&self) -> HashMap<u64, (usize, Tile)> {
        self.grids
            .numbers()
            .flat_map(|g| {
                self.grids
                    .get(g)
                    .tiles()
                    .map(move |t| (t.id(), (g, t.clone())))
            })
            .collect()
    }

    fn arrange_plan(&self, doc: &Arrangement) -> Result<Plan, String> {
        if doc.grids.is_empty() {
            return Err("the document holds no grid".into());
        }
        if let Some(revision) = doc.revision
            && revision != self.arrangement_revision()
        {
            return Err("the arrangement changed since that revision; ask for it again".into());
        }
        let tiles = self.tiles_by_id();
        let mut named = HashSet::new();
        let mut grids = Vec::new();
        for g in &doc.grids {
            if !(1..=MAX_GRIDS).contains(&g.number) {
                return Err(format!("no grid {}: grids are 1 to {MAX_GRIDS}", g.number));
            }
            let grid = g.number - 1;
            if grids.iter().any(|p: &PlannedGrid| p.grid == grid) {
                return Err(format!("grid {} twice", g.number));
            }
            let size = match g.size {
                Some([rows, columns]) => {
                    if !subline_config::grid_side_fits(rows)
                        || !subline_config::grid_side_fits(columns)
                    {
                        return Err(format!(
                            "grid {}: {rows} by {columns}; a side is odd, 1 to {}",
                            g.number,
                            subline_config::MAX_GRID_SIDE
                        ));
                    }
                    (rows, columns)
                }
                None if self.grid_exists(grid) => self.grids.get(grid).grid(),
                None => self.settings.grid_size(grid),
            };
            let mut cells: Vec<PlannedCell> = Vec::new();
            for c in &g.cells {
                let place = format!("grid {} cell {}", g.number, c.number);
                if !(1..=size.0 * size.1).contains(&c.number) {
                    return Err(format!("{place}: the grid has {} cells", size.0 * size.1));
                }
                if cells.iter().any(|p| p.index == c.number - 1) {
                    return Err(format!("{place} twice"));
                }
                if let (Some(mode), Some(tiles)) = (c.mode, &c.tiles)
                    && mode != tiles.mode()
                {
                    return Err(format!("{place}: its tiles are not split as its mode"));
                }
                if c.tiles.as_ref().is_some_and(|t| !t.fits()) {
                    return Err(format!("{place}: a share of its tiles is not from 0 to 1"));
                }
                if c.active == Some(0) {
                    return Err(format!("{place}: windows count from 1"));
                }
                if let Some(holds) = c.tiles.as_ref().and_then(|t| t.holds())
                    && holds != c.windows.len()
                {
                    return Err(format!(
                        "{place}: its tiles hold {holds} windows, and it has {}",
                        c.windows.len()
                    ));
                }
                let mut planned = Vec::new();
                for w in &c.windows {
                    planned.push(match w.id {
                        Some(id) => {
                            if !named.insert(id) {
                                return Err(format!("window {id} twice"));
                            }
                            let (_, tile) = tiles
                                .get(&id)
                                .ok_or_else(|| format!("{place}: no window {id} in a grid"))?;
                            Planned::There(tile.clone())
                        }
                        None => Planned::Open(self.arrange_opened(w, &place)?),
                    });
                }
                let all_new = planned.iter().all(|p| matches!(p, Planned::Open(_)));
                cells.push(PlannedCell {
                    index: c.number - 1,
                    tiles: planned,
                    shape: c.tiles.clone(),
                    mode: c.mode,
                    active: c.active.filter(|_| all_new).map(|a| a - 1),
                });
            }
            grids.push(PlannedGrid { grid, size, cells });
        }
        for (id, (grid, _)) in &tiles {
            if grids.iter().any(|p| p.grid == *grid) && !named.contains(id) {
                return Err(format!(
                    "window {id} is in grid {} and not in the document",
                    grid + 1
                ));
            }
        }
        if !grids
            .iter()
            .all(|p| self.grid_exists(p.grid) || self.current_index().is_some())
        {
            return Err("no display to make a grid on".into());
        }
        Ok(Plan { grids })
    }

    /// A window to open: its app, started by its command or else its desktop entry.
    fn arrange_opened(&self, w: &ArrangedWindow, place: &str) -> Result<Awaited, String> {
        let app_id = w
            .app_id
            .clone()
            .ok_or_else(|| format!("{place}: a window to open names its app_id"))?;
        let command = w
            .command
            .clone()
            .or_else(|| crate::session::command_for(&app_id))
            .ok_or_else(|| format!("{place}: no command, and no desktop entry for {app_id}"))?;
        Ok(Awaited {
            command: subline_layout::preset::in_dir(&command, w.cwd.as_deref()),
            app_id,
            title: w.title.clone(),
        })
    }

    fn arrange_apply(&mut self, plan: Plan) -> Result<(), String> {
        let mut kept = Vec::new();
        // The tile each grid's view is on, which keeps the focus if it stays there.
        let focused: Vec<Option<Tile>> = plan
            .grids
            .iter()
            .map(|p| {
                self.grid_exists(p.grid)
                    .then(|| self.grids.get(p.grid).active_tile().cloned())
                    .flatten()
            })
            .collect();
        // Every tile the document places leaves where it is first, so one may take another's.
        for p in &plan.grids {
            for c in &p.cells {
                for planned in &c.tiles {
                    if let Planned::There(tile) = planned {
                        for g in self.grids.numbers().collect::<Vec<_>>() {
                            self.grids.get_mut(g).remove_tile(tile);
                        }
                    }
                }
            }
        }
        for (p, focused) in plan.grids.into_iter().zip(focused) {
            if !self.grid_exists(p.grid) {
                let i = self.current_index().ok_or("no display to make a grid on")?;
                if !self.grid_or_make(p.grid, i) {
                    return Err(format!("grid {} cannot be made", p.grid + 1));
                }
            }
            let layout = self.grids.get_mut(p.grid);
            layout.set_grid(p.size.0, p.size.1);
            // A cell the document leaves out is empty, with no way of splitting of its own.
            for i in 0..p.size.0 * p.size.1 {
                if !p.cells.iter().any(|c| c.index == i) {
                    layout.set_cell_mode(i, None);
                }
            }
            for c in p.cells {
                let tiles: Vec<Option<Tile>> = c
                    .tiles
                    .into_iter()
                    .map(|planned| match planned {
                        Planned::There(tile) => tile,
                        Planned::Open(awaited) => {
                            let id = crate::state::tile_id();
                            kept.push((id, awaited));
                            Tile::Coming(id)
                        }
                    })
                    .map(Some)
                    .collect();
                let layout = self.grids.get_mut(p.grid);
                let own = c.mode.is_some();
                layout.fill_cell(
                    c.index,
                    &tiles,
                    c.shape.as_ref(),
                    c.active.unwrap_or(0),
                    own,
                );
                if c.shape.is_none() {
                    layout.set_cell_mode(c.index, c.mode);
                }
            }
            let layout = self.grids.get_mut(p.grid);
            // The window the keyboard was on keeps it if it stays where the grid looks.
            if let Some(focused) = focused {
                let cell = layout.current_cell();
                layout.set_cell_active(cell, &focused);
            }
        }
        self.comings_keep(kept, crate::session::RESTORE_WAIT);
        Ok(())
    }
}
