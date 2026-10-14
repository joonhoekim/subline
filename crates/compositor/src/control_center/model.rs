use std::time::Instant;

use smithay::output::Output;
use subline_config::Value;
use subline_i18n::tr;
use subline_sysinfo::Charge;

use super::tiles::{COUNT, TILES, Tile};
use crate::{
    motion::Reveal,
    panel::PanelKind,
    state::Subline,
    providers::{Consumer, SystemCommand},
    time::duration_words,
    touch::LongPress,
};

pub(super) const SLIDERS: usize = 2;
pub(super) const VOLUME: usize = 1;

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
    Tile(Tile),
    /// A tile's menu, opened and closed.
    Expand(Tile),
    Follow,
    Slider(usize),
    Media(&'static str),
    Lock,
    Logout,
    Suspend,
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
    /// Each tile's state, by its place in `TILES`.
    pub tiles: [(Option<bool>, String); COUNT],
    /// The keyboard follows the physical one.
    pub follow: bool,
}

/// A display's control center as it is shown and touched there.
#[derive(Default)]
pub struct CcView {
    pub(super) power_menu: bool,
    /// The power menu came from the keyboard: its buttons show their keys.
    pub(super) keys: bool,
    pub(super) slider: Option<(usize, f64)>,
    pub(super) hold: Option<(Hit, LongPress)>,
    /// The keyboard tile's menu.
    pub(super) expand: Reveal,
    /// The sliders' names' column, as wide as the language's names want, and that language.
    pub(super) label_w: Option<(subline_i18n::Lang, i32)>,
}

impl CcView {
    /// Away, it forgets the power menu, the slider held and the keyboard menu.
    fn tick(&mut self, shown: bool, now: Instant) {
        if !shown {
            self.power_menu = false;
            self.keys = false;
            self.slider = None;
            self.expand = Reveal::at(0.0);
        }
        self.expand.settled(now, crate::motion::SETTLED);
    }

    /// Long press `press` held long enough: the item it holds, if the press is still the one
    /// holding it.
    fn held(&mut self, press: LongPress) -> Option<Hit> {
        let (hit, since) = self.hold?;
        if since != press {
            return None;
        }
        self.hold = None;
        Some(hit)
    }

    fn animating(&self) -> bool {
        self.hold.is_some() || self.expand.is_moving()
    }

    pub fn power_menu_shown(&self) -> bool {
        self.power_menu
    }

    pub fn power_menu_by_keys(&mut self) {
        self.power_menu = true;
        self.keys = true;
    }
}

/// The power menu's letters, as DankMaterialShell's: L lock, S sleep, X log out, R restart,
/// P power off.
pub(super) fn power_key(sym: smithay::input::keyboard::Keysym) -> Option<Hit> {
    Some(match sym.key_char()?.to_ascii_lowercase() {
        'l' => Hit::Lock,
        's' => Hit::Suspend,
        'x' => Hit::Logout,
        'r' => Hit::Reboot,
        'p' => Hit::PowerOff,
        _ => return None,
    })
}

pub(super) fn power_letter(hit: Hit) -> Option<&'static str> {
    Some(match hit {
        Hit::Lock => "L",
        Hit::Suspend => "S",
        Hit::Logout => "X",
        Hit::Reboot => "R",
        Hit::PowerOff => "P",
        Hit::Cancel => "Esc",
        _ => return None,
    })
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
            let shown = panel.shown(PanelKind::ControlCenter);
            panel.cc.tick(shown, frame);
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

    /// What the keyboard tile shows: whether the keyboard comes up by itself, and who decides.
    pub(super) fn cc_keyboard_state(&self) -> (Option<bool>, String) {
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
    pub(super) fn cc_keyboard_tap(&mut self) {
        let auto = !self.osk_auto();
        self.settings_set(&[("keyboard.follow_physical", Value::Bool(false)), ("keyboard.auto_show", Value::Bool(auto))]);
    }

    pub fn cc_facts(&self) -> CcFacts {
        CcFacts { battery: self.cc_battery_text(), tiles: TILES.each_ref().map(|row| (row.state)(self)), follow: self.settings.flag("keyboard.follow_physical") }
    }

    /// A power item on display `output`'s control center held long enough.
    pub(super) fn cc_held(&mut self, output: &Output, press: LongPress) {
        let Some(i) = self.displays.index(output) else { return };
        let Some(hit) = self.displays.list[i].desk.shell.panel.cc.held(press) else { return };
        self.haptic("tick");
        match hit {
            Hit::Logout => self.loop_signal.stop(),
            Hit::Reboot => self.cc_system(SystemCommand::Reboot),
            Hit::PowerOff => self.cc_system(SystemCommand::PowerOff),
            _ => {}
        }
    }

    /// Restart and power off, asked of logind; headless, only told.
    fn cc_system(&mut self, command: SystemCommand) {
        tracing::info!(?command, "asked of the system");
        self.power.system = Some(match command {
            SystemCommand::Reboot => "reboot",
            _ => "power-off",
        });
        self.system(command);
    }

    pub fn cc_animating(&self) -> bool {
        self.panels().any(|p| p.cc.animating())
    }

}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;

    #[test]
    fn only_the_press_holding_an_item_lets_it_go() {
        let mut cc = CcView::default();
        let press = LongPress { at: Instant::now(), after: Duration::from_millis(500) };
        let other = LongPress { at: press.at + Duration::from_millis(1), ..press };
        cc.hold = Some((Hit::Reboot, press));
        assert_eq!(cc.held(other), None, "an older press");
        assert_eq!(cc.held(press), Some(Hit::Reboot));
        assert_eq!(cc.held(press), None, "once");
    }

    #[test]
    fn away_it_forgets_the_menus() {
        let mut cc = CcView { power_menu: true, keys: true, slider: Some((VOLUME, 0.5)), ..CcView::default() };
        cc.tick(true, Instant::now());
        assert!(cc.power_menu);
        cc.tick(false, Instant::now());
        assert!(!cc.power_menu && !cc.keys && cc.slider.is_none());
    }

    #[test]
    fn the_power_menu_letters_are_dms_and_shown_on_their_buttons() {
        use smithay::input::keyboard::Keysym;
        for (sym, hit) in [(Keysym::l, Hit::Lock), (Keysym::S, Hit::Suspend), (Keysym::x, Hit::Logout), (Keysym::r, Hit::Reboot), (Keysym::p, Hit::PowerOff)] {
            assert_eq!(power_key(sym), Some(hit));
            assert_eq!(power_letter(hit).map(|l| l.to_ascii_lowercase()), sym.key_char().map(|c| c.to_ascii_lowercase().to_string()));
        }
        assert_eq!(power_key(Keysym::e), None);
        assert_eq!(power_key(Keysym::Escape), None, "Esc closes, it is no item");
    }
}
