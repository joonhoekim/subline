//! Shell actions and key bindings: the built-in keymap with `[keys.bind]` laid over it.
//! `Mod` is Super, or Alt where `keys.mod` says so.

use smithay::input::keyboard::{Keysym, ModifiersState, xkb};
use subline_config::ModKey;

pub use subline_config::bind::Bound;
pub use subline_ipc::Action;

use crate::bsp::Dir;
use crate::state::Subline;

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

/// The keymap the user's niri and Hyprland share: IJKL beside the arrows, Shift carries the
/// window, Ctrl goes to the display that way.
const BUILT_IN: &[(&str, &str)] = &[
    ("Mod+J", "focus-left"),
    ("Mod+L", "focus-right"),
    ("Mod+I", "focus-up"),
    ("Mod+K", "focus-down"),
    ("Mod+Left", "focus-left"),
    ("Mod+Right", "focus-right"),
    ("Mod+Up", "focus-up"),
    ("Mod+Down", "focus-down"),
    ("Mod+Shift+J", "move-tile-left"),
    ("Mod+Shift+L", "move-tile-right"),
    ("Mod+Shift+I", "move-tile-up"),
    ("Mod+Shift+K", "move-tile-down"),
    ("Mod+Shift+Left", "move-tile-left"),
    ("Mod+Shift+Right", "move-tile-right"),
    ("Mod+Shift+Up", "move-tile-up"),
    ("Mod+Shift+Down", "move-tile-down"),
    ("Mod+Ctrl+J", "focus-display-left"),
    ("Mod+Ctrl+L", "focus-display-right"),
    ("Mod+Ctrl+I", "focus-display-up"),
    ("Mod+Ctrl+K", "focus-display-down"),
    ("Mod+Ctrl+Left", "focus-display-left"),
    ("Mod+Ctrl+Right", "focus-display-right"),
    ("Mod+Ctrl+Up", "focus-display-up"),
    ("Mod+Ctrl+Down", "focus-display-down"),
    ("Mod+Ctrl+Shift+J", "move-window-to-display-left"),
    ("Mod+Ctrl+Shift+L", "move-window-to-display-right"),
    ("Mod+Ctrl+Shift+I", "move-window-to-display-up"),
    ("Mod+Ctrl+Shift+K", "move-window-to-display-down"),
    ("Mod+Ctrl+Shift+Left", "move-window-to-display-left"),
    ("Mod+Ctrl+Shift+Right", "move-window-to-display-right"),
    ("Mod+Ctrl+Shift+Up", "move-window-to-display-up"),
    ("Mod+Ctrl+Shift+Down", "move-window-to-display-down"),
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
    ("Mod+Minus", "shrink-tile"),
    ("Mod+Equal", "grow-tile"),
    ("Mod+Shift+Equal", "grow-tile"),
    ("Mod+KP_Subtract", "shrink-tile"),
    ("Mod+KP_Add", "grow-tile"),
    ("Mod+Return", "terminal"),
    ("Mod+Shift+Return", "floating-terminal"),
    ("Mod+E", "spawn:xdg-open ~"),
    ("Mod+H", "focus-default-cell"),
    ("Mod+Space", "home"),
    ("Mod+Shift+Space", "toggle-floating"),
    ("Mod+Ctrl+Space", "next-language"),
    ("Mod+D", "toggle-dock"),
    ("Mod+O", "overview"),
    ("Mod+Tab", "overview-whole"),
    ("Mod+R", "cycle-split"),
    ("Mod+Shift+R", "cycle-tile-mode"),
    ("Mod+Q", "close-window"),
    ("Mod+N", "notifications"),
    ("Mod+C", "control-center"),
    ("Mod+Comma", "spawn:subline-settings"),
    ("Mod+F", "toggle-fullscreen"),
    ("Mod+Shift+F", "maximize-tile"),
    ("F11", "toggle-fullscreen"),
    ("Mod+Shift+S", "screenshot"),
    ("Mod+Shift+W", "screenshot-window"),
    ("Alt+Print", "screenshot-window"),
    ("Mod+Shift+C", "pick-color"),
    ("Print", "screenshot"),
    ("Mod+Escape", "power-menu"),
    ("Mod+V", "clipboard"),
    ("Mod+period", "symbols"),
    ("Mod+Shift+period", "hanja"),
    ("Alt+Tab", "cycle-windows"),
    ("Alt+Shift+Tab", "cycle-windows-back"),
    ("Mod+grave", "toggle-drawer"),
    ("Mod+Shift+grave", "send-to-drawer"),
    ("Mod+A", "edge-mode"),
];

