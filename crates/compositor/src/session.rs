//! State restore and preferred widths. The ribbon's arrangement is saved as it changes; at
//! the next session its apps are started again and each window, as it arrives, goes back to its
//! workspace, place and width. Apps' own state is theirs. Every app also keeps the width it was
//! last given, and opens at it.

use std::{
    collections::HashMap,
    path::PathBuf,
    time::{Duration, Instant},
};

use serde::{Deserialize, Serialize};
use smithay::{desktop::Window, reexports::calloop::timer::{TimeoutAction, Timer}};

use crate::{
    desktop,
    ipc::ipc_window,
    ribbon::ColumnWidth,
    state::{Subline, window_id},
};

/// Windows from the last session that have not come back by then are given up on.
const RESTORE_WAIT: Duration = Duration::from_secs(30);
/// Changes are written this long after the last one.
const SAVE_DELAY: Duration = Duration::from_secs(1);

#[derive(Debug, Default, Clone, PartialEq, Serialize, Deserialize)]
struct Saved {
    active: usize,
    workspaces: Vec<SavedWorkspace>,
    /// The width each app was last given, by app_id.
    widths: HashMap<String, Width>,
}

#[derive(Debug, Default, Clone, PartialEq, Serialize, Deserialize)]
struct SavedWorkspace {
    active: usize,
    columns: Vec<SavedColumn>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
struct SavedColumn {
    app_id: String,
    width: Width,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
enum Width {
    Third,
    Half,
    TwoThirds,
    FiveSixths,
    Full,
}

impl From<ColumnWidth> for Width {
    fn from(w: ColumnWidth) -> Self {
        match w {
            ColumnWidth::Third => Self::Third,
            ColumnWidth::Half => Self::Half,
            ColumnWidth::TwoThirds => Self::TwoThirds,
            ColumnWidth::FiveSixths => Self::FiveSixths,
            ColumnWidth::Full => Self::Full,
        }
    }
}

impl From<Width> for ColumnWidth {
    fn from(w: Width) -> Self {
        match w {
            Width::Third => Self::Third,
            Width::Half => Self::Half,
            Width::TwoThirds => Self::TwoThirds,
            Width::FiveSixths => Self::FiveSixths,
            Width::Full => Self::Full,
        }
    }
}

/// A place from the last session waiting for its window.
#[derive(Debug)]
struct Slot {
    workspace: usize,
    column: usize,
    app_id: String,
    width: ColumnWidth,
    focused: bool,
    /// The window that took it.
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
}

fn path() -> PathBuf {
    let base = std::env::var_os("XDG_STATE_HOME").map(PathBuf::from).unwrap_or_else(|| {
        std::env::var_os("HOME").map(PathBuf::from).unwrap_or_default().join(".local/state")
    });
    base.join("subline/session.json")
}

/// The command that starts the app whose windows say `app_id`, from its desktop entry.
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
    /// Starts saving the arrangement, and with `restore`, brings the last session's back.
    pub fn session_start(&mut self, restore: bool) {
        self.session.enabled = true;
        let saved: Saved = std::fs::read_to_string(path()).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default();
        self.session.saved.widths = saved.widths.clone();
        if !restore {
            return;
        }
        for (w, ws) in saved.workspaces.iter().enumerate() {
            for (c, col) in ws.columns.iter().enumerate() {
                let Some(command) = command_for(&col.app_id) else {
                    tracing::info!(app_id = col.app_id, "restore: no desktop entry");
                    continue;
                };
                let focused = w == saved.active && c == ws.active;
                self.session.slots.push(Slot { workspace: w, column: c, app_id: col.app_id.clone(), width: col.width.into(), focused, taken: None });
                self.launch(&command, None);
            }
        }
        if !self.session.slots.is_empty() {
            tracing::info!(windows = self.session.slots.len(), "restore");
            let until = Instant::now() + RESTORE_WAIT;
            self.session.until = Some(until);
            let _ = self.loop_handle.insert_source(Timer::from_deadline(until), |_, _, state| {
                state.session.slots.clear();
                state.session.until = None;
                TimeoutAction::Drop
            });
        }
    }

    /// A new window has said who it is (its first commit, before it is first sized): back to
    /// its place from the last session if one waits for it, else at its app's last width.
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
            // Workspaces and columns come back in order among those already back, whatever
            // order the windows arrive in.
            let mut back: Vec<usize> = slots.iter().filter(|s| s.taken.is_some() && s.workspace < slot.workspace).map(|s| s.workspace).collect();
            back.sort_unstable();
            back.dedup();
            let column = slots.iter().filter(|s| s.taken.is_some() && s.workspace == slot.workspace && s.column < slot.column).count();
            let new = !slots.iter().any(|s| s.taken.is_some_and(|t| t != id) && s.workspace == slot.workspace);
            let (workspace, width) = (back.len(), slot.width);
            self.ribbon.place(window, workspace, column, width, new);
            // Each window takes the focus as it comes; once all are back it goes where it was.
            if self.session.slots.iter().all(|s| s.taken.is_some()) {
                let focused = self.session.slots.iter().find(|s| s.focused).and_then(|s| s.taken);
                let window = self.ribbon.windows().find(|w| Some(window_id(w)) == focused).cloned();
                if let Some(window) = window {
                    self.ribbon.focus_window(&window);
                }
                self.session.slots.clear();
                self.session.until = None;
            }
        } else if let Some(width) = self.session.saved.widths.get(&app_id) {
            self.ribbon.set_width(window, (*width).into());
        }
        self.relayout();
    }

    /// Called on every layout: a changed arrangement is written a moment later.
    pub fn session_changed(&mut self) {
        if !self.session.enabled {
            return;
        }
        let mut saved = Saved { active: self.ribbon.active_workspace(), workspaces: Vec::new(), widths: self.session.saved.widths.clone() };
        for ws in self.ribbon.workspaces() {
            let columns: Vec<SavedColumn> = ws
                .columns()
                .iter()
                .filter_map(|c| {
                    let app_id = ipc_window(&c.window).app_id?;
                    saved.widths.insert(app_id.clone(), c.width.into());
                    Some(SavedColumn { app_id, width: c.width.into() })
                })
                .collect();
            if !columns.is_empty() {
                saved.workspaces.push(SavedWorkspace { active: ws.active_column().min(columns.len() - 1), columns });
            }
        }
        saved.active = saved.active.min(saved.workspaces.len().saturating_sub(1));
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
            active: 1,
            workspaces: vec![SavedWorkspace { active: 0, columns: vec![SavedColumn { app_id: "org.gnome.Console".into(), width: Width::Third }] }],
            widths: HashMap::from([("firefox".to_owned(), Width::TwoThirds)]),
        };
        let text = serde_json::to_string(&saved).unwrap();
        assert!(text.contains("\"two-thirds\""), "{text}");
        assert_eq!(serde_json::from_str::<Saved>(&text).unwrap(), saved);
    }
}
