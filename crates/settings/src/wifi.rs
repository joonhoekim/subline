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
use subline_i18n::tr;
use zbus::zvariant::{ObjectPath, OwnedObjectPath, Value};

use crate::{
    bus,
    pages::PageCtx,
    system::{self, System, SystemPage},
    ui::{Row, Rows},
    widgets,
};

mod nm;

use nm::*;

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
    sys: System,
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
}

pub fn page(ctx: &mut PageCtx) -> adw::PreferencesPage {
    system::page(ctx.ui, build)
}

fn build(sys: System) -> Rc<Page> {
    let page = &sys.page;
    let top = adw::PreferencesGroup::new();
    let power = adw::SwitchRow::new();
    power.set_title("Wi-Fi");
    top.add(&power);
    page.add(&top);
    let current = Rows::new(&tr!("wifi-current"), &tr!("wifi-current-empty"));
    let others = Rows::new(&tr!("wifi-others"), &tr!("wifi-searching"));
    others.group.set_description(Some(&tr!("wifi-others-about")));
    page.add(&current.group);
    page.add(&others.group);

    let this = Rc::new(Page {
        sys,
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
    });
    {
        let weak = Rc::downgrade(&this);
        this.power.connect_active_notify(move |row| {
            if let Some(this) = weak.upgrade() {
                this.set_enabled(row.is_active());
            }
        });
    }
    this
}

impl SystemPage for Page {
    const SENDERS: &'static [&'static str] = &[NM];
    const DELAY: Duration = Duration::from_millis(800);
    const EVERY: Option<Duration> = Some(SCAN_EVERY);

    fn system(&self) -> &System {
        &self.sys
    }

    async fn refresh(self: Rc<Self>) {
        let snap = match read(&self.sys.bus).await {
            Ok(snap) => snap,
            Err(err) => {
                eprintln!("subline-settings: NetworkManager: {err}");
                Snapshot::default()
            }
        };
        self.render(snap);
    }
}

