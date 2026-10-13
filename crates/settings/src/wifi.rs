//! Wi-Fi: the radio, the network in use, and the networks around, from NetworkManager on
//! the system bus.

use std::{
    cell::{Cell, RefCell},
    collections::{HashMap, HashSet},
    rc::Rc,
    time::{Duration, Instant},
};

use adw::prelude::*;
use gtk::glib;
use zbus::{
    Connection,
    zvariant::{ObjectPath, OwnedObjectPath, OwnedValue, Value},
};

use crate::{
    bus::{self, Kick},
    ui::{Row, Rows, Ui},
};

const NM: &str = "org.freedesktop.NetworkManager";
const NM_PATH: &str = "/org/freedesktop/NetworkManager";
const DEVICE: &str = "org.freedesktop.NetworkManager.Device";
const WIRELESS: &str = "org.freedesktop.NetworkManager.Device.Wireless";
const AP: &str = "org.freedesktop.NetworkManager.AccessPoint";
const SETTINGS_PATH: &str = "/org/freedesktop/NetworkManager/Settings";
const SETTINGS: &str = "org.freedesktop.NetworkManager.Settings";
const CONNECTION: &str = "org.freedesktop.NetworkManager.Settings.Connection";
const ACTIVE: &str = "org.freedesktop.NetworkManager.Connection.Active";
const SCAN_EVERY: Duration = Duration::from_secs(20);

#[derive(Clone, Copy, Debug, PartialEq)]
enum Security {
    Open,
    Owe,
    Wep,
    Psk,
    Sae,
    Enterprise,
}

/// From an access point's Flags, WpaFlags and RsnFlags (NM80211ApFlags, NM80211ApSecurityFlags).
fn security(flags: u32, wpa: u32, rsn: u32) -> Security {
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

fn signal_icon(strength: u8) -> &'static str {
    match strength {
        81.. => "network-wireless-signal-excellent-symbolic",
        56..=80 => "network-wireless-signal-good-symbolic",
        31..=55 => "network-wireless-signal-ok-symbolic",
        6..=30 => "network-wireless-signal-weak-symbolic",
        _ => "network-wireless-signal-none-symbolic",
    }
}

fn password_fits(security: Security, text: &str) -> bool {
    match security {
        Security::Psk => (8..=63).contains(&text.len()) || (text.len() == 64 && text.chars().all(|c| c.is_ascii_hexdigit())),
        _ => !text.is_empty(),
    }
}

#[derive(Clone, Debug, PartialEq)]
struct Ap {
    path: String,
    ssid: Vec<u8>,
    strength: u8,
    security: Security,
}

#[derive(Clone, Debug, PartialEq)]
struct Network {
    ssid: Vec<u8>,
    name: String,
    strength: u8,
    security: Security,
    /// The strongest access point with this SSID.
    ap: String,
    /// The saved connection for this SSID.
    saved: Option<String>,
}

impl Network {
    fn key(&self) -> String {
        self.ssid.iter().map(|b| format!("{b:02x}")).collect()
    }
}

