//! The session's saved form: every grid's arrangement document, the display each grid belongs
//! to, which grid each display showed, and the drawers' windows; and the rules that bring the
//! windows back (`reopened`, `retitled`, one start of a program at a time). The platform reads
//! and writes the file, lays the document out, starts the apps and keeps the timers.

use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};

use crate::{
    Layout,
    arrangement::{ArrangedWindow, Arrangement, describe},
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

/// Windows awaited back (the last session's, a preset's, an arrangement's) are given up on
/// after this, and may trade places by their titles until then.
pub const RESTORE_WAIT: Duration = Duration::from_secs(30);
pub const SAVE_DELAY: Duration = Duration::from_secs(1);

#[derive(Debug, Default, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Saved {
    /// Every grid, each window by its app and title.
    #[serde(default)]
    pub arrangement: Arrangement,
    /// The display each grid belongs to.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub homes: Vec<SavedHome>,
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
#[serde(deny_unknown_fields)]
pub struct SavedDrawer {
    /// Whose it is: `zone:<edge zone>`, `bound:<binding>`, or nothing for one filled on the spot.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub whose: String,
    pub app_id: String,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub maximized: bool,
}

/// Grid `grid` (from 1) belongs to the display `display`, by EDID; empty for the main display.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SavedHome {
    pub grid: usize,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub display: String,
}

/// Display `edid` showed grid `grid` (from 1).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SavedDisplay {
    pub edid: String,
    pub grid: usize,
}

impl Saved {
    pub fn read(text: &str) -> Option<Self> {
        serde_json::from_str(text).ok()
    }

