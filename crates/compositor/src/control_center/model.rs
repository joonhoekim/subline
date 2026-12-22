use std::time::Instant;
use subline_config::KeyboardShow;

use smithay::output::Output;
use subline_i18n::tr;
use subline_sysinfo::Charge;

use super::Detail;
use super::items::{HeaderButton, PowerAct, PowerItem, Slider};
use super::tiles::{COUNT, TILES, Tile};
use crate::{
    awake::Keeper,
    motion::{Reveal, Scroller},
    panel::{PanelKind, Way},
    providers::{Consumer, SystemCommand},
    state::Subline,
    time::duration_words,
    touch::{LongPress, TouchTrack},
};

#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) enum Hit {
    Button(HeaderButton),
    Tile(Tile),
    Slider(Slider),
    /// The › at a slider's end.
    More(Detail),
    /// The volume's name: the sound off and on.
    Mute,
    Media(&'static str),
    Item(PowerItem),
    /// Back from a detail to the tiles.
    Back,
    /// The detail's own on and off.
    Switch(Detail),
    /// A detail's row, by its place.
    Row(usize),
    /// A page of the tiles, by its dot.
    Page(usize),
    /// A step row's − (false) or +, by the row's place.
    Step(usize, bool),
}

/// What the control center shows of the rest of the shell, made for drawing it.
#[derive(Debug, Clone, Default)]
pub struct CcFacts {
    /// The percent, and the rest in words under it.
    pub battery: Option<(String, String)>,
    /// Each tile's state, by its place in `TILES`.
    pub tiles: Vec<(Option<bool>, String)>,
}

/// What a detail's rows need of the machine: without it they are left out.
#[derive(Debug, Clone, Copy, Default)]
pub(super) struct Has {
    /// Vibration motors.
    pub motors: bool,
    /// The scale of the display the panel is on.
    pub scale: f64,
}

/// How long after the last step the scale is set.
const SCALE_SETTLE: std::time::Duration = std::time::Duration::from_millis(600);

/// A long press under way: a power item to be held, or a tile whose detail it opens.
#[derive(Debug, Clone, Copy)]
pub(super) struct Hold {
    pub hit: Hit,
    pub press: LongPress,
    /// It came: the lift that follows is no tap.
    pub fired: bool,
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
    /// The tile it landed on: a tile that came meanwhile moves the others.
    pub tile: Option<Tile>,
    /// It landed on a glide and stopped it: no tap.
    pub caught: bool,
    /// The tiles' page when it landed, and whether it turns the pages.
    pub page: f64,
    pub turning: bool,
}

/// A display's control center as it is shown and touched there.
#[derive(Default)]
pub struct CcView {
    pub(super) power_menu: bool,
    /// The power menu came from the keyboard: its buttons show their keys.
    pub(super) keys: bool,
    pub(super) slider: Option<(Slider, f64)>,
    pub(super) hold: Option<Hold>,
    /// The sliders' names' column, as wide as the language's names want, and that language.
    pub(super) label_w: Option<(subline_i18n::Lang, i32)>,
    /// The tiles shown, in order.
    pub(super) tiles: Vec<Tile>,
    /// The detail open, or going away.
    pub(super) detail: Option<Detail>,
    /// 0 the tiles, 1 the detail; between while it slides.
    pub(super) depth: Reveal,
    pub(super) touch: Option<CcTouch>,
    /// The tiles' body and the detail's, each scrolled on its own.
    pub(super) scroll: [Scroller; 2],
    /// Which page of the tiles shows, in pages: between two while it turns.
    pub(super) page: Scroller,
    /// How many pages the tiles take.
    pub(super) pages: usize,
    /// When the wheel last turned a page.
    pub(super) wheeled: Option<Instant>,
    /// What this machine has that a detail's rows depend on.
    pub(super) has: Has,
    /// What keeps the machine awake, as its detail names it.
    pub(super) keepers: Vec<Keeper>,
    /// The scale stepped to and when: set once no step has come for a while, so the rows do
    /// not move from under the finger between two steps.
    pub(super) scale_wanted: Option<(f64, Instant)>,
    /// The hotspot's detail shows its password as it is, until the detail is opened again.
    pub(super) hotspot_peek: bool,
}

