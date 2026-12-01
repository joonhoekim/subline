//! The layouts' saved form: every grid's arrangement as saved, and
//! the rules that put the windows coming back where they were. A grid's cells are saved row by
//! row with the shape of their tiles, and the display it belongs to by EDID; which grid each
//! display showed is saved too. The platform reads and writes the file, starts the apps and
//! keeps the timers.

use std::{
    collections::HashMap,
    time::{Duration, Instant},
};

use serde::{Deserialize, Serialize};
use subline_grid::Grid;

use crate::{
    Layout, TileMode, TileShape,
    preset::{Preset, in_dir},
};

/// The grids by number as the platform keeps them: each with its layout and the EDID of the
/// display it belongs to, and the grids remembered for displays not plugged in.
pub trait Grids<W: PartialEq + Clone> {
    /// Numbers there are, with a grid or not.
    fn len(&self) -> usize;
    fn get(&self, grid: usize) -> &Layout<W>;
    fn get_mut(&mut self, grid: usize) -> &mut Layout<W>;
    fn home(&self, grid: usize) -> Option<&str>;
    /// Grid `grid` belongs to `home` from now on, on no display until the grids settle.
    fn send_home(&mut self, grid: usize, home: String);
    /// The grid each display not plugged in showed when it went, by its EDID.
    fn all_remembered(&self) -> &[(String, usize)];

    fn grid_of_window(&self, window: &W) -> Option<usize> {
        (0..self.len()).find(|&g| self.get(g).windows().any(|w| w == window))
    }
}

/// Windows from the last session that have not come back by then are given up on.
pub const RESTORE_WAIT: Duration = Duration::from_secs(30);
pub const SAVE_DELAY: Duration = Duration::from_secs(1);

#[derive(Debug, Default, Clone, PartialEq, Serialize, Deserialize)]
pub struct Saved {
    #[serde(default)]
    pub grids: Vec<SavedGrid>,
    /// The grid each display showed, by EDID; the main display's first.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub displays: Vec<SavedDisplay>,
    /// Do not disturb was on.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub quiet: bool,
    /// The rotation the built-in panel was locked at, in quarter turns.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rotation_lock: Option<u8>,
    /// The windows the drawers held, by drawer.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub drawers: Vec<SavedDrawer>,
}

/// A drawer's window: a window out of every grid, kept in a place an edge zone or a key opens.
#[derive(Debug, Default, Clone, PartialEq, Serialize, Deserialize)]
pub struct SavedDrawer {
    /// Whose it is: `zone:<edge zone>`, `bound:<binding>`, or nothing for one filled on the spot.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub whose: String,
    pub app_id: String,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub maximized: bool,
}

impl Saved {
    pub fn read(text: &str) -> Option<Self> {
        serde_json::from_str(text).ok()
    }

    /// Grid `g`'s rows and columns when it was saved.
    fn was(&self, g: usize) -> Option<[usize; 2]> {
        self.grids.get(g).and_then(|grid| grid.size)
    }
}

#[derive(Debug, Default, Clone, PartialEq, Serialize, Deserialize)]
pub struct SavedGrid {
    pub active: usize,
    pub cells: Vec<SavedCell>,
    /// The EDID of the display it belongs to, empty for the main display; none for a number no
    /// grid had.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub display: Option<String>,
    /// Its rows and columns; none for a number no grid had.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub size: Option<[usize; 2]>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SavedDisplay {
    pub edid: String,
    pub grid: usize,
}

#[derive(Debug, Default, Clone, PartialEq, Serialize, Deserialize)]
pub struct SavedCell {
    pub active: usize,
    pub windows: Vec<SavedWindow>,
    /// The cell's tiles, filled with its windows in order.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tiles: Option<TileShape>,
    /// The way of splitting chosen for the cell; none for one that follows the setting.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mode: Option<TileMode>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SavedWindow {
    pub app_id: String,
    /// Its title then, which tells apart the windows of one app.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
}

/// A saved cell's tiles to lay out again as its windows come.
#[derive(Debug, Clone)]
struct KeptShape {
    shape: TileShape,
    /// The tile that had the focus.
    active: usize,
    /// How many windows the shape holds.
    windows: usize,
    /// The cell keeps the shape's way of splitting as its own: a preset's, or one the session
    /// saved as the cell's own. Otherwise it follows the policy once laid out.
    own: bool,
}

/// `grid`, `cell` and `tile` are where it was saved; `at` the cell
/// it goes to: the saved one, or the nearest one there is.
#[derive(Debug)]
struct Slot<W> {
    grid: usize,
    cell: usize,
    tile: usize,
    at: usize,
    app_id: String,
    /// What its command runs (`program`).
    program: String,
    title: Option<String>,
    active: bool,
    focused: bool,
    taken: Option<W>,
}

