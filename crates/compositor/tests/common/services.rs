//! A system bus of the test's own with a NetworkManager and a BlueZ that do what they are asked
//! and write down every call, and fake `wpctl`, `pw-dump` and rfkill: control center's commands
//! reach nothing on this machine.

#![allow(dead_code)]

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
const HOTSPOT_SAVED: &str = "/org/freedesktop/NetworkManager/Settings/2";
const HOTSPOT_ACTIVE: &str = "/org/freedesktop/NetworkManager/ActiveConnection/2";
const VPN_SAVED: [&str; 2] = [
    "/org/freedesktop/NetworkManager/Settings/8",
    "/org/freedesktop/NetworkManager/Settings/9",
];
const VPN_ACTIVE: [&str; 2] = [
    "/org/freedesktop/NetworkManager/ActiveConnection/8",
    "/org/freedesktop/NetworkManager/ActiveConnection/9",
];
const BATTERY: &str = "/org/freedesktop/UPower/devices/battery_BAT0";

/// The Wi-Fi device's AP capability, and whether its hotspot connection is saved and up.
#[derive(Default)]
pub struct Hotspot {
    pub ap: bool,
    pub saved: bool,
    pub up: bool,
    /// What it is saved as: "tablet" and "abcdefgh2345" until it is made or changed.
    pub ssid: String,
    pub psk: String,
    /// No Wi-Fi connection is up for it to take down.
    pub offline: bool,
    /// The saved VPN connections ("Home" a VPN used long ago, "Work" a WireGuard used last),
    /// which of them are up, and whether one asked to come up does.
    pub vpns: bool,
    pub vpn_up: [bool; 2],
    pub vpn_fails: bool,
}

pub type HotspotState = Arc<Mutex<Hotspot>>;

/// The Wi-Fi device's NMDeviceState, which the test moves along.
pub type DeviceState = Arc<Mutex<u32>>;

struct Nm {
    calls: Calls,
    wireless: bool,
    device: DeviceState,
    hotspot: HotspotState,
}

#[interface(name = "org.freedesktop.NetworkManager")]
impl Nm {
    #[zbus(property)]
    fn wireless_enabled(&self) -> bool {
        self.wireless
    }

    #[zbus(property)]
    fn set_wireless_enabled(&mut self, on: bool) {
        self.calls
            .lock()
            .unwrap()
            .push(format!("WirelessEnabled {on}"));
        self.wireless = on;
        // Off at once; on, unavailable until the test brings the device up.
        *self.device.lock().unwrap() = 20;
    }

    #[zbus(property)]
    fn primary_connection(&self) -> OwnedObjectPath {
        path(if self.hotspot.lock().unwrap().offline {
            "/"
        } else {
            ACTIVE
        })
    }

    #[zbus(property)]
    fn active_connections(&self) -> Vec<OwnedObjectPath> {
        let state = self.hotspot.lock().unwrap();
        let vpns = VPN_ACTIVE
            .into_iter()
            .zip(state.vpn_up)
            .filter_map(|(active, up)| up.then_some(active));
        (!state.offline)
            .then_some(ACTIVE)
            .into_iter()
            .chain(state.up.then_some(HOTSPOT_ACTIVE))
            .chain(vpns)
            .map(path)
            .collect()
    }

    fn get_devices(&self) -> Vec<OwnedObjectPath> {
        vec![path(DEVICE)]
    }

    fn activate_connection(
        &self,
        connection: OwnedObjectPath,
        _device: OwnedObjectPath,
        ap: OwnedObjectPath,
    ) -> OwnedObjectPath {
        self.calls.lock().unwrap().push(format!(
            "ActivateConnection {} {}",
            connection.as_str(),
            ap.as_str()
        ));
        if connection.as_str() == HOTSPOT_SAVED {
            self.hotspot.lock().unwrap().up = true;
            return path(HOTSPOT_ACTIVE);
        }
        if let Some(i) = VPN_SAVED
            .iter()
            .position(|saved| *saved == connection.as_str())
        {
            let mut state = self.hotspot.lock().unwrap();
            state.vpn_up[i] = !state.vpn_fails;
            return path(if state.vpn_fails {
                "/org/freedesktop/NetworkManager/ActiveConnection/0"
            } else {
                VPN_ACTIVE[i]
            });
        }
        path(ACTIVE)
    }

