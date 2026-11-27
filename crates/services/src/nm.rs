//! NetworkManager on the system bus, asked for its Wi-Fi: the device, the access points and the
//! saved connections read, a network joined and followed until it is up. Every call here waits
//! for the service, so it is made on a thread that may wait.

use std::{collections::HashMap, time::Duration};

use zbus::{
    blocking::Connection,
    zvariant::{OwnedObjectPath, OwnedValue},
};

use crate::{
    proxy,
    radio::Phase,
    wifi::{self, ACTIVE_ACTIVATED, Ap, Network, active_gone},
};

pub const NM: &str = "org.freedesktop.NetworkManager";
pub const NM_PATH: &str = "/org/freedesktop/NetworkManager";
pub const DEVICE: &str = "org.freedesktop.NetworkManager.Device";
pub const WIRELESS: &str = "org.freedesktop.NetworkManager.Device.Wireless";
pub const CONNECTION: &str = "org.freedesktop.NetworkManager.Settings.Connection";
const AP: &str = "org.freedesktop.NetworkManager.AccessPoint";
const SETTINGS_PATH: &str = "/org/freedesktop/NetworkManager/Settings";
const SETTINGS: &str = "org.freedesktop.NetworkManager.Settings";
const ACTIVE: &str = "org.freedesktop.NetworkManager.Connection.Active";

/// NM_DEVICE_TYPE_WIFI.
const DEVICE_WIFI: u32 = 2;

/// The Wi-Fi devices and their states.
pub fn wifi_devices(conn: &Connection) -> Vec<(u32, OwnedObjectPath)> {
    let paths: Vec<OwnedObjectPath> = proxy(conn, NM, NM_PATH, NM)
        .and_then(|p| p.call("GetDevices", &()))
        .unwrap_or_default();
    paths
        .into_iter()
        .filter_map(|path| {
            let device = proxy(conn, NM, path.clone(), DEVICE).ok()?;
            (device.get_property::<u32>("DeviceType").ok()? == DEVICE_WIFI)
                .then(|| (device.get_property::<u32>("State").unwrap_or(0), path))
        })
        .collect()
}

/// Where Wi-Fi switched to `on` is, and its device's last scan: the little a switch is followed by.
pub fn phase(conn: &Connection, on: bool) -> (Phase, Option<i64>) {
    let enabled = proxy(conn, NM, NM_PATH, NM)
        .and_then(|p| p.get_property::<bool>("WirelessEnabled"))
        .unwrap_or(!on);
    let device = wifi_devices(conn)
        .into_iter()
        .max_by_key(|(state, _)| *state);
    let last_scan = device.as_ref().and_then(|(_, path)| {
        proxy(conn, NM, path.clone(), WIRELESS)
            .ok()?
            .get_property::<i64>("LastScan")
            .ok()
    });
    (
        wifi::phase(on, enabled, device.map(|(state, _)| state)),
        last_scan,
    )
}

/// Wi-Fi as NetworkManager has it now.
#[derive(Debug, Default)]
pub struct Wifi {
    pub enabled: bool,
    /// The radio is not held off by a hardware switch.
    pub hardware: bool,
    pub device: Option<String>,
    /// NMDeviceState (`DEVICE_ACTIVATED`, `device_connecting`).
    pub state: u32,
    pub active_ap: Option<String>,
    pub last_scan: i64,
    pub aps: Vec<Ap>,
    /// The saved connections by the name they join.
    pub saved: HashMap<Vec<u8>, String>,
}

impl Wifi {
    /// The name of the network in use.
    pub fn active_ssid(&self) -> Option<Vec<u8>> {
        let active = self.active_ap.as_ref()?;
        self.aps
            .iter()
            .find(|a| &a.path == active)
            .map(|a| a.ssid.clone())
    }
}

