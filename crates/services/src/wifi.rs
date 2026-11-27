//! Wi-Fi as NetworkManager tells it: access points made into one network per name, their
//! security, and what a password must be.

use std::collections::HashMap;

use crate::radio::Phase;

/// NMDeviceState: not usable yet (the radio off, or still coming up).
pub(crate) const DEVICE_UNAVAILABLE: u32 = 20;
pub const DEVICE_ACTIVATED: u32 = 100;
/// NMActiveConnectionState.
pub const ACTIVE_ACTIVATED: u32 = 2;

/// NMDeviceState from PREPARE up to ACTIVATED.
pub fn device_connecting(state: u32) -> bool {
    (40..DEVICE_ACTIVATED).contains(&state)
}

/// NMActiveConnectionState DEACTIVATING or DEACTIVATED.
pub(crate) fn active_gone(state: u32) -> bool {
    matches!(state, 3 | 4)
}

/// Where Wi-Fi switched to `on` is, from NetworkManager's WirelessEnabled and the state of the
/// Wi-Fi device if there is one. An unmanaged device (below UNAVAILABLE) is left alone.
pub fn phase(on: bool, enabled: bool, device: Option<u32>) -> Phase {
    match device {
        _ if enabled != on => Phase::Turning,
        None => Phase::Done,
        Some(s) if s < DEVICE_UNAVAILABLE => Phase::Done,
        Some(DEVICE_UNAVAILABLE) => {
            if on {
                Phase::Turning
            } else {
                Phase::Done
            }
        }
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
    let hex = text.chars().all(|c| c.is_ascii_hexdigit());
    match security {
        Security::Psk => (8..=63).contains(&text.len()) || (text.len() == 64 && hex),
        // A WEP key: 5 or 13 characters, or as many bytes in hex.
        Security::Wep => {
            text.is_ascii()
                && (matches!(text.len(), 5 | 13) || (matches!(text.len(), 10 | 26) && hex))
        }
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
    /// It does not tell its name: named and its security picked by hand, probed for by name.
    pub hidden: bool,
}

impl Network {
    pub fn key(&self) -> String {
        self.ssid.iter().map(|b| format!("{b:02x}")).collect()
    }

    /// One that does not tell its name, as it was typed: no access point is known for it ("/",
    /// NetworkManager finds one).
    pub fn hidden(name: &str, security: Security) -> Self {
        Self {
            ssid: name.as_bytes().to_vec(),
            name: name.to_owned(),
            strength: 0,
            security,
            ap: "/".into(),
            saved: None,
            hidden: true,
        }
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
            hidden: false,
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
    /// What a network that does not tell its name is said to be, in the order offered.
    pub const PICKED: [Security; 4] = [Security::Open, Security::Psk, Security::Sae, Security::Wep];

    /// A password is asked for a new network of this kind.
    pub fn asks(self) -> bool {
        matches!(self, Security::Psk | Security::Sae | Security::Wep)
    }

    /// A new network of this kind is joined from here: not 802.1X.
    pub fn joins(self) -> bool {
        self != Security::Enterprise
    }

    /// NetworkManager's key-mgmt for a new connection; None for an open network (and 802.1X,
    /// which is not made here).
    pub(crate) fn key_mgmt(self) -> Option<&'static str> {
        match self {
            Security::Psk => Some("wpa-psk"),
            Security::Sae => Some("sae"),
            Security::Owe => Some("owe"),
            Security::Wep => Some("none"),
            Security::Open | Security::Enterprise => None,
        }
    }

    /// As it is called where it is shown or picked; an open network has no name.
    pub fn label(self) -> &'static str {
        match self {
            Security::Open => "",
            Security::Owe => "OWE",
            Security::Wep => "WEP",
            Security::Psk => "WPA2",
            Security::Sae => "WPA3",
            Security::Enterprise => "802.1X",
        }
    }
}

/// The settings of a new connection to `network`, as AddAndActivateConnection takes them.
pub fn connection(
    network: &Network,
    password: Option<&str>,
) -> HashMap<&'static str, HashMap<&'static str, zbus::zvariant::Value<'static>>> {
    use zbus::zvariant::Value;
    let mut settings = HashMap::new();
    settings.insert(
        "connection",
        HashMap::from([
            ("type", Value::from("802-11-wireless")),
            ("id", Value::from(network.name.clone())),
        ]),
    );
    let mut wireless = HashMap::from([
        ("ssid", Value::from(network.ssid.clone())),
        ("mode", Value::from("infrastructure")),
    ]);
    if network.hidden {
        wireless.insert("hidden", Value::from(true));
    }
    settings.insert("802-11-wireless", wireless);
    if let Some(key_mgmt) = network.security.key_mgmt() {
        let mut security = HashMap::from([("key-mgmt", Value::from(key_mgmt))]);
        match (network.security, password) {
            (Security::Wep, Some(p)) => {
                security.insert("wep-key0", Value::from(p.to_owned()));
                // NM_WEP_KEY_TYPE_KEY: the key itself, in characters or hex.
                security.insert("wep-key-type", Value::from(1u32));
            }
            (_, Some(p)) => {
                security.insert("psk", Value::from(p.to_owned()));
            }
            (_, None) => {}
        }
        settings.insert("802-11-wireless-security", security);
    }
    settings
}

