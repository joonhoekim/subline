use std::time::Instant;

use smithay::output::Output;
use subline_config::Value;
use subline_sysinfo::Charge;

use crate::{
    motion::Slide,
    panel::PanelKind,
    state::Subline,
    providers::{Consumer, SystemCommand},
    time::duration_words,
};

pub(super) const TOGGLES: [&str; 6] = ["Wi-Fi", "블루투스", "회전 잠금", "화상 키보드", "방해 금지", "절전"];
pub(super) const KEYBOARD: usize = 3;
pub(super) const SLIDERS: [&str; 2] = ["밝기", "음량"];
pub(super) const VOLUME: usize = 1;

#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) enum Hit {
    Screenshot,
    Settings,
    Power,
    Toggle(usize),
    /// The keyboard tile's menu, opened and closed.
    Expand,
    Follow,
    Slider(usize),
    Media(&'static str),
    Logout,
    Reboot,
    PowerOff,
    Cancel,
}

#[derive(Default)]
pub struct ControlCenter {
    /// A screenshot waits for the panels of the display it was asked on to be out of the picture.
    pub screenshot: Option<Output>,
}

/// A display's control center as it is shown and touched there.
#[derive(Default)]
pub struct CcView {
    pub(super) power_menu: bool,
    pub(super) slider: Option<(usize, f64)>,
    pub(super) hold: Option<(Hit, Instant)>,
    /// The keyboard tile's menu: 0 closed, 1 open.
    pub(super) expand: Slide,
}

impl Subline {
    pub fn cc_command(&self, command: SystemCommand) {
        self.system(command);
    }

    pub(super) fn system(&self, command: SystemCommand) {
        self.providers.send(command);
    }

    /// The theme's volume sound at the volume just set, once that is set.
    pub fn volume_feedback(&self) {
        if !self.settings.flag("sound.volume_feedback") {
            return;
        }
        if !self.providers.send(SystemCommand::Sound(crate::sound::VOLUME_CHANGE)) {
            crate::sound::play(crate::sound::VOLUME_CHANGE);
        }
    }

    pub fn cc_tick(&mut self) {
        let shown = self.panels().filter(|p| p.shown(PanelKind::ControlCenter)).count();
        self.providers_watch(Consumer::ControlCenter, shown);
        let frame = self.frame;
        for panel in self.panels_mut() {
            if !panel.shown(PanelKind::ControlCenter) {
                panel.cc.power_menu = false;
                panel.cc.slider = None;
                panel.cc.expand = Slide::at(0.0);
            }
            panel.cc.expand.settled(frame, crate::motion::SETTLED);
        }
        self.screenshot_tick();
    }

    pub(super) fn cc_battery_text(&self) -> String {
        let Some(b) = self.providers.battery else { return String::new() };
        let Some(times) = self.providers.power.upower else { return format!("배터리 {:.0}%", b.percent) };
        let charging = b.charge == Charge::Charging;
        let seconds = if charging { times.to_full } else { times.to_empty };
        match b.charge {
            Charge::Full => format!("{:.0}% · 충전 완료", b.percent),
            _ if charging && seconds > 0 => format!("{:.0}% · 충전 중 · {} 후 완료", b.percent, duration_words(seconds)),
            _ if charging => format!("{:.0}% · 충전 중", b.percent),
            _ if seconds > 0 => format!("{:.0}% · {} 남음", b.percent, duration_words(seconds)),
            _ => format!("{:.0}%", b.percent),
        }
    }

    pub(super) fn cc_toggles(&self) -> [(Option<bool>, String); 6] {
        let s = &self.providers;
        let word = |on: Option<bool>| match on {
            Some(true) => "켜짐".to_owned(),
            Some(false) => "꺼짐".to_owned(),
            None => "없음".to_owned(),
        };
        let wifi = match (s.network.wifi, &s.network.connection) {
            (Some(true), Some(name)) => name.clone(),
            (on, _) => word(on),
        };
        [
            (s.network.wifi, wifi),
            (s.bluetooth, word(s.bluetooth)),
            (Some(self.rotation.lock), word(Some(self.rotation.lock))),
            self.cc_keyboard_toggle(),
            (Some(self.notes.quiet), word(Some(self.notes.quiet))),
            (s.power.saver, word(s.power.saver)),
        ]
    }

    /// What the keyboard tile shows: whether the keyboard comes up by itself, and who decides.
    pub(super) fn cc_keyboard_toggle(&self) -> (Option<bool>, String) {
        let auto = self.osk_auto();
        let detail = match (self.settings.flag("keyboard.follow_physical"), self.keyboard_attached, auto) {
            (true, true, _) => "자동 · 키보드 있음",
            (true, false, _) => "자동 · 키보드 없음",
            (false, _, true) => "입력할 때 뜸",
            (false, _, false) => "부를 때만",
        };
        (Some(auto), detail.to_owned())
    }

    /// The tile flips what it shows, and with that the choice is the person's: following the
    /// physical keyboard stops.
    pub(super) fn cc_keyboard_tap(&mut self) {
        let auto = !self.osk_auto();
        self.settings_set(&[("keyboard.follow_physical", Value::Bool(false)), ("keyboard.auto_show", Value::Bool(auto))]);
    }

    pub(super) fn cc_held(&mut self, at: Instant) {
        let Some((hit, since)) = self.desk.shell.panel.cc.hold else { return };
        if since != at {
            return;
        }
        self.desk.shell.panel.cc.hold = None;
        self.haptic("tick");
        match hit {
            Hit::Logout => self.loop_signal.stop(),
            Hit::Reboot => self.system(SystemCommand::Reboot),
            Hit::PowerOff => self.system(SystemCommand::PowerOff),
            _ => {}
        }
    }

    pub fn cc_animating(&self) -> bool {
        self.panels().any(|p| p.cc.hold.is_some() || p.cc.expand.motion.is_moving())
    }

    pub(super) fn cc_slide(&mut self, index: usize, value: f64) {
        self.desk.shell.panel.cc.slider = Some((index, value));
        match index {
            0 => self.providers.set_brightness(value),
            _ => {
                self.providers.audio.volume = Some(value);
                self.system(SystemCommand::Volume(value));
            }
        }
        self.request_redraw();
    }
}