/// What an edge zone bound to `text` does: the pull of the actions that have one (the overview's
/// zoom, the panels, the dock and home, the keyboard), anything else once when let go of far
/// enough in. Nothing for `none`; an error for what is no binding.
pub fn edge_binding(
    text: &str,
) -> Result<Option<(subline_gesture::EdgeAction, Option<Bound>)>, ()> {
    use subline_gesture::EdgeAction;
    if text.trim() == "none" {
        return Ok(None);
    }
    let bound = Bound::parse(text)
        .filter(|b| *b != Bound::Unbind)
        .ok_or(())?;
    Ok(Some(match bound {
        Bound::Action(Action::Overview) => (EdgeAction::Zoom, None),
        Bound::Action(Action::Notifications) => (EdgeAction::Notifications, None),
        Bound::Action(Action::ControlCenter) => (EdgeAction::ControlCenter, None),
        Bound::Action(Action::Home) => (EdgeAction::DockHome, None),
        Bound::Action(Action::ToggleKeyboard) => (EdgeAction::Keyboard, None),
        bound @ Bound::Drawer(_) => (EdgeAction::Drawer, Some(bound)),
        bound => (EdgeAction::Once, Some(bound)),
    }))
}

fn parse_combo(text: &str) -> Option<(Mods, Keysym)> {
    let combo = subline_config::Combo::parse(text)?;
    let sym = xkb::keysym_from_name(&combo.key, xkb::KEYSYM_CASE_INSENSITIVE);
    (sym.raw() != 0).then(|| {
        (
            Mods {
                main: combo.main,
                shift: combo.shift,
                ctrl: combo.ctrl,
                alt: combo.alt,
            },
            lower(Keysym::new(sym.raw())),
        )
    })
}

/// Latin letters as lowercase keysyms: a binding names the key, Shift is a modifier of its own.
fn lower(sym: Keysym) -> Keysym {
    match sym.raw() {
        raw @ 0x41..=0x5a => Keysym::new(raw + 0x20),
        _ => sym,
    }
}

/// "none" unbinds a key; what cannot be read is reported.
pub fn bindings(user: &[(String, String)]) -> (Vec<Binding>, Vec<String>) {
    let mut out: Vec<Binding> = Vec::new();
    let mut warnings = Vec::new();
    let pairs = BUILT_IN
        .iter()
        .map(|(c, a)| (c.to_string(), a.to_string()))
        .chain(user.iter().cloned());
    for (combo, action) in pairs {
        let Some((mods, key)) = parse_combo(&combo) else {
            warnings.push(format!("key combination {combo} not read"));
            continue;
        };
        out.retain(|b| (b.mods, b.key) != (mods, key));
        match Bound::parse(&action) {
            Some(Bound::Unbind) => {}
            Some(bound) => out.push(Binding {
                combo,
                action,
                bound,
                mods,
                key,
            }),
            None => warnings.push(format!("{combo}: unknown action {action}")),
        }
    }
    (out, warnings)
}

/// `sym` is the key's unshifted symbol. A binding without Mod (F11) takes its key from apps.
pub fn lookup<'a>(
    bindings: &'a [Binding],
    mod_key: ModKey,
    mods: &ModifiersState,
    sym: Keysym,
) -> Option<&'a Binding> {
    bindings
        .iter()
        .find(|b| pressed_is(b.mods, b.key, mod_key, mods, sym))
}

