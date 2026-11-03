//! The layouts' saved form: every grid's arrangement as saved, read back from older forms, and
//! the rules that put the windows coming back where they were. Each app also reopens at the
//! width it was last given. A grid's cells are saved row by row with the shape of their tiles,
//! and the display it belongs to by EDID; which grid each display showed is saved too. The
//! platform reads and writes the file, starts the apps and keeps the timers.

use std::{
    collections::HashMap,
    time::{Duration, Instant},
};

use serde::{Deserialize, Serialize};
use subline_grid::Grid;

use crate::{ColumnWidth, Layout, Mode, bsp::Shape};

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
    /// The first grid as files before there were several saved it.
    #[serde(default, skip_serializing)]
    active: usize,
    #[serde(default, skip_serializing)]
    workspaces: Vec<SavedWorkspace>,
    #[serde(default)]
    pub grids: Vec<SavedGrid>,
    pub widths: HashMap<String, ColumnWidth>,
    /// Rows and columns, when saved from a grid.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub grid: Option<[usize; 2]>,
    /// The grid each display showed, by EDID; the main display's first.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub displays: Vec<SavedDisplay>,
}

impl Saved {
    pub fn read(text: &str) -> Option<Self> {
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

    /// Grid `g`'s rows and columns when it was saved, if it was a grid.
    fn was(&self, g: usize) -> Option<[usize; 2]> {
        self.grids.get(g).and_then(|grid| grid.size).or(self.grid)
    }
}

#[derive(Debug, Default, Clone, PartialEq, Serialize, Deserialize)]
pub struct SavedGrid {
    pub active: usize,
    pub workspaces: Vec<SavedWorkspace>,
    /// The EDID of the display it belongs to, empty for the main display; none for a number no
    /// grid had.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub display: Option<String>,
    /// Its rows and columns, when saved from a grid; else the file's `grid`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub size: Option<[usize; 2]>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SavedDisplay {
    pub edid: String,
    pub grid: usize,
}

#[derive(Debug, Default, Clone, PartialEq, Serialize, Deserialize)]
pub struct SavedWorkspace {
    pub active: usize,
    pub columns: Vec<SavedColumn>,
    /// A grid cell's tiles, the columns being its windows in order.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tiles: Option<Shape>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SavedColumn {
    pub app_id: String,
    pub width: ColumnWidth,
    /// Its title then, which tells apart the windows of one app.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
}

/// `grid`, `workspace` and `column` are where it was saved; `at` the workspace it goes to, which
/// in fixed mode is the saved one or, past the last, the last, and in grid mode the saved cell
/// or the nearest one there is.
#[derive(Debug)]
struct Slot<W> {
    grid: usize,
    workspace: usize,
    column: usize,
    at: usize,
    app_id: String,
    /// What its command runs (`program`).
    program: String,
    width: ColumnWidth,
    title: Option<String>,
    active: bool,
    focused: bool,
    taken: Option<W>,
}

#[derive(Debug)]
pub struct Session<W> {
    /// Saving and restoring at all: the device session does, tests and nested runs do not.
    pub enabled: bool,
    /// The session is on its way out (a reboot, a power off): the apps closing would only
    /// empty the arrangement, so nothing more is saved.
    pub ending: bool,
    saved: Saved,
    pub save_pending: bool,
    slots: Vec<Slot<W>>,
    /// Until when windows from the last session are awaited.
    pub until: Option<Instant>,
    /// Each saved grid cell's shape, its focused tile and its number of windows, by grid and
    /// cell, when the grid is as it was saved.
    shapes: HashMap<(usize, usize), (Shape, usize, usize)>,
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
        Self { enabled: false, ending: false, saved: Saved::default(), save_pending: false, slots: Vec::new(), until: None, shapes: HashMap::new(), later: Vec::new(), waiting: Vec::new() }
    }
}

/// What became of a window at its first commit.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Ready {
    /// It was awaited and went back into grid `0`.
    Placed(usize),
    /// Its app was last given this width.
    Width(ColumnWidth),
    None,
}

