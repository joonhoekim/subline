//! How each display is set up (on or off, mode, scale, rotation, place) and the arrangements
//! remembered for each set of monitors in `displays.toml`. A set seen before gets its
//! arrangement as soon as it is plugged in; a monitor new to the set goes right of the others.
//! The built-in panel's scale is `--scale`, else `display.scale`, else from its density, and
//! its rotation the sensor's.

use std::path::PathBuf;

use smithay::{
    output::{Mode, Output, Scale},
    reexports::calloop::timer::{TimeoutAction, Timer},
    utils::{Logical, Point, Transform},
};
use subline_config::{
    displays::{self as conf, Arrangement, Displays, ModeSpec},
    file::Watch,
};
use subline_ipc::{ModeInfo, OutputChange, OutputInfo};

use crate::{
    displays::{display_key, is_builtin},
    state::{State, Subline},
    transform::{of_transform, rotation_of, rotation_transform, to_transform},
};

/// How long a panel that made room takes to show it, before the display it was made for tries again.
const ROOM_SETTLES: std::time::Duration = std::time::Duration::from_millis(200);

/// A mode a display was given and has not yet shown a frame in, and the one it had before (none
/// if it came on).
#[derive(Debug, Clone, Copy)]
pub struct Proving {
    pub mode: Mode,
    pub before: Option<Mode>,
}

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
    /// Where it is plugged in, for monitors whose EDIDs are alike to the byte (the two screens
    /// of one monitor behind an MST hub): `mst-<port path>`.
    pub place: Option<String>,
}

impl Head {
    /// What it is known by when it comes back, its EDID and where an MST hub has it: as
    /// `displays::display_key`.
    pub fn id(&self) -> String {
        match &self.place {
            Some(place) => format!("{}|{}|{}|{place}", self.make, self.model, self.serial),
            None => format!("{}|{}|{}", self.make, self.model, self.serial),
        }
    }

    /// Among the monitors in `heads` with the same id, how many come before this one by
    /// connector name: which of the arrangement's entries for that id is its.
    fn twin_index<'a>(&self, heads: impl IntoIterator<Item = &'a Head>) -> usize {
        let id = self.id();
        heads
            .into_iter()
            .filter(|h| h.id() == id && h.name < self.name)
            .count()
    }

    pub fn preferred_mode(&self) -> Mode {
        self.modes[self.preferred]
    }

    fn mode_of(&self, spec: &ModeSpec) -> Option<Mode> {
        let list: Vec<(i32, i32, i32)> = self
            .modes
            .iter()
            .map(|m| (m.size.w, m.size.h, m.refresh))
            .collect();
        spec.pick(&list).map(|i| self.modes[i])
    }

    pub fn of_output(output: &Output, builtin: bool) -> Self {
        let p = output.physical_properties();
        let mode = output.current_mode().unwrap_or(Mode {
            size: (0, 0).into(),
            refresh: 60_000,
        });
        let base = format!("{}|{}|{}|", p.make, p.model, p.serial_number);
        let place = display_key(output).strip_prefix(&base).map(str::to_owned);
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
            place,
        }
    }
}

/// What a display is to be.
#[derive(Debug, Clone, PartialEq)]
pub struct HeadTarget {
    pub enabled: bool,
    pub mode: Mode,
    pub scale: f64,
    pub transform: Transform,
    /// Where it wants to be; without one, right of the others.
    pub position: Option<Point<i32, Logical>>,
    /// The display it shows instead, by name.
    pub mirror: Option<String>,
}

#[derive(Default)]
pub struct Outputs {
    pub heads: Vec<Head>,
    pub file: Displays,
    watch: Option<Watch>,
}

pub fn path() -> PathBuf {
    subline_config::file::displays_path()
}

fn read() -> Displays {
    let Ok(text) = std::fs::read_to_string(path()) else {
        return Displays::default();
    };
    let (displays, warnings) = Displays::parse(&text);
    for warning in &warnings {
        tracing::warn!(path = %path().display(), "displays: {warning}");
    }
    displays
}