/// Reads Wi-Fi: an error only when NetworkManager is not there; whatever else does not answer
/// is left empty.
pub fn read(conn: &Connection) -> zbus::Result<Wifi> {
    let nm = proxy(conn, NM, NM_PATH, NM)?;
    let mut wifi = Wifi {
        enabled: nm.get_property("WirelessEnabled")?,
        hardware: nm.get_property("WirelessHardwareEnabled").unwrap_or(true),
        ..Wifi::default()
    };
    if let Some((state, path)) = wifi_devices(conn).into_iter().next() {
        wifi.state = state;
        wifi.device = Some(path.to_string());
        if let Ok(wireless) = proxy(conn, NM, path, WIRELESS) {
            wifi.active_ap = wireless
                .get_property::<OwnedObjectPath>("ActiveAccessPoint")
                .ok()
                .map(|p| p.to_string())
                .filter(|p| p != "/");
            wifi.last_scan = wireless.get_property("LastScan").unwrap_or(0);
            for path in wireless
                .get_property::<Vec<OwnedObjectPath>>("AccessPoints")
                .unwrap_or_default()
            {
                let Ok(p) = proxy(conn, NM, path.clone(), AP) else {
                    continue;
                };
                let Ok(ssid) = p.get_property("Ssid") else {
                    continue;
                };
                let flag = |name| p.get_property::<u32>(name).unwrap_or(0);
                wifi.aps.push(Ap {
                    path: path.to_string(),
                    ssid,
                    strength: p.get_property("Strength").unwrap_or(0),
                    security: wifi::security(flag("Flags"), flag("WpaFlags"), flag("RsnFlags")),
                });
            }
        }
    }
    let connections: Vec<OwnedObjectPath> = proxy(conn, NM, SETTINGS_PATH, SETTINGS)
        .and_then(|p| p.call("ListConnections", &()))
        .unwrap_or_default();
    for path in connections {
        let Ok(p) = proxy(conn, NM, path.clone(), CONNECTION) else {
            continue;
        };
        let Ok(settings) =
            p.call::<_, _, HashMap<String, HashMap<String, OwnedValue>>>("GetSettings", &())
        else {
            continue;
        };
        if let Some(ssid) = settings
            .get("802-11-wireless")
            .and_then(|w| w.get("ssid"))
            .and_then(|v| v.try_clone().ok())
            .and_then(|v| Vec::<u8>::try_from(v).ok())
        {
            wifi.saved.entry(ssid).or_insert_with(|| path.to_string());
        }
    }
    Ok(wifi)
}

/// Asks the device to look for networks. NetworkManager refuses a scan soon after the last
/// one; the list it has will do.
pub fn scan(conn: &Connection, device: &str) {
    if let Ok(wireless) = proxy(conn, NM, device, WIRELESS) {
        let _ = wireless.call_method(
            "RequestScan",
            &(HashMap::<&str, zbus::zvariant::Value>::new(),),
        );
    }
}

#[derive(Debug)]
pub enum JoinError {
    /// NetworkManager would not start it.
    Refused(zbus::Error),
    /// Started, and it did not come up.
    Down,
}

/// Joins `network` on `device`: its saved connection activated, or one added with `password`
/// and activated, then followed to its end. A connection added here that does not come up is
/// taken away again, so the next try asks anew.
pub fn join(
    conn: &Connection,
    network: &Network,
    device: &str,
    password: Option<&str>,
) -> Result<(), JoinError> {
    let started = || -> zbus::Result<(OwnedObjectPath, Option<OwnedObjectPath>)> {
        let path = |p: &str| OwnedObjectPath::try_from(p).map_err(zbus::Error::from);
        let (device, ap) = (path(device)?, path(&network.ap)?);
        let nm = proxy(conn, NM, NM_PATH, NM)?;
        match &network.saved {
            Some(saved) => Ok((
                nm.call("ActivateConnection", &(path(saved)?, &device, &ap))?,
                None,
            )),
            None => {
                let settings = wifi::connection(network, password);
                let (added, active): (OwnedObjectPath, OwnedObjectPath) =
                    nm.call("AddAndActivateConnection", &(settings, &device, &ap))?;
                Ok((active, Some(added)))
            }
        }
    };
    let (active, added) = started().map_err(JoinError::Refused)?;
    if follow(conn, &active, Duration::from_secs(120)) {
        return Ok(());
    }
    if let Some(added) = added {
        let _ = proxy(conn, NM, added, CONNECTION).and_then(|p| p.call_method("Delete", &()));
    }
    Err(JoinError::Down)
}

/// NM_WIFI_DEVICE_CAP_AP.
const CAP_AP: u32 = 0x40;

/// The first Wi-Fi device that can be an access point.
pub fn ap_device(conn: &Connection) -> Option<OwnedObjectPath> {
    wifi_devices(conn)
        .into_iter()
        .map(|(_, path)| path)
        .find(|path| {
            let caps = proxy(conn, NM, path.clone(), WIRELESS)
                .ok()
                .and_then(|w| w.get_property::<u32>("WirelessCapabilities").ok());
            caps.is_some_and(|c| c & CAP_AP != 0)
        })
}

/// A saved connection's settings.
fn settings(
    conn: &Connection,
    path: &OwnedObjectPath,
) -> Option<HashMap<String, HashMap<String, OwnedValue>>> {
    proxy(conn, NM, path.clone(), CONNECTION)
        .ok()?
        .call("GetSettings", &())
        .ok()
}

