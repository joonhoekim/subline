use std::time::Instant;

use smithay::output::Output;
use subline_config::Value;

use crate::{
    motion::Slide,
    panel::PanelKind,
    state::Subline,
    system::{System, SystemCommand, SystemLink, duration_words},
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
    pub system: System,
    pub(super) link: Option<SystemLink>,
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
    pub fn cc_start(&mut self) {
        self.cc.link = Some(crate::system::start(&self.loop_handle));
    }

    pub fn system_update(&mut self, system: System) {
        if self.cc.system != system {
            self.cc.system = system;
            self.request_redraw();
        }
    }

    pub fn cc_command(&self, command: SystemCommand) {
        self.system(command);
    }

    pub(super) fn system(&self, command: SystemCommand) {
        if let Some(link) = &self.cc.link {
            link.send(command);
        }
    }

    /// The theme's volume sound at the volume just set, once that is set.
    pub fn volume_feedback(&self) {
        if !self.settings.flag("sound.volume_feedback") {
            return;
        }
        match &self.cc.link {
            Some(link) => link.send(SystemCommand::Sound(crate::sound::VOLUME_CHANGE)),
            None => crate::sound::play(crate::sound::VOLUME_CHANGE),
        }
    }

    pub fn cc_tick(&mut self) {
        let shown = self.panels().any(|p| p.shown(PanelKind::ControlCenter));
        if let Some(link) = &self.cc.link {
            link.set_open(shown);
        }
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
        match &self.cc.system.battery {
            Some(b) if b.full => format!("{:.0}% · 충전 완료", b.percent),
            Some(b) if b.charging && b.seconds > 0 => format!("{:.0}% · 충전 중 · {} 후 완료", b.percent, duration_words(b.seconds)),
            Some(b) if b.charging => format!("{:.0}% · 충전 중", b.percent),
            Some(b) if b.seconds > 0 => format!("{:.0}% · {} 남음", b.percent, duration_words(b.seconds)),
            Some(b) => format!("{:.0}%", b.percent),
            None => self.strip_battery().map(|b| format!("배터리 {b}%")).unwrap_or_default(),
        }
    }

    pub(super) fn cc_toggles(&self) -> [(Option<bool>, String); 6] {
        let s = &self.cc.system;
        let word = |on: Option<bool>| match on {
            Some(true) => "켜짐".to_owned(),
            Some(false) => "꺼짐".to_owned(),
            None => "없음".to_owned(),
        };
        let wifi = match (s.wifi, &s.network) {
            (Some(true), Some(name)) => name.clone(),
            (on, _) => word(on),
        };
        [
            (s.wifi, wifi),
            (s.bluetooth, word(s.bluetooth)),
            (Some(self.rotation.lock), word(Some(self.rotation.lock))),
            self.cc_keyboard_toggle(),
            (Some(self.notes.quiet), word(Some(self.notes.quiet))),
            (s.power_saver, word(s.power_saver)),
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
        let Some((hit, since)) = self.shell.panel.cc.hold else { return };
        if since != at {
            return;
        }
        self.shell.panel.cc.hold = None;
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
        self.shell.panel.cc.slider = Some((index, value));
        match index {
            0 => {
                self.strip_set_brightness(value);
                self.system(SystemCommand::Brightness(value));
            }
            _ => {
                self.cc.system.volume = Some(value);
                self.system(SystemCommand::Volume(value));
            }
        }
        self.request_redraw();
    }
}