fn write(displays: &Displays) -> Result<(), String> {
    subline_config::file::write_atomic(&path(), &displays.write()).map_err(|e| e.to_string())
}

/// Variable refresh on a display as the backend last made it: none where it cannot.
struct Vrr(std::sync::Mutex<Option<bool>>);

pub fn vrr_of(output: &Output) -> Option<bool> {
    output
        .user_data()
        .get::<Vrr>()
        .and_then(|v| *v.0.lock().unwrap_or_else(|e| e.into_inner()))
}

pub fn vrr_set(output: &Output, state: Option<bool>) {
    *output
        .user_data()
        .get_or_insert_threadsafe(|| Vrr(std::sync::Mutex::new(None)))
        .0
        .lock()
        .unwrap_or_else(|e| e.into_inner()) = state;
}

/// `head` as IPC shows it, off and in no place.
fn head_info(head: &Head, mode: Mode, scale: f64, transform: Transform) -> OutputInfo {
    OutputInfo {
        name: head.name.clone(),
        make: head.make.clone(),
        model: head.model.clone(),
        serial: head.serial.clone(),
        builtin: head.builtin,
        primary: false,
        mode: [mode.size.w, mode.size.h],
        refresh_mhz: mode.refresh,
        scale,
        transform: of_transform(transform).name().into(),
        logical: [0, 0, 0, 0],
        enabled: false,
        modes: modes_info(head),
        size_mm: [head.size_mm.0, head.size_mm.1],
        vrr: None,
        mirror: None,
    }
}

fn spec(mode: Mode) -> ModeSpec {
    ModeSpec {
        width: mode.size.w,
        height: mode.size.h,
        refresh_mhz: mode.refresh,
    }
}

impl Outputs {
    pub fn load() -> Self {
        Self {
            file: read(),
            watch: Some(Watch::new(path())),
            ..Default::default()
        }
    }
}

impl Subline {
    /// The built-in panel's scale, and every surface on it told what it is. Monitors have
    /// theirs in the display arrangement.
    pub fn set_scale(&mut self, scale: f64) {
        if let Some(head) = self.outputs.heads.iter_mut().find(|h| h.builtin) {
            head.scale = scale;
        }
        let Some(i) = self.displays.list.iter().position(|s| s.builtin) else {
            return;
        };
        let output = self.displays.list[i].output.clone();
        if (output.current_scale().fractional_scale() - scale).abs() < 1e-6 {
            return;
        }
        tracing::info!(scale, "output scale");
        output.change_current_state(
            None,
            None,
            Some(smithay::output::Scale::Fractional(scale)),
            None,
        );
        let main = self.grid_of_display(i);
        for window in self.grids.get(main).windows().chain(&self.dialogs) {
            window.with_surfaces(|_, states| {
                smithay::wayland::fractional_scale::with_fractional_scale(states, |f| {
                    f.set_preferred_scale(scale)
                });
            });
        }
        self.relayout();
    }

    /// A monitor connected; it is not shown until `outputs_plugged`.
    pub fn head_added(&mut self, head: Head) {
        tracing::info!(
            name = head.name,
            id = head.id(),
            modes = head.modes.len(),
            "display connected"
        );
        self.outputs.heads.retain(|h| h.name != head.name);
        let at = if head.builtin {
            0
        } else {
            self.outputs.heads.len()
        };
        self.outputs.heads.insert(at, head);
    }

