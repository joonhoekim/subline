//! Shell actions and key bindings: a preset (`keys.preset`) with `[keys.bind]` laid over it.
//! `Mod` is Super, or Alt when nested in a desktop that keeps Super.

use smithay::input::keyboard::{Keysym, ModifiersState, xkb};

pub use subline_ipc::Action;

use subline_ipc::View;

use crate::state::Subline;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ModKey {
    Super,
    Alt,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Bound {
    Action(Action),
    Spawn(String),
    /// 1-based, as on the keys.
    Workspace(usize),
    /// A grid on the focused display, 1-based.
    Grid(usize),
    /// The focused window to a grid, 1-based.
    SendToGrid(usize),
    /// Esc in the overview: one level back towards the ribbon.
    OverviewBack,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Mods {
    main: bool,
    shift: bool,
    ctrl: bool,
    alt: bool,
}

#[derive(Debug, Clone)]
pub struct Binding {
    pub combo: String,
    pub action: String,
    pub bound: Bound,
    mods: Mods,
    key: Keysym,
}

const DEFAULT: &[(&str, &str)] = &[
    ("Mod+Alt+Left", "focus-column-left"),
    ("Mod+Alt+Right", "focus-column-right"),
    ("Mod+Alt+Up", "focus-workspace-up"),
    ("Mod+Alt+Down", "focus-workspace-down"),
    ("Mod+Alt+Shift+Left", "move-column-left"),
    ("Mod+Alt+Shift+Right", "move-column-right"),
    ("Mod+Alt+Shift+Up", "move-column-to-workspace-up"),
    ("Mod+Alt+Shift+Down", "move-column-to-workspace-down"),
    ("Mod+Ctrl+Left", "move-window-to-display-left"),
    ("Mod+Ctrl+Right", "move-window-to-display-right"),
    ("Mod+Ctrl+Up", "move-window-to-display-up"),
    ("Mod+Ctrl+Down", "move-window-to-display-down"),
    ("Mod+1", "grid:1"),
    ("Mod+2", "grid:2"),
    ("Mod+3", "grid:3"),
    ("Mod+4", "grid:4"),
    ("Mod+5", "grid:5"),
    ("Mod+6", "grid:6"),
    ("Mod+7", "grid:7"),
    ("Mod+8", "grid:8"),
    ("Mod+9", "grid:9"),
    ("Mod+Ctrl+1", "send-to-grid:1"),
    ("Mod+Ctrl+2", "send-to-grid:2"),
    ("Mod+Ctrl+3", "send-to-grid:3"),
    ("Mod+Ctrl+4", "send-to-grid:4"),
    ("Mod+Ctrl+5", "send-to-grid:5"),
    ("Mod+Ctrl+6", "send-to-grid:6"),
    ("Mod+Ctrl+7", "send-to-grid:7"),
    ("Mod+Ctrl+8", "send-to-grid:8"),
    ("Mod+Ctrl+9", "send-to-grid:9"),
    ("Mod+D", "toggle-dock"),
    ("Mod+H", "home"),
    ("Mod+Tab", "overview"),
    ("Mod+C", "control-center"),
    ("Mod+Q", "close-window"),
    ("Mod+R", "cycle-column-width"),
    ("Mod+Minus", "narrow-column"),
    ("Mod+Equal", "widen-column"),
    ("Mod+Shift+Equal", "widen-column"),
    ("Mod+KP_Subtract", "narrow-column"),
    ("Mod+KP_Add", "widen-column"),
    ("Mod+K", "toggle-keyboard"),
    ("Mod+Comma", "spawn:subline-settings"),
    ("Mod+F", "maximize-tile"),
    ("F11", "toggle-fullscreen"),
    ("Mod+Shift+S", "screenshot"),
    ("Mod+Escape", "power-menu"),
    ("Mod+P", "toggle-pip"),
    ("Alt+Tab", "cycle-windows"),
    ("Alt+Shift+Tab", "cycle-windows-back"),
];

/// The keymap the user's niri and Hyprland share: IJKL beside the arrows, Shift carries the window.
const IJKL: &[(&str, &str)] = &[
    ("Mod+J", "focus-column-left"),
    ("Mod+L", "focus-column-right"),
    ("Mod+I", "focus-workspace-up"),
    ("Mod+K", "focus-workspace-down"),
    ("Mod+Left", "focus-column-left"),
    ("Mod+Right", "focus-column-right"),
    ("Mod+Up", "focus-workspace-up"),
    ("Mod+Down", "focus-workspace-down"),
    ("Mod+Shift+J", "move-column-left"),
    ("Mod+Shift+L", "move-column-right"),
    ("Mod+Shift+I", "move-column-to-workspace-up"),
    ("Mod+Shift+K", "move-column-to-workspace-down"),
    ("Mod+Shift+Left", "move-column-left"),
    ("Mod+Shift+Right", "move-column-right"),
    ("Mod+Shift+Up", "move-column-to-workspace-up"),
    ("Mod+Shift+Down", "move-column-to-workspace-down"),
    ("Mod+Ctrl+J", "move-window-to-display-left"),
    ("Mod+Ctrl+L", "move-window-to-display-right"),
    ("Mod+Ctrl+I", "move-window-to-display-up"),
    ("Mod+Ctrl+K", "move-window-to-display-down"),
    ("Mod+Ctrl+Left", "move-window-to-display-left"),
    ("Mod+Ctrl+Right", "move-window-to-display-right"),
    ("Mod+Ctrl+Up", "move-window-to-display-up"),
    ("Mod+Ctrl+Down", "move-window-to-display-down"),
    ("Mod+1", "grid:1"),
    ("Mod+Ctrl+1", "send-to-grid:1"),
    ("Mod+2", "grid:2"),
    ("Mod+Ctrl+2", "send-to-grid:2"),
    ("Mod+3", "grid:3"),
    ("Mod+Ctrl+3", "send-to-grid:3"),
    ("Mod+4", "grid:4"),
    ("Mod+Ctrl+4", "send-to-grid:4"),
    ("Mod+5", "grid:5"),
    ("Mod+Ctrl+5", "send-to-grid:5"),
    ("Mod+6", "grid:6"),
    ("Mod+Ctrl+6", "send-to-grid:6"),
    ("Mod+7", "grid:7"),
    ("Mod+Ctrl+7", "send-to-grid:7"),
    ("Mod+8", "grid:8"),
    ("Mod+Ctrl+8", "send-to-grid:8"),
    ("Mod+9", "grid:9"),
    ("Mod+Ctrl+9", "send-to-grid:9"),
    ("Mod+Minus", "narrow-column"),
    ("Mod+Equal", "widen-column"),
    ("Mod+Shift+Equal", "widen-column"),
    ("Mod+KP_Subtract", "narrow-column"),
    ("Mod+KP_Add", "widen-column"),
    ("Mod+Return", "terminal"),
    ("Mod+E", "spawn:xdg-open ~"),
    ("Mod+H", "focus-default-workspace"),
    ("Mod+Space", "home"),
    ("Mod+D", "home"),
    ("Mod+O", "overview"),
    ("Mod+Q", "close-window"),
    ("Mod+N", "notifications"),
    ("Mod+C", "control-center"),
    ("Mod+Comma", "spawn:subline-settings"),
    ("Mod+F", "maximize-tile"),
    ("F11", "toggle-fullscreen"),
    ("Mod+Shift+S", "screenshot"),
    ("Mod+Escape", "power-menu"),
    ("Mod+P", "toggle-pip"),
    ("Alt+Tab", "cycle-windows"),
    ("Alt+Shift+Tab", "cycle-windows-back"),
];

fn parse_bound(text: &str) -> Option<Bound> {
    if let Some(command) = text.strip_prefix("spawn:") {
        return Some(Bound::Spawn(command.trim().to_owned()));
    }
    if let Some(n) = text.strip_prefix("workspace:") {
        return n.trim().parse().ok().filter(|&n| n >= 1).map(Bound::Workspace);
    }
    if let Some(n) = text.strip_prefix("grid:") {
        return n.trim().parse().ok().filter(|&n| n >= 1).map(Bound::Grid);
    }
    if let Some(n) = text.strip_prefix("send-to-grid:") {
        return n.trim().parse().ok().filter(|&n| n >= 1).map(Bound::SendToGrid);
    }
    serde_json::from_value(serde_json::Value::String(text.to_owned())).ok().map(Bound::Action)
}

fn parse_combo(text: &str) -> Option<(Mods, Keysym)> {
    let mut mods = Mods { main: false, shift: false, ctrl: false, alt: false };
    let mut parts: Vec<&str> = text.split('+').map(str::trim).collect();
    let key = parts.pop()?;
    for part in parts {
        match part.to_ascii_lowercase().as_str() {
            "mod" | "super" => mods.main = true,
            "shift" => mods.shift = true,
            "ctrl" | "control" => mods.ctrl = true,
            "alt" => mods.alt = true,
            _ => return None,
        }
    }
    let sym = xkb::keysym_from_name(key, xkb::KEYSYM_CASE_INSENSITIVE);
    (sym.raw() != 0).then(|| (mods, lower(Keysym::new(sym.raw()))))
}

/// Latin letters as lowercase keysyms: a binding names the key, Shift is a modifier of its own.
fn lower(sym: Keysym) -> Keysym {
    match sym.raw() {
        raw @ 0x41..=0x5a => Keysym::new(raw + 0x20),
        _ => sym,
    }
}

/// "none" unbinds a key; what cannot be read is reported.
pub fn bindings(preset: &str, user: &[(String, String)]) -> (Vec<Binding>, Vec<String>) {
    let base = if preset == "ijkl" { IJKL } else { DEFAULT };
    let mut out: Vec<Binding> = Vec::new();
    let mut warnings = Vec::new();
    let pairs = base.iter().map(|(c, a)| (c.to_string(), a.to_string())).chain(user.iter().cloned());
    for (combo, action) in pairs {
        let Some((mods, key)) = parse_combo(&combo) else {
            warnings.push(format!("키 조합 {combo}을 읽지 못했습니다"));
            continue;
        };
        out.retain(|b| (b.mods, b.key) != (mods, key));
        if action == "none" {
            continue;
        }
        match parse_bound(&action) {
            Some(bound) => out.push(Binding { combo, action, bound, mods, key }),
            None => warnings.push(format!("{combo}: 모르는 동작 {action}")),
        }
    }
    (out, warnings)
}

/// `sym` is the key's unshifted symbol. A binding without Mod (F11) takes its key from apps.
pub fn lookup<'a>(bindings: &'a [Binding], mod_key: ModKey, mods: &ModifiersState, sym: Keysym) -> Option<&'a Binding> {
    bindings.iter().find(|b| pressed_is(b.mods, b.key, mod_key, mods, sym))
}

