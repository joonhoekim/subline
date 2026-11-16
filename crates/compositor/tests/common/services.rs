//! A system bus of the test's own with a NetworkManager and a BlueZ that do what they are asked
//! and write down every call, and fake `wpctl`, `pw-dump` and rfkill: control center's commands
//! reach nothing on this machine.

use std::{
    collections::HashMap,
    fs,
    os::unix::fs::PermissionsExt,
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
};

use zbus::{
    blocking::{Connection, connection},
    interface,
    object_server::SignalEmitter,
    zvariant::{OwnedObjectPath, OwnedValue},
};

use crate::common::Bus;

pub type Calls = Arc<Mutex<Vec<String>>>;

fn path(p: &str) -> OwnedObjectPath {
    OwnedObjectPath::try_from(p).unwrap()
}

const NM: &str = "/org/freedesktop/NetworkManager";
const DEVICE: &str = "/org/freedesktop/NetworkManager/Devices/1";
const SAVED: &str = "/org/freedesktop/NetworkManager/Settings/1";
const ACTIVE: &str = "/org/freedesktop/NetworkManager/ActiveConnection/1";

/// The Wi-Fi device's NMDeviceState, which the test moves along.
pub type DeviceState = Arc<Mutex<u32>>;

struct Nm {
    calls: Calls,
    wireless: bool,
    device: DeviceState,
}

#[interface(name = "org.freedesktop.NetworkManager")]
impl Nm {
    #[zbus(property)]
    fn wireless_enabled(&self) -> bool {
        self.wireless
    }

    #[zbus(property)]
    fn set_wireless_enabled(&mut self, on: bool) {
        self.calls.lock().unwrap().push(format!("WirelessEnabled {on}"));
        self.wireless = on;
        // Off at once; on, unavailable until the test brings the device up.
        *self.device.lock().unwrap() = 20;
    }

    #[zbus(property)]
    fn primary_connection(&self) -> OwnedObjectPath {
        path(ACTIVE)
    }

    #[zbus(property)]
    fn active_connections(&self) -> Vec<OwnedObjectPath> {
        vec![path(ACTIVE)]
    }

    fn get_devices(&self) -> Vec<OwnedObjectPath> {
        vec![path(DEVICE)]
    }

    fn activate_connection(&self, connection: OwnedObjectPath, _device: OwnedObjectPath, ap: OwnedObjectPath) -> OwnedObjectPath {
        self.calls.lock().unwrap().push(format!("ActivateConnection {} {}", connection.as_str(), ap.as_str()));
        path(ACTIVE)
    }

    fn add_and_activate_connection(&self, settings: HashMap<String, HashMap<String, OwnedValue>>, _device: OwnedObjectPath, ap: OwnedObjectPath) -> (OwnedObjectPath, OwnedObjectPath) {
        let psk = settings.get("802-11-wireless-security").and_then(|s| s.get("psk")).and_then(|v| String::try_from(v.try_clone().ok()?).ok());
        let mgmt = settings.get("802-11-wireless-security").and_then(|s| s.get("key-mgmt")).and_then(|v| String::try_from(v.try_clone().ok()?).ok());
        let hidden = settings.get("802-11-wireless").and_then(|s| s.get("hidden")).and_then(|v| bool::try_from(v.try_clone().ok()?).ok()).unwrap_or(false);
        self.calls.lock().unwrap().push(format!("AddAndActivateConnection {} {} {}{}", ap.as_str(), mgmt.unwrap_or_default(), psk.unwrap_or_default(), if hidden { " hidden" } else { "" }));
        (path("/org/freedesktop/NetworkManager/Settings/9"), path(ACTIVE))
    }
}

struct Device(DeviceState);

#[interface(name = "org.freedesktop.NetworkManager.Device")]
impl Device {
    #[zbus(property)]
    fn device_type(&self) -> u32 {
        2
    }

    #[zbus(property)]
    fn state(&self) -> u32 {
        *self.0.lock().unwrap()
    }
}

struct Wireless {
    calls: Calls,
}