#[derive(Debug)]
pub struct Session<W> {
    /// Saving and restoring at all: the device session does, tests do not.
    pub enabled: bool,
    /// The session is on its way out (a reboot, a power off): the apps closing would only
    /// empty the arrangement, so nothing more is saved.
    pub ending: bool,
    saved: Saved,
    pub save_pending: bool,
    slots: Vec<Slot<W>>,
    /// Until when windows from the last session are awaited.
    pub until: Option<Instant>,
    /// The session starts where the last one was: each grid on its cell, focus where it was.
    pub last: bool,
    /// Each saved grid cell's shape, by grid and cell, when the grid is as it was saved.
    shapes: HashMap<(usize, usize), KeptShape>,
    /// Second and later windows of a program (a browser's, and its web apps' under other app
    /// IDs), each started a while after a window before has come: two starts at once race for
    /// one profile, and the loser shows an error or keeps a second browser on it. App ID and
    /// command.
    later: Vec<(String, String)>,
    /// Programs whose next start waits out that while.
    waiting: Vec<String>,
}

impl<W> Default for Session<W> {
    fn default() -> Self {
        Self {
            enabled: false,
            ending: false,
            saved: Saved::default(),
            save_pending: false,
            slots: Vec::new(),
            until: None,
            last: false,
            shapes: HashMap::new(),
            later: Vec::new(),
            waiting: Vec::new(),
        }
    }
}

/// What became of a window at its first commit.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Ready {
    /// It was awaited and went back into grid `0`.
    Placed(usize),
    None,
}

impl<W: PartialEq + Clone> Session<W> {
    /// Grids go back to the displays they belong to, each to the cell it was on if the login
    /// starts where the last session was (`last`); with
    /// `restore`, every saved window is awaited back. `main` is the main display's EDID. The
    /// commands that start the apps, for those `command_for` knows; `grids` has as many numbers
    /// as `saved` already.
    pub fn start(
        &mut self,
        saved: &Saved,
        grids: &mut impl Grids<W>,
        main: Option<String>,
        last: bool,
        restore: bool,
        command_for: impl Fn(&str) -> Option<String>,
    ) -> Vec<String> {
        self.enabled = true;
        let sizes: Vec<Grid> = (0..saved.grids.len())
            .map(|g| Grid::from(grids.get(g).grid()))
            .collect();
        let target = |g: usize, w: usize| {
            sizes[g].cell_from(
                w,
                saved.was(g).map(|[rows, columns]| Grid::new(rows, columns)),
            )
        };
        for (g, grid) in saved.grids.iter().enumerate() {
            let home = grid
                .display
                .clone()
                .filter(|d| !d.is_empty())
                .or_else(|| grid.display.as_ref().and(main.clone()));
            if let Some(home) = home {
                grids.send_home(g, home);
            }
        }
        if last {
            for (g, grid) in saved.grids.iter().enumerate() {
                grids.get_mut(g).go_to_cell(target(g, grid.active));
            }
        }
        // The slots first, so the grids whose windows are coming back stay through the settling.
        let mut commands = Vec::new();
        for (g, grid) in saved.grids.iter().enumerate().filter(|_| restore) {
            for (w, ws) in grid.cells.iter().enumerate() {
                for (c, col) in ws.windows.iter().enumerate() {
                    let Some(command) = command_for(&col.app_id) else {
                        continue;
                    };
                    let (active, focused) = (c == ws.active, c == ws.active && w == grid.active);
                    let slot = Slot {
                        grid: g,
                        cell: w,
                        tile: c,
                        at: target(g, w),
                        app_id: col.app_id.clone(),
                        program: program(&command).to_owned(),
                        title: col.title.clone(),
                        active,
                        focused,
                        taken: None,
                    };
                    let started = self.slots.iter().any(|s| s.program == slot.program);
                    self.slots.push(slot);
                    if started {
                        self.later.push((col.app_id.clone(), command));
                    } else {
                        commands.push(command);
                    }
                }
            }
        }
        commands
    }