    /// How many grid numbers it names, the highest.
    pub fn numbers(&self) -> usize {
        self.arrangement
            .grids
            .iter()
            .map(|g| g.number)
            .chain(self.homes.iter().map(|h| h.grid))
            .chain(self.displays.iter().map(|d| d.grid))
            .max()
            .unwrap_or(0)
    }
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
    /// Grids go back to the displays they belong to, at their saved sizes, each on the cell it
    /// was on if the login starts where the last session was (`last`). `main` is the main
    /// display's EDID; `grids` has as many numbers as `saved` names already.
    pub fn start(
        &mut self,
        saved: &Saved,
        grids: &mut impl Grids<W>,
        main: Option<String>,
        last: bool,
    ) {
        self.enabled = true;
        for home in &saved.homes {
            let display = Some(home.display.clone())
                .filter(|d| !d.is_empty())
                .or_else(|| main.clone());
            if let (Some(display), Some(g)) = (display, home.grid.checked_sub(1)) {
                grids.send_home(g, display);
            }
        }
        for grid in &saved.arrangement.grids {
            let Some(g) = grid.number.checked_sub(1).filter(|&g| g < grids.len()) else {
                continue;
            };
            if let Some([rows, columns]) = grid.size {
                grids.get_mut(g).set_grid(rows, columns);
            }
            if last && let Some(current) = grid.current {
                grids.get_mut(g).go_to_cell(current.saturating_sub(1));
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

    /// The arrangement of `grids` as it would be saved: each window by its app and title, a
    /// window with no app left out; `shown`, the grid each display shows by its EDID.
    pub fn capture(
        &self,
        grids: &impl Grids<W>,
        app_id: impl Fn(&W) -> Option<String>,
        title: impl Fn(&W) -> Option<String>,
        shown: impl Iterator<Item = (String, usize)>,
    ) -> Saved {
        let mut saved = Saved::default();
        for g in 0..grids.len() {
            let Some(home) = grids.home(g) else {
                continue;
            };
            saved.homes.push(SavedHome {
                grid: g + 1,
                display: home.to_owned(),
            });
            let mut grid = describe(g + 1, grids.get(g), |w| ArrangedWindow {
                app_id: app_id(w),
                title: title(w),
                ..ArrangedWindow::default()
            });
            for cell in &mut grid.cells {
                let all = cell.windows.len();
                cell.windows.retain(|w| w.app_id.is_some());
                if cell.windows.len() != all {
                    // A shape only fits when every window in it is saved.
                    cell.tiles = None;
                    cell.active = None;
                }
            }
            grid.cells
                .retain(|c| !c.windows.is_empty() || c.mode.is_some());
            saved.arrangement.grids.push(grid);
        }
        saved.displays = shown
            .chain(
                grids
                    .all_remembered()
                    .iter()
                    .map(|(edid, grid)| (edid.clone(), *grid)),
            )
            .map(|(edid, grid)| SavedDisplay {
                edid,
                grid: grid + 1,
            })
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

/// The last session's arrangement as the login lays it out: each window started by its app's
/// desktop entry (`command_for`), one it cannot start left out with its cell's shape; with no
/// `restore`, the cells' own ways of splitting and no window.
pub fn reopened(
    mut doc: Arrangement,
    restore: bool,
    command_for: impl Fn(&str) -> Option<String>,
) -> Arrangement {
    for grid in &mut doc.grids {
        for cell in &mut grid.cells {
            let all = cell.windows.len();
            if restore {
                cell.windows.retain_mut(|w| {
                    w.command = w.app_id.as_deref().and_then(&command_for);
                    w.command.is_some()
                });
            } else {
                cell.windows.clear();
            }
            if cell.windows.len() != all {
                cell.tiles = None;
                cell.active = None;
            }
        }
        grid.cells
            .retain(|c| !c.windows.is_empty() || c.mode.is_some());
    }
    doc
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

    fn order(grids: &Numbered) -> Vec<u32> {
        grids
            .get(0)
            .cells()
            .iter()
            .flat_map(|w| w.windows().iter().copied())
            .collect()
    }

    /// Grid 1 on the main display with windows 1, 2, 3 in its three cells, on the last.
    fn three() -> Numbered {
        let mut grids = Numbered::default();
        grids.send_home(0, String::new());
        for window in [1, 2, 3] {
            grids.get_mut(0).place(&window, window as usize - 1);
        }
        grids.get_mut(0).go_to_cell(2);
        grids
    }

    #[test]
    fn a_session_is_saved_as_each_grids_document_and_its_display() {
        let grids = three();
        let mut session = Session::<u32>::default();
        let app = |w: &u32| (*w != 2).then(|| format!("app{w}"));
        let saved = session.capture(&grids, app, |_| None, [("M".to_owned(), 0)].into_iter());
        assert!(session.changed(saved.clone()));
        assert!(!session.changed(saved.clone()), "a save is waiting already");
        let saved = Saved::read(&serde_json::to_string(&saved).unwrap()).unwrap();
        assert_eq!(
            saved.homes,
            [SavedHome {
                grid: 1,
                display: String::new()
            }]
        );
        assert_eq!(saved.displays[0].grid, 1, "counted from 1");
        let grid = &saved.arrangement.grids[0];
        assert_eq!((grid.number, grid.current), (1, Some(3)));
        let cells: Vec<(usize, usize)> = grid
            .cells
            .iter()
            .map(|c| (c.number, c.windows.len()))
            .collect();
        assert_eq!(cells, [(1, 1), (3, 1)], "a window with no app is not saved");
        assert!(
            grid.cells
                .iter()
                .all(|c| c.windows.iter().all(|w| w.id.is_none()))
        );
        assert!(
            Saved::read(r#"{"grids":[{"active":0,"cells":[]}]}"#).is_none(),
            "another build's form is not read as an empty one"
        );
    }

    #[test]
    fn grids_go_home_at_their_size_and_on_their_cell_when_the_last_is_kept() {
        let saved = Saved::read(
            r#"{"arrangement":{"grids":[{"number":2,"size":[2,2],"current":4}]},
                "homes":[{"grid":2,"display":"Dell"}]}"#,
        )
        .unwrap();
        assert_eq!(saved.numbers(), 2);
        let mut grids = Numbered::default();
        Session::<u32>::default().start(&saved, &mut grids, Some("main".into()), true);
        assert_eq!(grids.home(1), Some("Dell"));
        assert_eq!(grids.get(1).grid(), (2, 2));
        assert_eq!(grids.get(1).current_cell(), 3);
        let mut again = Numbered::default();
        Session::<u32>::default().start(&saved, &mut again, Some("main".into()), false);
        assert_eq!(again.get(1).current_cell(), 0, "the default cell otherwise");
    }

    #[test]
    fn a_window_no_entry_starts_is_left_out_with_its_cells_shape() {
        let grids = three();
        let mut grids = grids;
        grids.get_mut(0).place(&4, 0);
        let saved = Session::<u32>::default().capture(
            &grids,
            |w| Some(format!("app{w}")),
            |_| None,
            std::iter::empty(),
        );
        let command_for = |app: &str| (app != "app4").then(|| format!("run-{app}"));
        let doc = reopened(saved.arrangement.clone(), true, command_for);
        let cells = &doc.grids[0].cells;
        assert_eq!(cells[0].windows.len(), 1);
        assert!(cells[0].tiles.is_none(), "its shape held two");
        assert_eq!(cells[0].windows[0].command.as_deref(), Some("run-app1"));
        assert!(cells[1].tiles.is_some());
        let none = reopened(saved.arrangement, false, command_for);
        assert!(
            none.grids[0].cells.is_empty(),
            "no window and no way of its own"
        );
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
        let folders = [
            "main.rs - subline - Code",
            "flake.nix - nixos-config - Code",
            "service.ts - evcp - Code",
        ];
        let mut grids = Numbered::default();
        grids.send_home(0, String::new());
        let mut restore = Session::<u32>::default();
        let mut titles: std::collections::HashMap<u32, String> = [11, 12, 13]
            .into_iter()
            .map(|w| (w, "Code".to_owned()))
            .collect();
        // The editor's windows come in whatever order, into the tiles kept for the app.
        for (window, saved) in [11, 12, 13].into_iter().zip(folders) {
            grids.get_mut(0).place(&window, window as usize - 11);
            restore.came(window, "code".into(), Some(saved.to_owned()));
            assert!(
                !restore.retitled(&mut grids, &window, |w| titles.get(w).cloned()),
                "one title for all tells none apart"
            );
        }
        assert_eq!(order(&grids), [11, 12, 13]);
        // Each its own a moment later: 11 is evcp's, 12 subline's, 13 nixos-config's.
        for (window, title) in [
            (11, "Welcome - evcp - Code"),
            (12, "lib.rs - subline - Code"),
            (13, "flake.nix - nixos-config - Code"),
        ] {
            titles.insert(window, title.to_owned());
            restore.retitled(&mut grids, &window, |w| titles.get(w).cloned());
        }
        assert_eq!(order(&grids), [12, 13, 11]);
        restore.give_up();
        titles.insert(12, "x - evcp - Code".to_owned());
        assert!(
            !restore.retitled(&mut grids, &12, |w| titles.get(w).cloned()),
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
}