impl CcView {
    /// Away, it forgets the power menu, the slider held and the detail.
    fn tick(
        &mut self,
        shown: bool,
        tiles: Vec<Tile>,
        per_page: usize,
        has: Has,
        now: Instant,
        omega: f64,
    ) {
        if !shown {
            *self = CcView {
                label_w: self.label_w,
                has,
                ..CcView::default()
            };
            return;
        }
        self.has = has;
        self.pages = tiles.len().div_ceil(per_page).max(1);
        self.tiles = tiles;
        let last = (self.pages - 1) as f64;
        if self.page.slide.target > last {
            self.page.slide.aim(last, now, omega);
        }
        self.page.slide.settled(now, crate::motion::SETTLED);
        self.depth.settled(now, crate::motion::SETTLED);
        if self.depth.target() == 0.0 && !self.depth.is_moving() && !self.depth.is_held() {
            self.detail = None;
            self.scroll[1] = Scroller::default();
        }
        for scroll in &mut self.scroll {
            scroll.slide.settled(now, crate::motion::SETTLED_PX);
        }
    }

    /// The scale stepped to, once no step has come for a while or the panel is no longer shown:
    /// taken, to be set.
    pub(super) fn scale_due(&mut self, shown: bool, now: Instant) -> Option<f64> {
        self.scale_wanted
            .take_if(|(_, at)| !shown || now.saturating_duration_since(*at) >= SCALE_SETTLE)
            .map(|(scale, _)| scale)
    }

    /// Long press `press` held long enough: what it holds, if the press is still the one
    /// holding it.
    fn held(&mut self, press: LongPress) -> Option<Hit> {
        let hold = self
            .hold
            .as_mut()
            .filter(|h| h.press == press && !h.fired)?;
        hold.fired = true;
        Some(hold.hit)
    }

    fn animating(&self) -> bool {
        self.hold.is_some_and(|h| !h.fired)
            || self.depth.is_moving()
            || self.scroll.iter().any(|s| s.slide.motion.is_moving())
            || self.page.slide.motion.is_moving()
            || self.scale_wanted.is_some()
    }

    /// A finger that held a turning page without turning it lifts: on to the nearer page.
    pub(super) fn page_settle(&mut self, now: Instant, omega: f64) {
        if self.page.slide.is_held() {
            let to = self
                .page
                .value(now)
                .round()
                .clamp(0.0, self.pages.saturating_sub(1) as f64);
            self.page.slide.go(to, 0.0, now, omega);
        }
    }

    /// The page shown, or the nearer of two while it turns.
    pub(super) fn page_now(&self, now: Instant) -> usize {
        (self.page.value(now).round().max(0.0) as usize).min(self.pages.saturating_sub(1))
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
        self.detail
            .filter(|_| self.depth.target() > 0.5 || self.depth.is_held())
    }

    /// Whose body a finger scrolls: the detail's once it is (coming) in.
    pub(super) fn body(&self) -> usize {
        usize::from(self.detail.is_some() && self.depth.target() > 0.5)
    }

    pub(super) fn open_detail(&mut self, detail: Detail, now: Instant, omega: f64) {
        if self.detail != Some(detail) {
            self.scroll[1] = Scroller::default();
        }
        self.detail = Some(detail);
        self.hotspot_peek = false;
        self.power_menu = false;
        self.depth.aim(true, now, omega);
    }

