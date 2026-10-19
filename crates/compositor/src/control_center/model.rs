use std::time::Instant;

use smithay::output::Output;
use subline_config::Value;
use subline_i18n::tr;
use subline_sysinfo::Charge;

use super::items::{Act, Button, Item, MENUS, Menu, Slider};
use super::tiles::{COUNT, TILES, Tile};
use super::Detail;
use crate::{
    motion::{Reveal, Scroller},
    panel::PanelKind,
    providers::{Consumer, SystemCommand},
    state::Subline,
    time::duration_words,
    touch::{LongPress, TouchTrack},
};

#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) enum Hit {
    Button(Button),
    Tile(Tile),
    /// A tile's menu, opened and closed.
    Expand(Tile),
    Menu(Menu),
    Slider(Slider),
    /// The › at a slider's end.
    More(Detail),
    Media(&'static str),
    Item(Item),
    /// Back from a detail to the tiles.
    Back,
    /// The detail's own on and off.
    Switch(Detail),
    /// A detail's row, by its place.
    Row(usize),
    /// The password's field, and its button.
    Field,
    Join,
}

#[derive(Default)]
pub struct ControlCenter {
    /// A screenshot waits for the panels of the display it was asked on to be out of the picture.
    pub screenshot: Option<Output>,
    /// While a Wi-Fi password is asked the keys are Latin; whether they were Hangul before.
    pub(super) hangul: Option<bool>,
}

/// What the control center shows of the rest of the shell, made for drawing it.
#[derive(Debug, Clone, Default)]
pub struct CcFacts {
    pub battery: String,
    /// The same apart, for big numbers: the percent, and the rest in words.
    pub battery_parts: Option<(String, String)>,
    /// Each tile's state, by its place in `TILES`.
    pub tiles: Vec<(Option<bool>, String)>,
    /// Each menu's switch.
    pub menus: [bool; MENUS],
    /// The password typed so far, as it shows, and whether the network takes it.
    pub password: Option<String>,
    pub password_fits: bool,
}

/// A long press under way: a power item to be held, or a tile whose detail it opens.
#[derive(Debug, Clone, Copy)]
pub(super) struct Hold {
    pub hit: Hit,
    pub press: LongPress,
    /// It came: the lift that follows is no tap.
    pub fired: bool,
}

/// Which way a finger on the page went, once it went far enough.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Way {
    /// It scrolls the body.
    Scroll,
    /// From a detail back toward the tiles.
    Back,
    /// It is the panel's.
    Panel,
}

#[derive(Debug, Clone)]
pub(super) struct CcTouch {
    pub track: TouchTrack,
    /// The body's scroll and the depth when it landed.
    pub from: f64,
    pub depth: f64,
    pub way: Option<Way>,
    /// The detail row it landed on, by its key, so a list that changed under it taps nothing.
    pub row: Option<String>,
    /// It landed on a glide and stopped it: no tap.
    pub caught: bool,
}

/// A display's control center as it is shown and touched there.
#[derive(Default)]
pub struct CcView {
    pub(super) power_menu: bool,
    /// The power menu came from the keyboard: its buttons show their keys.
    pub(super) keys: bool,
    pub(super) slider: Option<(Slider, f64)>,
    pub(super) hold: Option<Hold>,
    /// Each tile menu, by its place in `MENU_ROWS`.
    pub(super) expand: [Reveal; MENUS],
    /// The sliders' names' column, as wide as the language's names want, and that language.
    pub(super) label_w: Option<(subline_i18n::Lang, i32)>,
    /// The tiles shown, in order.
    pub(super) tiles: Vec<Tile>,
    /// The detail open, or going away.
    pub(super) detail: Option<Detail>,
    /// 0 the tiles, 1 the detail; between while it slides.
    pub(super) depth: Reveal,
    /// The Wi-Fi network whose password row is out, by key, and how far.
    pub(super) password: Option<(String, Reveal)>,
    pub(super) touch: Option<CcTouch>,
    /// The tiles' body and the detail's, each scrolled on its own.
    pub(super) scroll: [Scroller; 2],
}

impl CcView {
    /// Away, it forgets the power menu, the slider held, the menus and the detail.
    fn tick(&mut self, shown: bool, tiles: Vec<Tile>, now: Instant) {
        if !shown {
            *self = CcView { label_w: self.label_w, ..CcView::default() };
            return;
        }
        self.tiles = tiles;
        for menu in &mut self.expand {
            menu.settled(now, crate::motion::SETTLED);
        }
        self.depth.settled(now, crate::motion::SETTLED);
        if self.depth.target() == 0.0 && !self.depth.is_moving() && !self.depth.is_held() {
            self.detail = None;
            self.password = None;
            self.scroll[1] = Scroller::default();
        }
        if let Some((_, reveal)) = &mut self.password {
            reveal.settled(now, crate::motion::SETTLED);
            if reveal.target() == 0.0 && !reveal.is_moving() {
                self.password = None;
            }
        }
        for scroll in &mut self.scroll {
            scroll.slide.settled(now, crate::motion::SETTLED_PX);
        }
    }