/// The saved connection the hotspot tile starts and stops.
pub(crate) const HOTSPOT_ID: &str = "subline-hotspot";

/// A network's password as the shell carries it: never written by `Debug`.
#[derive(Clone, PartialEq, Eq)]
pub struct Passphrase(String);

impl Passphrase {
    pub fn new(text: impl Into<String>) -> Self {
        Self(text.into())
    }

    pub fn text(&self) -> &str {
        &self.0
    }
}

impl std::fmt::Debug for Passphrase {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Passphrase(…)")
    }
}

/// The hotspot's connection as AddAndActivateConnection takes it: an access point named `ssid`,
/// WPA-PSK, the band left to NetworkManager, sharing this machine's network.
pub fn hotspot(
    ssid: &str,
    password: &Passphrase,
) -> HashMap<&'static str, HashMap<&'static str, zbus::zvariant::Value<'static>>> {
    use zbus::zvariant::Value;
    HashMap::from([
        (
            "connection",
            HashMap::from([
                ("type", Value::from("802-11-wireless")),
                ("id", Value::from(HOTSPOT_ID)),
                ("autoconnect", Value::from(false)),
            ]),
        ),
        (
            "802-11-wireless",
            HashMap::from([
                ("ssid", Value::from(ssid.as_bytes().to_vec())),
                ("mode", Value::from("ap")),
            ]),
        ),
        (
            "802-11-wireless-security",
            HashMap::from([
                ("key-mgmt", Value::from("wpa-psk")),
                ("psk", Value::from(password.text().to_owned())),
            ]),
        ),
        ("ipv4", HashMap::from([("method", Value::from("shared"))])),
        ("ipv6", HashMap::from([("method", Value::from("ignore"))])),
    ])
}

/// Whether a hotspot can be made of them: a name of 1 to 32 bytes and a WPA2 password.
pub fn hotspot_fits(ssid: &str, password: &str) -> bool {
    (1..=32).contains(&ssid.trim().len()) && password_fits(Security::Psk, password)
}

/// What a hotspot is first offered as: the host's name and a random password of twelve.
pub fn hotspot_defaults() -> std::io::Result<(String, Passphrase)> {
    let ssid = std::fs::read_to_string("/proc/sys/kernel/hostname")
        .map(|h| h.trim().to_owned())
        .ok()
        .filter(|h| (1..=32).contains(&h.len()))
        .unwrap_or_else(|| "subline".into());
    let mut random = [0u8; 12];
    std::fs::File::open("/dev/urandom")
        .and_then(|mut f| std::io::Read::read_exact(&mut f, &mut random))?;
    Ok((ssid, Passphrase::new(password(&random))))
}