    /// Preset `preset` into grid `grid`, which shows already: its windows are awaited there as a
    /// session's are, each started by its own command in its own directory, else as
    /// `command_for` knows its app. The commands to run now.
    pub fn start_preset(
        &mut self,
        preset: &Preset,
        grid: usize,
        grids: &impl Grids<W>,
        command_for: impl Fn(&str) -> Option<String>,
    ) -> Vec<String> {
        let (rows, columns) = grids.get(grid).grid();
        let was = Grid::new(preset.size[0], preset.size[1]);
        let same = [rows, columns] == preset.size;
        let mut commands = Vec::new();
        for cell in &preset.cells {
            let at = Grid::new(rows, columns).cell_from(cell.at, Some(was));
            for (c, window) in cell.windows.iter().enumerate() {
                let Some(command) = window
                    .command
                    .clone()
                    .or_else(|| command_for(&window.app_id))
                else {
                    continue;
                };
                let run = in_dir(&command, window.cwd.as_deref());
                let slot = Slot {
                    grid,
                    cell: cell.at,
                    tile: c,
                    at,
                    app_id: window.app_id.clone(),
                    program: program(&command).to_owned(),
                    title: window.title.clone(),
                    active: c == cell.active,
                    focused: false,
                    taken: None,
                };
                let started = self.slots.iter().any(|s| s.program == slot.program);
                self.slots.push(slot);
                if started {
                    self.later.push((window.app_id.clone(), run));
                } else {
                    commands.push(run);
                }
            }
            if let Some(shape) = cell.tiles.clone().filter(|_| same) {
                self.shapes.insert(
                    (grid, cell.at),
                    KeptShape {
                        shape,
                        active: cell.active,
                        windows: cell.windows.len(),
                        own: true,
                    },
                );
            }
        }
        commands
    }

    /// The saved cells' shapes and their own ways of splitting, for the grids as large as when
    /// they were saved; after the grids have gone to their displays.
    pub fn keep_shapes(&mut self, saved: &Saved, grids: &mut impl Grids<W>) {
        let same_grid: Vec<bool> = (0..saved.grids.len())
            .map(|g| {
                saved
                    .was(g)
                    .is_some_and(|[r, c]| (r, c) == grids.get(g).grid())
            })
            .collect();
        for (g, grid) in saved
            .grids
            .iter()
            .enumerate()
            .filter(|(g, _)| same_grid[*g])
        {
            for (at, cell) in grid.cells.iter().enumerate() {
                if cell.mode.is_some() {
                    grids.get_mut(g).set_cell_mode(at, cell.mode);
                }
            }
        }
        self.shapes = saved
            .grids
            .iter()
            .enumerate()
            .flat_map(|(g, grid)| {
                grid.cells
                    .iter()
                    .enumerate()
                    .map(move |(w, ws)| ((g, w), ws))
            })
            .filter_map(|((g, w), ws)| {
                Some((
                    (g, w),
                    KeptShape {
                        shape: ws.tiles.clone().filter(|_| same_grid[g])?,
                        active: ws.active,
                        windows: ws.windows.len(),
                        own: ws.mode.is_some(),
                    },
                ))
            })
            .collect();
    }

    /// Cell `cell` of grid `grid` was split another way by hand: the shape kept for windows
    /// still coming back is its no more, and they come in as new windows do.
    pub fn forget_shape(&mut self, grid: usize, cell: usize) {
        self.shapes.remove(&(grid, cell));
    }

    /// Windows from the last session not back yet.
    pub fn awaiting(&self) -> usize {
        self.slots.iter().filter(|s| s.taken.is_none()).count()
    }

    /// Whether windows are still awaited back in grid `grid`.
    pub fn awaits(&self, grid: usize) -> bool {
        self.slots
            .iter()
            .any(|s| s.grid == grid && s.taken.is_none())
    }

    /// The windows not back by now are not awaited any more.
    pub fn give_up(&mut self) {
        self.slots.clear();
        self.later.clear();
        self.waiting.clear();
        self.until = None;
    }

    /// The program app `app_id` was started with, if one of its windows is awaited.
    fn program_of(&self, app_id: &str) -> Option<String> {
        self.slots
            .iter()
            .find(|s| s.app_id == app_id)
            .map(|s| s.program.clone())
    }

    /// Where in `later` the next start of `program` is that still has a window to bring.
    fn next_of(&self, program: &str) -> Option<usize> {
        self.later.iter().position(|(id, _)| {
            self.slots
                .iter()
                .any(|s| s.taken.is_none() && s.app_id == *id && s.program == program)
        })
    }

    /// One of app `app_id`'s windows came: true if the next awaited window of its program is
    /// to be started a while from now (`next_start`), unless that wait is on already.
    pub fn wait_to_start(&mut self, app_id: &str) -> bool {
        let Some(program) = self.program_of(app_id) else {
            return false;
        };
        if self.waiting.contains(&program) || self.next_of(&program).is_none() {
            return false;
        }
        self.waiting.push(program);
        true
    }