/// One network per SSID, from its strongest access point, strongest first. Hidden ones (no
/// SSID) are left out.
fn networks(aps: &[Ap], saved: &HashMap<Vec<u8>, String>) -> Vec<Network> {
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
struct Snapshot {
    enabled: bool,
    hardware: bool,
    device: Option<String>,
    /// NMDeviceState: 100 activated, 40–90 on the way.
    state: u32,
    active_ap: Option<String>,
    aps: Vec<Ap>,
    saved: HashMap<Vec<u8>, String>,
}

async fn read(bus: &Connection) -> zbus::Result<Snapshot> {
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

struct NetRow {
    row: adw::ActionRow,
    signal: gtk::Image,
    lock: gtk::Image,
    forget: gtk::Button,
}

impl Row for NetRow {
    fn row(&self) -> &adw::ActionRow {
        &self.row
    }
}

struct Page {
    ui: Ui,
    bus: Connection,
    power: adw::SwitchRow,
    current: Rows<NetRow>,
    others: Rows<NetRow>,
    device: RefCell<Option<String>>,
    enabled: Cell<bool>,
    state: Cell<u32>,
    current_key: RefCell<Option<String>>,
    networks: RefCell<HashMap<String, Network>>,
    busy: RefCell<HashSet<String>>,
    scanned: Cell<Option<Instant>>,
    kick: RefCell<Option<Kick>>,
}

pub fn page(ui: &Ui) -> adw::PreferencesPage {
    let page = adw::PreferencesPage::new();
    let Some(bus) = ui.bus.clone() else {
        let group = adw::PreferencesGroup::new();
        let row = adw::ActionRow::new();
        row.set_title("시스템 버스에 닿지 못했다");
        group.add(&row);
        page.add(&group);
        return page;
    };
    let top = adw::PreferencesGroup::new();
    let power = adw::SwitchRow::new();
    power.set_title("Wi-Fi");
    top.add(&power);
    page.add(&top);
    let current = Rows::new("지금 연결", "연결된 네트워크가 없다");
    let others = Rows::new("다른 네트워크", "찾는 중…");
    others.group.set_description(Some("저장된 네트워크는 탭하면 바로 연결하고, 처음 보는 네트워크는 비밀번호를 묻는다."));
    page.add(&current.group);
    page.add(&others.group);

    let this = Rc::new(Page {
        ui: ui.clone(),
        bus: bus.clone(),
        power,
        current,
        others,
        device: RefCell::default(),
        enabled: Cell::new(false),
        state: Cell::new(0),
        current_key: RefCell::default(),
        networks: RefCell::default(),
        busy: RefCell::default(),
        scanned: Cell::new(None),
        kick: RefCell::default(),
    });
    {
        let me = this.clone();
        this.power.connect_active_notify(move |row| me.set_enabled(row.is_active()));
    }
    let kick = {
        let this = this.clone();
        bus::watch(&bus, &[NM], &page, Duration::from_millis(800), move || {
            let this = this.clone();
            async move { this.refresh().await }
        })
    };
    {
        let (kick, page) = (kick.clone(), page.clone());
        glib::timeout_add_local(SCAN_EVERY, move || {
            if page.is_mapped() {
                kick.kick();
            }
            glib::ControlFlow::Continue
        });
    }
    this.kick.replace(Some(kick));
    page
}

impl Page {
    fn kick(&self) {
        if let Some(k) = &*self.kick.borrow() {
            k.kick();
        }
    }

    async fn refresh(self: &Rc<Self>) {
        let snap = match read(&self.bus).await {
            Ok(snap) => snap,
            Err(err) => {
                eprintln!("subline-settings: NetworkManager: {err}");
                Snapshot::default()
            }
        };
        self.enabled.set(snap.enabled);
        self.state.set(snap.state);
        self.device.replace(snap.device.clone());
        if self.power.is_active() != snap.enabled {
            self.power.set_active(snap.enabled);
        }
        self.power.set_sensitive(snap.device.is_some() && snap.hardware);
        self.power.set_subtitle(match (snap.device.is_some(), snap.hardware) {
            (false, _) => "무선 장치가 없다",
            (true, false) => "하드웨어 스위치가 꺼져 있다",
            _ => "",
        });
        let on = snap.enabled && snap.device.is_some();
        self.current.group.set_visible(on);
        self.others.group.set_visible(on);

        let list = networks(&snap.aps, &snap.saved);
        let active_ssid = snap.active_ap.as_ref().and_then(|p| snap.aps.iter().find(|a| &a.path == p)).map(|a| a.ssid.clone());
        let current: Vec<String> = list.iter().filter(|n| Some(&n.ssid) == active_ssid.as_ref()).map(Network::key).collect();
        let others: Vec<String> = list.iter().filter(|n| Some(&n.ssid) != active_ssid.as_ref()).map(Network::key).collect();
        self.current_key.replace(current.first().cloned());
        self.networks.replace(list.into_iter().map(|n| (n.key(), n)).collect());
        self.show(&current, &others);

        if on && self.scanned.get().is_none_or(|t| t.elapsed() >= SCAN_EVERY) {
            self.scanned.set(Some(Instant::now()));
            let (bus, device) = (self.bus.clone(), snap.device.clone().unwrap_or_default());
            glib::spawn_future_local(async move {
                if let Ok(p) = bus::proxy(&bus, NM, &device, WIRELESS).await {
                    let _ = p.call_method("RequestScan", &(HashMap::<&str, Value>::new(),)).await;
                }
            });
        }
    }

    fn show(self: &Rc<Self>, current: &[String], others: &[String]) {
        let make = |key: &str| {
            let row = adw::ActionRow::new();
            row.set_use_markup(false);
            let signal = gtk::Image::new();
            row.add_prefix(&signal);
            let lock = gtk::Image::from_icon_name("channel-secure-symbolic");
            lock.add_css_class("dim-label");
            row.add_suffix(&lock);
            let forget = gtk::Button::from_icon_name("user-trash-symbolic");
            forget.set_valign(gtk::Align::Center);
            forget.set_size_request(48, 48);
            forget.add_css_class("flat");
            forget.set_tooltip_text(Some("지우기"));
            {
                let (this, key) = (self.clone(), key.to_owned());
                forget.connect_clicked(move |_| this.forget(&key));
            }
            row.add_suffix(&forget);
            let (this, key) = (self.clone(), key.to_owned());
            row.connect_activated(move |_| this.tap(&key));
            NetRow { row, signal, lock, forget }
        };
        let update = |key: &str, r: &NetRow| {
            let row = &r.row;
            let networks = self.networks.borrow();
            let Some(n) = networks.get(key) else { return };
            let is_current = self.current_key.borrow().as_deref() == Some(key);
            row.set_title(&n.name);
            let state = self.state.get();
            row.set_subtitle(if self.busy.borrow().contains(key) || (is_current && (40..100).contains(&state)) {
                "연결하는 중…"
            } else if is_current && state == 100 {
                "연결됨"
            } else if n.saved.is_some() {
                "저장됨"
            } else {
                ""
            });
            row.set_activatable(!is_current);
            r.signal.set_icon_name(Some(signal_icon(n.strength)));
            r.lock.set_visible(!matches!(n.security, Security::Open | Security::Owe));
            r.forget.set_visible(n.saved.is_some());
        };
        self.current.show(current, make, update);
        self.others.show(others, make, update);
    }

    fn set_enabled(self: &Rc<Self>, on: bool) {
        if self.enabled.get() == on {
            return;
        }
        let this = self.clone();
        glib::spawn_future_local(async move {
            if let Err(err) = bus::set(&this.bus, NM, NM_PATH, NM, "WirelessEnabled", on).await {
                this.ui.toast(&format!("Wi-Fi를 {} 못했다: {}", if on { "켜지" } else { "끄지" }, bus::error_name(&err)));
            }
            this.kick();
        });
    }

    fn tap(self: &Rc<Self>, key: &str) {
        let Some(net) = self.networks.borrow().get(key).cloned() else { return };
        let Some(device) = self.device.borrow().clone() else { return };
        if self.busy.borrow().contains(key) {
            return;
        }
        if net.saved.is_none() && matches!(net.security, Security::Wep | Security::Enterprise) {
            self.ui.toast(&format!("{}: 이 보안 방식은 아직 지원하지 않는다", net.name));
            return;
        }
        let (this, key) = (self.clone(), key.to_owned());
        glib::spawn_future_local(async move {
            let password = match (net.saved.is_some(), net.security) {
                (false, Security::Psk | Security::Sae) => match this.password(&net).await {
                    Some(p) => Some(p),
                    None => return,
                },
                _ => None,
            };
            this.busy.borrow_mut().insert(key.clone());
            this.kick();
            this.activate(&net, &device, password).await;
            this.busy.borrow_mut().remove(&key);
            this.kick();
        });
    }

    async fn password(&self, net: &Network) -> Option<String> {
        let dialog = self.ui.dialog(&net.name, "비밀번호를 입력한다.");
        let entry = gtk::PasswordEntry::new();
        entry.set_show_peek_icon(true);
        entry.set_activates_default(true);
        dialog.set_extra_child(Some(&entry));
        dialog.add_responses(&[("cancel", "취소"), ("ok", "연결")]);
        dialog.set_response_appearance("ok", adw::ResponseAppearance::Suggested);
        dialog.set_default_response(Some("ok"));
        dialog.set_close_response("cancel");
        dialog.set_response_enabled("ok", false);
        {
            let (d, security) = (dialog.clone(), net.security);
            entry.connect_changed(move |e| d.set_response_enabled("ok", password_fits(security, &e.text())));
        }
        entry.grab_focus();
        (dialog.choose_future(Some(&self.ui.window)).await == "ok").then(|| entry.text().to_string())
    }

    /// Activates the saved connection, or adds one; then follows the activation to its end. A
    /// connection added here that fails is removed again, so the next try asks anew.
    async fn activate(&self, net: &Network, device: &str, password: Option<String>) {
        let waiting = self.ui.toast(&format!("{}에 연결하는 중…", net.name));
        let (Ok(device), Ok(ap)) = (ObjectPath::try_from(device), ObjectPath::try_from(net.ap.as_str())) else { return };
        let started: zbus::Result<(OwnedObjectPath, Option<OwnedObjectPath>)> = async {
            let nm = bus::proxy(&self.bus, NM, NM_PATH, NM).await?;
            if let Some(saved) = &net.saved {
                let active: OwnedObjectPath = nm.call("ActivateConnection", &(ObjectPath::try_from(saved.as_str())?, &device, &ap)).await?;
                return Ok((active, None));
            }
            let mut settings: HashMap<&str, HashMap<&str, Value>> = HashMap::new();
            settings.insert("connection", HashMap::from([("type", Value::from("802-11-wireless")), ("id", Value::from(net.name.as_str()))]));
            settings.insert("802-11-wireless", HashMap::from([("ssid", Value::from(net.ssid.clone())), ("mode", Value::from("infrastructure"))]));
            let key_mgmt = match net.security {
                Security::Psk => Some("wpa-psk"),
                Security::Sae => Some("sae"),
                Security::Owe => Some("owe"),
                _ => None,
            };
            if let Some(key_mgmt) = key_mgmt {
                let mut security = HashMap::from([("key-mgmt", Value::from(key_mgmt))]);
                if let Some(p) = &password {
                    security.insert("psk", Value::from(p.as_str()));
                }
                settings.insert("802-11-wireless-security", security);
            }
            let (added, active): (OwnedObjectPath, OwnedObjectPath) = nm.call("AddAndActivateConnection", &(settings, &device, &ap)).await?;
            Ok((active, Some(added)))
        }
        .await;
        let ok = match &started {
            Ok((active, _)) => self.follow(active).await,
            Err(err) => {
                eprintln!("subline-settings: activate {}: {err}", net.name);
                false
            }
        };
        waiting.dismiss();
        if ok {
            self.ui.toast(&format!("{}에 연결했다", net.name));
            return;
        }
        self.ui.toast(&format!("{}에 연결하지 못했다{}", net.name, if password.is_some() { ". 비밀번호를 확인한다" } else { "" }));
        if let Ok((_, Some(added))) = started
            && let Ok(p) = bus::proxy(&self.bus, NM, &added, CONNECTION).await
        {
            let _ = p.call_method("Delete", &()).await;
        }
    }

    /// Waits for an active connection to be up (true) or gone (false), two minutes at most.
    async fn follow(&self, active: &str) -> bool {
        for _ in 0..240 {
            match bus::props(&self.bus, NM, active, ACTIVE).await.ok().and_then(|p| bus::get::<u32>(&p, "State")) {
                Some(2) => return true,
                Some(3 | 4) | None => return false,
                _ => glib::timeout_future(Duration::from_millis(500)).await,
            }
        }
        false
    }

    fn forget(self: &Rc<Self>, key: &str) {
        let Some(net) = self.networks.borrow().get(key).cloned() else { return };
        let Some(saved) = net.saved.clone() else { return };
        let is_current = self.current_key.borrow().as_deref() == Some(key);
        let this = self.clone();
        glib::spawn_future_local(async move {
            let body = if is_current { "저장된 비밀번호를 지우고 지금 연결을 끊는다." } else { "저장된 비밀번호를 지운다. 다시 연결하려면 비밀번호를 다시 입력해야 한다." };
            if !this.ui.confirm(&format!("{} 지우기", net.name), body, "지우기").await {
                return;
            }
            let result = match bus::proxy(&this.bus, NM, &saved, CONNECTION).await {
                Ok(p) => p.call_method("Delete", &()).await.map(|_| ()),
                Err(e) => Err(e),
            };
            if let Err(err) = result {
                this.ui.toast(&format!("{}: 지우지 못했다 ({})", net.name, bus::error_name(&err)));
            }
            this.kick();
        });
    }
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
