//! The D-Bus side: NetworkManager, BlueZ, power-profiles-daemon, UPower, logind, `wpctl` and
//! `pw-dump`, and rfkill, read and set on a thread of its own so a slow service never holds up a
//! frame. What waits on a device (a Bluetooth connection, a Wi-Fi activation) waits on a thread
//! of its own again. `SUBLINE_WPCTL`, `SUBLINE_PW_DUMP` and `SUBLINE_RFKILL` stand in for the
//! programs and the device in tests.

use std::{
    process::Command,
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
        mpsc,
    },
    time::{Duration, Instant},
};

use smithay::reexports::calloop::channel;
use subline_services::{
    bluez::{self, ADAPTER, BLUEZ},
    nm::{self, NM, WIRELESS},
    proxy,
    radio::{self, Follow, Step},
    wifi::{ACTIVE_ACTIVATED, Passphrase, device_connecting},
};
use subline_sysinfo::Backlight;
use zbus::{
    blocking::{Connection, Proxy},
    zvariant::OwnedObjectPath,
};

use super::{
    Audio, Domain, Failure, Network, Periods, Power, Radio, Schedule, Times, Update, WifiList,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BluetoothOp {
    Connect,
    Disconnect,
    /// Pair, trust, then connect.
    Pair,
}

#[derive(Debug, Clone)]
pub enum SystemCommand {
    /// The Wi-Fi radio, followed until it is there.
    Wifi(bool),
    /// NetworkManager is asked to look for networks.
    WifiScan,
    /// Onto a network: its saved connection, or a new one with the password given.
    WifiConnect {
        network: subline_services::wifi::Network,
        device: String,
        password: Option<String>,
    },
    /// The adapter's power, and whether to look for devices once it is on.
    Bluetooth {
        on: bool,
        scan: bool,
    },
    /// The adapter looks for devices, or stops.
    BluetoothScan(bool),
    BluetoothDevice {
        path: String,
        name: String,
        op: BluetoothOp,
    },
    /// The Wi-Fi device up as an access point, or back. Turned on with nothing saved, it is made
    /// as `make` names and secures it.
    Hotspot {
        on: bool,
        make: Option<(String, Passphrase)>,
    },
    /// The saved hotspot's name and password; up, it starts again as them.
    HotspotChange {
        ssid: String,
        password: Passphrase,
    },
    /// Every radio blocked by software, or let go.
    Airplane(bool),
    /// A PipeWire node made the default of its kind.
    DefaultNode(u32),
    PowerSaver(bool),
    /// power-profiles-daemon's profile, by its name.
    PowerProfile(&'static str),
    /// The battery held at its charge limit, or charged full.
    ChargeLimit(bool),
    /// A saved VPN connection brought up, or taken down by its active connection.
    Vpn {
        path: String,
        active: Option<String>,
    },
    /// 0..1 of the backlight's range.
    Brightness(f64),
    /// A LED in /sys/class/leds set to `value`.
    Led {
        name: String,
        value: u32,
    },
    Volume(f64),
    VolumeStep(f64),
    ToggleMute,
    ToggleMicMute,
    /// A theme sound, after what came before (a volume set) is done.
    Sound(&'static str),
    Reboot,
    PowerOff,
}

impl SystemCommand {
    /// What it is called when it is turned down and the person is to be told; none for what is
    /// tried again by itself (a slider) or tells of its own failure.
    fn failure(&self) -> Option<&'static str> {
        match self {
            SystemCommand::Airplane(_) => Some("airplane"),
            SystemCommand::PowerSaver(_) => Some("power-mode"),
            SystemCommand::ChargeLimit(_) => Some("charge-limit"),
            SystemCommand::DefaultNode(_) => Some("sound-device"),
            SystemCommand::ToggleMicMute => Some("microphone"),
            SystemCommand::Reboot => Some("reboot"),
            SystemCommand::PowerOff => Some("power-off"),
            _ => None,
        }
    }

    /// The control domain whose reading it changes.
    fn domain(&self) -> Option<Domain> {
        match self {
            SystemCommand::Wifi(_) | SystemCommand::Airplane(_) => Some(Domain::Network),
            SystemCommand::Hotspot { .. } | SystemCommand::HotspotChange { .. } => {
                Some(Domain::Hotspot)
            }
            SystemCommand::WifiScan | SystemCommand::WifiConnect { .. } => Some(Domain::WifiList),
            SystemCommand::DefaultNode(_) => Some(Domain::Sound),
            SystemCommand::Bluetooth { .. }
            | SystemCommand::BluetoothScan(_)
            | SystemCommand::BluetoothDevice { .. } => None,
            SystemCommand::PowerSaver(_)
            | SystemCommand::PowerProfile(_)
            | SystemCommand::ChargeLimit(_) => Some(Domain::Power),
            SystemCommand::Vpn { .. } => Some(Domain::Vpn),
            SystemCommand::Volume(_)
            | SystemCommand::VolumeStep(_)
            | SystemCommand::ToggleMute
            | SystemCommand::ToggleMicMute => Some(Domain::Audio),
            SystemCommand::Brightness(_)
            | SystemCommand::Led { .. }
            | SystemCommand::Sound(_)
            | SystemCommand::Reboot
            | SystemCommand::PowerOff => None,
        }
    }
}

/// A burst of commands as worth carrying out: a brightness, volume or LED set that a later one
/// of its kind replaces is left out, except a volume set that a sound after it is to be heard at.
fn coalesce(commands: Vec<SystemCommand>) -> Vec<SystemCommand> {
    let (mut brightness, mut volume) = (false, false);
    let mut leds: Vec<String> = Vec::new();
    let mut kept: Vec<SystemCommand> = commands
        .into_iter()
        .rev()
        .filter(|command| match command {
            SystemCommand::Brightness(_) => !std::mem::replace(&mut brightness, true),
            SystemCommand::Volume(_) => !std::mem::replace(&mut volume, true),
            SystemCommand::Led { name, .. } => {
                let last = !leds.contains(name);
                if last {
                    leds.push(name.clone());
                }
                last
            }
            SystemCommand::Sound(_) => {
                volume = false;
                true
            }
            _ => true,
        })
        .collect();
    kept.reverse();
    kept
}

/// What is asked of the hotspot.
enum HotspotTurn {
    /// Up: made as named where nothing is saved.
    Start(Option<(String, Passphrase)>),
    Stop,
    Change(String, Passphrase),
}

pub enum Message {
    Periods(Periods),
    Command(SystemCommand),
}

pub fn start(out: channel::Sender<Update>) -> mpsc::Sender<Message> {
    let (tx, rx) = mpsc::channel();
    std::thread::Builder::new()
        .name("system".into())
        .spawn(move || {
            let mut services = Services::connect(out.clone());
            let mut schedule = Schedule::default();
            loop {
                let mut messages = match rx.recv_timeout(schedule.wait(Instant::now())) {
                    Ok(message) => vec![message],
                    Err(mpsc::RecvTimeoutError::Timeout) => Vec::new(),
                    Err(mpsc::RecvTimeoutError::Disconnected) => return,
                };
                // A burst of slider moves is carried out and read back once.
                messages.extend(rx.try_iter());
                let mut commands = Vec::new();
                for message in messages {
                    match message {
                        Message::Periods(periods) => schedule.set(periods, Instant::now()),
                        Message::Command(command) => commands.push(command),
                    }
                }
                let mut due = schedule.take_due(Instant::now());
                // What a command changed shows at once, whoever looks.
                for command in coalesce(commands) {
                    if let Some(domain) = command.domain().filter(|d| !due.contains(d)) {
                        due.push(domain);
                    }
                    services.apply(command);
                }
                for update in due.into_iter().filter_map(|d| services.read(d)) {
                    if out.send(update).is_err() {
                        return;
                    }
                }
            }
        })
        .expect("system thread");
    tx
}

struct Services {
    system: Option<Connection>,
    out: channel::Sender<Update>,
    /// Devices connected when Bluetooth went off, to connect again when it comes back.
    reconnect: Vec<OwnedObjectPath>,
    /// Counts the Wi-Fi switches: a switch's follower stops once another is made.
    wifi_switches: Arc<AtomicU64>,
    /// Counts what would call off a join under way: another join, the radio switched.
    wifi_joins: Arc<AtomicU64>,
    /// When networks were last looked for, by anyone here.
    wifi_scanned: Arc<std::sync::Mutex<Option<Instant>>>,
    battery: std::sync::Mutex<Option<String>>,
    profiles: std::sync::Mutex<Vec<String>>,
    /// The saved connections known not to be VPNs.
    not_vpns: std::sync::Mutex<std::collections::HashSet<String>>,
    /// The saved connections known not to be the hotspot's.
    not_hotspots: std::sync::Mutex<std::collections::HashSet<String>>,
}

const PROFILES: &str = "net.hadess.PowerProfiles";
const WIFI_SCAN_EVERY: Duration = Duration::from_secs(15);
const UPOWER: &str = "org.freedesktop.UPower";
const UPOWER_DEVICE: &str = "org.freedesktop.UPower.Device";
/// UPower's device type of a battery.
const UPOWER_BATTERY: u32 = 2;
/// How long a VPN may take to come up before it is given up.
const VPN_PATIENCE: Duration = Duration::from_secs(60);
const LOGIN: &str = "org.freedesktop.login1";

/// BlueZ's adapter (hci0, else the first) and the devices connected on it.
fn bluetooth_adapter(conn: &Connection) -> Option<(String, Vec<OwnedObjectPath>)> {
    let objects = bluez::objects(conn).ok()?;
    let (adapter, devices) = subline_services::bluetooth::read(&objects);
    let connected = devices
        .into_iter()
        .filter(|d| d.connected)
        .filter_map(|d| OwnedObjectPath::try_from(d.path).ok())
        .collect();
    Some((adapter?.path, connected))
}

/// BlueZ leaves devices disconnected when the adapter powers back on. Each try blocks until the
/// device answers, so they are asked on a thread of their own, a few times.
fn bluetooth_reconnect(conn: &Connection, devices: Vec<OwnedObjectPath>) {
    for path in devices {
        let conn = conn.clone();
        std::thread::spawn(move || {
            for _ in 0..5 {
                std::thread::sleep(Duration::from_secs(2));
                let Ok(device) = proxy(&conn, BLUEZ, path.as_str(), bluez::DEVICE) else {
                    return;
                };
                if device.get_property::<bool>("Connected").unwrap_or(false)
                    || device.call_method("Connect", &()).is_ok()
                {
                    return;
                }
            }
            tracing::warn!(device = path.as_str(), "bluetooth device did not reconnect");
        });
    }
}

impl Services {
    fn connect(out: channel::Sender<Update>) -> Self {
        let system = Connection::system()
            .inspect_err(|err| tracing::warn!(%err, "system bus"))
            .ok();
        Self {
            system,
            out,
            reconnect: Vec::new(),
            wifi_switches: Arc::default(),
            wifi_joins: Arc::default(),
            wifi_scanned: Arc::default(),
            battery: Default::default(),
            profiles: Default::default(),
            not_vpns: Default::default(),
            not_hotspots: Default::default(),
        }
    }

    fn proxy<'a>(
        conn: &'a Option<Connection>,
        dest: &'static str,
        path: &'static str,
        iface: &'static str,
    ) -> Option<Proxy<'a>> {
        proxy(conn.as_ref()?, dest, path, iface).ok()
    }

    fn sys(
        &self,
        dest: &'static str,
        path: &'static str,
        iface: &'static str,
    ) -> Option<Proxy<'_>> {
        Self::proxy(&self.system, dest, path, iface)
    }

    fn apply(&mut self, command: SystemCommand) {
        let failure = command.failure();
        let result: Result<(), String> = match command {
            SystemCommand::Wifi(on) => self.wifi(on),
            SystemCommand::WifiScan => {
                self.wifi_scan();
                Ok(())
            }
            SystemCommand::WifiConnect {
                network,
                device,
                password,
            } => self.wifi_connect(network, device, password),
            SystemCommand::Hotspot { on: true, make } => self.hotspot(HotspotTurn::Start(make)),
            SystemCommand::Hotspot { on: false, .. } => self.hotspot(HotspotTurn::Stop),
            SystemCommand::HotspotChange { ssid, password } => {
                self.hotspot(HotspotTurn::Change(ssid, password))
            }
            SystemCommand::BluetoothScan(on) => self.bluetooth_scan(on),
            SystemCommand::BluetoothDevice { path, name, op } => {
                self.bluetooth_device(path, name, op);
                Ok(())
            }
            SystemCommand::Airplane(on) => airplane(on),
            SystemCommand::DefaultNode(id) => run(
                &tool("SUBLINE_WPCTL", "wpctl"),
                &["set-default", &id.to_string()],
            ),
            SystemCommand::Bluetooth { on, scan } => self.bluetooth(on, scan),
            SystemCommand::PowerSaver(on) => self.set(
                PROFILES,
                "/net/hadess/PowerProfiles",
                PROFILES,
                "ActiveProfile",
                if on { "power-saver" } else { "balanced" },
            ),
            SystemCommand::PowerProfile(profile) => self.set(
                PROFILES,
                "/net/hadess/PowerProfiles",
                PROFILES,
                "ActiveProfile",
                profile,
            ),
            SystemCommand::ChargeLimit(on) => self.charge_limit(on),
            SystemCommand::Vpn { path, active } => self.vpn(path, active),
            SystemCommand::Brightness(fraction) => brightness(self, fraction),
            SystemCommand::Led { name, value } => led(self, &name, value),
            SystemCommand::VolumeStep(step) => {
                if step > 0.0 {
                    unmute();
                }
                let arg = format!(
                    "{:.0}%{}",
                    step.abs() * 100.0,
                    if step > 0.0 { "+" } else { "-" }
                );
                run(
                    &wpctl(),
                    &["set-volume", "-l", "1.0", "@DEFAULT_AUDIO_SINK@", &arg],
                )
            }
            SystemCommand::ToggleMute => {
                run(&wpctl(), &["set-mute", "@DEFAULT_AUDIO_SINK@", "toggle"])
            }
            SystemCommand::ToggleMicMute => {
                run(&wpctl(), &["set-mute", "@DEFAULT_AUDIO_SOURCE@", "toggle"])
            }
            SystemCommand::Volume(v) => {
                if v > 0.0 {
                    unmute();
                }
                run(
                    &wpctl(),
                    &[
                        "set-volume",
                        "@DEFAULT_AUDIO_SINK@",
                        &format!("{:.2}", v.clamp(0.0, 1.0)),
                    ],
                )
            }
            SystemCommand::Sound(name) => {
                super::sound::play(name);
                Ok(())
            }
            SystemCommand::Reboot => self.call(
                LOGIN,
                "/org/freedesktop/login1",
                "org.freedesktop.login1.Manager",
                "Reboot",
                false,
            ),
            SystemCommand::PowerOff => self.call(
                LOGIN,
                "/org/freedesktop/login1",
                "org.freedesktop.login1.Manager",
                "PowerOff",
                false,
            ),
        };
        if let Err(err) = result {
            tracing::warn!(%err, "system");
            if let Some(what) = failure {
                let _ = self.out.send(Update::Failed(Failure::Command(what)));
            }
        }
    }

    fn set<T>(
        &self,
        dest: &'static str,
        path: &'static str,
        iface: &'static str,
        name: &str,
        value: T,
    ) -> Result<(), String>
    where
        T: Into<zbus::zvariant::Value<'static>> + 'static,
    {
        let proxy = self.sys(dest, path, iface).ok_or("no system bus")?;
        proxy.set_property(name, value).map_err(|e| e.to_string())
    }

    /// Sets the radio, then follows it on a thread of its own: the device coming up, the scan,
    /// the network it joins. Each change is read back at once, not at the next poll.
    fn wifi(&self, on: bool) -> Result<(), String> {
        let switch = self.wifi_switches.fetch_add(1, Ordering::SeqCst) + 1;
        self.wifi_joins.fetch_add(1, Ordering::SeqCst);
        let result = self.set(
            NM,
            "/org/freedesktop/NetworkManager",
            NM,
            "WirelessEnabled",
            on,
        );
        let (Ok(()), Some(conn)) = (&result, self.system.clone()) else {
            let _ = self.out.send(Update::Turn(Radio::Wifi, Step::Failed));
            return result;
        };
        let (out, switches) = (self.out.clone(), self.wifi_switches.clone());
        let (joins, scanned) = (self.wifi_joins.clone(), self.wifi_scanned.clone());
        std::thread::spawn(move || {
            let reader = Services {
                system: Some(conn.clone()),
                out: out.clone(),
                reconnect: Vec::new(),
                wifi_switches: switches.clone(),
                wifi_joins: joins,
                wifi_scanned: scanned,
                battery: Default::default(),
                profiles: Default::default(),
                not_vpns: Default::default(),
                not_hotspots: Default::default(),
            };
            let mut follow = Follow::new(Instant::now());
            let mut shown = None;
            loop {
                let (phase, last_scan) = nm::phase(&conn, on);
                let step = follow.step(phase, last_scan, Instant::now());
                if switches.load(Ordering::SeqCst) != switch {
                    return;
                }
                if shown != Some(phase) {
                    shown = Some(phase);
                    let _ = out.send(Update::Network(reader.network()));
                }
                let _ = out.send(Update::Turn(Radio::Wifi, step));
                if step != Step::Wait(phase) {
                    return;
                }
                std::thread::sleep(radio::POLL);
            }
        });
        Ok(())
    }

    /// BlueZ answers a power switch once the adapter is there, which takes a moment, so on a
    /// thread of its own: brightness and volume do not wait behind it.
    fn bluetooth(&mut self, on: bool, scan: bool) -> Result<(), String> {
        let found = self.system.as_ref().and_then(bluetooth_adapter);
        let (Some(conn), Some((adapter, connected))) = (self.system.clone(), found) else {
            let _ = self.out.send(Update::Turn(Radio::Bluetooth, Step::Failed));
            return Err("no Bluetooth adapter".into());
        };
        if !on {
            self.reconnect = connected;
        }
        let reconnect = if on {
            std::mem::take(&mut self.reconnect)
        } else {
            Vec::new()
        };
        let out = self.out.clone();
        std::thread::spawn(move || {
            let adapter = proxy(&conn, BLUEZ, adapter, ADAPTER);
            let result = adapter
                .as_ref()
                .map_err(Clone::clone)
                .and_then(|p| p.set_property("Powered", on).map_err(zbus::Error::from));
            if let Err(err) = &result {
                tracing::warn!(%err, on, "bluetooth power");
            }
            let _ = out.send(Update::Turn(
                Radio::Bluetooth,
                if result.is_ok() {
                    Step::Done
                } else {
                    Step::Failed
                },
            ));
            if let (Ok(()), Ok(adapter), true) = (result, adapter, on) {
                if scan && let Err(err) = adapter.call_method("StartDiscovery", &()) {
                    tracing::warn!(%err, "bluetooth discovery");
                }
                bluetooth_reconnect(&conn, reconnect);
            }
        });
        Ok(())
    }

    fn call(
        &self,
        dest: &'static str,
        path: &'static str,
        iface: &'static str,
        method: &str,
        arg: bool,
    ) -> Result<(), String> {
        let proxy = self.sys(dest, path, iface).ok_or("no system bus")?;
        proxy
            .call_method(method, &(arg,))
            .map(|_| ())
            .map_err(|e| e.to_string())
    }

    fn read(&self, domain: Domain) -> Option<Update> {
        Some(match domain {
            Domain::Network => Update::Network(self.network()),
            Domain::WifiList => Update::WifiList(self.wifi_list()),
            Domain::Sound => Update::Sound(sound()?),
            Domain::Audio => {
                let mic_muted = level("@DEFAULT_AUDIO_SOURCE@").map(|(_, muted)| muted);
                Update::Audio(level("@DEFAULT_AUDIO_SINK@").map_or(
                    Audio {
                        mic_muted,
                        ..Audio::default()
                    },
                    |(v, muted)| Audio {
                        volume: Some(v),
                        muted,
                        mic_muted,
                    },
                ))
            }
            Domain::Power => Update::Power(self.power()),
            Domain::Vpn => Update::Vpns(
                self.system
                    .as_ref()
                    .map(|conn| nm::vpns(conn, &mut self.not_vpns.lock().unwrap()))
                    .unwrap_or_default(),
            ),
            Domain::Hotspot => {
                Update::Hotspot(self.system.as_ref().and_then(|conn| {
                    nm::hotspot_saved(conn, &mut self.not_hotspots.lock().unwrap())
                }))
            }
            _ => return None,
        })
    }

    /// NetworkManager's view; without it, whether a wireless interface is up.
    fn network(&self) -> Network {
        let nm = self.sys(NM, "/org/freedesktop/NetworkManager", NM);
        let Some(wifi) = nm
            .as_ref()
            .and_then(|p| p.get_property::<bool>("WirelessEnabled").ok())
        else {
            return super::sampler::network(&super::root());
        };
        let conn = self.system.as_ref();
        let active = |path: &OwnedObjectPath| -> Option<Proxy<'_>> {
            proxy(
                conn?,
                NM,
                path.clone(),
                "org.freedesktop.NetworkManager.Connection.Active",
            )
            .ok()
        };
        let connection = nm
            .as_ref()
            .and_then(|p| p.get_property::<OwnedObjectPath>("PrimaryConnection").ok())
            .filter(|p| p.as_str() != "/")
            .and_then(|path| active(&path)?.get_property::<String>("Id").ok());
        let ap = conn.and_then(nm::ap_device);
        let hotspot = conn.filter(|_| ap.is_some()).and_then(nm::hotspot);
        let hotspot_path = hotspot.as_ref().map(|(path, _)| path);
        let up: Vec<String> = nm
            .as_ref()
            .and_then(|p| {
                p.get_property::<Vec<OwnedObjectPath>>("ActiveConnections")
                    .ok()
            })
            .unwrap_or_default()
            .iter()
            .filter(|path| Some(*path) != hotspot_path)
            .filter_map(|path| {
                let a = active(path)?;
                a.get_property::<u32>("State")
                    .is_ok_and(|s| s == ACTIVE_ACTIVATED)
                    .then(|| a.get_property::<String>("Type").ok())?
            })
            .collect();
        let wifi_up = up.iter().any(|kind| kind == "802-11-wireless");
        let vpn = up.iter().any(|kind| kind == "vpn" || kind == "wireguard");
        let (wireless, signal, connecting) = self.wifi_device();
        let airplane = subline_sysinfo::rfkill::airplane(&super::root());
        let hotspot_on = ap.map(|_| hotspot.is_some());
        let hotspot_ssid = hotspot.map(|(_, ssid)| ssid);
        Network {
            wifi: Some(wifi),
            connection,
            wifi_up,
            wireless,
            signal: signal.filter(|_| wifi_up),
            connecting: connecting && !wifi_up,
            airplane,
            hotspot: hotspot_on,
            hotspot_ssid,
            vpn,
        }
    }

    /// Whether there is a Wi-Fi device, the signal of its access point, and whether it is on its
    /// way up; the one that is up, else one that is coming up, else the first.
    fn wifi_device(&self) -> (bool, Option<u8>, bool) {
        let Some(conn) = self.system.as_ref() else {
            return (false, None, false);
        };
        let Some((state, path)) = nm::wifi_devices(conn)
            .into_iter()
            .max_by_key(|(state, _)| *state)
        else {
            return (false, None, false);
        };
        let signal = proxy(conn, NM, path, WIRELESS)
            .ok()
            .and_then(|w| w.get_property::<OwnedObjectPath>("ActiveAccessPoint").ok())
            .filter(|ap| ap.as_str() != "/")
            .and_then(|ap| {
                proxy(conn, NM, ap, "org.freedesktop.NetworkManager.AccessPoint")
                    .ok()?
                    .get_property::<u8>("Strength")
                    .ok()
            });
        (true, signal, device_connecting(state))
    }

    fn wifi_scan(&self) {
        let Some(conn) = self.system.as_ref() else {
            return;
        };
        let Some((_, device)) = nm::wifi_devices(conn).into_iter().next() else {
            return;
        };
        *self.wifi_scanned.lock().unwrap() = Some(Instant::now());
        nm::scan(conn, device.as_str());
    }

    /// The access points as networks, the saved connections, and the device's state.
    fn wifi_list(&self) -> WifiList {
        use subline_services::wifi::{networks, ordered};
        let Some(wifi) = self
            .system
            .as_ref()
            .and_then(|conn| nm::read(conn).ok())
            .filter(|w| w.device.is_some())
        else {
            return WifiList::default();
        };
        // The list is read only while it is shown: looked for again every so often meanwhile.
        if self
            .wifi_scanned
            .lock()
            .unwrap()
            .is_none_or(|at| at.elapsed() >= WIFI_SCAN_EVERY)
        {
            self.wifi_scan();
        }
        let active = wifi.active_ssid();
        let networks = ordered(networks(&wifi.aps, &wifi.saved), active.as_deref());
        WifiList {
            device: wifi.device,
            networks,
            active,
            state: wifi.state,
            last_scan: wifi.last_scan,
            looked: false,
        }
    }

    /// Joined and followed to its end on a thread of its own.
    fn wifi_connect(
        &self,
        network: subline_services::wifi::Network,
        device: String,
        password: Option<String>,
    ) -> Result<(), String> {
        let conn = self.system.clone().ok_or("no system bus")?;
        let key = network.key();
        let out = self.out.clone();
        let (joins, join) = (
            self.wifi_joins.clone(),
            self.wifi_joins.fetch_add(1, Ordering::SeqCst) + 1,
        );
        let _ = out.send(Update::Busy(key.clone(), true));
        std::thread::spawn(move || {
            let joined = nm::join(&conn, &network, &device, password.as_deref());
            let _ = out.send(Update::Busy(key, false));
            let failed = match joined {
                Ok(()) => false,
                Err(nm::JoinError::Refused(err)) => {
                    tracing::warn!(%err, network = network.name, "wifi");
                    true
                }
                // Given up for another network, or with the radio, it did not fail.
                Err(nm::JoinError::Down) => joins.load(Ordering::SeqCst) == join,
            };
            if failed {
                let _ = out.send(Update::Failed(Failure::Wifi(network.name)));
            }
        });
        Ok(())
    }

    /// Up, down, or named and secured anew, on a thread of its own, followed until NetworkManager
    /// has it so.
    fn hotspot(&self, turn: HotspotTurn) -> Result<(), String> {
        let Some(conn) = self.system.clone() else {
            let _ = self.out.send(Update::Turn(Radio::Hotspot, Step::Failed));
            return Err("no system bus".into());
        };
        let out = self.out.clone();
        let reader = Services {
            system: Some(conn.clone()),
            out: out.clone(),
            reconnect: Vec::new(),
            wifi_switches: Arc::default(),
            wifi_joins: Arc::default(),
            wifi_scanned: Arc::default(),
            battery: Default::default(),
            profiles: Default::default(),
            not_vpns: Default::default(),
            not_hotspots: Default::default(),
        };
        std::thread::spawn(move || {
            // A change to one that is down is not a turn, whose failure the tile would tell.
            let quiet_change =
                matches!(turn, HotspotTurn::Change(..)) && nm::hotspot(&conn).is_none();
            let result =
                match turn {
                    HotspotTurn::Start(make) => {
                        nm::hotspot_start(&conn, make).map_err(|e| format!("{e:?}"))
                    }
                    HotspotTurn::Stop => nm::hotspot_stop(&conn)
                        .map_err(|e| e.to_string())
                        .and_then(|()| {
                            let start = Instant::now();
                            while nm::hotspot(&conn).is_some() {
                                if start.elapsed() > radio::TURN_LIMIT {
                                    return Err("still up".into());
                                }
                                std::thread::sleep(radio::POLL);
                            }
                            Ok(())
                        }),
                    HotspotTurn::Change(ssid, password) => {
                        nm::hotspot_change(&conn, &ssid, &password).map_err(|e| format!("{e:?}"))
                    }
                };
            if let Err(err) = &result {
                tracing::warn!(%err, "hotspot");
                if quiet_change {
                    let _ = out.send(Update::Failed(Failure::Command("hotspot")));
                }
            }
            let _ = out.send(Update::Network(reader.network()));
            let _ = out.send(Update::Hotspot(nm::hotspot_saved(
                &conn,
                &mut Default::default(),
            )));
            let _ = out.send(Update::Turn(
                Radio::Hotspot,
                if result.is_ok() {
                    Step::Done
                } else {
                    Step::Failed
                },
            ));
        });
        Ok(())
    }

    fn bluetooth_scan(&self, on: bool) -> Result<(), String> {
        let conn = self.system.as_ref().ok_or("no system bus")?;
        let (path, _) = bluetooth_adapter(conn).ok_or("no Bluetooth adapter")?;
        let adapter = proxy(conn, BLUEZ, path, ADAPTER).map_err(|e| e.to_string())?;
        // Only while powered; a StopDiscovery for nothing started only fails.
        if !adapter.get_property::<bool>("Powered").unwrap_or(false) {
            return Ok(());
        }
        adapter
            .call_method(
                if on {
                    "StartDiscovery"
                } else {
                    "StopDiscovery"
                },
                &(),
            )
            .map(|_| ())
            .map_err(|e| e.to_string())
    }

    /// Each call waits until the device answers, so on a thread of its own.
    fn bluetooth_device(&self, path: String, name: String, op: BluetoothOp) {
        let Some(conn) = self.system.clone() else {
            return;
        };
        let out = self.out.clone();
        std::thread::spawn(move || {
            let _ = out.send(Update::Busy(path.clone(), true));
            let result = match op {
                BluetoothOp::Connect => bluez::connect(&conn, &path),
                BluetoothOp::Disconnect => bluez::disconnect(&conn, &path),
                BluetoothOp::Pair => match bluez::pair(&conn, &path, || {}) {
                    Ok(untrusted) => {
                        if let Some(err) = untrusted {
                            tracing::warn!(%err, device = path, "bluetooth trust");
                        }
                        Ok(())
                    }
                    Err(bluez::PairError::Pair(err) | bluez::PairError::Connect(err)) => Err(err),
                },
            };
            let _ = out.send(Update::Busy(path.clone(), false));
            if let Err(err) = result {
                tracing::warn!(%err, device = path, ?op, "bluetooth");
                let _ = out.send(Update::Failed(Failure::Bluetooth(name, op)));
            }
        });
    }

    /// A saved VPN up (followed on a thread of its own until it is, told if it does not come)
    /// or its active connection down.
    fn vpn(&self, path: String, active: Option<String>) -> Result<(), String> {
        let conn = self.system.clone().ok_or("no system bus")?;
        let out = self.out.clone();
        let _ = out.send(Update::Busy(path.clone(), true));
        std::thread::spawn(move || {
            let result = match &active {
                Some(active) => nm::vpn_down(&conn, active),
                None => nm::vpn_up(&conn, &path, VPN_PATIENCE),
            };
            let _ = out.send(Update::Vpns(nm::vpns(&conn, &mut Default::default())));
            let _ = out.send(Update::Busy(path.clone(), false));
            if let Err(err) = result {
                tracing::warn!(%err, path, "vpn");
                let _ = out.send(Update::Failed(Failure::Command("vpn")));
            }
        });
        Ok(())
    }

    /// The battery UPower can hold at a charge limit, looked for until it is found: UPower may
    /// come up after the first reading.
    fn battery(&self) -> Option<String> {
        let mut known = self.battery.lock().unwrap();
        if known.is_none() {
            let devices: Vec<OwnedObjectPath> = self
                .sys(UPOWER, "/org/freedesktop/UPower", UPOWER)?
                .call("EnumerateDevices", &())
                .ok()?;
            *known = devices.into_iter().map(|d| d.to_string()).find(|path| {
                let device = self
                    .system
                    .as_ref()
                    .and_then(|c| proxy(c, UPOWER, path.as_str(), UPOWER_DEVICE).ok());
                device.is_some_and(|d| {
                    d.get_property::<u32>("Type").ok() == Some(UPOWER_BATTERY)
                        && d.get_property::<bool>("PowerSupply").unwrap_or(false)
                })
            });
        }
        known.clone()
    }

    fn charge_limit(&self, on: bool) -> Result<(), String> {
        let path = self.battery().ok_or("no battery")?;
        let device = self
            .system
            .as_ref()
            .and_then(|c| proxy(c, UPOWER, path.as_str(), UPOWER_DEVICE).ok())
            .ok_or("no system bus")?;
        device
            .call::<_, _, ()>("EnableChargeThreshold", &(on,))
            .map_err(|e| e.to_string())
    }

    fn power(&self) -> Power {
        let ppd = self.sys(PROFILES, "/net/hadess/PowerProfiles", PROFILES);
        let profile = ppd
            .as_ref()
            .and_then(|p| p.get_property::<String>("ActiveProfile").ok());
        // The daemon's profiles do not change while it runs: read until there are some.
        let mut profiles = self.profiles.lock().unwrap();
        if profiles.is_empty() {
            *profiles = ppd
                .and_then(|p| p.get_property::<Vec<std::collections::HashMap<String, zbus::zvariant::OwnedValue>>>("Profiles").ok())
                .map(|list| list.iter().filter_map(|p| String::try_from(p.get("Profile")?.try_clone().ok()?).ok()).collect())
                .unwrap_or_default();
        }
        let profiles = if profile.is_some() {
            profiles.clone()
        } else {
            Vec::new()
        };
        let charge_limit = self.battery().and_then(|path| {
            let d = proxy(self.system.as_ref()?, UPOWER, path.as_str(), UPOWER_DEVICE).ok()?;
            d.get_property::<bool>("ChargeThresholdSupported")
                .ok()?
                .then_some(())?;
            Some((
                d.get_property("ChargeThresholdEnabled").unwrap_or(false),
                d.get_property("ChargeEndThreshold").unwrap_or(100),
            ))
        });
        let saver = profile.as_deref().map(|p| p == "power-saver");
        let upower = self
            .sys(
                UPOWER,
                "/org/freedesktop/UPower/devices/DisplayDevice",
                "org.freedesktop.UPower.Device",
            )
            .and_then(|p| {
                if !p.get_property::<bool>("IsPresent").ok()? {
                    return None;
                }
                Some(Times {
                    to_empty: p.get_property("TimeToEmpty").unwrap_or(0),
                    to_full: p.get_property("TimeToFull").unwrap_or(0),
                })
            });
        Power {
            saver,
            upower,
            profile,
            profiles,
            charge_limit,
        }
    }
}

