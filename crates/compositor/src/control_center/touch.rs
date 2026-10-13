use std::time::Instant;

use smithay::{
    reexports::calloop::timer::{TimeoutAction, Timer},
    utils::{Logical, Point},
};
use subline_config::Value;

use crate::theme::LONG_PRESS;
use crate::{
    panel::PanelKind,
    providers::{MediaCommand, SystemCommand},
    state::Subline,
};
use super::*;

impl Subline {
    pub(super) fn cc_hit(&mut self, pos: Point<f64, Logical>) -> Option<Hit> {
        let panel = self.page_rect(crate::panel::PageId::ControlCenter)?;
        let layout = self.cc_layout(panel.loc, panel.size.w);
        layout.hits.iter().find(|(r, _)| r.to_f64().contains(pos)).map(|(_, h)| *h)
    }

    pub(super) fn slider_value(&mut self, index: usize, x: f64) -> Option<f64> {
        let panel = self.page_rect(crate::panel::PageId::ControlCenter)?;
        let (_, track) = *self.cc_layout(panel.loc, panel.size.w).sliders.get(index)?;
        Some(((x - track.loc.x as f64) / track.size.w as f64).clamp(0.0, 1.0))
    }

    /// A slider takes the finger at once, where it landed.
    pub fn cc_down(&mut self, pos: Point<f64, Logical>) {
        match self.cc_hit(pos) {
            Some(Hit::Slider(i)) => {
                if let Some(v) = self.slider_value(i, pos.x) {
                    self.cc_slide(i, v);
                }
            }
            Some(hit @ (Hit::Logout | Hit::Reboot | Hit::PowerOff)) => {
                let at = Instant::now();
                self.desk.shell.panel.cc.hold = Some((hit, at));
                let _ = self.loop_handle.insert_source(Timer::from_duration(LONG_PRESS), move |_, _, state| {
                    state.on_each_display(|state| state.cc_held(at));
                    TimeoutAction::Drop
                });
            }
            _ => {}
        }
    }

    /// True while a slider or a held power item has the finger (and so the panel stays put).
    pub fn cc_motion(&mut self, pos: Point<f64, Logical>) -> bool {
        if self.desk.shell.panel.cc.hold.is_some() {
            return true;
        }
        let Some((i, _)) = self.desk.shell.panel.cc.slider else { return false };
        if let Some(v) = self.slider_value(i, pos.x) {
            self.cc_slide(i, v);
        }
        true
    }

    pub fn cc_up(&mut self, start: Point<f64, Logical>, tap: bool) -> bool {
        if let Some((index, _)) = self.desk.shell.panel.cc.slider.take() {
            if index == VOLUME {
                self.volume_feedback();
            }
            return true;
        }
        if self.desk.shell.panel.cc.hold.take().is_some() {
            return true;
        }
        if !tap {
            return false;
        }
        let Some(hit) = self.cc_hit(start) else { return true };
        let (now, omega) = (Instant::now(), self.recognizer.config.spring_omega);
        let close = |state: &mut Self| state.desk.shell.panel.settle(PanelKind::ControlCenter, false, now, omega);
        match hit {
            Hit::Screenshot => {
                close(self);
                self.screenshot_soon();
            }
            Hit::Settings => {
                close(self);
                self.open_settings();
            }
            Hit::Power => self.desk.shell.panel.cc.power_menu = !self.desk.shell.panel.cc.power_menu,
            Hit::Cancel => self.desk.shell.panel.cc.power_menu = false,
            Hit::Logout | Hit::Reboot | Hit::PowerOff => {}
            Hit::Media(method) => self.providers.media_command(match method {
                "Next" => MediaCommand::Next,
                "Previous" => MediaCommand::Previous,
                _ => MediaCommand::PlayPause,
            }),
            Hit::Slider(_) => {}
            Hit::Expand => {
                let open = if self.desk.shell.panel.cc.expand.target > 0.5 { 0.0 } else { 1.0 };
                self.desk.shell.panel.cc.expand.go(open, 0.0, now, omega);
            }
            Hit::Follow => {
                let follow = !self.settings.flag("keyboard.follow_physical");
                self.settings_set(&[("keyboard.follow_physical", Value::Bool(follow))]);
            }
            Hit::Toggle(KEYBOARD) => self.cc_keyboard_tap(),
            Hit::Toggle(i) => {
                let s = &mut self.providers;
                match i {
                    0 => {
                        if let Some(on) = s.network.wifi {
                            s.network.wifi = Some(!on);
                            self.system(SystemCommand::Wifi(!on));
                        }
                    }
                    1 => {
                        if let Some(on) = s.bluetooth {
                            s.bluetooth = Some(!on);
                            self.system(SystemCommand::Bluetooth(!on));
                        }
                    }
                    2 => self.toggle_rotation_lock(),
                    4 => self.notes.quiet = !self.notes.quiet,
                    _ => {
                        if let Some(on) = s.power.saver {
                            s.power.saver = Some(!on);
                            self.system(SystemCommand::PowerSaver(!on));
                        }
                    }
                }
            }
        }
        self.request_redraw();
        true
    }
}