    fn deactivate_connection(&self, active: OwnedObjectPath) {
        self.calls
            .lock()
            .unwrap()
            .push(format!("DeactivateConnection {}", active.as_str()));
        if active.as_str() == HOTSPOT_ACTIVE {
            self.hotspot.lock().unwrap().up = false;
        }
        if let Some(i) = VPN_ACTIVE.iter().position(|a| *a == active.as_str()) {
            self.hotspot.lock().unwrap().vpn_up[i] = false;
        }
    }

    fn add_and_activate_connection(
        &self,
        settings: HashMap<String, HashMap<String, OwnedValue>>,
        _device: OwnedObjectPath,
        ap: OwnedObjectPath,
    ) -> (OwnedObjectPath, OwnedObjectPath) {
        let psk = settings
            .get("802-11-wireless-security")
            .and_then(|s| s.get("psk"))
            .and_then(|v| String::try_from(v.try_clone().ok()?).ok());
        let mgmt = settings
            .get("802-11-wireless-security")
            .and_then(|s| s.get("key-mgmt"))
            .and_then(|v| String::try_from(v.try_clone().ok()?).ok());
        let hidden = settings
            .get("802-11-wireless")
            .and_then(|s| s.get("hidden"))
            .and_then(|v| bool::try_from(v.try_clone().ok()?).ok())
            .unwrap_or(false);
        let text = |group: &str, key: &str| {
            settings
                .get(group)
                .and_then(|s| s.get(key))
                .and_then(|v| String::try_from(v.try_clone().ok()?).ok())
                .unwrap_or_default()
        };
        if text("802-11-wireless", "mode") == "ap" {
            self.calls.lock().unwrap().push(format!(
                "AddAndActivateConnection ap {} {} {}",
                text("connection", "id"),
                mgmt.unwrap_or_default(),
                text("ipv4", "method")
            ));
            let mut hotspot = self.hotspot.lock().unwrap();
            (hotspot.saved, hotspot.up) = (true, true);
            hotspot.ssid = ssid_of(&settings);
            hotspot.psk = psk.unwrap_or_default();
            return (path(HOTSPOT_SAVED), path(HOTSPOT_ACTIVE));
        }
        self.calls.lock().unwrap().push(format!(
            "AddAndActivateConnection {} {} {}{}",
            ap.as_str(),
            mgmt.unwrap_or_default(),
            psk.unwrap_or_default(),
            if hidden { " hidden" } else { "" }
        ));
        (
            path("/org/freedesktop/NetworkManager/Settings/9"),
            path(ACTIVE),
        )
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
    hotspot: HotspotState,
}

#[interface(name = "org.freedesktop.NetworkManager.Device.Wireless")]
impl Wireless {
    #[zbus(property)]
    fn access_points(&self) -> Vec<OwnedObjectPath> {
        (0..=4)
            .map(|i| path(&format!("/org/freedesktop/NetworkManager/AccessPoint/{i}")))
            .collect()
    }

    #[zbus(property)]
    fn active_access_point(&self) -> OwnedObjectPath {
        path("/org/freedesktop/NetworkManager/AccessPoint/0")
    }