impl<W: PartialEq + Clone> Session<W> {
    /// Grids go back to the displays they belong to, each to the workspace it was on if the
    /// login starts where the last session was (`last`) and workspaces are `kept`; with
    /// `restore`, every saved window is awaited back. `main` is the main display's EDID. The
    /// commands that start the apps, for those `command_for` knows; `grids` has as many numbers
    /// as `saved` already.
    pub fn start(&mut self, saved: &Saved, grids: &mut impl Grids<W>, main: Option<String>, last: bool, kept: bool, restore: bool, command_for: impl Fn(&str) -> Option<String>) -> Vec<String> {
        self.enabled = true;
        self.saved.widths = saved.widths.clone();
        let modes: Vec<Mode> = (0..saved.grids.len()).map(|g| grids.get(g).mode()).collect();
        let target = |g: usize, w: usize| match modes[g] {
            Mode::Grid { rows, columns } => Grid::new(rows, columns).cell_from(w, saved.was(g).map(|[rows, columns]| Grid::new(rows, columns))),
            Mode::Fixed(count) => w.min(count - 1),
            Mode::Dynamic => w,
        };
        for (g, grid) in saved.grids.iter().enumerate() {
            let home = grid.display.clone().filter(|d| !d.is_empty()).or_else(|| grid.display.as_ref().and(main.clone()));
            if let Some(home) = home {
                grids.send_home(g, home);
            }
        }
        if kept && last {
            for (g, grid) in saved.grids.iter().enumerate() {
                grids.get_mut(g).focus_workspace_at(target(g, grid.active));
            }
        }
        // The slots first, so the grids whose windows are coming back stay through the settling.
        let mut commands = Vec::new();
        for (g, grid) in saved.grids.iter().enumerate().filter(|_| restore) {
            for (w, ws) in grid.workspaces.iter().enumerate() {
                for (c, col) in ws.columns.iter().enumerate() {
                    let Some(command) = command_for(&col.app_id) else { continue };
                    let (active, focused) = (c == ws.active, c == ws.active && w == grid.active);
                    let slot = Slot { grid: g, workspace: w, column: c, at: target(g, w), app_id: col.app_id.clone(), program: program(&command).to_owned(), width: col.width, title: col.title.clone(), active, focused, taken: None };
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

    /// The saved cells' shapes, for the grids as large as when they were saved; after the
    /// grids have gone to their displays.
    pub fn keep_shapes(&mut self, saved: &Saved, grids: &impl Grids<W>) {
        let same_grid: Vec<bool> = (0..saved.grids.len()).map(|g| saved.was(g).is_some() && saved.was(g) == grids.get(g).grid().map(|(r, c)| [r, c])).collect();
        self.shapes = saved
            .grids
            .iter()
            .enumerate()
            .flat_map(|(g, grid)| grid.workspaces.iter().enumerate().map(move |(w, ws)| ((g, w), ws)))
            .filter_map(|((g, w), ws)| Some(((g, w), (ws.tiles.clone().filter(|_| same_grid[g])?, ws.active, ws.columns.len()))))
            .collect();
    }

    /// Windows from the last session not back yet.
    pub fn awaiting(&self) -> usize {
        self.slots.iter().filter(|s| s.taken.is_none()).count()
    }

    /// Whether windows are still awaited back in grid `grid`.
    pub fn awaits(&self, grid: usize) -> bool {
        self.slots.iter().any(|s| s.grid == grid && s.taken.is_none())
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
        self.slots.iter().find(|s| s.app_id == app_id).map(|s| s.program.clone())
    }

    /// Where in `later` the next start of `program` is that still has a window to bring.
    fn next_of(&self, program: &str) -> Option<usize> {
        self.later.iter().position(|(id, _)| self.slots.iter().any(|s| s.taken.is_none() && s.app_id == *id && s.program == program))
    }

    /// One of app `app_id`'s windows came: true if the next awaited window of its program is
    /// to be started a while from now (`next_start`), unless that wait is on already.
    pub fn wait_to_start(&mut self, app_id: &str) -> bool {
        let Some(program) = self.program_of(app_id) else { return false };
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
    /// unless `stay` (a fixed login starting on the default workspace).
    pub fn window_ready(&mut self, grids: &mut impl Grids<W>, window: &W, app_id: &str, kept: bool, stay: bool) -> Ready {
        let slots = &mut self.slots;
        let Some(i) = slots.iter().position(|s| s.taken.is_none() && s.app_id == app_id) else {
            return self.saved.widths.get(app_id).map_or(Ready::None, |&width| Ready::Width(width));
        };
        slots[i].taken = Some(window.clone());
        let slot = &slots[i];
        let grid = slot.grid;
        // Workspaces and columns come back in order among those already back in the grid,
        // whatever order the windows arrive in.
        let mut back: Vec<usize> = slots.iter().filter(|s| s.grid == grid && s.taken.is_some() && s.workspace < slot.workspace).map(|s| s.workspace).collect();
        back.sort_unstable();
        back.dedup();
        let before = |s: &Slot<W>| (s.workspace, s.column) < (slot.workspace, slot.column);
        let column = slots.iter().filter(|s| s.grid == grid && s.taken.is_some() && s.at == slot.at && before(s)).count();
        let new = !slots.iter().any(|s| s.grid == grid && s.taken.as_ref().is_some_and(|t| t != window) && s.workspace == slot.workspace);
        let (width, saved_at, at) = (slot.width, slot.workspace, slot.at);
        if let Some(g) = grids.grid_of_window(window) {
            grids.get_mut(g).remove_window(window);
        }
        let workspace = if kept { at } else { back.len() };
        grids.get_mut(grid).place(window, workspace, column, width, new);
        if let Some((shape, active, count)) = self.shapes.get(&(grid, saved_at)).cloned() {
            let mut windows = vec![None; count];
            for s in self.slots.iter().filter(|s| s.grid == grid && s.workspace == saved_at) {
                windows[s.column] = s.taken.clone().filter(|t| grids.get(grid).windows().any(|w| w == t));
            }
            grids.get_mut(grid).restore_cell(at, &shape, &windows, active);
        }
        if self.slots.iter().all(|s| s.taken.is_some()) {
            let slots = &self.slots;
            let focus: Vec<(usize, W)> = slots.iter().filter(|s| s.active && !s.focused).chain(slots.iter().filter(|s| s.focused)).filter_map(|s| Some((s.grid, s.taken.clone()?))).collect();
            let starts: Vec<usize> = (0..grids.len()).map(|g| grids.get(g).active_workspace()).collect();
            for (grid, window) in focus {
                if grids.get(grid).windows().any(|w| *w == window) {
                    grids.get_mut(grid).focus_window(&window);
                }
            }
            if stay {
                for (g, at) in starts.into_iter().enumerate() {
                    grids.get_mut(g).focus_workspace_at(at);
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
    pub fn retitled(&mut self, grids: &mut impl Grids<W>, window: &W, title_of: impl Fn(&W) -> Option<String>) -> bool {
        let Some(s) = self.slots.iter().position(|s| s.taken.as_ref() == Some(window)) else { return false };
        let fit = |title: &Option<String>, saved: &Option<String>| title.as_deref().zip(saved.as_deref()).map_or(0, |(t, v)| likeness(t, v));
        let own = title_of(window);
        let mut best = None;
        let mut most = 0;
        for (t, slot) in self.slots.iter().enumerate() {
            let Some(other) = slot.taken.as_ref().filter(|_| t != s && slot.app_id == self.slots[s].app_id) else { continue };
            if grids.grid_of_window(other).is_none() {
                continue;
            }
            let theirs = title_of(other);
            let gain = fit(&own, &slot.title) + fit(&theirs, &self.slots[s].title) - fit(&own, &self.slots[s].title) - fit(&theirs, &slot.title);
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
    /// shows (`shown`, by EDID, the main display's first). Workspaces are `kept` in fixed and
    /// grid modes; `size` is the rows and columns of the grid at hand.
    pub fn capture(&self, grids: &impl Grids<W>, app_id: impl Fn(&W) -> Option<String>, title: impl Fn(&W) -> Option<String>, kept: bool, size: Option<[usize; 2]>, shown: impl Iterator<Item = (String, usize)>) -> Saved {
        let mut saved = Saved { grid: size, widths: self.saved.widths.clone(), ..Saved::default() };
        for g in 0..grids.len() {
            let Some(home) = grids.home(g).map(str::to_owned) else {
                saved.grids.push(SavedGrid::default());
                continue;
            };
            let layout = grids.get(g);
            let size = layout.grid().map(|(rows, columns)| [rows, columns]);
            let mut grid = SavedGrid { active: layout.active_workspace(), workspaces: Vec::new(), display: Some(home), size };
            for ws in layout.workspaces() {
                let columns: Vec<SavedColumn> = ws
                    .columns()
                    .iter()
                    .filter_map(|c| {
                        let app_id = app_id(&c.window)?;
                        saved.widths.insert(app_id.clone(), c.width);
                        Some(SavedColumn { app_id, width: c.width, title: title(&c.window) })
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
        saved.displays = shown.chain(grids.all_remembered().iter().map(|(edid, grid)| (edid.clone(), *grid))).map(|(edid, grid)| SavedDisplay { edid, grid }).collect();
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
    let split = |t: &str| t.replace(" — ", " - ").replace(" – ", " - ").replace(" | ", " - ").split(" - ").map(str::trim).filter(|p| !p.is_empty()).map(str::to_owned).collect::<Vec<_>>();
    let theirs = split(b);
    split(a).iter().filter(|p| theirs.contains(p)).count() as i32
}

/// The program `command` runs, without its directory: `/nix/store/…/bin/google-chrome-stable`
/// and `google-chrome-stable --app-id=…` are one.
fn program(command: &str) -> &str {
    let word = command.split_whitespace().find(|w| !w.contains('=')).unwrap_or(command);
    let word = word.trim_matches(['"', '\'']);
    word.rsplit('/').next().unwrap_or(word)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Nine numbers, each with a layout and maybe a home.
    struct Numbered(Vec<(Layout<u32>, Option<String>)>);

    impl Default for Numbered {
        fn default() -> Self {
            Self((0..9).map(|_| (Layout::default(), None)).collect())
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
        for (window, width) in [(1, ColumnWidth::Third), (2, ColumnWidth::Half), (3, ColumnWidth::Full)] {
            grids.get_mut(0).place(&window, window as usize - 1, 0, width, true);
        }
        let app = |w: &u32| Some(format!("app{w}"));
        let mut session = Session::<u32>::default();
        let saved = session.capture(&grids, app, |_| None, false, None, [("M".to_owned(), 0)].into_iter());
        assert!(session.changed(saved.clone()));
        assert!(!session.changed(saved.clone()), "a save is waiting already");
        let saved = Saved::read(&serde_json::to_string(&saved).unwrap()).unwrap();

        let mut again = Numbered::default();
        let mut restore = Session::<u32>::default();
        let commands = restore.start(&saved, &mut again, Some("main".into()), true, false, true, |id| Some(format!("run-{id}")));
        assert_eq!(commands, ["run-app1", "run-app2", "run-app3"]);
        assert_eq!(again.home(0), Some("main"));
        restore.keep_shapes(&saved, &again);
        assert!(restore.awaits(0));
        assert_eq!(restore.window_ready(&mut again, &7, "other", false, false), Ready::None);
        for window in [13, 11, 12] {
            assert_eq!(restore.window_ready(&mut again, &window, &format!("app{}", window - 10), false, false), Ready::Placed(0));
        }
        assert_eq!(restore.awaiting(), 0);
        let order: Vec<u32> = again.get(0).workspaces().iter().flat_map(|w| w.columns().iter().map(|c| c.window)).collect();
        assert_eq!(order, [11, 12, 13]);
        assert_eq!(restore.window_ready(&mut again, &14, "app3", false, false), Ready::Width(ColumnWidth::Full));
    }

    #[test]
    fn an_app_with_two_windows_is_started_again_once_its_first_came() {
        let mut grids = Numbered::default();
        grids.send_home(0, String::new());
        for window in [1, 2, 3] {
            grids.get_mut(0).place(&window, window as usize - 1, 0, ColumnWidth::Half, true);
        }
        let app = |w: &u32| Some(if *w == 3 { "other".to_owned() } else { "browser".to_owned() });
        let saved = Session::<u32>::default().capture(&grids, app, |_| None, false, None, [("M".to_owned(), 0)].into_iter());
        let mut again = Numbered::default();
        let mut restore = Session::<u32>::default();
        let commands = restore.start(&saved, &mut again, Some("main".into()), true, false, true, |id| Some(format!("run-{id}")));
        assert_eq!(commands, ["run-browser", "run-other"], "one start each at first");
        assert!(!restore.wait_to_start("other"));
        assert!(restore.wait_to_start("browser"));
        assert!(!restore.wait_to_start("browser"), "one wait at a time");
        restore.window_ready(&mut again, &11, "browser", false, false);
        assert_eq!(restore.next_start("browser").as_deref(), Some("run-browser"), "the second once the first came");
        assert!(!restore.wait_to_start("browser"), "nothing more to start");
        assert_eq!(restore.next_start("browser"), None);
    }

    #[test]
    fn an_app_that_brings_its_windows_back_itself_is_not_started_again() {
        let mut grids = Numbered::default();
        grids.send_home(0, String::new());
        for window in [1, 2, 3] {
            grids.get_mut(0).place(&window, window as usize - 1, 0, ColumnWidth::Half, true);
        }
        let saved = Session::<u32>::default().capture(&grids, |_| Some("code".to_owned()), |_| None, false, None, [("M".to_owned(), 0)].into_iter());
        let mut again = Numbered::default();
        let mut restore = Session::<u32>::default();
        assert_eq!(restore.start(&saved, &mut again, Some("main".into()), true, false, true, |id| Some(format!("run-{id}"))), ["run-code"]);
        assert!(restore.wait_to_start("code"));
        restore.window_ready(&mut again, &11, "code", false, false);
        assert!(!restore.wait_to_start("code"));
        restore.window_ready(&mut again, &12, "code", false, false);
        assert_eq!(restore.next_start("code").as_deref(), Some("run-code"), "one window is still awaited");
        assert!(restore.wait_to_start("code"));
        restore.window_ready(&mut again, &13, "code", false, false);
        assert_eq!(restore.next_start("code"), None, "all came back while it waited");
    }

    #[test]
    fn an_editors_windows_go_back_to_their_folders_once_they_have_their_titles() {
        let mut grids = Numbered::default();
        grids.send_home(0, String::new());
        for window in [1, 2, 3] {
            grids.get_mut(0).place(&window, window as usize - 1, 0, ColumnWidth::Full, true);
        }
        let folders = ["main.rs - subline - Code", "flake.nix - nixos-config - Code", "service.ts - evcp - Code"];
        let saved = Session::<u32>::default().capture(&grids, |_| Some("code".to_owned()), |w| Some(folders[*w as usize - 1].to_owned()), false, None, [("M".to_owned(), 0)].into_iter());
        let saved = Saved::read(&serde_json::to_string(&saved).unwrap()).unwrap();
        let mut again = Numbered::default();
        let mut restore = Session::<u32>::default();
        restore.start(&saved, &mut again, Some("main".into()), true, false, true, |id| Some(format!("run-{id}")));
        let mut titles: std::collections::HashMap<u32, String> = [11, 12, 13].into_iter().map(|w| (w, "Code".to_owned())).collect();
        for window in [11, 12, 13] {
            restore.window_ready(&mut again, &window, "code", false, false);
            assert!(!restore.retitled(&mut again, &window, |w| titles.get(w).cloned()), "one title for all tells none apart");
        }
        let order = |g: &Numbered| g.get(0).workspaces().iter().flat_map(|w| w.columns().iter().map(|c| c.window)).collect::<Vec<u32>>();
        assert_eq!(order(&again), [11, 12, 13]);
        // Each its own a moment later: 11 is evcp's, 12 subline's, 13 nixos-config's.
        for (window, title) in [(11, "Welcome - evcp - Code"), (12, "lib.rs - subline - Code"), (13, "flake.nix - nixos-config - Code")] {
            titles.insert(window, title.to_owned());
            restore.retitled(&mut again, &window, |w| titles.get(w).cloned());
        }
        assert_eq!(order(&again), [12, 13, 11]);
        restore.give_up();
        titles.insert(12, "x - evcp - Code".to_owned());
        assert!(!restore.retitled(&mut again, &12, |w| titles.get(w).cloned()), "not once the wait is over");
    }

    #[test]
    fn web_apps_wait_for_the_browser_they_are_started_with() {
        let mut grids = Numbered::default();
        grids.send_home(0, String::new());
        let apps = ["google-chrome", "chrome-teams-Profile_1", "code", "chrome-mail-Profile_1"];
        for window in 1..=4 {
            grids.get_mut(0).place(&window, window as usize - 1, 0, ColumnWidth::Half, true);
        }
        let saved = Session::<u32>::default().capture(&grids, |w| Some(apps[*w as usize - 1].to_owned()), |_| None, false, None, [("M".to_owned(), 0)].into_iter());
        let command = |id: &str| {
            Some(match id {
                "google-chrome" => "/nix/store/x-chrome/bin/google-chrome-stable".to_owned(),
                "code" => "code".to_owned(),
                app => format!("google-chrome-stable \"--profile-directory=Profile 1\" --app-id={app}"),
            })
        };
        let mut again = Numbered::default();
        let mut restore = Session::<u32>::default();
        let commands = restore.start(&saved, &mut again, Some("main".into()), true, false, true, command);
        assert_eq!(commands, ["/nix/store/x-chrome/bin/google-chrome-stable", "code"], "one start of the browser at first");
        assert!(!restore.wait_to_start("code"));
        assert!(restore.wait_to_start("google-chrome"));
        assert!(!restore.wait_to_start("chrome-teams-Profile_1"), "one wait for the program at a time");
        restore.window_ready(&mut again, &11, "google-chrome", false, false);
        assert_eq!(restore.next_start("google-chrome").as_deref(), command("chrome-teams-Profile_1").as_deref());
        restore.window_ready(&mut again, &12, "chrome-mail-Profile_1", false, false);
        assert!(!restore.wait_to_start("chrome-mail-Profile_1"), "the browser brought the other back itself");
        restore.window_ready(&mut again, &13, "chrome-teams-Profile_1", false, false);
        assert_eq!(restore.next_start("chrome-teams-Profile_1"), None);
    }

    #[test]
    fn a_commands_program_is_its_first_word_without_its_directory() {
        assert_eq!(program("/nix/store/x/bin/google-chrome-stable"), "google-chrome-stable");
        assert_eq!(program("google-chrome-stable \"--profile-directory=Profile 1\" --app-id=a"), "google-chrome-stable");
        assert_eq!(program("env GDK_BACKEND=x11 'my app' --x"), "env");
        assert_eq!(program("FOO=1 code"), "code");
    }

    #[test]
    fn the_saved_form_reads_back() {
        let saved = Saved {
            grids: vec![SavedGrid {
                active: 0,
                workspaces: vec![SavedWorkspace { active: 0, columns: vec![SavedColumn { app_id: "org.gnome.Console".into(), width: ColumnWidth::Third, title: None }], tiles: None }],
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
