//! Session restore: every grid's arrangement is saved as it changes and its apps are started
//! again next session, each window back in its grid. Each app also reopens at the width it was
//! last given. A grid's cells are saved row by row with the shape of their tiles, and the
//! display it belongs to by EDID; which grid each display showed is saved too.

use std::{
    collections::HashMap,
    path::PathBuf,
    time::{Duration, Instant},
};

use serde::{Deserialize, Serialize};
use smithay::{desktop::Window, reexports::calloop::timer::{TimeoutAction, Timer}};

use crate::{
    bsp::Shape,
    desktop,
    ipc::ipc_window,
    ribbon::{ColumnWidth, Mode},
    state::{Subline, window_id},
};

/// Windows from the last session that have not come back by then are given up on.
const RESTORE_WAIT: Duration = Duration::from_secs(30);
const SAVE_DELAY: Duration = Duration::from_secs(1);

#[derive(Debug, Default, Clone, PartialEq, Serialize, Deserialize)]
struct Saved {
    /// The first grid as files before there were several saved it.
    #[serde(default, skip_serializing)]
    active: usize,
    #[serde(default, skip_serializing)]
    workspaces: Vec<SavedWorkspace>,
    #[serde(default)]
    grids: Vec<SavedGrid>,
    widths: HashMap<String, ColumnWidth>,
    /// Rows and columns, when saved from a grid.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    grid: Option<[usize; 2]>,
    /// The grid each display showed, by EDID; the main display's first.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    displays: Vec<SavedDisplay>,
}

impl Saved {
    fn read(text: &str) -> Option<Self> {
        let mut saved: Saved = serde_json::from_str(text).ok()?;
        if saved.grids.is_empty() && !saved.workspaces.is_empty() {
            saved.grids.push(SavedGrid { active: saved.active, workspaces: std::mem::take(&mut saved.workspaces), display: None, size: None });
        }
        // From before grids belonged to displays: those with windows (and the first) are the
        // display's that showed them, else the main display's.
        if saved.grids.iter().all(|g| g.display.is_none()) {
            for (n, grid) in saved.grids.iter_mut().enumerate() {
                if n == 0 || grid.workspaces.iter().any(|w| !w.columns.is_empty()) {
                    grid.display = Some(saved.displays.iter().find(|d| d.grid == n).map(|d| d.edid.clone()).unwrap_or_default());
                }
            }
        }
        Some(saved)
    }
}

