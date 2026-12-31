//! `open` starts what a binding opens, optionally floating in the current cell. A grid or drawer
//! target for `open` or `move-window` leaves the display's view and the keyboard in place.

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
    Floating,
    /// A cell of a grid, else the cell the grid is on; the grid may be one to make.
    Cell {
        grid: usize,
        cell: Option<usize>,
    },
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
            Some(At::Floating) => Target::Floating,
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
            .drawers
            .held()
            .map(|(_, w)| w)
            .find(|w| window_id(w) == id)
            .cloned();
        match (at, tile, held) {
            (At::Floating, _, _) => return Err("floating is only for open".into()),
            (At::Cell { grid, cell }, Some(tile), _) => self.tile_place(tile, grid, cell),
            (At::Cell { grid, cell }, None, Some(window)) => {
                self.drawer_let_go(&window);
                self.tile_place(Tile::Window(window), grid, cell);
            }
            (At::Drawer(zone), Some(Tile::Window(window)), _) => {
                self.drawer_put_at(zone, &window)?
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

    /// Resolve grid numbers, cell coordinates and drawer zones.
    fn place_at(&mut self, place: Place) -> Result<At, String> {
        match place {
            Place::Floating => Ok(At::Floating),
            Place::Cell { grid: number, cell } => {
                if !(1..=MAX_GRIDS).contains(&number) {
                    return Err(format!("no grid {number}: grids are 1 to {MAX_GRIDS}"));
                }
                let grid = number - 1;
                // Made only once the request is sure to be carried out.
                let (rows, columns) = if self.grid_exists(grid) {
                    self.grids.get(grid).grid()
                } else if self.current_index().is_some() {
                    self.settings.grid_size(grid)
                } else {
                    return Err("no display to make a grid on".into());
                };
                let cell = match cell {
                    Some(at) => Some(at.index((rows, columns)).ok_or_else(|| {
                        format!("grid {number} cell {at}: the grid is {rows} by {columns}")
                    })?),
                    None => None,
                };
                Ok(At::Cell { grid, cell })
            }
            Place::Drawer { zone } => EdgeZone::from_name(&zone)
                .map(At::Drawer)
                .ok_or_else(|| format!("{zone}: no edge zone, as left.bottom")),
        }
    }

    /// `tile` into cell `cell` of grid `grid`, else the cell the grid is on, out of wherever it
    /// was; a grid there is not yet is made on the display at hand. Every grid stays on the
    /// cell it is on, with the tile it shows focused if that is still there.
    pub fn tile_place(&mut self, tile: Tile, grid: usize, cell: Option<usize>) {
        if !self.grid_exists(grid)
            && !self
                .current_index()
                .is_some_and(|i| self.grid_or_make(grid, i))
        {
            return;
        }
        self.tiles_change_everywhere(|s| {
            let numbers: Vec<usize> = s.grids.numbers().collect();
            let focused = s.grids_focused(&numbers);
            for &g in &numbers {
                s.grids.get_mut(g).remove_tile(&tile);
            }
            let layout = s.grids.get_mut(grid);
            let cell = cell.unwrap_or_else(|| layout.current_cell());
            layout.place(&tile, cell);
            s.grids_refocus(focused);
        });
        self.fullscreen_settle();
        self.grids_prune();
        self.shell_changed();
        self.relayout();
        self.session_changed();
        self.verify_invariants();
    }

    /// The tile each of `grids` shows focused, to keep across a change of their tiles.
    pub fn grids_focused(&self, grids: &[usize]) -> Vec<(usize, Tile)> {
        grids
            .iter()
            .filter(|&&g| self.grid_exists(g))
            .filter_map(|&g| Some((g, self.grids.get(g).active_tile()?.clone())))
            .collect()
    }

    /// Each grid shows the tile it showed focused again, if it is still in the cell the grid
    /// is on: the keyboard stays where it was.
    pub fn grids_refocus(&mut self, focused: Vec<(usize, Tile)>) {
        for (g, tile) in focused {
            if self.grid_exists(g) {
                let layout = self.grids.get_mut(g);
                let current = layout.current_cell();
                layout.set_cell_active(current, &tile);
            }
        }
    }

    /// Where `window` is: its grid's cell, or the zone of the drawer holding it.
    pub fn window_place(&self, window: &smithay::desktop::Window) -> Option<Place> {
        if let Some(zone) = self.drawer_zone_of(window) {
            return Some(Place::Drawer {
                zone: zone.name().to_owned(),
            });
        }
        let grid = self.grid_of_window(window)?;
        let layout = self.grids.get(grid);
        let (cell, _) = layout.locate(window)?;
        Some(Place::Cell {
            grid: grid + 1,
            cell: Some(subline_ipc::CellAt::of(cell, layout.grid())),
        })
    }

    /// Every window the events tell of: tiles, drawers' windows, dialogs, picture in picture.
    fn windows_heard(&self) -> Vec<smithay::desktop::Window> {
        self.grids
            .windows()
            .chain(self.drawers.windows())
            .chain(self.pip.windows())
            .chain(&self.dialogs)
            .cloned()
            .collect()
    }

    fn window_record(&self, window: &smithay::desktop::Window) -> Told {
        (
            crate::state::window_title(window),
            self.window_place(window),
        )
    }

    /// Each window whose title or place changed since the events last told it is told now;
    /// with `only`, that window alone (its title changed).
    pub fn windows_told(&mut self, only: Option<&smithay::desktop::Window>) {
        if !self.ipc.as_ref().is_some_and(|ipc| ipc.heard()) {
            self.told.clear();
            return;
        }
        let windows = match only {
            Some(window) => vec![window.clone()],
            None => self.windows_heard(),
        };
        let mut now = std::collections::HashMap::new();
        for window in windows {
            // A window not placed yet is told when it opens, with its place. Its id is not asked:
            // asking gives it one, and then it cannot take the id of the tile kept for it.
            let id = match only {
                Some(_) => match crate::state::window_id_given(&window) {
                    Some(id) if self.told.contains_key(&id) => id,
                    Some(_) | None => continue,
                },
                None => window_id(&window),
            };
            let record = self.window_record(&window);
            if self.told.get(&id).is_some_and(|was| *was != record) {
                self.emit(subline_ipc::Event::WindowChanged {
                    window: crate::ipc::ipc_window(&window),
                    place: record.1.clone(),
                });
            }
            now.insert(id, record);
        }
        match only {
            Some(_) => self.told.extend(now),
            None => self.told = now,
        }
    }

    /// Someone began to listen: what every window is now is what they were told.
    pub fn windows_told_from_now(&mut self) {
        self.told = self
            .windows_heard()
            .iter()
            .map(|w| (window_id(w), self.window_record(w)))
            .collect();
    }
}

/// A window's title and place as the events told them.
pub type Told = (Option<String>, Option<Place>);
