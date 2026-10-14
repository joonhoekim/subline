//! What the shell shows of the system: one typed snapshot per domain, one source per fact, read
//! only as often as whoever shows it needs while it is shown.
//!
//! Four threads feed the snapshots: `control` (D-Bus services and `wpctl`, and every command),
//! `sampler` (sysfs and /proc through subline-sysinfo), `media` (MPRIS signals) and `calendar`
//! (a vdir of iCalendar files, the days in sight). The first two wake on a [`Schedule`] made
//! from the [`Interest`] of the consumers being shown.

pub mod calendar;
pub mod control;
pub mod light;
pub mod logind;
pub mod media;
mod sampler;
mod trends;

use std::{
    sync::{Arc, mpsc},
    time::{Duration, Instant},
};

use smithay::reexports::calloop::{LoopHandle, channel};
use subline_sysinfo as sysinfo;

pub use calendar::Agenda;
pub use control::SystemCommand;
pub use media::{Media, MediaCommand, Player};
pub use sampler::MonitorSample;
pub use trends::{HISTORY, Trends};

use crate::state::Subline;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Consumer {
    Strip,
    ControlCenter,
    /// The panel's system monitor tab.
    Monitor,
    /// The panel's media tab.
    Media,
    /// The panel's calendar tab.
    Calendar,
    BatteryWarning,
    /// The own lock screen.
    Lock,
}

impl Consumer {
    const ALL: [Consumer; 7] = [Consumer::Strip, Consumer::ControlCenter, Consumer::Monitor, Consumer::Media, Consumer::Calendar, Consumer::BatteryWarning, Consumer::Lock];

