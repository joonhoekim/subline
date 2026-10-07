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

impl Action {
    pub fn from_shortcut(mods: &ModifiersState, sym: Keysym) -> Option<Self> {
        if !mods.logo || mods.ctrl || mods.shift {
            return None;
        }
        let action = if mods.alt {
            match sym {
                Keysym::Left => Self::FocusColumnLeft,
                Keysym::Right => Self::FocusColumnRight,
                Keysym::Up => Self::FocusWorkspaceUp,
                Keysym::Down => Self::FocusWorkspaceDown,
                _ => return None,
            }
        } else {
            match sym {
                Keysym::q => Self::CloseWindow,
                Keysym::r => Self::CycleColumnWidth,
                _ => return None,
            }
        };
        Some(action)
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
