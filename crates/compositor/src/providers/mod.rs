//! What the shell shows of the system: one typed snapshot per domain, one source per fact, read
//! only as often as whoever shows it needs while it is shown.
//!
//! Eight threads feed the snapshots: `control` (D-Bus services, `wpctl` and `pw-dump`, and every
//! command), `sampler` (sysfs and /proc through subline-sysinfo), `bluez` (BlueZ's signals),
//! `logins` (logind's signals of the sessions from other machines, and the past ones when asked), `media` (MPRIS signals), `calendar` (a vdir of iCalendar files, the days in sight), `files`
//! (the recent screenshots, recordings and downloads) and `tray` (the StatusNotifierItems
//! registered with subline's watcher). The first two wake on a [`Schedule`] made from the [`Interest`] of the consumers being shown.

pub mod accel;
mod bluez;
pub mod calendar;
pub mod control;
pub mod files;
pub mod keysound;
pub mod light;
pub mod logind;
pub mod logins;
pub mod media;
mod sampler;
pub mod sound;
pub mod tray;
mod trends;

use std::{
    sync::{Arc, mpsc},
    time::{Duration, Instant},
};

use smithay::reexports::calloop::{LoopHandle, channel};
use subline_services::radio::{Phase, Step};
use subline_services::wifi::Passphrase;
use subline_sysinfo as sysinfo;

pub use calendar::Agenda;
pub use control::{BluetoothOp, SystemCommand};
pub use media::{Media, MediaCommand, Player};
pub use sampler::MonitorSample;
pub use tray::{Tray, TrayCommand};
pub use trends::{HISTORY, Trends};

use crate::state::Subline;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Consumer {
    TopBar,
    /// The top bar's readings.
    TopBarMonitor,
    /// The GPU among them.
    TopBarGpu,
    /// The top bar's sound glyph and its mark of a muted microphone.
    TopBarAudio,
    ControlCenter,
    /// The panel's system monitor tab.
    Monitor,
    /// The panel's media tab.
    Media,
    /// The panel's calendar tab.
    Calendar,
    /// The panel's files tab.
    Files,
    BatteryWarning,
    /// The power saver, which follows power-profiles-daemon's profile whoever sets it.
    Saver,
    /// The own lock screen.
    Lock,
    /// Control center's Wi-Fi networks.
    WifiDetail,
    /// Control center's Bluetooth devices; the adapter looks for more while it is shown.
    BluetoothDetail,
    /// Control center's sound devices.
    SoundDetail,
    /// Control center's sliders and settings of the display.
    DisplayDetail,
}

impl Consumer {
    const ALL: [Consumer; 16] = [
        Consumer::TopBar,
        Consumer::TopBarMonitor,
        Consumer::TopBarGpu,
        Consumer::TopBarAudio,
        Consumer::ControlCenter,
        Consumer::Monitor,
        Consumer::Media,
        Consumer::Calendar,
        Consumer::Files,
        Consumer::BatteryWarning,
        Consumer::Saver,
        Consumer::Lock,
        Consumer::WifiDetail,
        Consumer::BluetoothDetail,
        Consumer::SoundDetail,
        Consumer::DisplayDetail,
    ];

