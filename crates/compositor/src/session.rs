//! Session restore on the event loop: the saved arrangement (the layout's saved form) is read
//! from the state directory at the start, a tile is kept where each window was and its app
//! started again, and a change is written a moment after it settles.

use std::{path::PathBuf, time::Instant};

use smithay::{
    desktop::Window,
    reexports::calloop::timer::{TimeoutAction, Timer},
};
pub use subline_layout::session::RESTORE_WAIT;
use subline_layout::session::{SAVE_DELAY, Saved, SavedDisplay};

use crate::{desktop, state::Subline, tile::Tile};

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
        self.session.start(&saved, &mut self.grids, main, last);
        let mut kept = Vec::new();
        subline_layout::session::restore(
            &saved,
            &mut self.grids,
            restore,
            command_for,
            |awaited| {
                let id = crate::state::tile_id();
                kept.push((id, awaited));
                Tile::Coming(id)
            },
        );
        if !kept.is_empty() {
            tracing::info!(windows = kept.len(), "restore");
        }
        // After the tiles: a grid with none, on no display, goes.
        self.session_displays(&saved.displays, last);
        for i in 0..self.displays.list.len() {
            self.with_display_at(i, |s| s.home_gives_way());
        }
        self.session_returning(kept);
        if restore {
            self.drawers_restore(&saved.drawers);
        }
        self.relayout();
        self.verify_invariants();
    }

    /// The tiles kept for `kept` windows (the last session's, a preset's) wait for them, and
    /// those that come may trade places by their titles until the wait is over.
    pub fn session_returning(&mut self, kept: Vec<(u64, subline_layout::session::Awaited)>) {
        if kept.is_empty() {
            return;
        }
        self.comings_keep(kept, RESTORE_WAIT);
        let until = Instant::now() + RESTORE_WAIT;
        self.session.until = Some(until);
        let _ = self
            .loop_handle
            .insert_source(Timer::from_deadline(until), move |_, _, state| {
                if state.session.until == Some(until) {
                    state.session.give_up();
                    state.session_changed();
                }
                TimeoutAction::Drop
            });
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