impl Page {
    fn render(self: &Rc<Self>, snap: Snapshot) {
        self.enabled.set(snap.enabled);
        self.state.set(snap.state);
        self.device.replace(snap.device.clone());
        if self.power.is_active() != snap.enabled {
            self.power.set_active(snap.enabled);
        }
        self.power.set_sensitive(snap.device.is_some() && snap.hardware);
        self.power.set_subtitle(&match (snap.device.is_some(), snap.hardware) {
            (false, _) => tr!("wifi-no-device"),
            (true, false) => tr!("wifi-hardware-off"),
            _ => String::new(),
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
        self.render_rows(&current, &others);

        if on && self.scanned.get().is_none_or(|t| t.elapsed() >= SCAN_EVERY) {
            self.scanned.set(Some(Instant::now()));
            let (bus, device) = (self.sys.bus.clone(), snap.device.clone().unwrap_or_default());
            glib::spawn_future_local(async move {
                if let Ok(p) = bus::proxy(&bus, NM, &device, WIRELESS).await {
                    let _ = p.call_method("RequestScan", &(HashMap::<&str, Value>::new(),)).await;
                }
            });
        }
    }

    fn render_rows(self: &Rc<Self>, current: &[String], others: &[String]) {
        let make = |key: &str| {
            let row = adw::ActionRow::new();
            row.set_use_markup(false);
            let signal = gtk::Image::new();
            row.add_prefix(&signal);
            let lock = gtk::Image::from_icon_name("channel-secure-symbolic");
            lock.add_css_class("dim-label");
            row.add_suffix(&lock);
            let forget = widgets::icon_button("user-trash-symbolic", &tr!("wifi-forget"));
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
            row.set_subtitle(&if self.busy.borrow().contains(key) || (is_current && (40..100).contains(&state)) {
                tr!("wifi-connecting")
            } else if is_current && state == 100 {
                tr!("wifi-connected")
            } else if n.saved.is_some() {
                tr!("wifi-saved")
            } else {
                String::new()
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
            if let Err(err) = bus::set(&this.sys.bus, NM, NM_PATH, NM, "WirelessEnabled", on).await {
                this.sys.ui.report(&if on { tr!("wifi-on-failed") } else { tr!("wifi-off-failed") }, bus::error_name(&err));
            }
            this.sys.kick();
        });
    }

    fn tap(self: &Rc<Self>, key: &str) {
        let Some(net) = self.networks.borrow().get(key).cloned() else { return };
        let Some(device) = self.device.borrow().clone() else { return };
        if self.busy.borrow().contains(key) {
            return;
        }
        if net.saved.is_none() && matches!(net.security, Security::Wep | Security::Enterprise) {
            self.sys.ui.toast(&tr!("wifi-unsupported", name = net.name.as_str()));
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
            this.sys.kick();
            this.activate(&net, &device, password).await;
            this.busy.borrow_mut().remove(&key);
            this.sys.kick();
        });
    }

    async fn password(&self, net: &Network) -> Option<String> {
        let dialog = self.sys.ui.dialog(&net.name, &tr!("wifi-password"));
        let entry = gtk::PasswordEntry::new();
        entry.set_show_peek_icon(true);
        entry.set_activates_default(true);
        dialog.set_extra_child(Some(&entry));
        dialog.add_responses(&[("cancel", &tr!("ui-cancel")), ("ok", &tr!("wifi-connect"))]);
        dialog.set_response_appearance("ok", adw::ResponseAppearance::Suggested);
        dialog.set_default_response(Some("ok"));
        dialog.set_close_response("cancel");
        dialog.set_response_enabled("ok", false);
        {
            let (d, security) = (dialog.clone(), net.security);
            entry.connect_changed(move |e| d.set_response_enabled("ok", password_fits(security, &e.text())));
        }
        entry.grab_focus();
        (dialog.choose_future(Some(&self.sys.ui.window)).await == "ok").then(|| entry.text().to_string())
    }

    /// Activates the saved connection, or adds one; then follows the activation to its end. A
    /// connection added here that fails is removed again, so the next try asks anew.
    async fn activate(&self, net: &Network, device: &str, password: Option<String>) {
        let waiting = self.sys.ui.toast(&tr!("wifi-connecting-to", name = net.name.as_str()));
        let (Ok(device), Ok(ap)) = (ObjectPath::try_from(device), ObjectPath::try_from(net.ap.as_str())) else { return };
        let started: zbus::Result<(OwnedObjectPath, Option<OwnedObjectPath>)> = async {
            let nm = bus::proxy(&self.sys.bus, NM, NM_PATH, NM).await?;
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
            self.sys.ui.toast(&tr!("wifi-connected-to", name = net.name.as_str()));
            return;
        }
        self.sys.ui.toast(&if password.is_some() { tr!("wifi-connect-failed-password", name = net.name.as_str()) } else { tr!("wifi-connect-failed", name = net.name.as_str()) });
        if let Ok((_, Some(added))) = started
            && let Ok(p) = bus::proxy(&self.sys.bus, NM, &added, CONNECTION).await
        {
            let _ = p.call_method("Delete", &()).await;
        }
    }

    /// Waits for an active connection to be up (true) or gone (false), two minutes at most.
    async fn follow(&self, active: &str) -> bool {
        for _ in 0..240 {
            match bus::props(&self.sys.bus, NM, active, ACTIVE).await.ok().and_then(|p| bus::get::<u32>(&p, "State")) {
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
            let body = if is_current { tr!("wifi-forget-current") } else { tr!("wifi-forget-body") };
            if !this.sys.ui.confirm(&tr!("wifi-forget-heading", name = net.name.as_str()), &body, &tr!("wifi-forget")).await {
                return;
            }
            let result = match bus::proxy(&this.sys.bus, NM, &saved, CONNECTION).await {
                Ok(p) => p.call_method("Delete", &()).await.map(|_| ()),
                Err(e) => Err(e),
            };
            if let Err(err) = result {
                this.sys.ui.toast(&tr!("wifi-forget-failed", name = net.name.as_str(), why = bus::error_name(&err)));
            }
            this.sys.kick();
        });
    }
}