    /// What it shows, and how fresh it needs that while shown.
    fn wants(self) -> (&'static [Domain], Duration) {
        use Domain::*;
        match self {
            Consumer::TopBar => (
                &[Battery, Backlight, Network, Bluetooth, Tray, Logins],
                Duration::from_secs(5),
            ),
            Consumer::TopBarMonitor => (&[Monitor], Duration::from_secs(2)),
            Consumer::TopBarGpu => (&[Gpu], Duration::from_secs(2)),
            Consumer::TopBarAudio => (&[Audio], Duration::from_secs(5)),
            Consumer::ControlCenter => (
                &[
                    Battery, Backlight, Network, Bluetooth, Audio, Power, Media, Vpn, Hotspot,
                ],
                Duration::from_secs(2),
            ),
            Consumer::Monitor => (&[Monitor, Sensors, Gpu, Battery], Duration::from_secs(1)),
            Consumer::Media => (&[Media], Duration::from_secs(1)),
            Consumer::Calendar => (&[Calendar], Duration::from_secs(60)),
            Consumer::Files => (&[Files], Duration::from_secs(60)),
            Consumer::BatteryWarning => (&[Battery], Duration::from_secs(10)),
            Consumer::Saver => (&[Power], Duration::from_secs(10)),
            Consumer::Lock => (&[Battery, Network], Duration::from_secs(30)),
            Consumer::WifiDetail => (&[Network, WifiList], Duration::from_secs(3)),
            Consumer::BluetoothDetail => (&[Bluetooth], Duration::from_secs(2)),
            Consumer::SoundDetail => (&[Audio, Sound], Duration::from_secs(2)),
            Consumer::DisplayDetail => (&[KeyboardBacklight], Duration::from_secs(1)),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Domain {
    /// Percent and charging, from sysfs.
    Battery,
    Backlight,
    /// Wi-Fi radio, connection, whether Wi-Fi is up and its signal, from NetworkManager (sysfs
    /// without it); airplane mode from rfkill.
    Network,
    /// The adapter's power and its devices, from BlueZ's signals (sysfs without the control
    /// thread).
    Bluetooth,
    Audio,
    /// Power profile, and UPower's time to empty or full.
    Power,
    /// MPRIS; it comes by signals, so its period only says someone shows it.
    Media,
    Monitor,
    /// A vdir's events; read for the days in sight, and when its files change.
    Calendar,
    /// The recent files; read while their tab is in sight, and when their directories change.
    Files,
    /// The Wi-Fi networks around and the saved ones.
    WifiList,
    /// PipeWire's sinks and sources.
    Sound,
    /// The tray's items; they come by signals, and the top bar shows whether one asks for attention.
    Tray,
    /// Every temperature with the monitor's sample; without it only the processor's (the top bar
    /// shows one, and a phone's other sensors are slow to read).
    Sensors,
    /// The GPUs with the monitor's sample: how busy one is can take a look through the processes.
    Gpu,
    /// NetworkManager's saved VPN connections and which are up: only while control center shows.
    Vpn,
    /// The hotspot's saved name and password: only while control center shows.
    Hotspot,
    /// The sessions logged in from other machines; they come by logind's signals.
    Logins,
    /// The keyboard's backlight, which its own key changes too. Reading it may ask the keyboard
    /// itself, so it is never read on the main thread.
    KeyboardBacklight,
}

const DOMAINS: usize = 19;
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
    Domain::Files,
    Domain::WifiList,
    Domain::Sound,
    Domain::Tray,
    Domain::Sensors,
    Domain::Gpu,
    Domain::Vpn,
    Domain::Hotspot,
    Domain::Logins,
    Domain::KeyboardBacklight,
];

impl Domain {
    /// A part of the monitor's sample, read with it and never due by itself.
    fn within_monitor(self) -> bool {
        matches!(self, Domain::Sensors | Domain::Gpu)
    }
}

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
        let i = Consumer::ALL
            .iter()
            .position(|c| *c == consumer)
            .unwrap_or(0);
        std::mem::replace(&mut self.counts[i], count) != count
    }

    pub fn count(&self, consumer: Consumer) -> usize {
        Consumer::ALL
            .iter()
            .position(|c| *c == consumer)
            .map_or(0, |i| self.counts[i])
    }

    pub fn period(&self, domain: Domain) -> Option<Duration> {
        Consumer::ALL
            .iter()
            .zip(self.counts)
            .filter(|(_, n)| *n > 0)
            .filter_map(|(c, _)| {
                let (domains, period) = c.wants();
                domains.contains(&domain).then_some(period)
            })
            .min()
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
                _ if ALL_DOMAINS[i].within_monitor() => None,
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
        self.next().map_or(Duration::from_secs(3600), |t| {
            t.saturating_duration_since(now)
        })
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
    /// Every radio blocked; None without radios.
    pub airplane: Option<bool>,
    /// Up as an access point; None without NetworkManager or a device that can be one.
    pub hotspot: Option<bool>,
    /// The name it is up as.
    pub hotspot_ssid: Option<String>,
    /// A VPN or WireGuard connection is up.
    pub vpn: bool,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Bluetooth {
    /// The adapter's power; None without an adapter (or BlueZ).
    pub on: Option<bool>,
    /// A device is connected.
    pub connected: bool,
    /// The adapter's devices, from BlueZ.
    pub devices: Vec<subline_services::bluetooth::Device>,
    /// The adapter it is.
    pub adapter: Option<String>,
}

/// NetworkManager's Wi-Fi device and the networks it sees, while someone shows them.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct WifiList {
    pub device: Option<String>,
    pub networks: Vec<subline_services::wifi::Network>,
    /// The SSID of the access point the device is on, or getting onto.
    pub active: Option<Vec<u8>>,
    /// NMDeviceState: 100 activated, 40–90 on the way.
    pub state: u32,
    /// NetworkManager's LastScan [ms, its own clock]: it changes when a look for networks ends.
    pub last_scan: i64,
    /// A look for networks ended since the list was first read.
    pub looked: bool,
}

/// What a command that takes its time could not do, to be told.
#[derive(Debug, Clone, PartialEq)]
pub enum Failure {
    Wifi(String),
    Bluetooth(String, BluetoothOp),
    /// What a tile or the power menu asked for was turned down: by its name.
    Command(&'static str),
    /// A radio did not turn on (true) or off.
    Turn(Radio, bool),
}

/// A radio a tile switches, by its place in `Providers::turning`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Radio {
    Wifi,
    Bluetooth,
    Hotspot,
}

/// A radio switched from the shell and not there yet.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RadioTurn {
    pub on: bool,
    pub phase: Phase,
    pub since: Instant,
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
    /// power-profiles-daemon's profile now, and those it has.
    pub profile: Option<String>,
    pub profiles: Vec<String>,
    /// Whether the battery holds its charge at a limit, and that limit [%]; None where UPower
    /// cannot set one.
    pub charge_limit: Option<(bool, u32)>,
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
    KeyboardBacklight(Option<sysinfo::leds::KeyboardBacklight>),
    Network(Network),
    Bluetooth(Bluetooth),
    Audio(Audio),
    Power(Power),
    Media(Media),
    Monitor(Box<MonitorSample>),
    Calendar(Arc<Agenda>),
    Files(Arc<files::Recent>),
    WifiList(WifiList),
    Vpns(Vec<subline_services::nm::Vpn>),
    Sound(subline_services::audio::Audio),
    Tray(Arc<Tray>),
    /// A command on a network or a device (by its key) is under way, or done.
    Busy(String, bool),
    Failed(Failure),
    /// How a radio's switch is going.
    Turn(Radio, Step),
    /// The hotspot as NetworkManager has it saved; none before it is first made.
    Hotspot(Option<subline_services::nm::HotspotSaved>),
    Logins(Vec<logins::Login>),
    /// The past logins, and which asking they answer.
    PastLogins(u64, logins::Past),
}