    /// A connected monitor reported other modes (a USB-C link coming up fully, for one).
    pub fn head_modes_changed(&mut self, head: Head) {
        tracing::info!(
            name = head.name,
            modes = head.modes.len(),
            "display modes changed"
        );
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

    fn display_index(&self, name: &str) -> Option<usize> {
        self.displays
            .list
            .iter()
            .position(|s| s.output.name() == name)
    }

    /// The display a mirror shows, by name.
    fn mirror_source(&self, name: &str) -> Option<String> {
        self.displays
            .mirrors
            .iter()
            .find(|m| m.output.name() == name)
            .map(|m| m.source.name())
    }

    /// An output shown: a screen of its own, or a mirror of one of the screens with its own
    /// scale put aside; a mirror whose source is not shown gets a place of its own.
    fn show(&mut self, output: Output, head: &Head, target: &HeadTarget) {
        let source = target
            .mirror
            .as_ref()
            .and_then(|name| self.display_index(name))
            .map(|i| self.displays.list[i].output.clone());
        match source {
            Some(source) => {
                output.change_current_state(
                    None,
                    None,
                    Some(Scale::Fractional(target.scale)),
                    None,
                );
                self.add_mirror(output, source);
            }
            None => {
                let global = output.create_global::<Subline>(&self.display_handle);
                self.add_display(output, head.builtin, Some(global));
            }
        }
    }

    /// Each head's set-up as it is now: what is shown as shown, the rest as it would come on.
    fn outputs_current(&self) -> Vec<(Head, HeadTarget)> {
        self.outputs
            .heads
            .iter()
            .map(|h| {
                let mirror = self
                    .displays
                    .mirrors
                    .iter()
                    .find(|m| m.output.name() == h.name);
                let target = match (self.display_index(&h.name), mirror) {
                    (Some(i), _) => {
                        let s = &self.displays.list[i];
                        HeadTarget {
                            enabled: true,
                            mode: s.output.current_mode().unwrap_or(h.preferred_mode()),
                            scale: s.output.current_scale().fractional_scale(),
                            transform: s.output.current_transform(),
                            position: s.place,
                            mirror: None,
                        }
                    }
                    (None, Some(m)) => HeadTarget {
                        enabled: true,
                        mode: m.output.current_mode().unwrap_or(h.preferred_mode()),
                        scale: m.scale,
                        transform: m.output.current_transform(),
                        position: None,
                        mirror: Some(m.source.name()),
                    },
                    (None, None) => HeadTarget {
                        enabled: !h.off,
                        ..self.outputs_fresh(h)
                    },
                };
                (h.clone(), target)
            })
            .collect()
    }

    /// A monitor as it comes on in a set not seen before: as it was last set up anywhere,
    /// else its preferred mode at its own scale, right of the others.
    fn outputs_fresh(&self, h: &Head) -> HeadTarget {
        let last = self.outputs.file.latest(&h.id());
        let sensor = self.rotation_wanted().map(rotation_transform);
        let (scale, transform) = match h.builtin {
            true => (h.scale, sensor.unwrap_or(h.transform)),
            false => (
                last.and_then(|d| d.scale).unwrap_or(h.scale),
                last.and_then(|d| d.transform)
                    .map_or(Transform::Normal, to_transform),
            ),
        };
        HeadTarget {
            enabled: true,
            mode: last
                .and_then(|d| d.mode)
                .and_then(|m| h.mode_of(&m))
                .unwrap_or(h.preferred_mode()),
            scale,
            transform,
            position: None,
            mirror: None,
        }
    }

    /// The remembered arrangement of the monitors plugged in, if there is one; else they stay.
    fn outputs_targets(&self) -> Vec<(Head, HeadTarget)> {
        let current = self.outputs_current();
        let ids: Vec<String> = current.iter().map(|(h, _)| h.id()).collect();
        let arrangement = self.outputs.file.find(&ids);
        let heads: Vec<Head> = current.iter().map(|(h, _)| h.clone()).collect();
        // The lid opened over the panel it held off.
        let restore = self.input.switches.panel_held && !self.input.switches.lid_closed;
        let mut targets: Vec<(Head, HeadTarget)> = current
            .into_iter()
            .map(|(h, mut now)| {
                now.enabled |= restore && h.builtin;
                let Some(d) = arrangement.and_then(|a| a.get_nth(&h.id(), h.twin_index(&heads)))
                else {
                    return (h, now);
                };
                let mut t = now.clone();
                t.enabled = d.enabled;
                t.mode = d
                    .mode
                    .and_then(|m| h.mode_of(&m))
                    .unwrap_or(h.preferred_mode());
                if !h.builtin {
                    t.scale = d.scale.unwrap_or(h.scale);
                    t.transform = d.transform.map_or(Transform::Normal, to_transform);
                }
                t.position = d.position.map(Point::from);
                t.mirror = d
                    .mirror
                    .as_ref()
                    .and_then(|id| self.outputs.heads.iter().find(|m| m.id() == *id))
                    .map(|m| m.name.clone());
                (h, t)
            })
            .collect();
        for err in mirrors_check(&mut targets) {
            tracing::warn!(%err, "displays: not mirrored");
        }
        let panel = targets
            .iter()
            .find(|(h, _)| h.builtin)
            .map(|(h, _)| h.name.clone());
        let others_on = targets
            .iter()
            .any(|(h, t)| !h.builtin && t.enabled && (t.mirror.is_none() || t.mirror != panel));
        if self.input.switches.holds_panel(others_on) {
            for (_, t) in targets.iter_mut().filter(|(h, _)| h.builtin) {
                t.enabled = false;
            }
        }
        if !targets.iter().any(|(_, t)| t.enabled)
            && let Some((_, t)) = targets.first_mut()
        {
            t.enabled = true;
        }
        targets
    }
}

impl State {
    /// `displays.toml` read again if it changed; the settings' timer looks.
    pub fn outputs_poll(&mut self) {
        if self.outputs.watch.as_mut().is_some_and(Watch::changed) {
            let file = read();
            if file != self.outputs.file {
                tracing::info!(path = %path().display(), "displays");
                self.outputs.file = file;
                if let Err(err) = self.outputs_plugged() {
                    tracing::warn!(%err, "displays: not all applied");
                }
            }
        }
    }