/// Through logind, which may set it for the session's user; outside a logind session
/// the file itself, if it lets us.
fn brightness(services: &Services, fraction: f64) -> Result<(), String> {
    let root = super::root();
    let (name, value) = Backlight::value_for(&root, fraction).ok_or("no backlight")?;
    let proxy = services
        .sys(
            LOGIN,
            "/org/freedesktop/login1/session/auto",
            "org.freedesktop.login1.Session",
        )
        .ok_or("no system bus")?;
    match proxy.call_method("SetBrightness", &("backlight", name.as_str(), value as u32)) {
        Ok(_) => Ok(()),
        Err(_) => std::fs::write(
            root.path(format!("/sys/class/backlight/{name}/brightness")),
            value.to_string(),
        )
        .map_err(|e| e.to_string()),
    }
}

/// Through logind as the backlight is, else the file.
fn led(services: &Services, name: &str, value: u32) -> Result<(), String> {
    let proxy = services
        .sys(
            LOGIN,
            "/org/freedesktop/login1/session/auto",
            "org.freedesktop.login1.Session",
        )
        .ok_or("no system bus")?;
    match proxy.call_method("SetBrightness", &("leds", name, value)) {
        Ok(_) => Ok(()),
        Err(_) => std::fs::write(
            super::root().path(format!("/sys/class/leds/{name}/brightness")),
            value.to_string(),
        )
        .map_err(|e| e.to_string()),
    }
}

