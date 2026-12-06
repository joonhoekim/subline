//! The layouts' saved form: every grid's arrangement as saved, and
//! the rules that put the windows coming back where they were. A grid's cells are saved row by
//! row with the shape of their tiles, and the display it belongs to by EDID; which grid each
//! display showed is saved too. The platform reads and writes the file, starts the apps and
//! keeps the timers.

use std::time::{Duration, Instant};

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

/// A window the last session or a preset had, which a tile is kept for until it comes back.
#[derive(Debug, Clone, PartialEq)]
pub struct Awaited {
    pub app_id: String,
    /// Its title then, which tells apart the windows of one app.
    pub title: Option<String>,
    /// What starts it again, in its directory.
    pub command: String,
}

/// A window that came back into its tile, with the title it was saved with: until the wait
/// is over it may still trade places with another of its app's (`retitled`).
#[derive(Debug)]
struct Returned<W> {
    window: W,
    app_id: String,
    title: Option<String>,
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
    /// Until when windows back from the last session or a preset may still trade places by
    /// their titles.
    pub until: Option<Instant>,
    returned: Vec<Returned<W>>,
}

impl<W> Default for Session<W> {
    fn default() -> Self {
        Self {
            enabled: false,
            ending: false,
            saved: Saved::default(),
            save_pending: false,
            until: None,
            returned: Vec::new(),
        }
    }
}