#[interface(name = "org.freedesktop.NetworkManager.Device.Wireless")]
impl Wireless {
    #[zbus(property)]
    fn access_points(&self) -> Vec<OwnedObjectPath> {
        (0..=4).map(|i| path(&format!("/org/freedesktop/NetworkManager/AccessPoint/{i}"))).collect()
    }

    #[zbus(property)]
    fn active_access_point(&self) -> OwnedObjectPath {
        path("/org/freedesktop/NetworkManager/AccessPoint/0")
    }

    fn request_scan(&self, _options: HashMap<String, OwnedValue>) {
        self.calls.lock().unwrap().push("RequestScan".into());
    }
}

struct Ap {
    ssid: &'static str,
    strength: u8,
    /// RsnFlags: 0x100 PSK, 0x200 802.1X.
    rsn: u32,
}

#[interface(name = "org.freedesktop.NetworkManager.AccessPoint")]
impl Ap {
    #[zbus(property)]
    fn ssid(&self) -> Vec<u8> {
        self.ssid.as_bytes().to_vec()
    }

    #[zbus(property)]
    fn strength(&self) -> u8 {
        self.strength
    }

    #[zbus(property)]
    fn flags(&self) -> u32 {
        u32::from(self.rsn != 0)
    }

    #[zbus(property)]
    fn wpa_flags(&self) -> u32 {
        0
    }

    #[zbus(property)]
    fn rsn_flags(&self) -> u32 {
        self.rsn
    }
}

struct Settings;

#[interface(name = "org.freedesktop.NetworkManager.Settings")]
impl Settings {
    fn list_connections(&self) -> Vec<OwnedObjectPath> {
        vec![path(SAVED)]
    }
}

struct Saved;

#[interface(name = "org.freedesktop.NetworkManager.Settings.Connection")]
impl Saved {
    fn get_settings(&self) -> HashMap<String, HashMap<String, OwnedValue>> {
        let ssid = OwnedValue::try_from(zbus::zvariant::Value::from(b"Saved".to_vec())).unwrap();
        HashMap::from([("802-11-wireless".to_owned(), HashMap::from([("ssid".to_owned(), ssid)]))])
    }
}

struct Active;

#[interface(name = "org.freedesktop.NetworkManager.Connection.Active")]
impl Active {
    #[zbus(property)]
    fn id(&self) -> String {
        "Home".into()
    }

    #[zbus(property, name = "Type")]
    fn kind(&self) -> String {
        "802-11-wireless".into()
    }

    #[zbus(property)]
    fn state(&self) -> u32 {
        2
    }
}

/// Held, a power switch does not answer until let go; refused, it fails.
#[derive(Clone, Default)]
pub struct PowerGate {
    pub held: Arc<Mutex<bool>>,
    pub refused: Arc<Mutex<bool>>,
}

struct Adapter {
    calls: Calls,
    powered: bool,
    gate: PowerGate,
}

#[interface(name = "org.bluez.Adapter1")]
impl Adapter {
    #[zbus(property)]
    fn powered(&self) -> bool {
        self.powered
    }

    #[zbus(property)]
    fn set_powered(&mut self, on: bool) -> zbus::fdo::Result<()> {
        self.calls.lock().unwrap().push(format!("Powered {on}"));
        while *self.gate.held.lock().unwrap() {
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        if *self.gate.refused.lock().unwrap() {
            return Err(zbus::fdo::Error::Failed("refused".into()));
        }
        self.powered = on;
        Ok(())
    }

    #[zbus(property)]
    fn discovering(&self) -> bool {
        false
    }

    fn start_discovery(&self) {
        self.calls.lock().unwrap().push("StartDiscovery".into());
    }

    fn stop_discovery(&self) {
        self.calls.lock().unwrap().push("StopDiscovery".into());
    }
}

pub struct BtDevice {
    pub calls: Calls,
    pub alias: &'static str,
    pub paired: bool,
    pub connected: bool,
    pub rssi: i16,
}

#[interface(name = "org.bluez.Device1")]
impl BtDevice {
    #[zbus(property)]
    fn alias(&self) -> String {
        self.alias.into()
    }

