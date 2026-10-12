//! The settings file: read at start, read again whenever it changes, applied at once.

use std::{
    path::PathBuf,
    time::{Duration, SystemTime},
};

use smithay::reexports::calloop::{
    LoopHandle,
    timer::{TimeoutAction, Timer},
};
use subline_config::Settings;

use crate::{ribbon::Mode, state::Subline};

const POLL: Duration = Duration::from_secs(1);

pub fn path() -> PathBuf {
    let base = std::env::var_os("XDG_CONFIG_HOME").map(PathBuf::from).unwrap_or_else(|| {
        std::env::var_os("HOME").map(PathBuf::from).unwrap_or_default().join(".config")
    });
    base.join("subline/config.toml")
}

fn modified() -> Option<SystemTime> {
    std::fs::metadata(path()).and_then(|m| m.modified()).ok()
}

/// Edits the file as it is on disk now, so a change made by hand or by the settings app is kept.
/// Written whole and renamed into place (behind a symlink, if it is one): the watchers never
/// read half a file.
pub fn change(edit: impl FnOnce(&str) -> Result<String, String>) -> Result<(), String> {
    let path = std::fs::canonicalize(path()).unwrap_or_else(|_| path());
    let text = match std::fs::read_to_string(&path) {
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => String::new(),
        other => other.map_err(|e| e.to_string())?,
    };
    let text = edit(&text)?;
    let dir = path.parent().ok_or("no directory")?;
    std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    let temporary = dir.join(".config.toml.subline");
    std::fs::write(&temporary, text).map_err(|e| e.to_string())?;
    std::fs::rename(&temporary, &path).map_err(|e| e.to_string())
}

/// `subline config schema [--json] | check [file]`.
pub fn run(args: &[String]) -> Result<(), Box<dyn std::error::Error>> {
    match args.first().map(String::as_str) {
        Some("schema") if args.get(1).is_some_and(|a| a == "--json") => println!("{}", subline_config::schema_json()),
        Some("schema") => print!("{}", subline_config::schema_markdown()),
        Some("check") => {
            let file = args.get(1).map(PathBuf::from).unwrap_or_else(path);
            let (_, warnings) = Settings::parse(&std::fs::read_to_string(&file)?);
            for warning in &warnings {
                println!("{warning}");
            }
            if warnings.is_empty() {
                println!("{}: ok", file.display());
            }
        }
        _ => return Err("usage: subline config schema [--json] | check [file]".into()),
    }
    Ok(())
}

impl Subline {
    pub fn settings_watch(&mut self, handle: &LoopHandle<'static, Subline>) {
        self.settings_load(true);
        let mut seen = modified();
        let _ = handle.insert_source(Timer::from_duration(POLL), move |_, _, state| {
            let now = modified();
            if now != seen {
                seen = now;
                state.settings_load(false);
            }
            TimeoutAction::ToDuration(POLL)
        });
    }

    /// A change that leaves the settings as they are (the shell's own write) is not applied again.
    fn settings_load(&mut self, first: bool) {
        let (settings, warnings) = match std::fs::read_to_string(path()) {
            Ok(text) => Settings::parse(&text),
            Err(_) => (Settings::default(), Vec::new()),
        };
        if !first && settings == self.settings {
            return;
        }
        for warning in &warnings {
            tracing::warn!(path = %path().display(), "settings: {warning}");
        }
        tracing::info!(path = %path().display(), warnings = warnings.len(), "settings");
        self.settings = settings;
        self.settings_apply();
        if first && self.ribbon.kept() {
            for g in 0..self.grids.len() {
                let start = self.default_workspace_in(self.grid_ref(g).mode());
                self.grid_mut(g).focus_workspace_at(start);
            }
            self.relayout();
        }
    }

    /// The workspace a login opens, 0-based; in grid mode the middle cell.
    pub fn default_workspace(&self) -> usize {
        self.default_workspace_in(self.ribbon.mode())
    }

    pub fn default_workspace_in(&self, mode: Mode) -> usize {
        match mode {
            Mode::Grid { rows, columns } => rows / 2 * columns + columns / 2,
            Mode::Fixed(count) => (self.settings.number("workspaces.default").round() as usize).clamp(1, count) - 1,
            Mode::Dynamic => 0,
        }
    }

