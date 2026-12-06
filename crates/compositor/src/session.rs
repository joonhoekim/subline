//! Session restore on the event loop: the saved arrangement (the layout's saved form) is read
//! from the state directory at the start and its apps started again, the windows awaited back
//! are given up on after a while, and a change is written a moment after it settles.

use std::{
    path::PathBuf,
    time::{Duration, Instant},
};

use smithay::{
    desktop::Window,
    reexports::calloop::timer::{TimeoutAction, Timer},
};
use subline_layout::session::{RESTORE_WAIT, Ready, SAVE_DELAY, Saved, SavedDisplay};

use crate::{desktop, state::Subline};

pub type Session = subline_layout::session::Session<crate::tile::Tile>;

fn path() -> PathBuf {
    subline_config::file::state_dir().join("session.json")
}

/// The last session as saved, or nothing; and whether a file was there that could not be read
/// (another build's form of it).
fn load() -> (Saved, bool) {
    let Ok(text) = std::fs::read_to_string(path()) else {
        return (Saved::default(), false);
    };
    match Saved::read(&text) {
        Some(saved) => (saved, false),
        None => {
            tracing::warn!(path = %path().display(), "session: the saved arrangement is not read; nothing comes back");
            (Saved::default(), !text.trim().is_empty())
        }
    }
}

fn write(session: &mut Session) {
    session.save_pending = false;
    let path = path();
    match serde_json::to_string_pretty(session.saved()) {
        Ok(text) => {
            if let Err(err) = subline_config::file::write_atomic(&path, &text) {
                tracing::warn!(%err, path = %path.display(), "session");
            }
        }
        Err(err) => tracing::warn!(%err, "session"),
    }
}

pub fn command_for(app_id: &str) -> Option<String> {
    let lower = app_id.to_lowercase();
    let apps = desktop::applications();
    let exec = |e: &desktop::Entry| e.get("Exec").map(crate::home::strip_field_codes);
    let command = apps
        .iter()
        .find(|(id, _)| id.to_lowercase() == lower)
        .or_else(|| {
            apps.iter().find(|(_, e)| {
                e.get("StartupWMClass")
                    .is_some_and(|c| c.to_lowercase() == lower)
            })
        })
        .or_else(|| {
            apps.iter()
                .find(|(id, _)| id.to_lowercase().rsplit('.').next() == Some(lower.as_str()))
        })
        .and_then(|(_, e)| exec(e));
    if command.is_none() {
        tracing::info!(app_id, "restore: no desktop entry");
    }
    command
}

impl Subline {
    pub fn session_start(&mut self, restore: bool) {
        let (saved, unread) = load();
        self.notes.quiet = saved.quiet;
        if unread {
            self.notes_post(
                "subline",
                &subline_i18n::tr!("session-unread"),
                &subline_i18n::tr!("session-unread-body"),
                None,
            );
        }
        if let Some(rotation) = saved
            .rotation_lock
            .and_then(|q| crate::rotation::QUARTERS.get(q as usize))
        {
            self.rotation.lock = true;
            self.set_rotation(*rotation);
            self.rotation_sensor_follow();
        }
        while self.grids.len() < saved.grids.len() {
            self.grids.push(self.blank_layout(self.grids.len()));
        }
        let main = self.main_output().map(crate::displays::display_key);
        // An in-place restart is no new login: it comes back where it was.
        let last =
            self.settings.choice("grid.start") == "last" || crate::restart::restarted().is_some();
        self.session.last = last;
        let commands =
            self.session
                .start(&saved, &mut self.grids, main, last, restore, command_for);
        self.session_displays(&saved.displays, last);
        self.session.keep_shapes(&saved, &mut self.grids);
        self.relayout();
        for command in commands {
            self.launch_restored(&command);
        }
        if restore {
            self.drawers_restore(&saved.drawers);
        }
        if self.session.awaiting() > 0 {
            tracing::info!(windows = self.session.awaiting(), "restore");
        }
        self.session_await();
        self.verify_invariants();
    }

    /// The windows awaited (the last session's, a preset's) are given up on a while from now.
    pub fn session_await(&mut self) {
        if self.session.awaiting() == 0 {
            return;
        }
        let until = Instant::now() + RESTORE_WAIT;
        self.session.until = Some(until);
        let _ = self
            .loop_handle
            .insert_source(Timer::from_deadline(until), move |_, _, state| {
                if state.session.until == Some(until) {
                    state.session.give_up();
                    state.grids_prune();
                    state.relayout();
                }
                TimeoutAction::Drop
            });
    }