fn pressed_is(want: Mods, key: Keysym, mod_key: ModKey, mods: &ModifiersState, sym: Keysym) -> bool {
    let (main, alt) = match mod_key {
        ModKey::Super => (mods.logo, mods.alt),
        // Nested, Alt stands in for Super; Super+Alt becomes plain Alt.
        ModKey::Alt => (mods.alt, false),
    };
    let pressed = Mods { main, shift: mods.shift, ctrl: mods.ctrl, alt };
    let want = if mod_key == ModKey::Alt { Mods { alt: false, ..want } } else { want };
    want == pressed && key == lower(sym)
}

/// Whether the key pressed is `combo` (a binding's form, `Mod+Ctrl+P`).
pub fn combo_pressed(combo: &str, mod_key: ModKey, mods: &ModifiersState, sym: Keysym) -> bool {
    parse_combo(combo).is_some_and(|(want, key)| pressed_is(want, key, mod_key, mods, sym))
}

/// Whether two combos are the same keys, however written.
pub fn same_combo(a: &str, b: &str) -> bool {
    matches!((parse_combo(a), parse_combo(b)), (Some(a), Some(b)) if a == b)
}

/// Whether one of the shell's bindings is on `combo`.
pub fn combo_bound(bindings: &[Binding], combo: &str) -> bool {
    parse_combo(combo).is_some_and(|keys| bindings.iter().any(|b| (b.mods, b.key) == keys))
}