fn text(
    settings: &HashMap<String, HashMap<String, OwnedValue>>,
    group: &str,
    key: &str,
) -> Option<String> {
    String::try_from(settings.get(group)?.get(key)?.try_clone().ok()?).ok()
}

/// The access point this machine is up as: its active connection and its SSID.
pub fn hotspot(conn: &Connection) -> Option<(OwnedObjectPath, String)> {
    let actives: Vec<OwnedObjectPath> = proxy(conn, NM, NM_PATH, NM)
        .ok()?
        .get_property("ActiveConnections")
        .ok()?;
    actives.into_iter().find_map(|path| {
        let active = proxy(conn, NM, path.clone(), ACTIVE).ok()?;
        if active.get_property::<String>("Type").ok()? != "802-11-wireless"
            || active.get_property::<u32>("State").ok()? != ACTIVE_ACTIVATED
        {
            return None;
        }
        let settings = settings(conn, &active.get_property("Connection").ok()?)?;
        (text(&settings, "802-11-wireless", "mode")?.as_str() == "ap").then_some(())?;
        let ssid = settings
            .get("802-11-wireless")?
            .get("ssid")?
            .try_clone()
            .ok()
            .and_then(|v| Vec::<u8>::try_from(v).ok())?;
        Some((path, String::from_utf8_lossy(&ssid).into_owned()))
    })
}

/// The hotspot's saved connection: its name and, where NetworkManager tells it, its password.
#[derive(Debug, Clone, PartialEq)]
pub struct HotspotSaved {
    pub ssid: String,
    pub password: Option<wifi::Passphrase>,
}

/// The hotspot's saved connection and its settings. `others` remembers the saved connections
/// found to be another, which are not asked again.
fn hotspot_connection(
    conn: &Connection,
    others: &mut std::collections::HashSet<String>,
) -> Option<(
    OwnedObjectPath,
    HashMap<String, HashMap<String, OwnedValue>>,
)> {
    let saved: Vec<OwnedObjectPath> = proxy(conn, NM, SETTINGS_PATH, SETTINGS)
        .and_then(|p| p.call("ListConnections", &()))
        .unwrap_or_default();
    saved
        .into_iter()
        .filter(|path| !others.contains(path.as_str()))
        .collect::<Vec<_>>()
        .into_iter()
        .find_map(|path| {
            let settings = settings(conn, &path)?;
            if text(&settings, "connection", "id").is_some_and(|id| id == wifi::HOTSPOT_ID) {
                return Some((path, settings));
            }
            others.insert(path.to_string());
            None
        })
}

/// The hotspot as it is saved, read while control center shows; none before it is first made.
pub fn hotspot_saved(
    conn: &Connection,
    others: &mut std::collections::HashSet<String>,
) -> Option<HotspotSaved> {
    let (path, settings) = hotspot_connection(conn, others)?;
    let ssid = settings
        .get("802-11-wireless")?
        .get("ssid")?
        .try_clone()
        .ok()
        .and_then(|v| Vec::<u8>::try_from(v).ok())?;
    const SECURITY: &str = "802-11-wireless-security";
    let secrets: Option<HashMap<String, HashMap<String, OwnedValue>>> =
        proxy(conn, NM, path, CONNECTION)
            .ok()
            .and_then(|p| p.call("GetSecrets", &(SECURITY,)).ok());
    Some(HotspotSaved {
        ssid: String::from_utf8_lossy(&ssid).into_owned(),
        password: secrets
            .and_then(|s| text(&s, SECURITY, "psk"))
            .map(wifi::Passphrase::new),
    })
}

#[derive(Debug)]
pub enum HotspotError {
    /// No device here can be an access point.
    NoDevice,
    /// Nothing is saved to change.
    NotMade,
    /// No name and password to make it with.
    NoDefaults(std::io::Error),
    Refused(zbus::Error),
    /// Started, and it did not come up.
    Down,
}

