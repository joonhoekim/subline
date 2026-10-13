//! How each display is set up (on or off, mode, scale, rotation, place) and the arrangements
//! remembered for each set of monitors in `displays.toml`. A set seen before gets its
//! arrangement as soon as it is plugged in; a monitor new to the set goes right of the others.
//! The built-in panel's scale is `display.scale` and its rotation the sensor's.

use std::{
    path::PathBuf,
    time::{Duration, SystemTime},
};

use smithay::{
    output::{Mode, Output, Scale},
    reexports::calloop::{
        LoopHandle,
        timer::{TimeoutAction, Timer},
    },
    utils::{Logical, Point, Transform},
};
use subline_config::displays::{self as conf, Arrangement, Displays, ModeSpec};
use subline_ipc::{ModeInfo, OutputChange, OutputInfo};

use crate::{
    rotation::Rotation,
    screens::{is_builtin, screen_key},
    state::Subline,
};

const POLL: Duration = Duration::from_secs(1);

/// A connected monitor, shown or not.
#[derive(Debug, Clone)]
pub struct Head {
    pub name: String,
    pub make: String,
    pub model: String,
    pub serial: String,
    pub size_mm: (i32, i32),
    pub modes: Vec<Mode>,
    pub preferred: usize,
    pub builtin: bool,
    /// Its scale until one is chosen.
    pub scale: f64,
    /// Its rotation until one is chosen; the built-in panel's is the sensor's.
    pub transform: Transform,
    /// Turned off, not just connected yet.
    pub off: bool,
}

impl Head {
    /// What it is known by when it comes back: as `screens::screen_key`.
    pub fn id(&self) -> String {
        format!("{}|{}|{}", self.make, self.model, self.serial)
    }

    pub fn preferred_mode(&self) -> Mode {
        self.modes[self.preferred]
    }

    fn mode_of(&self, spec: &ModeSpec) -> Option<Mode> {
        let list: Vec<(i32, i32, i32)> = self.modes.iter().map(|m| (m.size.w, m.size.h, m.refresh)).collect();
        spec.pick(&list).map(|i| self.modes[i])
    }

    pub fn of_output(output: &Output, builtin: bool) -> Self {
        let p = output.physical_properties();
        let mode = output.current_mode().unwrap_or(Mode { size: (0, 0).into(), refresh: 60_000 });
        Self {
            name: output.name(),
            make: p.make,
            model: p.model,
            serial: p.serial_number,
            size_mm: (p.size.w, p.size.h),
            modes: vec![mode],
            preferred: 0,
            builtin: builtin || is_builtin(&output.name()),
            scale: output.current_scale().fractional_scale(),
            transform: output.current_transform(),
            off: false,
        }
    }
}

/// What a display is to be.
#[derive(Debug, Clone, PartialEq)]
pub struct Target {
    pub enabled: bool,
    pub mode: Mode,
    pub scale: f64,
    pub transform: Transform,
    /// Where it wants to be; without one, right of the others.
    pub position: Option<Point<i32, Logical>>,
    /// The display it shows instead, by name.
    pub mirror: Option<String>,
}

/// What only the backend can do.
pub trait Backend {
    /// Drives the head with this set-up: an output made for it, to be shown.
    fn enable(&mut self, state: &mut Subline, head: &Head, target: &Target) -> Result<Output, String>;
    /// Stops driving it, once its output is no longer shown.
    fn disable(&mut self, state: &mut Subline, name: &str);
    fn set_mode(&mut self, state: &mut Subline, output: &Output, mode: Mode) -> Result<(), String>;
}

#[derive(Default)]
pub struct Outputs {
    pub heads: Vec<Head>,
    pub file: Displays,
    pub backend: Option<Box<dyn Backend>>,
    seen: Option<SystemTime>,
    /// What wlr-output-management clients were last told.
    pub management: crate::output_management::OutputManagement,
}

pub fn path() -> PathBuf {
    crate::settings::path().with_file_name("displays.toml")
}

fn modified() -> Option<SystemTime> {
    std::fs::metadata(path()).and_then(|m| m.modified()).ok()
}

fn read() -> Displays {
    let Ok(text) = std::fs::read_to_string(path()) else { return Displays::default() };
    let (displays, warnings) = Displays::parse(&text);
    for warning in &warnings {
        tracing::warn!(path = %path().display(), "displays: {warning}");
    }
    displays
}

