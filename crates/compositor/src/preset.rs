//! Grid arrangements kept by name ([layout's preset](subline_layout::preset)): a grid's
//! arrangement document, each window with what opens it again, brought back by `arrange`.

use std::path::PathBuf;

use smithay::reexports::calloop::channel::Sender;
use subline_ipc::PresetCommand;
use subline_layout::{
    arrangement::{ArrangedWindow, Arrangement},
    preset::{kept, quoted},
};

use crate::state::Subline;

/// What a save is told once its file is written, or why it was not.
pub type Saved = Box<dyn FnOnce(&mut Subline, Result<String, String>)>;

/// Saves whose files are written off the event loop: the app rules ask other programs.
#[derive(Default)]
pub struct Saves {
    done: Option<Sender<(u64, Result<String, String>)>>,
    waiting: Vec<Waiting>,
    next: u64,
}

/// A save being written: the name it takes, kept from the next save's, and whom to tell.
struct Waiting {
    key: u64,
    name: String,
    saved: Saved,
}

/// A save's answer, sent when dropped: a thread that dies still answers.
struct Answer {
    done: Sender<(u64, Result<String, String>)>,
    key: u64,
    result: Option<Result<String, String>>,
}

impl Drop for Answer {
    fn drop(&mut self) {
        let result = self
            .result
            .take()
            .unwrap_or_else(|| Err("the preset was not written".into()));
        let _ = self.done.send((self.key, result));
    }
}

fn dir() -> PathBuf {
    subline_config::file::config_dir().join("presets")
}

fn path(name: &str) -> Result<PathBuf, String> {
    if name.is_empty() || name.starts_with('.') || name.contains('/') {
        return Err(format!("no preset can be named {name:?}"));
    }
    Ok(dir().join(format!("{name}.toml")))
}

/// The presets by name, the latest saved first.
pub(crate) fn list() -> Vec<String> {
    let Ok(entries) = std::fs::read_dir(dir()) else {
        return Vec::new();
    };
    let mut found: Vec<(std::time::SystemTime, String)> = entries
        .flatten()
        .filter_map(|e| {
            let name = e.file_name().to_str()?.strip_suffix(".toml")?.to_owned();
            Some((e.metadata().and_then(|m| m.modified()).ok()?, name))
        })
        .collect();
    found.sort_by(|a, b| b.cmp(a));
    found.into_iter().map(|(_, name)| name).collect()
}

/// Each window's directory and the command that opens it again, from its process and its app's
/// rule. Asks other programs: not on the event loop.
pub fn fill_records(doc: &mut Arrangement) {
    let mut terminals = None;
    for window in doc
        .grids
        .iter_mut()
        .flat_map(|g| &mut g.cells)
        .flat_map(|c| &mut c.windows)
    {
        if window.cwd.is_none()
            && let Some(pid) = window.pid
        {
            window.cwd = std::fs::read_link(format!("/proc/{pid}/cwd"))
                .ok()
                .and_then(|p| p.to_str().map(str::to_owned));
        }
        app_rule(window, &mut terminals);
    }
}

/// What a window's app knows of where it was that its process's directory does not tell: the
/// terminal's session, the editor's folder. `terminals` is the terminal's sessions, asked once.
fn app_rule(window: &mut ArrangedWindow, terminals: &mut Option<Vec<(String, String)>>) {
    let title = window.title.clone().unwrap_or_default();
    match window.app_id.as_deref().unwrap_or_default() {
        "io.github.joonhoekim.SublineTerminal" => {
            // Its title is the session's name, then " — " and the title its program set.
            let session = title.split(" — ").next().unwrap_or_default().trim();
            if session.is_empty() {
                return;
            }
            let sessions = terminals.get_or_insert_with(terminal_sessions);
            if let Some((_, cwd)) = sessions.iter().find(|(name, _)| name == session) {
                window.cwd = Some(cwd.clone());
            }
            let name = quoted(session);
            window.command = Some(format!(
                "subline-terminal attach {name} || subline-terminal new {name}"
            ));
        }
        "code" | "code-url-handler" | "Code" => {
            // "<what is open> - <folder> - Visual Studio Code"; the folder by its name among
            // the windows the editor keeps.
            let mut parts = title.rsplit(" - ");
            let (Some(_), Some(folder)) = (parts.next(), parts.next()) else {
                return;
            };
            if let Some(path) = code_folders()
                .into_iter()
                .find(|p| p.rsplit('/').next() == Some(folder))
            {
                window.command = Some(format!("code {}", quoted(&path)));
                window.cwd = Some(path);
            }
        }
        _ => {}
    }
}

