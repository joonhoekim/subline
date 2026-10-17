//! What NetworkManager says about Wi-Fi: the device, the access points and the saved
//! connections, made into one network per name.

use std::collections::HashMap;

use zbus::{
    Connection,
    zvariant::{OwnedObjectPath, OwnedValue},
};

pub use subline_services::{radio::Phase, wifi::*};

use super::{AP, CONNECTION, DEVICE, NM, NM_PATH, SETTINGS, SETTINGS_PATH, WIRELESS};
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn signal_icons() {
        assert_eq!(signal_icon(100), "network-wireless-signal-excellent-symbolic");
        assert_eq!(signal_icon(60), "network-wireless-signal-good-symbolic");
        assert_eq!(signal_icon(40), "network-wireless-signal-ok-symbolic");
        assert_eq!(signal_icon(10), "network-wireless-signal-weak-symbolic");
        assert_eq!(signal_icon(0), "network-wireless-signal-none-symbolic");
    }

}
