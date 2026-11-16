//! What NetworkManager says about Wi-Fi: the device, the access points and the saved
//! connections, made into one network per name.

use std::{collections::HashMap, net::Ipv4Addr};

use zbus::{
    Connection,
    zvariant::{OwnedObjectPath, OwnedValue, Value},
};

pub use subline_services::{radio::Phase, wifi::*};

use super::{AP, CONNECTION, DEVICE, IP4_CONFIG, NM, NM_PATH, SETTINGS, SETTINGS_PATH, WIRELESS};
use crate::bus;

pub fn signal_icon(strength: u8) -> &'static str {
    match strength {
        81.. => "network-wireless-signal-excellent-symbolic",
        56..=80 => "network-wireless-signal-good-symbolic",
        31..=55 => "network-wireless-signal-ok-symbolic",
        6..=30 => "network-wireless-signal-weak-symbolic",
        _ => "network-wireless-signal-none-symbolic",
    }
}

/// NM_DEVICE_TYPE_WIFI.
const DEVICE_WIFI: u32 = 2;

/// Where Wi-Fi switched to `on` is, and its device's last scan: the little a switch is followed by.
pub async fn radio(bus: &Connection, on: bool) -> zbus::Result<(Phase, Option<i64>)> {
    let nm = bus::props(bus, NM, NM_PATH, NM).await?;
    let enabled = bus::get(&nm, "WirelessEnabled").unwrap_or(!on);
    let mut device = None;
    for path in bus::get::<Vec<OwnedObjectPath>>(&nm, "Devices").unwrap_or_default() {
        let Ok(props) = bus::props(bus, NM, &path, DEVICE).await else { continue };
        if bus::get::<u32>(&props, "DeviceType") == Some(DEVICE_WIFI) {
            let last_scan = bus::props(bus, NM, &path, WIRELESS).await.ok().and_then(|w| bus::get::<i64>(&w, "LastScan"));
            device = Some((bus::get::<u32>(&props, "State").unwrap_or(0), last_scan));
            break;
        }
    }
    Ok((phase(on, enabled, device.map(|(state, _)| state)), device.and_then(|(_, scan)| scan)))
}

#[derive(Default)]
pub struct Snapshot {
    pub enabled: bool,
    pub hardware: bool,
    pub device: Option<String>,
    /// NMDeviceState (`DEVICE_ACTIVATED`, `device_connecting`).
    pub state: u32,
    pub active_ap: Option<String>,
    pub aps: Vec<Ap>,
    pub saved: HashMap<Vec<u8>, String>,
}

pub async fn read(bus: &Connection) -> zbus::Result<Snapshot> {
    let nm = bus::props(bus, NM, NM_PATH, NM).await?;
    let mut snap = Snapshot { enabled: bus::get(&nm, "WirelessEnabled").unwrap_or(false), hardware: bus::get(&nm, "WirelessHardwareEnabled").unwrap_or(true), ..Snapshot::default() };
    let devices: Vec<OwnedObjectPath> = bus::get(&nm, "Devices").unwrap_or_default();
    for path in devices {
        let Ok(props) = bus::props(bus, NM, &path, DEVICE).await else { continue };
        if bus::get::<u32>(&props, "DeviceType") == Some(DEVICE_WIFI) {
            snap.state = bus::get(&props, "State").unwrap_or(0);
            snap.device = Some(path.to_string());
            break;
        }
    }
    if let Some(device) = &snap.device {
        let wireless = bus::props(bus, NM, device, WIRELESS).await?;
        snap.active_ap = bus::get::<OwnedObjectPath>(&wireless, "ActiveAccessPoint").map(|p| p.to_string()).filter(|p| p != "/");
        let aps: Vec<OwnedObjectPath> = bus::get(&wireless, "AccessPoints").unwrap_or_default();
        for path in aps {
            let Ok(p) = bus::props(bus, NM, &path, AP).await else { continue };
            snap.aps.push(Ap {
                path: path.to_string(),
                ssid: bus::get(&p, "Ssid").unwrap_or_default(),
                strength: bus::get(&p, "Strength").unwrap_or(0),
                security: security(bus::get(&p, "Flags").unwrap_or(0), bus::get(&p, "WpaFlags").unwrap_or(0), bus::get(&p, "RsnFlags").unwrap_or(0)),
            });
        }
    }
    let connections: Vec<OwnedObjectPath> = bus::proxy(bus, NM, SETTINGS_PATH, SETTINGS).await?.call("ListConnections", &()).await?;
    for path in connections {
        let Ok(p) = bus::proxy(bus, NM, &path, CONNECTION).await else { continue };
        let Ok(settings) = p.call::<_, _, HashMap<String, HashMap<String, OwnedValue>>>("GetSettings", &()).await else { continue };
        if let Some(ssid) = settings.get("802-11-wireless").and_then(|w| bus::get::<Vec<u8>>(w, "ssid")) {
            snap.saved.entry(ssid).or_insert_with(|| path.to_string());
        }
    }
    Ok(snap)
}