/// The terminal's sessions by name, with the directory each is in.
fn terminal_sessions() -> Vec<(String, String)> {
    let Ok(out) = std::process::Command::new("subline-terminal")
        .args(["ls", "--json"])
        .output()
    else {
        return Vec::new();
    };
    let Ok(list) = serde_json::from_slice::<Vec<serde_json::Value>>(&out.stdout) else {
        return Vec::new();
    };
    list.iter()
        .filter_map(|s| {
            Some((
                s.get("name")?.as_str()?.to_owned(),
                s.get("cwd")?.as_str()?.to_owned(),
            ))
        })
        .collect()
}

/// The folders VS Code has open, from its own record of its windows.
fn code_folders() -> Vec<String> {
    let path =
        subline_config::file::config_dir().with_file_name("Code/User/globalStorage/storage.json");
    let Some(state) = std::fs::read_to_string(path)
        .ok()
        .and_then(|t| serde_json::from_str::<serde_json::Value>(&t).ok())
    else {
        return Vec::new();
    };
    let windows = &state["windowsState"];
    let opened = windows["openedWindows"]
        .as_array()
        .into_iter()
        .flatten()
        .chain(std::iter::once(&windows["lastActiveWindow"]));
    opened
        .filter_map(|w| w["folder"].as_str()?.strip_prefix("file://").map(unescape))
        .collect()
}