    /// The set plugged in changed, or what is remembered for it: its arrangement applied if it
    /// has one, else the displays shown stay as they are and new ones come on.
    pub fn outputs_plugged(&mut self) -> Result<(), String> {
        let targets = self.outputs_targets();
        let held =
            self.input.switches.lid_closed && targets.iter().any(|(h, t)| h.builtin && !t.enabled);
        let result = self.outputs_apply(targets);
        self.input.switches.panel_held = held;
        result
    }

    /// Brings every display to its target. A mode that cannot be set falls back to the one it
    /// had, or for a display coming on to its preferred one; what failed is reported.
    fn outputs_apply(&mut self, targets: Vec<(Head, HeadTarget)>) -> Result<(), String> {
        let mut errors = Vec::new();
        let mut lowered = false;
        let shown = self.displays.list.len() + self.displays.mirrors.len();
        // Off, or to be shown the other way (a place of its own or a mirror, of which display):
        // the picture goes first; the connector stays driven unless it goes off.
        let mut kept = Vec::new();
        for (head, target) in &targets {
            let Some(output) = self.displays.named(&head.name) else {
                continue;
            };
            if target.enabled && self.mirror_source(&head.name) == target.mirror {
                continue;
            }
            if target.enabled {
                self.remove_output(&output, true);
                kept.push(output);
                continue;
            }
            match self.backend.disable(&head.name) {
                Ok(()) => {
                    tracing::info!(name = head.name, "display off");
                    self.remove_output(&output, true);
                }
                Err(err) => errors.push(format!("{}: {err}", head.name)),
            }
        }
        // Those already shown get their modes before others come on: a mode the others' would
        // squeeze (a panel going back to 4K) takes its display buffer first, and a monitor that
        // then finds too little makes room rather than coming on and being pushed off. One whose
        // compositor was remade has its CRTC dark until its first frame, which the kernel would
        // count as room: the others come on once it has shown one.
        let remade = self.outputs_modes(&targets, &mut lowered, &mut errors);
        // Those with a place first, so mirrors find what they show.
        for mirrors in [false, true] {
            let on: Vec<&(Head, HeadTarget)> = targets
                .iter()
                .filter(|(h, t)| {
                    t.enabled
                        && t.mirror.is_some() == mirrors
                        && self.displays.named(&h.name).is_none()
                })
                .collect();
            for (head, target) in on {
                if let Some(k) = kept.iter().position(|o| o.name() == head.name) {
                    let output = kept.remove(k);
                    self.show(output, head, target);
                    continue;
                }
                if remade {
                    self.outputs_retry_soon(&head.name, target.mode);
                    continue;
                }
                tracing::info!(name = head.name, mode = ?target.mode, scale = target.scale, mirror = target.mirror, "display on");
                let failed = errors.len();
                let output = self.outputs_enable(head, target, &mut errors);
                if output.is_none() && !head.builtin && self.outputs_make_room(&head.name) {
                    lowered = true;
                    errors.truncate(failed);
                    self.outputs_retry_soon(&head.name, target.mode);
                }
                match output {
                    Some(output) => {
                        let hardware = self.backend.color_hardware(&output);
                        self.color.set_hardware(&output, hardware);
                        self.show(output, head, target)
                    }
                    None => tracing::warn!(name = head.name, "display could not come on"),
                }
            }
        }
        self.outputs_modes(&targets, &mut lowered, &mut errors);
        for (head, _) in &targets {
            let shown = self.displays.named(&head.name).is_some();
            if let Some(h) = self.outputs.heads.iter_mut().find(|h| h.name == head.name) {
                h.off = !shown;
            }
        }

        for (head, target) in targets.iter().filter(|(_, t)| t.enabled) {
            if let Some(m) = self
                .displays
                .mirrors
                .iter_mut()
                .find(|m| m.output.name() == head.name)
            {
                m.scale = target.scale;
                if m.output.current_transform() != target.transform {
                    m.output
                        .change_current_state(None, Some(target.transform), None, None);
                }
                continue;
            }
            let Some(i) = self.display_index(&head.name) else {
                continue;
            };
            let output = self.displays.list[i].output.clone();
            self.displays.list[i].place = target.position;
            if (output.current_scale().fractional_scale() - target.scale).abs() > 1e-6 {
                tracing::info!(name = head.name, scale = target.scale, "display scale");
                output.change_current_state(
                    None,
                    None,
                    Some(Scale::Fractional(target.scale)),
                    None,
                );
                if head.builtin
                    && let Some(h) = self.outputs.heads.iter_mut().find(|h| h.name == head.name)
                {
                    h.scale = target.scale;
                }
            }
            if output.current_transform() != target.transform {
                match (head.builtin, rotation_of(target.transform)) {
                    (true, Some(rotation)) => self.apply_rotation(rotation),
                    (true, None) => {
                        errors.push(format!("{}: the built-in display only turns", head.name))
                    }
                    (false, _) => {
                        output.change_current_state(None, Some(target.transform), None, None)
                    }
                }
            }
        }
        // Windows are told their display's scale anew.
        self.displays.several = true;
        self.relayout();
        if self.displays.list.len() + self.displays.mirrors.len() < shown {
            self.backend.retile();
        }
        match errors.is_empty() {
            true => Ok(()),
            false => Err(errors.join("; ")),
        }
    }