    /// Back to the tiles, thrown at `velocity` by a finger or else keeping the speed it has.
    pub(super) fn back(&mut self, velocity: Option<f64>, now: Instant, omega: f64) {
        match velocity {
            Some(velocity) => self.depth.go(false, velocity, now, omega),
            None => self.depth.aim(false, now, omega),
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

    /// Control center opened on the display at hand, at `detail` if one is named; open already
    /// (at that detail, or at the tiles for none), it goes in.
    pub fn cc_open_at(&mut self, detail: Option<Detail>) {
        let (now, omega) = (Instant::now(), self.recognizer.config.spring_omega);
        let panel = &mut self.displays.desk_mut().shell.panel;
        let open = panel.is_open(PanelKind::ControlCenter);
        if open && panel.cc.detail_shown() == detail {
            panel.settle(PanelKind::ControlCenter, false, now, omega);
            return;
        }
        panel.settle(PanelKind::ControlCenter, true, now, omega);
        match detail {
            Some(detail) => panel.cc.open_detail(detail, now, omega),
            None => panel.cc.back(None, now, omega),
        }
    }

    /// Each display's control center moves on, and what it shows is watched: the details' lists
    /// only while a detail is in sight.
    pub fn cc_tick(&mut self) {
        let screen = self.shell_seen();
        let shown = self
            .panels()
            .filter(|p| p.shown(PanelKind::ControlCenter))
            .count();
        self.providers_watch(Consumer::ControlCenter, shown);
        let tiles = if shown > 0 {
            self.cc_tiles()
        } else {
            Vec::new()
        };
        let (frame, omega) = (self.frame, self.recognizer.config.spring_omega);
        let per_page = super::view::per_page(&self.settings);
        let motors = self.feedback.haptics.has_motors();
        let mut scales = Vec::new();
        let keepers = if shown > 0 {
            self.keepers()
        } else {
            Vec::new()
        };
        for display in &mut self.displays.list {
            let panel = &mut display.desk.shell.panel;
            let shown = panel.shown(PanelKind::ControlCenter);
            let due = panel.cc.scale_due(shown, frame);
            if let Some(scale) = due {
                scales.push(subline_ipc::OutputChange {
                    name: display.output.name(),
                    scale: Some(scale),
                    ..Default::default()
                });
            }
            // What was just asked for is shown until the display has it, a turn of the loop on.
            let has = Has {
                motors,
                scale: due.unwrap_or_else(|| display.output.current_scale().fractional_scale()),
            };
            panel.cc.keepers.clone_from(&keepers);
            panel
                .cc
                .tick(shown, tiles.clone(), per_page, has, frame, omega);
        }
        if !scales.is_empty() {
            use smithay::reexports::calloop::timer::{TimeoutAction, Timer};
            // Setting a display up is the backend's: asked of it once this tick is over.
            let _ = self
                .loop_handle
                .insert_source(Timer::immediate(), move |_, _, state| {
                    if let Err(err) = state.outputs_set(&scales, false) {
                        tracing::warn!(%err, "control center: scale");
                    }
                    TimeoutAction::Drop
                });
        }
        let seeing = |s: &Self, detail| {
            if screen {
                s.panels()
                    .filter(|p| p.shown(PanelKind::ControlCenter) && p.cc.detail == Some(detail))
                    .count()
            } else {
                0
            }
        };
        let (wifi, bluetooth, sound, display) = (
            seeing(self, Detail::Wifi),
            seeing(self, Detail::Bluetooth),
            seeing(self, Detail::Sound),
            seeing(self, Detail::Display),
        );
        self.providers_watch(Consumer::WifiDetail, wifi);
        self.providers_watch(Consumer::BluetoothDetail, bluetooth);
        self.providers_watch(Consumer::SoundDetail, sound);
        self.providers_watch(Consumer::DisplayDetail, display);
        self.screenshot_tick();
        self.screencast_tick();
    }

    pub(super) fn cc_battery(&self) -> Option<(String, String)> {
        let b = self.providers.battery?;
        let percent = format!("{:.0}%", b.percent);
        let Some(times) = self.providers.power.upower else {
            return Some((percent, tr!("control-battery-word")));
        };
        let charging = b.charge == Charge::Charging;
        let seconds = if charging {
            times.to_full
        } else {
            times.to_empty
        };
        let rest = match b.charge {
            Charge::Full => tr!("control-battery-full-word"),
            _ if charging && seconds > 0 => tr!(
                "control-battery-charging-until-word",
                time = duration_words(seconds)
            ),
            _ if charging => tr!("control-battery-charging-word"),
            _ if seconds > 0 => tr!("control-battery-left-word", time = duration_words(seconds)),
            _ => tr!("control-battery-word"),
        };
        Some((percent, rest))
    }

    /// What the keyboard tile shows: whether the keyboard is up, and when it comes by itself.
    pub(super) fn cc_keyboard_state(&self) -> (Option<bool>, String) {
        let when = match (
            self.settings.chosen("keyboard.show"),
            self.input.keyboard_attached,
        ) {
            (KeyboardShow::Auto, true) => tr!("control-keyboard-auto-attached"),
            (KeyboardShow::Auto, false) => tr!("control-keyboard-auto-detached"),
            (KeyboardShow::Typing, _) => tr!("control-keyboard-on-input"),
            (KeyboardShow::Manual, _) => tr!("control-keyboard-on-request"),
        };
        (Some(self.osk.is_up()), when)
    }

    pub fn cc_facts(&self) -> CcFacts {
        CcFacts {
            battery: self.cc_battery(),
            tiles: TILES
                .iter()
                .map(|row| (row.state)(self))
                .collect::<Vec<_>>(),
        }
    }

    /// A long press on display `output`'s control center held long enough: a power item does
    /// what it does, a tile opens its detail.
    pub(super) fn cc_held(&mut self, output: &Output, press: LongPress) {
        let Some(i) = self.displays.index(output) else {
            return;
        };
        let Some(hit) = self.displays.list[i].desk.shell.panel.cc.held(press) else {
            return;
        };
        self.cue(crate::feedback::Cue::Tick);
        match hit {
            Hit::Item(item) => {
                if let PowerAct::Held(act) = item.row().act {
                    act(self);
                }
            }
            Hit::Tile(tile) => {
                let (now, omega) = (Instant::now(), self.recognizer.config.spring_omega);
                let cc = &mut self.displays.list[i].desk.shell.panel.cc;
                if let Some(detail) = super::tiles::tile_row(tile).detail {
                    cc.open_detail(detail, now, omega);
                }
            }
            _ => {}
        }
        self.request_redraw();
    }

    /// Restart and power off, asked of logind; headless, only told.
    pub fn cc_system(&mut self, command: SystemCommand) {
        tracing::info!(?command, "asked of the system");
        self.power.system = Some(match command {
            SystemCommand::Reboot => "reboot",
            _ => "power-off",
        });
        self.system(command);
    }

    pub fn cc_animating(&self) -> bool {
        let turning = self.providers.turning.iter().any(Option::is_some)
            && self
                .providers
                .watching(crate::providers::Consumer::ControlCenter)
                > 0;
        turning || self.panels().any(|p| p.cc.animating())
    }
}

/// So that `TILES` and the facts agree.
const _: () = assert!(COUNT == subline_config::ControlTile::NAMES.len());

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;

    #[test]
    fn a_stepped_scale_waits_for_the_steps_to_stop() {
        let at = Instant::now();
        let mut cc = CcView {
            scale_wanted: Some((1.25, at)),
            ..CcView::default()
        };
        assert_eq!(
            cc.scale_due(true, at + SCALE_SETTLE - Duration::from_millis(1)),
            None,
            "another step may come"
        );
        cc.scale_wanted = Some((1.5, at + Duration::from_millis(400)));
        assert_eq!(
            cc.scale_due(true, at + SCALE_SETTLE),
            None,
            "a step in between starts the wait again"
        );
        assert_eq!(
            cc.scale_due(true, at + Duration::from_millis(400) + SCALE_SETTLE),
            Some(1.5)
        );
        assert_eq!(
            cc.scale_due(true, at + Duration::from_secs(9)),
            None,
            "taken once"
        );
        cc.scale_wanted = Some((2.0, at));
        assert_eq!(
            cc.scale_due(false, at),
            Some(2.0),
            "at once when the panel goes"
        );
    }

    #[test]
    fn only_the_press_holding_an_item_lets_it_go() {
        let mut cc = CcView::default();
        let press = LongPress {
            at: Instant::now(),
            after: Duration::from_millis(500),
        };
        let other = LongPress {
            at: press.at + Duration::from_millis(1),
            ..press
        };
        cc.hold = Some(Hold {
            hit: Hit::Item(PowerItem::Reboot),
            press,
            fired: false,
        });
        assert_eq!(cc.held(other), None, "an older press");
        assert_eq!(cc.held(press), Some(Hit::Item(PowerItem::Reboot)));
        assert_eq!(cc.held(press), None, "once");
        assert!(
            cc.hold.is_some_and(|h| h.fired),
            "kept, so its lift is no tap"
        );
    }

    #[test]
    fn away_it_forgets_the_menus_and_the_detail() {
        let now = Instant::now();
        let mut cc = CcView {
            power_menu: true,
            keys: true,
            slider: Some((Slider::Volume, 0.5)),
            ..CcView::default()
        };
        cc.open_detail(Detail::Wifi, now, 20.0);
        cc.tick(true, Vec::new(), 12, Has::default(), now, 20.0);
        assert!(cc.power_menu || cc.detail.is_some());
        assert_eq!(cc.detail_shown(), Some(Detail::Wifi));
        cc.tick(false, Vec::new(), 12, Has::default(), now, 20.0);
        assert!(!cc.power_menu && !cc.keys && cc.slider.is_none() && cc.detail.is_none());
    }

    #[test]
    fn back_forgets_the_detail_once_the_tiles_are_in() {
        let now = Instant::now();
        let mut cc = CcView::default();
        let later = now + Duration::from_secs(2);
        cc.open_detail(Detail::Bluetooth, now, 20.0);
        assert_eq!(cc.body(), 1);
        cc.tick(true, Vec::new(), 12, Has::default(), later, 20.0);
        cc.back(None, later, 20.0);
        assert_eq!(cc.body(), 0);
        cc.tick(true, Vec::new(), 12, Has::default(), later, 20.0);
        assert_eq!(cc.detail, Some(Detail::Bluetooth), "still sliding away");
        cc.tick(
            true,
            Vec::new(),
            12,
            Has::default(),
            later + Duration::from_secs(5),
            20.0,
        );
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
        assert!(
            (cc.depth.value(soon) - value).abs() < 1e-9
                && (cc.depth.slide.motion.velocity(soon) - velocity).abs() < 1e-9,
            "no jump in place or speed"
        );
        assert_eq!(cc.depth.target(), 0.0);
        cc.open_detail(Detail::Wifi, soon, 20.0);
        assert!(
            (cc.depth.slide.motion.velocity(soon) - velocity).abs() < 1e-9,
            "nor turning in again"
        );
    }
}