    #[zbus(property)]
    fn wireless_capabilities(&self) -> u32 {
        if self.hotspot.lock().unwrap().ap {
            0x40
        } else {
            0
        }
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

struct Settings(HotspotState);

#[interface(name = "org.freedesktop.NetworkManager.Settings")]
impl Settings {
    fn list_connections(&self) -> Vec<OwnedObjectPath> {
        let state = self.0.lock().unwrap();
        [SAVED]
            .into_iter()
            .chain(state.saved.then_some(HOTSPOT_SAVED))
            .chain(VPN_SAVED.into_iter().filter(|_| state.vpns))
            .map(path)
            .collect()
    }
}

fn ssid_of(settings: &HashMap<String, HashMap<String, OwnedValue>>) -> String {
    settings
        .get("802-11-wireless")
        .and_then(|s| s.get("ssid"))
        .and_then(|v| Vec::<u8>::try_from(v.try_clone().ok()?).ok())
        .map(|ssid| String::from_utf8_lossy(&ssid).into_owned())
        .unwrap_or_default()
}

/// A saved connection: the network "Saved", or the hotspot (`ap`) as its state has it.
struct Saved {
    ap: Option<(HotspotState, Calls)>,
}

#[interface(name = "org.freedesktop.NetworkManager.Settings.Connection")]
impl Saved {
    fn get_settings(&self) -> HashMap<String, HashMap<String, OwnedValue>> {
        let value = |v: zbus::zvariant::Value| OwnedValue::try_from(v).unwrap();
        let (ssid, id, mode) = match &self.ap {
            Some((state, _)) => {
                let ssid = state.lock().unwrap().ssid.clone();
                (
                    if ssid.is_empty() {
                        "tablet".to_owned()
                    } else {
                        ssid
                    },
                    "subline-hotspot",
                    "ap",
                )
            }
            None => ("Saved".to_owned(), "Saved", "infrastructure"),
        };
        HashMap::from([
            (
                "connection".to_owned(),
                HashMap::from([
                    ("id".to_owned(), value(id.into())),
                    ("uuid".to_owned(), value(format!("uuid-of-{id}").into())),
                ]),
            ),
            (
                "802-11-wireless".to_owned(),
                HashMap::from([
                    ("ssid".to_owned(), value(ssid.as_bytes().to_vec().into())),
                    ("mode".to_owned(), value(mode.into())),
                ]),
            ),
        ])
    }

    fn get_secrets(&self, setting: String) -> HashMap<String, HashMap<String, OwnedValue>> {
        let Some((state, _)) = &self.ap else {
            return HashMap::new();
        };
        let psk = state.lock().unwrap().psk.clone();
        let psk = if psk.is_empty() {
            "abcdefgh2345".to_owned()
        } else {
            psk
        };
        HashMap::from([(
            setting,
            HashMap::from([(
                "psk".to_owned(),
                OwnedValue::try_from(zbus::zvariant::Value::from(psk)).unwrap(),
            )]),
        )])
    }

    fn update(&self, settings: HashMap<String, HashMap<String, OwnedValue>>) {
        let Some((state, calls)) = &self.ap else {
            return;
        };
        let text = |group: &str, key: &str| {
            settings
                .get(group)
                .and_then(|s| s.get(key))
                .and_then(|v| String::try_from(v.try_clone().ok()?).ok())
                .unwrap_or_default()
        };
        let mut state = state.lock().unwrap();
        state.ssid = ssid_of(&settings);
        state.psk = text("802-11-wireless-security", "psk");
        calls.lock().unwrap().push(format!(
            "Update {} {} {}",
            text("connection", "uuid"),
            state.ssid,
            text("802-11-wireless", "mode")
        ));
    }
}

/// A saved VPN connection.
struct SavedVpn {
    id: &'static str,
    kind: &'static str,
    last: u64,
}

#[interface(name = "org.freedesktop.NetworkManager.Settings.Connection")]
impl SavedVpn {
    fn get_settings(&self) -> HashMap<String, HashMap<String, OwnedValue>> {
        let value = |v: zbus::zvariant::Value| OwnedValue::try_from(v).unwrap();
        HashMap::from([(
            "connection".to_owned(),
            HashMap::from([
                ("id".to_owned(), value(self.id.into())),
                ("type".to_owned(), value(self.kind.into())),
                ("timestamp".to_owned(), value(self.last.into())),
            ]),
        )])
    }
}

struct Active {
    id: &'static str,
    connection: &'static str,
    kind: &'static str,
}

#[interface(name = "org.freedesktop.NetworkManager.Connection.Active")]
impl Active {
    #[zbus(property)]
    fn id(&self) -> String {
        self.id.into()
    }

    #[zbus(property)]
    fn connection(&self) -> OwnedObjectPath {
        path(self.connection)
    }

    #[zbus(property, name = "Type")]
    fn kind(&self) -> String {
        self.kind.into()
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
        self.calls
            .lock()
            .unwrap()
            .push(format!("Trusted {} {on}", self.alias));
    }

    async fn connect(&mut self, #[zbus(signal_emitter)] emitter: SignalEmitter<'_>) {
        self.calls
            .lock()
            .unwrap()
            .push(format!("Connect {}", self.alias));
        self.connected = true;
        let _ = self.connected_changed(&emitter).await;
    }

    async fn disconnect(&mut self, #[zbus(signal_emitter)] emitter: SignalEmitter<'_>) {
        self.calls
            .lock()
            .unwrap()
            .push(format!("Disconnect {}", self.alias));
        self.connected = false;
        let _ = self.connected_changed(&emitter).await;
    }

    async fn pair(&mut self, #[zbus(signal_emitter)] emitter: SignalEmitter<'_>) {
        self.calls
            .lock()
            .unwrap()
            .push(format!("Pair {}", self.alias));
        self.paired = true;
        let _ = self.paired_changed(&emitter).await;
    }
}

/// UPower itself: it lists its one battery.
struct UPower;

#[interface(name = "org.freedesktop.UPower")]
impl UPower {
    fn enumerate_devices(&self) -> Vec<OwnedObjectPath> {
        vec![path(BATTERY)]
    }
}

/// A battery that can be held at 80 %, or cannot.
struct Battery {
    calls: Calls,
    supported: bool,
    limited: bool,
}

#[interface(name = "org.freedesktop.UPower.Device")]
impl Battery {
    #[zbus(property, name = "Type")]
    fn kind(&self) -> u32 {
        2
    }

    #[zbus(property)]
    fn power_supply(&self) -> bool {
        true
    }

    #[zbus(property)]
    fn charge_threshold_supported(&self) -> bool {
        self.supported
    }

    #[zbus(property)]
    fn charge_threshold_enabled(&self) -> bool {
        self.limited
    }

    #[zbus(property)]
    fn charge_end_threshold(&self) -> u32 {
        80
    }

    fn enable_charge_threshold(&mut self, on: bool) {
        self.calls
            .lock()
            .unwrap()
            .push(format!("EnableChargeThreshold {on}"));
        self.limited = on;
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
    fn profiles(&self) -> Vec<HashMap<String, OwnedValue>> {
        ["power-saver", "balanced", "performance"]
            .into_iter()
            .map(|p| {
                HashMap::from([(
                    "Profile".to_owned(),
                    OwnedValue::try_from(zbus::zvariant::Value::from(p)).unwrap(),
                )])
            })
            .collect()
    }

    #[zbus(property)]
    fn set_active_profile(&mut self, profile: String) {
        self.calls
            .lock()
            .unwrap()
            .push(format!("ActiveProfile {profile}"));
        self.active = profile;
    }
}

const LOGIN_PATH: &str = "/org/freedesktop/login1";

/// A session logind has: one logged in from another machine where `remote`.
#[derive(Clone)]
pub struct Login {
    pub id: &'static str,
    pub user: &'static str,
    pub host: &'static str,
    pub remote: bool,
    /// Microseconds since the epoch.
    pub since: u64,
}

/// A line of the machine's record of logins (/var/log/wtmp), at seconds since the epoch.
#[derive(Clone, Copy)]
pub enum Wtmp {
    /// The process that holds it, the user, the host and when.
    Login(i32, &'static str, &'static str, i64),
    /// The process whose login ended, and when.
    Logout(i32, i64),
}

/// The record of logins as the C library writes it, each login on a terminal of its own.
pub fn wtmp(records: &[Wtmp]) -> Vec<u8> {
    fn put(field: &mut [libc::c_char], text: &str) {
        for (to, from) in field.iter_mut().zip(text.bytes()) {
            *to = from as libc::c_char;
        }
    }
    records
        .iter()
        .flat_map(|record| {
            let mut bytes = vec![0u8; size_of::<libc::utmpx>()];
            // SAFETY: utmpx is integers and arrays of them alone, for which zeros are a value.
            let mut r: libc::utmpx = unsafe { std::mem::zeroed() };
            let (pid, at) = match *record {
                Wtmp::Login(pid, user, host, at) => {
                    r.ut_type = libc::USER_PROCESS;
                    put(&mut r.ut_user, user);
                    put(&mut r.ut_host, host);
                    r.ut_addr_v6[0] = 1;
                    (pid, at)
                }
                Wtmp::Logout(pid, at) => {
                    r.ut_type = libc::DEAD_PROCESS;
                    (pid, at)
                }
            };
            r.ut_pid = pid;
            r.ut_tv.tv_sec = at as _;
            put(&mut r.ut_line, &format!("pts/{pid}"));
            // SAFETY: both are as long as the record, and apart.
            unsafe {
                std::ptr::copy_nonoverlapping(
                    (&raw const r).cast::<u8>(),
                    bytes.as_mut_ptr(),
                    bytes.len(),
                );
            }
            bytes
        })
        .collect()
}

fn session_path(id: &str) -> String {
    format!("{LOGIN_PATH}/session/_{id}")
}

/// A lock a program holds in logind, as `systemd-inhibit` takes it.
#[derive(Clone)]
pub struct Inhibitor {
    pub what: &'static str,
    pub who: String,
    pub why: String,
    pub mode: &'static str,
}

/// logind's manager: the sessions, and their coming and going; the locks held.
struct Logind {
    logins: Arc<Mutex<Vec<Login>>>,
    inhibitors: Vec<Inhibitor>,
}

impl Logind {
    fn inhibited(&self, mode: &str) -> String {
        let held = self.inhibitors.iter().filter(|i| i.mode == mode);
        held.map(|i| i.what).collect::<Vec<_>>().join(":")
    }
}

#[interface(name = "org.freedesktop.login1.Manager")]
impl Logind {
    #[zbus(property)]
    fn block_inhibited(&self) -> String {
        self.inhibited("block")
    }

    #[zbus(property)]
    fn block_weak_inhibited(&self) -> String {
        self.inhibited("block-weak")
    }

    fn list_inhibitors(&self) -> Vec<(String, String, String, String, u32, u32)> {
        let list = self.inhibitors.iter().cloned();
        list.map(|i| (i.what.into(), i.who, i.why, i.mode.into(), 1000, 1))
            .collect()
    }

    fn list_sessions(&self) -> Vec<(String, u32, String, String, OwnedObjectPath)> {
        self.logins
            .lock()
            .unwrap()
            .iter()
            .map(|l| {
                (
                    l.id.to_owned(),
                    1000,
                    l.user.to_owned(),
                    String::new(),
                    path(&session_path(l.id)),
                )
            })
            .collect()
    }

    #[zbus(signal)]
    async fn session_new(
        emitter: &SignalEmitter<'_>,
        id: &str,
        path: zbus::zvariant::ObjectPath<'_>,
    ) -> zbus::Result<()>;

    #[zbus(signal)]
    async fn session_removed(
        emitter: &SignalEmitter<'_>,
        id: &str,
        path: zbus::zvariant::ObjectPath<'_>,
    ) -> zbus::Result<()>;
}

struct Session {
    login: Login,
    state: String,
}

#[interface(name = "org.freedesktop.login1.Session")]
impl Session {
    #[zbus(property)]
    fn id(&self) -> String {
        self.login.id.to_owned()
    }

    #[zbus(property)]
    fn name(&self) -> String {
        self.login.user.to_owned()
    }

    #[zbus(property)]
    fn remote(&self) -> bool {
        self.login.remote
    }

    #[zbus(property)]
    fn remote_host(&self) -> String {
        self.login.host.to_owned()
    }

    #[zbus(property)]
    fn service(&self) -> String {
        if self.login.remote { "sshd" } else { "greetd" }.to_owned()
    }

    #[zbus(property)]
    fn state(&self) -> String {
        self.state.clone()
    }

    /// Its id, so that a test names the process that holds it.
    #[zbus(property)]
    fn leader(&self) -> u32 {
        self.login.id.parse().unwrap()
    }

    #[zbus(property)]
    fn timestamp(&self) -> u64 {
        self.login.since
    }
}

/// The fake system, its bus kept up as long as it lives.
pub struct System {
    pub calls: Calls,
    pub hotspot: HotspotState,
    pub wifi_device: DeviceState,
    pub power: PowerGate,
    pub bluez: Connection,
    pub profiles: Connection,
    logind: Connection,
    logins: Arc<Mutex<Vec<Login>>>,
    _nm: Connection,
    _upower: Connection,
    pub bus: Bus,
    pub dir: PathBuf,
}

impl System {
    pub fn start(dir: &Path) -> Self {
        Self::start_with(dir, Hotspot::default())
    }

    /// A battery that can be held at a charge limit is there when there are VPNs: the two are
    /// what a machine may lack.
    pub fn start_with(dir: &Path, hotspot: Hotspot) -> Self {
        let charge_limit = hotspot.vpns;
        let hotspot = HotspotState::new(Mutex::new(hotspot));
        let bus = Bus::start();
        let calls = Calls::default();
        let wifi_device = DeviceState::new(Mutex::new(100));
        let power = PowerGate::default();
        let mut nm = connection::Builder::address(bus.address.as_str())
            .unwrap()
            .name("org.freedesktop.NetworkManager")
            .unwrap()
            .serve_at(
                NM,
                Nm {
                    calls: calls.clone(),
                    wireless: true,
                    device: wifi_device.clone(),
                    hotspot: hotspot.clone(),
                },
            )
            .unwrap()
            .serve_at(DEVICE, Device(wifi_device.clone()))
            .unwrap()
            .serve_at(
                DEVICE,
                Wireless {
                    calls: calls.clone(),
                    hotspot: hotspot.clone(),
                },
            )
            .unwrap()
            .serve_at(
                "/org/freedesktop/NetworkManager/Settings",
                Settings(hotspot.clone()),
            )
            .unwrap()
            .serve_at(SAVED, Saved { ap: None })
            .unwrap()
            .serve_at(
                HOTSPOT_SAVED,
                Saved {
                    ap: Some((hotspot.clone(), calls.clone())),
                },
            )
            .unwrap()
            .serve_at(
                ACTIVE,
                Active {
                    id: "Home",
                    connection: SAVED,
                    kind: "802-11-wireless",
                },
            )
            .unwrap()
            .serve_at(
                HOTSPOT_ACTIVE,
                Active {
                    id: "subline-hotspot",
                    connection: HOTSPOT_SAVED,
                    kind: "802-11-wireless",
                },
            )
            .unwrap()
            .serve_at(
                VPN_SAVED[0],
                SavedVpn {
                    id: "Home VPN",
                    kind: "vpn",
                    last: 100,
                },
            )
            .unwrap()
            .serve_at(
                VPN_SAVED[1],
                SavedVpn {
                    id: "Work",
                    kind: "wireguard",
                    last: 200,
                },
            )
            .unwrap()
            .serve_at(
                VPN_ACTIVE[0],
                Active {
                    id: "Home VPN",
                    connection: VPN_SAVED[0],
                    kind: "vpn",
                },
            )
            .unwrap()
            .serve_at(
                VPN_ACTIVE[1],
                Active {
                    id: "Work",
                    connection: VPN_SAVED[1],
                    kind: "wireguard",
                },
            )
            .unwrap();
        // Connected to "Home"; a saved one, an open one, a new secured one, an 802.1X one.
        for (i, (ssid, strength, rsn)) in [
            ("Home", 90, 0x100),
            ("Saved", 70, 0x100),
            ("Cafe", 60, 0),
            ("Neighbour", 50, 0x100),
            ("Office", 40, 0x200),
        ]
        .into_iter()
        .enumerate()
        {
            nm = nm
                .serve_at(
                    format!("/org/freedesktop/NetworkManager/AccessPoint/{i}"),
                    Ap {
                        ssid,
                        strength,
                        rsn,
                    },
                )
                .unwrap();
        }
        let nm = nm.build().unwrap();
        let bluez = connection::Builder::address(bus.address.as_str())
            .unwrap()
            .name("org.bluez")
            .unwrap()
            .serve_at("/", zbus::fdo::ObjectManager)
            .unwrap()
            .serve_at(
                "/org/bluez/hci0",
                Adapter {
                    calls: calls.clone(),
                    powered: true,
                    gate: power.clone(),
                },
            )
            .unwrap()
            .serve_at(
                "/org/bluez/hci0/dev_01",
                BtDevice {
                    calls: calls.clone(),
                    alias: "Buds",
                    paired: true,
                    connected: false,
                    rssi: -50,
                },
            )
            .unwrap()
            .build()
            .unwrap();
        let profiles = connection::Builder::address(bus.address.as_str())
            .unwrap()
            .name("net.hadess.PowerProfiles")
            .unwrap()
            .serve_at(
                "/net/hadess/PowerProfiles",
                Profiles {
                    calls: calls.clone(),
                    active: "balanced".into(),
                },
            )
            .unwrap()
            .build()
            .unwrap();
        let upower = connection::Builder::address(bus.address.as_str())
            .unwrap()
            .name("org.freedesktop.UPower")
            .unwrap()
            .serve_at("/org/freedesktop/UPower", UPower)
            .unwrap()
            .serve_at(
                BATTERY,
                Battery {
                    calls: calls.clone(),
                    supported: charge_limit,
                    limited: false,
                },
            )
            .unwrap()
            .build()
            .unwrap();
        let logins = Arc::new(Mutex::new(Vec::new()));
        let logind = connection::Builder::address(bus.address.as_str())
            .unwrap()
            .name("org.freedesktop.login1")
            .unwrap()
            .serve_at(
                LOGIN_PATH,
                Logind {
                    logins: logins.clone(),
                    inhibitors: Vec::new(),
                },
            )
            .unwrap()
            .build()
            .unwrap();
        let dir = dir.to_owned();
        fs::create_dir_all(&dir).unwrap();
        Self {
            calls,
            hotspot,
            wifi_device,
            power,
            bluez,
            profiles,
            logind,
            logins,
            _nm: nm,
            _upower: upower,
            bus,
            dir,
        }
    }

    pub fn calls(&self) -> Vec<String> {
        self.calls.lock().unwrap().clone()
    }

    pub fn called(&self, what: &str) -> bool {
        self.calls().iter().any(|c| c.starts_with(what))
    }

    /// Another client of power-profiles-daemon picks a profile.
    pub fn profile_set(&self, profile: &str) {
        let iface = self
            .profiles
            .object_server()
            .interface::<_, Profiles>("/net/hadess/PowerProfiles")
            .unwrap();
        iface.get_mut().active = profile.into();
    }

    /// The locks held in logind are these now, which it tells as it does: by its properties.
    pub fn inhibit(&self, inhibitors: Vec<Inhibitor>) {
        let manager = self
            .logind
            .object_server()
            .interface::<_, Logind>(LOGIN_PATH)
            .unwrap();
        manager.get_mut().inhibitors = inhibitors;
        let now = manager.get();
        zbus::block_on(async {
            now.block_inhibited_changed(manager.signal_emitter())
                .await?;
            now.block_weak_inhibited_changed(manager.signal_emitter())
                .await
        })
        .unwrap();
    }

    /// logind goes from the bus, or is back with the locks it had, as when it is restarted.
    pub fn logind_there(&self, there: bool) {
        if there {
            self.logind.request_name("org.freedesktop.login1").unwrap();
        } else {
            self.logind.release_name("org.freedesktop.login1").unwrap();
        }
    }

    /// A session begins, as logind tells it.
    pub fn login(&self, login: Login) {
        let at = session_path(login.id);
        self.logind
            .object_server()
            .at(
                at.as_str(),
                Session {
                    login: login.clone(),
                    state: "active".into(),
                },
            )
            .unwrap();
        let id = login.id;
        self.logins.lock().unwrap().push(login);
        let manager = self
            .logind
            .object_server()
            .interface::<_, Logind>(LOGIN_PATH)
            .unwrap();
        zbus::block_on(Logind::session_new(
            manager.signal_emitter(),
            id,
            path(&at).as_ref(),
        ))
        .unwrap();
    }

    /// The session's user logs out while something of theirs (tmux) keeps it: it is closing.
    pub fn login_closing(&self, id: &str) {
        let session = self
            .logind
            .object_server()
            .interface::<_, Session>(session_path(id).as_str())
            .unwrap();
        session.get_mut().state = "closing".into();
        zbus::block_on(session.get().state_changed(session.signal_emitter())).unwrap();
    }

    /// The session is gone.
    pub fn logout(&self, id: &str) {
        let at = session_path(id);
        self.logins.lock().unwrap().retain(|l| l.id != id);
        self.logind
            .object_server()
            .remove::<Session, _>(at.as_str())
            .unwrap();
        let manager = self
            .logind
            .object_server()
            .interface::<_, Logind>(LOGIN_PATH)
            .unwrap();
        zbus::block_on(Logind::session_removed(
            manager.signal_emitter(),
            id,
            path(&at).as_ref(),
        ))
        .unwrap();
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
        fs::write(
            &dump,
            include_str!("../../../services/src/fixtures/pw-dump.json"),
        )
        .unwrap();
        let pw_dump = script("pw-dump", &format!("cat '{}'", dump.display()));
        let rfkill = self.dir.join("rfkill");
        fs::write(&rfkill, "").unwrap();
        vec![
            ("DBUS_SYSTEM_BUS_ADDRESS", PathBuf::from(&self.bus.address)),
            ("SUBLINE_WPCTL", wpctl),
            ("SUBLINE_PW_DUMP", pw_dump),
            ("SUBLINE_RFKILL", rfkill),
        ]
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
