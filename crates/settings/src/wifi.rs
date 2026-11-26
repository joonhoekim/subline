//! Wi-Fi: the radio, the network in use, the networks around, and the saved ones that are not,
//! from NetworkManager on the system bus.

use std::{
    cell::{Cell, RefCell},
    collections::{HashMap, HashSet},
    rc::Rc,
    time::{Duration, Instant},
};

use adw::prelude::*;
use gtk::{gio, glib};
use subline_i18n::tr;
use subline_services::{
    nm::{CONNECTION, DEVICE, JoinError, NM, NM_PATH, Wifi},
    radio::{self, Follow, Step},
};

use crate::{
    bus,
    pages::PageCtx,
    system::{self, System, SystemPage},
    ui::{Row, Rows},
    widgets::{self, RadioRow},
};

mod detail;
mod nm;

use nm::*;

const IP4_CONFIG: &str = "org.freedesktop.NetworkManager.IP4Config";
const SCAN_EVERY: Duration = Duration::from_secs(20);

struct NetRow {
    row: adw::ActionRow,
    signal: gtk::Image,
    lock: gtk::Image,
    detail: gtk::Button,
    forget: gtk::Button,
}

impl Row for NetRow {
    fn row(&self) -> &adw::ActionRow {
        &self.row
    }
}

struct Page {
    sys: System,
    power: RadioRow,
    current: Rows<NetRow>,
    others: Rows<NetRow>,
    /// Saved networks not in range: kept in `networks` with no access point ("/").
    away: Rows<NetRow>,
    device: RefCell<Option<String>>,
    enabled: Cell<bool>,
    hardware: Cell<bool>,
    /// A switch on its way: where to, and how far.
    turning: Cell<Option<(bool, Phase)>>,
    /// Counts the switches: a switch's follower stops once another is made.
    switches: Cell<u64>,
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
    let power = RadioRow::new("Wi-Fi");
    top.add(&power.row);
    page.add(&top);
    let current = Rows::new(&tr!("wifi-current"), &tr!("wifi-current-empty"));
    let others = Rows::new(&tr!("wifi-others"), &tr!("wifi-searching"));
    others
        .group
        .set_description(Some(&tr!("wifi-others-about")));
    let hidden = widgets::icon_button("list-add-symbolic", &tr!("wifi-hidden"));
    others.group.set_header_suffix(Some(&hidden));
    let away = Rows::new(&tr!("wifi-away"), "");
    away.group.set_description(Some(&tr!("wifi-away-about")));
    away.group.set_visible(false);
    page.add(&current.group);
    page.add(&others.group);
    page.add(&away.group);