    #[zbus(property)]
    fn name(&self) -> String {
        self.alias.into()
    }

    #[zbus(property)]
    fn icon(&self) -> String {
        "audio-headphones".into()
    }

    #[zbus(property)]
    fn adapter(&self) -> OwnedObjectPath {
        path("/org/bluez/hci0")
    }

    #[zbus(property)]
    fn paired(&self) -> bool {
        self.paired
    }

    #[zbus(property)]
    fn connected(&self) -> bool {
        self.connected
    }

    #[zbus(property, name = "RSSI")]
    fn rssi(&self) -> i16 {
        self.rssi
    }

    #[zbus(property)]
    fn trusted(&self) -> bool {
        false
    }

    #[zbus(property)]
    fn set_trusted(&mut self, on: bool) {
        self.calls.lock().unwrap().push(format!("Trusted {} {on}", self.alias));
    }

    async fn connect(&mut self, #[zbus(signal_emitter)] emitter: SignalEmitter<'_>) {
        self.calls.lock().unwrap().push(format!("Connect {}", self.alias));
        self.connected = true;
        let _ = self.connected_changed(&emitter).await;
    }

    async fn disconnect(&mut self, #[zbus(signal_emitter)] emitter: SignalEmitter<'_>) {
        self.calls.lock().unwrap().push(format!("Disconnect {}", self.alias));
        self.connected = false;
        let _ = self.connected_changed(&emitter).await;
    }

    async fn pair(&mut self, #[zbus(signal_emitter)] emitter: SignalEmitter<'_>) {
        self.calls.lock().unwrap().push(format!("Pair {}", self.alias));
        self.paired = true;
        let _ = self.paired_changed(&emitter).await;
    }
}

/// power-profiles-daemon's profile, which the test may change as another client would.
pub struct Profiles {
    calls: Calls,
    pub active: String,
}

#[interface(name = "net.hadess.PowerProfiles")]
impl Profiles {
    #[zbus(property)]
    fn active_profile(&self) -> String {
        self.active.clone()
    }

    #[zbus(property)]
    fn set_active_profile(&mut self, profile: String) {
        self.calls.lock().unwrap().push(format!("ActiveProfile {profile}"));
        self.active = profile;
    }
}

/// The fake system, its bus kept up as long as it lives.
pub struct System {
    pub calls: Calls,
    pub wifi_device: DeviceState,
    pub power: PowerGate,
    pub bluez: Connection,
    pub profiles: Connection,
    _nm: Connection,
    pub bus: Bus,
    pub dir: PathBuf,
}

impl System {
    pub fn start(dir: &Path) -> Self {
        let bus = Bus::start();
        let calls = Calls::default();
        let wifi_device = DeviceState::new(Mutex::new(100));
        let power = PowerGate::default();
        let mut nm = connection::Builder::address(bus.address.as_str())
            .unwrap()
            .name("org.freedesktop.NetworkManager")
            .unwrap()
            .serve_at(NM, Nm { calls: calls.clone(), wireless: true, device: wifi_device.clone() })
            .unwrap()
            .serve_at(DEVICE, Device(wifi_device.clone()))
            .unwrap()
            .serve_at(DEVICE, Wireless { calls: calls.clone() })
            .unwrap()
            .serve_at("/org/freedesktop/NetworkManager/Settings", Settings)
            .unwrap()
            .serve_at(SAVED, Saved)
            .unwrap()
            .serve_at(ACTIVE, Active)
            .unwrap();
        // Connected to "Home"; a saved one, an open one, a new secured one, an 802.1X one.
        for (i, (ssid, strength, rsn)) in [("Home", 90, 0x100), ("Saved", 70, 0x100), ("Cafe", 60, 0), ("Neighbour", 50, 0x100), ("Office", 40, 0x200)].into_iter().enumerate() {
            nm = nm.serve_at(format!("/org/freedesktop/NetworkManager/AccessPoint/{i}"), Ap { ssid, strength, rsn }).unwrap();
        }
        let nm = nm.build().unwrap();
        let bluez = connection::Builder::address(bus.address.as_str())
            .unwrap()
            .name("org.bluez")
            .unwrap()
            .serve_at("/", zbus::fdo::ObjectManager)
            .unwrap()
            .serve_at("/org/bluez/hci0", Adapter { calls: calls.clone(), powered: true, gate: power.clone() })
            .unwrap()
            .serve_at("/org/bluez/hci0/dev_01", BtDevice { calls: calls.clone(), alias: "Buds", paired: true, connected: false, rssi: -50 })
            .unwrap()
            .build()
            .unwrap();
        let profiles = connection::Builder::address(bus.address.as_str())
            .unwrap()
            .name("net.hadess.PowerProfiles")
            .unwrap()
            .serve_at("/net/hadess/PowerProfiles", Profiles { calls: calls.clone(), active: "balanced".into() })
            .unwrap()
            .build()
            .unwrap();
        let dir = dir.to_owned();
        fs::create_dir_all(&dir).unwrap();
        Self { calls, wifi_device, power, bluez, profiles, _nm: nm, bus, dir }
    }