/// A saved connection as GetSettings gives it and Update takes it.
pub type Saved = HashMap<String, HashMap<String, OwnedValue>>;

#[derive(Clone, Debug, PartialEq)]
pub enum Ipv4 {
    Auto,
    Manual { address: Ipv4Addr, prefix: u32, gateway: Option<Ipv4Addr>, dns: Vec<Ipv4Addr> },
    /// A method not offered here (shared, link-local, disabled), left as it is.
    Other(String),
}

/// What of a saved connection is shown and changed here.
#[derive(Clone, Debug, PartialEq)]
pub struct Profile {
    pub autoconnect: bool,
    /// NMMetered as it is saved: 0 for NetworkManager to guess, 1 metered, 2 not.
    pub metered: i32,
    pub ipv4: Ipv4,
}

/// NetworkManager's "dns" holds each address as its four bytes in network order.
fn from_wire(n: u32) -> Ipv4Addr {
    Ipv4Addr::from(n.to_ne_bytes())
}

fn to_wire(a: &Ipv4Addr) -> u32 {
    u32::from_ne_bytes(a.octets())
}

pub fn profile(saved: &Saved) -> Profile {
    let connection = saved.get("connection");
    let ipv4 = saved.get("ipv4");
    let method = ipv4.and_then(|v| bus::get::<String>(v, "method")).unwrap_or_else(|| "auto".into());
    let first = ipv4.and_then(|v| bus::get::<Vec<HashMap<String, OwnedValue>>>(v, "address-data")).and_then(|a| a.into_iter().next());
    let address = first.as_ref().and_then(|a| bus::get::<String>(a, "address")).and_then(|a| a.parse().ok());
    let ipv4 = match (method.as_str(), address) {
        ("auto", _) => Ipv4::Auto,
        ("manual", Some(address)) => Ipv4::Manual {
            address,
            prefix: first.as_ref().and_then(|a| bus::get(a, "prefix")).unwrap_or(24),
            gateway: ipv4.and_then(|v| bus::get::<String>(v, "gateway")).and_then(|g| g.parse().ok()),
            dns: ipv4.and_then(|v| bus::get::<Vec<u32>>(v, "dns")).unwrap_or_default().into_iter().map(from_wire).collect(),
        },
        _ => Ipv4::Other(method),
    };
    Profile {
        autoconnect: connection.and_then(|c| bus::get(c, "autoconnect")).unwrap_or(true),
        metered: connection.and_then(|c| bus::get(c, "metered")).unwrap_or(0),
        ipv4,
    }
}

fn owned(value: Value<'_>) -> OwnedValue {
    value.try_to_owned().expect("no file descriptors in a connection's settings")
}

