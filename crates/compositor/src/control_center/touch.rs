use std::time::Instant;

use smithay::{
    input::keyboard::{Keysym, ModifiersState},
    utils::{Logical, Point},
};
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
            Hit::Lock | Hit::Suspend => self.cc_power_now(cx, hit),
            Hit::Logout | Hit::Reboot | Hit::PowerOff => {}
            Hit::Media(method) => kit.providers.media_command(match method {
                "Next" => MediaCommand::Next,
                "Previous" => MediaCommand::Previous,
                _ => MediaCommand::PlayPause,
            }),
            Hit::Slider(_) => {}
            Hit::Expand(_) => {
                let open = self.cc.expand.target() <= 0.5;
                self.cc.expand.go(open, 0.0, now, omega);
            }
            Hit::Follow => {
                let follow = !cx.settings.flag("keyboard.follow_physical");
                cx.fx.push(Fx::Settings(vec![("keyboard.follow_physical", Value::Bool(follow))]));
            }
            Hit::Tile(tile) => match tile.row().tap {
                Tap::Page(tap) => tap(kit),
                Tap::Shell(_) => cx.fx.push(Fx::Tile(tile)),
            },
        }
        cx.redraw();
        true
    }

    /// Lock and sleep act at once; the menu goes with the panel.
    fn cc_power_now(&mut self, cx: &mut Cx, hit: Hit) {
        self.cc.power_menu = false;
        self.settle(PanelKind::ControlCenter, false, Instant::now(), cx.config.spring_omega);
        cx.fx.push(Fx::Power(if hit == Hit::Lock { subline_power::Event::Lock } else { subline_power::Event::Suspend }));
    }

    /// A key while the power menu shows: its letter acts, held for what cannot be taken back as
    /// a button is; Esc closes.
    pub(crate) fn cc_key(&mut self, cx: &mut Cx, sym: Keysym, mods: ModifiersState) -> bool {
        if !self.cc.power_menu || mods.ctrl || mods.alt || mods.logo {
            return false;
        }
        if sym == Keysym::Escape {
            self.settle(PanelKind::ControlCenter, false, Instant::now(), cx.config.spring_omega);
            cx.redraw();
            return true;
        }
        let Some(hit) = power_key(sym) else { return false };
        self.cc.keys = true;
        match hit {
            Hit::Lock | Hit::Suspend => self.cc_power_now(cx, hit),
            // A key held repeats where the host repeats it: the first press holds.
            _ if self.cc.hold.is_some_and(|(held, _)| held == hit) => {}
            _ => {
                let press = LongPress::arm(cx.loop_handle, LONG_PRESS, cx.output.clone(), |state, press, output| state.cc_held(&output, press));
                self.cc.hold = Some((hit, press));
            }
        }
        cx.redraw();
        true
    }

    /// A letter let go before its hold filled: nothing happens, the fill goes.
    pub(crate) fn cc_key_up(&mut self, cx: &mut Cx, sym: Keysym) -> bool {
        let Some(hit) = power_key(sym) else { return false };
        if !self.cc.hold.is_some_and(|(held, _)| held == hit) {
            return false;
        }
        self.cc.hold = None;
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