    pub fn calls(&self) -> Vec<String> {
        self.calls.lock().unwrap().clone()
    }

    pub fn called(&self, what: &str) -> bool {
        self.calls().iter().any(|c| c.starts_with(what))
    }

    /// Another client of power-profiles-daemon picks a profile.
    pub fn profile_set(&self, profile: &str) {
        let iface = self.profiles.object_server().interface::<_, Profiles>("/net/hadess/PowerProfiles").unwrap();
        iface.get_mut().active = profile.into();
    }

    /// A device comes into range.
    pub fn bluez_add(&self, at: &str, device: BtDevice) {
        self.bluez.object_server().at(at, device).unwrap();
    }

    /// `wpctl` as a script that writes down its arguments and answers volumes, `pw-dump` as one
    /// that prints the settings app's fixture, rfkill as a file: the environment for them.
    pub fn tools(&self) -> Vec<(&'static str, PathBuf)> {
        let script = |name: &str, body: &str| {
            let path = self.dir.join(name);
            fs::write(&path, format!("#!/bin/sh\n{body}\n")).unwrap();
            fs::set_permissions(&path, fs::Permissions::from_mode(0o755)).unwrap();
            path
        };
        let log = self.dir.join("wpctl.log");
        let wpctl = script(
            "wpctl",
            &format!(
                "echo \"$@\" >> '{}'\ncase \"$1 $2\" in\n  'get-volume @DEFAULT_AUDIO_SINK@') echo 'Volume: 0.40';;\n  'get-volume @DEFAULT_AUDIO_SOURCE@') if grep -q 'set-mute @DEFAULT_AUDIO_SOURCE@' '{}'; then echo 'Volume: 1.00 [MUTED]'; else echo 'Volume: 1.00'; fi;;\nesac",
                log.display(),
                log.display()
            ),
        );
        let dump = self.dir.join("pw-dump.json");
        fs::write(&dump, include_str!("../../../services/src/fixtures/pw-dump.json")).unwrap();
        let pw_dump = script("pw-dump", &format!("cat '{}'", dump.display()));
        let rfkill = self.dir.join("rfkill");
        fs::write(&rfkill, "").unwrap();
        vec![("DBUS_SYSTEM_BUS_ADDRESS", PathBuf::from(&self.bus.address)), ("SUBLINE_WPCTL", wpctl), ("SUBLINE_PW_DUMP", pw_dump), ("SUBLINE_RFKILL", rfkill)]
    }

    pub fn wpctl_log(&self) -> String {
        fs::read_to_string(self.dir.join("wpctl.log")).unwrap_or_default()
    }

    pub fn rfkill(&self) -> Vec<u8> {
        fs::read(self.dir.join("rfkill")).unwrap_or_default()
    }
}

impl Drop for System {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.dir);
    }
}