    /// Long press `press` held long enough: what it holds, if the press is still the one
    /// holding it.
    fn held(&mut self, press: LongPress) -> Option<Hit> {
        let hold = self.hold.as_mut().filter(|h| h.press == press && !h.fired)?;
        hold.fired = true;
        Some(hold.hit)
    }

    fn animating(&self) -> bool {
        self.hold.is_some_and(|h| !h.fired)
            || self.expand.iter().any(Reveal::is_moving)
            || self.depth.is_moving()
            || self.password.as_ref().is_some_and(|(_, r)| r.is_moving())
            || self.scroll.iter().any(|s| s.slide.motion.is_moving())
    }

    pub fn power_menu_shown(&self) -> bool {
        self.power_menu
    }

    pub fn power_menu_by_keys(&mut self) {
        self.power_menu = true;
        self.keys = true;
    }

    /// The detail shown or coming, while it is.
    pub fn detail_shown(&self) -> Option<Detail> {
        self.detail.filter(|_| self.depth.target() > 0.5 || self.depth.is_held())
    }

    /// Whose body a finger scrolls: the detail's once it is (coming) in.
    pub(super) fn body(&self) -> usize {
        usize::from(self.detail.is_some() && self.depth.target() > 0.5)
    }

    pub(super) fn open_detail(&mut self, detail: Detail, now: Instant, omega: f64) {
        if self.detail != Some(detail) {
            self.scroll[1] = Scroller::default();
            self.password = None;
        }
        self.detail = Some(detail);
        self.power_menu = false;
        self.depth.aim(true, now, omega);
    }

    /// Back to the tiles, thrown at `velocity` by a finger or else keeping the speed it has.
    pub(super) fn back(&mut self, velocity: Option<f64>, now: Instant, omega: f64) {
        match velocity {
            Some(velocity) => self.depth.go(false, velocity, now, omega),
            None => self.depth.aim(false, now, omega),
        }
        if let Some((_, reveal)) = &mut self.password {
            reveal.aim(false, now, omega);
        }
    }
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

    /// Each display's control center moves on, and what it shows is watched: the details' lists
    /// only while a detail is in sight.
    pub fn cc_tick(&mut self) {
        let screen = !self.power.display_off && !self.lock.locked;
        let shown = self.panels().filter(|p| p.shown(PanelKind::ControlCenter)).count();
        self.providers_watch(Consumer::ControlCenter, shown);
        let tiles = self.cc_tiles();
        let frame = self.frame;
        for panel in self.panels_mut() {
            let shown = panel.shown(PanelKind::ControlCenter);
            panel.cc.tick(shown, tiles.clone(), frame);
        }
        let seeing = |s: &Self, detail| if screen { s.panels().filter(|p| p.shown(PanelKind::ControlCenter) && p.cc.detail == Some(detail)).count() } else { 0 };
        let (wifi, bluetooth, sound) = (seeing(self, Detail::Wifi), seeing(self, Detail::Bluetooth), seeing(self, Detail::Sound));
        self.providers_watch(Consumer::WifiDetail, wifi);
        self.providers_watch(Consumer::BluetoothDetail, bluetooth);
        self.providers_watch(Consumer::SoundDetail, sound);
        let asking = self.panels().any(|p| p.shown(PanelKind::ControlCenter) && p.cc.password.as_ref().is_some_and(|(_, r)| r.target() > 0.5));
        self.cc_password_follow(asking);
        self.screenshot_tick();
        self.screencast_tick();
    }

    pub(super) fn cc_battery_parts(&self) -> Option<(String, String)> {
        let b = self.providers.battery?;
        let percent = format!("{:.0}%", b.percent);
        let Some(times) = self.providers.power.upower else { return Some((percent, tr!("control-battery-word"))) };
        let charging = b.charge == Charge::Charging;
        let seconds = if charging { times.to_full } else { times.to_empty };
        let rest = match b.charge {
            Charge::Full => tr!("control-battery-full-word"),
            _ if charging && seconds > 0 => tr!("control-battery-charging-until-word", time = duration_words(seconds)),
            _ if charging => tr!("control-battery-charging-word"),
            _ if seconds > 0 => tr!("control-battery-left-word", time = duration_words(seconds)),
            _ => tr!("control-battery-word"),
        };
        Some((percent, rest))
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
        let menus = super::items::MENU_ROWS.each_ref().map(|row| (row.on)(&self.settings));
        let field = self.field.as_ref().filter(|f| f.purpose == crate::field::Purpose::WifiPassword);
        let password_fits = field.is_some_and(|f| self.cc_asked().is_some_and(|n| subline_services::wifi::password_fits(n.security, &f.text)));
        CcFacts { battery: self.cc_battery_text(), battery_parts: self.cc_battery_parts(), tiles: TILES.iter().map(|row| (row.state)(self)).collect::<Vec<_>>(), menus, password: field.map(crate::field::Field::shown), password_fits }
    }