    /// The displays shown take their targets' modes; a monitor short of room makes some. True if
    /// any was given a new one.
    fn outputs_modes(
        &mut self,
        targets: &[(Head, HeadTarget)],
        lowered: &mut bool,
        errors: &mut Vec<String>,
    ) -> bool {
        let mut remade = false;
        for (head, target) in targets.iter().filter(|(_, t)| t.enabled) {
            let Some(output) = self.displays.named(&head.name) else {
                continue;
            };
            let old = output.current_mode();
            if old == Some(target.mode) || head.builtin && *lowered {
                continue;
            }
            let mut result = self.backend.set_mode(&output, target.mode);
            remade |= result.is_ok();
            if result.is_err() && !head.builtin && self.outputs_make_room(&head.name) {
                *lowered = true;
                result = Ok(());
                self.outputs_retry_soon(&head.name, target.mode);
            }
            if let Err(err) = result {
                tracing::warn!(name = head.name, mode = ?target.mode, ?old, %err, "mode failed; the one before stays");
                errors.push(format!(
                    "{}: {}: {err}",
                    head.name,
                    spec(target.mode).text()
                ));
            }
        }
        remade
    }

    /// `head` on in `target`'s mode, or else its preferred one; what failed goes to `errors`.
    fn outputs_enable(
        &mut self,
        head: &Head,
        target: &HeadTarget,
        errors: &mut Vec<String>,
    ) -> Option<Output> {
        let err = match self.backend.enable(head, target) {
            Ok(output) => return Some(output),
            Err(err) => err,
        };
        let preferred = head.preferred_mode();
        tracing::warn!(name = head.name, mode = ?target.mode, %err, "mode failed; the preferred one instead");
        errors.push(format!(
            "{}: {}: {err}",
            head.name,
            spec(target.mode).text()
        ));
        if preferred == target.mode {
            return None;
        }
        self.backend
            .enable(
                head,
                &HeadTarget {
                    mode: preferred,
                    ..target.clone()
                },
            )
            .ok()
    }