#[derive(Debug, Default, Clone, PartialEq, Serialize, Deserialize)]
struct SavedGrid {
    active: usize,
    workspaces: Vec<SavedWorkspace>,
    /// The EDID of the display it belongs to, empty for the main display; none for a number no
    /// grid had.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    display: Option<String>,
    /// Its rows and columns, when saved from a grid; else the file's `grid`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    size: Option<[usize; 2]>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
struct SavedDisplay {
    edid: String,
    grid: usize,
}

#[derive(Debug, Default, Clone, PartialEq, Serialize, Deserialize)]
struct SavedWorkspace {
    active: usize,
    columns: Vec<SavedColumn>,
    /// A grid cell's tiles, the columns being its windows in order.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    tiles: Option<Shape>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
struct SavedColumn {
    app_id: String,
    width: ColumnWidth,
}

/// `grid`, `workspace` and `column` are where it was saved; `at` the workspace it goes to, which
/// in fixed mode is the saved one or, past the last, the last, and in grid mode the saved cell
/// or the nearest one there is.
#[derive(Debug)]
struct Slot {
    grid: usize,
    workspace: usize,
    column: usize,
    at: usize,
    app_id: String,
    width: ColumnWidth,
    active: bool,
    focused: bool,
    taken: Option<u64>,
}

#[derive(Debug, Default)]
pub struct Session {
    /// Saving and restoring at all: the device session does, tests and nested runs do not.
    enabled: bool,
    saved: Saved,
    save_pending: bool,
    slots: Vec<Slot>,
    until: Option<Instant>,
    /// Each saved grid cell's shape, its focused tile and its number of windows, by grid and
    /// cell, when the grid is as it was saved.
    shapes: HashMap<(usize, usize), (Shape, usize, usize)>,
}

fn path() -> PathBuf {
    let base = std::env::var_os("XDG_STATE_HOME").map(PathBuf::from).unwrap_or_else(|| {
        std::env::var_os("HOME").map(PathBuf::from).unwrap_or_default().join(".local/state")
    });
    base.join("subline/session.json")
}

fn command_for(app_id: &str) -> Option<String> {
    let lower = app_id.to_lowercase();
    let apps = desktop::applications();
    let exec = |e: &desktop::Entry| e.get("Exec").map(crate::home::strip_field_codes);
    apps.iter()
        .find(|(id, _)| id.to_lowercase() == lower)
        .or_else(|| apps.iter().find(|(_, e)| e.get("StartupWMClass").is_some_and(|c| c.to_lowercase() == lower)))
        .or_else(|| apps.iter().find(|(id, _)| id.to_lowercase().rsplit('.').next() == Some(lower.as_str())))
        .and_then(|(_, e)| exec(e))
}

impl Subline {
    pub fn session_start(&mut self, restore: bool) {
        self.session.enabled = true;
        let saved = std::fs::read_to_string(path()).ok().and_then(|t| Saved::read(&t)).unwrap_or_default();
        self.session.saved.widths = saved.widths.clone();
        while self.grids.len() < saved.grids.len() {
            self.grids.push(self.blank_ribbon(self.grids.len()));
        }
        let was = |g: usize| saved.grids.get(g).and_then(|grid| grid.size).or(saved.grid);
        let modes: Vec<Mode> = (0..saved.grids.len()).map(|g| self.grid_ref(g).mode()).collect();
        let target = |g: usize, w: usize| match modes[g] {
            Mode::Grid { rows, columns } => match was(g) {
                Some([was_rows, was]) => crate::ribbon::centred_cell(w, (was_rows, was), (rows, columns)),
                None => w.min(rows * columns - 1),
            },
            Mode::Fixed(count) => w.min(count - 1),
            Mode::Dynamic => w,
        };
        let main = self.primary_output().map(crate::screens::screen_key);
        for (g, grid) in saved.grids.iter().enumerate() {
            let home = grid.display.clone().filter(|d| !d.is_empty()).or_else(|| grid.display.as_ref().and(main.clone()));
            if home.is_some() {
                if self.screens.owned.len() <= g {
                    self.screens.owned.resize(g + 1, Default::default());
                }
                self.screens.owned[g] = crate::screens::Owned { home, display: None };
            }
        }
        let last = self.settings.choice("workspaces.start") == "last";
        if self.ribbon.kept() && last {
            for (g, grid) in saved.grids.iter().enumerate() {
                self.grid_mut(g).focus_workspace_at(target(g, grid.active));
            }
        }
        // The slots first, so the grids whose windows are coming back stay through the settling.
        let mut commands = Vec::new();
        for (g, grid) in saved.grids.iter().enumerate().filter(|_| restore) {
            for (w, ws) in grid.workspaces.iter().enumerate() {
                for (c, col) in ws.columns.iter().enumerate() {
                    let Some(command) = command_for(&col.app_id) else {
                        tracing::info!(app_id = col.app_id, "restore: no desktop entry");
                        continue;
                    };
                    let (active, focused) = (c == ws.active, c == ws.active && w == grid.active);
                    let slot = Slot { grid: g, workspace: w, column: c, at: target(g, w), app_id: col.app_id.clone(), width: col.width, active, focused, taken: None };
                    self.session.slots.push(slot);
                    commands.push(command);
                }
            }
        }
        self.session_displays(&saved.displays, last);
        let same_grid: Vec<bool> = (0..saved.grids.len()).map(|g| was(g).is_some() && was(g) == self.grid_ref(g).grid().map(|(r, c)| [r, c])).collect();
        self.session.shapes = saved
            .grids
            .iter()
            .enumerate()
            .flat_map(|(g, grid)| grid.workspaces.iter().enumerate().map(move |(w, ws)| ((g, w), ws)))
            .filter_map(|((g, w), ws)| Some(((g, w), (ws.tiles.clone().filter(|_| same_grid[g])?, ws.active, ws.columns.len()))))
            .collect();
        self.relayout();
        for command in commands {
            self.launch(&command, None);
        }
        if !self.session.slots.is_empty() {
            tracing::info!(windows = self.session.slots.len(), "restore");
            let until = Instant::now() + RESTORE_WAIT;
            self.session.until = Some(until);
            let _ = self.loop_handle.insert_source(Timer::from_deadline(until), |_, _, state| {
                state.session.slots.clear();
                state.session.until = None;
                state.grids_prune();
                state.relayout();
                TimeoutAction::Drop
            });
        }
    }

