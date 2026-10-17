//! Wi-Fi as NetworkManager tells it: access points made into one network per name, their
//! security, and what a password must be.

use std::collections::HashMap;

use crate::radio::Phase;

/// NMDeviceState: not usable yet (the radio off, or still coming up).
pub const DEVICE_UNAVAILABLE: u32 = 20;
pub const DEVICE_ACTIVATED: u32 = 100;
/// NMActiveConnectionState.
pub const ACTIVE_ACTIVATED: u32 = 2;

/// NMDeviceState from PREPARE up to ACTIVATED.
pub fn device_connecting(state: u32) -> bool {
    (40..DEVICE_ACTIVATED).contains(&state)
}

/// NMActiveConnectionState DEACTIVATING or DEACTIVATED.
pub fn active_gone(state: u32) -> bool {
    matches!(state, 3 | 4)
}

/// Where Wi-Fi switched to `on` is, from NetworkManager's WirelessEnabled and the state of the
/// Wi-Fi device if there is one. An unmanaged device (below UNAVAILABLE) is left alone.
pub fn phase(on: bool, enabled: bool, device: Option<u32>) -> Phase {
    match device {
        _ if enabled != on => Phase::Turning,
        None => Phase::Done,
        Some(s) if s < DEVICE_UNAVAILABLE => Phase::Done,
        Some(DEVICE_UNAVAILABLE) => if on { Phase::Turning } else { Phase::Done },
        Some(_) if !on => Phase::Turning,
        Some(DEVICE_ACTIVATED) => Phase::Done,
        Some(s) if device_connecting(s) => Phase::Joining,
        Some(_) => Phase::Looking,
    }
}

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


/// The connected network first, then the saved ones, then the rest, as `networks` had them.
pub fn ordered(mut list: Vec<Network>, active: Option<&[u8]>) -> Vec<Network> {
    list.sort_by_key(|n| (Some(n.ssid.as_slice()) != active, n.saved.is_none()));
    list
}

impl Security {
    /// A password is asked for a new network of this kind.
    pub fn asks(self) -> bool {
        matches!(self, Security::Psk | Security::Sae)
    }

    /// A new network of this kind is joined from here: not WEP, nor 802.1X.
    pub fn joins(self) -> bool {
        !matches!(self, Security::Wep | Security::Enterprise)
    }

    /// NetworkManager's key-mgmt for a new connection; None for an open network (and the kinds
    /// it is not made here for).
    pub fn key_mgmt(self) -> Option<&'static str> {
        match self {
            Security::Psk => Some("wpa-psk"),
            Security::Sae => Some("sae"),
            Security::Owe => Some("owe"),
            Security::Open | Security::Wep | Security::Enterprise => None,
        }
    }
}

/// The settings of a new connection to `network`, as AddAndActivateConnection takes them.
pub fn connection(network: &Network, password: Option<&str>) -> HashMap<&'static str, HashMap<&'static str, zbus::zvariant::Value<'static>>> {
    use zbus::zvariant::Value;
    let mut settings = HashMap::new();
    settings.insert("connection", HashMap::from([("type", Value::from("802-11-wireless")), ("id", Value::from(network.name.clone()))]));
    settings.insert("802-11-wireless", HashMap::from([("ssid", Value::from(network.ssid.clone())), ("mode", Value::from("infrastructure"))]));
    if let Some(key_mgmt) = network.security.key_mgmt() {
        let mut security = HashMap::from([("key-mgmt", Value::from(key_mgmt))]);
        if let Some(p) = password {
            security.insert("psk", Value::from(p.to_owned()));
        }
        settings.insert("802-11-wireless-security", security);
    }
    settings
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
    fn connected_then_saved_then_the_rest() {
        let aps = [ap("/1", "a", 90), ap("/2", "b", 80), ap("/3", "c", 70)];
        let saved = HashMap::from([(b"c".to_vec(), "/c/3".to_owned())]);
        let list = ordered(networks(&aps, &saved), Some(b"b"));
        assert_eq!(list.iter().map(|n| n.name.as_str()).collect::<Vec<_>>(), ["b", "c", "a"]);
        assert!(Security::Psk.asks() && !Security::Open.asks() && !Security::Enterprise.asks());
    }

    #[test]
    fn the_phase_of_a_switch() {
        assert_eq!(phase(true, false, Some(20)), Phase::Turning, "not enabled yet");
        assert_eq!(phase(true, true, Some(20)), Phase::Turning, "enabled, the device not up yet");
        assert_eq!(phase(true, true, Some(30)), Phase::Looking);
        assert_eq!(phase(true, true, Some(50)), Phase::Joining);
        assert_eq!(phase(true, true, Some(100)), Phase::Done);
        assert_eq!(phase(true, true, None), Phase::Done, "no device to wait on");
        assert_eq!(phase(true, true, Some(10)), Phase::Done, "unmanaged");
        assert_eq!(phase(false, false, Some(110)), Phase::Turning, "deactivating");
        assert_eq!(phase(false, false, Some(20)), Phase::Done);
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