/// An app's trigger in the XDG shortcuts form (`CTRL+SHIFT+a`, `LOGO+F1`) as a combo of the
/// shell's (`Mod+Ctrl+Shift+A`), if an app may have it: with Ctrl, Alt or Mod, or a function
/// key alone, and none of the system's (Ctrl+Alt+Backspace, Ctrl+Alt with a function key: a VT).
pub fn app_trigger(trigger: &str) -> Option<String> {
    let mut parts: Vec<&str> = trigger.split('+').map(str::trim).collect();
    let key = parts.pop().filter(|k| !k.is_empty())?;
    let mut mods = Mods { main: false, shift: false, ctrl: false, alt: false };
    for part in parts {
        match part.to_ascii_lowercase().as_str() {
            "logo" | "super" | "meta" | "mod" => mods.main = true,
            "ctrl" | "control" => mods.ctrl = true,
            "alt" => mods.alt = true,
            "shift" => mods.shift = true,
            "num" => {}
            _ => return None,
        }
    }
    let sym = xkb::keysym_from_name(key, xkb::KEYSYM_CASE_INSENSITIVE);
    if sym.raw() == 0 {
        return None;
    }
    let sym = lower(Keysym::new(sym.raw()));
    let function = (Keysym::F1.raw()..=Keysym::F24.raw()).contains(&sym.raw());
    let system = mods.ctrl && mods.alt && (function || sym == Keysym::BackSpace);
    if system || !(mods.main || mods.ctrl || mods.alt || function) {
        return None;
    }
    let mut name = xkb::keysym_get_name(sym);
    if name.chars().count() == 1 {
        name = name.to_uppercase();
    }
    let prefix: String = [(mods.main, "Mod+"), (mods.ctrl, "Ctrl+"), (mods.alt, "Alt+"), (mods.shift, "Shift+")].iter().filter(|(on, _)| *on).map(|(_, p)| *p).collect();
    Some(format!("{prefix}{name}"))
}