fn pressed_is(
    want: Mods,
    key: Keysym,
    mod_key: ModKey,
    mods: &ModifiersState,
    sym: Keysym,
) -> bool {
    let (main, alt) = match mod_key {
        ModKey::Super => (mods.logo, mods.alt),
        // Alt stands in for Super; Super+Alt becomes plain Alt.
        ModKey::Alt => (mods.alt, false),
    };
    let pressed = Mods {
        main,
        shift: mods.shift,
        ctrl: mods.ctrl,
        alt,
    };
    let want = if mod_key == ModKey::Alt {
        Mods { alt: false, ..want }
    } else {
        want
    };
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
    let mut mods = Mods {
        main: false,
        shift: false,
        ctrl: false,
        alt: false,
    };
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
    let prefix: String = [
        (mods.main, "Mod+"),
        (mods.ctrl, "Ctrl+"),
        (mods.alt, "Alt+"),
        (mods.shift, "Shift+"),
    ]
    .iter()
    .filter(|(on, _)| *on)
    .map(|(_, p)| *p)
    .collect();
    Some(format!("{prefix}{name}"))
}

impl Subline {
    pub fn perform_bound(&mut self, bound: Bound) {
        match bound {
            Bound::Action(action) => self.perform(action),
            Bound::Spawn(command) => {
                self.launch(&command, None);
            }
            Bound::Cell(at) => {
                if let Some(cell) = at.index(self.layout().grid())
                    && self.layout_mut().go_to_cell(cell)
                {
                    self.relayout();
                }
            }
            Bound::Grid(n) => self.show_grid(n - 1),
            Bound::SendToGrid(n) => self.send_to_grid(n - 1),
            Bound::Open(opens) => match self.opens_command(&opens) {
                Some(command) => {
                    self.launch(&command, None);
                }
                None => self.cue(crate::feedback::Cue::Refused),
            },
            bound @ (Bound::Drawer(_) | Bound::DrawerAt(_)) => {
                if let Some(drawer) = self.drawer_of_bound(&bound) {
                    self.drawer_toggle(drawer);
                }
            }
            Bound::Unbind => {}
        }
    }

