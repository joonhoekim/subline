//! The D-Bus side: NetworkManager, BlueZ, power-profiles-daemon, UPower, logind, `wpctl` and
//! `pw-dump`, and rfkill, read and set on a thread of its own so a slow service never holds up a
//! frame. What waits on a device (a Bluetooth connection, a Wi-Fi activation) waits on a thread
//! of its own again. `SUBLINE_WPCTL`, `SUBLINE_PW_DUMP` and `SUBLINE_RFKILL` stand in for the
//! programs and the device in tests.

use std::{
    collections::HashMap,
    process::Command,
    sync::{
        Arc, mpsc,
        atomic::{AtomicU64, Ordering},
    },
    time::{Duration, Instant},
};

use smithay::reexports::calloop::channel;
use subline_services::{
    radio::{self, Follow, Step},
    wifi::{ACTIVE_ACTIVATED, active_gone, device_connecting},
};
use subline_sysinfo::Backlight;
use zbus::{
    blocking::{Connection, Proxy},
    zvariant::{OwnedObjectPath, OwnedValue},
};

/// A proxy that reads properties when asked: these are made, read once and dropped, and a
/// caching one would subscribe to changes and fetch every property first.
fn proxy<'a, P>(conn: &Connection, dest: &'a str, path: P, iface: &'a str) -> zbus::Result<Proxy<'a>>
where
    P: TryInto<zbus::zvariant::ObjectPath<'a>>,
    P::Error: Into<zbus::Error>,
{
    zbus::blocking::proxy::Builder::new(conn).destination(dest)?.path(path)?.interface(iface)?.cache_properties(zbus::proxy::CacheProperties::No).build()
}

use super::{Audio, Domain, Failure, Network, Periods, Power, Radio, Schedule, Times, Update, WifiList};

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
    WifiConnect { network: subline_services::wifi::Network, device: String, password: Option<String> },
    /// The adapter's power, and whether to look for devices once it is on.
    Bluetooth { on: bool, scan: bool },
    /// The adapter looks for devices, or stops.
    BluetoothScan(bool),
    BluetoothDevice { path: String, name: String, op: BluetoothOp },
    /// Every radio blocked by software, or let go.
    Airplane(bool),
    /// A PipeWire node made the default of its kind.
    DefaultNode(u32),
    PowerSaver(bool),
    /// power-profiles-daemon's profile, by its name.
    PowerProfile(&'static str),
    /// 0..1 of the backlight's range.
    Brightness(f64),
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
            SystemCommand::WifiScan | SystemCommand::WifiConnect { .. } => Some(Domain::WifiList),
            SystemCommand::DefaultNode(_) => Some(Domain::Sound),
            SystemCommand::Bluetooth { .. } | SystemCommand::BluetoothScan(_) | SystemCommand::BluetoothDevice { .. } => None,
            SystemCommand::PowerSaver(_) | SystemCommand::PowerProfile(_) => Some(Domain::Power),
            SystemCommand::Volume(_) | SystemCommand::VolumeStep(_) | SystemCommand::ToggleMute | SystemCommand::ToggleMicMute => Some(Domain::Audio),
            SystemCommand::Brightness(_) | SystemCommand::Sound(_) | SystemCommand::Reboot | SystemCommand::PowerOff => None,
        }
    }
}

