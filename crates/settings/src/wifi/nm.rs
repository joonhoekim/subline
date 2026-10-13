//! What NetworkManager says about Wi-Fi: the device, the access points and the saved
//! connections, made into one network per name.

use std::collections::HashMap;

use zbus::{
    Connection,
    zvariant::{OwnedObjectPath, OwnedValue},
};

use super::{AP, CONNECTION, DEVICE, NM, NM_PATH, SETTINGS, SETTINGS_PATH, WIRELESS};
use crate::bus;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Security {
    Open,
    Owe,
    Wep,
    Psk,
    Sae,
    Enterprise,
}

/// From an access point's Flags, WpaFlags and RsnFlags (NM80211ApFlags, NM80211ApSecurityFlags).
pub fn security(flags: u32, wpa: u32, rsn: u32) -> Security {
    const PRIVACY: u32 = 0x1;
    const PSK: u32 = 0x100;
    const EAP: u32 = 0x200;
    const SAE: u32 = 0x400;
    const OWE: u32 = 0x800;
    const EAP_SUITE_B: u32 = 0x2000;
    let all = wpa | rsn;
    if all & (EAP | EAP_SUITE_B) != 0 {
        Security::Enterprise
    } else if all & PSK != 0 {
        Security::Psk
    } else if all & SAE != 0 {
        Security::Sae
    } else if all & OWE != 0 {
        Security::Owe
    } else if flags & PRIVACY != 0 {
        Security::Wep
    } else {
        Security::Open
    }
}

pub fn signal_icon(strength: u8) -> &'static str {
    match strength {
        81.. => "network-wireless-signal-excellent-symbolic",
        56..=80 => "network-wireless-signal-good-symbolic",
        31..=55 => "network-wireless-signal-ok-symbolic",
        6..=30 => "network-wireless-signal-weak-symbolic",
        _ => "network-wireless-signal-none-symbolic",
    }
}

pub fn password_fits(security: Security, text: &str) -> bool {
    match security {
        Security::Psk => (8..=63).contains(&text.len()) || (text.len() == 64 && text.chars().all(|c| c.is_ascii_hexdigit())),
        _ => !text.is_empty(),
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Ap {
    pub path: String,
    pub ssid: Vec<u8>,
    pub strength: u8,
    pub security: Security,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Network {
    pub ssid: Vec<u8>,
    pub name: String,
    pub strength: u8,
    pub security: Security,
    /// The strongest access point with this SSID.
    pub ap: String,
    /// The saved connection for this SSID.
    pub saved: Option<String>,
}

impl Network {
    pub fn key(&self) -> String {
        self.ssid.iter().map(|b| format!("{b:02x}")).collect()
    }
}

/// One network per SSID, from its strongest access point, strongest first. Hidden ones (no
/// SSID) are left out.
pub fn networks(aps: &[Ap], saved: &HashMap<Vec<u8>, String>) -> Vec<Network> {
    let mut best: HashMap<&[u8], &Ap> = HashMap::new();
    for ap in aps.iter().filter(|a| !a.ssid.is_empty()) {
        let slot = best.entry(&ap.ssid).or_insert(ap);
        if ap.strength > slot.strength {
            *slot = ap;
        }
    }
    let mut list: Vec<Network> = best
        .into_values()
        .map(|ap| Network {
            ssid: ap.ssid.clone(),
            name: String::from_utf8_lossy(&ap.ssid).into_owned(),
            strength: ap.strength,
            security: ap.security,
            ap: ap.path.clone(),
            saved: saved.get(&ap.ssid).cloned(),
        })
        .collect();
    list.sort_by(|a, b| b.strength.cmp(&a.strength).then(a.name.cmp(&b.name)));
    list
}

#[derive(Default)]
pub struct Snapshot {
    pub enabled: bool,
    pub hardware: bool,
    pub device: Option<String>,
    /// NMDeviceState: 100 activated, 40–90 on the way.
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
        let props = bus::props(bus, NM, &path, DEVICE).await?;
        if bus::get::<u32>(&props, "DeviceType") == Some(2) {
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

    fn ap(path: &str, ssid: &str, strength: u8) -> Ap {
        Ap { path: path.to_owned(), ssid: ssid.as_bytes().to_vec(), strength, security: Security::Psk }
    }

    #[test]
    fn one_network_per_ssid_strongest_first() {
        let aps = [ap("/1", "집", 40), ap("/2", "집", 70), ap("/3", "카페", 90), ap("/4", "", 99), ap("/5", "도서관", 70)];
        let saved = HashMap::from([(b"\xec\xa7\x91".to_vec(), "/c/1".to_owned())]);
        let list = networks(&aps, &saved);
        assert_eq!(list.iter().map(|n| (n.name.as_str(), n.ap.as_str())).collect::<Vec<_>>(), [("카페", "/3"), ("도서관", "/5"), ("집", "/2")]);
        assert_eq!(list[2].saved.as_deref(), Some("/c/1"));
        assert_eq!(list[0].saved, None);
    }

    #[test]
    fn security_from_flags() {
        assert_eq!(security(0, 0, 0), Security::Open);
        assert_eq!(security(1, 0, 0), Security::Wep);
        assert_eq!(security(1, 0x188, 0x188), Security::Psk);
        assert_eq!(security(1, 0, 0x588), Security::Psk);
        assert_eq!(security(1, 0, 0x488), Security::Sae);
        assert_eq!(security(1, 0, 0x288), Security::Enterprise);
        assert_eq!(security(0, 0, 0x888), Security::Owe);
    }

    #[test]
    fn signal_icons() {
        assert_eq!(signal_icon(100), "network-wireless-signal-excellent-symbolic");
        assert_eq!(signal_icon(60), "network-wireless-signal-good-symbolic");
        assert_eq!(signal_icon(40), "network-wireless-signal-ok-symbolic");
        assert_eq!(signal_icon(10), "network-wireless-signal-weak-symbolic");
        assert_eq!(signal_icon(0), "network-wireless-signal-none-symbolic");
    }

    #[test]
    fn passwords() {
        assert!(!password_fits(Security::Psk, "short"));
        assert!(password_fits(Security::Psk, "longenough"));
        assert!(password_fits(Security::Psk, &"a".repeat(64)));
        assert!(!password_fits(Security::Psk, &"g".repeat(64)));
        assert!(password_fits(Security::Sae, "x"));
    }
}