    /// Whether windows are still awaited back in grid `grid`.
    pub fn session_awaits(&self, grid: usize) -> bool {
        self.session.slots.iter().any(|s| s.grid == grid && s.taken.is_none())
    }

    /// The grids go to their displays, and displays there now show the grids they showed;
    /// those not plugged in are remembered for when they come. The main display keeps the grid
    /// it has unless the login starts where the last session was.
    fn session_displays(&mut self, saved: &[SavedDisplay], last: bool) {
        let mut want = Vec::new();
        for display in saved {
            match self.screens.list.iter().position(|s| crate::screens::screen_key(&s.output) == display.edid) {
                Some(0) if !last => {}
                Some(i) => want.push((i, display.grid)),
                None => {
                    if !self.screens.remembered.iter().any(|(k, _)| *k == display.edid) {
                        self.screens.remembered.push((display.edid.clone(), display.grid));
                    }
                }
            }
        }
        self.grids_settle(&want);
    }

    /// At its first commit, before it is first sized.
    pub fn session_window_ready(&mut self, window: &Window) {
        if !self.session.enabled {
            return;
        }
        if window.toplevel().is_some_and(|t| t.parent().is_some()) {
            return;
        }
        let Some(app_id) = ipc_window(window).app_id else { return };
        let id = window_id(window);
        let slots = &mut self.session.slots;
        if let Some(i) = slots.iter().position(|s| s.taken.is_none() && s.app_id == app_id) {
            slots[i].taken = Some(id);
            let slot = &slots[i];
            let grid = slot.grid;
            // Workspaces and columns come back in order among those already back in the grid,
            // whatever order the windows arrive in.
            let mut back: Vec<usize> = slots.iter().filter(|s| s.grid == grid && s.taken.is_some() && s.workspace < slot.workspace).map(|s| s.workspace).collect();
            back.sort_unstable();
            back.dedup();
            let before = |s: &Slot| (s.workspace, s.column) < (slot.workspace, slot.column);
            let column = slots.iter().filter(|s| s.grid == grid && s.taken.is_some() && s.at == slot.at && before(s)).count();
            let new = !slots.iter().any(|s| s.grid == grid && s.taken.is_some_and(|t| t != id) && s.workspace == slot.workspace);
            let (width, saved_at, at) = (slot.width, slot.workspace, slot.at);
            if let Some(g) = self.grid_of_window(window) {
                self.grid_mut(g).remove_window(window);
            }
            let workspace = if self.ribbon.kept() { at } else { back.len() };
            self.grid_mut(grid).place(window, workspace, column, width, new);
            if let Some((shape, active, count)) = self.session.shapes.get(&(grid, saved_at)).cloned() {
                let mut windows = vec![None; count];
                for s in self.session.slots.iter().filter(|s| s.grid == grid && s.workspace == saved_at) {
                    windows[s.column] = s.taken.and_then(|id| self.grid_ref(grid).windows().find(|w| window_id(w) == id).cloned());
                }
                self.grid_mut(grid).restore_cell(at, &shape, &windows, active);
            }
            // Once all are back each grid's focus goes where it was, unless a fixed login
            // starts on the default workspace.
            if self.session.slots.iter().all(|s| s.taken.is_some()) {
                let stay = self.ribbon.kept() && self.settings.choice("workspaces.start") == "default";
                let slots = &self.session.slots;
                let focus: Vec<(usize, u64)> = slots.iter().filter(|s| s.active && !s.focused).chain(slots.iter().filter(|s| s.focused)).filter_map(|s| Some((s.grid, s.taken?))).collect();
                let starts: Vec<usize> = (0..self.grids.len()).map(|g| self.grid_ref(g).active_workspace()).collect();
                for (grid, id) in focus {
                    let window = self.grid_ref(grid).windows().find(|w| window_id(w) == id).cloned();
                    if let Some(window) = window {
                        self.grid_mut(grid).focus_window(&window);
                    }
                }
                if stay {
                    for (g, at) in starts.into_iter().enumerate() {
                        self.grid_mut(g).focus_workspace_at(at);
                    }
                }
                self.session.slots.clear();
                self.session.until = None;
            }
            self.grid_shown_changed(grid);
        } else if let Some(width) = self.session.saved.widths.get(&app_id) {
            self.ribbon.set_width(window, *width);
        }
        self.relayout();
    }