/// Brings the hotspot up on the device that can: its saved connection, else one made named and
/// secured as `make` says (as `wifi::hotspot_defaults` where nothing does). NetworkManager
/// keeps the password, not the shell. One made that does not come up is taken away again.
pub fn hotspot_start(
    conn: &Connection,
    make: Option<(String, wifi::Passphrase)>,
) -> Result<(), HotspotError> {
    let device = ap_device(conn).ok_or(HotspotError::NoDevice)?;
    let none = OwnedObjectPath::try_from("/").map_err(|e| HotspotError::Refused(e.into()))?;
    let nm = proxy(conn, NM, NM_PATH, NM).map_err(HotspotError::Refused)?;
    let (active, added) = match hotspot_connection(conn, &mut Default::default()) {
        Some((saved, _)) => (
            nm.call("ActivateConnection", &(saved, &device, &none))
                .map_err(HotspotError::Refused)?,
            None,
        ),
        None => {
            let (ssid, password) = match make {
                Some(make) => make,
                None => wifi::hotspot_defaults().map_err(HotspotError::NoDefaults)?,
            };
            let (added, active): (OwnedObjectPath, OwnedObjectPath) = nm
                .call(
                    "AddAndActivateConnection",
                    &(wifi::hotspot(ssid.trim(), &password), &device, &none),
                )
                .map_err(HotspotError::Refused)?;
            (active, Some(added))
        }
    };
    if follow(conn, &active, crate::radio::TURN_LIMIT) {
        return Ok(());
    }
    if let Some(added) = added {
        let _ = proxy(conn, NM, added, CONNECTION).and_then(|p| p.call_method("Delete", &()));
    }
    Err(HotspotError::Down)
}

/// Gives the saved hotspot another name and password. Up, it is started again as the new one,
/// which those on it have to join anew.
pub fn hotspot_change(
    conn: &Connection,
    ssid: &str,
    password: &wifi::Passphrase,
) -> Result<(), HotspotError> {
    use zbus::zvariant::Value;
    let (saved, old) =
        hotspot_connection(conn, &mut Default::default()).ok_or(HotspotError::NotMade)?;
    let mut new = wifi::hotspot(ssid.trim(), password);
    if let (Some(uuid), Some(connection)) =
        (text(&old, "connection", "uuid"), new.get_mut("connection"))
    {
        connection.insert("uuid", Value::from(uuid));
    }
    proxy(conn, NM, saved.clone(), CONNECTION)
        .and_then(|p| p.call_method("Update", &(new,)))
        .map_err(HotspotError::Refused)?;
    if hotspot(conn).is_none() {
        return Ok(());
    }
    let device = ap_device(conn).ok_or(HotspotError::NoDevice)?;
    let none = OwnedObjectPath::try_from("/").map_err(|e| HotspotError::Refused(e.into()))?;
    let active: OwnedObjectPath = proxy(conn, NM, NM_PATH, NM)
        .and_then(|nm| nm.call("ActivateConnection", &(saved, &device, &none)))
        .map_err(HotspotError::Refused)?;
    if follow(conn, &active, crate::radio::TURN_LIMIT) {
        Ok(())
    } else {
        Err(HotspotError::Down)
    }
}

/// Takes the hotspot down; the network the device was on comes back by NetworkManager's
/// autoconnect.
pub fn hotspot_stop(conn: &Connection) -> zbus::Result<()> {
    let Some((active, _)) = hotspot(conn) else {
        return Ok(());
    };
    proxy(conn, NM, NM_PATH, NM)?
        .call_method("DeactivateConnection", &(active,))
        .map(|_| ())
}

/// Whether an active connection comes up (true) or goes (false), `limit` at most.
fn follow(conn: &Connection, active: &OwnedObjectPath, limit: Duration) -> bool {
    for _ in 0..limit.as_millis() / 500 {
        let state = proxy(conn, NM, active.clone(), ACTIVE)
            .ok()
            .and_then(|p| p.get_property::<u32>("State").ok());
        match state {
            Some(ACTIVE_ACTIVATED) => return true,
            Some(s) if active_gone(s) => return false,
            None => return false,
            _ => std::thread::sleep(Duration::from_millis(500)),
        }
    }
    false
}

/// A saved VPN or WireGuard connection, and whether it is up.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Vpn {
    /// Its saved connection.
    pub path: String,
    pub name: String,
    /// When it was last up [s since the epoch]; 0 for never.
    pub last: u64,
    pub link: Link,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Link {
    Down,
    /// On its way up, by its active connection.
    Coming(String),
    Up(String),
}

impl Vpn {
    pub fn active(&self) -> Option<&str> {
        match &self.link {
            Link::Down => None,
            Link::Coming(active) | Link::Up(active) => Some(active),
        }
    }
}

/// The one a switch turned on brings up: the last used, else the first by name.
pub fn vpn_to_use(vpns: &[Vpn]) -> Option<&Vpn> {
    vpns.iter().rev().max_by_key(|v| v.last)
}

const VPN_TYPES: [&str; 2] = ["vpn", "wireguard"];
/// NM_ACTIVE_CONNECTION_STATE_ACTIVATING.
const ACTIVE_ACTIVATING: u32 = 1;