impl<W: PartialEq + Clone> Session<W> {
    /// Grids go back to the displays they belong to, each to the cell it was on if the login
    /// starts where the last session was (`last`). `main` is the main display's EDID; `grids`
    /// has as many numbers as `saved` already.
    pub fn start(
        &mut self,
        saved: &Saved,
        grids: &mut impl Grids<W>,
        main: Option<String>,
        last: bool,
    ) {
        self.enabled = true;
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
                let at = target(grids, g, saved.was(g), grid.active);
                grids.get_mut(g).go_to_cell(at);
            }
        }
    }

    /// `window` came back into the tile kept for a window of `app_id` saved as `title`.
    pub fn came(&mut self, window: W, app_id: String, title: Option<String>) {
        if title.is_some() {
            self.returned.push(Returned {
                window,
                app_id,
                title,
            });
        }
    }

    /// The windows coming back are not awaited any more, nor may trade places.
    pub fn give_up(&mut self) {
        self.returned.clear();
        self.until = None;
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
        let Some(s) = self.returned.iter().position(|r| r.window == *window) else {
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
        for (t, other) in self.returned.iter().enumerate() {
            if t == s || other.app_id != self.returned[s].app_id {
                continue;
            }
            if grids.grid_of_window(&other.window).is_none() {
                continue;
            }
            let theirs = title_of(&other.window);
            let gain = fit(&own, &other.title) + fit(&theirs, &self.returned[s].title)
                - fit(&own, &self.returned[s].title)
                - fit(&theirs, &other.title);
            if gain > most {
                (best, most) = (Some(t), gain);
            }
        }
        let Some(t) = best else { return false };
        let other = self.returned[t].window.clone();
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
        self.returned[s].window = other;
        self.returned[t].window = window.clone();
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
    /// changed and no save is waiting already.
    pub fn changed(&mut self, saved: Saved) -> bool {
        if saved == self.saved {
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
pub fn likeness(a: &str, b: &str) -> i32 {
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

/// The saved cells' own ways of splitting, and with `restore` a tile kept by `keep` for
/// each saved window `command_for` knows how to start, laid out in its cell's saved shape;
/// after `Session::start`. Each grid stays on the cell it is on.
pub fn restore<W: PartialEq + Clone>(
    saved: &Saved,
    grids: &mut impl Grids<W>,
    restore: bool,
    command_for: impl Fn(&str) -> Option<String>,
    mut keep: impl FnMut(Awaited) -> W,
) {
    for (g, grid) in saved.grids.iter().enumerate() {
        let current = grids.get(g).current_cell();
        let same = saved
            .was(g)
            .is_some_and(|[r, c]| (r, c) == grids.get(g).grid());
        for (w, cell) in grid.cells.iter().enumerate() {
            let at = target(grids, g, saved.was(g), w);
            if same && cell.mode.is_some() {
                grids.get_mut(g).set_cell_mode(at, cell.mode);
            }
            if !restore {
                continue;
            }
            let tiles: Vec<Option<W>> = cell
                .windows
                .iter()
                .map(|window| {
                    let command = command_for(&window.app_id)?;
                    Some(keep(Awaited {
                        app_id: window.app_id.clone(),
                        title: window.title.clone(),
                        command,
                    }))
                })
                .collect();
            let shape = cell.tiles.as_ref().filter(|_| same);
            lay(
                grids.get_mut(g),
                at,
                &tiles,
                shape,
                cell.active,
                cell.mode.is_some(),
            );
        }
        grids.get_mut(g).go_to_cell(current);
    }
}

/// Preset `preset` into grid `grid`, which shows already: a tile kept by `keep` for each of
/// its windows, started by its own command in its own directory, else as `command_for`
/// knows its app. The grid stays on the cell it is on.
pub fn spread<W: PartialEq + Clone>(
    preset: &Preset,
    grid: &mut Layout<W>,
    command_for: impl Fn(&str) -> Option<String>,
    mut keep: impl FnMut(Awaited) -> W,
) {
    let (rows, columns) = grid.grid();
    let was = Grid::new(preset.size[0], preset.size[1]);
    let same = [rows, columns] == preset.size;
    let current = grid.current_cell();
    for cell in &preset.cells {
        let at = Grid::new(rows, columns).cell_from(cell.at, Some(was));
        let tiles: Vec<Option<W>> = cell
            .windows
            .iter()
            .map(|window| {
                let command = window
                    .command
                    .clone()
                    .or_else(|| command_for(&window.app_id))?;
                Some(keep(Awaited {
                    app_id: window.app_id.clone(),
                    title: window.title.clone(),
                    command: in_dir(&command, window.cwd.as_deref()),
                }))
            })
            .collect();
        let shape = cell.tiles.as_ref().filter(|_| same);
        lay(grid, at, &tiles, shape, cell.active, true);
    }
    grid.go_to_cell(current);
}

/// Cell `w` of a grid saved at size `was`, in grid `g` as it is now: the same, or the nearest.
fn target<W: PartialEq + Clone>(
    grids: &impl Grids<W>,
    g: usize,
    was: Option<[usize; 2]>,
    w: usize,
) -> usize {
    Grid::from(grids.get(g).grid())
        .cell_from(w, was.map(|[rows, columns]| Grid::new(rows, columns)))
}

/// `tiles` (those kept; none for a window that cannot be started) into cell `at`: in `shape`
/// with the `active`-th focused, else each as a new window is.
fn lay<W: PartialEq + Clone>(
    grid: &mut Layout<W>,
    at: usize,
    tiles: &[Option<W>],
    shape: Option<&TileShape>,
    active: usize,
    own: bool,
) {
    for tile in tiles.iter().flatten() {
        grid.place(tile, at);
    }
    if let Some(shape) = shape.filter(|_| tiles.iter().any(Option::is_some)) {
        grid.restore_cell(at, shape, tiles, active, own);
    }
}

/// Which of `commands` start at once: the first of each program. A program's later windows (a
/// browser's, and its web apps' under other app IDs) are started a while after one has come:
/// two starts at once race for one profile, and the loser shows an error or keeps a second
/// browser on it.
pub fn first_starts(commands: &[impl AsRef<str>]) -> Vec<bool> {
    commands
        .iter()
        .enumerate()
        .map(|(i, c)| {
            let p = program(c.as_ref());
            !commands[..i].iter().any(|o| program(o.as_ref()) == p)
        })
        .collect()
}

/// The program `command` runs, without its directory: `/nix/store/…/bin/google-chrome-stable`
/// and `google-chrome-stable --app-id=…` are one.
pub fn program(command: &str) -> &str {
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

    /// `saved` restored into fresh grids, each kept tile numbered from 100 in the order kept:
    /// the grids and what each kept tile awaits.
    fn restored(saved: &Saved, session: &mut Session<u32>) -> (Numbered, Vec<Awaited>) {
        let mut again = Numbered::default();
        session.start(saved, &mut again, Some("main".into()), true);
        let mut kept = Vec::new();
        restore(
            saved,
            &mut again,
            true,
            |id| Some(format!("run-{id}")),
            |awaited| {
                kept.push(awaited);
                99 + kept.len() as u32
            },
        );
        (again, kept)
    }

    fn order(grids: &Numbered) -> Vec<u32> {
        grids
            .get(0)
            .cells()
            .iter()
            .flat_map(|w| w.windows().iter().copied())
            .collect()
    }

    #[test]
    fn a_tile_is_kept_at_once_where_each_window_was() {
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

        let (again, kept) = restored(&saved, &mut Session::default());
        assert_eq!(again.home(0), Some("main"));
        let commands: Vec<&str> = kept.iter().map(|a| a.command.as_str()).collect();
        assert_eq!(commands, ["run-app1", "run-app2", "run-app3"]);
        let cells: Vec<Vec<u32>> = again
            .get(0)
            .cells()
            .iter()
            .map(|c| c.windows().to_vec())
            .collect();
        assert_eq!(cells, [[100], [101], [102]], "each in its own cell");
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

        let (again, kept) = restored(&saved, &mut Session::default());
        let modes: Vec<Option<crate::TileMode>> =
            again.get(0).cells().iter().map(|c| c.own_mode()).collect();
        assert_eq!(
            modes,
            [
                Some(crate::TileMode::Main),
                None,
                Some(crate::TileMode::Main)
            ],
            "an empty cell's too"
        );
        let apps: Vec<&str> = kept.iter().map(|a| a.app_id.as_str()).collect();
        assert_eq!(apps, ["app3", "app1", "app2"], "the main tile first");
        assert_eq!(again.get(0).cells()[0].windows(), [100, 101, 102]);
        again.get(0).check().unwrap();
    }

    #[test]
    fn one_start_of_a_program_at_first() {
        let commands = [
            "/nix/store/x-chrome/bin/google-chrome-stable",
            "google-chrome-stable \"--profile-directory=Profile 1\" --app-id=teams",
            "code",
            "google-chrome-stable \"--profile-directory=Profile 1\" --app-id=mail",
        ];
        assert_eq!(first_starts(&commands), [true, false, true, false]);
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
        let mut restore = Session::<u32>::default();
        let (mut again, kept) = restored(&saved, &mut restore);
        let mut titles: std::collections::HashMap<u32, String> = [11, 12, 13]
            .into_iter()
            .map(|w| (w, "Code".to_owned()))
            .collect();
        // The editor's windows come in whatever order, into the tiles kept for the app.
        for (window, tile) in [11, 12, 13].into_iter().zip(100..) {
            again.get_mut(0).replace_window(&tile, window);
            restore.came(
                window,
                "code".into(),
                kept[tile as usize - 100].title.clone(),
            );
            assert!(
                !restore.retitled(&mut again, &window, |w| titles.get(w).cloned()),
                "one title for all tells none apart"
            );
        }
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