/// Writes `to` into `saved`, touching only what differs from what is there: everything else of
/// the connection goes back to NetworkManager as it came.
pub fn apply(saved: &mut Saved, to: &Profile) {
    let was = profile(saved);
    let connection = saved.entry("connection".into()).or_default();
    if was.autoconnect != to.autoconnect {
        connection.insert("autoconnect".into(), owned(Value::from(to.autoconnect)));
    }
    if was.metered != to.metered {
        connection.insert("metered".into(), owned(Value::from(to.metered)));
    }
    if was.ipv4 == to.ipv4 {
        return;
    }
    let ipv4 = saved.entry("ipv4".into()).or_default();
    // The older forms of the same lists, which NetworkManager would read beside the new ones.
    for old in ["addresses", "address-data", "gateway", "dns", "dns-data"] {
        ipv4.remove(old);
    }
    match &to.ipv4 {
        Ipv4::Auto => {
            ipv4.insert("method".into(), owned(Value::from("auto")));
        }
        Ipv4::Manual { address, prefix, gateway, dns } => {
            ipv4.insert("method".into(), owned(Value::from("manual")));
            let entry: HashMap<&str, Value> = HashMap::from([("address", Value::from(address.to_string())), ("prefix", Value::from(*prefix))]);
            ipv4.insert("address-data".into(), owned(Value::from(vec![entry])));
            if let Some(gateway) = gateway {
                ipv4.insert("gateway".into(), owned(Value::from(gateway.to_string())));
            }
            if !dns.is_empty() {
                ipv4.insert("dns".into(), owned(Value::from(dns.iter().map(to_wire).collect::<Vec<u32>>())));
            }
        }
        Ipv4::Other(_) => {}
    }
}

/// Which field of a manual address is wrong.
#[derive(Debug, PartialEq)]
pub enum Bad {
    Address,
    Gateway,
    Dns,
}

/// A manual address as it was typed: the gateway may be empty, the name servers are divided by
/// commas or spaces.
pub fn manual(address: &str, prefix: u32, gateway: &str, dns: &str) -> Result<Ipv4, Bad> {
    let address = address.trim().parse().map_err(|_| Bad::Address)?;
    let gateway = match gateway.trim() {
        "" => None,
        g => Some(g.parse().map_err(|_| Bad::Gateway)?),
    };
    let dns = dns.split([',', ' ']).filter(|d| !d.is_empty()).map(|d| d.parse().map_err(|_| Bad::Dns)).collect::<Result<_, _>>()?;
    Ok(Ipv4::Manual { address, prefix: prefix.clamp(1, 32), gateway, dns })
}

/// The settings that can hold secrets, which GetSettings leaves out.
const SECRET_SETTINGS: [&str; 2] = ["802-11-wireless-security", "802-1x"];

/// A saved connection whole, its secrets with it where NetworkManager gives them all. Update
/// replaces everything; one sent with no secret at all keeps those NetworkManager has, but one
/// sent with some loses the rest: so all of them, or none.
pub async fn saved_whole(bus: &Connection, path: &str) -> zbus::Result<Saved> {
    let p = bus::proxy(bus, NM, path, CONNECTION).await?;
    let mut saved: Saved = p.call("GetSettings", &()).await?;
    let mut all = Vec::new();
    for setting in SECRET_SETTINGS {
        if !saved.contains_key(setting) {
            continue;
        }
        match p.call::<_, _, Saved>("GetSecrets", &(setting,)).await {
            Ok(secrets) => all.push(secrets),
            Err(_) => return Ok(saved),
        }
    }
    for (name, values) in all.into_iter().flatten() {
        saved.entry(name).or_default().extend(values);
    }
    Ok(saved)
}

/// The addresses a connected device has.
#[derive(Default, Debug, PartialEq)]
pub struct Addresses {
    pub address: String,
    pub gateway: String,
    pub dns: String,
}

