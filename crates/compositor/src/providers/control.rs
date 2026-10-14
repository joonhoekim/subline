//! The D-Bus side: NetworkManager, BlueZ, power-profiles-daemon, UPower, logind and `wpctl`, read and set on a thread of its own so a slow service never holds up a frame.

use std::{
    collections::HashMap,
    process::Command,
    sync::mpsc,
    time::{Duration, Instant},
};

use smithay::reexports::calloop::channel;
use subline_sysinfo::Backlight;
use zbus::{
    blocking::{Connection, Proxy},
    zvariant::{OwnedObjectPath, OwnedValue},
};

use super::{Audio, Bluetooth, Domain, Network, Periods, Power, Schedule, Times, Update};

#[derive(Debug, Clone)]
pub enum SystemCommand {
    Wifi(bool),
    Bluetooth(bool),
    PowerSaver(bool),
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
    /// The control domain whose reading it changes.
    fn domain(&self) -> Option<Domain> {
        match self {
            SystemCommand::Wifi(_) => Some(Domain::Network),
            SystemCommand::Bluetooth(_) => Some(Domain::Bluetooth),
            SystemCommand::PowerSaver(_) => Some(Domain::Power),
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
            let mut services = Services::connect();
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
    /// Devices connected when Bluetooth went off, to connect again when it comes back.
    reconnect: Vec<OwnedObjectPath>,
}

const NM: &str = "org.freedesktop.NetworkManager";
const BLUEZ: &str = "org.bluez";
const PROFILES: &str = "net.hadess.PowerProfiles";
const UPOWER: &str = "org.freedesktop.UPower";
const LOGIN: &str = "org.freedesktop.login1";

/// NM_ACTIVE_CONNECTION_STATE_ACTIVATED.
const ACTIVATED: u32 = 2;
/// NM_DEVICE_TYPE_WIFI.
const DEVICE_WIFI: u32 = 2;
/// NM_DEVICE_STATE_PREPARE up to NM_DEVICE_STATE_ACTIVATED.
const CONNECTING: std::ops::Range<u32> = 40..100;

impl Services {
    fn connect() -> Self {
        let system = Connection::system().inspect_err(|err| tracing::warn!(%err, "system bus")).ok();
        Self { system, reconnect: Vec::new() }
    }

    fn proxy<'a>(conn: &'a Option<Connection>, dest: &'static str, path: &'static str, iface: &'static str) -> Option<Proxy<'a>> {
        Proxy::new(conn.as_ref()?, dest, path, iface).ok()
    }

    fn sys(&self, dest: &'static str, path: &'static str, iface: &'static str) -> Option<Proxy<'_>> {
        Self::proxy(&self.system, dest, path, iface)
    }

    fn apply(&mut self, command: SystemCommand) {
        let result: Result<(), String> = match command {
            SystemCommand::Wifi(on) => self.set(NM, "/org/freedesktop/NetworkManager", NM, "WirelessEnabled", on),
            SystemCommand::Bluetooth(on) => {
                if !on {
                    self.reconnect = self.bluetooth_connected();
                }
                let result = self.set(BLUEZ, "/org/bluez/hci0", "org.bluez.Adapter1", "Powered", on);
                if on {
                    self.bluetooth_reconnect();
                }
                result
            }
            SystemCommand::PowerSaver(on) => self.set(PROFILES, "/net/hadess/PowerProfiles", PROFILES, "ActiveProfile", if on { "power-saver" } else { "balanced" }),
            SystemCommand::Brightness(fraction) => brightness(self, fraction),
            SystemCommand::VolumeStep(step) => {
                let arg = format!("{:.0}%{}", step.abs() * 100.0, if step > 0.0 { "+" } else { "-" });
                run("wpctl", &["set-volume", "-l", "1.0", "@DEFAULT_AUDIO_SINK@", &arg])
            }
            SystemCommand::ToggleMute => run("wpctl", &["set-mute", "@DEFAULT_AUDIO_SINK@", "toggle"]),
            SystemCommand::ToggleMicMute => run("wpctl", &["set-mute", "@DEFAULT_AUDIO_SOURCE@", "toggle"]),
            SystemCommand::Volume(v) => run("wpctl", &["set-volume", "@DEFAULT_AUDIO_SINK@", &format!("{:.2}", v.clamp(0.0, 1.0))]),
            SystemCommand::Sound(name) => {
                crate::sound::play(name);
                Ok(())
            }
            SystemCommand::Reboot => self.call(LOGIN, "/org/freedesktop/login1", "org.freedesktop.login1.Manager", "Reboot", false),
            SystemCommand::PowerOff => self.call(LOGIN, "/org/freedesktop/login1", "org.freedesktop.login1.Manager", "PowerOff", false),
        };
        if let Err(err) = result {
            tracing::warn!(%err, "system");
        }
    }

    fn set<T>(&self, dest: &'static str, path: &'static str, iface: &'static str, name: &str, value: T) -> Result<(), String>
    where
        T: Into<zbus::zvariant::Value<'static>> + 'static,
    {
        let proxy = self.sys(dest, path, iface).ok_or("no system bus")?;
        proxy.set_property(name, value).map_err(|e| e.to_string())
    }

    fn bluetooth_connected(&self) -> Vec<OwnedObjectPath> {
        type Objects = HashMap<OwnedObjectPath, HashMap<String, HashMap<String, OwnedValue>>>;
        let Some(manager) = self.sys(BLUEZ, "/", "org.freedesktop.DBus.ObjectManager") else { return Vec::new() };
        let objects: Objects = manager.call("GetManagedObjects", &()).unwrap_or_default();
        objects
            .into_iter()
            .filter(|(_, ifaces)| ifaces.get("org.bluez.Device1").and_then(|d| d.get("Connected")).and_then(|v| v.downcast_ref::<bool>().ok()) == Some(true))
            .map(|(path, _)| path)
            .collect()
    }

    /// BlueZ leaves devices disconnected when the adapter powers back on. Each try blocks until the
    /// device answers, so they are asked on a thread of their own, a few times.
    fn bluetooth_reconnect(&mut self) {
        let (Some(conn), devices) = (self.system.clone(), std::mem::take(&mut self.reconnect)) else { return };
        for path in devices {
            let conn = conn.clone();
            std::thread::spawn(move || {
                for _ in 0..5 {
                    std::thread::sleep(Duration::from_secs(2));
                    let Ok(device) = Proxy::new(&conn, BLUEZ, path.as_str(), "org.bluez.Device1") else { return };
                    if device.get_property::<bool>("Connected").unwrap_or(false) || device.call_method("Connect", &()).is_ok() {
                        return;
                    }
                }
                tracing::warn!(device = path.as_str(), "bluetooth device did not reconnect");
            });
        }
    }

    fn call(&self, dest: &'static str, path: &'static str, iface: &'static str, method: &str, arg: bool) -> Result<(), String> {
        let proxy = self.sys(dest, path, iface).ok_or("no system bus")?;
        proxy.call_method(method, &(arg,)).map(|_| ()).map_err(|e| e.to_string())
    }

    fn read(&self, domain: Domain) -> Option<Update> {
        Some(match domain {
            Domain::Network => Update::Network(self.network()),
            Domain::Bluetooth => {
                let on = self.sys(BLUEZ, "/org/bluez/hci0", "org.bluez.Adapter1").and_then(|p| p.get_property::<bool>("Powered").ok());
                Update::Bluetooth(Bluetooth { on, connected: on == Some(true) && !self.bluetooth_connected().is_empty() })
            }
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
        let active = |path: &OwnedObjectPath| -> Option<Proxy<'_>> { Proxy::new(conn?, NM, path.clone(), "org.freedesktop.NetworkManager.Connection.Active").ok() };
        let connection = nm.as_ref().and_then(|p| p.get_property::<OwnedObjectPath>("PrimaryConnection").ok()).filter(|p| p.as_str() != "/").and_then(|path| active(&path)?.get_property::<String>("Id").ok());
        let wifi_up = nm.as_ref().and_then(|p| p.get_property::<Vec<OwnedObjectPath>>("ActiveConnections").ok()).unwrap_or_default().iter().any(|path| {
            active(path).is_some_and(|a| {
                a.get_property::<String>("Type").is_ok_and(|t| t == "802-11-wireless") && a.get_property::<u32>("State").is_ok_and(|s| s == ACTIVATED)
            })
        });
        let (wireless, signal, connecting) = self.wifi_device();
        Network { wifi: Some(wifi), connection, wifi_up, wireless, signal: signal.filter(|_| wifi_up), connecting: connecting && !wifi_up }
    }

    /// Whether there is a Wi-Fi device, the signal of its access point, and whether it is on its
    /// way up; the one that is up, else one that is coming up, else the first.
    fn wifi_device(&self) -> (bool, Option<u8>, bool) {
        let Some(conn) = self.system.as_ref() else { return (false, None, false) };
        let nm = self.sys(NM, "/org/freedesktop/NetworkManager", NM);
        let paths: Vec<OwnedObjectPath> = nm.and_then(|p| p.call("GetDevices", &()).ok()).unwrap_or_default();
        let mut devices: Vec<(u32, OwnedObjectPath)> = paths
            .into_iter()
            .filter_map(|path| {
                let device = Proxy::new(conn, NM, path.clone(), "org.freedesktop.NetworkManager.Device").ok()?;
                (device.get_property::<u32>("DeviceType").ok()? == DEVICE_WIFI).then(|| (device.get_property::<u32>("State").unwrap_or(0), path))
            })
            .collect();
        devices.sort_by_key(|(state, _)| std::cmp::Reverse(*state));
        let Some((state, path)) = devices.into_iter().next() else { return (false, None, false) };
        let signal = Proxy::new(conn, NM, path, "org.freedesktop.NetworkManager.Device.Wireless")
            .ok()
            .and_then(|w| w.get_property::<OwnedObjectPath>("ActiveAccessPoint").ok())
            .filter(|ap| ap.as_str() != "/")
            .and_then(|ap| Proxy::new(conn, NM, ap, "org.freedesktop.NetworkManager.AccessPoint").ok()?.get_property::<u8>("Strength").ok());
        (true, signal, CONNECTING.contains(&state))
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

fn level(node: &str) -> Option<(f64, bool)> {
    let out = Command::new("wpctl").args(["get-volume", node]).output().ok()?;
    let text = String::from_utf8_lossy(&out.stdout);
    let v = text.split_whitespace().nth(1)?.parse().ok()?;
    Some((v, text.contains("MUTED")))
}

fn run(program: &str, args: &[&str]) -> Result<(), String> {
    let status = Command::new(program).args(args).status().map_err(|e| e.to_string())?;
    if status.success() { Ok(()) } else { Err(format!("{program}: {status}")) }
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
