use smithay::output::Output;
use subline_config::Value;
use subline_sysinfo::Charge;

use crate::{
    motion::Reveal,
    panel::PanelKind,
    state::Subline,
    providers::{Consumer, SystemCommand},
    time::duration_words,
    touch::LongPress,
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

/// What the control center shows of the rest of the shell, made for drawing it.
#[derive(Debug, Clone, Default)]
pub struct CcFacts {
    pub battery: String,
    pub toggles: [(Option<bool>, String); 6],
    /// The keyboard follows the physical one.
    pub follow: bool,
}

/// A display's control center as it is shown and touched there.
#[derive(Default)]
pub struct CcView {
    pub(super) power_menu: bool,
    pub(super) slider: Option<(usize, f64)>,
    pub(super) hold: Option<(Hit, LongPress)>,
    /// The keyboard tile's menu.
    pub(super) expand: Reveal,
}

impl Subline {
    pub fn cc_command(&self, command: SystemCommand) {
        self.system(command);
    }

    pub(super) fn system(&self, command: SystemCommand) {
        self.providers.send(command);
    }

    /// The theme's volume sound at the volume just set, once that is set.
    pub fn volume_feedback(&mut self) {
        let on = self.settings.flag("sound.volume_feedback");
        self.emit(subline_ipc::Event::Feedback { kind: subline_ipc::FeedbackKind::Sound, name: crate::sound::VOLUME_CHANGE.into(), on });
        if !on {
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
                panel.cc.expand = Reveal::at(0.0);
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
    pub fn cc_keyboard_tap(&mut self) {
        let auto = !self.osk_auto();
        self.settings_set(&[("keyboard.follow_physical", Value::Bool(false)), ("keyboard.auto_show", Value::Bool(auto))]);
    }

    pub fn cc_facts(&self) -> CcFacts {
        CcFacts { battery: self.cc_battery_text(), toggles: self.cc_toggles(), follow: self.settings.flag("keyboard.follow_physical") }
    }

    /// A power item on display `output`'s control center held long enough.
    pub(super) fn cc_held(&mut self, output: &Output, press: LongPress) {
        let Some(i) = self.displays.index(output) else { return };
        let cc = &mut self.displays.list[i].desk.shell.panel.cc;
        let Some((hit, since)) = cc.hold else { return };
        if since != press {
            return;
        }
        cc.hold = None;
        self.haptic("tick");
        match hit {
            Hit::Logout => self.loop_signal.stop(),
            Hit::Reboot => self.system(SystemCommand::Reboot),
            Hit::PowerOff => self.system(SystemCommand::PowerOff),
            _ => {}
        }
    }

    pub fn cc_animating(&self) -> bool {
        self.panels().any(|p| p.cc.hold.is_some() || p.cc.expand.is_moving())
    }

}