    /// The command to start the next awaited window of app `app_id`'s program, once the wait is
    /// over; none for an app that brought its windows back itself meanwhile (an editor, a
    /// browser): another start would only open an empty window, kept in the next save.
    pub fn next_start(&mut self, app_id: &str) -> Option<String> {
        let program = self.program_of(app_id)?;
        self.waiting.retain(|p| *p != program);
        let i = self.next_of(&program)?;
        Some(self.later.remove(i).1)
    }

    /// A window of app `app_id` at its first commit, before it is first sized: one awaited goes
    /// back to its place in `grids`. Once all are back each grid's focus goes where it was,
    /// unless `stay` (a login starting on the default cell).
    pub fn window_ready(
        &mut self,
        grids: &mut impl Grids<W>,
        window: &W,
        app_id: &str,
        stay: bool,
    ) -> Ready {
        let slots = &mut self.slots;
        let Some(i) = slots
            .iter()
            .position(|s| s.taken.is_none() && s.app_id == app_id)
        else {
            return Ready::None;
        };
        slots[i].taken = Some(window.clone());
        let slot = &slots[i];
        let (grid, saved_at, at) = (slot.grid, slot.cell, slot.at);
        if let Some(g) = grids.grid_of_window(window) {
            grids.get_mut(g).remove_window(window);
        }
        grids.get_mut(grid).place(window, at);
        if let Some(kept) = self.shapes.get(&(grid, saved_at)).cloned() {
            let mut windows = vec![None; kept.windows];
            for s in self
                .slots
                .iter()
                .filter(|s| s.grid == grid && s.cell == saved_at)
            {
                windows[s.tile] = s
                    .taken
                    .clone()
                    .filter(|t| grids.get(grid).windows().any(|w| w == t));
            }
            grids
                .get_mut(grid)
                .restore_cell(at, &kept.shape, &windows, kept.active, kept.own);
        }
        if self.slots.iter().all(|s| s.taken.is_some()) {
            let slots = &self.slots;
            let focus: Vec<(usize, W)> = slots
                .iter()
                .filter(|s| s.active && !s.focused)
                .chain(slots.iter().filter(|s| s.focused))
                .filter_map(|s| Some((s.grid, s.taken.clone()?)))
                .collect();
            let starts: Vec<usize> = (0..grids.len())
                .map(|g| grids.get(g).current_cell())
                .collect();
            for (grid, window) in focus {
                if grids.get(grid).windows().any(|w| *w == window) {
                    grids.get_mut(grid).focus_window(&window);
                }
            }
            if stay {
                for (g, at) in starts.into_iter().enumerate() {
                    grids.get_mut(g).go_to_cell(at);
                }
            }
            // All are back; the slots stay until the wait is over for `retitled`.
            self.later.clear();
            self.waiting.clear();
            self.until = None;
        }
        Ready::Placed(grid)
    }

    /// Window `window` came back, or has its title (`title_of`) now: it trades places with
    /// another window of its app whose saved title is more like its own, if the two fit better
    /// so. Apps that bring back several windows of their own (an editor) give them all one
    /// title at first and their own a moment later, in whatever order they came.
    pub fn retitled(
        &mut self,
        grids: &mut impl Grids<W>,
        window: &W,
        title_of: impl Fn(&W) -> Option<String>,
    ) -> bool {
        let Some(s) = self
            .slots
            .iter()
            .position(|s| s.taken.as_ref() == Some(window))
        else {
            return false;
        };
        let fit = |title: &Option<String>, saved: &Option<String>| {
            title
                .as_deref()
                .zip(saved.as_deref())
                .map_or(0, |(t, v)| likeness(t, v))
        };
        let own = title_of(window);
        let mut best = None;
        let mut most = 0;
        for (t, slot) in self.slots.iter().enumerate() {
            let Some(other) = slot
                .taken
                .as_ref()
                .filter(|_| t != s && slot.app_id == self.slots[s].app_id)
            else {
                continue;
            };
            if grids.grid_of_window(other).is_none() {
                continue;
            }
            let theirs = title_of(other);
            let gain = fit(&own, &slot.title) + fit(&theirs, &self.slots[s].title)
                - fit(&own, &self.slots[s].title)
                - fit(&theirs, &slot.title);
            if gain > most {
                (best, most) = (Some(t), gain);
            }
        }
        let Some(t) = best else { return false };
        let other = self.slots[t].taken.clone().expect("taken");
        match (grids.grid_of_window(window), grids.grid_of_window(&other)) {
            (Some(a), Some(b)) if a == b => {
                grids.get_mut(a).swap_windows(window, &other);
            }
            (Some(a), Some(b)) => {
                grids.get_mut(a).replace_window(window, other.clone());
                grids.get_mut(b).replace_window(&other, window.clone());
            }
            _ => return false,
        }
        self.slots[s].taken = Some(other);
        self.slots[t].taken = Some(window.clone());
        true
    }