impl Update {
    /// The domain it reads anew; none for what a command's own thread tells as it goes.
    fn domain(&self) -> Option<Domain> {
        Some(match self {
            Update::Battery(_) => Domain::Battery,
            Update::Backlight(_) => Domain::Backlight,
            Update::KeyboardBacklight(_) => Domain::KeyboardBacklight,
            Update::Network(_) => Domain::Network,
            Update::Bluetooth(_) => Domain::Bluetooth,
            Update::Audio(_) => Domain::Audio,
            Update::Power(_) => Domain::Power,
            Update::Media(_) => Domain::Media,
            Update::Monitor(_) => Domain::Monitor,
            Update::Calendar(_) => Domain::Calendar,
            Update::Files(_) => Domain::Files,
            Update::WifiList(_) => Domain::WifiList,
            Update::Vpns(_) => Domain::Vpn,
            Update::Hotspot(_) => Domain::Hotspot,
            Update::Tray(_) => Domain::Tray,
            Update::Logins(_) => Domain::Logins,
            Update::Sound(_) => Domain::Sound,
            Update::Busy(..) | Update::Failed(_) | Update::Turn(..) | Update::PastLogins(..) => {
                return None;
            }
        })
    }
}

/// The domains each thread reads. Without the control thread (headless, the greeter) the sampler
/// reads the network and Bluetooth from sysfs; with it, Bluetooth comes by BlueZ's signals.
const CONTROL: [Domain; 7] = [
    Domain::Network,
    Domain::Audio,
    Domain::Power,
    Domain::WifiList,
    Domain::Sound,
    Domain::Vpn,
    Domain::Hotspot,
];
const SAMPLER: [Domain; 6] = [
    Domain::Battery,
    Domain::Backlight,
    Domain::Monitor,
    Domain::Sensors,
    Domain::Gpu,
    Domain::KeyboardBacklight,
];
const SAMPLER_ALONE: [Domain; 8] = [
    Domain::Battery,
    Domain::Backlight,
    Domain::Monitor,
    Domain::Sensors,
    Domain::Gpu,
    Domain::Network,
    Domain::Bluetooth,
    Domain::KeyboardBacklight,
];

#[derive(Default)]
pub struct Providers {
    pub battery: Option<sysinfo::Battery>,
    backlight: Option<f64>,
    backlight_set: Option<Instant>,
    keyboard_backlight: Option<sysinfo::leds::KeyboardBacklight>,
    /// The level the shell set it to and when, until a reading has it.
    keyboard_backlight_set: Option<(u32, Instant)>,
    pub network: Network,
    pub bluetooth: Bluetooth,
    pub audio: Audio,
    pub power: Power,
    pub wifi_list: WifiList,
    pub vpns: Vec<subline_services::nm::Vpn>,
    /// The hotspot as it is saved, once read: none inside before it is first made.
    pub hotspot_saved: Option<Option<subline_services::nm::HotspotSaved>>,
    pub sound: subline_services::audio::Audio,
    /// The networks and devices a command is under way on, by key.
    pub busy: Vec<String>,
    /// To be told, oldest first.
    pub failures: Vec<Failure>,
    /// The radios switched and on their way, by `Radio`.
    pub turning: [Option<RadioTurn>; 3],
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
    /// What the files tab shows, those hidden from it this session left out.
    files: Arc<files::Recent>,
    files_hidden: Vec<(std::path::PathBuf, i64)>,
    files_on: bool,
    files_wants: Option<mpsc::Sender<files::Message>>,
    /// The tray's items, and the menu open.
    pub tray: Arc<Tray>,
    /// The sessions logged in from other machines, the oldest first.
    pub logins: Vec<logins::Login>,
    /// The logins that were, as read last since the SSH menu opened, and how often they were
    /// asked for.
    pub past_logins: Option<logins::Past>,
    past_asked: u64,
    tray_commands: Option<tray::Commands>,
    interest: Interest,
    control: Option<mpsc::Sender<control::Message>>,
    media_calls: Option<mpsc::Sender<media::Call>>,
    sampler: Option<mpsc::Sender<sampler::Message>>,
    key_sounds: Option<mpsc::Sender<keysound::Message>>,
    /// The LED that lights as a torch, found at the start, and whether it was lit.
    pub torch: Option<sysinfo::leds::Torch>,
    pub torch_on: bool,
}