    pub fn session_changed(&mut self) {
        if !self.session.enabled {
            return;
        }
        let kept = self.ribbon.kept();
        let mut saved = Saved {
            grid: self.ribbon.grid().map(|(rows, columns)| [rows, columns]),
            widths: self.session.saved.widths.clone(),
            ..Saved::default()
        };
        for g in 0..self.grids.len() {
            let Some(home) = self.screens.owned.get(g).and_then(|o| o.home.clone()) else {
                saved.grids.push(SavedGrid::default());
                continue;
            };
            let ribbon = self.grid_ref(g);
            let size = ribbon.grid().map(|(rows, columns)| [rows, columns]);
            let mut grid = SavedGrid { active: ribbon.active_workspace(), workspaces: Vec::new(), display: Some(home), size };
            for ws in ribbon.workspaces() {
                let columns: Vec<SavedColumn> = ws
                    .columns()
                    .iter()
                    .filter_map(|c| {
                        let app_id = ipc_window(&c.window).app_id?;
                        saved.widths.insert(app_id.clone(), c.width);
                        Some(SavedColumn { app_id, width: c.width })
                    })
                    .collect();
                // A shape only fits when every window in it is saved.
                let tiles = ws.tiles().filter(|_| columns.len() == ws.columns().len()).map(|t| t.shape());
                if columns.is_empty() && kept {
                    grid.workspaces.push(SavedWorkspace::default());
                } else if !columns.is_empty() {
                    grid.workspaces.push(SavedWorkspace { active: ws.active_column().min(columns.len() - 1), columns, tiles });
                }
            }
            grid.active = grid.active.min(grid.workspaces.len().saturating_sub(1));
            saved.grids.push(grid);
        }
        while saved.grids.last().is_some_and(|g| g.display.is_none()) {
            saved.grids.pop();
        }
        saved.displays = (0..self.screens.list.len())
            .map(|i| SavedDisplay { edid: crate::screens::screen_key(&self.screens.list[i].output), grid: self.grid_of_screen(i) })
            .chain(self.screens.remembered.iter().map(|(edid, grid)| SavedDisplay { edid: edid.clone(), grid: *grid }))
            .collect();
        // While the last session is coming back, what is on screen is not yet the arrangement.
        if saved == self.session.saved || self.session.until.is_some() {
            return;
        }
        self.session.saved = saved;
        if self.session.save_pending {
            return;
        }
        self.session.save_pending = true;
        let _ = self.loop_handle.insert_source(Timer::from_duration(SAVE_DELAY), |_, _, state| {
            state.session.save_pending = false;
            let path = path();
            if let Some(dir) = path.parent() {
                let _ = std::fs::create_dir_all(dir);
            }
            match serde_json::to_string_pretty(&state.session.saved) {
                Ok(text) => {
                    if let Err(err) = std::fs::write(&path, text) {
                        tracing::warn!(%err, path = %path.display(), "session");
                    }
                }
                Err(err) => tracing::warn!(%err, "session"),
            }
            TimeoutAction::Drop
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_saved_form_reads_back() {
        let saved = Saved {
            grids: vec![SavedGrid {
                active: 0,
                workspaces: vec![SavedWorkspace { active: 0, columns: vec![SavedColumn { app_id: "org.gnome.Console".into(), width: ColumnWidth::Third }], tiles: None }],
                display: Some("Dell|U2720Q|123".into()),
                size: None,
            }],
            widths: HashMap::from([("firefox".to_owned(), ColumnWidth::TwoThirds)]),
            displays: vec![SavedDisplay { edid: "Dell|U2720Q|123".into(), grid: 1 }],
            ..Saved::default()
        };
        let text = serde_json::to_string(&saved).unwrap();
        assert!(text.contains("\"two-thirds\""), "{text}");
        assert_eq!(Saved::read(&text).unwrap(), saved);
    }

    /// A session.json as written before the widths were the layout's own type.
    const OLD_FILE: &str = r#"{
  "grids": [
    {
      "active": 1,
      "workspaces": [
        {
          "active": 0,
          "columns": [
            { "app_id": "a", "width": "third" },
            { "app_id": "b", "width": "half" },
            { "app_id": "c", "width": "two-thirds" }
          ]
        },
        {
          "active": 1,
          "columns": [
            { "app_id": "d", "width": "five-sixths" },
            { "app_id": "e", "width": "full" }
          ],
          "tiles": { "split": { "ratio": 0.5, "first": "leaf", "second": "leaf" } }
        }
      ],
      "display": ""
    }
  ],
  "widths": { "a": "third", "e": "full" },
  "grid": [1, 2],
  "displays": [{ "edid": "Dell|U2720Q|123", "grid": 0 }]
}"#;

    #[test]
    fn an_old_file_reads_and_writes_the_same() {
        let saved = Saved::read(OLD_FILE).unwrap();
        let widths: Vec<ColumnWidth> = saved.grids[0].workspaces.iter().flat_map(|w| &w.columns).map(|c| c.width).collect();
        use ColumnWidth::*;
        assert_eq!(widths, [Third, Half, TwoThirds, FiveSixths, Full]);
        let written = serde_json::to_value(&saved).unwrap();
        assert_eq!(written, serde_json::from_str::<serde_json::Value>(OLD_FILE).unwrap());
    }

    #[test]
    fn a_file_from_before_grids_is_the_first_grid() {
        let saved = Saved::read(r#"{"active":1,"workspaces":[{"active":0,"columns":[]},{"active":0,"columns":[{"app_id":"a","width":"full"}]}],"widths":{}}"#).unwrap();
        assert_eq!(saved.grids.len(), 1);
        assert_eq!(saved.grids[0].active, 1);
        assert_eq!(saved.grids[0].workspaces[1].columns[0].app_id, "a");
        assert_eq!(saved.grids[0].display.as_deref(), Some(""), "the main display's");
    }

    #[test]
    fn grids_from_before_belong_to_the_display_that_showed_them() {
        let cell = r#"{"active":0,"workspaces":[{"active":0,"columns":[{"app_id":"a","width":"full"}]}]}"#;
        let empty = r#"{"active":0,"workspaces":[]}"#;
        let text = format!(r#"{{"grids":[{empty},{cell},{empty}],"widths":{{}},"displays":[{{"edid":"M","grid":1}}]}}"#);
        let saved = Saved::read(&text).unwrap();
        let homes: Vec<_> = saved.grids.iter().map(|g| g.display.as_deref()).collect();
        assert_eq!(homes, [Some(""), Some("M"), None]);
    }
}