fn tool(var: &str, default: &str) -> std::ffi::OsString {
    std::env::var_os(var).unwrap_or_else(|| default.into())
}

/// The volume raised is meant to be heard: wpctl leaves a muted sink muted.
fn unmute() {
    let _ = run(&wpctl(), &["set-mute", "@DEFAULT_AUDIO_SINK@", "0"]);
}

fn wpctl() -> std::ffi::OsString {
    tool("SUBLINE_WPCTL", "wpctl")
}

/// PipeWire's sinks and sources, from one pw-dump.
fn sound() -> Option<subline_services::audio::Audio> {
    use subline_services::audio;
    let out = Command::new(tool("SUBLINE_PW_DUMP", "pw-dump"))
        .output()
        .ok()
        .filter(|o| o.status.success())?;
    let mut graph = audio::Graph::new();
    audio::apply(&mut graph, serde_json::from_slice(&out.stdout).ok()?);
    Some(audio::audio(&graph))
}

/// RFKILL_OP_CHANGE_ALL for RFKILL_TYPE_ALL, as struct rfkill_event: idx, type, op, soft, hard.
fn airplane(on: bool) -> Result<(), String> {
    use std::io::Write;
    let path = tool("SUBLINE_RFKILL", "/dev/rfkill");
    let event = [0, 0, 0, 0, 0, 3, on as u8, 0];
    std::fs::OpenOptions::new()
        .write(true)
        .open(&path)
        .and_then(|mut f| f.write_all(&event))
        .map_err(|e| format!("{}: {e}", path.to_string_lossy()))
}