    /// The built-in panel gives up display hardware for display `for_name`: first it draws in a
    /// leaner layout (X-tiled, then linear), then it steps down to its next smaller mode. i915
    /// gen9 parts one display buffer out by the pipes' widths, and beside a 4K monitor a 4K
    /// panel's compressed Y-tiled plane is left too little. False if it has nothing more to give.
    fn outputs_make_room(&mut self, for_name: &str) -> bool {
        let Some(panel) = self
            .outputs
            .heads
            .iter()
            .find(|h| h.builtin && h.name != for_name)
            .cloned()
        else {
            return false;
        };
        let Some(output) = self.displays.named(&panel.name) else {
            return false;
        };
        if self.backend.redo_lean(&output, None) {
            tracing::warn!(
                panel = panel.name,
                display = for_name,
                "displays: the panel draws leaner to make room"
            );
            return true;
        }
        let Some(now) = output.current_mode() else {
            return false;
        };
        let area = |m: &Mode| m.size.w as i64 * m.size.h as i64;
        let Some(smaller) = panel
            .modes
            .iter()
            .filter(|m| area(m) < area(&now))
            .max_by_key(|m| (area(m), m.refresh))
            .copied()
        else {
            return false;
        };
        match self.backend.set_mode(&output, smaller) {
            Ok(()) => {
                tracing::warn!(panel = panel.name, from = ?now.size, to = ?smaller.size, display = for_name, "displays: the panel steps down to make room");
                true
            }
            Err(err) => {
                tracing::warn!(panel = panel.name, %err, "displays: the panel could not step down");
                false
            }
        }
    }

    /// `output`'s first frame in the mode it was given failed: it goes back to the mode before,
    /// or off if it was coming on, and a monitor tries again with the panel stepped down.
    pub fn outputs_unfit(&mut self, output: &Output, proving: Proving) {
        let name = output.name();
        let Some(head) = self.head(&name).cloned() else {
            return;
        };
        if self.backend.redo_lean(output, Some(proving)) {
            return;
        }
        tracing::warn!(name, mode = ?proving.mode, before = ?proving.before, "display: its first frame failed; the mode does not fit");
        match proving.before {
            Some(before) => {
                if let Err(err) = self.backend.set_mode(output, before) {
                    tracing::warn!(name, %err, "display: nor the mode before");
                }
            }
            None => {
                if let Err(err) = self.backend.disable(&name) {
                    tracing::warn!(name, %err, "display: could not go off");
                }
                self.remove_output(output, true);
                if let Some(h) = self.outputs.heads.iter_mut().find(|h| h.name == name) {
                    h.off = true;
                }
                self.relayout();
            }
        }
        if !head.builtin && self.outputs_make_room(&name) {
            self.outputs_retry_soon(&name, proving.mode);
        }
    }