impl Providers {
    /// A key's sound, mixed in now.
    pub fn key_sound(&self, samples: keysound::Samples, gain: f32) {
        if let Some(tx) = &self.key_sounds {
            let _ = tx.send(keysound::Message::Play { samples, gain });
        }
    }

    /// Keeps the key sounds' stream open (the keyboard is up and sounds), or lets it close.
    pub fn key_sounds_hold(&self, on: bool) {
        if let Some(tx) = &self.key_sounds {
            let _ = tx.send(keysound::Message::Hold(on));
        }
    }

    /// Whether there is a control thread to take it.
    pub fn send(&self, command: SystemCommand) -> bool {
        self.control
            .as_ref()
            .is_some_and(|tx| tx.send(control::Message::Command(command)).is_ok())
    }

    pub fn turning(&self, radio: Radio) -> Option<RadioTurn> {
        self.turning[radio as usize]
    }

    /// Switches a radio and shows it on its way, unless it is still turning from the last switch
    /// or nothing takes the command.
    pub fn turn(&mut self, radio: Radio, on: bool) -> bool {
        if self
            .turning(radio)
            .is_some_and(|t| t.phase == Phase::Turning)
        {
            return false;
        }
        let command = match radio {
            Radio::Wifi => SystemCommand::Wifi(on),
            // Turned on from its detail, it looks for devices as the detail does.
            Radio::Bluetooth => SystemCommand::Bluetooth {
                on,
                scan: on && self.watching(Consumer::BluetoothDetail) > 0,
            },
            Radio::Hotspot => SystemCommand::Hotspot { on, make: None },
        };
        self.turn_by(radio, on, command)
    }

    /// The hotspot made as named and turned on, its first time.
    pub fn hotspot_make(&mut self, ssid: String, password: Passphrase) -> bool {
        let command = SystemCommand::Hotspot {
            on: true,
            make: Some((ssid, password)),
        };
        self.turn_by(Radio::Hotspot, true, command)
    }

    /// The saved hotspot named and secured anew. Up, it starts again and shows on its way.
    pub fn hotspot_change(&mut self, ssid: String, password: Passphrase) -> bool {
        let command = SystemCommand::HotspotChange { ssid, password };
        if self.network.hotspot == Some(true) {
            self.turn_by(Radio::Hotspot, true, command)
        } else {
            self.send(command)
        }
    }

    fn turn_by(&mut self, radio: Radio, on: bool, command: SystemCommand) -> bool {
        if self
            .turning(radio)
            .is_some_and(|t| t.phase == Phase::Turning)
            || !self.send(command)
        {
            return false;
        }
        self.turning[radio as usize] = Some(RadioTurn {
            on,
            phase: Phase::Turning,
            since: Instant::now(),
        });
        match radio {
            Radio::Wifi => self.network.wifi = Some(on),
            Radio::Bluetooth => {
                self.bluetooth.on = Some(on);
                self.bluetooth.connected &= on;
            }
            Radio::Hotspot => self.network.hotspot = Some(on),
        }
        true
    }