    /// The arrangement of `grids` as it would be saved, with the grid each display plugged in
    /// shows (`shown`, by EDID, the main display's first).
    pub fn capture(
        &self,
        grids: &impl Grids<W>,
        app_id: impl Fn(&W) -> Option<String>,
        title: impl Fn(&W) -> Option<String>,
        shown: impl Iterator<Item = (String, usize)>,
    ) -> Saved {
        let mut saved = Saved::default();
        for g in 0..grids.len() {
            let Some(home) = grids.home(g).map(str::to_owned) else {
                saved.grids.push(SavedGrid::default());
                continue;
            };
            let layout = grids.get(g);
            let (rows, columns) = layout.grid();
            let mut grid = SavedGrid {
                active: layout.current_cell(),
                cells: Vec::new(),
                display: Some(home),
                size: Some([rows, columns]),
            };
            for ws in layout.cells() {
                let windows: Vec<SavedWindow> = ws
                    .windows()
                    .iter()
                    .filter_map(|w| {
                        Some(SavedWindow {
                            app_id: app_id(w)?,
                            title: title(w),
                        })
                    })
                    .collect();
                // A shape only fits when every window in it is saved.
                let tiles = ws
                    .tiles()
                    .shape()
                    .filter(|_| windows.len() == ws.windows().len());
                let active = ws.active_tile().min(windows.len().saturating_sub(1));
                grid.cells.push(SavedCell {
                    active,
                    windows,
                    tiles,
                    mode: ws.own_mode(),
                });
            }
            grid.active = grid.active.min(grid.cells.len().saturating_sub(1));
            saved.grids.push(grid);
        }
        while saved.grids.last().is_some_and(|g| g.display.is_none()) {
            saved.grids.pop();
        }
        saved.displays = shown
            .chain(
                grids
                    .all_remembered()
                    .iter()
                    .map(|(edid, grid)| (edid.clone(), *grid)),
            )
            .map(|(edid, grid)| SavedDisplay { edid, grid })
            .collect();
        saved
    }

    /// `saved` is the arrangement now. True if a save is to be written after the delay: it
    /// changed, the last session is not still coming back, and no save is waiting already.
    pub fn changed(&mut self, saved: Saved) -> bool {
        // While the last session is coming back, what is on screen is not yet the arrangement.
        if saved == self.saved || self.until.is_some() {
            return false;
        }
        self.saved = saved;
        if self.save_pending {
            return false;
        }
        self.save_pending = true;
        true
    }

    /// The arrangement as last captured, to be written.
    pub fn saved(&self) -> &Saved {
        &self.saved
    }
}

/// How alike two titles are: the same, or by the parts they share (an editor's "file - folder -
/// app", a browser's "page - app").
fn likeness(a: &str, b: &str) -> i32 {
    if a == b {
        return 100;
    }
    let split = |t: &str| {
        t.replace(" — ", " - ")
            .replace(" – ", " - ")
            .replace(" | ", " - ")
            .split(" - ")
            .map(str::trim)
            .filter(|p| !p.is_empty())
            .map(str::to_owned)
            .collect::<Vec<_>>()
    };
    let theirs = split(b);
    split(a).iter().filter(|p| theirs.contains(p)).count() as i32
}