    /// Display `name` tries `mode` again once the panel that made room for it has shown a frame
    /// the new way: until then the kernel still counts the panel's old buffers, or none while
    /// its CRTC is being remade, and either misjudges the room.
    fn outputs_retry_soon(&mut self, name: &str, mode: Mode) {
        let name = name.to_owned();
        let _ = self.loop_handle.insert_source(
            Timer::from_duration(ROOM_SETTLES),
            move |_, _, state| {
                let mut targets = state.outputs_current();
                if let Some((_, t)) = targets.iter_mut().find(|(h, _)| h.name == name) {
                    t.enabled = true;
                    t.mode = mode;
                }
                match state.outputs_apply(targets) {
                    Ok(()) => state.outputs_remember(),
                    Err(err) => tracing::warn!(name, %err, "displays: not even with the room made"),
                }
                TimeoutAction::Drop
            },
        );
    }

    /// Changes asked for (IPC, wlr-output-management), applied together and then remembered for
    /// the monitors plugged in. A place given to one display holds the others where they are.
    pub fn outputs_set(&mut self, changes: &[OutputChange], test_only: bool) -> Result<(), String> {
        let mut targets = self.outputs_current();
        let placing = changes.iter().any(|c| c.position.is_some());
        if placing {
            for (h, t) in &mut targets {
                if let Some(i) = self.display_index(&h.name) {
                    t.position = Some(self.displays.list[i].output.current_location());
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
                let spec = ModeSpec::parse(text)
                    .ok_or_else(|| format!("bad mode {text}, want WxH or WxH@Hz"))?;
                t.mode = head
                    .mode_of(&spec)
                    .ok_or_else(|| format!("{} has no mode {text}", head.name))?;
            }
            if let Some(scale) = change.scale {
                let range = if head.builtin { 0.5..=3.0 } else { 0.5..=4.0 };
                if !range.contains(&scale) {
                    return Err(format!(
                        "{}: scale {scale} is not within {}–{}",
                        head.name,
                        range.start(),
                        range.end()
                    ));
                }
                t.scale = scale;
                if head.builtin {
                    knob = Some(scale);
                }
            }
            if let Some(text) = &change.transform {
                let transform =
                    conf::Transform::parse(text).ok_or_else(|| format!("bad transform {text}"))?;
                if head.builtin && rotation_of(to_transform(transform)).is_none() {
                    return Err(format!(
                        "{}: the built-in display only turns, it does not flip",
                        head.name
                    ));
                }
                t.transform = to_transform(transform);
            }
            if let Some([x, y]) = change.position {
                let limit = conf::arrange::LIMIT;
                if x.abs() > limit || y.abs() > limit {
                    return Err(format!(
                        "{}: position {x},{y} is beyond ±{limit}",
                        head.name
                    ));
                }
                t.position = Some((x, y).into());
            }
            match change.mirror.as_deref() {
                Some("") => t.mirror = None,
                Some(name) if !names.iter().any(|n| n == name) => {
                    return Err(format!("no display {name} to mirror"));
                }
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
}

impl Subline {
    /// Keeps the arrangement of the monitors plugged in now, as it is.
    pub fn outputs_remember(&mut self) {
        let before = self
            .outputs
            .file
            .find(&self.outputs.heads.iter().map(Head::id).collect::<Vec<_>>())
            .cloned();
        let mut heads = self.outputs.heads.clone();
        heads.sort_by(|a, b| a.name.cmp(&b.name));
        let displays = heads
            .iter()
            .map(|h| {
                let id = h.id();
                let nth = h.twin_index(&heads);
                if let Some(m) = self
                    .displays
                    .mirrors
                    .iter()
                    .find(|m| m.output.name() == h.name)
                {
                    let source = self
                        .head(&m.source.name())
                        .map_or_else(|| display_key(&m.source), Head::id);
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
                match self.display_index(&h.name) {
                    Some(i) => {
                        let o = &self.displays.list[i].output;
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
                        let was = before
                            .as_ref()
                            .and_then(|a| a.get_nth(&id, nth))
                            .cloned()
                            .unwrap_or_else(|| conf::Display::new(&id));
                        // Off under a closed lid is for now, not to be remembered.
                        let enabled = h.builtin && self.input.switches.panel_held && was.enabled;
                        conf::Display {
                            enabled,
                            mirror: None,
                            ..was
                        }
                    }
                }
            })
            .collect();
        self.outputs.file.remember(Arrangement { displays });
        match write(&self.outputs.file) {
            Ok(()) => {
                if let Some(watch) = &mut self.outputs.watch {
                    watch.seen_now();
                }
            }
            Err(err) => tracing::warn!(%err, path = %path().display(), "displays: not saved"),
        }
    }

    /// Every connected monitor for IPC and wlr-output-management, those shown first as they
    /// are listed.
    pub fn heads_info(&self) -> Vec<OutputInfo> {
        let mut out = Vec::new();
        for (i, s) in self.displays.list.iter().enumerate() {
            let o = &s.output;
            let (Some(mode), Some(view)) = (o.current_mode(), self.space.output_geometry(o)) else {
                continue;
            };
            let head = self
                .head(&o.name())
                .cloned()
                .unwrap_or_else(|| Head::of_output(o, s.builtin));
            let at = o.current_location();
            out.push(OutputInfo {
                name: o.name(),
                builtin: s.builtin,
                primary: i == 0,
                logical: [at.x, at.y, view.size.w, view.size.h],
                enabled: true,
                vrr: vrr_of(o),
                ..head_info(
                    &head,
                    mode,
                    o.current_scale().fractional_scale(),
                    o.current_transform(),
                )
            });
        }
        for m in &self.displays.mirrors {
            let o = &m.output;
            let Some(mode) = o.current_mode() else {
                continue;
            };
            let Some(logical) = out
                .iter()
                .find(|s| s.name == m.source.name())
                .map(|s| s.logical)
            else {
                continue;
            };
            let head = self
                .head(&o.name())
                .cloned()
                .unwrap_or_else(|| Head::of_output(o, false));
            out.push(OutputInfo {
                name: o.name(),
                logical,
                enabled: true,
                vrr: vrr_of(o),
                mirror: Some(m.source.name()),
                ..head_info(&head, mode, m.scale, o.current_transform())
            });
        }
        for h in self
            .outputs
            .heads
            .iter()
            .filter(|h| self.displays.named(&h.name).is_none())
        {
            let t = self.outputs_fresh(h);
            out.push(head_info(h, t.mode, t.scale, t.transform));
        }
        out
    }
}

/// Mirrors that cannot be are left out, each with why: a display mirrors one that is on with a
/// place of its own, not itself; the built-in panel does not mirror, as its touches would have
/// nowhere to go.
fn mirrors_check(targets: &mut [(Head, HeadTarget)]) -> Vec<String> {
    let placed: Vec<String> = targets
        .iter()
        .filter(|(_, t)| t.enabled && t.mirror.is_none())
        .map(|(h, _)| h.name.clone())
        .collect();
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
    head.modes
        .iter()
        .enumerate()
        .map(|(i, m)| ModeInfo {
            size: [m.size.w, m.size.h],
            refresh_mhz: m.refresh,
            preferred: i == head.preferred,
        })
        .collect()
}
