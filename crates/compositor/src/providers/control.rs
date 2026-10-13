//! The D-Bus side: NetworkManager, BlueZ, power-profiles-daemon, UPower, logind, MPRIS commands
//! and `wpctl`, read and set on a thread of its own so a slow service never holds up a frame.

use std::{
    collections::HashMap,
    process::Command,
    sync::mpsc,
    time::{Duration, Instant},
};

use smithay::reexports::calloop::channel;
use subline_sysinfo::{Backlight, Root};
use zbus::{
    blocking::{Connection, Proxy},
    zvariant::{OwnedObjectPath, OwnedValue},
};

use super::{Audio, CONTROL, Domain, MediaCommand, Network, Periods, Power, Schedule, Times, Update};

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
    /// A theme sound, after what came before (a volume set) is done.
    Sound(&'static str),
    Media { player: String, track: Option<String>, command: MediaCommand },
    Reboot,
    PowerOff,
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
                // A burst of slider moves is read back once.
                messages.extend(rx.try_iter());
                let mut commanded = false;
                for message in messages {
                    match message {
                        Message::Periods(periods) => schedule.set(periods, Instant::now()),
                        Message::Command(command) => {
                            services.apply(command);
                            commanded = true;
                        }
                    }
                }
                let mut due = schedule.take_due(Instant::now());
                // What a command changed shows at once, whoever looks.
                if commanded {
                    due = CONTROL.to_vec();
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
    session: Option<Connection>,
    /// Devices connected when Bluetooth went off, to connect again when it comes back.
    reconnect: Vec<OwnedObjectPath>,
}

const NM: &str = "org.freedesktop.NetworkManager";
const BLUEZ: &str = "org.bluez";
const PROFILES: &str = "net.hadess.PowerProfiles";
const UPOWER: &str = "org.freedesktop.UPower";
const LOGIN: &str = "org.freedesktop.login1";
const MPRIS_PATH: &str = "/org/mpris/MediaPlayer2";
const MPRIS_PLAYER: &str = "org.mpris.MediaPlayer2.Player";

/// NM_ACTIVE_CONNECTION_STATE_ACTIVATED.
const ACTIVATED: u32 = 2;

impl Services {
    fn connect() -> Self {
        let system = Connection::system().inspect_err(|err| tracing::warn!(%err, "system bus")).ok();
        let session = Connection::session().inspect_err(|err| tracing::warn!(%err, "session bus")).ok();
        Self { system, session, reconnect: Vec::new() }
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
            SystemCommand::Volume(v) => run("wpctl", &["set-volume", "@DEFAULT_AUDIO_SINK@", &format!("{:.2}", v.clamp(0.0, 1.0))]),
            SystemCommand::Sound(name) => {
                crate::sound::play(name);
                Ok(())
            }
            SystemCommand::Media { player, track, command } => self.media(&player, track, command),
            SystemCommand::Reboot => self.call(LOGIN, "/org/freedesktop/login1", "org.freedesktop.login1.Manager", "Reboot", false),
            SystemCommand::PowerOff => self.call(LOGIN, "/org/freedesktop/login1", "org.freedesktop.login1.Manager", "PowerOff", false),
        };
        if let Err(err) = result {
            tracing::warn!(%err, "system");
        }
    }

    fn media(&self, player: &str, track: Option<String>, command: MediaCommand) -> Result<(), String> {
        let conn = self.session.as_ref().ok_or("no session bus")?;
        let proxy = |iface| Proxy::new(conn, player, MPRIS_PATH, iface).map_err(|e| e.to_string());
        let result = match command {
            MediaCommand::PlayPause => proxy(MPRIS_PLAYER)?.call_method("PlayPause", &()),
            MediaCommand::Next => proxy(MPRIS_PLAYER)?.call_method("Next", &()),
            MediaCommand::Previous => proxy(MPRIS_PLAYER)?.call_method("Previous", &()),
            MediaCommand::Seek(offset) => proxy(MPRIS_PLAYER)?.call_method("Seek", &(offset,)),
            MediaCommand::SetPosition(position) => {
                let track = track.and_then(|t| OwnedObjectPath::try_from(t).ok()).ok_or("no track id")?;
                proxy(MPRIS_PLAYER)?.call_method("SetPosition", &(track, position))
            }
            MediaCommand::Raise => proxy("org.mpris.MediaPlayer2")?.call_method("Raise", &()),
        };
        result.map(|_| ()).map_err(|e| e.to_string())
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
            Domain::Bluetooth => Update::Bluetooth(self.sys(BLUEZ, "/org/bluez/hci0", "org.bluez.Adapter1").and_then(|p| p.get_property::<bool>("Powered").ok())),
            Domain::Audio => Update::Audio(volume().map_or(Audio::default(), |(v, muted)| Audio { volume: Some(v), muted })),
            Domain::Power => Update::Power(self.power()),
            _ => return None,
        })
    }

    /// NetworkManager's view; without it, whether a wireless interface is up.
    fn network(&self) -> Network {
        let nm = self.sys(NM, "/org/freedesktop/NetworkManager", NM);
        let Some(wifi) = nm.as_ref().and_then(|p| p.get_property::<bool>("WirelessEnabled").ok()) else {
            return Network { wifi_up: super::sampler::wifi_up(&Root::default()), ..Network::default() };
        };
        let conn = self.system.as_ref();
        let active = |path: &OwnedObjectPath| -> Option<Proxy<'_>> { Proxy::new(conn?, NM, path.clone(), "org.freedesktop.NetworkManager.Connection.Active").ok() };
        let connection = nm.as_ref().and_then(|p| p.get_property::<OwnedObjectPath>("PrimaryConnection").ok()).filter(|p| p.as_str() != "/").and_then(|path| active(&path)?.get_property::<String>("Id").ok());
        let wifi_up = nm.as_ref().and_then(|p| p.get_property::<Vec<OwnedObjectPath>>("ActiveConnections").ok()).unwrap_or_default().iter().any(|path| {
            active(path).is_some_and(|a| {
                a.get_property::<String>("Type").is_ok_and(|t| t == "802-11-wireless") && a.get_property::<u32>("State").is_ok_and(|s| s == ACTIVATED)
            })
        });
        Network { wifi: Some(wifi), connection, wifi_up }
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
    let root = Root::default();
    // Never fully dark: a black screen with no way to see the slider.
    let (name, value) = Backlight::value_for(&root, fraction.clamp(0.02, 1.0)).ok_or("no backlight")?;
    let proxy = services.sys(LOGIN, "/org/freedesktop/login1/session/auto", "org.freedesktop.login1.Session").ok_or("no system bus")?;
    match proxy.call_method("SetBrightness", &("backlight", name.as_str(), value as u32)) {
        Ok(_) => Ok(()),
        Err(_) => std::fs::write(root.path(format!("/sys/class/backlight/{name}/brightness")), value.to_string()).map_err(|e| e.to_string()),
    }
}

fn volume() -> Option<(f64, bool)> {
    let out = Command::new("wpctl").args(["get-volume", "@DEFAULT_AUDIO_SINK@"]).output().ok()?;
    let text = String::from_utf8_lossy(&out.stdout);
    let v = text.split_whitespace().nth(1)?.parse().ok()?;
    Some((v, text.contains("MUTED")))
}

fn run(program: &str, args: &[&str]) -> Result<(), String> {
    let status = Command::new(program).args(args).status().map_err(|e| e.to_string())?;
    if status.success() { Ok(()) } else { Err(format!("{program}: {status}")) }
}