/// The program `command` runs, without its directory: `/nix/store/…/bin/google-chrome-stable`
/// and `google-chrome-stable --app-id=…` are one.
fn program(command: &str) -> &str {
    let word = command
        .split_whitespace()
        .find(|w| !w.contains('='))
        .unwrap_or(command);
    let word = word.trim_matches(['"', '\'']);
    word.rsplit('/').next().unwrap_or(word)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Nine numbers, each with a layout of one row of three cells and maybe a home.
    struct Numbered(Vec<(Layout<u32>, Option<String>)>);

    impl Default for Numbered {
        fn default() -> Self {
            let row = || {
                let mut layout = Layout::default();
                layout.set_grid(1, 3);
                layout.go_to_cell(0);
                layout
            };
            Self((0..9).map(|_| (row(), None)).collect())
        }
    }

    impl Grids<u32> for Numbered {
        fn len(&self) -> usize {
            self.0.len()
        }
        fn get(&self, grid: usize) -> &Layout<u32> {
            &self.0[grid].0
        }
        fn get_mut(&mut self, grid: usize) -> &mut Layout<u32> {
            &mut self.0[grid].0
        }
        fn home(&self, grid: usize) -> Option<&str> {
            self.0.get(grid)?.1.as_deref()
        }
        fn send_home(&mut self, grid: usize, home: String) {
            self.0[grid].1 = Some(home);
        }
        fn all_remembered(&self) -> &[(String, usize)] {
            &[]
        }
    }

    #[test]
    fn windows_come_back_where_they_were_whatever_order_they_come_in() {
        let mut grids = Numbered::default();
        grids.send_home(0, String::new());
        for window in [1, 2, 3] {
            grids.get_mut(0).place(&window, window as usize - 1);
        }
        let app = |w: &u32| Some(format!("app{w}"));
        let mut session = Session::<u32>::default();
        let saved = session.capture(&grids, app, |_| None, [("M".to_owned(), 0)].into_iter());
        assert!(session.changed(saved.clone()));
        assert!(!session.changed(saved.clone()), "a save is waiting already");
        let saved = Saved::read(&serde_json::to_string(&saved).unwrap()).unwrap();

        let mut again = Numbered::default();
        let mut restore = Session::<u32>::default();
        let commands = restore.start(&saved, &mut again, Some("main".into()), true, true, |id| {
            Some(format!("run-{id}"))
        });
        assert_eq!(commands, ["run-app1", "run-app2", "run-app3"]);
        assert_eq!(again.home(0), Some("main"));
        restore.keep_shapes(&saved, &mut again);
        assert!(restore.awaits(0));
        assert_eq!(
            restore.window_ready(&mut again, &7, "other", false),
            Ready::None
        );
        for window in [13, 11, 12] {
            assert_eq!(
                restore.window_ready(&mut again, &window, &format!("app{}", window - 10), false),
                Ready::Placed(0)
            );
        }
        assert_eq!(restore.awaiting(), 0);
        let order: Vec<u32> = again
            .get(0)
            .cells()
            .iter()
            .flat_map(|w| w.windows().iter().copied())
            .collect();
        assert_eq!(order, [11, 12, 13]);
        assert_eq!(
            restore.window_ready(&mut again, &14, "app3", false),
            Ready::None,
            "all are back"
        );
    }

    #[test]
    fn a_cells_own_way_of_splitting_comes_back_with_its_main_tile() {
        let mut grids = Numbered::default();
        grids.send_home(0, String::new());
        for window in [1, 2, 3] {
            grids.get_mut(0).place(&window, 0);
        }
        grids.get_mut(0).cycle_tile_mode();
        grids
            .get_mut(0)
            .set_cell_mode(2, Some(crate::TileMode::Main));
        let app = |w: &u32| Some(format!("app{w}"));
        let session = Session::<u32>::default();
        let saved = session.capture(&grids, app, |_| None, [("M".to_owned(), 0)].into_iter());
        let saved = Saved::read(&serde_json::to_string(&saved).unwrap()).unwrap();

        let mut again = Numbered::default();
        let mut restore = Session::<u32>::default();
        restore.start(&saved, &mut again, Some("main".into()), true, true, |id| {
            Some(format!("run-{id}"))
        });
        restore.keep_shapes(&saved, &mut again);
        let modes = |grids: &Numbered| -> Vec<Option<crate::TileMode>> {
            grids.get(0).cells().iter().map(|c| c.own_mode()).collect()
        };
        assert_eq!(
            modes(&again),
            [
                Some(crate::TileMode::Main),
                None,
                Some(crate::TileMode::Main)
            ],
            "an empty cell's too"
        );
        for window in [12, 13, 11] {
            restore.window_ready(&mut again, &window, &format!("app{}", window - 10), false);
        }
        assert_eq!(
            again.get(0).cells()[0].windows(),
            [13, 11, 12],
            "the main tile first, as it was saved"
        );
        again.get(0).check().unwrap();
    }

    #[test]
    fn a_cell_split_another_way_while_its_windows_come_back_keeps_that_way() {
        let mut grids = Numbered::default();
        grids.send_home(0, String::new());
        for window in [1, 2, 3] {
            grids.get_mut(0).place(&window, 0);
        }
        grids.get_mut(0).cycle_tile_mode();
        let app = |w: &u32| Some(format!("app{w}"));
        let session = Session::<u32>::default();
        let saved = session.capture(&grids, app, |_| None, [("M".to_owned(), 0)].into_iter());

        let mut again = Numbered::default();
        let mut restore = Session::<u32>::default();
        restore.start(&saved, &mut again, Some("main".into()), true, true, |id| {
            Some(format!("run-{id}"))
        });
        restore.keep_shapes(&saved, &mut again);
        restore.window_ready(&mut again, &13, "app3", false);
        assert_eq!(
            again.get(0).cells()[0].own_mode(),
            Some(crate::TileMode::Main)
        );

        again.get_mut(0).cycle_tile_mode();
        restore.forget_shape(0, 0);
        for window in [11, 12] {
            restore.window_ready(&mut again, &window, &format!("app{}", window - 10), false);
        }
        assert_eq!(
            again.get(0).cells()[0].mode(),
            crate::TileMode::Bsp,
            "the saved shape does not bring the old way back"
        );
        assert_eq!(again.get(0).cells()[0].windows(), [13, 11, 12]);
        again.get(0).check().unwrap();
    }

    #[test]
    fn an_app_with_two_windows_is_started_again_once_its_first_came() {
        let mut grids = Numbered::default();
        grids.send_home(0, String::new());
        for window in [1, 2, 3] {
            grids.get_mut(0).place(&window, window as usize - 1);
        }
        let app = |w: &u32| {
            Some(if *w == 3 {
                "other".to_owned()
            } else {
                "browser".to_owned()
            })
        };
        let saved = Session::<u32>::default().capture(
            &grids,
            app,
            |_| None,
            [("M".to_owned(), 0)].into_iter(),
        );
        let mut again = Numbered::default();
        let mut restore = Session::<u32>::default();
        let commands = restore.start(&saved, &mut again, Some("main".into()), true, true, |id| {
            Some(format!("run-{id}"))
        });
        assert_eq!(
            commands,
            ["run-browser", "run-other"],
            "one start each at first"
        );
        assert!(!restore.wait_to_start("other"));
        assert!(restore.wait_to_start("browser"));
        assert!(!restore.wait_to_start("browser"), "one wait at a time");
        restore.window_ready(&mut again, &11, "browser", false);
        assert_eq!(
            restore.next_start("browser").as_deref(),
            Some("run-browser"),
            "the second once the first came"
        );
        assert!(!restore.wait_to_start("browser"), "nothing more to start");
        assert_eq!(restore.next_start("browser"), None);
    }

    #[test]
    fn an_app_that_brings_its_windows_back_itself_is_not_started_again() {
        let mut grids = Numbered::default();
        grids.send_home(0, String::new());
        for window in [1, 2, 3] {
            grids.get_mut(0).place(&window, window as usize - 1);
        }
        let saved = Session::<u32>::default().capture(
            &grids,
            |_| Some("code".to_owned()),
            |_| None,
            [("M".to_owned(), 0)].into_iter(),
        );
        let mut again = Numbered::default();
        let mut restore = Session::<u32>::default();
        assert_eq!(
            restore.start(&saved, &mut again, Some("main".into()), true, true, |id| {
                Some(format!("run-{id}"))
            }),
            ["run-code"]
        );
        assert!(restore.wait_to_start("code"));
        restore.window_ready(&mut again, &11, "code", false);
        assert!(!restore.wait_to_start("code"));
        restore.window_ready(&mut again, &12, "code", false);
        assert_eq!(
            restore.next_start("code").as_deref(),
            Some("run-code"),
            "one window is still awaited"
        );
        assert!(restore.wait_to_start("code"));
        restore.window_ready(&mut again, &13, "code", false);
        assert_eq!(
            restore.next_start("code"),
            None,
            "all came back while it waited"
        );
    }

    #[test]
    fn an_editors_windows_go_back_to_their_folders_once_they_have_their_titles() {
        let mut grids = Numbered::default();
        grids.send_home(0, String::new());
        for window in [1, 2, 3] {
            grids.get_mut(0).place(&window, window as usize - 1);
        }
        let folders = [
            "main.rs - subline - Code",
            "flake.nix - nixos-config - Code",
            "service.ts - evcp - Code",
        ];
        let saved = Session::<u32>::default().capture(
            &grids,
            |_| Some("code".to_owned()),
            |w| Some(folders[*w as usize - 1].to_owned()),
            [("M".to_owned(), 0)].into_iter(),
        );
        let saved = Saved::read(&serde_json::to_string(&saved).unwrap()).unwrap();
        let mut again = Numbered::default();
        let mut restore = Session::<u32>::default();
        restore.start(&saved, &mut again, Some("main".into()), true, true, |id| {
            Some(format!("run-{id}"))
        });
        let mut titles: std::collections::HashMap<u32, String> = [11, 12, 13]
            .into_iter()
            .map(|w| (w, "Code".to_owned()))
            .collect();
        for window in [11, 12, 13] {
            restore.window_ready(&mut again, &window, "code", false);
            assert!(
                !restore.retitled(&mut again, &window, |w| titles.get(w).cloned()),
                "one title for all tells none apart"
            );
        }
        let order = |g: &Numbered| {
            g.get(0)
                .cells()
                .iter()
                .flat_map(|w| w.windows().iter().copied())
                .collect::<Vec<u32>>()
        };
        assert_eq!(order(&again), [11, 12, 13]);
        // Each its own a moment later: 11 is evcp's, 12 subline's, 13 nixos-config's.
        for (window, title) in [
            (11, "Welcome - evcp - Code"),
            (12, "lib.rs - subline - Code"),
            (13, "flake.nix - nixos-config - Code"),
        ] {
            titles.insert(window, title.to_owned());
            restore.retitled(&mut again, &window, |w| titles.get(w).cloned());
        }
        assert_eq!(order(&again), [12, 13, 11]);
        restore.give_up();
        titles.insert(12, "x - evcp - Code".to_owned());
        assert!(
            !restore.retitled(&mut again, &12, |w| titles.get(w).cloned()),
            "not once the wait is over"
        );
    }

    #[test]
    fn web_apps_wait_for_the_browser_they_are_started_with() {
        let mut grids = Numbered::default();
        grids.send_home(0, String::new());
        let apps = [
            "google-chrome",
            "chrome-teams-Profile_1",
            "code",
            "chrome-mail-Profile_1",
        ];
        for window in 1..=4 {
            grids.get_mut(0).place(&window, window as usize - 1);
        }
        let saved = Session::<u32>::default().capture(
            &grids,
            |w| Some(apps[*w as usize - 1].to_owned()),
            |_| None,
            [("M".to_owned(), 0)].into_iter(),
        );
        let command = |id: &str| {
            Some(match id {
                "google-chrome" => "/nix/store/x-chrome/bin/google-chrome-stable".to_owned(),
                "code" => "code".to_owned(),
                app => {
                    format!("google-chrome-stable \"--profile-directory=Profile 1\" --app-id={app}")
                }
            })
        };
        let mut again = Numbered::default();
        let mut restore = Session::<u32>::default();
        let commands = restore.start(&saved, &mut again, Some("main".into()), true, true, command);
        assert_eq!(
            commands,
            ["/nix/store/x-chrome/bin/google-chrome-stable", "code"],
            "one start of the browser at first"
        );
        assert!(!restore.wait_to_start("code"));
        assert!(restore.wait_to_start("google-chrome"));
        assert!(
            !restore.wait_to_start("chrome-teams-Profile_1"),
            "one wait for the program at a time"
        );
        restore.window_ready(&mut again, &11, "google-chrome", false);
        assert_eq!(
            restore.next_start("google-chrome").as_deref(),
            command("chrome-teams-Profile_1").as_deref()
        );
        restore.window_ready(&mut again, &12, "chrome-mail-Profile_1", false);
        assert!(
            !restore.wait_to_start("chrome-mail-Profile_1"),
            "the browser brought the other back itself"
        );
        restore.window_ready(&mut again, &13, "chrome-teams-Profile_1", false);
        assert_eq!(restore.next_start("chrome-teams-Profile_1"), None);
    }

    #[test]
    fn a_commands_program_is_its_first_word_without_its_directory() {
        assert_eq!(
            program("/nix/store/x/bin/google-chrome-stable"),
            "google-chrome-stable"
        );
        assert_eq!(
            program("google-chrome-stable \"--profile-directory=Profile 1\" --app-id=a"),
            "google-chrome-stable"
        );
        assert_eq!(program("env GDK_BACKEND=x11 'my app' --x"), "env");
        assert_eq!(program("FOO=1 code"), "code");
    }

    #[test]
    fn the_saved_form_reads_back() {
        let saved = Saved {
            grids: vec![SavedGrid {
                active: 0,
                cells: vec![SavedCell {
                    active: 0,
                    windows: vec![SavedWindow {
                        app_id: "org.gnome.Console".into(),
                        title: None,
                    }],
                    tiles: None,
                    mode: None,
                }],
                display: Some("Dell|U2720Q|123".into()),
                size: Some([3, 3]),
            }],
            displays: vec![SavedDisplay {
                edid: "Dell|U2720Q|123".into(),
                grid: 1,
            }],
            ..Saved::default()
        };
        let text = serde_json::to_string(&saved).unwrap();
        assert_eq!(Saved::read(&text).unwrap(), saved);
    }
}
