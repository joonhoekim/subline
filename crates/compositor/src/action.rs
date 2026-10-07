use smithay::input::keyboard::{Keysym, ModifiersState};

use crate::state::Subline;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Action {
    FocusColumnLeft,
    FocusColumnRight,
    FocusWorkspaceUp,
    FocusWorkspaceDown,
    CycleColumnWidth,
    CloseWindow,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ModKey {
    Super,
    Alt,
}

impl Action {
    pub fn from_shortcut(mod_key: ModKey, mods: &ModifiersState, sym: Keysym) -> Option<Self> {
        let (logo, alt) = match mod_key {
            ModKey::Super => (mods.logo, Some(mods.alt)),
            ModKey::Alt => (mods.alt && !mods.logo, None),
        };
        if !logo || mods.ctrl || mods.shift {
            return None;
        }
        match alt {
            Some(true) => Self::arrow(sym),
            Some(false) => Self::letter(sym),
            None => Self::letter(sym).or_else(|| Self::arrow(sym)),
        }
    }

    fn letter(sym: Keysym) -> Option<Self> {
        match sym {
            Keysym::q => Some(Self::CloseWindow),
            Keysym::r => Some(Self::CycleColumnWidth),
            _ => None,
        }
    }

    fn arrow(sym: Keysym) -> Option<Self> {
        match sym {
            Keysym::Left => Some(Self::FocusColumnLeft),
            Keysym::Right => Some(Self::FocusColumnRight),
            Keysym::Up => Some(Self::FocusWorkspaceUp),
            Keysym::Down => Some(Self::FocusWorkspaceDown),
            _ => None,
        }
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
        assert_eq!(Action::from_shortcut(s, &mods(true, true), Keysym::Left), Some(Action::FocusColumnLeft));
        assert_eq!(Action::from_shortcut(s, &mods(true, false), Keysym::Left), None);
        assert_eq!(Action::from_shortcut(s, &mods(true, false), Keysym::r), Some(Action::CycleColumnWidth));
        assert_eq!(Action::from_shortcut(s, &mods(true, true), Keysym::r), None);
        assert_eq!(Action::from_shortcut(s, &mods(false, true), Keysym::Left), None);
    }

    #[test]
    fn nested_alt_stands_in_for_super_alt() {
        let a = ModKey::Alt;
        assert_eq!(Action::from_shortcut(a, &mods(false, true), Keysym::Down), Some(Action::FocusWorkspaceDown));
        assert_eq!(Action::from_shortcut(a, &mods(false, true), Keysym::q), Some(Action::CloseWindow));
        assert_eq!(Action::from_shortcut(a, &mods(true, true), Keysym::q), None);
        assert_eq!(Action::from_shortcut(a, &mods(false, false), Keysym::q), None);
    }
}
