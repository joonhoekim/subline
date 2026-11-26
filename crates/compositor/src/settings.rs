//! The settings file: read at start, read again whenever it changes, applied at once.

use std::{path::PathBuf, time::Duration};

use smithay::reexports::calloop::{
    LoopHandle,
    timer::{TimeoutAction, Timer},
};
use subline_config::{Settings, file::Watch};

use crate::state::{State, Subline};

const POLL: Duration = Duration::from_secs(1);
/// With the screen off nothing shows a change sooner than it comes on.
const POLL_DARK: Duration = Duration::from_secs(10);

pub fn path() -> PathBuf {
    subline_config::file::config_path()
}

/// Edits the file as it is on disk now, so a change made by hand or by the settings app is kept.
pub fn change(edit: impl FnOnce(&str) -> Result<String, String>) -> Result<(), String> {
    let path = path();
    let text = subline_config::file::read_or_empty(&path).map_err(|e| e.to_string())?;
    let text = edit(&text)?;
    subline_config::file::write_atomic(&path, &text).map_err(|e| e.to_string())
}

/// `subline config schema [--json] | check [file]`.
pub fn run(args: &[String]) -> Result<(), Box<dyn std::error::Error>> {
    match args.first().map(String::as_str) {
        Some("schema") if args.get(1).is_some_and(|a| a == "--json") => {
            println!("{}", subline_config::schema_json())
        }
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

/// What `chosen` names for the setting `key`: `built_in` when it is one, else its file read
/// through `load`. One that cannot be read is told once, with what stays instead (`then`).
pub fn picked<T>(
    chosen: &mut subline_config::file::Chosen,
    key: &str,
    built_in: Option<T>,
    load: impl FnOnce(&std::path::Path) -> Result<T, String>,
    not_a_name: &str,
    then: &str,
) -> Option<T> {
    let name = chosen.name().to_owned();
    let own = built_in.is_none();
    let read = match built_in {
        Some(t) => Ok(t),
        None => chosen.read(load, not_a_name),
    };
    match chosen.settle(read) {
        Ok(t) => {
            if own {
                tracing::info!(name, "{key}: read");
            }
            Some(t)
        }
        Err(why) => {
            if let Some(why) = why {
                tracing::warn!(name, why, "{key}: {then}");
            }
            None
        }
    }
}

impl Subline {
    pub fn settings_watch(&mut self, handle: &LoopHandle<'static, State>) {
        self.settings_load(true);
        let mut watch = Watch::new(path());
        // Every file the shell follows, looked at in one wakeup.
        let _ = handle.insert_source(Timer::from_duration(POLL), move |_, _, state| {
            if watch.changed() {
                state.settings_load(false);
            }
            state.shader_poll();
            state.lock_style_poll();
            state.look_poll();
            state.osk_shape_poll();
            state.key_sounds_poll();
            state.osk_skin_poll();
            state.apps_poll();
            state.outputs_poll();
            TimeoutAction::ToDuration(if state.power.display_off {
                POLL_DARK
            } else {
                POLL
            })
        });
    }

    fn apps_poll(&mut self) {
        self.opens_forget();
        if self.home.apps_changed() {
            tracing::info!("apps changed");
            self.home.forget_apps();
            self.icons.forget_apps();
            self.layouts_changed();
            self.request_redraw();
        }
    }

    /// A change that leaves the settings as they are (the shell's own write) is not applied again.
    pub fn settings_load(&mut self, first: bool) {
        let (mut settings, warnings) = match std::fs::read_to_string(path()) {
            Ok(text) => Settings::parse(&text),
            Err(_) => (Settings::default(), Vec::new()),
        };
        settings.set_saving(self.settings.saving());
        if !first && settings == self.settings {
            return;
        }
        for warning in &warnings {
            tracing::warn!(path = %path().display(), "settings: {warning}");
        }
        tracing::info!(path = %path().display(), warnings = warnings.len(), "settings");
        self.settings_reads += 1;
        self.settings = settings;
        self.settings_apply();
        if first {
            for g in 0..self.grids.len() {
                let start = default_cell(self.grids.get(g).grid());
                self.grids.get_mut(g).go_to_cell(start);
            }
            self.relayout();
        }
    }

    /// The cell a login opens, 0-based: the middle one.
    pub fn start_cell(&self) -> usize {
        default_cell(self.layout().grid())
    }

    /// Changes knobs here and in the file, as the settings app would.
    pub fn settings_set(&mut self, changes: &[(&'static str, subline_config::Value)]) {
        for &(key, value) in changes {
            self.settings.set(key, value);
        }
        let result = change(|text| {
            changes
                .iter()
                .try_fold(text.to_owned(), |text, &(key, value)| {
                    subline_config::edit(&text, key, Some(value))
                })
        });
        if let Err(err) = result {
            tracing::warn!(%err, "settings: not saved");
        }
        self.settings_apply();
    }

    /// Edits the file as `change` does, and takes it in at once.
    pub fn settings_edit(&mut self, edit: impl FnOnce(&str) -> Result<String, String>) {
        if let Err(err) = change(edit) {
            tracing::warn!(%err, "settings: not saved");
        }
        self.settings_load(false);
    }

    pub fn settings_apply(&mut self) {
        let lang = subline_i18n::lang();
        subline_i18n::choose(self.settings.language());
        if subline_i18n::lang() != lang {
            self.home.forget_apps();
            self.layouts_changed();
        }
        self.power_settings();
        self.profile_follow();
        self.lock_style_choose();
        self.look_choose();
        self.osk_shape_choose();
        self.osk_style_choose();
        self.key_sounds_choose();
        self.osk_skin_choose();
        self.haptics.set_strengths(
            self.settings.number("haptics.strength"),
            self.settings.number("haptics.key_strength"),
        );
        self.providers
            .key_sounds_hold(self.osk.is_up() && self.settings.flag("keyboard.sound"));
        let s = &self.settings;
        let config = &mut self.recognizer.config;
        config.edge_mm = s.number("gesture.edge_mm");
        config.decision_window_us = (s.number("gesture.decision_window_ms") * 1000.0) as u64;
        config.move_threshold_mm = s.number("gesture.move_threshold_mm");
        config.pinch_threshold_mm = s.number("gesture.pinch_mm");
        config.spring_omega = s.number("gesture.spring_omega");
        config.projection_decel_s = s.number("gesture.projection_decel_s");
        config.commit_fraction = s.number("gesture.commit_fraction");
        config.commit_mm = s.number("gesture.commit_mm");
        subline_motion::set_damping(s.number("gesture.spring_damping"));
        config.dock_threshold_mm = s.number("gesture.dock_mm");
        config.bottom_overview = s.flag("gesture.bottom_overview");
        config.home_mm = s.number("gesture.home_mm");
        config.edge_flick_mm_s = s.number("gesture.flick_mm_s");
        for edge in [
            subline_gesture::Edge::Top,
            subline_gesture::Edge::Bottom,
            subline_gesture::Edge::Left,
            subline_gesture::Edge::Right,
        ] {
            let name = |zone| subline_gesture::EdgeZone { edge, zone }.name();
            let first = s.number(&format!("edges.{}_end", name(subline_gesture::Zone::First)));
            let last = s.number(&format!(
                "edges.{}_start",
                name(subline_gesture::Zone::Last)
            ));
            config.zones.0[edge as usize] = (first, last);
        }
        for zone in subline_gesture::EdgeZone::ALL {
            let (key, at) = (
                format!("edges.{}", zone.name()),
                (zone.edge as usize, zone.zone as usize),
            );
            let binding = crate::action::edge_binding(s.text(&key)).unwrap_or_else(|()| {
                tracing::warn!(
                    key,
                    value = s.text(&key),
                    "settings: no action of that name; the zone does nothing"
                );
                None
            });
            config.zone_actions[at.0][at.1] = binding.as_ref().map(|(action, _)| *action);
            self.edge_bounds[at.0][at.1] = binding.and_then(|(_, bound)| bound);
        }
        config.keyboard_mm = s.number("gesture.keyboard_mm");
        config.edges = s.flag("shell.edges");
        self.touchpad.pad.config.distance = s.number("touchpad.gesture_distance");
        self.rotation.animate = self.caps.turn && s.choice("display.rotation_animation") == "turn";
        self.keys.mod_key = if s.choice("keys.mod") == "alt" {
            crate::action::ModKey::Alt
        } else {
            crate::action::ModKey::Super
        };
        let (bindings, warnings) = crate::action::bindings(&s.bindings);
        for warning in &warnings {
            tracing::warn!("settings: {warning}");
        }
        self.keys.bindings = bindings;
        for device in self.input_devices.clone() {
            self.input_device_configure(device);
        }
        self.edge_continue_configure();
        self.rotation_follow_changed();
        // On the device; headless the command line's scale holds.
        if self.caps.drm {
            let panel = self.outputs.heads.iter().find(|h| h.builtin).map(|h| {
                (
                    (h.preferred_mode().size.w, h.preferred_mode().size.h),
                    h.size_mm,
                )
            });
            let scale = panel
                .and_then(|(px, mm)| self.builtin_scale(px, mm))
                .unwrap_or(self.settings.number("display.scale"));
            self.set_scale(scale);
        }
        let s = &self.settings;
        let (rate, delay) = (
            s.number("keyboard.repeat_rate") as i32,
            s.number("keyboard.repeat_delay_ms") as i32,
        );
        self.keyboard().change_repeat_info(rate, delay);
        self.keyboard_layout_apply();
        for g in 0..self.grids.len() {
            let (rows, columns) = self.settings.grid_size(g);
            self.grids.get_mut(g).set_grid(rows, columns);
        }
        for i in 0..self.displays.list.len() {
            self.with_display_at(i, |s| s.shell_changed());
        }
        self.accent_tell();
        self.look_share();
        self.access_apply();
        self.fonts_apply();
        if self.home.set_hidden(&self.settings.home_hidden)
            | self.home.set_categories(&self.settings.home_categories)
        {
            self.request_redraw();
        }
        self.color_configure();
        self.brightness_configure();
        self.shader_configure();
        self.input_method_sync_builtin();
        self.notes_follow();
        self.osk_aim();
        self.pip_pause_follow();
        self.shell_changed();
        self.relayout();
    }

    /// The built-in panel's scale: `--scale`, else `display.scale` if the file sets it, else from
    /// its density.
    pub fn builtin_scale(&self, px: (i32, i32), mm: (i32, i32)) -> Option<f64> {
        if let Some(scale) = self.scale_given {
            return Some(scale);
        }
        if self.settings.is_set("display.scale") {
            return Some(self.settings.number("display.scale"));
        }
        subline_config::displays::panel_scale(px, mm)
    }
}

/// The middle cell of a grid of `rows` by `columns`, 0-based.
pub fn default_cell((rows, columns): (usize, usize)) -> usize {
    rows / 2 * columns + columns / 2
}

#[cfg(test)]
mod tests {
    use subline_config::Settings;
    use subline_gesture::{Config, EdgeZone, PadConfig, Zone};

    #[test]
    fn the_recognizers_defaults_are_the_knobs_defaults() {
        let (s, c) = (Settings::default(), Config::default());
        let numbers = [
            ("gesture.edge_mm", s.number("gesture.edge_mm"), c.edge_mm),
            (
                "gesture.decision_window_ms",
                s.number("gesture.decision_window_ms") * 1000.0,
                c.decision_window_us as f64,
            ),
            (
                "gesture.move_threshold_mm",
                s.number("gesture.move_threshold_mm"),
                c.move_threshold_mm,
            ),
            (
                "gesture.pinch_mm",
                s.number("gesture.pinch_mm"),
                c.pinch_threshold_mm,
            ),
            (
                "gesture.spring_omega",
                s.number("gesture.spring_omega"),
                c.spring_omega,
            ),
            (
                "gesture.projection_decel_s",
                s.number("gesture.projection_decel_s"),
                c.projection_decel_s,
            ),
            (
                "gesture.commit_fraction",
                s.number("gesture.commit_fraction"),
                c.commit_fraction,
            ),
            (
                "gesture.commit_mm",
                s.number("gesture.commit_mm"),
                c.commit_mm,
            ),
            (
                "gesture.dock_mm",
                s.number("gesture.dock_mm"),
                c.dock_threshold_mm,
            ),
            ("gesture.home_mm", s.number("gesture.home_mm"), c.home_mm),
            (
                "gesture.flick_mm_s",
                s.number("gesture.flick_mm_s"),
                c.edge_flick_mm_s,
            ),
            (
                "gesture.keyboard_mm",
                s.number("gesture.keyboard_mm"),
                c.keyboard_mm,
            ),
            (
                "touchpad.gesture_distance",
                s.number("touchpad.gesture_distance"),
                PadConfig::default().distance,
            ),
        ];
        let mut differ: Vec<String> = numbers
            .iter()
            .filter(|(_, knob, field)| (knob - field).abs() > 1e-9)
            .map(|(key, knob, field)| format!("{key}: knob {knob}, recognizer {field}"))
            .collect();
        for (key, knob, field) in [
            (
                "gesture.bottom_overview",
                s.flag("gesture.bottom_overview"),
                c.bottom_overview,
            ),
            ("shell.edges", s.flag("shell.edges"), c.edges),
        ] {
            if knob != field {
                differ.push(format!("{key}: knob {knob}, recognizer {field}"));
            }
        }
        for zone in EdgeZone::ALL {
            let (first, last) = c.zones.0[zone.edge as usize];
            let bound = match zone.zone {
                Zone::First => Some((format!("edges.{}_end", zone.name()), first)),
                Zone::Last => Some((format!("edges.{}_start", zone.name()), last)),
                Zone::Center => None,
            };
            if let Some((key, field)) = bound
                && (s.number(&key) - field).abs() > 1e-9
            {
                differ.push(format!(
                    "{key}: knob {}, recognizer {field}",
                    s.number(&key)
                ));
            }
            let key = format!("edges.{}", zone.name());
            let knob =
                crate::action::edge_binding(s.text(&key)).map(|b| b.map(|(action, _)| action));
            if knob != Ok(c.action_of(zone)) {
                differ.push(format!(
                    "{key}: knob {:?} is {knob:?}, recognizer {:?}",
                    s.text(&key),
                    c.action_of(zone)
                ));
            }
        }
        assert!(differ.is_empty(), "{differ:#?}");
    }
}
