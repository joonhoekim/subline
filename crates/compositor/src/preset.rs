//! Grid arrangements kept by name ([layout's preset](subline_layout::preset)): saved from a grid
//! with each window's working directory, and brought back by starting the apps again as the
//! session restore does, into a grid of their own.

use std::path::PathBuf;

use subline_ipc::PresetCommand;
use subline_layout::preset::{Preset, PresetCell, PresetWindow, VERSION};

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
    let Ok(entries) = std::fs::read_dir(dir()) else { return Vec::new() };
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

/// The number after the highest a preset is named by.
fn next_name() -> String {
    (list().iter().filter_map(|n| n.parse::<u32>().ok()).max().unwrap_or(0) + 1).to_string()
}

/// A grid counted from 1, or the one at hand.
fn grid_number(grid: Option<usize>) -> Result<Option<usize>, String> {
    match grid {
        Some(0) => Err("grids count from 1".into()),
        Some(n) if n > crate::grids::MAX_GRIDS => Err(format!("there are at most {} grids", crate::grids::MAX_GRIDS)),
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
                self.preset_load(&name, grid).map(|g| vec![(g + 1).to_string()])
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
        for (at, cell) in layout.cells().iter().enumerate() {
            let windows: Vec<PresetWindow> = cell
                .windows()
                .iter()
                .filter_map(|tile| {
                    let window = tile.window()?;
                    let cwd = self.window_pid(window).and_then(|pid| std::fs::read_link(format!("/proc/{pid}/cwd")).ok()).and_then(|p| p.to_str().map(str::to_owned));
                    Some(PresetWindow { app_id: crate::state::window_app_id(window)?, title: crate::state::window_title(window), command: None, cwd })
                })
                .collect();
            if windows.is_empty() {
                continue;
            }
            // A shape only fits when every window in it is kept.
            let tiles = cell.tiles().filter(|_| windows.len() == cell.windows().len()).map(|t| t.shape());
            let active = cell.active_tile().min(windows.len() - 1);
            cells.push(PresetCell { at, active, tiles, windows });
        }
        Preset { version: VERSION, size: [rows, columns], cells }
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
        subline_config::file::write_atomic(&path, &preset.write()).map_err(|e| format!("{}: {e}", path.display()))?;
        tracing::info!(name, windows = preset.windows().count(), "preset saved");
        Ok(name)
    }

    /// Into `grid`, else the grid at hand if it has no windows, else a new grid; the grid it
    /// went to.
    fn preset_load(&mut self, name: &str, grid: Option<usize>) -> Result<usize, String> {
        let path = path(name)?;
        let text = std::fs::read_to_string(&path).map_err(|e| format!("{name}: {e}"))?;
        let preset = Preset::read(&text).map_err(|e| format!("{name}: {e}"))?;
        let empty = |s: &Self, g: usize| !s.grid_exists(g) || s.grids.get(g).windows().next().is_none();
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
        let commands = self.session.start_preset(&preset, grid, &self.grids, crate::session::command_for);
        tracing::info!(name, grid, windows = self.session.awaiting(), "preset");
        for command in commands {
            self.launch(&command, None);
        }
        self.session_await();
        self.relayout();
        Ok(grid)
    }
}