/// A burst of commands as worth carrying out: a brightness or volume set that a later one of its
/// kind replaces is left out, except a volume set that a sound after it is to be heard at.
fn coalesce(commands: Vec<SystemCommand>) -> Vec<SystemCommand> {
    let (mut brightness, mut volume) = (false, false);
    let mut kept: Vec<SystemCommand> = commands
        .into_iter()
        .rev()
        .filter(|command| match command {
            SystemCommand::Brightness(_) => !std::mem::replace(&mut brightness, true),
            SystemCommand::Volume(_) => !std::mem::replace(&mut volume, true),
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
}

const NM: &str = "org.freedesktop.NetworkManager";
const BLUEZ: &str = "org.bluez";
const PROFILES: &str = "net.hadess.PowerProfiles";
const WIFI_SCAN_EVERY: Duration = Duration::from_secs(15);
const UPOWER: &str = "org.freedesktop.UPower";
const LOGIN: &str = "org.freedesktop.login1";

/// NM_DEVICE_TYPE_WIFI.
const DEVICE_WIFI: u32 = 2;
const WIRELESS: &str = "org.freedesktop.NetworkManager.Device.Wireless";
const ADAPTER: &str = "org.bluez.Adapter1";

/// Whether an active connection comes up (true) or goes (false), two minutes at most.
fn follow(conn: &Connection, active: &OwnedObjectPath) -> bool {
    for _ in 0..240 {
        let state = proxy(conn, NM, active.clone(), "org.freedesktop.NetworkManager.Connection.Active").ok().and_then(|p| p.get_property::<u32>("State").ok());
        match state {
            Some(ACTIVE_ACTIVATED) => return true,
            Some(s) if active_gone(s) => return false,
            None => return false,
            _ => std::thread::sleep(Duration::from_millis(500)),
        }
    }
    false
}

/// The Wi-Fi devices and their states.
fn wifi_devices(conn: &Connection) -> Vec<(u32, OwnedObjectPath)> {
    let paths: Vec<OwnedObjectPath> = proxy(conn, NM, "/org/freedesktop/NetworkManager", NM).and_then(|p| p.call("GetDevices", &())).unwrap_or_default();
    paths
        .into_iter()
        .filter_map(|path| {
            let device = proxy(conn, NM, path.clone(), "org.freedesktop.NetworkManager.Device").ok()?;
            (device.get_property::<u32>("DeviceType").ok()? == DEVICE_WIFI).then(|| (device.get_property::<u32>("State").unwrap_or(0), path))
        })
        .collect()
}

/// Where Wi-Fi switched to `on` is, and its device's last scan.
fn wifi_phase(conn: &Connection, on: bool) -> (radio::Phase, Option<i64>) {
    let enabled = proxy(conn, NM, "/org/freedesktop/NetworkManager", NM).and_then(|p| p.get_property::<bool>("WirelessEnabled")).unwrap_or(!on);
    let device = wifi_devices(conn).into_iter().max_by_key(|(state, _)| *state);
    let last_scan = device.as_ref().and_then(|(_, path)| proxy(conn, NM, path.clone(), WIRELESS).ok()?.get_property::<i64>("LastScan").ok());
    (subline_services::wifi::phase(on, enabled, device.map(|(state, _)| state)), last_scan)
}

/// BlueZ's adapter (hci0, else the first) and the devices connected on it.
fn bluetooth_adapter(conn: &Connection) -> Option<(String, Vec<OwnedObjectPath>)> {
    let objects: zbus::fdo::ManagedObjects = proxy(conn, BLUEZ, "/", "org.freedesktop.DBus.ObjectManager").and_then(|p| p.call("GetManagedObjects", &())).ok()?;
    let (adapter, devices) = subline_services::bluetooth::read(&objects);
    let connected = devices.into_iter().filter(|d| d.connected).filter_map(|d| OwnedObjectPath::try_from(d.path).ok()).collect();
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
                let Ok(device) = proxy(&conn, BLUEZ, path.as_str(), "org.bluez.Device1") else { return };
                if device.get_property::<bool>("Connected").unwrap_or(false) || device.call_method("Connect", &()).is_ok() {
                    return;
                }
            }
            tracing::warn!(device = path.as_str(), "bluetooth device did not reconnect");
        });
    }
}

impl Services {
    fn connect(out: channel::Sender<Update>) -> Self {
        let system = Connection::system().inspect_err(|err| tracing::warn!(%err, "system bus")).ok();
        Self { system, out, reconnect: Vec::new(), wifi_switches: Arc::default(), wifi_joins: Arc::default(), wifi_scanned: Arc::default() }
    }

    fn proxy<'a>(conn: &'a Option<Connection>, dest: &'static str, path: &'static str, iface: &'static str) -> Option<Proxy<'a>> {
        proxy(conn.as_ref()?, dest, path, iface).ok()
    }