    let this = Rc::new(Page {
        sys,
        power,
        current,
        others,
        away,
        device: RefCell::default(),
        enabled: Cell::new(false),
        hardware: Cell::new(true),
        turning: Cell::new(None),
        switches: Cell::new(0),
        state: Cell::new(0),
        current_key: RefCell::default(),
        networks: RefCell::default(),
        busy: RefCell::default(),
        scanned: Cell::new(None),
    });
    {
        let weak = Rc::downgrade(&this);
        this.power.connect_switched(move |on| {
            if let Some(this) = weak.upgrade() {
                this.set_enabled(on);
            }
        });
    }
    {
        let weak = Rc::downgrade(&this);
        hidden.connect_clicked(move |_| {
            if let Some(this) = weak.upgrade() {
                this.join_hidden();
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
        let conn = self.sys.blocking();
        let snap = match gio::spawn_blocking(move || subline_services::nm::read(&conn)).await {
            Ok(Ok(snap)) => snap,
            Ok(Err(err)) => {
                eprintln!("subline-settings: NetworkManager: {err}");
                Wifi::default()
            }
            Err(_) => Wifi::default(),
        };
        self.scan(&snap);
        self.render(snap);
    }
}

impl Page {
    fn render(self: &Rc<Self>, snap: Wifi) {
        self.enabled.set(snap.enabled);
        self.hardware.set(snap.hardware);
        self.state.set(snap.state);
        self.device.replace(snap.device.clone());
        self.power
            .row
            .set_sensitive(snap.device.is_some() && snap.hardware);
        self.show_power();
        let on = self.turning.get().map_or(snap.enabled, |(on, _)| on) && snap.device.is_some();
        self.current.group.set_visible(on);
        self.others.group.set_visible(on);

        let list = networks(&snap.aps, &snap.saved);
        let active_ssid = snap.active_ssid();
        let current: Vec<String> = list
            .iter()
            .filter(|n| Some(&n.ssid) == active_ssid.as_ref())
            .map(Network::key)
            .collect();
        let others: Vec<String> = list
            .iter()
            .filter(|n| Some(&n.ssid) != active_ssid.as_ref())
            .map(Network::key)
            .collect();
        let mut away: Vec<Network> = snap
            .saved
            .iter()
            .filter(|(ssid, _)| !ssid.is_empty() && !list.iter().any(|n| n.ssid == **ssid))
            .map(|(ssid, path)| Network {
                ssid: ssid.clone(),
                saved: Some(path.clone()),
                hidden: false,
                ..Network::hidden(&String::from_utf8_lossy(ssid), Security::Open)
            })
            .collect();
        away.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()));
        let away_keys: Vec<String> = away.iter().map(Network::key).collect();
        self.away.group.set_visible(!away.is_empty());
        self.current_key.replace(current.first().cloned());
        self.networks
            .replace(list.into_iter().chain(away).map(|n| (n.key(), n)).collect());
        self.render_rows(&current, &others, &away_keys);
    }

    /// The switch as the radio is, or on its way; the line under it says how far.
    fn show_power(&self) {
        let turning = self.turning.get();
        let line = match turning {
            Some((_, Phase::Looking)) => tr!("wifi-searching"),
            Some((_, Phase::Joining)) => tr!("wifi-connecting"),
            Some((true, _)) => tr!("wifi-turning-on"),
            Some((false, _)) => tr!("wifi-turning-off"),
            None if self.device.borrow().is_none() => tr!("wifi-no-device"),
            None if !self.hardware.get() => tr!("wifi-hardware-off"),
            None => String::new(),
        };
        let to = turning
            .filter(|(_, phase)| *phase == Phase::Turning)
            .map(|(on, _)| on);
        self.power
            .show(self.enabled.get(), to, turning.is_some(), &line);
    }

    /// Looks for networks every so often while they are shown.
    fn scan(&self, snap: &Wifi) {
        let Some(device) = snap.device.clone().filter(|_| snap.enabled) else {
            return;
        };
        if self.scanned.get().is_some_and(|t| t.elapsed() < SCAN_EVERY) {
            return;
        }
        self.scanned.set(Some(Instant::now()));
        let conn = self.sys.blocking();
        drop(gio::spawn_blocking(move || {
            subline_services::nm::scan(&conn, &device)
        }));
    }

    fn render_rows(self: &Rc<Self>, current: &[String], others: &[String], away: &[String]) {
        let make = |key: &str| {
            let row = adw::ActionRow::new();
            row.set_use_markup(false);
            let signal = gtk::Image::new();
            row.add_prefix(&signal);
            let lock = gtk::Image::from_icon_name("channel-secure-symbolic");
            lock.add_css_class("dim-label");
            row.add_suffix(&lock);
            let detail = widgets::icon_button("emblem-system-symbolic", &tr!("wifi-detail"));
            {
                let (this, key) = (self.clone(), key.to_owned());
                detail.connect_clicked(move |_| this.detail(&key));
            }
            row.add_suffix(&detail);
            let forget = widgets::icon_button("user-trash-symbolic", &tr!("wifi-forget"));
            {
                let (this, key) = (self.clone(), key.to_owned());
                forget.connect_clicked(move |_| this.forget(&key));
            }
            row.add_suffix(&forget);
            let (this, key) = (self.clone(), key.to_owned());
            row.connect_activated(move |_| this.tap(&key));
            NetRow {
                row,
                signal,
                lock,
                detail,
                forget,
            }
        };
        let update = |key: &str, r: &NetRow| {
            let row = &r.row;
            let networks = self.networks.borrow();
            let Some(n) = networks.get(key) else { return };
            let is_current = self.current_key.borrow().as_deref() == Some(key);
            let in_range = n.ap != "/";
            row.set_title(&n.name);
            let state = self.state.get();
            row.set_subtitle(&if !in_range {
                tr!("wifi-out-of-range")
            } else if self.busy.borrow().contains(key) || (is_current && device_connecting(state)) {
                tr!("wifi-connecting")
            } else if is_current && state == DEVICE_ACTIVATED {
                tr!("wifi-connected")
            } else if n.saved.is_some() {
                tr!("wifi-saved")
            } else {
                String::new()
            });
            row.set_activatable(!is_current && in_range);
            r.signal.set_icon_name(Some(if in_range {
                signal_icon(n.strength)
            } else {
                "network-wireless-offline-symbolic"
            }));
            r.lock
                .set_visible(!matches!(n.security, Security::Open | Security::Owe));
            r.detail.set_visible(n.saved.is_some());
            r.forget.set_visible(n.saved.is_some());
        };
        self.current.show(current, make, update);
        self.others.show(others, make, update);
        self.away.show(away, make, update);
    }

    /// Switches the radio and follows it until it is there; while it is still turning, a
    /// second switch is not taken (the switch is insensitive).
    fn set_enabled(self: &Rc<Self>, on: bool) {
        if self
            .turning
            .get()
            .is_some_and(|(_, phase)| phase == Phase::Turning)
        {
            return;
        }
        let switch = self.switches.get() + 1;
        self.switches.set(switch);
        self.turning.set(Some((on, Phase::Turning)));
        self.show_power();
        let this = self.clone();
        glib::spawn_future_local(async move {
            let failed = if on {
                tr!("wifi-on-failed")
            } else {
                tr!("wifi-off-failed")
            };
            if let Err(err) = bus::set(&this.sys.bus, NM, NM_PATH, NM, "WirelessEnabled", on).await
            {
                this.sys.ui.report(&failed, bus::error_name(&err));
            } else if !this.follow_switch(on, switch).await {
                this.sys.ui.toast(&failed);
            }
            if this.switches.get() == switch {
                this.turning.set(None);
            }
            this.sys.kick();
        });
    }

    /// Follows a switch until Wi-Fi is there (true) or never turned (false); each step it takes
    /// is read again at once. Stops once another switch is made.
    async fn follow_switch(&self, on: bool, switch: u64) -> bool {
        let mut follow = Follow::new(Instant::now());
        loop {
            let conn = self.sys.blocking();
            let (phase, last_scan) =
                gio::spawn_blocking(move || subline_services::nm::phase(&conn, on))
                    .await
                    .unwrap_or((Phase::Turning, None));
            if self.switches.get() != switch {
                return true;
            }
            match follow.step(phase, last_scan, Instant::now()) {
                Step::Done => return true,
                Step::Failed => return false,
                Step::Wait(phase) => {
                    if self.turning.replace(Some((on, phase))) != Some((on, phase)) {
                        self.sys.kick();
                    }
                }
            }
            glib::timeout_future(radio::POLL).await;
        }
    }

    fn tap(self: &Rc<Self>, key: &str) {
        let Some(net) = self.networks.borrow().get(key).cloned() else {
            return;
        };
        let Some(device) = self.device.borrow().clone() else {
            return;
        };
        if self.busy.borrow().contains(key) {
            return;
        }
        if net.saved.is_none() && !net.security.joins() {
            self.sys
                .ui
                .toast(&tr!("wifi-unsupported", name = net.name.as_str()));
            return;
        }
        let this = self.clone();
        glib::spawn_future_local(async move {
            let password = if net.saved.is_none() && net.security.asks() {
                match this.password(&net).await {
                    Some(p) => Some(p),
                    None => return,
                }
            } else {
                None
            };
            this.join(net, &device, password).await;
        });
    }

    async fn join(&self, net: Network, device: &str, password: Option<String>) {
        let key = net.key();
        self.busy.borrow_mut().insert(key.clone());
        self.sys.kick();
        self.activate(&net, device, password).await;
        self.busy.borrow_mut().remove(&key);
        self.sys.kick();
    }

    /// A network that does not tell its name: its name, its security picked by hand, and its
    /// password if that kind takes one.
    fn join_hidden(self: &Rc<Self>) {
        let Some(device) = self.device.borrow().clone() else {
            return;
        };
        let this = self.clone();
        glib::spawn_future_local(async move {
            let dialog = this
                .sys
                .ui
                .dialog(&tr!("wifi-hidden"), &tr!("wifi-hidden-about"));
            let group = adw::PreferencesGroup::new();
            let name = adw::EntryRow::new();
            name.set_title(&tr!("wifi-hidden-name"));
            name.set_activates_default(true);
            let kind = adw::ComboRow::new();
            kind.set_title(&tr!("wifi-security"));
            let none = tr!("wifi-security-none");
            let labels: Vec<&str> = Security::PICKED
                .iter()
                .map(|s| {
                    if *s == Security::Open {
                        none.as_str()
                    } else {
                        s.label()
                    }
                })
                .collect();
            kind.set_model(Some(&gtk::StringList::new(&labels)));
            kind.set_selected(
                Security::PICKED
                    .iter()
                    .position(|s| *s == Security::Psk)
                    .unwrap_or(0) as u32,
            );
            let password = adw::PasswordEntryRow::new();
            password.set_title(&tr!("wifi-password-title"));
            password.set_activates_default(true);
            for row in [
                name.upcast_ref::<gtk::Widget>(),
                kind.upcast_ref(),
                password.upcast_ref(),
            ] {
                group.add(row);
            }
            dialog.set_extra_child(Some(&group));
            dialog.add_responses(&[("cancel", &tr!("ui-cancel")), ("ok", &tr!("wifi-connect"))]);
            dialog.set_response_appearance("ok", adw::ResponseAppearance::Suggested);
            dialog.set_default_response(Some("ok"));
            dialog.set_close_response("cancel");
            dialog.set_response_enabled("ok", false);
            let picked = {
                let kind = kind.clone();
                move || {
                    Security::PICKED
                        .get(kind.selected() as usize)
                        .copied()
                        .unwrap_or(Security::Psk)
                }
            };
            let check = {
                let (d, name, password, picked) = (
                    dialog.clone(),
                    name.clone(),
                    password.clone(),
                    picked.clone(),
                );
                move || {
                    let security = picked();
                    password.set_visible(security.asks());
                    let named = !name.text().trim().is_empty() && name.text().trim().len() <= 32;
                    d.set_response_enabled(
                        "ok",
                        named && (!security.asks() || password_fits(security, &password.text())),
                    );
                }
            };
            name.connect_changed({
                let check = check.clone();
                move |_| check()
            });
            password.connect_changed({
                let check = check.clone();
                move |_| check()
            });
            kind.connect_selected_notify(move |_| check());
            name.grab_focus();
            if dialog.choose_future(Some(&this.sys.ui.window)).await != "ok" {
                return;
            }
            let security = picked();
            let typed = name.text().trim().to_owned();
            // One in sight by that name is that one, with its saved connection.
            let seen = this
                .networks
                .borrow()
                .values()
                .find(|n| n.ssid == typed.as_bytes() && n.saved.is_some())
                .cloned();
            let net = seen.unwrap_or_else(|| Network::hidden(&typed, security));
            let secret =
                (net.saved.is_none() && net.security.asks()).then(|| password.text().to_string());
            if this.busy.borrow().contains(&net.key()) {
                return;
            }
            this.join(net, &device, secret).await;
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
            entry.connect_changed(move |e| {
                d.set_response_enabled("ok", password_fits(security, &e.text()))
            });
        }
        entry.grab_focus();
        (dialog.choose_future(Some(&self.sys.ui.window)).await == "ok")
            .then(|| entry.text().to_string())
    }

    /// Joins it and says how it went.
    async fn activate(&self, net: &Network, device: &str, password: Option<String>) {
        let waiting = self
            .sys
            .ui
            .toast(&tr!("wifi-connecting-to", name = net.name.as_str()));
        let (conn, network, on, secret) = (
            self.sys.blocking(),
            net.clone(),
            device.to_owned(),
            password.clone(),
        );
        let joined = gio::spawn_blocking(move || {
            subline_services::nm::join(&conn, &network, &on, secret.as_deref())
        })
        .await
        .unwrap_or(Err(JoinError::Down));
        waiting.dismiss();
        match joined {
            Ok(()) => {
                self.sys
                    .ui
                    .toast(&tr!("wifi-connected-to", name = net.name.as_str()));
                return;
            }
            Err(JoinError::Refused(err)) => {
                eprintln!("subline-settings: activate {}: {err}", net.name)
            }
            Err(JoinError::Down) => {}
        }
        self.sys.ui.toast(&if password.is_some() {
            tr!("wifi-connect-failed-password", name = net.name.as_str())
        } else {
            tr!("wifi-connect-failed", name = net.name.as_str())
        });
    }

    fn forget(self: &Rc<Self>, key: &str) {
        let Some(net) = self.networks.borrow().get(key).cloned() else {
            return;
        };
        let Some(saved) = net.saved.clone() else {
            return;
        };
        let is_current = self.current_key.borrow().as_deref() == Some(key);
        let this = self.clone();
        glib::spawn_future_local(async move {
            let body = if is_current {
                tr!("wifi-forget-current")
            } else {
                tr!("wifi-forget-body")
            };
            if !this
                .sys
                .ui
                .confirm(
                    &tr!("wifi-forget-heading", name = net.name.as_str()),
                    &body,
                    &tr!("wifi-forget"),
                )
                .await
            {
                return;
            }
            let result = match bus::proxy(&this.sys.bus, NM, &saved, CONNECTION).await {
                Ok(p) => p.call_method("Delete", &()).await.map(|_| ()),
                Err(e) => Err(e),
            };
            if let Err(err) = result {
                this.sys.ui.toast(&tr!(
                    "wifi-forget-failed",
                    name = net.name.as_str(),
                    why = bus::error_name(&err)
                ));
            }
            this.sys.kick();
        });
    }
}
