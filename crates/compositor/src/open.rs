//! A window at a place: `open` starts what a binding opens with its window's tile waiting in a
//! grid's cell, or a drawer awaiting it; `move-window` puts a window or a waiting tile there.
//! Neither moves a display's view or the keyboard.

use subline_config::bind::Opens;
use subline_gesture::EdgeZone;
use subline_ipc::Place;

use crate::{
    grids::MAX_GRIDS,
    launch::Target,
    state::{Subline, window_id},
    tile::Tile,
};

/// A place checked against the grids and drawers there are, grids and cells from 0.
enum At {
    Cell { grid: usize, cell: usize },
    Drawer(EdgeZone),
}

impl Subline {
    /// `opens` started at `place`, else as its binding would; the id its window will have.
    pub fn open(&mut self, opens: &str, place: Option<Place>) -> Result<u64, String> {
        let what = Opens::parse(opens)
            .filter(|o| *o != Opens::Nothing)
            .ok_or_else(|| {
                format!(
                    "{opens}: open terminal, terminal:<command>, files, browser or spawn:<command>"
                )
            })?;
        let command = self
            .opens_command(&what)
            .ok_or_else(|| format!("{opens}: no app opens it"))?;
        let into = match place.map(|p| self.place_at(p)).transpose()? {
            None => Target::AtHand,
            Some(At::Cell { grid, cell }) => Target::Cell { grid, cell },
            Some(At::Drawer(zone)) => Target::Drawer(self.drawer_empty_at(zone)?),
        };
        self.launch_into(&command, into)
            .ok_or_else(|| format!("{command}: it did not start"))
    }

    /// Window or waiting tile `id` to `place`.
    pub fn move_window(&mut self, id: u64, place: Place) -> Result<(), String> {
        let at = self.place_at(place)?;
        let tile = self
            .grids
            .numbers()
            .flat_map(|g| self.grids.get(g).tiles())
            .find(|t| t.id() == id)
            .cloned();
        let held = self
            .drawers_windows()
            .into_iter()
            .find(|w| window_id(w) == id);
        match (at, tile, held) {
            (At::Cell { grid, cell }, Some(tile), _) => self.tile_place(tile, grid, cell),
            (At::Cell { grid, cell }, None, Some(window)) => {
                self.drawer_let_go(&window);
                self.tile_place(Tile::Window(window), grid, cell);
            }
            (At::Drawer(zone), Some(Tile::Window(window)), _) => {
                if crate::state::parent_of(&window).is_some() {
                    return Err(format!("window {id} is a dialog"));
                }
                self.drawer_put_at(zone, &window)?;
            }
            (At::Drawer(_), Some(Tile::Coming(_)), _) => {
                return Err(format!(
                    "{id} is a tile waiting for its window: it goes to a cell"
                ));
            }
            (At::Drawer(zone), None, Some(window)) => self.drawer_put_at(zone, &window)?,
            (_, None, None) => return Err(format!("no window {id} in a grid or a drawer")),
        }
        Ok(())
    }

    /// `place` as a grid's cell there can be, or a drawer.
    fn place_at(&mut self, place: Place) -> Result<At, String> {
        match place {
            Place::Cell { grid: number, cell } => {
                if !(1..=MAX_GRIDS).contains(&number) {
                    return Err(format!("no grid {number}: grids are 1 to {MAX_GRIDS}"));
                }
                let grid = number - 1;
                if !self.grid_exists(grid) {
                    let i = self.current_index().ok_or("no display to make a grid on")?;
                    if !self.grid_or_make(grid, i) {
                        return Err(format!("grid {number} cannot be made"));
                    }
                }
                let layout = self.grids.get(grid);
                let (rows, columns) = layout.grid();
                let cell = match cell {
                    None => layout.current_cell(),
                    Some(n) if (1..=rows * columns).contains(&n) => n - 1,
                    Some(n) => {
                        return Err(format!(
                            "grid {number} cell {n}: the grid has {} cells",
                            rows * columns
                        ));
                    }
                };
                Ok(At::Cell { grid, cell })
            }
            Place::Drawer { zone } => EdgeZone::from_name(&zone)
                .map(At::Drawer)
                .ok_or_else(|| format!("{zone}: no edge zone, as left.bottom")),
        }
    }

    /// `tile` into cell `cell` of grid `grid`, out of wherever it was. Every grid stays on the
    /// cell it is on, with the tile it shows focused if that is still there.
    pub fn tile_place(&mut self, tile: Tile, grid: usize, cell: usize) {
        self.tiles_change_everywhere(|s| {
            let numbers: Vec<usize> = s.grids.numbers().collect();
            let focused: Vec<(usize, Option<Tile>)> = numbers
                .iter()
                .map(|&g| (g, s.grids.get(g).active_tile().cloned()))
                .collect();
            for &g in &numbers {
                s.grids.get_mut(g).remove_tile(&tile);
            }
            s.grids.get_mut(grid).place(&tile, cell);
            for (g, focused) in focused {
                if let Some(focused) = focused.filter(|f| *f != tile) {
                    let layout = s.grids.get_mut(g);
                    let current = layout.current_cell();
                    layout.set_cell_active(current, &focused);
                }
            }
        });
        self.fullscreen_settle();
        self.grids_prune();
        self.shell_changed();
        self.relayout();
        self.session_changed();
        self.verify_invariants();
    }

    /// Where `window` is: its grid's cell, or the zone of the drawer holding it.
    pub fn window_place(&self, window: &smithay::desktop::Window) -> Option<Place> {
        if let Some(zone) = self.drawer_zone_of(window) {
            return Some(Place::Drawer {
                zone: zone.name().to_owned(),
            });
        }
        let grid = self.grid_of_window(window)?;
        let (cell, _) = self.grids.get(grid).locate(window)?;
        Some(Place::Cell {
            grid: grid + 1,
            cell: Some(cell + 1),
        })
    }

    /// Each window whose title or place changed since the events last told it is told now.
    pub fn windows_told(&mut self) {
        if !self.ipc.as_ref().is_some_and(|ipc| ipc.heard()) {
            self.told.clear();
            return;
        }
        let windows: Vec<smithay::desktop::Window> = self
            .grids
            .windows()
            .chain(self.drawers.windows())
            .cloned()
            .collect();
        let mut now = std::collections::HashMap::new();
        for window in windows {
            let id = window_id(&window);
            let record = (
                crate::state::window_title(&window),
                self.window_place(&window),
            );
            if self.told.get(&id).is_some_and(|was| *was != record) {
                self.emit(subline_ipc::Event::WindowChanged {
                    window: crate::ipc::ipc_window(&window),
                    place: record.1.clone(),
                });
            }
            now.insert(id, record);
        }
        self.told = now;
    }
}