/// Written whole and renamed into place, so a watcher never reads half a file.
fn write(displays: &Displays) -> Result<(), String> {
    let path = std::fs::canonicalize(path()).unwrap_or_else(|_| path());
    let dir = path.parent().ok_or("no directory")?;
    std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    let temporary = dir.join(".displays.toml.subline");
    std::fs::write(&temporary, displays.write()).map_err(|e| e.to_string())?;
    std::fs::rename(&temporary, &path).map_err(|e| e.to_string())
}

pub fn to_transform(t: conf::Transform) -> Transform {
    match t {
        conf::Transform::Normal => Transform::Normal,
        conf::Transform::R90 => Transform::_90,
        conf::Transform::R180 => Transform::_180,
        conf::Transform::R270 => Transform::_270,
        conf::Transform::Flipped => Transform::Flipped,
        conf::Transform::Flipped90 => Transform::Flipped90,
        conf::Transform::Flipped180 => Transform::Flipped180,
        conf::Transform::Flipped270 => Transform::Flipped270,
    }
}

pub fn of_transform(t: Transform) -> conf::Transform {
    conf::Transform::ALL.into_iter().find(|c| to_transform(*c) == t).unwrap_or_default()
}

fn rotation_of(t: Transform) -> Option<Rotation> {
    [Rotation::Normal, Rotation::Rot90, Rotation::Rot180, Rotation::Rot270].into_iter().find(|r| r.output_transform() == t)
}

fn spec(mode: Mode) -> ModeSpec {
    ModeSpec { width: mode.size.w, height: mode.size.h, refresh_mhz: mode.refresh }
}

impl Outputs {
    pub fn load() -> Self {
        Self { file: read(), seen: modified(), ..Default::default() }
    }
}