    /// Whether windows are still awaited back in grid `grid`.
    pub fn session_awaits(&self, grid: usize) -> bool {
        self.session.awaits(grid)
    }

    /// The grids go to their displays, and displays there now show the grids they showed;
    /// those not plugged in are remembered for when they come. The main display keeps the grid
    /// it has unless the login starts where the last session was.
    fn session_displays(&mut self, saved: &[SavedDisplay], last: bool) {
        let mut want = Vec::new();
        for display in saved {
            match self
                .displays
                .list
                .iter()
                .position(|s| crate::displays::display_key(&s.output) == display.edid)
            {
                Some(0) if !last => {}
                Some(i) => want.push((i, display.grid)),
                None => self
                    .grids
                    .remember_unless_known(&display.edid, display.grid),
            }
        }
        self.grids_settle(&want);
    }

    /// At its first commit, before it is first sized: a window awaited back goes to its place.
    /// Whether it was one.
    pub fn session_window_ready(&mut self, window: &Window) -> bool {
        // Without the session a preset's windows are still awaited.
        if !self.session.enabled && self.session.awaiting() == 0 && !self.drawers.awaits() {
            return false;
        }
        let Some(app_id) = crate::state::window_app_id(window) else {
            return false;
        };
        if self.drawer_back(window, &app_id) {
            return true;
        }
        let stay = !self.session.last;
        if self.session.wait_to_start(&app_id) {
            let wait = Duration::from_secs_f64(self.settings.number("session.reopen_wait"));
            let app_id = app_id.clone();
            let _ =
                self.loop_handle
                    .insert_source(Timer::from_duration(wait), move |_, _, state| {
                        if let Some(command) = state.session.next_start(&app_id) {
                            state.launch_restored(&command);
                        }
                        TimeoutAction::Drop
                    });
        }
        // A window awaited may lay its cell out anew under a line.
        if self.session.awaiting() > 0 {
            self.seams_let_go_all();
        }
        let placed = match self
            .session
            .window_ready(&mut self.grids, &window.into(), &app_id, stay)
        {
            Ready::Placed(grid) => {
                tracing::info!(app_id, grid, "restore: back");
                self.grid_shown_changed(grid);
                self.session.retitled(&mut self.grids, &window.into(), |w| {
                    w.window().and_then(crate::state::window_title)
                });
                true
            }
            Ready::None => false,
        };
        self.relayout();
        placed
    }

    /// A window back from the last session has its own title now and may trade places.
    pub fn session_retitled(&mut self, window: &Window) {
        if self.session.retitled(&mut self.grids, &window.into(), |w| {
            w.window().and_then(crate::state::window_title)
        }) {
            tracing::info!(
                app_id = crate::state::window_app_id(window),
                "restore: by its title"
            );
            self.relayout();
            self.session_changed();
        }
    }

    pub fn session_changed(&mut self) {
        // A tile waiting for its window is no part of what is saved: the save follows it.
        if !self.session.enabled || self.session.ending || self.comings_wait() {
            return;
        }
        let shown = (0..self.displays.list.len()).map(|i| {
            (
                crate::displays::display_key(&self.displays.list[i].output),
                self.grid_of_display(i),
            )
        });
        let mut saved = self.session.capture(
            &self.grids,
            |w| w.window().and_then(crate::state::window_app_id),
            |w| w.window().and_then(crate::state::window_title),
            shown,
        );
        saved.quiet = self.notes.quiet;
        saved.drawers = self.drawers_saved();
        saved.rotation_lock = self.rotation.lock.then(|| {
            crate::rotation::QUARTERS
                .iter()
                .position(|r| *r == self.rotation.current)
                .unwrap_or(0) as u8
        });
        if !self.session.changed(saved) {
            return;
        }
        let _ = self
            .loop_handle
            .insert_source(Timer::from_duration(SAVE_DELAY), |_, _, state| {
                if state.session.save_pending {
                    write(&mut state.session);
                }
                TimeoutAction::Drop
            });
    }

    /// The system is shutting down (`true`), or that was called off: the arrangement as it is
    /// is written now and kept while the apps close.
    pub fn session_ending(&mut self, ending: bool) {
        tracing::info!(ending, "session");
        if ending {
            self.session_save_now();
        }
        self.session.ending = ending;
    }

    /// Writes a save still waiting out its delay, now: the process is about to go.
    pub fn session_save_now(&mut self) {
        self.session_changed();
        if self.session.save_pending {
            write(&mut self.session);
        }
    }
}