    /// A long press on display `output`'s control center held long enough: a power item does
    /// what it does, a tile opens its detail.
    pub(super) fn cc_held(&mut self, output: &Output, press: LongPress) {
        let Some(i) = self.displays.index(output) else { return };
        let Some(hit) = self.displays.list[i].desk.shell.panel.cc.held(press) else { return };
        self.haptic("tick");
        match hit {
            Hit::Item(item) => {
                if let Act::Held(act) = item.row().act {
                    act(self);
                }
            }
            Hit::Tile(tile) => {
                let (now, omega) = (Instant::now(), self.recognizer.config.spring_omega);
                let cc = &mut self.displays.list[i].desk.shell.panel.cc;
                match (tile.row().detail, tile.row().menu) {
                    (Some(detail), _) => cc.open_detail(detail, now, omega),
                    (None, Some(menu)) => {
                        let reveal = &mut cc.expand[menu as usize];
                        let open = reveal.target() <= 0.5;
                        reveal.aim(open, now, omega);
                    }
                    (None, None) => {}
                }
            }
            _ => {}
        }
        self.request_redraw();
    }

    /// Restart and power off, asked of logind; headless, only told.
    pub(super) fn cc_system(&mut self, command: SystemCommand) {
        tracing::info!(?command, "asked of the system");
        self.power.system = Some(match command {
            SystemCommand::Reboot => "reboot",
            _ => "power-off",
        });
        self.system(command);
    }

    pub fn cc_animating(&self) -> bool {
        let turning = self.providers.turning.iter().any(Option::is_some) && self.providers.watching(crate::providers::Consumer::ControlCenter) > 0;
        turning || self.panels().any(|p| p.cc.animating())
    }
}

/// So that `TILES` and the facts agree.
const _: () = assert!(COUNT == subline_config::CONTROL_CENTER_TILES.len());

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;

    #[test]
    fn only_the_press_holding_an_item_lets_it_go() {
        let mut cc = CcView::default();
        let press = LongPress { at: Instant::now(), after: Duration::from_millis(500) };
        let other = LongPress { at: press.at + Duration::from_millis(1), ..press };
        cc.hold = Some(Hold { hit: Hit::Item(Item::Reboot), press, fired: false });
        assert_eq!(cc.held(other), None, "an older press");
        assert_eq!(cc.held(press), Some(Hit::Item(Item::Reboot)));
        assert_eq!(cc.held(press), None, "once");
        assert!(cc.hold.is_some_and(|h| h.fired), "kept, so its lift is no tap");
    }

    #[test]
    fn away_it_forgets_the_menus_and_the_detail() {
        let now = Instant::now();
        let mut cc = CcView { power_menu: true, keys: true, slider: Some((Slider::Volume, 0.5)), ..CcView::default() };
        cc.open_detail(Detail::Wifi, now, 20.0);
        cc.tick(true, Vec::new(), now);
        assert!(cc.power_menu || cc.detail.is_some());
        assert_eq!(cc.detail_shown(), Some(Detail::Wifi));
        cc.tick(false, Vec::new(), now);
        assert!(!cc.power_menu && !cc.keys && cc.slider.is_none() && cc.detail.is_none());
    }

    #[test]
    fn back_forgets_the_detail_once_the_tiles_are_in() {
        let now = Instant::now();
        let mut cc = CcView::default();
        let later = now + Duration::from_secs(2);
        cc.open_detail(Detail::Bluetooth, now, 20.0);
        assert_eq!(cc.body(), 1);
        cc.tick(true, Vec::new(), later);
        cc.back(None, later, 20.0);
        assert_eq!(cc.body(), 0);
        cc.tick(true, Vec::new(), later);
        assert_eq!(cc.detail, Some(Detail::Bluetooth), "still sliding away");
        cc.tick(true, Vec::new(), later + Duration::from_secs(5));
        assert_eq!(cc.detail, None);
    }

    #[test]
    fn going_back_on_the_way_in_keeps_the_speed() {
        let now = Instant::now();
        let mut cc = CcView::default();
        cc.open_detail(Detail::Wifi, now, 20.0);
        let soon = now + Duration::from_millis(30);
        let (value, velocity) = (cc.depth.value(soon), cc.depth.slide.motion.velocity(soon));
        assert!(velocity > 1.0);
        cc.back(None, soon, 20.0);
        assert!((cc.depth.value(soon) - value).abs() < 1e-9 && (cc.depth.slide.motion.velocity(soon) - velocity).abs() < 1e-9, "no jump in place or speed");
        assert_eq!(cc.depth.target(), 0.0);
        cc.open_detail(Detail::Wifi, soon, 20.0);
        assert!((cc.depth.slide.motion.velocity(soon) - velocity).abs() < 1e-9, "nor turning in again");
    }
}