    /// Changes knobs here and in the file, as the settings app would.
    pub fn settings_set(&mut self, changes: &[(&'static str, subline_config::Value)]) {
        for &(key, value) in changes {
            self.settings.set(key, value);
        }
        let result = change(|text| changes.iter().try_fold(text.to_owned(), |text, &(key, value)| subline_config::edit(&text, key, Some(value))));
        if let Err(err) = result {
            tracing::warn!(%err, "settings: not saved");
        }
        self.settings_apply();
    }

    pub fn settings_apply(&mut self) {
        let s = &self.settings;
        let config = &mut self.recognizer.config;
        config.edge_mm = s.number("gesture.edge_mm");
        config.decision_window_us = (s.number("gesture.decision_window_ms") * 1000.0) as u64;
        config.move_threshold_mm = s.number("gesture.move_threshold_mm");
        config.pinch_threshold_mm = s.number("gesture.pinch_mm");
        config.spring_omega = s.number("gesture.spring_omega");
        config.dock_threshold_mm = s.number("gesture.dock_mm");
        config.home_mm = s.number("gesture.home_mm");
        config.edge_flick_mm_s = s.number("gesture.flick_mm_s");
        config.keyboard_edge_from = s.number("gesture.keyboard_edge_from");
        config.keyboard_mm = s.number("gesture.keyboard_mm");
        self.rotation.animate = self.rotation.can_animate && s.choice("display.rotation_animation") == "turn";
        if !self.keys.nested {
            self.keys.mod_key = if s.choice("keys.mod") == "alt" { crate::action::ModKey::Alt } else { crate::action::ModKey::Super };
        }
        let (bindings, warnings) = crate::action::bindings(s.choice("keys.preset"), &s.bindings);
        for warning in &warnings {
            tracing::warn!("settings: {warning}");
        }
        self.keys.bindings = bindings;
        for device in self.input_devices.clone() {
            self.input_device_configure(device);
        }
        // On the device; nested the host's scale holds, headless the command line's.
        if self.cursor.drawn && !self.headless {
            self.set_scale(self.settings.number("display.scale"));
        }
        let s = &self.settings;
        let (rate, delay) = (s.number("keyboard.repeat_rate") as i32, s.number("keyboard.repeat_delay_ms") as i32);
        self.keyboard().change_repeat_info(rate, delay);
        for g in 0..self.grids.len() {
            let mode = self.grid_mode(g);
            self.grid_mut(g).set_mode(mode);
        }
        for i in 0..self.screens.list.len() {
            self.with_screen(i, |s| s.shell_changed());
        }
        self.accent_tell();
        self.shell_changed();
        self.relayout();
    }

    /// How grid `grid`'s workspaces lie: in grid mode its own size, if it has one.
    pub fn grid_mode(&self, grid: usize) -> Mode {
        let s = &self.settings;
        match s.choice("workspaces.mode") {
            "fixed" => Mode::Fixed(s.number("workspaces.count").round() as usize),
            "grid" => {
                let (rows, columns) = s.grid_size(grid);
                Mode::Grid { rows, columns }
            }
            _ => Mode::Dynamic,
        }
    }

    pub fn input_device_added(&mut self, device: smithay::reexports::input::Device) {
        self.input_devices.push(device.clone());
        self.input_device_configure(device);
        self.keyboards_changed();
    }

    pub fn input_device_removed(&mut self, device: &smithay::reexports::input::Device) {
        self.input_devices.retain(|d| d != device);
        self.keyboards_changed();
    }

    /// The tablet's buttons (power, volume, the headset jack) are keyboards to libinput too; a
    /// keyboard to type on has letters.
    fn keyboards_changed(&mut self) {
        const KEY_A: u32 = 30;
        let attached = self.input_devices.iter().any(|d| {
            d.has_capability(smithay::reexports::input::DeviceCapability::Keyboard) && d.keyboard_has_key(KEY_A) == Ok(true)
        });
        if attached != self.keyboard_attached {
            tracing::info!(attached, "physical keyboard");
            self.keyboard_attached = attached;
            self.osk_keyboard_changed();
        }
    }

    fn input_device_configure(&self, mut device: smithay::reexports::input::Device) {
        let s = &self.settings;
        if device.config_accel_is_available() {
            let _ = device.config_accel_set_speed(s.number("pointer.speed"));
        }
        if device.config_scroll_has_natural_scroll() {
            let _ = device.config_scroll_set_natural_scroll_enabled(s.flag("pointer.natural_scroll"));
        }
        if device.config_tap_finger_count() > 0 {
            let _ = device.config_tap_set_enabled(s.flag("touchpad.tap"));
        }
    }

    /// The built-in panel's scale, and every surface on it told what it is. Monitors have
    /// theirs in the display arrangement.
    fn set_scale(&mut self, scale: f64) {
        if let Some(head) = self.outputs.heads.iter_mut().find(|h| h.builtin) {
            head.scale = scale;
        }
        let Some(i) = self.screens.list.iter().position(|s| s.builtin) else { return };
        let output = self.screens.list[i].output.clone();
        if (output.current_scale().fractional_scale() - scale).abs() < 1e-6 {
            return;
        }
        tracing::info!(scale, "output scale");
        output.change_current_state(None, None, Some(smithay::output::Scale::Fractional(scale)), None);
        let main = self.grid_of_screen(i);
        for window in self.grid_ref(main).windows().chain(&self.dialogs) {
            window.with_surfaces(|_, states| {
                smithay::wayland::fractional_scale::with_fractional_scale(states, |f| f.set_preferred_scale(scale));
            });
        }
        self.relayout();
    }
}