    /// What it shows, and how fresh it needs that while shown.
    fn wants(self) -> (&'static [Domain], Duration) {
        use Domain::*;
        match self {
            Consumer::Strip => (&[Battery, Backlight, Network, Bluetooth], Duration::from_secs(5)),
            Consumer::ControlCenter => (&[Battery, Backlight, Network, Bluetooth, Audio, Power, Media], Duration::from_secs(2)),
            Consumer::Monitor => (&[Monitor, Battery], Duration::from_secs(1)),
            Consumer::Media => (&[Media], Duration::from_secs(1)),
            Consumer::Calendar => (&[Calendar], Duration::from_secs(60)),
            Consumer::BatteryWarning => (&[Battery], Duration::from_secs(10)),
            Consumer::Lock => (&[Battery], Duration::from_secs(30)),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Domain {
    /// Percent and charging, from sysfs.
    Battery,
    Backlight,
    /// Wi-Fi radio, connection, whether Wi-Fi is up and its signal, from NetworkManager (sysfs
    /// without it).
    Network,
    /// The adapter's power and whether a device is connected, from BlueZ (sysfs without it).
    Bluetooth,
    Audio,
    /// Power profile, and UPower's time to empty or full.
    Power,
    /// MPRIS; it comes by signals, so its period only says someone shows it.
    Media,
    Monitor,
    /// A vdir's events; read for the days in sight, and when its files change.
    Calendar,
}

const DOMAINS: usize = 9;
const ALL_DOMAINS: [Domain; DOMAINS] = [
    Domain::Battery,
    Domain::Backlight,
    Domain::Network,
    Domain::Bluetooth,
    Domain::Audio,
    Domain::Power,
    Domain::Media,
    Domain::Monitor,
    Domain::Calendar,
];

/// How often each domain is to be read; None while nobody shows it.
pub type Periods = [Option<Duration>; DOMAINS];

/// How many of each consumer are being shown (a panel open on two displays counts two).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Interest {
    counts: [usize; Consumer::ALL.len()],
}

impl Interest {
    /// Whether that changed anything.
    pub fn set(&mut self, consumer: Consumer, count: usize) -> bool {
        let i = Consumer::ALL.iter().position(|c| *c == consumer).unwrap_or(0);
        std::mem::replace(&mut self.counts[i], count) != count
    }

    pub fn count(&self, consumer: Consumer) -> usize {
        Consumer::ALL.iter().position(|c| *c == consumer).map_or(0, |i| self.counts[i])
    }

    pub fn period(&self, domain: Domain) -> Option<Duration> {
        Consumer::ALL.iter().zip(self.counts).filter(|(_, n)| *n > 0).filter_map(|(c, _)| {
            let (domains, period) = c.wants();
            domains.contains(&domain).then_some(period)
        }).min()
    }

    pub fn watched(&self, domain: Domain) -> bool {
        self.period(domain).is_some()
    }

    /// Only the domains in `of`; the rest are left unread.
    pub fn periods(&self, of: &[Domain]) -> Periods {
        ALL_DOMAINS.map(|d| self.period(d).filter(|_| of.contains(&d)))
    }
}

/// When each domain is next due, on a worker thread.
#[derive(Debug, Clone, Default)]
pub struct Schedule {
    periods: Periods,
    due: [Option<Instant>; DOMAINS],
}

impl Schedule {
    /// A domain that starts being watched, or more often, is read at once.
    pub fn set(&mut self, periods: Periods, now: Instant) {
        for (i, (old, new)) in self.periods.iter().zip(periods).enumerate() {
            self.due[i] = match (*old, new) {
                (_, None) => None,
                (None, Some(_)) => Some(now),
                (Some(old), Some(new)) if new < old => Some(now),
                (Some(_), Some(new)) => self.due[i].map(|d| d.min(now + new)),
            };
        }
        self.periods = periods;
    }

    pub fn period(&self, domain: Domain) -> Option<Duration> {
        self.periods[domain as usize]
    }

    pub fn next(&self) -> Option<Instant> {
        self.due.iter().flatten().min().copied()
    }

    /// How long a worker may sleep; long when nothing is watched.
    pub fn wait(&self, now: Instant) -> Duration {
        self.next().map_or(Duration::from_secs(3600), |t| t.saturating_duration_since(now))
    }

    /// The domains due by `now`, each then put off by its period.
    pub fn take_due(&mut self, now: Instant) -> Vec<Domain> {
        let mut out = Vec::new();
        for (i, domain) in ALL_DOMAINS.into_iter().enumerate() {
            if let (Some(due), Some(period)) = (self.due[i], self.periods[i])
                && due <= now
            {
                self.due[i] = Some(now + period);
                out.push(domain);
            }
        }
        out
    }
}

/// After the shell sets the brightness, readings are not believed for a while: the backlight is
/// still getting there.
const BRIGHTNESS_HOLD: Duration = Duration::from_secs(5);

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Network {
    /// The Wi-Fi radio; None without NetworkManager.
    pub wifi: Option<bool>,
    /// The primary connection's name.
    pub connection: Option<String>,
    /// A Wi-Fi connection is up.
    pub wifi_up: bool,
    /// There is a Wi-Fi device.
    pub wireless: bool,
    /// Its signal, 0..100, while up; None where nothing tells it.
    pub signal: Option<u8>,
    /// Wi-Fi is on its way up.
    pub connecting: bool,
}

#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Bluetooth {
    /// The adapter's power; None without an adapter (or BlueZ).
    pub on: Option<bool>,
    /// A device is connected.
    pub connected: bool,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Audio {
    pub volume: Option<f64>,
    pub muted: bool,
    /// The default source's mute; None where it cannot be read.
    pub mic_muted: Option<bool>,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Power {
    pub saver: Option<bool>,
    /// None without UPower or its battery.
    pub upower: Option<Times>,
}

/// UPower's estimates [s]; 0 where it has none.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Times {
    pub to_empty: i64,
    pub to_full: i64,
}

#[derive(Debug, Clone)]
pub enum Update {
    Battery(Option<sysinfo::Battery>),
    Backlight(Option<f64>),
    Network(Network),
    Bluetooth(Bluetooth),
    Audio(Audio),
    Power(Power),
    Media(Media),
    Monitor(Box<MonitorSample>),
    Calendar(Arc<Agenda>),
}

impl Update {
    fn domain(&self) -> Domain {
        match self {
            Update::Battery(_) => Domain::Battery,
            Update::Backlight(_) => Domain::Backlight,
            Update::Network(_) => Domain::Network,
            Update::Bluetooth(_) => Domain::Bluetooth,
            Update::Audio(_) => Domain::Audio,
            Update::Power(_) => Domain::Power,
            Update::Media(_) => Domain::Media,
            Update::Monitor(_) => Domain::Monitor,
            Update::Calendar(_) => Domain::Calendar,
        }
    }
}

/// The domains each thread reads. Without the control thread (headless, the greeter) the sampler
/// reads the network and Bluetooth from sysfs.
const CONTROL: [Domain; 4] = [Domain::Network, Domain::Bluetooth, Domain::Audio, Domain::Power];
const SAMPLER: [Domain; 3] = [Domain::Battery, Domain::Backlight, Domain::Monitor];
const SAMPLER_ALONE: [Domain; 5] = [Domain::Battery, Domain::Backlight, Domain::Monitor, Domain::Network, Domain::Bluetooth];

pub struct Providers {
    pub battery: Option<sysinfo::Battery>,
    backlight: Option<f64>,
    backlight_set: Option<Instant>,
    pub network: Network,
    pub bluetooth: Bluetooth,
    pub audio: Audio,
    pub power: Power,
    pub media: Media,
    /// The player picked in the media tab, and when.
    chosen: Option<(String, Instant)>,
    /// The monitor's latest sample and its graphs, while the system tab is in sight.
    pub monitor: Option<MonitorSample>,
    pub trends: Trends,
    /// What the calendar tab shows, and the days last asked for.
    pub calendar: Arc<Agenda>,
    calendar_days: Option<(subline_calendar::NaiveDate, subline_calendar::NaiveDate)>,
    calendar_wants: Option<mpsc::Sender<calendar::Message>>,
    interest: Interest,
    control: Option<mpsc::Sender<control::Message>>,
    media_calls: Option<mpsc::Sender<media::Call>>,
    sampler: Option<mpsc::Sender<Periods>>,
}

impl Default for Providers {
    fn default() -> Self {
        Self {
            battery: None,
            backlight: None,
            backlight_set: None,
            network: Network::default(),
            bluetooth: Bluetooth::default(),
            audio: Audio::default(),
            power: Power::default(),
            media: Media::default(),
            chosen: None,
            monitor: None,
            trends: Trends::default(),
            calendar: Arc::default(),
            calendar_days: None,
            calendar_wants: None,
            interest: Interest::default(),
            control: None,
            media_calls: None,
            sampler: None,
        }
    }
}

impl Providers {
    /// Whether there is a control thread to take it.
    pub fn send(&self, command: SystemCommand) -> bool {
        self.control.as_ref().is_some_and(|tx| tx.send(control::Message::Command(command)).is_ok())
    }

    /// The player shown and commanded.
    pub fn active_player(&self) -> Option<&Player> {
        self.media.active_with(self.chosen.as_ref().map(|(p, at)| (p.as_str(), *at)))
    }

    /// Made the active player until another starts playing.
    pub fn choose_player(&mut self, player: &str) {
        self.chosen = Some((player.to_owned(), Instant::now()));
    }

    /// To the active player.
    pub fn media_command(&self, command: MediaCommand) {
        if let Some(player) = self.active_player() {
            self.media_command_to(player, command);
        }
    }

    pub fn media_command_to(&self, player: &Player, command: MediaCommand) {
        if let Some(tx) = &self.media_calls {
            let _ = tx.send(media::Call { player: player.player.clone(), track: player.track.clone(), command });
        }
    }

    /// The days the calendar tab shows anywhere, `from..to`; None while it is not in sight.
    pub fn calendar_want(&mut self, days: Option<(subline_calendar::NaiveDate, subline_calendar::NaiveDate)>) {
        if self.calendar_days == days {
            return;
        }
        self.calendar_days = days;
        if let Some(tx) = &self.calendar_wants {
            let _ = tx.send(calendar::Message::Want(days));
        }
    }

    /// How many show `consumer` now.
    pub fn watching(&self, consumer: Consumer) -> usize {
        self.interest.count(consumer)
    }

    /// 0..1 of the backlight's range.
    pub fn brightness(&self) -> Option<f64> {
        self.backlight
    }

    /// Shown at once; the backlight follows on the control thread.
    pub fn set_brightness(&mut self, value: f64) {
        self.backlight = Some(value);
        self.backlight_set = Some(Instant::now());
        self.send(SystemCommand::Brightness(value));
    }

    fn retime(&self) {
        if let Some(tx) = &self.control {
            let _ = tx.send(control::Message::Periods(self.interest.periods(&CONTROL)));
        }
        if let Some(tx) = &self.sampler {
            let _ = tx.send(self.interest.periods(if self.control.is_some() { &SAMPLER } else { &SAMPLER_ALONE }));
        }
    }

    /// Whether it differs from what was there.
    fn apply(&mut self, update: Update) -> bool {
        fn put<T: PartialEq>(slot: &mut T, value: T) -> bool {
            let changed = *slot != value;
            *slot = value;
            changed
        }
        match update {
            Update::Battery(b) => put(&mut self.battery, b),
            Update::Backlight(b) => {
                if self.backlight_set.is_some_and(|t| t.elapsed() < BRIGHTNESS_HOLD) {
                    return false;
                }
                self.backlight_set = None;
                put(&mut self.backlight, b)
            }
            Update::Network(n) => put(&mut self.network, n),
            Update::Bluetooth(b) => put(&mut self.bluetooth, b),
            Update::Audio(a) => put(&mut self.audio, a),
            Update::Power(p) => put(&mut self.power, p),
            Update::Media(m) => put(&mut self.media, m),
            Update::Calendar(a) => {
                let changed = *self.calendar != *a;
                self.calendar = a;
                changed
            }
            Update::Monitor(sample) => {
                if self.interest.watched(Domain::Monitor) {
                    self.trends.push(&sample);
                    self.monitor = Some(*sample);
                }
                true
            }
        }
    }

    fn watch(&mut self, consumer: Consumer, count: usize) {
        if !self.interest.set(consumer, count) {
            return;
        }
        // TODO(미결): whether the monitor keeps sampling slowly while hidden, so its graphs are not
        // empty when it opens. For now it stops and forgets.
        if !self.interest.watched(Domain::Monitor) {
            self.monitor = None;
            self.trends.clear();
        }
        self.retime();
    }
}

/// Where /sys and /proc are read: SUBLINE_SYSINFO_ROOT, so a test sees a machine that stays as
/// it is (a tree of its own), or "/".
pub fn root() -> sysinfo::Root {
    std::env::var_os("SUBLINE_SYSINFO_ROOT").map_or_else(sysinfo::Root::default, sysinfo::Root::new)
}

impl Subline {
    /// The sysfs side, which the strip needs from the first frame.
    pub fn providers_start(&mut self, handle: &LoopHandle<'static, crate::state::State>) {
        let tx = updates(handle);
        let root = root();
        for update in [Domain::Battery, Domain::Backlight, Domain::Network].into_iter().filter_map(|d| sampler::read(&root, d)) {
            self.providers.apply(update);
        }
        self.providers.sampler = Some(sampler::start(root, tx));
        self.providers.watch(Consumer::Strip, 1);
        self.providers.retime();
    }

    /// The D-Bus side: services and their commands.
    pub fn providers_control_start(&mut self) {
        let tx = updates(&self.loop_handle);
        self.providers.control = Some(control::start(tx));
        self.providers.retime();
    }

    /// MPRIS players on the session bus, and commands to them.
    pub fn providers_media_start(&mut self) {
        self.providers.media_calls = Some(media::start(updates(&self.loop_handle)));
    }

    /// The calendars of the vdir, read while the calendar tab is in sight.
    pub fn providers_calendar_start(&mut self) {
        self.providers.calendar_wants = Some(calendar::start(updates(&self.loop_handle)));
    }

    /// How many of `consumer` are shown now; called whenever that may have changed.
    pub fn providers_watch(&mut self, consumer: Consumer, count: usize) {
        self.providers.watch(consumer, count);
    }

    fn providers_update(&mut self, update: Update) {
        let domain = update.domain();
        if self.providers.apply(update) && self.providers.interest.watched(domain) {
            self.request_redraw();
        }
    }
}

fn updates(handle: &LoopHandle<'static, crate::state::State>) -> channel::Sender<Update> {
    let (tx, rx) = channel::channel();
    let _ = handle.insert_source(rx, |event, _, state| {
        if let channel::Event::Msg(update) = event {
            state.providers_update(update);
        }
    });
    tx
}

#[cfg(test)]
mod tests {
    use super::*;

    const S: fn(u64) -> Option<Duration> = |s| Some(Duration::from_secs(s));

    #[test]
    fn the_most_eager_consumer_sets_the_period() {
        let mut interest = Interest::default();
        assert_eq!(interest.period(Domain::Battery), None);
        assert!(interest.set(Consumer::Strip, 1));
        assert!(!interest.set(Consumer::Strip, 1), "the same again changes nothing");
        assert_eq!(interest.period(Domain::Battery), S(5));
        assert_eq!(interest.period(Domain::Audio), None, "the strip does not show it");
        interest.set(Consumer::ControlCenter, 2);
        assert_eq!(interest.period(Domain::Battery), S(2));
        assert_eq!(interest.period(Domain::Bluetooth), S(2));
        interest.set(Consumer::ControlCenter, 0);
        assert_eq!(interest.period(Domain::Battery), S(5));
        assert_eq!(interest.period(Domain::Monitor), None, "the monitor is off unless watched");
        interest.set(Consumer::Monitor, 1);
        assert_eq!(interest.period(Domain::Monitor), S(1));
        let periods = interest.periods(&CONTROL);
        assert_eq!(periods[Domain::Network as usize], S(5));
        assert_eq!(periods[Domain::Battery as usize], None, "another thread's");
    }

    #[test]
    fn schedule_reads_at_once_when_wanted_sooner() {
        let now = Instant::now();
        let mut interest = Interest::default();
        interest.set(Consumer::Strip, 1);
        let mut schedule = Schedule::default();
        assert_eq!(schedule.wait(now), Duration::from_secs(3600));
        schedule.set(interest.periods(&SAMPLER), now);
        assert_eq!(schedule.take_due(now), [Domain::Battery, Domain::Backlight]);
        assert!(schedule.take_due(now + Duration::from_secs(4)).is_empty());
        assert_eq!(schedule.wait(now + Duration::from_secs(4)), Duration::from_secs(1));
        assert_eq!(schedule.take_due(now + Duration::from_secs(5)), [Domain::Battery, Domain::Backlight]);

        let later = now + Duration::from_secs(6);
        interest.set(Consumer::ControlCenter, 1);
        schedule.set(interest.periods(&SAMPLER), later);
        assert_eq!(schedule.take_due(later), [Domain::Battery, Domain::Backlight], "the panel opened");
        interest.set(Consumer::ControlCenter, 0);
        schedule.set(interest.periods(&SAMPLER), later);
        assert_eq!(schedule.take_due(later + Duration::from_secs(2)).len(), 2, "what was due still is");
        assert!(schedule.take_due(later + Duration::from_secs(6)).is_empty(), "then the strip's pace");
        assert_eq!(schedule.take_due(later + Duration::from_secs(7)).len(), 2);

        interest.set(Consumer::Strip, 0);
        schedule.set(interest.periods(&SAMPLER), later);
        assert_eq!(schedule.next(), None);
    }

    #[test]
    fn monitor_samples_only_while_watched() {
        let mut p = Providers::default();
        p.apply(Update::Monitor(Box::default()));
        assert_eq!((p.monitor.is_some(), p.trends.cpu.len()), (false, 0));
        p.watch(Consumer::Monitor, 1);
        p.apply(Update::Monitor(Box::default()));
        p.apply(Update::Monitor(Box::default()));
        assert_eq!((p.monitor.is_some(), p.trends.cpu.len(), p.trends.down.len()), (true, 2, 2));
        p.watch(Consumer::Monitor, 0);
        assert_eq!((p.monitor.is_some(), p.trends.cpu.len()), (false, 0), "forgotten when nobody watches");
    }

    #[test]
    fn a_set_brightness_holds_against_readings() {
        let mut p = Providers::default();
        p.apply(Update::Backlight(Some(0.3)));
        p.set_brightness(0.8);
        assert!(!p.apply(Update::Backlight(Some(0.3))));
        assert_eq!(p.brightness(), Some(0.8));
        p.backlight_set = Some(Instant::now() - BRIGHTNESS_HOLD);
        assert!(p.apply(Update::Backlight(Some(0.3))));
        assert_eq!(p.brightness(), Some(0.3));
    }
}
