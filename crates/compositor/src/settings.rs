//! The settings file (원칙 6): read at start, read again whenever it changes, applied at once.

use std::{
    path::PathBuf,
    time::{Duration, SystemTime},
};

use smithay::reexports::calloop::{
    LoopHandle,
    timer::{TimeoutAction, Timer},
};
use subline_config::Settings;

use crate::state::Subline;

/// How often the file is checked for changes.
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
    /// Reads the settings now and again whenever the file changes.
    pub fn settings_watch(&mut self, handle: &LoopHandle<'static, Subline>) {
        self.settings_load();
        let mut seen = modified();
        let _ = handle.insert_source(Timer::from_duration(POLL), move |_, _, state| {
            let now = modified();
            if now != seen {
                seen = now;
                state.settings_load();
            }
            TimeoutAction::ToDuration(POLL)
        });
    }

    fn settings_load(&mut self) {
        let (settings, warnings) = match std::fs::read_to_string(path()) {
            Ok(text) => Settings::parse(&text),
            Err(_) => (Settings::default(), Vec::new()),
        };
        for warning in &warnings {
            tracing::warn!(path = %path().display(), "settings: {warning}");
        }
        tracing::info!(path = %path().display(), warnings = warnings.len(), "settings");
        self.settings = settings;
        self.settings_apply();
    }

    /// Puts the settings into effect.
    pub fn settings_apply(&mut self) {
        let s = &self.settings;
        let config = &mut self.recognizer.config;
        config.edge_mm = s.number("gesture.edge_mm");
        config.decision_window_us = (s.number("gesture.decision_window_ms") * 1000.0) as u64;
        config.move_threshold_mm = s.number("gesture.move_threshold_mm");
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
        let (rate, delay) = (s.number("keyboard.repeat_rate") as i32, s.number("keyboard.repeat_delay_ms") as i32);
        self.keyboard().change_repeat_info(rate, delay);
        self.relayout();
    }
}