pub async fn addresses(bus: &Connection, device: &str) -> zbus::Result<Addresses> {
    let config = bus::get::<OwnedObjectPath>(&bus::props(bus, NM, device, DEVICE).await?, "Ip4Config").map(|p| p.to_string()).filter(|p| p != "/");
    let Some(config) = config else { return Ok(Addresses::default()) };
    let props = bus::props(bus, NM, &config, IP4_CONFIG).await?;
    let list = |key: &str| bus::get::<Vec<HashMap<String, OwnedValue>>>(&props, key).unwrap_or_default();
    let address = list("AddressData").iter().filter_map(|a| Some(format!("{}/{}", bus::get::<String>(a, "address")?, bus::get::<u32>(a, "prefix")?))).collect::<Vec<_>>().join(", ");
    let dns = list("NameserverData").iter().filter_map(|a| bus::get::<String>(a, "address")).collect::<Vec<_>>().join(", ");
    Ok(Addresses { address, gateway: bus::get(&props, "Gateway").unwrap_or_default(), dns })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn saved(settings: &[(&str, &[(&str, Value<'static>)])]) -> Saved {
        settings.iter().map(|(name, values)| ((*name).to_owned(), values.iter().map(|(k, v)| ((*k).to_owned(), owned(v.clone()))).collect())).collect()
    }

    #[test]
    fn a_profile_read_and_written() {
        let mut home = saved(&[
            ("connection", &[("id", Value::from("home")), ("type", Value::from("802-11-wireless"))]),
            ("802-11-wireless-security", &[("key-mgmt", Value::from("wpa-psk")), ("psk", Value::from("secret"))]),
            ("ipv4", &[("method", Value::from("auto")), ("dns", Value::from(vec![to_wire(&Ipv4Addr::new(9, 9, 9, 9))]))]),
        ]);
        let was = profile(&home);
        assert_eq!(was, Profile { autoconnect: true, metered: 0, ipv4: Ipv4::Auto });

        let untouched = home.clone();
        apply(&mut home, &was);
        assert_eq!(home, untouched, "nothing changed, nothing written");

        apply(&mut home, &Profile { autoconnect: false, metered: 1, ipv4: Ipv4::Auto });
        assert_eq!(profile(&home), Profile { autoconnect: false, metered: 1, ipv4: Ipv4::Auto });
        assert_eq!(home["ipv4"], untouched["ipv4"], "the addresses were not changed: a name server set elsewhere stays");
        assert_eq!(home["802-11-wireless-security"], untouched["802-11-wireless-security"], "the password goes back with the rest");

        let fixed = manual(" 192.168.1.50 ", 24, "192.168.1.1", "1.1.1.1, 8.8.8.8").unwrap();
        apply(&mut home, &Profile { autoconnect: false, metered: 1, ipv4: fixed.clone() });
        assert_eq!(profile(&home).ipv4, fixed);
        assert_eq!(bus::get::<Vec<u32>>(&home["ipv4"], "dns").unwrap()[0].to_ne_bytes(), [1, 1, 1, 1], "network byte order");

        apply(&mut home, &Profile { autoconnect: false, metered: 1, ipv4: Ipv4::Auto });
        assert_eq!(profile(&home).ipv4, Ipv4::Auto);
        assert_eq!(home["ipv4"].len(), 1, "the manual address, gateway and name servers go with the method");
    }

    #[test]
    fn other_methods_are_left() {
        let mut shared = saved(&[("ipv4", &[("method", Value::from("shared"))])]);
        assert_eq!(profile(&shared).ipv4, Ipv4::Other("shared".into()));
        let untouched = shared["ipv4"].clone();
        apply(&mut shared, &Profile { autoconnect: false, metered: 0, ipv4: Ipv4::Other("shared".into()) });
        assert_eq!(shared["ipv4"], untouched);
        assert!(!profile(&shared).autoconnect);
    }

    #[test]
    fn typed_addresses() {
        assert_eq!(manual("10.0.0.2", 8, "", ""), Ok(Ipv4::Manual { address: Ipv4Addr::new(10, 0, 0, 2), prefix: 8, gateway: None, dns: vec![] }));
        assert_eq!(manual("10.0.0", 8, "", ""), Err(Bad::Address));
        assert_eq!(manual("10.0.0.2", 8, "gw", ""), Err(Bad::Gateway));
        assert_eq!(manual("10.0.0.2", 8, "", "1.1.1.1 x"), Err(Bad::Dns));
    }

    #[test]
    fn signal_icons() {
        assert_eq!(signal_icon(100), "network-wireless-signal-excellent-symbolic");
        assert_eq!(signal_icon(60), "network-wireless-signal-good-symbolic");
        assert_eq!(signal_icon(40), "network-wireless-signal-ok-symbolic");
        assert_eq!(signal_icon(10), "network-wireless-signal-weak-symbolic");
        assert_eq!(signal_icon(0), "network-wireless-signal-none-symbolic");
    }

}