    fn sys(&self, dest: &'static str, path: &'static str, iface: &'static str) -> Option<Proxy<'_>> {
        Self::proxy(&self.system, dest, path, iface)
    }

    fn apply(&mut self, command: SystemCommand) {
        let failure = command.failure();
        let result: Result<(), String> = match command {
            SystemCommand::Wifi(on) => self.wifi(on),
            SystemCommand::WifiScan => self.wifi_scan(),
            SystemCommand::WifiConnect { network, device, password } => self.wifi_connect(network, device, password),
            SystemCommand::BluetoothScan(on) => self.bluetooth_scan(on),
            SystemCommand::BluetoothDevice { path, name, op } => {
                self.bluetooth_device(path, name, op);
                Ok(())
            }
            SystemCommand::Airplane(on) => airplane(on),
            SystemCommand::DefaultNode(id) => run(&tool("SUBLINE_WPCTL", "wpctl"), &["set-default", &id.to_string()]),
            SystemCommand::Bluetooth { on, scan } => self.bluetooth(on, scan),
            SystemCommand::PowerSaver(on) => self.set(PROFILES, "/net/hadess/PowerProfiles", PROFILES, "ActiveProfile", if on { "power-saver" } else { "balanced" }),
            SystemCommand::PowerProfile(profile) => self.set(PROFILES, "/net/hadess/PowerProfiles", PROFILES, "ActiveProfile", profile),
            SystemCommand::Brightness(fraction) => brightness(self, fraction),
            SystemCommand::VolumeStep(step) => {
                if step > 0.0 {
                    unmute();
                }
                let arg = format!("{:.0}%{}", step.abs() * 100.0, if step > 0.0 { "+" } else { "-" });
                run(&wpctl(), &["set-volume", "-l", "1.0", "@DEFAULT_AUDIO_SINK@", &arg])
            }
            SystemCommand::ToggleMute => run(&wpctl(), &["set-mute", "@DEFAULT_AUDIO_SINK@", "toggle"]),
            SystemCommand::ToggleMicMute => run(&wpctl(), &["set-mute", "@DEFAULT_AUDIO_SOURCE@", "toggle"]),
            SystemCommand::Volume(v) => {
                if v > 0.0 {
                    unmute();
                }
                run(&wpctl(), &["set-volume", "@DEFAULT_AUDIO_SINK@", &format!("{:.2}", v.clamp(0.0, 1.0))])
            }
            SystemCommand::Sound(name) => {
                super::sound::play(name);
                Ok(())
            }
            SystemCommand::Reboot => self.call(LOGIN, "/org/freedesktop/login1", "org.freedesktop.login1.Manager", "Reboot", false),
            SystemCommand::PowerOff => self.call(LOGIN, "/org/freedesktop/login1", "org.freedesktop.login1.Manager", "PowerOff", false),
        };
        if let Err(err) = result {
            tracing::warn!(%err, "system");
            if let Some(what) = failure {
                let _ = self.out.send(Update::Failed(Failure::Command(what)));
            }
        }
    }

    fn set<T>(&self, dest: &'static str, path: &'static str, iface: &'static str, name: &str, value: T) -> Result<(), String>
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
        let result = self.set(NM, "/org/freedesktop/NetworkManager", NM, "WirelessEnabled", on);
        let (Ok(()), Some(conn)) = (&result, self.system.clone()) else {
            let _ = self.out.send(Update::Turn(Radio::Wifi, Step::Failed));
            return result;
        };
        let (out, switches) = (self.out.clone(), self.wifi_switches.clone());
        let (joins, scanned) = (self.wifi_joins.clone(), self.wifi_scanned.clone());
        std::thread::spawn(move || {
            let reader = Services { system: Some(conn.clone()), out: out.clone(), reconnect: Vec::new(), wifi_switches: switches.clone(), wifi_joins: joins, wifi_scanned: scanned };
            let mut follow = Follow::new(Instant::now());
            let mut shown = None;
            loop {
                let (phase, last_scan) = wifi_phase(&conn, on);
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
        let reconnect = if on { std::mem::take(&mut self.reconnect) } else { Vec::new() };
        let out = self.out.clone();
        std::thread::spawn(move || {
            let adapter = proxy(&conn, BLUEZ, adapter, ADAPTER);
            let result = adapter.as_ref().map_err(Clone::clone).and_then(|p| p.set_property("Powered", on).map_err(zbus::Error::from));
            if let Err(err) = &result {
                tracing::warn!(%err, on, "bluetooth power");
            }
            let _ = out.send(Update::Turn(Radio::Bluetooth, if result.is_ok() { Step::Done } else { Step::Failed }));
            if let (Ok(()), Ok(adapter), true) = (result, adapter, on) {
                if scan && let Err(err) = adapter.call_method("StartDiscovery", &()) {
                    tracing::warn!(%err, "bluetooth discovery");
                }
                bluetooth_reconnect(&conn, reconnect);
            }
        });
        Ok(())
    }

    fn call(&self, dest: &'static str, path: &'static str, iface: &'static str, method: &str, arg: bool) -> Result<(), String> {
        let proxy = self.sys(dest, path, iface).ok_or("no system bus")?;
        proxy.call_method(method, &(arg,)).map(|_| ()).map_err(|e| e.to_string())
    }

    fn read(&self, domain: Domain) -> Option<Update> {
        Some(match domain {
            Domain::Network => Update::Network(self.network()),
            Domain::WifiList => Update::WifiList(self.wifi_list()),
            Domain::Sound => Update::Sound(sound()?),
            Domain::Audio => {
                let mic_muted = level("@DEFAULT_AUDIO_SOURCE@").map(|(_, muted)| muted);
                Update::Audio(level("@DEFAULT_AUDIO_SINK@").map_or(Audio { mic_muted, ..Audio::default() }, |(v, muted)| Audio { volume: Some(v), muted, mic_muted }))
            }
            Domain::Power => Update::Power(self.power()),
            _ => return None,
        })
    }

    /// NetworkManager's view; without it, whether a wireless interface is up.
    fn network(&self) -> Network {
        let nm = self.sys(NM, "/org/freedesktop/NetworkManager", NM);
        let Some(wifi) = nm.as_ref().and_then(|p| p.get_property::<bool>("WirelessEnabled").ok()) else {
            return super::sampler::network(&super::root());
        };
        let conn = self.system.as_ref();
        let active = |path: &OwnedObjectPath| -> Option<Proxy<'_>> { proxy(conn?, NM, path.clone(), "org.freedesktop.NetworkManager.Connection.Active").ok() };
        let connection = nm.as_ref().and_then(|p| p.get_property::<OwnedObjectPath>("PrimaryConnection").ok()).filter(|p| p.as_str() != "/").and_then(|path| active(&path)?.get_property::<String>("Id").ok());
        let wifi_up = nm.as_ref().and_then(|p| p.get_property::<Vec<OwnedObjectPath>>("ActiveConnections").ok()).unwrap_or_default().iter().any(|path| {
            active(path).is_some_and(|a| {
                a.get_property::<String>("Type").is_ok_and(|t| t == "802-11-wireless") && a.get_property::<u32>("State").is_ok_and(|s| s == ACTIVE_ACTIVATED)
            })
        });
        let (wireless, signal, connecting) = self.wifi_device();
        let airplane = subline_sysinfo::rfkill::airplane(&super::root());
        Network { wifi: Some(wifi), connection, wifi_up, wireless, signal: signal.filter(|_| wifi_up), connecting: connecting && !wifi_up, airplane }
    }

    /// Whether there is a Wi-Fi device, the signal of its access point, and whether it is on its
    /// way up; the one that is up, else one that is coming up, else the first.
    fn wifi_device(&self) -> (bool, Option<u8>, bool) {
        let Some(conn) = self.system.as_ref() else { return (false, None, false) };
        let Some((state, path)) = wifi_devices(conn).into_iter().max_by_key(|(state, _)| *state) else { return (false, None, false) };
        let signal = proxy(conn, NM, path, WIRELESS)
            .ok()
            .and_then(|w| w.get_property::<OwnedObjectPath>("ActiveAccessPoint").ok())
            .filter(|ap| ap.as_str() != "/")
            .and_then(|ap| proxy(conn, NM, ap, "org.freedesktop.NetworkManager.AccessPoint").ok()?.get_property::<u8>("Strength").ok());
        (true, signal, device_connecting(state))
    }

    fn wifi_path(&self) -> Option<OwnedObjectPath> {
        wifi_devices(self.system.as_ref()?).into_iter().next().map(|(_, path)| path)
    }

    fn wifi_scan(&self) -> Result<(), String> {
        let (Some(conn), Some(path)) = (self.system.as_ref(), self.wifi_path()) else { return Ok(()) };
        let wireless = proxy(conn, NM, path, WIRELESS).map_err(|e| e.to_string())?;
        *self.wifi_scanned.lock().unwrap() = Some(Instant::now());
        // NetworkManager refuses a scan soon after the last one; the list it has will do.
        let _ = wireless.call_method("RequestScan", &(HashMap::<&str, zbus::zvariant::Value>::new(),));
        Ok(())
    }

    /// The access points as networks, the saved connections, and the device's state.
    fn wifi_list(&self) -> WifiList {
        use subline_services::wifi::{Ap, networks, security};
        let (Some(conn), Some(path)) = (self.system.as_ref(), self.wifi_path()) else { return WifiList::default() };
        // The list is read only while it is shown: looked for again every so often meanwhile.
        if self.wifi_scanned.lock().unwrap().is_none_or(|at| at.elapsed() >= WIFI_SCAN_EVERY) {
            let _ = self.wifi_scan();
        }
        let device = proxy(conn, NM, path.clone(), "org.freedesktop.NetworkManager.Device").ok();
        let state = device.and_then(|d| d.get_property::<u32>("State").ok()).unwrap_or(0);
        let wireless = proxy(conn, NM, path.clone(), WIRELESS).ok();
        let ap = |path: &OwnedObjectPath| proxy(conn, NM, path.clone(), "org.freedesktop.NetworkManager.AccessPoint").ok();
        let aps: Vec<Ap> = wireless
            .as_ref()
            .and_then(|w| w.get_property::<Vec<OwnedObjectPath>>("AccessPoints").ok())
            .unwrap_or_default()
            .iter()
            .filter_map(|path| {
                let p = ap(path)?;
                let flag = |name| p.get_property::<u32>(name).unwrap_or(0);
                Some(Ap { path: path.to_string(), ssid: p.get_property("Ssid").ok()?, strength: p.get_property("Strength").unwrap_or(0), security: security(flag("Flags"), flag("WpaFlags"), flag("RsnFlags")) })
            })
            .collect();
        let last_scan = wireless.as_ref().and_then(|w| w.get_property::<i64>("LastScan").ok()).unwrap_or(0);
        let active = wireless.and_then(|w| w.get_property::<OwnedObjectPath>("ActiveAccessPoint").ok()).filter(|p| p.as_str() != "/").and_then(|p| ap(&p)?.get_property::<Vec<u8>>("Ssid").ok());
        let mut saved = HashMap::new();
        let connections: Vec<OwnedObjectPath> = self.sys(NM, "/org/freedesktop/NetworkManager/Settings", "org.freedesktop.NetworkManager.Settings").and_then(|p| p.call("ListConnections", &()).ok()).unwrap_or_default();
        for path in connections {
            let Ok(p) = proxy(conn, NM, path.clone(), "org.freedesktop.NetworkManager.Settings.Connection") else { continue };
            let Ok(settings) = p.call::<_, _, HashMap<String, HashMap<String, OwnedValue>>>("GetSettings", &()) else { continue };
            if let Some(ssid) = settings.get("802-11-wireless").and_then(|w| w.get("ssid")).and_then(|v| v.try_clone().ok()).and_then(|v| Vec::<u8>::try_from(v).ok()) {
                saved.entry(ssid).or_insert_with(|| path.to_string());
            }
        }
        let networks = subline_services::wifi::ordered(networks(&aps, &saved), active.as_deref());
        WifiList { device: Some(path.to_string()), networks, active, state, last_scan, looked: false }
    }

    /// Activated, or added with its password and activated; then followed to its end on a
    /// thread of its own. A connection made here that does not come up is taken away again.
    fn wifi_connect(&self, network: subline_services::wifi::Network, device: String, password: Option<String>) -> Result<(), String> {
        let conn = self.system.clone().ok_or("no system bus")?;
        let nm = self.sys(NM, "/org/freedesktop/NetworkManager", NM).ok_or("no NetworkManager")?;
        let path = |p: &str| OwnedObjectPath::try_from(p).map_err(|e| e.to_string());
        let (device, ap) = (path(&device)?, path(&network.ap)?);
        let started: Result<(OwnedObjectPath, Option<OwnedObjectPath>), String> = match &network.saved {
            Some(saved) => nm.call("ActivateConnection", &(path(saved)?, &device, &ap)).map(|active| (active, None)).map_err(|e| e.to_string()),
            None => {
                let settings = subline_services::wifi::connection(&network, password.as_deref());
                nm.call::<_, _, (OwnedObjectPath, OwnedObjectPath)>("AddAndActivateConnection", &(settings, &device, &ap)).map(|(added, active)| (active, Some(added))).map_err(|e| e.to_string())
            }
        };
        let key = network.key();
        let out = self.out.clone();
        let (joins, join) = (self.wifi_joins.clone(), self.wifi_joins.fetch_add(1, Ordering::SeqCst) + 1);
        let (active, added) = match started {
            Ok(started) => started,
            Err(err) => {
                let _ = out.send(Update::Busy(key, false));
                let _ = out.send(Update::Failed(Failure::Wifi(network.name)));
                return Err(err);
            }
        };
        let _ = out.send(Update::Busy(key.clone(), true));
        std::thread::spawn(move || {
            let up = follow(&conn, &active);
            if !up && let Some(added) = added {
                let _ = proxy(&conn, NM, added, "org.freedesktop.NetworkManager.Settings.Connection").and_then(|p| p.call_method("Delete", &()));
            }
            let _ = out.send(Update::Busy(key, false));
            // Given up for another network, or with the radio, it did not fail.
            if !up && joins.load(Ordering::SeqCst) == join {
                let _ = out.send(Update::Failed(Failure::Wifi(network.name)));
            }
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
        adapter.call_method(if on { "StartDiscovery" } else { "StopDiscovery" }, &()).map(|_| ()).map_err(|e| e.to_string())
    }

    /// Each call waits until the device answers, so on a thread of its own.
    fn bluetooth_device(&self, path: String, name: String, op: BluetoothOp) {
        let Some(conn) = self.system.clone() else { return };
        let out = self.out.clone();
        std::thread::spawn(move || {
            let _ = out.send(Update::Busy(path.clone(), true));
            let result = proxy(&conn, BLUEZ, path.as_str(), "org.bluez.Device1").and_then(|device| match op {
                BluetoothOp::Connect => device.call_method("Connect", &()).map(|_| ()),
                BluetoothOp::Disconnect => device.call_method("Disconnect", &()).map(|_| ()),
                BluetoothOp::Pair => {
                    match device.call_method("Pair", &()) {
                        Err(zbus::Error::MethodError(name, _, _)) if name.as_str() == "org.bluez.Error.AlreadyExists" => {}
                        other => drop(other?),
                    }
                    // Untrusted, it still connects now; only coming back by itself needs it.
                    if let Err(err) = device.set_property("Trusted", true) {
                        tracing::warn!(%err, device = path, "bluetooth trust");
                    }
                    device.call_method("Connect", &()).map(|_| ())
                }
            });
            let _ = out.send(Update::Busy(path.clone(), false));
            if let Err(err) = result {
                tracing::warn!(%err, device = path, ?op, "bluetooth");
                let _ = out.send(Update::Failed(Failure::Bluetooth(name, op)));
            }
        });
    }

    fn power(&self) -> Power {
        let saver = self.sys(PROFILES, "/net/hadess/PowerProfiles", PROFILES).and_then(|p| p.get_property::<String>("ActiveProfile").ok()).map(|p| p == "power-saver");
        let upower = self.sys(UPOWER, "/org/freedesktop/UPower/devices/DisplayDevice", "org.freedesktop.UPower.Device").and_then(|p| {
            if !p.get_property::<bool>("IsPresent").ok()? {
                return None;
            }
            Some(Times { to_empty: p.get_property("TimeToEmpty").unwrap_or(0), to_full: p.get_property("TimeToFull").unwrap_or(0) })
        });
        Power { saver, upower }
    }
}

/// Through logind, which may set it for the session's user; outside a logind session
/// (tools/drm.sh) the file itself, if it lets us.
fn brightness(services: &Services, fraction: f64) -> Result<(), String> {
    let root = super::root();
    // Never fully dark: a black screen with no way to see the slider.
    let (name, value) = Backlight::value_for(&root, fraction.clamp(0.02, 1.0)).ok_or("no backlight")?;
    let proxy = services.sys(LOGIN, "/org/freedesktop/login1/session/auto", "org.freedesktop.login1.Session").ok_or("no system bus")?;
    match proxy.call_method("SetBrightness", &("backlight", name.as_str(), value as u32)) {
        Ok(_) => Ok(()),
        Err(_) => std::fs::write(root.path(format!("/sys/class/backlight/{name}/brightness")), value.to_string()).map_err(|e| e.to_string()),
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
    let out = Command::new(tool("SUBLINE_PW_DUMP", "pw-dump")).output().ok().filter(|o| o.status.success())?;
    let mut graph = audio::Graph::new();
    audio::apply(&mut graph, serde_json::from_slice(&out.stdout).ok()?);
    Some(audio::audio(&graph))
}

/// RFKILL_OP_CHANGE_ALL for RFKILL_TYPE_ALL, as struct rfkill_event: idx, type, op, soft, hard.
fn airplane(on: bool) -> Result<(), String> {
    use std::io::Write;
    let path = tool("SUBLINE_RFKILL", "/dev/rfkill");
    let event = [0, 0, 0, 0, 0, 3, on as u8, 0];
    std::fs::OpenOptions::new().write(true).open(&path).and_then(|mut f| f.write_all(&event)).map_err(|e| format!("{}: {e}", path.to_string_lossy()))
}

fn level(node: &str) -> Option<(f64, bool)> {
    let out = Command::new(wpctl()).args(["get-volume", node]).output().ok()?;
    let text = String::from_utf8_lossy(&out.stdout);
    let v = text.split_whitespace().nth(1)?.parse().ok()?;
    Some((v, text.contains("MUTED")))
}

fn run(program: &std::ffi::OsStr, args: &[&str]) -> Result<(), String> {
    let status = Command::new(program).args(args).status().map_err(|e| e.to_string())?;
    if status.success() { Ok(()) } else { Err(format!("{}: {status}", program.to_string_lossy())) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_burst_keeps_the_last_set_of_each_kind() {
        use SystemCommand::*;
        let kept = coalesce(vec![Brightness(0.1), Volume(0.2), Brightness(0.3), Volume(0.4), Sound("a"), Volume(0.5), Wifi(true), Volume(0.6), Brightness(0.7), ToggleMute]);
        assert_eq!(format!("{kept:?}"), format!("{:?}", [Volume(0.4), Sound("a"), Wifi(true), Volume(0.6), Brightness(0.7), ToggleMute]));
        assert_eq!(kept.iter().filter_map(SystemCommand::domain).collect::<Vec<_>>(), [Domain::Audio, Domain::Network, Domain::Audio, Domain::Audio]);
        assert!(coalesce(Vec::new()).is_empty());
    }
}