impl Subline {
    /// The built-in panel's scale, and every surface on it told what it is. Monitors have
    /// theirs in the display arrangement.
    pub fn set_scale(&mut self, scale: f64) {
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

    pub fn outputs_watch(&mut self, handle: &LoopHandle<'static, Subline>) {
        let _ = handle.insert_source(Timer::from_duration(POLL), |_, _, state| {
            let now = modified();
            if now != state.outputs.seen {
                state.outputs.seen = now;
                let file = read();
                if file != state.outputs.file {
                    tracing::info!(path = %path().display(), "displays");
                    state.outputs.file = file;
                    if let Err(err) = state.outputs_plugged() {
                        tracing::warn!(%err, "displays: not all applied");
                    }
                }
            }
            TimeoutAction::ToDuration(POLL)
        });
    }

    /// A monitor connected; it is not shown until `outputs_plugged`.
    pub fn head_added(&mut self, head: Head) {
        tracing::info!(name = head.name, id = head.id(), modes = head.modes.len(), "display connected");
        self.outputs.heads.retain(|h| h.name != head.name);
        let at = if head.builtin { 0 } else { self.outputs.heads.len() };
        self.outputs.heads.insert(at, head);
    }

    /// A connected monitor reported other modes (a USB-C link coming up fully, for one).
    pub fn head_modes_changed(&mut self, head: Head) {
        tracing::info!(name = head.name, modes = head.modes.len(), "display modes changed");
        if let Some(h) = self.outputs.heads.iter_mut().find(|h| h.name == head.name) {
            h.modes = head.modes;
            h.preferred = head.preferred;
        }
    }

    /// A monitor disconnected; the backend has removed its screen already.
    pub fn head_removed(&mut self, name: &str) {
        self.outputs.heads.retain(|h| h.name != name);
    }

    fn head(&self, name: &str) -> Option<&Head> {
        self.outputs.heads.iter().find(|h| h.name == name)
    }

    fn screen_index(&self, name: &str) -> Option<usize> {
        self.screens.list.iter().position(|s| s.output.name() == name)
    }

    /// The display a mirror shows, by name.
    fn mirror_source(&self, name: &str) -> Option<String> {
        self.screens.mirrors.iter().find(|m| m.output.name() == name).map(|m| m.source.name())
    }

    /// An output shown: a screen of its own, or a mirror of one of the screens with its own
    /// scale put aside; a mirror whose source is not shown gets a place of its own.
    fn show(&mut self, output: Output, head: &Head, target: &Target) {
        let source = target.mirror.as_ref().and_then(|name| self.screen_index(name)).map(|i| self.screens.list[i].output.clone());
        match source {
            Some(source) => {
                output.change_current_state(None, None, Some(Scale::Fractional(target.scale)), None);
                self.add_mirror(output, source);
            }
            None => {
                let global = output.create_global::<Subline>(&self.display_handle);
                self.add_screen(output, head.builtin, Some(global));
            }
        }
    }

    /// The set plugged in changed, or what is remembered for it: its arrangement applied if it
    /// has one, else the displays shown stay as they are and new ones come on.
    pub fn outputs_plugged(&mut self) -> Result<(), String> {
        let targets = self.outputs_targets();
        self.outputs_apply(targets)
    }

    /// Each head's set-up as it is now: what is shown as shown, the rest as it would come on.
    fn outputs_current(&self) -> Vec<(Head, Target)> {
        self.outputs
            .heads
            .iter()
            .map(|h| {
                let mirror = self.screens.mirrors.iter().find(|m| m.output.name() == h.name);
                let target = match (self.screen_index(&h.name), mirror) {
                    (Some(i), _) => {
                        let s = &self.screens.list[i];
                        Target {
                            enabled: true,
                            mode: s.output.current_mode().unwrap_or(h.preferred_mode()),
                            scale: s.output.current_scale().fractional_scale(),
                            transform: s.output.current_transform(),
                            position: s.place,
                            mirror: None,
                        }
                    }
                    (None, Some(m)) => Target {
                        enabled: true,
                        mode: m.output.current_mode().unwrap_or(h.preferred_mode()),
                        scale: m.scale,
                        transform: m.output.current_transform(),
                        position: None,
                        mirror: Some(m.source.name()),
                    },
                    (None, None) => Target { enabled: !h.off, ..self.outputs_fresh(h) },
                };
                (h.clone(), target)
            })
            .collect()
    }

    /// A monitor as it comes on in a set not seen before: as it was last set up anywhere,
    /// else its preferred mode at its own scale, right of the others.
    fn outputs_fresh(&self, h: &Head) -> Target {
        let last = self.outputs.file.latest(&h.id());
        let sensor = self.rotation.sensor.filter(|_| !self.rotation.lock).map(|r| r.output_transform());
        let (scale, transform) = match h.builtin {
            true => (h.scale, sensor.unwrap_or(h.transform)),
            false => (last.and_then(|d| d.scale).unwrap_or(h.scale), last.and_then(|d| d.transform).map_or(Transform::Normal, to_transform)),
        };
        Target {
            enabled: true,
            mode: last.and_then(|d| d.mode).and_then(|m| h.mode_of(&m)).unwrap_or(h.preferred_mode()),
            scale,
            transform,
            position: None,
            mirror: None,
        }
    }

    /// The remembered arrangement of the monitors plugged in, if there is one; else they stay.
    fn outputs_targets(&self) -> Vec<(Head, Target)> {
        let current = self.outputs_current();
        let ids: Vec<String> = current.iter().map(|(h, _)| h.id()).collect();
        let arrangement = self.outputs.file.find(&ids);
        let mut targets: Vec<(Head, Target)> = current
            .into_iter()
            .map(|(h, now)| {
                let Some(d) = arrangement.and_then(|a| a.get(&h.id())) else { return (h, now) };
                let mut t = now.clone();
                t.enabled = d.enabled;
                t.mode = d.mode.and_then(|m| h.mode_of(&m)).unwrap_or(h.preferred_mode());
                if !h.builtin {
                    t.scale = d.scale.unwrap_or(h.scale);
                    t.transform = d.transform.map_or(Transform::Normal, to_transform);
                }
                t.position = d.position.map(Point::from);
                t.mirror = d.mirror.as_ref().and_then(|id| self.outputs.heads.iter().find(|m| m.id() == *id)).map(|m| m.name.clone());
                (h, t)
            })
            .collect();
        for err in mirrors_check(&mut targets) {
            tracing::warn!(%err, "displays: not mirrored");
        }
        if !targets.iter().any(|(_, t)| t.enabled)
            && let Some((_, t)) = targets.first_mut()
        {
            t.enabled = true;
        }
        targets
    }

    /// Brings every display to its target. A mode that cannot be set falls back to the one it
    /// had, or for a display coming on to its preferred one; what failed is reported.
    fn outputs_apply(&mut self, targets: Vec<(Head, Target)>) -> Result<(), String> {
        let mut errors = Vec::new();
        let mut backend = self.outputs.backend.take();
        // Off, or to be shown the other way (a place of its own or a mirror, of which display):
        // the picture goes first; the connector stays driven unless it goes off.
        let mut kept = Vec::new();
        for (head, target) in &targets {
            let Some(output) = self.screens.named(&head.name) else { continue };
            if target.enabled && self.mirror_source(&head.name) == target.mirror {
                continue;
            }
            if target.enabled {
                self.remove_output(&output, true);
                kept.push(output);
                continue;
            }
            match backend.as_mut() {
                Some(b) => {
                    tracing::info!(name = head.name, "display off");
                    self.remove_output(&output, true);
                    b.disable(self, &head.name);
                }
                None => errors.push(format!("{}: cannot be turned off here", head.name)),
            }
        }
        // Those with a place first, so mirrors find what they show.
        for mirrors in [false, true] {
            let on: Vec<&(Head, Target)> = targets.iter().filter(|(h, t)| t.enabled && t.mirror.is_some() == mirrors && self.screens.named(&h.name).is_none()).collect();
            for (head, target) in on {
                if let Some(k) = kept.iter().position(|o| o.name() == head.name) {
                    let output = kept.remove(k);
                    self.show(output, head, target);
                    continue;
                }
                let Some(b) = backend.as_mut() else {
                    errors.push(format!("{}: cannot be turned on here", head.name));
                    continue;
                };
                tracing::info!(name = head.name, mode = ?target.mode, scale = target.scale, mirror = target.mirror, "display on");
                let output = match b.enable(self, head, target) {
                    Ok(output) => Some(output),
                    Err(err) => {
                        let preferred = head.preferred_mode();
                        tracing::warn!(name = head.name, mode = ?target.mode, %err, "mode failed; the preferred one instead");
                        errors.push(format!("{}: {}: {err}", head.name, spec(target.mode).text()));
                        match preferred == target.mode {
                            true => None,
                            false => b.enable(self, head, &Target { mode: preferred, ..target.clone() }).ok(),
                        }
                    }
                };
                match output {
                    Some(output) => self.show(output, head, target),
                    None => tracing::warn!(name = head.name, "display could not come on"),
                }
            }
        }
        for (head, target) in targets.iter().filter(|(_, t)| t.enabled) {
            let Some(output) = self.screens.named(&head.name) else { continue };
            let old = output.current_mode();
            if old == Some(target.mode) {
                continue;
            }
            let result = match backend.as_mut() {
                Some(b) => b.set_mode(self, &output, target.mode),
                None => Err("modes cannot be changed here".into()),
            };
            if let Err(err) = result {
                tracing::warn!(name = head.name, mode = ?target.mode, ?old, %err, "mode failed; the one before stays");
                errors.push(format!("{}: {}: {err}", head.name, spec(target.mode).text()));
            }
        }
        self.outputs.backend = backend;
        for (head, _) in &targets {
            let shown = self.screens.named(&head.name).is_some();
            if let Some(h) = self.outputs.heads.iter_mut().find(|h| h.name == head.name) {
                h.off = !shown;
            }
        }

        for (head, target) in targets.iter().filter(|(_, t)| t.enabled) {
            if let Some(m) = self.screens.mirrors.iter_mut().find(|m| m.output.name() == head.name) {
                m.scale = target.scale;
                if m.output.current_transform() != target.transform {
                    m.output.change_current_state(None, Some(target.transform), None, None);
                }
                continue;
            }
            let Some(i) = self.screen_index(&head.name) else { continue };
            let output = self.screens.list[i].output.clone();
            self.screens.list[i].place = target.position;
            if (output.current_scale().fractional_scale() - target.scale).abs() > 1e-6 {
                tracing::info!(name = head.name, scale = target.scale, "display scale");
                output.change_current_state(None, None, Some(Scale::Fractional(target.scale)), None);
                if head.builtin
                    && let Some(h) = self.outputs.heads.iter_mut().find(|h| h.name == head.name)
                {
                    h.scale = target.scale;
                }
            }
            if output.current_transform() != target.transform {
                match (head.builtin, rotation_of(target.transform)) {
                    (true, Some(rotation)) => self.apply_rotation(rotation),
                    (true, None) => errors.push(format!("{}: the built-in display only turns", head.name)),
                    (false, _) => output.change_current_state(None, Some(target.transform), None, None),
                }
            }
        }
        // Windows are told their display's scale anew.
        self.screens.several = true;
        self.relayout();
        match errors.is_empty() {
            true => Ok(()),
            false => Err(errors.join("; ")),
        }
    }

    /// Changes asked for (IPC, wlr-output-management), applied together and then remembered for
    /// the monitors plugged in. A place given to one display holds the others where they are.
    pub fn outputs_set(&mut self, changes: &[OutputChange], test_only: bool) -> Result<(), String> {
        let mut targets = self.outputs_current();
        let placing = changes.iter().any(|c| c.position.is_some());
        if placing {
            for (h, t) in &mut targets {
                if let Some(i) = self.screen_index(&h.name) {
                    t.position = Some(self.screens.list[i].output.current_location());
                }
            }
        }
        let names: Vec<String> = targets.iter().map(|(h, _)| h.name.clone()).collect();
        let mut knob = None;
        for change in changes {
            let Some((head, t)) = targets.iter_mut().find(|(h, _)| h.name == change.name) else {
                return Err(format!("no display {}", change.name));
            };
            if let Some(on) = change.enabled {
                t.enabled = on;
            }
            if let Some(text) = &change.mode {
                let spec = ModeSpec::parse(text).ok_or_else(|| format!("bad mode {text}, want WxH or WxH@Hz"))?;
                t.mode = head.mode_of(&spec).ok_or_else(|| format!("{} has no mode {text}", head.name))?;
            }
            if let Some(scale) = change.scale {
                let range = if head.builtin { 1.0..=3.0 } else { 0.5..=4.0 };
                if !range.contains(&scale) {
                    return Err(format!("{}: scale {scale} is not within {}–{}", head.name, range.start(), range.end()));
                }
                t.scale = scale;
                if head.builtin {
                    knob = Some(scale);
                }
            }
            if let Some(text) = &change.transform {
                let transform = conf::Transform::parse(text).ok_or_else(|| format!("bad transform {text}"))?;
                if head.builtin && rotation_of(to_transform(transform)).is_none() {
                    return Err(format!("{}: the built-in display only turns, it does not flip", head.name));
                }
                t.transform = to_transform(transform);
            }
            if let Some([x, y]) = change.position {
                t.position = Some((x, y).into());
            }
            match change.mirror.as_deref() {
                Some("") => t.mirror = None,
                Some(name) if !names.iter().any(|n| n == name) => return Err(format!("no display {name} to mirror")),
                Some(name) => t.mirror = Some(name.to_owned()),
                None => {}
            }
        }
        if let Some(err) = mirrors_check(&mut targets).into_iter().next() {
            return Err(err);
        }
        if !targets.iter().any(|(_, t)| t.enabled) {
            return Err("at least one display stays on".into());
        }
        if test_only {
            return Ok(());
        }
        let result = self.outputs_apply(targets);
        if let Some(scale) = knob {
            self.settings_set(&[("display.scale", subline_config::Value::Number(scale))]);
        }
        if result.is_ok() {
            self.outputs_remember();
        }
        result
    }

    /// Keeps the arrangement of the monitors plugged in now, as it is.
    pub fn outputs_remember(&mut self) {
        let before = self.outputs.file.find(&self.outputs.heads.iter().map(Head::id).collect::<Vec<_>>()).cloned();
        let displays = self
            .outputs
            .heads
            .iter()
            .map(|h| {
                let id = h.id();
                if let Some(m) = self.screens.mirrors.iter().find(|m| m.output.name() == h.name) {
                    let source = self.head(&m.source.name()).map_or_else(|| screen_key(&m.source), Head::id);
                    return conf::Display {
                        id,
                        enabled: true,
                        mode: m.output.current_mode().map(spec),
                        scale: Some(m.scale),
                        transform: Some(of_transform(m.output.current_transform())),
                        position: None,
                        mirror: Some(source),
                    };
                }
                match self.screen_index(&h.name) {
                    Some(i) => {
                        let o = &self.screens.list[i].output;
                        conf::Display {
                            id,
                            enabled: true,
                            mode: o.current_mode().map(spec),
                            scale: (!h.builtin).then(|| o.current_scale().fractional_scale()),
                            transform: (!h.builtin).then(|| of_transform(o.current_transform())),
                            position: Some({
                                let at = o.current_location();
                                (at.x, at.y)
                            }),
                            mirror: None,
                        }
                    }
                    None => {
                        let was = before.as_ref().and_then(|a| a.get(&id)).cloned().unwrap_or_else(|| conf::Display::new(&id));
                        conf::Display { enabled: false, mirror: None, ..was }
                    }
                }
            })
            .collect();
        self.outputs.file.remember(Arrangement { displays });
        match write(&self.outputs.file) {
            Ok(()) => self.outputs.seen = modified(),
            Err(err) => tracing::warn!(%err, path = %path().display(), "displays: not saved"),
        }
    }

    /// Every connected monitor for IPC and wlr-output-management, those shown first as they
    /// are listed.
    pub fn heads_info(&self) -> Vec<OutputInfo> {
        let mut out = Vec::new();
        for (i, s) in self.screens.list.iter().enumerate() {
            let o = &s.output;
            let (Some(mode), Some(view)) = (o.current_mode(), self.space.output_geometry(o)) else { continue };
            let head = self.head(&o.name()).cloned().unwrap_or_else(|| Head::of_output(o, s.builtin));
            let at = o.current_location();
            out.push(OutputInfo {
                name: o.name(),
                make: head.make.clone(),
                model: head.model.clone(),
                serial: head.serial.clone(),
                builtin: s.builtin,
                primary: i == 0,
                mode: [mode.size.w, mode.size.h],
                refresh_mhz: mode.refresh,
                scale: o.current_scale().fractional_scale(),
                transform: of_transform(o.current_transform()).name().into(),
                logical: [at.x, at.y, view.size.w, view.size.h],
                enabled: true,
                modes: modes_info(&head),
                size_mm: [head.size_mm.0, head.size_mm.1],
                mirror: None,
            });
        }
        for m in &self.screens.mirrors {
            let o = &m.output;
            let Some(mode) = o.current_mode() else { continue };
            let Some(logical) = out.iter().find(|s| s.name == m.source.name()).map(|s| s.logical) else { continue };
            let head = self.head(&o.name()).cloned().unwrap_or_else(|| Head::of_output(o, false));
            out.push(OutputInfo {
                name: o.name(),
                make: head.make.clone(),
                model: head.model.clone(),
                serial: head.serial.clone(),
                builtin: head.builtin,
                primary: false,
                mode: [mode.size.w, mode.size.h],
                refresh_mhz: mode.refresh,
                scale: m.scale,
                transform: of_transform(o.current_transform()).name().into(),
                logical,
                enabled: true,
                modes: modes_info(&head),
                size_mm: [head.size_mm.0, head.size_mm.1],
                mirror: Some(m.source.name()),
            });
        }
        for h in self.outputs.heads.iter().filter(|h| self.screens.named(&h.name).is_none()) {
            let t = self.outputs_fresh(h);
            out.push(OutputInfo {
                name: h.name.clone(),
                make: h.make.clone(),
                model: h.model.clone(),
                serial: h.serial.clone(),
                builtin: h.builtin,
                primary: false,
                mode: [t.mode.size.w, t.mode.size.h],
                refresh_mhz: t.mode.refresh,
                scale: t.scale,
                transform: of_transform(t.transform).name().into(),
                logical: [0, 0, 0, 0],
                enabled: false,
                modes: modes_info(h),
                size_mm: [h.size_mm.0, h.size_mm.1],
                mirror: None,
            });
        }
        out
    }
}

/// Mirrors that cannot be are left out, each with why: a display mirrors one that is on with a
/// place of its own, not itself; the built-in panel does not mirror, as its touches would have
/// nowhere to go.
fn mirrors_check(targets: &mut [(Head, Target)]) -> Vec<String> {
    let placed: Vec<String> = targets.iter().filter(|(_, t)| t.enabled && t.mirror.is_none()).map(|(h, _)| h.name.clone()).collect();
    let mut errors = Vec::new();
    for (h, t) in targets.iter_mut() {
        let Some(source) = &t.mirror else { continue };
        let why = if !t.enabled {
            None
        } else if h.builtin {
            Some(format!("{}: the built-in display does not mirror", h.name))
        } else if *source == h.name {
            Some(format!("{}: a display does not mirror itself", h.name))
        } else if !placed.contains(source) {
            Some(format!("{}: {source} is not on, or mirrors too", h.name))
        } else {
            continue;
        };
        errors.extend(why);
        t.mirror = None;
    }
    errors
}

fn modes_info(head: &Head) -> Vec<ModeInfo> {
    head.modes.iter().enumerate().map(|(i, m)| ModeInfo { size: [m.size.w, m.size.h], refresh_mhz: m.refresh, preferred: i == head.preferred }).collect()
}
