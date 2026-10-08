//! What the control center shows and sets, from the services that own it: NetworkManager,
//! BlueZ, power-profiles-daemon, UPower and logind on the system bus, MPRIS players on the
//! session bus, PipeWire through `wpctl`. All of it is read and set on a thread of its own, so a
//! slow service never holds up a frame.

use std::{
    collections::HashMap,
    process::Command,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    time::Duration,
};

use smithay::reexports::calloop::{LoopHandle, channel};
use zbus::{
    blocking::{Connection, Proxy},
    zvariant::{OwnedObjectPath, OwnedValue},
};

use crate::state::Subline;

/// How often what is shown is read again while the control center is out.
const POLL: Duration = Duration::from_secs(2);

#[derive(Debug, Clone, Default, PartialEq)]
pub struct System {
    /// None where the service is missing.
    pub wifi: Option<bool>,
    pub network: Option<String>,
    pub bluetooth: Option<bool>,
    pub power_saver: Option<bool>,
    pub battery: Option<Battery>,
    pub volume: Option<f64>,
    pub muted: bool,
    pub media: Option<Media>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Battery {
    pub percent: f64,
    pub charging: bool,
    pub full: bool,
    /// To empty while discharging, to full while charging.
    pub seconds: i64,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Media {
    pub player: String,
    pub title: String,
    pub artist: String,
    pub playing: bool,
}

#[derive(Debug, Clone)]
pub enum SystemCommand {
    Refresh,
    Wifi(bool),
    Bluetooth(bool),
    PowerSaver(bool),
    /// 0..1 of the backlight's range.
    Brightness(f64),
    Volume(f64),
    /// Up or down by a step, at most full.
    VolumeStep(f64),
    ToggleMute,
    /// PlayPause, Next or Previous, to the player shown.
    Media(&'static str),
    Reboot,
    PowerOff,
}


/// The compositor's end: commands go out, snapshots come back as `Subline::system_update`.
pub struct SystemLink {
    tx: mpsc::Sender<SystemCommand>,
    open: Arc<AtomicBool>,
}

impl SystemLink {
    pub fn send(&self, command: SystemCommand) {
        let _ = self.tx.send(command);
    }

    /// While the control center is out its values are kept fresh.
    pub fn set_open(&self, open: bool) {
        if self.open.swap(open, Ordering::Relaxed) != open && open {
            self.send(SystemCommand::Refresh);
        }
    }
}

pub fn start(handle: &LoopHandle<'static, Subline>) -> SystemLink {
    let (tx, rx) = mpsc::channel();
    let (out, updates) = channel::channel();
    let open = Arc::new(AtomicBool::new(false));
    let watching = open.clone();
    let _ = handle.insert_source(updates, |event, _, state| {
        if let channel::Event::Msg(system) = event {
            state.system_update(system);
        }
    });
    std::thread::Builder::new()
        .name("system".into())
        .spawn(move || {
            let mut services = Services::connect();
            loop {
                let command = rx.recv_timeout(if watching.load(Ordering::Relaxed) { POLL } else { Duration::from_secs(3600) });
                match command {
                    Ok(command) => services.apply(command),
                    Err(mpsc::RecvTimeoutError::Timeout) => {}
                    Err(mpsc::RecvTimeoutError::Disconnected) => return,
                }
                // A burst of slider moves is read back once.
                while let Ok(command) = rx.try_recv() {
                    services.apply(command);
                }
                if out.send(services.read()).is_err() {
                    return;
                }
            }
        })
        .expect("system thread");
    SystemLink { tx, open }
}

struct Services {
    system: Option<Connection>,
    session: Option<Connection>,
    /// The player last shown, which Media commands go to.
    player: Option<String>,
    /// Devices connected when Bluetooth went off, to connect again when it comes back.
    reconnect: Vec<OwnedObjectPath>,
}

const NM: &str = "org.freedesktop.NetworkManager";
const BLUEZ: &str = "org.bluez";
const PROFILES: &str = "net.hadess.PowerProfiles";
const UPOWER: &str = "org.freedesktop.UPower";
const LOGIN: &str = "org.freedesktop.login1";
const MPRIS: &str = "org.mpris.MediaPlayer2.";

impl Services {
    fn connect() -> Self {
        let system = Connection::system().inspect_err(|err| tracing::warn!(%err, "system bus")).ok();
        let session = Connection::session().inspect_err(|err| tracing::warn!(%err, "session bus")).ok();
        Self { system, session, player: None, reconnect: Vec::new() }
    }

    fn proxy<'a>(conn: &'a Option<Connection>, dest: &'static str, path: &'static str, iface: &'static str) -> Option<Proxy<'a>> {
        Proxy::new(conn.as_ref()?, dest, path, iface).ok()
    }

    fn sys(&self, dest: &'static str, path: &'static str, iface: &'static str) -> Option<Proxy<'_>> {
        Self::proxy(&self.system, dest, path, iface)
    }

    fn apply(&mut self, command: SystemCommand) {
        let result: Result<(), String> = match command {
            SystemCommand::Refresh => Ok(()),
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
            SystemCommand::Media(method) => match (&self.player, &self.session) {
                (Some(player), Some(conn)) => Proxy::new(conn, player.as_str(), "/org/mpris/MediaPlayer2", "org.mpris.MediaPlayer2.Player")
                    .and_then(|p| p.call_method(method, &()))
                    .map(|_| ())
                    .map_err(|e| e.to_string()),
                _ => Ok(()),
            },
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

    /// BlueZ leaves devices disconnected after the adapter powers back on, and a keyboard or
    /// mouse asleep by then waits to be asked. Asked on a thread of their own, a few times, since
    /// each try blocks until the device answers or gives up.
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

    fn read(&mut self) -> System {
        let system = self.read_system();
        let media = self.media();
        self.player = media.as_ref().map(|m| m.player.clone());
        System { media, ..system }
    }

    fn read_system(&self) -> System {
        let nm = self.sys(NM, "/org/freedesktop/NetworkManager", NM);
        let wifi = nm.as_ref().and_then(|p| p.get_property::<bool>("WirelessEnabled").ok());
        let network = nm.as_ref().and_then(|p| p.get_property::<OwnedObjectPath>("PrimaryConnection").ok()).filter(|p| p.as_str() != "/").and_then(|path| {
            let conn = self.system.as_ref()?;
            Proxy::new(conn, NM, path, "org.freedesktop.NetworkManager.Connection.Active").ok()?.get_property::<String>("Id").ok()
        });
        let bluetooth = self.sys(BLUEZ, "/org/bluez/hci0", "org.bluez.Adapter1").and_then(|p| p.get_property::<bool>("Powered").ok());
        let power_saver = self.sys(PROFILES, "/net/hadess/PowerProfiles", PROFILES).and_then(|p| p.get_property::<String>("ActiveProfile").ok()).map(|p| p == "power-saver");
        let battery = self.sys(UPOWER, "/org/freedesktop/UPower/devices/DisplayDevice", "org.freedesktop.UPower.Device").and_then(|p| {
            if !p.get_property::<bool>("IsPresent").ok()? {
                return None;
            }
            let state = p.get_property::<u32>("State").ok()?;
            let charging = state == 1;
            let seconds = p.get_property::<i64>(if charging { "TimeToFull" } else { "TimeToEmpty" }).unwrap_or(0);
            Some(Battery { percent: p.get_property::<f64>("Percentage").ok()?, charging, full: state == 4, seconds })
        });
        let (volume, muted) = volume().map_or((None, false), |(v, m)| (Some(v), m));
        System { wifi, network, bluetooth, power_saver, battery, volume, muted, media: None }
    }

    /// The playing player, else the first paused one.
    fn media(&self) -> Option<Media> {
        let conn = self.session.as_ref()?;
        let bus = Proxy::new(conn, "org.freedesktop.DBus", "/org/freedesktop/DBus", "org.freedesktop.DBus").ok()?;
        let names: Vec<String> = bus.call("ListNames", &()).ok()?;
        let mut found: Vec<Media> = names
            .into_iter()
            .filter(|n| n.starts_with(MPRIS))
            .filter_map(|name| {
                let p = Proxy::new(conn, name.as_str(), "/org/mpris/MediaPlayer2", "org.mpris.MediaPlayer2.Player").ok()?;
                let status = p.get_property::<String>("PlaybackStatus").ok()?;
                if status == "Stopped" {
                    return None;
                }
                let meta: HashMap<String, OwnedValue> = p.get_property("Metadata").ok()?;
                let title = meta.get("xesam:title").and_then(|v| v.downcast_ref::<&str>().ok()).unwrap_or("").to_owned();
                let artist = meta.get("xesam:artist").and_then(|v| v.downcast_ref::<zbus::zvariant::Array>().ok()).and_then(|a| a.first().and_then(|v| v.downcast_ref::<&str>().ok().map(str::to_owned))).unwrap_or_default();
                drop(p);
                Some(Media { player: name, title, artist, playing: status == "Playing" })
            })
            .collect();
        found.sort_by_key(|m| !m.playing);
        found.into_iter().next()
    }
}

fn brightness(services: &Services, fraction: f64) -> Result<(), String> {
    let dir = std::fs::read_dir("/sys/class/backlight").map_err(|e| e.to_string())?.filter_map(Result::ok).next().ok_or("no backlight")?;
    let max: f64 = std::fs::read_to_string(dir.path().join("max_brightness")).map_err(|e| e.to_string())?.trim().parse().map_err(|_| "max_brightness")?;
    // Never fully dark: a black screen with no way to see the slider.
    let value = (fraction.clamp(0.02, 1.0) * max).round() as u32;
    let name = dir.file_name().to_string_lossy().into_owned();
    let proxy = services.sys(LOGIN, "/org/freedesktop/login1/session/auto", "org.freedesktop.login1.Session").ok_or("no system bus")?;
    match proxy.call_method("SetBrightness", &("backlight", name.as_str(), value)) {
        Ok(_) => Ok(()),
        // Outside a logind session (tools/drm.sh) the file itself, if it lets us.
        Err(_) => std::fs::write(dir.path().join("brightness"), value.to_string()).map_err(|e| e.to_string()),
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

/// "1시간 20분" from seconds.
pub fn duration_words(seconds: i64) -> String {
    let minutes = seconds / 60;
    match (minutes / 60, minutes % 60) {
        (0, m) => format!("{m}분"),
        (h, 0) => format!("{h}시간"),
        (h, m) => format!("{h}시간 {m}분"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn durations_in_words() {
        assert_eq!(duration_words(25 * 60), "25분");
        assert_eq!(duration_words(2 * 3600), "2시간");
        assert_eq!(duration_words(4800), "1시간 20분");
    }
}
