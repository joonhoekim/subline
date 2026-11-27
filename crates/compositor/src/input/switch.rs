use smithay::backend::input::{InputBackend, InputEvent, Switch, SwitchState, SwitchToggleEvent};

use crate::state::{State, Subline};

pub use subline_ipc::SwitchKind;

/// What the switches say: a lid closed, a convertible folded into a tablet.
#[derive(Debug, Default)]
pub struct Switches {
    pub lid_closed: bool,
    pub tablet_mode: bool,
    /// The device has a tablet-mode switch: `tablet_mode` off means a keyboard to type on, not
    /// that nothing can tell.
    pub tablet_switch: bool,
    /// The built-in panel is off because the lid is closed over it: shown again when it opens,
    /// and never remembered as off.
    pub panel_held: bool,
}

/// What turning a switch calls for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SwitchEffect {
    /// The displays to be planned again: the panel goes off under a closed lid while another
    /// display shows, and comes back when it opens.
    Displays,
    /// Whether a keyboard to type on is attached may have changed.
    Keyboard,
}

impl Switches {
    /// Records the switch; what it changed calls for an effect.
    pub fn set(&mut self, kind: SwitchKind, on: bool) -> Option<SwitchEffect> {
        let (slot, effect) = match kind {
            SwitchKind::Lid => (&mut self.lid_closed, SwitchEffect::Displays),
            SwitchKind::TabletMode => {
                let first = !std::mem::replace(&mut self.tablet_switch, true);
                let changed = std::mem::replace(&mut self.tablet_mode, on) != on;
                return (first || changed).then_some(SwitchEffect::Keyboard);
            }
        };
        (std::mem::replace(slot, on) != on).then_some(effect)
    }

    /// Whether the built-in panel is to be off: the lid is closed and another display shows a
    /// picture of its own (a mirror of the panel does not count).
    pub fn holds_panel(&self, others_on: bool) -> bool {
        self.lid_closed && others_on
    }
}

impl Subline {
    pub(super) fn switch_toggle<I: InputBackend>(&mut self, event: InputEvent<I>) {
        let InputEvent::SwitchToggle { event } = event else {
            return;
        };
        let kind = match event.switch() {
            Some(Switch::Lid) => SwitchKind::Lid,
            Some(Switch::TabletMode) => SwitchKind::TabletMode,
            _ => return,
        };
        self.switch_set(kind, event.state() == SwitchState::On);
    }

    pub fn switch_set(&mut self, kind: SwitchKind, on: bool) {
        tracing::info!(?kind, on, "switch");
        match self.input.switches.set(kind, on) {
            Some(SwitchEffect::Displays) => {
                // Turning a display off and on is the backend's.
                self.loop_handle
                    .insert_idle(|state| state.switches_displays());
            }
            Some(SwitchEffect::Keyboard) => {
                self.keyboard_attached_update();
                self.rotation_follow_changed();
            }
            None => {}
        }
    }
}

impl State {
    /// The displays planned again for the lid, then the power policy told: a lid closed with
    /// another display on held the panel off; over the only display it does `power.lid`.
    fn switches_displays(&mut self) {
        if let Err(err) = self.outputs_plugged() {
            tracing::warn!(%err, "displays after the lid");
        }
        let (closed, held) = (
            self.input.switches.lid_closed,
            self.input.switches.panel_held,
        );
        self.power_event(subline_power::Event::Lid {
            closed,
            others_on: held,
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_switch_calls_for_its_effect_once() {
        let mut s = Switches::default();
        assert_eq!(s.set(SwitchKind::Lid, true), Some(SwitchEffect::Displays));
        assert_eq!(s.set(SwitchKind::Lid, true), None, "the same again");
        assert!(s.holds_panel(true) && !s.holds_panel(false));
        assert!(!s.tablet_switch);
        assert_eq!(
            s.set(SwitchKind::TabletMode, true),
            Some(SwitchEffect::Keyboard)
        );
        assert!(s.tablet_switch);
        assert_eq!(s.set(SwitchKind::Lid, false), Some(SwitchEffect::Displays));
        assert!(!s.holds_panel(true));
    }
}
