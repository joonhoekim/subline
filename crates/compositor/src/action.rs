use smithay::input::keyboard::{Keysym, ModifiersState};

pub use subline_ipc::Action;

use crate::state::Subline;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ModKey {
    Super,
    Alt,
}

pub fn shortcut(mod_key: ModKey, mods: &ModifiersState, sym: Keysym) -> Option<Action> {
    let (logo, alt) = match mod_key {
        ModKey::Super => (mods.logo, Some(mods.alt)),
        ModKey::Alt => (mods.alt && !mods.logo, None),
    };
    if !logo || mods.ctrl || mods.shift {
        return None;
    }
    match alt {
        Some(true) => arrow(sym),
        Some(false) => letter(sym),
        None => letter(sym).or_else(|| arrow(sym)),
    }
}

fn letter(sym: Keysym) -> Option<Action> {
    match sym {
        Keysym::q => Some(Action::CloseWindow),
        Keysym::r => Some(Action::CycleColumnWidth),
        Keysym::d => Some(Action::ToggleDock),
        Keysym::h => Some(Action::Home),
        Keysym::Tab => Some(Action::Overview),
        Keysym::c => Some(Action::ControlCenter),
        Keysym::k => Some(Action::ToggleKeyboard),
        _ => None,
    }
}

fn arrow(sym: Keysym) -> Option<Action> {
    match sym {
        Keysym::Left => Some(Action::FocusColumnLeft),
        Keysym::Right => Some(Action::FocusColumnRight),
        Keysym::Up => Some(Action::FocusWorkspaceUp),
        Keysym::Down => Some(Action::FocusWorkspaceDown),
        _ => None,
    }
}

impl Subline {
    pub fn perform(&mut self, action: Action) {
        tracing::debug!(?action, "perform");
        let changed = match action {
            Action::FocusColumnLeft => self.ribbon.focus_column(-1),
            Action::FocusColumnRight => self.ribbon.focus_column(1),
            Action::FocusWorkspaceUp => self.ribbon.focus_workspace(-1),
            Action::FocusWorkspaceDown => self.ribbon.focus_workspace(1),
            Action::CycleColumnWidth => self.ribbon.cycle_active_width(),
            Action::ToggleKeyboard => {
                self.osk_toggle_manual(false);
                false
            }
            Action::ToggleDock | Action::Home | Action::Overview | Action::ControlCenter => {
                self.shell_action(action);
                false
            }
            Action::CloseWindow => {
                if let Some(window) = self.ribbon.active_window() {
                    window.toplevel().unwrap().send_close();
                }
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

    fn mods(logo: bool, alt: bool) -> ModifiersState {
        ModifiersState { logo, alt, ..Default::default() }
    }

    #[test]
    fn super_alt_arrows_and_super_letters() {
        let s = ModKey::Super;
        assert_eq!(shortcut(s, &mods(true, true), Keysym::Left), Some(Action::FocusColumnLeft));
        assert_eq!(shortcut(s, &mods(true, false), Keysym::Left), None);
        assert_eq!(shortcut(s, &mods(true, false), Keysym::r), Some(Action::CycleColumnWidth));
        assert_eq!(shortcut(s, &mods(true, true), Keysym::r), None);
        assert_eq!(shortcut(s, &mods(false, true), Keysym::Left), None);
    }

    #[test]
    fn nested_alt_stands_in_for_super_alt() {
        let a = ModKey::Alt;
        assert_eq!(shortcut(a, &mods(false, true), Keysym::Down), Some(Action::FocusWorkspaceDown));
        assert_eq!(shortcut(a, &mods(false, true), Keysym::q), Some(Action::CloseWindow));
        assert_eq!(shortcut(a, &mods(true, true), Keysym::q), None);
        assert_eq!(shortcut(a, &mods(false, false), Keysym::q), None);
    }
}