/// A URI's path with its %XX escapes undone.
fn unescape(path: &str) -> String {
    let bytes = path.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        match (
            bytes[i],
            path.get(i + 1..i + 3)
                .and_then(|h| u8::from_str_radix(h, 16).ok()),
        ) {
            (b'%', Some(b)) => {
                out.push(b);
                i += 3;
            }
            (b, _) => {
                out.push(b);
                i += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// The number after the highest a preset is named by, or a save being written takes.
fn next_name(taken: impl Iterator<Item = String>) -> String {
    (list()
        .into_iter()
        .chain(taken)
        .filter_map(|n| n.parse::<u32>().ok())
        .max()
        .unwrap_or(0)
        + 1)
    .to_string()
}

/// A grid counted from 1, or the one at hand.
fn grid_number(grid: Option<usize>) -> Result<Option<usize>, String> {
    match grid {
        Some(0) => Err("grids count from 1".into()),
        Some(n) if n > crate::grids::MAX_GRIDS => Err(format!(
            "there are at most {} grids",
            crate::grids::MAX_GRIDS
        )),
        n => Ok(n.map(|n| n - 1)),
    }
}

impl Subline {
    pub fn preset_request(&mut self, command: PresetCommand) -> Result<Vec<String>, String> {
        match command {
            PresetCommand::List => Ok(list()),
            PresetCommand::Save { .. } => Err("a save is answered once it is written".into()),
            PresetCommand::Load { name, grid } => {
                let grid = grid_number(grid)?;
                self.preset_load(&name, grid)
                    .map(|g| vec![(g + 1).to_string()])
            }
            PresetCommand::Remove { name } => {
                std::fs::remove_file(path(&name)?).map_err(|e| format!("{name}: {e}"))?;
                Ok(Vec::new())
            }
            PresetCommand::Rename { from, to } => {
                let (old, new) = (path(&from)?, path(&to)?);
                if new.exists() {
                    return Err(format!("there is a preset named {to:?}"));
                }
                std::fs::rename(old, new).map_err(|e| format!("{from}: {e}"))?;
                Ok(vec![to])
            }
        }
    }

    /// Grid `grid` (from 1; else the grid at hand) saved under `name`, else the next number;
    /// `saved` is told the name once the file is written.
    pub fn preset_save(
        &mut self,
        name: Option<String>,
        grid: Option<usize>,
        saved: Saved,
    ) -> Result<(), String> {
        let grid = grid_number(grid)?.unwrap_or_else(|| self.grid_at_hand());
        if !self.grid_exists(grid) {
            return Err(format!("there is no grid {}", grid + 1));
        }
        let mut doc = self.layout_doc(Some(grid + 1))?;
        if doc
            .grids
            .iter()
            .all(|g| g.cells.iter().all(|c| c.windows.is_empty()))
        {
            return Err("the grid has no windows to keep".into());
        }
        let name = match name {
            Some(name) => {
                path(&name)?;
                name
            }
            None => next_name(self.preset_saves.waiting.iter().map(|w| w.name.clone())),
        };
        let done = self
            .preset_saves
            .done
            .get_or_insert_with(|| {
                crate::state::to_loop(&self.loop_handle, |state, (key, result)| {
                    let saves = &mut state.preset_saves.waiting;
                    if let Some(i) = saves.iter().position(|w| w.key == key) {
                        let waiting = saves.remove(i);
                        (waiting.saved)(state, result);
                    }
                })
            })
            .clone();
        let key = self.preset_saves.next;
        self.preset_saves.next += 1;
        self.preset_saves.waiting.push(Waiting {
            key,
            name: name.clone(),
            saved,
        });
        let spawned = std::thread::Builder::new()
            .name("preset save".into())
            .spawn(move || {
                let mut answer = Answer {
                    done,
                    key,
                    result: None,
                };
                fill_records(&mut doc);
                answer.result = Some(write_preset(kept(doc, crate::session::command_for), name));
            });
        if let Err(err) = spawned {
            self.preset_saves.waiting.retain(|w| w.key != key);
            return Err(format!("preset save: {err}"));
        }
        Ok(())
    }

    /// Into `grid`, else the grid at hand if it has no windows, else a new grid; the grid it
    /// went to. A preset of several grids goes to the grids it names.
    fn preset_load(&mut self, name: &str, grid: Option<usize>) -> Result<usize, String> {
        let path = path(name)?;
        let text = std::fs::read_to_string(&path).map_err(|e| format!("{name}: {e}"))?;
        let mut doc = Arrangement::read(&text).map_err(|e| format!("{name}: {e}"))?;
        let empty =
            |s: &Self, g: usize| !s.grid_exists(g) || s.grids.get(g).tiles().next().is_none();
        let grid = match (doc.grids.as_mut_slice(), grid) {
            ([], _) => return Err(format!("{name}: no grid")),
            ([one], grid) => {
                let at_hand = self.grid_at_hand();
                let grid = match grid {
                    Some(g) => g,
                    None if empty(self, at_hand) => at_hand,
                    None => self.next_grid().ok_or("every grid is in use")?,
                };
                one.number = grid + 1;
                grid
            }
            (_, Some(_)) => return Err(format!("{name} holds several grids, each its own")),
            (several, None) => several[0].number.saturating_sub(1),
        };
        if let Some(full) = doc
            .grids
            .iter()
            .find(|g| !empty(self, g.number.saturating_sub(1)))
        {
            return Err(format!("grid {} has windows", full.number));
        }
        // Refused as a whole before the display goes to the grid.
        self.arrange_check(&doc)?;
        let shown = doc.grids.len() == 1;
        if shown {
            self.show_grid(grid);
            if !self.grid_exists(grid) {
                return Err(format!("grid {} cannot be shown", grid + 1));
            }
        }
        tracing::info!(name, grid, "preset");
        self.arrange(doc)?;
        Ok(grid)
    }
}

/// `doc` written under `name`; the name.
fn write_preset(doc: Arrangement, name: String) -> Result<String, String> {
    if doc
        .grids
        .iter()
        .all(|g| g.cells.iter().all(|c| c.windows.is_empty()))
    {
        return Err("no window of the grid can be opened again".into());
    }
    let path = path(&name)?;
    let _ = std::fs::create_dir_all(dir());
    let text = doc.write()?;
    subline_config::file::write_atomic(&path, &text)
        .map_err(|e| format!("{}: {e}", path.display()))?;
    tracing::info!(name, "preset saved");
    Ok(name)
}