impl Subline {
    pub fn perform_bound(&mut self, bound: Bound) {
        match bound {
            Bound::Action(action) => self.perform(action),
            Bound::Spawn(command) => self.launch(&command, None),
            Bound::Workspace(n) => {
                if self.layout_mut().focus_workspace_at(n - 1) {
                    self.relayout();
                }
            }
            Bound::Grid(n) => self.show_grid(n - 1),
            Bound::SendToGrid(n) => self.send_to_grid(n - 1),
            Bound::OverviewBack => self.set_view(if self.desk().shell.whole && !self.overview_fits() { View::Overview } else { View::Ribbon }),
        }
    }

    pub fn perform(&mut self, action: Action) {
        tracing::debug!(?action, "perform");
        let changed = match action {
            Action::FocusColumnLeft => self.layout_mut().focus_column(-1),
            Action::FocusColumnRight => self.layout_mut().focus_column(1),
            Action::FocusWorkspaceUp => self.layout_mut().focus_workspace(-1),
            Action::FocusWorkspaceDown => self.layout_mut().focus_workspace(1),
            Action::FocusDefaultWorkspace => {
                let start = self.default_workspace();
                self.layout_mut().focus_workspace_at(start)
            }
            Action::MoveColumnLeft => self.layout_mut().move_column(-1),
            Action::MoveColumnRight => self.layout_mut().move_column(1),
            Action::MoveColumnToWorkspaceUp => self.layout_mut().move_column_to_workspace(-1),
            Action::MoveColumnToWorkspaceDown => self.layout_mut().move_column_to_workspace(1),
            Action::CycleColumnWidth => self.layout_mut().cycle_active_width(),
            Action::WidenColumn => self.layout_mut().resize_active(1),
            Action::NarrowColumn => self.layout_mut().resize_active(-1),
            Action::MoveWindowToDisplayLeft | Action::MoveWindowToDisplayRight | Action::MoveWindowToDisplayUp | Action::MoveWindowToDisplayDown => {
                let (dx, dy) = match action {
                    Action::MoveWindowToDisplayLeft => (-1, 0),
                    Action::MoveWindowToDisplayRight => (1, 0),
                    Action::MoveWindowToDisplayUp => (0, -1),
                    _ => (0, 1),
                };
                self.send_to_display(dx, dy);
                false
            }
            Action::MaximizeTile => {
                self.tiles_maximize();
                false
            }
            Action::ToggleFullscreen => {
                self.toggle_fullscreen();
                false
            }
            Action::TogglePip => {
                self.toggle_pip();
                false
            }
            Action::ToggleKeyboard => {
                self.osk_toggle_manual(false);
                false
            }
            Action::ToggleDock | Action::Home | Action::Overview | Action::ControlCenter | Action::Notifications | Action::PowerMenu => {
                self.shell_action(action);
                false
            }
            Action::Screenshot => {
                self.screenshot_soon();
                false
            }
            Action::Terminal => {
                if let Some(terminal) = crate::terminal::find() {
                    self.launch(&terminal.command(None), None);
                }
                false
            }
            Action::CloseWindow => {
                if let Some(window) = self.pip.keys.as_ref().or(self.layout().active_window()) {
                    window.toplevel().unwrap().send_close();
                }
                false
            }
            Action::Restart => {
                self.restart();
                false
            }
            Action::CycleWindows | Action::CycleWindowsBack => {
                self.cycle_windows(action == Action::CycleWindowsBack);
                false
            }
            Action::Lock => {
                self.power_event(subline_power::Event::Lock);
                false
            }
            Action::Suspend => {
                self.power_event(subline_power::Event::Suspend);
                false
            }
        };
        if changed {
            self.relayout();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn apps_triggers_read_as_the_shells_combos() {
        assert_eq!(app_trigger("CTRL+SHIFT+a").as_deref(), Some("Ctrl+Shift+A"));
        assert_eq!(app_trigger("LOGO+F1").as_deref(), Some("Mod+F1"));
        assert_eq!(app_trigger("F9").as_deref(), Some("F9"), "a function key alone");
        assert_eq!(app_trigger("Alt+Return").as_deref(), Some("Alt+Return"));
        assert_eq!(app_trigger("a"), None, "a letter alone is typing");
        assert_eq!(app_trigger("SHIFT+a"), None);
        assert_eq!(app_trigger("CTRL+ALT+BackSpace"), None, "the way out of the session");
        assert_eq!(app_trigger("CTRL+ALT+F2"), None, "a VT");
        assert_eq!(app_trigger("HYPER+a"), None);
        assert_eq!(app_trigger("CTRL+nokey"), None);
        assert!(same_combo("Ctrl+Shift+A", "shift+ctrl+a"));
        let (bindings, _) = bindings("default", &[]);
        assert!(combo_bound(&bindings, "Mod+Q"));
        assert!(!combo_bound(&bindings, "Ctrl+Alt+P"));
        let mods = ModifiersState { ctrl: true, shift: true, ..Default::default() };
        assert!(combo_pressed("Ctrl+Shift+A", ModKey::Super, &mods, Keysym::A));
        assert!(!combo_pressed("Ctrl+A", ModKey::Super, &mods, Keysym::a));
    }

    fn mods(logo: bool, alt: bool, shift: bool) -> ModifiersState {
        ModifiersState { logo, alt, shift, ..Default::default() }
    }

    fn find(b: &[Binding], mod_key: ModKey, m: ModifiersState, sym: Keysym) -> Option<Bound> {
        lookup(b, mod_key, &m, sym).map(|b| b.bound.clone())
    }

    #[test]
    fn default_preset_and_nested_alt() {
        let (b, warnings) = bindings("default", &[]);
        assert!(warnings.is_empty(), "{warnings:?}");
        let s = ModKey::Super;
        assert_eq!(find(&b, s, mods(true, true, false), Keysym::Left), Some(Bound::Action(Action::FocusColumnLeft)));
        assert_eq!(find(&b, s, mods(true, false, false), Keysym::Left), None);
        assert_eq!(find(&b, s, mods(true, false, false), Keysym::r), Some(Bound::Action(Action::CycleColumnWidth)));
        assert_eq!(find(&b, s, mods(false, true, false), Keysym::r), None);
        let a = ModKey::Alt;
        assert_eq!(find(&b, a, mods(false, true, false), Keysym::Down), Some(Bound::Action(Action::FocusWorkspaceDown)));
        assert_eq!(find(&b, s, mods(true, true, true), Keysym::Right), Some(Bound::Action(Action::MoveColumnRight)), "Shift carries the window");
        assert_eq!(find(&b, a, mods(false, true, true), Keysym::Up), Some(Bound::Action(Action::MoveColumnToWorkspaceUp)));
        assert_eq!(find(&b, a, mods(false, true, false), Keysym::q), Some(Bound::Action(Action::CloseWindow)));
        assert_eq!(find(&b, a, mods(false, false, false), Keysym::q), None);
        assert_eq!(find(&b, s, mods(true, false, false), Keysym::f), Some(Bound::Action(Action::MaximizeTile)));
        assert_eq!(find(&b, s, mods(false, false, false), Keysym::F11), Some(Bound::Action(Action::ToggleFullscreen)), "without Mod");
        assert_eq!(find(&b, a, mods(false, false, false), Keysym::F11), Some(Bound::Action(Action::ToggleFullscreen)));
        assert_eq!(find(&b, s, mods(true, false, false), Keysym::F11), None);
        assert_eq!(find(&b, a, mods(false, true, false), Keysym::F11), None);
        assert_eq!(find(&b, s, mods(false, false, false), Keysym::q), None, "letters go to the app");
        assert_eq!(find(&b, s, mods(true, false, false), Keysym::Escape), Some(Bound::Action(Action::PowerMenu)));
        assert_eq!(find(&b, a, mods(false, true, false), Keysym::Escape), Some(Bound::Action(Action::PowerMenu)), "nested: Alt+Esc");
        assert_eq!(find(&b, s, mods(false, false, false), Keysym::Escape), None, "Esc alone is the app's");
        assert_eq!(find(&b, s, mods(true, false, false), Keysym::p), Some(Bound::Action(Action::TogglePip)));
    }

    #[test]
    fn ijkl_preset_with_user_bindings_over_it() {
        let user = vec![
            ("Mod+Return".to_owned(), "spawn:foot".to_owned()),
            ("Mod+O".to_owned(), "none".to_owned()),
            ("Mod+Nope".to_owned(), "home".to_owned()),
            ("Mod+X".to_owned(), "fly".to_owned()),
        ];
        let (b, warnings) = bindings("ijkl", &user);
        assert_eq!(warnings.len(), 2, "{warnings:?}");
        let s = ModKey::Super;
        assert_eq!(find(&b, s, mods(true, false, false), Keysym::j), Some(Bound::Action(Action::FocusColumnLeft)));
        assert_eq!(find(&b, s, mods(true, false, true), Keysym::J), Some(Bound::Action(Action::MoveColumnLeft)));
        assert_eq!(find(&b, s, mods(true, false, false), Keysym::_3), Some(Bound::Grid(3)));
        assert_eq!(find(&b, s, ModifiersState { logo: true, ctrl: true, ..Default::default() }, Keysym::_3), Some(Bound::SendToGrid(3)));
        assert_eq!(find(&b, s, ModifiersState { logo: true, ctrl: true, ..Default::default() }, Keysym::j), Some(Bound::Action(Action::MoveWindowToDisplayLeft)));
        assert_eq!(find(&b, s, mods(true, false, false), Keysym::Return), Some(Bound::Spawn("foot".into())));
        assert_eq!(find(&b, s, mods(true, false, false), Keysym::o), None, "unbound by the user");
        assert_eq!(find(&b, s, mods(true, false, false), Keysym::minus), Some(Bound::Action(Action::NarrowColumn)));
        assert_eq!(find(&b, s, mods(true, false, true), Keysym::equal), Some(Bound::Action(Action::WidenColumn)), "Mod+Plus");
        assert_eq!(find(&b, s, mods(true, false, false), Keysym::u), None);
        assert_eq!(find(&b, s, mods(true, false, false), Keysym::f), Some(Bound::Action(Action::MaximizeTile)));
        assert_eq!(find(&b, s, mods(true, false, false), Keysym::h), Some(Bound::Action(Action::FocusDefaultWorkspace)));
        assert_eq!(find(&b, s, mods(true, false, false), Keysym::Escape), Some(Bound::Action(Action::PowerMenu)));
        assert_eq!(find(&b, s, mods(true, false, false), Keysym::p), Some(Bound::Action(Action::TogglePip)));
        let (b, _) = bindings("default", &[]);
        assert_eq!(find(&b, s, mods(true, false, false), Keysym::h), Some(Bound::Action(Action::Home)));
    }
}