    pub fn perform(&mut self, action: Action) {
        tracing::debug!(?action, "perform");
        // An empty drawer out has home in it.
        if action == Action::Home
            && let Some(i) = self.drawer_launcher()
        {
            self.home_search_in(i);
            return;
        }
        let changed = match action {
            Action::FocusLeft => self.focus_towards(Dir::Left),
            Action::FocusRight => self.focus_towards(Dir::Right),
            Action::FocusUp => self.focus_towards(Dir::Up),
            Action::FocusDown => self.focus_towards(Dir::Down),
            Action::FocusDefaultCell => {
                let start = self.start_cell();
                self.layout_mut().go_to_cell(start)
            }
            Action::MoveTileLeft => self.tiles_carry(|l| l.move_tile(Dir::Left)),
            Action::MoveTileRight => self.tiles_carry(|l| l.move_tile(Dir::Right)),
            Action::MoveTileUp => self.tiles_carry(|l| l.move_tile(Dir::Up)),
            Action::MoveTileDown => self.tiles_carry(|l| l.move_tile(Dir::Down)),
            Action::CycleSplit => self.layout_mut().cycle_share(),
            Action::GrowTile => self.layout_mut().resize_active(1),
            Action::ShrinkTile => self.layout_mut().resize_active(-1),
            Action::FocusDisplayLeft => {
                self.focus_display_towards(Dir::Left);
                false
            }
            Action::FocusDisplayRight => {
                self.focus_display_towards(Dir::Right);
                false
            }
            Action::FocusDisplayUp => {
                self.focus_display_towards(Dir::Up);
                false
            }
            Action::FocusDisplayDown => {
                self.focus_display_towards(Dir::Down);
                false
            }
            Action::MoveWindowToDisplayLeft => {
                self.send_to_display(Dir::Left);
                false
            }
            Action::MoveWindowToDisplayRight => {
                self.send_to_display(Dir::Right);
                false
            }
            Action::MoveWindowToDisplayUp => {
                self.send_to_display(Dir::Up);
                false
            }
            Action::MoveWindowToDisplayDown => {
                self.send_to_display(Dir::Down);
                false
            }
            Action::CycleTileMode => {
                self.tiles_cycle_mode();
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
            Action::ToggleFloating => {
                self.toggle_floating();
                false
            }
            Action::ToggleKeyboard => {
                self.osk_toggle_manual(false);
                false
            }
            Action::ToggleDock
            | Action::Home
            | Action::Overview
            | Action::OverviewWhole
            | Action::ControlCenter
            | Action::Notifications
            | Action::PowerMenu => {
                self.shell_action(action);
                false
            }
            Action::Screenshot => {
                self.capture_mode_toggle(subline_ipc::CaptureKind::Photo);
                false
            }
            Action::ScreenshotWindow => {
                self.screenshot_window_soon();
                false
            }
            Action::PickColor => {
                self.picker_toggle();
                false
            }
            Action::EdgeMode => {
                self.edge_mode_toggle();
                false
            }
            Action::Tutorial => {
                self.tour_toggle();
                false
            }
            Action::Terminal => {
                self.terminal_launch();
                false
            }
            Action::FloatingTerminal => {
                match self.open("terminal", Some(subline_ipc::Place::Floating)) {
                    Ok(id) => self.go_to_coming(id),
                    Err(_) => self.cue(crate::feedback::Cue::Refused),
                }
                false
            }
            Action::ToggleDrawer => {
                self.drawer_toggle_recent();
                false
            }
            Action::SendToDrawer => {
                self.drawer_put_or_take_out();
                false
            }
            Action::CloseWindow => {
                if self.pip.keys.is_none()
                    && let Some(i) = self.home_drawer_keys()
                {
                    self.drawer_close(i);
                } else if let Some(window) = self
                    .pip
                    .keys
                    .as_ref()
                    .or(self.drawers.keys.as_ref())
                    .or(self.layout().active_window())
                {
                    window.toplevel().unwrap().send_close();
                } else if let Some(crate::tile::Tile::Coming(id)) =
                    self.layout().active_tile().cloned()
                {
                    self.coming_remove(id, subline_ipc::LaunchOutcome::Closed);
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
            Action::Clipboard => {
                self.clipboard_toggle();
                false
            }
            Action::Symbols => {
                self.symbols_toggle();
                false
            }
            Action::NextLanguage => {
                self.languages_next();
                false
            }
            Action::Hanja => {
                self.hanja_toggle();
                false
            }
            Action::Suspend => {
                self.power_event(subline_power::Event::Suspend);
                false
            }
            Action::ToggleShaders => {
                self.shader_toggle();
                false
            }
            Action::LockHold => {
                self.lock_hold_set(!self.settings.flag("lock.hold"));
                false
            }
            Action::KeepAwake => {
                self.keep_awake_set(!self.settings.flag("power.keep_awake"));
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
    use subline_gesture::EdgeZone;

    use super::*;

    /// The site's `/try` and `/demo` pages play the shell from this: the keys, the defaults it reads and
    /// the tour. `SUBLINE_SITE_DATA=write` writes it.
    #[test]
    fn the_sites_shell_data_is_current() {
        use subline_i18n::{Lang, with_lang};
        const READ: &[&str] = &[
            "edges.",
            "gesture.",
            "grid.",
            "tiles.",
            "overview.",
            "shell.",
            "dock.",
            "gestures.",
            "moves.",
        ];
        let knobs = |lang| {
            let schema: serde_json::Value =
                serde_json::from_str(&with_lang(lang, subline_config::schema_json)).unwrap();
            schema["knobs"].as_array().unwrap().clone()
        };
        let (en, ko) = (knobs(Lang::En), knobs(Lang::Ko));
        let mut defaults = serde_json::Map::new();
        let mut titles = serde_json::Map::new();
        for (e, k) in en.iter().zip(&ko) {
            let key = e["key"].as_str().unwrap();
            if READ.iter().any(|p| key.starts_with(p)) {
                defaults.insert(key.into(), e["default"].clone());
                titles.insert(
                    key.into(),
                    serde_json::json!({ "en": e["title"], "ko": k["title"] }),
                );
            }
        }
        let mut actions = serde_json::Map::new();
        for action in Action::ALL {
            let label = |lang| with_lang(lang, || subline_config::Label::label(action));
            actions.insert(
                action.name().into(),
                serde_json::json!({ "en": label(Lang::En), "ko": label(Lang::Ko) }),
            );
        }
        let tour: toml::Value = toml::from_str(include_str!("../../tutorial/steps.toml")).unwrap();
        let data = serde_json::json!({
            "bindings": BUILT_IN,
            "defaults": defaults,
            "titles": titles,
            "actions": actions,
            "tour": tour,
        });
        let text = serde_json::to_string_pretty(&data).unwrap() + "\n";
        let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../../site/data/shell.json");
        if std::env::var("SUBLINE_SITE_DATA").as_deref() == Ok("write") {
            std::fs::create_dir_all(std::path::Path::new(path).parent().unwrap()).unwrap();
            std::fs::write(path, &text).unwrap();
        }
        assert!(
            std::fs::read_to_string(path).ok().as_deref() == Some(text.as_str()),
            "site/data/shell.json is behind the code: SUBLINE_SITE_DATA=write cargo test -p subline the_sites_shell_data"
        );
    }

    #[test]
    fn an_edge_zone_pulls_what_has_a_pull_and_does_the_rest_once() {
        use subline_gesture::EdgeAction;
        assert_eq!(edge_binding("none"), Ok(None));
        assert_eq!(edge_binding("overview"), Ok(Some((EdgeAction::Zoom, None))));
        assert_eq!(edge_binding("home"), Ok(Some((EdgeAction::DockHome, None))));
        assert_eq!(
            edge_binding("toggle-keyboard"),
            Ok(Some((EdgeAction::Keyboard, None)))
        );
        assert_eq!(
            edge_binding("toggle-fullscreen"),
            Ok(Some((
                EdgeAction::Once,
                Some(Bound::Action(Action::ToggleFullscreen))
            )))
        );
        assert_eq!(
            edge_binding("spawn:thunar ~"),
            Ok(Some((
                EdgeAction::Once,
                Some(Bound::Spawn("thunar ~".into()))
            )))
        );
        assert_eq!(
            edge_binding("drawer:spawn:nautilus"),
            Ok(Some((
                EdgeAction::Drawer,
                Some(Bound::Drawer(subline_config::bind::Opens::Spawn(
                    "nautilus".into()
                )))
            )))
        );
        assert_eq!(
            edge_binding("drawer:left.top"),
            Ok(Some((
                EdgeAction::Once,
                Some(Bound::DrawerAt(EdgeZone::LEFT_TOP))
            ))),
            "another zone's drawer is opened, not pulled"
        );
        assert_eq!(edge_binding("no-such-action"), Err(()));
    }

    #[test]
    fn apps_triggers_read_as_the_shells_combos() {
        assert_eq!(app_trigger("CTRL+SHIFT+a").as_deref(), Some("Ctrl+Shift+A"));
        assert_eq!(app_trigger("LOGO+F1").as_deref(), Some("Mod+F1"));
        assert_eq!(
            app_trigger("F9").as_deref(),
            Some("F9"),
            "a function key alone"
        );
        assert_eq!(app_trigger("Alt+Return").as_deref(), Some("Alt+Return"));
        assert_eq!(app_trigger("a"), None, "a letter alone is typing");
        assert_eq!(app_trigger("SHIFT+a"), None);
        assert_eq!(
            app_trigger("CTRL+ALT+BackSpace"),
            None,
            "the way out of the session"
        );
        assert_eq!(app_trigger("CTRL+ALT+F2"), None, "a VT");
        assert_eq!(app_trigger("HYPER+a"), None);
        assert_eq!(app_trigger("CTRL+nokey"), None);
        assert!(same_combo("Ctrl+Shift+A", "shift+ctrl+a"));
        let (bindings, _) = bindings(&[]);
        assert!(combo_bound(&bindings, "Mod+Q"));
        assert!(!combo_bound(&bindings, "Ctrl+Alt+P"));
        let mods = ModifiersState {
            ctrl: true,
            shift: true,
            ..Default::default()
        };
        assert!(combo_pressed(
            "Ctrl+Shift+A",
            ModKey::Super,
            &mods,
            Keysym::A
        ));
        assert!(!combo_pressed("Ctrl+A", ModKey::Super, &mods, Keysym::a));
    }

    fn mods(logo: bool, alt: bool, shift: bool) -> ModifiersState {
        ModifiersState {
            logo,
            alt,
            shift,
            ..Default::default()
        }
    }

    fn find(b: &[Binding], mod_key: ModKey, m: ModifiersState, sym: Keysym) -> Option<Bound> {
        lookup(b, mod_key, &m, sym).map(|b| b.bound.clone())
    }

    #[test]
    fn built_in_keys_and_alt_for_mod() {
        let (b, warnings) = bindings(&[]);
        assert!(warnings.is_empty(), "{warnings:?}");
        let s = ModKey::Super;
        assert_eq!(
            find(&b, s, mods(true, false, false), Keysym::Left),
            Some(Bound::Action(Action::FocusLeft))
        );
        assert_eq!(find(&b, s, mods(true, true, false), Keysym::Left), None);
        assert_eq!(
            find(&b, s, mods(true, false, false), Keysym::r),
            Some(Bound::Action(Action::CycleSplit))
        );
        assert_eq!(find(&b, s, mods(false, true, false), Keysym::r), None);
        assert_eq!(
            find(&b, s, mods(true, false, false), Keysym::d),
            Some(Bound::Action(Action::ToggleDock))
        );
        assert_eq!(
            find(&b, s, mods(true, false, false), Keysym::Tab),
            Some(Bound::Action(Action::OverviewWhole))
        );
        assert_eq!(
            find(&b, s, mods(true, false, false), Keysym::o),
            Some(Bound::Action(Action::Overview))
        );
        assert_eq!(
            find(&b, s, mods(true, false, false), Keysym::space),
            Some(Bound::Action(Action::Home))
        );
        assert_eq!(
            find(&b, s, mods(true, false, true), Keysym::space),
            Some(Bound::Action(Action::ToggleFloating))
        );
        let mut ctrl = mods(true, false, false);
        ctrl.ctrl = true;
        assert_eq!(
            find(&b, s, ctrl, Keysym::space),
            Some(Bound::Action(Action::NextLanguage))
        );
        assert_eq!(
            find(&b, s, mods(true, false, false), Keysym::Return),
            Some(Bound::Action(Action::Terminal))
        );
        assert_eq!(
            find(&b, s, mods(true, false, true), Keysym::Return),
            Some(Bound::Action(Action::FloatingTerminal))
        );
        let a = ModKey::Alt;
        assert_eq!(
            find(&b, a, mods(false, true, false), Keysym::Down),
            Some(Bound::Action(Action::FocusDown))
        );
        assert_eq!(
            find(&b, s, mods(true, false, true), Keysym::Right),
            Some(Bound::Action(Action::MoveTileRight)),
            "Shift carries the window"
        );
        assert_eq!(
            find(&b, a, mods(false, true, true), Keysym::Up),
            Some(Bound::Action(Action::MoveTileUp))
        );
        assert_eq!(
            find(&b, a, mods(false, true, false), Keysym::q),
            Some(Bound::Action(Action::CloseWindow))
        );
        assert_eq!(find(&b, a, mods(false, false, false), Keysym::q), None);
        assert_eq!(
            find(&b, s, mods(true, false, false), Keysym::f),
            Some(Bound::Action(Action::ToggleFullscreen)),
            "as F11"
        );
        assert_eq!(
            find(&b, s, mods(true, false, true), Keysym::F),
            Some(Bound::Action(Action::MaximizeTile))
        );
        assert_eq!(
            find(&b, s, mods(false, false, false), Keysym::F11),
            Some(Bound::Action(Action::ToggleFullscreen)),
            "without Mod"
        );
        assert_eq!(
            find(&b, a, mods(false, false, false), Keysym::F11),
            Some(Bound::Action(Action::ToggleFullscreen))
        );
        assert_eq!(find(&b, s, mods(true, false, false), Keysym::F11), None);
        assert_eq!(find(&b, a, mods(false, true, false), Keysym::F11), None);
        assert_eq!(
            find(&b, s, mods(false, false, false), Keysym::q),
            None,
            "letters go to the app"
        );
        assert_eq!(
            find(&b, s, mods(true, false, false), Keysym::Escape),
            Some(Bound::Action(Action::PowerMenu))
        );
        assert_eq!(
            find(&b, a, mods(false, true, false), Keysym::Escape),
            Some(Bound::Action(Action::PowerMenu)),
            "Mod is Alt: Alt+Esc"
        );
        assert_eq!(
            find(&b, s, mods(false, false, false), Keysym::Escape),
            None,
            "Esc alone is the app's"
        );
    }

    #[test]
    fn user_bindings_over_the_built_in_keys() {
        let user = vec![
            ("Mod+Return".to_owned(), "spawn:foot".to_owned()),
            ("Mod+O".to_owned(), "none".to_owned()),
            ("Mod+Nope".to_owned(), "home".to_owned()),
            ("Mod+X".to_owned(), "fly".to_owned()),
        ];
        let (b, warnings) = bindings(&user);
        assert_eq!(warnings.len(), 2, "{warnings:?}");
        let s = ModKey::Super;
        assert_eq!(
            find(&b, s, mods(true, false, false), Keysym::j),
            Some(Bound::Action(Action::FocusLeft))
        );
        assert_eq!(
            find(&b, s, mods(true, false, true), Keysym::J),
            Some(Bound::Action(Action::MoveTileLeft))
        );
        assert_eq!(
            find(&b, s, mods(true, false, false), Keysym::_3),
            Some(Bound::Grid(3))
        );
        assert_eq!(
            find(
                &b,
                s,
                ModifiersState {
                    logo: true,
                    ctrl: true,
                    ..Default::default()
                },
                Keysym::_3
            ),
            Some(Bound::SendToGrid(3))
        );
        assert_eq!(
            find(
                &b,
                s,
                ModifiersState {
                    logo: true,
                    ctrl: true,
                    ..Default::default()
                },
                Keysym::j
            ),
            Some(Bound::Action(Action::FocusDisplayLeft))
        );
        assert_eq!(
            find(
                &b,
                s,
                ModifiersState {
                    logo: true,
                    ctrl: true,
                    shift: true,
                    ..Default::default()
                },
                Keysym::J
            ),
            Some(Bound::Action(Action::MoveWindowToDisplayLeft))
        );
        assert_eq!(
            find(&b, s, mods(true, false, false), Keysym::Return),
            Some(Bound::Spawn("foot".into()))
        );
        assert_eq!(
            find(&b, s, mods(true, false, false), Keysym::o),
            None,
            "unbound by the user"
        );
        assert_eq!(
            find(&b, s, mods(true, false, false), Keysym::minus),
            Some(Bound::Action(Action::ShrinkTile))
        );
        assert_eq!(
            find(&b, s, mods(true, false, true), Keysym::equal),
            Some(Bound::Action(Action::GrowTile)),
            "Mod+Plus"
        );
        assert_eq!(find(&b, s, mods(true, false, false), Keysym::u), None);
        assert_eq!(
            find(&b, s, mods(true, false, false), Keysym::f),
            Some(Bound::Action(Action::ToggleFullscreen)),
            "as F11"
        );
        assert_eq!(
            find(&b, s, mods(true, false, true), Keysym::F),
            Some(Bound::Action(Action::MaximizeTile))
        );
        assert_eq!(
            find(&b, s, mods(true, false, false), Keysym::h),
            Some(Bound::Action(Action::FocusDefaultCell))
        );
        assert_eq!(
            find(&b, s, mods(true, false, false), Keysym::Escape),
            Some(Bound::Action(Action::PowerMenu))
        );
    }
}