fn level(node: &str) -> Option<(f64, bool)> {
    let out = Command::new(wpctl())
        .args(["get-volume", node])
        .output()
        .ok()?;
    let text = String::from_utf8_lossy(&out.stdout);
    let v = text.split_whitespace().nth(1)?.parse().ok()?;
    Some((v, text.contains("MUTED")))
}

fn run(program: &std::ffi::OsStr, args: &[&str]) -> Result<(), String> {
    let status = Command::new(program)
        .args(args)
        .status()
        .map_err(|e| e.to_string())?;
    if status.success() {
        Ok(())
    } else {
        Err(format!("{}: {status}", program.to_string_lossy()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_burst_keeps_the_last_set_of_each_kind() {
        use SystemCommand::*;
        let kept = coalesce(vec![
            Brightness(0.1),
            Volume(0.2),
            Brightness(0.3),
            Volume(0.4),
            Sound("a"),
            Volume(0.5),
            Wifi(true),
            Volume(0.6),
            Brightness(0.7),
            ToggleMute,
        ]);
        assert_eq!(
            format!("{kept:?}"),
            format!(
                "{:?}",
                [
                    Volume(0.4),
                    Sound("a"),
                    Wifi(true),
                    Volume(0.6),
                    Brightness(0.7),
                    ToggleMute
                ]
            )
        );
        assert_eq!(
            kept.iter()
                .filter_map(SystemCommand::domain)
                .collect::<Vec<_>>(),
            [Domain::Audio, Domain::Network, Domain::Audio, Domain::Audio]
        );
        let led = |name: &str, value| Led {
            name: name.into(),
            value,
        };
        let kept = coalesce(vec![led("keys", 1), led("torch", 255), led("keys", 3)]);
        assert_eq!(
            format!("{kept:?}"),
            format!("{:?}", [led("torch", 255), led("keys", 3)]),
            "each LED by itself"
        );
        assert!(coalesce(Vec::new()).is_empty());
    }
}
