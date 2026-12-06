//! Grid arrangements kept by name ([layout's preset](subline_layout::preset)): saved from a grid
//! with each window's working directory, and brought back by starting the apps again as the
//! session restore does, into a grid of their own.

use std::path::PathBuf;

use subline_ipc::PresetCommand;
use subline_layout::preset::{Preset, PresetCell, PresetWindow, VERSION, quoted};

use crate::state::Subline;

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

/// What a window's app knows of where it was that its process's directory does not tell: the
/// terminal's session, the editor's folder. `terminals` is the terminal's sessions, asked once.
fn app_rule(window: &mut PresetWindow, terminals: &mut Option<Vec<(String, String)>>) {
    let title = window.title.clone().unwrap_or_default();
    match window.app_id.as_str() {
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

/// The number after the highest a preset is named by.
fn next_name() -> String {
    (list()
        .iter()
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
            PresetCommand::Save { name, grid } => {
                let grid = grid_number(grid)?.unwrap_or_else(|| self.grid_at_hand());
                self.preset_save(name, grid).map(|name| vec![name])
            }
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

    /// Grid `grid` as a preset: each window with its app, title and the directory its process
    /// works in.
    fn preset_capture(&self, grid: usize) -> Preset {
        let layout = self.grids.get(grid);
        let (rows, columns) = layout.grid();
        let mut cells = Vec::new();
        let mut terminals = None;
        for (at, cell) in layout.cells().iter().enumerate() {
            let windows: Vec<PresetWindow> = cell
                .windows()
                .iter()
                .filter_map(|tile| {
                    let window = tile.window()?;
                    let cwd = self
                        .window_pid(window)
                        .and_then(|pid| std::fs::read_link(format!("/proc/{pid}/cwd")).ok())
                        .and_then(|p| p.to_str().map(str::to_owned));
                    let mut kept = PresetWindow {
                        app_id: crate::state::window_app_id(window)?,
                        title: crate::state::window_title(window),
                        command: None,
                        cwd,
                    };
                    app_rule(&mut kept, &mut terminals);
                    Some(kept)
                })
                .collect();
            if windows.is_empty() {
                continue;
            }
            // A shape only fits when every window in it is kept.
            let tiles = cell
                .tiles()
                .shape()
                .filter(|_| windows.len() == cell.windows().len());
            let active = cell.active_tile().min(windows.len() - 1);
            cells.push(PresetCell {
                at,
                active,
                tiles,
                windows,
            });
        }
        Preset {
            version: VERSION,
            size: [rows, columns],
            cells,
        }
    }

    fn preset_save(&mut self, name: Option<String>, grid: usize) -> Result<String, String> {
        if !self.grid_exists(grid) {
            return Err(format!("there is no grid {}", grid + 1));
        }
        let preset = self.preset_capture(grid);
        if preset.cells.is_empty() {
            return Err("the grid has no windows to keep".into());
        }
        let name = name.unwrap_or_else(next_name);
        let path = path(&name)?;
        let _ = std::fs::create_dir_all(dir());
        subline_config::file::write_atomic(&path, &preset.write())
            .map_err(|e| format!("{}: {e}", path.display()))?;
        tracing::info!(name, windows = preset.windows().count(), "preset saved");
        Ok(name)
    }

    /// Into `grid`, else the grid at hand if it has no windows, else a new grid; the grid it
    /// went to.
    fn preset_load(&mut self, name: &str, grid: Option<usize>) -> Result<usize, String> {
        let path = path(name)?;
        let text = std::fs::read_to_string(&path).map_err(|e| format!("{name}: {e}"))?;
        let preset = Preset::read(&text).map_err(|e| format!("{name}: {e}"))?;
        let empty =
            |s: &Self, g: usize| !s.grid_exists(g) || s.grids.get(g).windows().next().is_none();
        let at_hand = self.grid_at_hand();
        let grid = match grid {
            Some(g) => g,
            None if empty(self, at_hand) => at_hand,
            None => self.next_grid().ok_or("every grid is in use")?,
        };
        if !empty(self, grid) {
            return Err(format!("grid {} has windows", grid + 1));
        }
        self.show_grid(grid);
        if !self.grid_exists(grid) {
            return Err(format!("grid {} cannot be shown", grid + 1));
        }
        let mut kept = Vec::new();
        subline_layout::session::spread(
            &preset,
            self.grids.get_mut(grid),
            crate::session::command_for,
            |awaited| {
                let id = crate::state::tile_id();
                kept.push((id, awaited));
                crate::tile::Tile::Coming(id)
            },
        );
        tracing::info!(name, grid, windows = kept.len(), "preset");
        self.session_returning(kept);
        self.shell_changed();
        self.relayout();
        Ok(grid)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn window(app_id: &str, title: &str) -> PresetWindow {
        PresetWindow {
            app_id: app_id.into(),
            title: Some(title.into()),
            command: None,
            cwd: Some("/home".into()),
        }
    }

    #[test]
    fn a_terminal_window_comes_back_to_its_session() {
        let mut terminals = Some(vec![(
            "sp9 build".to_owned(),
            "/home/user/git/lab".to_owned(),
        )]);
        let mut w = window("io.github.joonhoekim.SublineTerminal", "sp9 build — ◐ make");
        app_rule(&mut w, &mut terminals);
        assert_eq!(
            w.command.as_deref(),
            Some("subline-terminal attach 'sp9 build' || subline-terminal new 'sp9 build'")
        );
        assert_eq!(w.cwd.as_deref(), Some("/home/user/git/lab"));
    }

    #[test]
    fn an_unknown_window_keeps_its_directory() {
        let mut w = window("foot", "x - y - z");
        app_rule(&mut w, &mut None);
        assert_eq!((w.command, w.cwd.as_deref()), (None, Some("/home")));
        assert_eq!(
            unescape("/home/user/my%20code/%ED%95%9C"),
            "/home/user/my code/한"
        );
    }
}