/// The saved VPN connections by name, each with its active connection if it is up or coming.
/// `others` remembers the saved connections found to be of another kind, which are not asked
/// again: a machine keeps many Wi-Fi networks and this is read while control center shows.
pub fn vpns(conn: &Connection, others: &mut std::collections::HashSet<String>) -> Vec<Vpn> {
    let actives: Vec<OwnedObjectPath> = proxy(conn, NM, NM_PATH, NM)
        .and_then(|p| p.get_property("ActiveConnections"))
        .unwrap_or_default();
    let links: Vec<(OwnedObjectPath, Link)> = actives
        .into_iter()
        .filter_map(|path| {
            let active = proxy(conn, NM, path.clone(), ACTIVE).ok()?;
            VPN_TYPES
                .contains(&active.get_property::<String>("Type").ok()?.as_str())
                .then_some(())?;
            let link = match active.get_property::<u32>("State").ok()? {
                ACTIVE_ACTIVATED => Link::Up(path.to_string()),
                ACTIVE_ACTIVATING => Link::Coming(path.to_string()),
                _ => return None,
            };
            Some((active.get_property("Connection").ok()?, link))
        })
        .collect();
    let saved: Vec<OwnedObjectPath> = proxy(conn, NM, SETTINGS_PATH, SETTINGS)
        .and_then(|p| p.call("ListConnections", &()))
        .unwrap_or_default();
    let mut vpns: Vec<Vpn> = saved
        .into_iter()
        .filter(|path| !others.contains(path.as_str()))
        .collect::<Vec<_>>()
        .into_iter()
        .filter_map(|path| {
            let settings = settings(conn, &path)?;
            if !text(&settings, "connection", "type")
                .is_some_and(|kind| VPN_TYPES.contains(&kind.as_str()))
            {
                others.insert(path.to_string());
                return None;
            }
            let last = settings
                .get("connection")
                .and_then(|c| c.get("timestamp"))
                .and_then(|v| v.try_clone().ok())
                .and_then(|v| u64::try_from(v).ok())
                .unwrap_or(0);
            let link = links
                .iter()
                .find(|(saved, _)| *saved == path)
                .map_or(Link::Down, |(_, link)| link.clone());
            Some(Vpn {
                path: path.to_string(),
                name: text(&settings, "connection", "id")?,
                last,
                link,
            })
        })
        .collect();
    vpns.sort_by(|a, b| a.name.cmp(&b.name).then_with(|| a.path.cmp(&b.path)));
    vpns
}

/// Brings the saved connection `path` up, and waits until it is (or `patience` is over, or it
/// went away: a connection that needs a secret asked for has no one to ask here).
pub fn vpn_up(conn: &Connection, path: &str, patience: Duration) -> Result<(), String> {
    let saved = OwnedObjectPath::try_from(path).map_err(|e| e.to_string())?;
    let none = OwnedObjectPath::try_from("/").map_err(|e| e.to_string())?;
    let nm = proxy(conn, NM, NM_PATH, NM).map_err(|e| e.to_string())?;
    let active: OwnedObjectPath = nm
        .call("ActivateConnection", &(saved, none.clone(), none))
        .map_err(|e| e.to_string())?;
    if follow(conn, &active, patience) {
        return Ok(());
    }
    // Still on its way when patience ran out: it is not left to come up unseen.
    let _ = vpn_down(conn, active.as_str());
    Err("it did not come up".into())
}

pub fn vpn_down(conn: &Connection, active: &str) -> Result<(), String> {
    let active = OwnedObjectPath::try_from(active).map_err(|e| e.to_string())?;
    proxy(conn, NM, NM_PATH, NM)
        .and_then(|p| p.call::<_, _, ()>("DeactivateConnection", &(active,)))
        .map_err(|e| e.to_string())
}

#[cfg(test)]
mod vpn_tests {
    use super::*;

    #[test]
    fn a_switch_brings_up_the_last_used_or_the_first() {
        let vpn = |name: &str, last| Vpn {
            path: format!("/{name}"),
            name: name.into(),
            last,
            link: Link::Down,
        };
        assert_eq!(vpn_to_use(&[]), None);
        assert_eq!(
            vpn_to_use(&[vpn("a", 0), vpn("b", 0)]).map(|v| v.name.as_str()),
            Some("a"),
            "none used: the first"
        );
        assert_eq!(
            vpn_to_use(&[vpn("a", 5), vpn("b", 9), vpn("c", 0)]).map(|v| v.name.as_str()),
            Some("b")
        );
    }
}