    /// The player shown and commanded.
    pub fn active_player(&self) -> Option<&Player> {
        self.media
            .active_with(self.chosen.as_ref().map(|(p, at)| (p.as_str(), *at)))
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
            let _ = tx.send(media::Call {
                player: player.player.clone(),
                track: player.track.clone(),
                command,
            });
        }
    }

    /// To the tray thread, which tells the app.
    pub fn tray_command(&self, command: TrayCommand) {
        if let Some(commands) = &self.tray_commands {
            commands.send(command);
        }
    }

    /// The days the calendar tab shows anywhere, `from..to`; None while it is not in sight.
    pub fn calendar_want(
        &mut self,
        days: Option<(subline_calendar::NaiveDate, subline_calendar::NaiveDate)>,
    ) {
        if self.calendar_days == days {
            return;
        }
        self.calendar_days = days;
        if let Some(tx) = &self.calendar_wants {
            let _ = tx.send(calendar::Message::Want(days));
        }
    }

    /// Whether the files tab is in sight anywhere.
    pub fn files_want(&mut self, on: bool) {
        if std::mem::replace(&mut self.files_on, on) == on {
            return;
        }
        if let Some(tx) = &self.files_wants {
            let _ = tx.send(files::Message::Want(on));
        }
    }

    /// The recent files, newest first, without those hidden.
    pub fn recent_files(&self) -> impl Iterator<Item = &files::RecentFile> {
        self.files.files.iter().filter(|f| {
            !self
                .files_hidden
                .iter()
                .any(|(p, t)| *p == f.path && *t == f.mtime)
        })
    }

    /// Left out of the files tab for the rest of the session, as the file is now.
    pub fn files_hide(&mut self, path: &std::path::Path) {
        let Some(mtime) = self
            .files
            .files
            .iter()
            .find(|f| f.path == path)
            .map(|f| f.mtime)
        else {
            return;
        };
        self.files_hidden.push((path.to_owned(), mtime));
        if let Some(tx) = &self.files_wants {
            let _ = tx.send(files::Message::Hide(path.to_owned(), mtime));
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

    /// The torch lit or put out; shown at once, the LED follows on the control thread.
    pub fn set_torch(&mut self, on: bool) {
        let Some(torch) = &self.torch else { return };
        self.torch_on = on;
        let command = SystemCommand::Led {
            name: torch.name.clone(),
            value: if on { torch.max } else { 0 },
        };
        self.send(command);
    }

    /// As last read; none while no keyboard with one is attached.
    pub fn keyboard_backlight(&self) -> Option<&sysinfo::leds::KeyboardBacklight> {
        self.keyboard_backlight.as_ref()
    }

    /// Shown at once; the LED follows on the control thread.
    pub fn set_keyboard_backlight(&mut self, level: u32) {
        let Some(light) = &mut self.keyboard_backlight else {
            return;
        };
        light.level = level.min(light.max);
        self.keyboard_backlight_set = Some((light.level, Instant::now()));
        let command = SystemCommand::Led {
            name: light.name.clone(),
            value: light.level,
        };
        self.send(command);
    }

    /// Has it read anew, by the next time it is asked for.
    pub fn read_keyboard_backlight(&self) {
        if let Some(tx) = &self.sampler {
            let _ = tx.send(sampler::Message::Read(Domain::KeyboardBacklight));
        }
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
            let periods = self.interest.periods(if self.control.is_some() {
                &SAMPLER
            } else {
                &SAMPLER_ALONE
            });
            let _ = tx.send(sampler::Message::Periods(Box::new(periods)));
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
                if self
                    .backlight_set
                    .is_some_and(|t| t.elapsed() < BRIGHTNESS_HOLD)
                {
                    return false;
                }
                self.backlight_set = None;
                put(&mut self.backlight, b)
            }
            Update::KeyboardBacklight(light) => {
                let level = light.as_ref().map(|l| l.level);
                if self.keyboard_backlight_set.is_some_and(|(set, at)| {
                    level.is_some_and(|l| l != set) && at.elapsed() < BRIGHTNESS_HOLD
                }) {
                    return false;
                }
                self.keyboard_backlight_set = None;
                put(&mut self.keyboard_backlight, light)
            }
            Update::Network(mut n) => {
                // Until the radio is there, the switch shows where it is going.
                if let Some(t) = self
                    .turning(Radio::Wifi)
                    .filter(|t| t.phase == Phase::Turning)
                {
                    n.wifi = Some(t.on);
                }
                if let Some(t) = self.turning(Radio::Hotspot).filter(|_| n.hotspot.is_some()) {
                    n.hotspot = Some(t.on);
                }
                put(&mut self.network, n)
            }
            Update::Bluetooth(mut b) => {
                if let Some(t) = self.turning(Radio::Bluetooth) {
                    b.on = Some(t.on);
                }
                put(&mut self.bluetooth, b)
            }
            Update::Audio(a) => put(&mut self.audio, a),
            Update::Power(p) => put(&mut self.power, p),
            Update::Media(m) => put(&mut self.media, m),
            Update::Calendar(a) => {
                let changed = *self.calendar != *a;
                self.calendar = a;
                changed
            }
            Update::Files(f) => {
                let changed = *self.files != *f;
                self.files = f;
                changed
            }
            Update::WifiList(mut w) => {
                w.looked = self.wifi_list.device.is_some()
                    && (self.wifi_list.looked || w.last_scan != self.wifi_list.last_scan);
                put(&mut self.wifi_list, w)
            }
            Update::Vpns(v) => put(&mut self.vpns, v),
            Update::Hotspot(h) => put(&mut self.hotspot_saved, Some(h)),
            Update::Tray(t) => {
                let changed = *self.tray != *t;
                self.tray = t;
                changed
            }
            Update::Sound(s) => put(&mut self.sound, s),
            Update::Logins(l) => put(&mut self.logins, l),
            Update::PastLogins(asked, past) => {
                asked == self.past_asked && put(&mut self.past_logins, Some(past))
            }
            Update::Busy(key, on) => {
                self.busy.retain(|k| *k != key);
                if on {
                    self.busy.push(key);
                }
                true
            }
            Update::Failed(failure) => {
                self.failures.push(failure);
                true
            }
            Update::Turn(radio, step) => {
                let slot = &mut self.turning[radio as usize];
                match step {
                    Step::Wait(phase) => slot
                        .as_mut()
                        .is_some_and(|t| std::mem::replace(&mut t.phase, phase) != phase),
                    Step::Done => slot.take().is_some(),
                    Step::Failed => {
                        if let Some(t) = slot.take() {
                            self.failures.push(Failure::Turn(radio, t.on));
                            // Shown where it was going since the tap: back where it was. BlueZ
                            // says nothing more of a switch it refused, so no reading would.
                            match radio {
                                Radio::Wifi => self.network.wifi = Some(!t.on),
                                Radio::Bluetooth => self.bluetooth.on = Some(!t.on),
                                Radio::Hotspot => self.network.hotspot = Some(!t.on),
                            }
                        }
                        true
                    }
                }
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
        let before = self.interest.count(consumer) > 0;
        if !self.interest.set(consumer, count) {
            return;
        }
        // Looking for networks and devices only while someone shows them.
        match (consumer, before, count > 0) {
            (Consumer::WifiDetail, false, true) => {
                self.wifi_list.looked = false;
                self.send(SystemCommand::WifiScan);
            }
            (Consumer::BluetoothDetail, false, true) | (Consumer::BluetoothDetail, true, false) => {
                self.send(SystemCommand::BluetoothScan(count > 0));
            }
            _ => {}
        }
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
    /// The sysfs side, which the top bar needs from the first frame.
    pub fn providers_start(&mut self, handle: &LoopHandle<'static, crate::state::State>) {
        let tx = updates(handle);
        let root = root();
        // TODO(미결): a torch plugged in later (udev's leds) is not looked for.
        self.providers.torch = sysinfo::leds::torch(&root);
        for update in [Domain::Battery, Domain::Backlight, Domain::Network]
            .into_iter()
            .filter_map(|d| sampler::read(&root, d))
        {
            self.providers.apply(update);
        }
        self.providers.sampler = Some(sampler::start(root, tx));
        self.providers.read_keyboard_backlight();
        self.providers.key_sounds = Some(keysound::start());
        self.providers.watch(Consumer::TopBar, 1);
        self.providers.retime();
    }

    /// The D-Bus side: services and their commands, BlueZ's signals and logind's of the logins.
    pub fn providers_control_start(&mut self) {
        let tx = updates(&self.loop_handle);
        bluez::start(tx.clone());
        logins::start(tx.clone());
        self.providers.control = Some(control::start(tx));
        self.providers.watch(Consumer::Saver, 1);
        self.providers.retime();
    }

    /// Reads the past logins anew; what was read last stays until they come.
    pub fn providers_past_logins(&mut self) {
        self.providers.past_asked += 1;
        logins::read_past(
            root(),
            self.providers.past_asked,
            updates(&self.loop_handle),
        );
    }

    /// MPRIS players on the session bus, and commands to them.
    pub fn providers_media_start(&mut self) {
        self.providers.media_calls = Some(media::start(updates(&self.loop_handle)));
    }

    /// The tray's watcher on the session bus, and the items that register with it.
    pub fn providers_tray_start(&mut self) {
        self.providers.tray_commands = Some(tray::start(updates(&self.loop_handle)));
    }

    /// The calendars of the vdir, read while the calendar tab is in sight.
    pub fn providers_calendar_start(&mut self) {
        self.providers.calendar_wants = Some(calendar::start(updates(&self.loop_handle)));
    }

    /// The recent files, read while the files tab is in sight.
    pub fn providers_files_start(&mut self) {
        self.providers.files_wants = Some(files::start(updates(&self.loop_handle)));
    }

    /// How many of `consumer` are shown now; called whenever that may have changed.
    pub fn providers_watch(&mut self, consumer: Consumer, count: usize) {
        self.providers.watch(consumer, count);
    }

    fn providers_update(&mut self, update: Update) {
        let domain = update.domain();
        // Read for the top bar alone, a sample shows only as its readings: the same ones draw nothing.
        let top_bar_only =
            domain == Some(Domain::Monitor) && self.providers.watching(Consumer::Monitor) == 0;
        let before = top_bar_only.then(|| self.top_bar_readings());
        let changed = self.providers.apply(update);
        if changed
            && domain.is_none_or(|d| self.providers.interest.watched(d))
            && before.is_none_or(|b| b != self.top_bar_readings())
        {
            self.request_redraw();
        }
        match domain {
            Some(Domain::Power) if changed => {
                self.profile_follow();
                self.saver_follow();
            }
            Some(Domain::Battery) if changed => {
                self.saver_battery();
                self.power_event(subline_power::Event::Tick);
            }
            Some(Domain::Logins) if changed => {
                self.ssh_menu_follow();
                if self.ssh_menu_is_open() {
                    self.providers_past_logins();
                }
            }
            _ => {}
        }
        for failure in std::mem::take(&mut self.providers.failures) {
            use subline_i18n::tr;
            match failure {
                Failure::Wifi(name) => self.notes_warn_settings(
                    &tr!("control-wifi"),
                    &tr!("control-connect-failed", name = name.as_str()),
                    &tr!("control-connect-failed-wifi-about"),
                    "wifi",
                ),
                Failure::Bluetooth(name, op) => {
                    let (summary, body) = match op {
                        BluetoothOp::Connect => (
                            tr!("control-connect-failed", name = name.as_str()),
                            String::new(),
                        ),
                        BluetoothOp::Disconnect => (
                            tr!("control-disconnect-failed", name = name.as_str()),
                            String::new(),
                        ),
                        BluetoothOp::Pair => (
                            tr!("control-pair-failed", name = name.as_str()),
                            tr!("control-pair-failed-about"),
                        ),
                    };
                    self.notes_warn_settings(
                        &tr!("control-bluetooth"),
                        &summary,
                        &body,
                        "bluetooth",
                    );
                }
                Failure::Turn(radio, on) => {
                    let app = match radio {
                        Radio::Wifi => tr!("control-wifi"),
                        Radio::Bluetooth => tr!("control-bluetooth"),
                        Radio::Hotspot => tr!("control-hotspot"),
                    };
                    let summary = if on {
                        tr!("control-turn-on-failed")
                    } else {
                        tr!("control-turn-off-failed")
                    };
                    let body = if radio == Radio::Hotspot && on {
                        tr!("control-hotspot-failed-about")
                    } else {
                        String::new()
                    };
                    self.notes_warn(&app, &summary, &body);
                }
                Failure::Command(what) => {
                    let (app, summary) = match what {
                        "power-off" => (tr!("control-power-off"), tr!("control-power-off-failed")),
                        "reboot" => (tr!("control-restart"), tr!("control-reboot-failed")),
                        "airplane" => (tr!("control-airplane"), tr!("control-change-failed")),
                        "power-mode" => (tr!("control-power-saver"), tr!("control-change-failed")),
                        "microphone" => (tr!("control-microphone"), tr!("control-change-failed")),
                        "charge-limit" => {
                            (tr!("control-charge-limit"), tr!("control-change-failed"))
                        }
                        "vpn" => (tr!("control-vpn"), tr!("control-vpn-failed")),
                        "hotspot" => (tr!("control-hotspot"), tr!("control-change-failed")),
                        _ => (tr!("control-sound"), tr!("control-change-failed")),
                    };
                    // What holds a shutdown back is named, where it says who it is.
                    let body = if matches!(what, "power-off" | "reboot") {
                        self.portal.inhibits.names().join(", ")
                    } else {
                        String::new()
                    };
                    if matches!(what, "power-off" | "reboot") {
                        self.power.system = None;
                    }
                    self.notes_warn(&app, &summary, &body);
                }
            }
        }
    }
}

fn updates(handle: &LoopHandle<'static, crate::state::State>) -> channel::Sender<Update> {
    crate::state::to_loop(handle, |state, update| state.providers_update(update))
}

#[cfg(test)]
mod tests {
    use super::*;

    const S: fn(u64) -> Option<Duration> = |s| Some(Duration::from_secs(s));

    #[test]
    fn the_most_eager_consumer_sets_the_period() {
        let mut interest = Interest::default();
        assert_eq!(interest.period(Domain::Battery), None);
        assert!(interest.set(Consumer::TopBar, 1));
        assert!(
            !interest.set(Consumer::TopBar, 1),
            "the same again changes nothing"
        );
        assert_eq!(interest.period(Domain::Battery), S(5));
        assert_eq!(
            interest.period(Domain::Audio),
            None,
            "the top bar does not show it"
        );
        interest.set(Consumer::ControlCenter, 2);
        assert_eq!(interest.period(Domain::Battery), S(2));
        assert_eq!(interest.period(Domain::Bluetooth), S(2));
        interest.set(Consumer::ControlCenter, 0);
        assert_eq!(interest.period(Domain::Battery), S(5));
        assert_eq!(
            interest.period(Domain::Monitor),
            None,
            "the monitor is off unless watched"
        );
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
        interest.set(Consumer::TopBar, 1);
        let mut schedule = Schedule::default();
        assert_eq!(schedule.wait(now), Duration::from_secs(3600));
        schedule.set(interest.periods(&SAMPLER), now);
        assert_eq!(schedule.take_due(now), [Domain::Battery, Domain::Backlight]);
        assert!(schedule.take_due(now + Duration::from_secs(4)).is_empty());
        assert_eq!(
            schedule.wait(now + Duration::from_secs(4)),
            Duration::from_secs(1)
        );
        assert_eq!(
            schedule.take_due(now + Duration::from_secs(5)),
            [Domain::Battery, Domain::Backlight]
        );

        let later = now + Duration::from_secs(6);
        interest.set(Consumer::ControlCenter, 1);
        schedule.set(interest.periods(&SAMPLER), later);
        assert_eq!(
            schedule.take_due(later),
            [Domain::Battery, Domain::Backlight],
            "the panel opened"
        );
        interest.set(Consumer::ControlCenter, 0);
        schedule.set(interest.periods(&SAMPLER), later);
        assert_eq!(
            schedule.take_due(later + Duration::from_secs(2)).len(),
            2,
            "what was due still is"
        );
        assert!(
            schedule.take_due(later + Duration::from_secs(6)).is_empty(),
            "then the top bar's pace"
        );
        assert_eq!(schedule.take_due(later + Duration::from_secs(7)).len(), 2);

        interest.set(Consumer::TopBar, 0);
        schedule.set(interest.periods(&SAMPLER), later);
        assert_eq!(schedule.next(), None);

        interest.set(Consumer::TopBarMonitor, 1);
        interest.set(Consumer::TopBarGpu, 1);
        schedule.set(interest.periods(&SAMPLER), later);
        assert!(schedule.period(Domain::Gpu).is_some());
        assert_eq!(schedule.period(Domain::Sensors), None);
        assert_eq!(
            schedule.take_due(later),
            [Domain::Monitor],
            "the GPUs come with the monitor's sample"
        );
        interest.set(Consumer::Monitor, 1);
        schedule.set(interest.periods(&SAMPLER), later);
        assert!(schedule.period(Domain::Sensors).is_some());
    }

    #[test]
    fn monitor_samples_only_while_watched() {
        let mut p = Providers::default();
        p.apply(Update::Monitor(Box::default()));
        assert_eq!((p.monitor.is_some(), p.trends.cpu.len()), (false, 0));
        p.watch(Consumer::Monitor, 1);
        p.apply(Update::Monitor(Box::default()));
        p.apply(Update::Monitor(Box::default()));
        assert_eq!(
            (p.monitor.is_some(), p.trends.cpu.len(), p.trends.down.len()),
            (true, 2, 2)
        );
        p.watch(Consumer::Monitor, 0);
        assert_eq!(
            (p.monitor.is_some(), p.trends.cpu.len()),
            (false, 0),
            "forgotten when nobody watches"
        );
        p.apply(Update::Monitor(Box::default()));
        assert_eq!(p.trends.cpu.len(), 0, "nothing is kept while hidden");
        p.watch(Consumer::Monitor, 1);
        assert_eq!(
            (p.monitor.is_some(), p.trends.cpu.len()),
            (false, 0),
            "opened again, it starts empty"
        );
        p.apply(Update::Monitor(Box::default()));
        assert_eq!(p.trends.cpu.len(), 1);
    }

    #[test]
    fn a_set_keyboard_backlight_holds_until_a_reading_has_it() {
        let mut p = Providers::default();
        let read = |level| {
            Update::KeyboardBacklight(Some(sysinfo::leds::KeyboardBacklight {
                name: "surface::kbd_backlight".into(),
                level,
                max: 3,
            }))
        };
        let level = |p: &Providers| p.keyboard_backlight().map(|l| l.level);
        p.set_keyboard_backlight(2);
        assert_eq!(level(&p), None, "nothing to set");
        p.apply(read(1));
        p.set_keyboard_backlight(9);
        assert_eq!(level(&p), Some(3), "no higher than its top");
        assert!(!p.apply(read(1)), "still getting there");
        assert_eq!(level(&p), Some(3));
        p.apply(read(3));
        assert!(
            p.apply(read(0)),
            "there, so the keyboard's own key is followed"
        );
        assert_eq!(level(&p), Some(0));
        p.set_keyboard_backlight(2);
        assert!(p.apply(Update::KeyboardBacklight(None)), "taken off");
        assert_eq!(level(&p), None);
        assert!(p.apply(read(1)), "another time");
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