/// What a phone's camera joins a WPA network from: `WIFI:T:WPA;S:<ssid>;P:<password>;;`, with
/// `\`, `;`, `,`, `:` and `"` in either escaped by a backslash.
pub fn qr_text(ssid: &str, password: &Passphrase) -> String {
    let escaped = |text: &str| {
        text.chars().fold(String::new(), |mut out, c| {
            if matches!(c, '\\' | ';' | ',' | ':' | '"') {
                out.push('\\');
            }
            out.push(c);
            out
        })
    };
    format!(
        "WIFI:T:WPA;S:{};P:{};;",
        escaped(ssid),
        escaped(password.text())
    )
}

/// A password from random bytes, one character each, without the letters read for one another
/// (0 and O, 1, l and I).
pub fn password(random: &[u8]) -> String {
    const LETTERS: &[u8] = b"abcdefghijkmnopqrstuvwxyzABCDEFGHJKLMNPQRSTUVWXYZ23456789";
    random
        .iter()
        .map(|b| LETTERS[*b as usize % LETTERS.len()] as char)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_hotspot_is_a_shared_wpa_access_point() {
        let settings = hotspot("tablet", &Passphrase::new("abcdefghjkmn"));
        assert_eq!(
            settings["802-11-wireless"]["mode"],
            zbus::zvariant::Value::from("ap")
        );
        assert_eq!(
            settings["802-11-wireless"]["ssid"],
            zbus::zvariant::Value::from(b"tablet".to_vec())
        );
        assert_eq!(
            settings["ipv4"]["method"],
            zbus::zvariant::Value::from("shared")
        );
        assert_eq!(
            settings["connection"]["id"],
            zbus::zvariant::Value::from(HOTSPOT_ID)
        );
        let p = password(&[0, 255, 7, 33, 56, 57, 100, 128, 200, 13, 42, 99]);
        assert_eq!(p.len(), 12);
        assert!(
            p.chars()
                .all(|c| c.is_ascii_alphanumeric() && !"0O1lI".contains(c)),
            "{p}"
        );
    }

    #[test]
    fn a_qr_code_says_the_name_and_password_with_their_marks_escaped() {
        assert_eq!(
            qr_text("tablet", &Passphrase::new("abcdefghjkmn")),
            "WIFI:T:WPA;S:tablet;P:abcdefghjkmn;;"
        );
        assert_eq!(
            qr_text(r#"my;net: "home""#, &Passphrase::new(r"a\b,c;d")),
            r#"WIFI:T:WPA;S:my\;net\: \"home\";P:a\\b\,c\;d;;"#
        );
        assert_eq!(
            qr_text("카페 2층", &Passphrase::new("pass word")),
            "WIFI:T:WPA;S:카페 2층;P:pass word;;"
        );
    }

    #[test]
    fn a_hotspot_wants_a_name_and_eight_characters() {
        assert!(hotspot_fits("tablet", "abcdefgh"));
        assert!(!hotspot_fits("tablet", "abcdefg"));
        assert!(!hotspot_fits("  ", "abcdefgh"));
        assert!(!hotspot_fits(&"n".repeat(33), "abcdefgh"));
        assert!(!hotspot_fits("tablet", &"p".repeat(64)));
        assert!(hotspot_fits("tablet", &"p".repeat(63)));
    }

    #[test]
    fn a_passphrase_is_not_written_out() {
        assert!(!format!("{:?}", Passphrase::new("abcdefgh")).contains("abcdefgh"));
    }

    fn ap(path: &str, ssid: &str, strength: u8) -> Ap {
        Ap {
            path: path.to_owned(),
            ssid: ssid.as_bytes().to_vec(),
            strength,
            security: Security::Psk,
        }
    }

    #[test]
    fn one_network_per_ssid_strongest_first() {
        let aps = [
            ap("/1", "집", 40),
            ap("/2", "집", 70),
            ap("/3", "카페", 90),
            ap("/4", "", 99),
            ap("/5", "도서관", 70),
        ];
        let saved = HashMap::from([(b"\xec\xa7\x91".to_vec(), "/c/1".to_owned())]);
        let list = networks(&aps, &saved);
        assert_eq!(
            list.iter()
                .map(|n| (n.name.as_str(), n.ap.as_str()))
                .collect::<Vec<_>>(),
            [("카페", "/3"), ("도서관", "/5"), ("집", "/2")]
        );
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
        assert_eq!(
            list.iter().map(|n| n.name.as_str()).collect::<Vec<_>>(),
            ["b", "c", "a"]
        );
        assert!(
            Security::Psk.asks()
                && Security::Wep.asks()
                && !Security::Open.asks()
                && !Security::Enterprise.asks()
        );
        assert!(Security::Wep.joins() && !Security::Enterprise.joins());
    }

    #[test]
    fn the_phase_of_a_switch() {
        assert_eq!(
            phase(true, false, Some(20)),
            Phase::Turning,
            "not enabled yet"
        );
        assert_eq!(
            phase(true, true, Some(20)),
            Phase::Turning,
            "enabled, the device not up yet"
        );
        assert_eq!(phase(true, true, Some(30)), Phase::Looking);
        assert_eq!(phase(true, true, Some(50)), Phase::Joining);
        assert_eq!(phase(true, true, Some(100)), Phase::Done);
        assert_eq!(phase(true, true, None), Phase::Done, "no device to wait on");
        assert_eq!(phase(true, true, Some(10)), Phase::Done, "unmanaged");
        assert_eq!(
            phase(false, false, Some(110)),
            Phase::Turning,
            "deactivating"
        );
        assert_eq!(phase(false, false, Some(20)), Phase::Done);
    }

    #[test]
    fn passwords() {
        assert!(!password_fits(Security::Psk, "short"));
        assert!(password_fits(Security::Psk, "longenough"));
        assert!(password_fits(Security::Psk, &"a".repeat(64)));
        assert!(!password_fits(Security::Psk, &"g".repeat(64)));
        assert!(password_fits(Security::Sae, "x"));
        assert!(
            password_fits(Security::Wep, "abcde")
                && password_fits(Security::Wep, "0123456789")
                && password_fits(Security::Wep, &"k".repeat(13))
        );
        assert!(
            !password_fits(Security::Wep, "abcdef") && !password_fits(Security::Wep, "012345678g")
        );
    }

    #[test]
    fn a_hidden_network_is_probed_for_by_name_with_the_security_picked() {
        let str_of = |v: &zbus::zvariant::Value| String::try_from(v.try_clone().unwrap()).unwrap();
        let wpa3 = connection(&Network::hidden("숨은 망", Security::Sae), Some("secret"));
        assert_eq!(
            wpa3["802-11-wireless"]["hidden"],
            zbus::zvariant::Value::from(true)
        );
        assert_eq!(
            wpa3["802-11-wireless"]["ssid"],
            zbus::zvariant::Value::from("숨은 망".as_bytes().to_vec())
        );
        assert_eq!(
            (
                str_of(&wpa3["802-11-wireless-security"]["key-mgmt"]),
                str_of(&wpa3["802-11-wireless-security"]["psk"])
            ),
            ("sae".into(), "secret".into())
        );
        let wep = connection(&Network::hidden("old", Security::Wep), Some("abcde"));
        assert_eq!(
            (
                str_of(&wep["802-11-wireless-security"]["key-mgmt"]),
                str_of(&wep["802-11-wireless-security"]["wep-key0"])
            ),
            ("none".into(), "abcde".into())
        );
        assert!(!wep["802-11-wireless-security"].contains_key("psk"));
        let open = connection(&Network::hidden("open", Security::Open), None);
        assert!(!open.contains_key("802-11-wireless-security"));
        let seen = networks(&[ap("/1", "a", 50)], &HashMap::new());
        assert!(
            !connection(&seen[0], Some("longenough"))["802-11-wireless"].contains_key("hidden")
        );
    }
}
