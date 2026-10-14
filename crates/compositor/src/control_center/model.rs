use smithay::output::Output;
use subline_config::Value;
use subline_i18n::tr;
use subline_sysinfo::Charge;

use crate::{
    motion::Reveal,
    panel::PanelKind,
    state::Subline,
    providers::{Consumer, SystemCommand},
    time::duration_words,
    touch::LongPress,
};

pub(super) const TOGGLES: usize = 6;
pub(super) const KEYBOARD: usize = 3;
pub(super) const SLIDERS: usize = 2;
pub(super) const VOLUME: usize = 1;

pub(super) fn toggle_name(i: usize) -> String {
    match i {
        0 => tr!("control-wifi"),
        1 => tr!("control-bluetooth"),
        2 => tr!("control-rotation-lock"),
        3 => tr!("control-keyboard"),
        4 => tr!("control-do-not-disturb"),
        _ => tr!("control-power-saver"),
    }
}

pub(super) fn slider_name(i: usize) -> String {
    match i {
        0 => tr!("control-brightness"),
        _ => tr!("control-volume"),
    }
}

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
    /// The sliders' names' column, as wide as the language's names want, and that language.
    pub(super) label_w: Option<(subline_i18n::Lang, i32)>,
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
        let percent = format!("{:.0}", b.percent);
        let Some(times) = self.providers.power.upower else { return tr!("control-battery", percent = percent) };
        let charging = b.charge == Charge::Charging;
        let seconds = if charging { times.to_full } else { times.to_empty };
        match b.charge {
            Charge::Full => tr!("control-battery-full", percent = percent),
            _ if charging && seconds > 0 => tr!("control-battery-charging-until", percent = percent, time = duration_words(seconds)),
            _ if charging => tr!("control-battery-charging", percent = percent),
            _ if seconds > 0 => tr!("control-battery-left", percent = percent, time = duration_words(seconds)),
            _ => format!("{percent}%"),
        }
    }

    pub(super) fn cc_toggles(&self) -> [(Option<bool>, String); 6] {
        let s = &self.providers;
        let word = |on: Option<bool>| match on {
            Some(true) => tr!("control-on"),
            Some(false) => tr!("control-off"),
            None => tr!("control-unavailable"),
        };
        let wifi = match (s.network.wifi, &s.network.connection) {
            (Some(true), Some(name)) => name.clone(),
            (on, _) => word(on),
        };
        [
            (s.network.wifi, wifi),
            (s.bluetooth.on, word(s.bluetooth.on)),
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
            (true, true, _) => tr!("control-keyboard-auto-attached"),
            (true, false, _) => tr!("control-keyboard-auto-detached"),
            (false, _, true) => tr!("control-keyboard-on-input"),
            (false, _, false) => tr!("control-keyboard-on-request"),
        };
        (Some(auto), detail)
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
