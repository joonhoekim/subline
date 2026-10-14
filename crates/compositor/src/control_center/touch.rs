use std::time::Instant;

use smithay::utils::{Logical, Point};
use subline_config::Value;

use crate::theme::LONG_PRESS;
use crate::{
    panel::{PageKit, PanelKind},
    providers::{MediaCommand, SystemCommand},
    surfaces::{Cx, Fx},
    text::Paint,
    touch::LongPress,
};
use super::*;

impl crate::panel::Panel {
    fn cc_hit(&mut self, cx: &Cx, kit: &mut PageKit, paint: &mut Paint, pos: Point<f64, Logical>) -> Option<Hit> {
        let panel = self.page_rect(crate::panel::PageId::ControlCenter, cx, kit, paint)?;
        let layout = self.cc_layout(kit.providers, cx.frame, panel.loc, panel.size.w);
        layout.hits.iter().find(|(r, _)| r.to_f64().contains(pos)).map(|(_, h)| *h)
    }

    fn slider_value(&mut self, cx: &Cx, kit: &mut PageKit, paint: &mut Paint, index: usize, x: f64) -> Option<f64> {
        let panel = self.page_rect(crate::panel::PageId::ControlCenter, cx, kit, paint)?;
        let (_, track) = *self.cc_layout(kit.providers, cx.frame, panel.loc, panel.size.w).sliders.get(index)?;
        Some(((x - track.loc.x as f64) / track.size.w as f64).clamp(0.0, 1.0))
    }

    /// A slider takes the finger at once, where it landed.
    pub(crate) fn cc_down(&mut self, cx: &mut Cx, kit: &mut PageKit, paint: &mut Paint, pos: Point<f64, Logical>) {
        match self.cc_hit(cx, kit, paint, pos) {
            Some(Hit::Slider(i)) => {
                if let Some(v) = self.slider_value(cx, kit, paint, i, pos.x) {
                    self.cc_slide(cx, kit, i, v);
                }
            }
            Some(hit @ (Hit::Logout | Hit::Reboot | Hit::PowerOff)) => {
                let press = LongPress::arm(cx.loop_handle, LONG_PRESS, cx.output.clone(), |state, press, output| state.cc_held(&output, press));
                self.cc.hold = Some((hit, press));
            }
            _ => {}
        }
    }

    /// True while a slider or a held power item has the finger (and so the panel stays put).
    pub(crate) fn cc_motion(&mut self, cx: &mut Cx, kit: &mut PageKit, paint: &mut Paint, pos: Point<f64, Logical>) -> bool {
        if self.cc.hold.is_some() {
            return true;
        }
        let Some((i, _)) = self.cc.slider else { return false };
        if let Some(v) = self.slider_value(cx, kit, paint, i, pos.x) {
            self.cc_slide(cx, kit, i, v);
        }
        true
    }

    pub(crate) fn cc_up(&mut self, cx: &mut Cx, kit: &mut PageKit, paint: &mut Paint, start: Point<f64, Logical>, tap: bool) -> bool {
        if let Some((index, _)) = self.cc.slider.take() {
            if index == VOLUME {
                cx.fx.push(Fx::VolumeFeedback);
            }
            return true;
        }
        if self.cc.hold.take().is_some() {
            return true;
        }
        if !tap {
            return false;
        }
        let Some(hit) = self.cc_hit(cx, kit, paint, start) else { return true };
        let (now, omega) = (Instant::now(), cx.config.spring_omega);
        match hit {
            Hit::Screenshot => {
                self.settle(PanelKind::ControlCenter, false, now, omega);
                cx.fx.push(Fx::Screenshot);
            }
            Hit::Settings => {
                self.settle(PanelKind::ControlCenter, false, now, omega);
                cx.fx.push(Fx::OpenSettings);
            }
            Hit::Power => self.cc.power_menu = !self.cc.power_menu,
            Hit::Cancel => self.cc.power_menu = false,
            Hit::Logout | Hit::Reboot | Hit::PowerOff => {}
            Hit::Media(method) => kit.providers.media_command(match method {
                "Next" => MediaCommand::Next,
                "Previous" => MediaCommand::Previous,
                _ => MediaCommand::PlayPause,
            }),
            Hit::Slider(_) => {}
            Hit::Expand => {
                let open = self.cc.expand.target() <= 0.5;
                self.cc.expand.go(open, 0.0, now, omega);
            }
            Hit::Follow => {
                let follow = !cx.settings.flag("keyboard.follow_physical");
                cx.fx.push(Fx::Settings(vec![("keyboard.follow_physical", Value::Bool(follow))]));
            }
            Hit::Toggle(KEYBOARD) => cx.fx.push(Fx::KeyboardTile),
            Hit::Toggle(i) => {
                let s = &mut *kit.providers;
                match i {
                    0 => {
                        if let Some(on) = s.network.wifi {
                            s.network.wifi = Some(!on);
                            s.send(SystemCommand::Wifi(!on));
                        }
                    }
                    1 => {
                        if let Some(on) = s.bluetooth.on {
                            s.bluetooth.on = Some(!on);
                            s.send(SystemCommand::Bluetooth(!on));
                        }
                    }
                    2 => cx.fx.push(Fx::RotationLock),
                    4 => kit.notes.quiet = !kit.notes.quiet,
                    6 => cx.fx.push(Fx::DarkStyle),
                    _ => {
                        if let Some(on) = s.power.saver {
                            s.power.saver = Some(!on);
                            s.send(SystemCommand::PowerSaver(!on));
                        }
                    }
                }
            }
        }
        cx.redraw();
        true
    }

    fn cc_slide(&mut self, cx: &mut Cx, kit: &mut PageKit, index: usize, value: f64) {
        self.cc.slider = Some((index, value));
        match index {
            0 => kit.providers.set_brightness(value),
            _ => {
                kit.providers.audio.volume = Some(value);
                kit.providers.send(SystemCommand::Volume(value));
            }
        }
        cx.redraw();
    }
}
