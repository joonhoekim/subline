//! 블루투스: the adapter and its name, paired devices (renamed here, with their battery), and
//! the devices around while the page is shown, from BlueZ on the system bus. The app is the pairing agent while it runs, so a keyboard's
//! passkey shows here.

use std::{
    cell::{Cell, RefCell},
    collections::{HashMap, HashSet},
    rc::Rc,
    time::Duration,
};

use adw::prelude::*;
use gtk::{gio, glib};
use subline_i18n::tr;
use zbus::{Connection, fdo::ManagedObjects, zvariant::OwnedObjectPath};

use subline_services::{
    bluetooth::{Adapter, Device, read, split},
    bluez::{self, ADAPTER, BLUEZ, DEVICE, PairError},
};

use crate::{
    bus,
    pages::PageCtx,
    system::{self, System, SystemPage},
    ui::Rows,
    widgets::{self, RadioRow},
};

const AGENT_PATH: &str = "/io/github/joonhoekim/SublineSettings/agent";

thread_local! {
    /// The adapter we asked to discover on and whether the agent is registered, for `shutdown`.
    static DISCOVERED_ON: RefCell<Option<String>> = const { RefCell::new(None) };
    static AGENT: Cell<bool> = const { Cell::new(false) };
}

/// Words for BlueZ's errors from Pair and Connect.
fn failure(err: &zbus::Error) -> String {
    match bus::error_name(err).as_str() {
        "AuthenticationCanceled" => tr!("bluetooth-canceled"),
        "AuthenticationRejected" | "AuthenticationFailed" => tr!("bluetooth-auth-failed"),
        "AuthenticationTimeout" => tr!("bluetooth-timeout"),
        "ConnectionAttemptFailed" | "Failed" | "NotAvailable" => tr!("bluetooth-no-answer"),
        "InProgress" => tr!("bluetooth-in-progress"),
        other => other.to_owned(),
    }
}

/// What the agent asks the window.
enum Ask {
    Confirm {
        device: String,
        passkey: Option<u32>,
        reply: async_channel::Sender<bool>,
    },
    Passkey {
        device: String,
        reply: async_channel::Sender<Option<u32>>,
    },
    PinCode {
        device: String,
        reply: async_channel::Sender<Option<String>>,
    },
    Display {
        device: String,
        code: String,
        entered: Option<u16>,
    },
    Cancel,
}

#[derive(Debug, zbus::DBusError)]
#[zbus(prefix = "org.bluez.Error")]
enum AgentError {
    #[zbus(error)]
    ZBus(zbus::Error),
    Rejected,
    Canceled,
}

struct Agent {
    asks: async_channel::Sender<Ask>,
}

impl Agent {
    async fn ask<T>(
        &self,
        make: impl FnOnce(async_channel::Sender<T>) -> Ask,
    ) -> Result<T, AgentError> {
        let (tx, rx) = async_channel::bounded(1);
        self.asks
            .send(make(tx))
            .await
            .map_err(|_| AgentError::Canceled)?;
        rx.recv().await.map_err(|_| AgentError::Canceled)
    }
}

#[zbus::interface(name = "org.bluez.Agent1")]
impl Agent {
    async fn release(&self) {}

    async fn request_pin_code(&self, device: OwnedObjectPath) -> Result<String, AgentError> {
        let device = device.to_string();
        self.ask(|reply| Ask::PinCode { device, reply })
            .await?
            .ok_or(AgentError::Rejected)
    }

    async fn display_pin_code(&self, device: OwnedObjectPath, pincode: String) {
        let _ = self
            .asks
            .send(Ask::Display {
                device: device.to_string(),
                code: pincode,
                entered: None,
            })
            .await;
    }

    async fn request_passkey(&self, device: OwnedObjectPath) -> Result<u32, AgentError> {
        let device = device.to_string();
        self.ask(|reply| Ask::Passkey { device, reply })
            .await?
            .ok_or(AgentError::Rejected)
    }

    async fn display_passkey(&self, device: OwnedObjectPath, passkey: u32, entered: u16) {
        let _ = self
            .asks
            .send(Ask::Display {
                device: device.to_string(),
                code: format!("{passkey:06}"),
                entered: Some(entered),
            })
            .await;
    }

    async fn request_confirmation(
        &self,
        device: OwnedObjectPath,
        passkey: u32,
    ) -> Result<(), AgentError> {
        let device = device.to_string();
        if self
            .ask(|reply| Ask::Confirm {
                device,
                passkey: Some(passkey),
                reply,
            })
            .await?
        {
            Ok(())
        } else {
            Err(AgentError::Rejected)
        }
    }

    async fn request_authorization(&self, device: OwnedObjectPath) -> Result<(), AgentError> {
        let device = device.to_string();
        if self
            .ask(|reply| Ask::Confirm {
                device,
                passkey: None,
                reply,
            })
            .await?
        {
            Ok(())
        } else {
            Err(AgentError::Rejected)
        }
    }

    async fn authorize_service(&self, _device: OwnedObjectPath, _uuid: String) {}

    async fn cancel(&self) {
        let _ = self.asks.send(Ask::Cancel).await;
    }
}

struct Page {
    sys: System,
    power: RadioRow,
    /// The power switched, until BlueZ answers.
    turning: Cell<Option<bool>>,
    /// The adapter's name as other devices see it.
    name: adw::ActionRow,
    mine: Rows,
    others: Rows,
    searching: gtk::Spinner,
    adapter: RefCell<Option<Adapter>>,
    devices: RefCell<HashMap<String, Device>>,
    busy: RefCell<HashSet<String>>,
    discovering: Cell<bool>,
    /// The agent's open dialog and the device it is about.
    prompt: RefCell<Option<(String, adw::AlertDialog)>>,
}

pub fn page(ctx: &mut PageCtx) -> adw::PreferencesPage {
    system::page(ctx.ui, build)
}

fn build(sys: System) -> Rc<Page> {
    let page = sys.page.clone();
    let top = adw::PreferencesGroup::new();
    let power = RadioRow::new(&tr!("page-bluetooth"));
    top.add(&power.row);
    let name = widgets::nav_row(&tr!("bluetooth-adapter-name"));
    name.set_use_markup(false);
    name.set_visible(false);
    top.add(&name);
    page.add(&top);
    let mine = Rows::new(&tr!("bluetooth-mine"), &tr!("bluetooth-mine-empty"));
    let others = Rows::new(&tr!("bluetooth-others"), &tr!("bluetooth-searching"));
    others
        .group
        .set_description(Some(&tr!("bluetooth-others-about")));
    let searching = gtk::Spinner::new();
    others.group.set_header_suffix(Some(&searching));
    page.add(&mine.group);
    page.add(&others.group);

    let this = Rc::new(Page {
        sys,
        power,
        turning: Cell::new(None),
        name,
        mine,
        others,
        searching,
        adapter: RefCell::default(),
        devices: RefCell::default(),
        busy: RefCell::default(),
        discovering: Cell::new(false),
        prompt: RefCell::default(),
    });
    {
        let weak = Rc::downgrade(&this);
        this.power.connect_switched(move |on| {
            if let Some(this) = weak.upgrade() {
                this.set_powered(on);
            }
        });
    }
    {
        let weak = Rc::downgrade(&this);
        this.name.connect_activated(move |row| {
            let Some(this) = weak.upgrade() else { return };
            let Some(adapter) = this.adapter.borrow().clone() else {
                return;
            };
            this.rename(
                adapter.path,
                ADAPTER,
                tr!("bluetooth-adapter-name"),
                tr!("bluetooth-adapter-name-about"),
                row.subtitle().map(|s| s.to_string()).unwrap_or_default(),
            );
        });
    }
    {
        let weak = Rc::downgrade(&this);
        page.connect_unmap(move |_| {
            if let Some(this) = weak.upgrade() {
                this.sync_discovery();
            }
        });
    }
    glib::spawn_future_local(this.clone().agent());
    this
}

impl SystemPage for Page {
    const SENDERS: &'static [&'static str] = &[BLUEZ];
    const DELAY: Duration = Duration::from_millis(400);

    fn system(&self) -> &System {
        &self.sys
    }

    async fn refresh(self: Rc<Self>) {
        let conn = self.sys.blocking();
        let objects: ManagedObjects = gio::spawn_blocking(move || bluez::objects(&conn))
            .await
            .ok()
            .and_then(Result::ok)
            .unwrap_or_default();
        let (adapter, devices) = read(&objects);
        let alias = adapter
            .as_ref()
            .and_then(|a| adapter_alias(&objects, &a.path));
        self.name.set_subtitle(alias.as_deref().unwrap_or_default());
        self.name.set_visible(alias.is_some());
        self.render(adapter, devices);
    }
}

/// The adapter's Alias: the name it shows other devices.
fn adapter_alias(objects: &ManagedObjects, adapter: &str) -> Option<String> {
    let (_, interfaces) = objects.iter().find(|(path, _)| path.as_str() == adapter)?;
    let (_, props) = interfaces
        .iter()
        .find(|(name, _)| name.as_str() == ADAPTER)?;
    props.get("Alias")?.try_clone().ok()?.try_into().ok()
}

/// A paired device's line: whether it is connected and, when it tells, its battery.
pub fn state_line(connected: bool, battery: Option<u8>) -> String {
    match (connected, battery) {
        (true, Some(percent)) => tr!("bluetooth-connected-battery", percent = percent),
        (true, None) => tr!("bluetooth-connected"),
        (false, _) => tr!("bluetooth-not-connected"),
    }
}

/// Stops our discovery and drops the agent before the app goes, in case the bus connection
/// outlives the window for a moment (BlueZ would drop both when it closes).
pub async fn shutdown(bus: &Connection) {
    if let Some(adapter) = DISCOVERED_ON.take()
        && let Ok(p) = bus::proxy(bus, BLUEZ, &adapter, ADAPTER).await
    {
        let _ = p.call_method("StopDiscovery", &()).await;
    }
    if AGENT.replace(false)
        && let Ok(p) = bus::proxy(bus, BLUEZ, "/org/bluez", "org.bluez.AgentManager1").await
    {
        let _ = p
            .call_method(
                "UnregisterAgent",
                &(OwnedObjectPath::try_from(AGENT_PATH).unwrap(),),
            )
            .await;
    }
}

impl Page {
    fn render(self: &Rc<Self>, adapter: Option<Adapter>, devices: Vec<Device>) {
        let shown = self
            .turning
            .get()
            .unwrap_or(adapter.as_ref().is_some_and(|a| a.powered));
        self.adapter.replace(adapter.clone());
        self.power.row.set_sensitive(adapter.is_some());
        self.show_power();
        self.mine.group.set_visible(shown);
        self.others.group.set_visible(shown);
        let (mine, others) = split(&devices);
        let mine: Vec<String> = mine.iter().map(|d| d.path.clone()).collect();
        let others: Vec<String> = others.iter().map(|d| d.path.clone()).collect();
        let prompted = self.prompt.borrow().as_ref().map(|(d, _)| d.clone());
        if let Some(device) = prompted
            && devices.iter().any(|d| d.path == device && d.paired)
        {
            self.close_prompt(&device);
        }
        self.devices
            .replace(devices.into_iter().map(|d| (d.path.clone(), d)).collect());
        self.render_rows(&mine, &others);
        self.sync_discovery();
    }

    fn render_rows(self: &Rc<Self>, mine: &[String], others: &[String]) {
        let make = |key: &str, forget: bool| {
            let row = adw::ActionRow::new();
            row.set_use_markup(false);
            row.set_activatable(true);
            let icon = self
                .devices
                .borrow()
                .get(key)
                .map(|d| d.icon.clone())
                .unwrap_or_else(|| "bluetooth-symbolic".to_owned());
            row.add_prefix(&gtk::Image::from_icon_name(&icon));
            let key = key.to_owned();
            if forget {
                let rename =
                    widgets::icon_button("document-edit-symbolic", &tr!("bluetooth-rename"));
                {
                    let (this, key) = (self.clone(), key.clone());
                    rename.connect_clicked(move |_| {
                        let alias = this.name(&key);
                        this.rename(
                            key.clone(),
                            DEVICE,
                            tr!("bluetooth-rename"),
                            tr!("bluetooth-rename-about"),
                            alias,
                        );
                    });
                }
                row.add_suffix(&rename);
                let button = widgets::icon_button("user-trash-symbolic", &tr!("bluetooth-forget"));
                let (this, key) = (self.clone(), key.clone());
                button.connect_clicked(move |_| this.forget(&key));
                row.add_suffix(&button);
            }
            let this = self.clone();
            row.connect_activated(move |_| this.tap(&key));
            row
        };
        let update = |key: &str, row: &adw::ActionRow| {
            let devices = self.devices.borrow();
            let Some(d) = devices.get(key) else { return };
            row.set_title(&d.alias);
            let busy = self.busy.borrow().contains(key);
            row.set_subtitle(&match (busy, d.paired, d.connected) {
                (true, _, _) => tr!("bluetooth-connecting"),
                (false, true, connected) => state_line(connected, d.battery),
                (false, false, _) => String::new(),
            });
        };
        self.mine.show(mine, |k| make(k, true), update);
        self.others.show(others, |k| make(k, false), update);
    }

    /// Discovers while the page is shown and the adapter is on, but not during a pairing or
    /// connection, which discovery slows down.
    fn sync_discovery(self: &Rc<Self>) {
        let adapter = self.adapter.borrow().clone();
        let want = self.sys.page.is_mapped()
            && adapter.as_ref().is_some_and(|a| a.powered)
            && self.busy.borrow().is_empty();
        self.searching.set_spinning(want);
        if want == self.discovering.get() {
            return;
        }
        let Some(adapter) = adapter else { return };
        self.discovering.set(want);
        let this = self.clone();
        glib::spawn_future_local(async move {
            let Ok(p) = bus::proxy(&this.sys.bus, BLUEZ, &adapter.path, ADAPTER).await else {
                return;
            };
            if want {
                DISCOVERED_ON.replace(Some(adapter.path.clone()));
                if let Err(err) = p.call_method("StartDiscovery", &()).await {
                    eprintln!("subline-settings: StartDiscovery: {err}");
                }
            } else {
                let _ = p.call_method("StopDiscovery", &()).await;
                DISCOVERED_ON.take();
            }
        });
    }

    fn show_power(&self) {
        let adapter = self.adapter.borrow();
        let turning = self.turning.get();
        let line = match (turning, adapter.is_some()) {
            (Some(true), _) => tr!("bluetooth-turning-on"),
            (Some(false), _) => tr!("bluetooth-turning-off"),
            (None, false) => tr!("bluetooth-no-adapter"),
            (None, true) => String::new(),
        };
        self.power.show(
            adapter.as_ref().is_some_and(|a| a.powered),
            turning,
            false,
            &line,
        );
    }

    /// BlueZ answers once the adapter is there, which takes a moment; until then the switch shows
    /// the wait and takes no second switch.
    fn set_powered(self: &Rc<Self>, on: bool) {
        let Some(adapter) = self.adapter.borrow().clone() else {
            return;
        };
        if self.turning.get().is_some() {
            return;
        }
        self.turning.set(Some(on));
        self.show_power();
        let this = self.clone();
        glib::spawn_future_local(async move {
            match bus::set(&this.sys.bus, BLUEZ, &adapter.path, ADAPTER, "Powered", on).await {
                Ok(()) => {
                    if let Some(a) = this.adapter.borrow_mut().as_mut() {
                        a.powered = on;
                    }
                }
                Err(err) => this.sys.ui.report(
                    &if on {
                        tr!("bluetooth-on-failed")
                    } else {
                        tr!("bluetooth-off-failed")
                    },
                    bus::error_name(&err),
                ),
            }
            this.turning.set(None);
            this.show_power();
            this.sys.kick();
        });
    }

    fn name(&self, path: &str) -> String {
        self.devices
            .borrow()
            .get(path)
            .map(|d| d.alias.clone())
            .unwrap_or_else(|| {
                path.rsplit('/')
                    .next()
                    .unwrap_or(path)
                    .trim_start_matches("dev_")
                    .replace('_', ":")
            })
    }

    /// Paired: connect or disconnect. Not paired: pair, trust, connect.
    fn tap(self: &Rc<Self>, path: &str) {
        let Some(device) = self.devices.borrow().get(path).cloned() else {
            return;
        };
        if !self.busy.borrow_mut().insert(path.to_owned()) {
            return;
        }
        self.sync_discovery();
        self.sys.kick();
        let this = self.clone();
        glib::spawn_future_local(async move {
            let result = this.connect(&device).await;
            this.close_prompt(&device.path);
            this.busy.borrow_mut().remove(&device.path);
            if let Err((what, err)) = result {
                this.sys.ui.toast(&tr!(
                    "bluetooth-failed",
                    device = device.alias.as_str(),
                    what = what,
                    why = failure(&err)
                ));
            }
            this.sys.kick();
        });
    }

    async fn connect(self: &Rc<Self>, device: &Device) -> Result<(), (String, Box<zbus::Error>)> {
        let (conn, path) = (self.sys.blocking(), device.path.clone());
        if device.paired {
            let connected = device.connected;
            let done = gio::spawn_blocking(move || {
                if connected {
                    bluez::disconnect(&conn, &path)
                } else {
                    bluez::connect(&conn, &path)
                }
            })
            .await;
            return done.unwrap_or(Ok(())).map_err(|e| {
                (
                    if connected {
                        tr!("bluetooth-disconnect-failed")
                    } else {
                        tr!("bluetooth-connect-failed")
                    },
                    Box::new(e),
                )
            });
        }
        // The passkey prompt goes once it is paired, while it still connects.
        let (paired, is_paired) = async_channel::bounded::<()>(1);
        {
            let (this, path) = (self.clone(), device.path.clone());
            glib::spawn_future_local(async move {
                if is_paired.recv().await.is_ok() {
                    this.close_prompt(&path);
                }
            });
        }
        let done = gio::spawn_blocking(move || {
            bluez::pair(&conn, &path, || {
                let _ = paired.send_blocking(());
            })
        })
        .await;
        match done.unwrap_or(Ok(None)) {
            Ok(None) => Ok(()),
            Ok(Some(err)) => {
                self.sys.ui.report(
                    &tr!("bluetooth-trust-failed", device = device.alias.as_str()),
                    bus::error_name(&err),
                );
                Ok(())
            }
            Err(PairError::Pair(err)) => Err((tr!("bluetooth-pair-failed"), Box::new(err))),
            Err(PairError::Connect(err)) => {
                Err((tr!("bluetooth-paired-not-connected"), Box::new(err)))
            }
        }
    }

    /// Asks for a name and sets it as the Alias of a device or of the adapter; an empty one
    /// gives BlueZ's own name back (the device's, the system's).
    fn rename(
        self: &Rc<Self>,
        path: String,
        iface: &'static str,
        heading: String,
        about: String,
        current: String,
    ) {
        let this = self.clone();
        glib::spawn_future_local(async move {
            let dialog = this.sys.ui.dialog(&heading, &about);
            let group = adw::PreferencesGroup::new();
            let entry = adw::EntryRow::new();
            entry.set_title(&tr!("bluetooth-name"));
            entry.set_text(&current);
            entry.set_activates_default(true);
            group.add(&entry);
            dialog.set_extra_child(Some(&group));
            dialog.add_responses(&[
                ("cancel", &tr!("ui-cancel")),
                ("ok", &tr!("bluetooth-rename-verb")),
            ]);
            dialog.set_response_appearance("ok", adw::ResponseAppearance::Suggested);
            dialog.set_default_response(Some("ok"));
            dialog.set_close_response("cancel");
            entry.grab_focus();
            if dialog.choose_future(Some(&this.sys.ui.window)).await != "ok" {
                return;
            }
            let name = entry.text().trim().to_owned();
            if name == current {
                return;
            }
            if let Err(err) = bus::set(&this.sys.bus, BLUEZ, &path, iface, "Alias", name).await {
                this.sys
                    .ui
                    .report(&tr!("bluetooth-rename-failed"), bus::error_name(&err));
            }
            this.sys.kick();
        });
    }

    fn forget(self: &Rc<Self>, path: &str) {
        let Some(adapter) = self.adapter.borrow().clone() else {
            return;
        };
        let (this, path) = (self.clone(), path.to_owned());
        glib::spawn_future_local(async move {
            let name = this.name(&path);
            if !this
                .sys
                .ui
                .confirm(
                    &tr!("bluetooth-forget-heading", name = name.as_str()),
                    &tr!("bluetooth-forget-body"),
                    &tr!("bluetooth-forget"),
                )
                .await
            {
                return;
            }
            let Ok(device) = OwnedObjectPath::try_from(path.as_str()) else {
                return;
            };
            let result = match bus::proxy(&this.sys.bus, BLUEZ, &adapter.path, ADAPTER).await {
                Ok(p) => p.call_method("RemoveDevice", &(device,)).await.map(|_| ()),
                Err(e) => Err(e),
            };
            if let Err(err) = result {
                this.sys.ui.toast(&tr!(
                    "bluetooth-forget-failed",
                    name = name.as_str(),
                    why = bus::error_name(&err)
                ));
            }
            this.sys.kick();
        });
    }

    fn close_prompt(&self, device: &str) {
        let open = self
            .prompt
            .borrow()
            .as_ref()
            .is_some_and(|(d, _)| d == device);
        if open && let Some((_, dialog)) = self.prompt.take() {
            dialog.close();
        }
    }

    async fn agent(self: Rc<Self>) {
        let (tx, rx) = async_channel::unbounded();
        if let Err(err) = self.register(tx).await {
            eprintln!("subline-settings: bluetooth agent: {err}");
            return;
        }
        while let Ok(ask) = rx.recv().await {
            self.answer(ask);
        }
    }

    /// Serves the agent and makes it BlueZ's default, unless SUBLINE_SETTINGS_NO_AGENT is set
    /// (tests that must not take pairing over from the session's agent).
    async fn register(&self, asks: async_channel::Sender<Ask>) -> zbus::Result<()> {
        self.sys
            .bus
            .object_server()
            .at(AGENT_PATH, Agent { asks })
            .await?;
        if std::env::var_os("SUBLINE_SETTINGS_NO_AGENT").is_some() {
            return Ok(());
        }
        let manager = bus::proxy(
            &self.sys.bus,
            BLUEZ,
            "/org/bluez",
            "org.bluez.AgentManager1",
        )
        .await?;
        let path = OwnedObjectPath::try_from(AGENT_PATH).unwrap();
        manager
            .call_method("RegisterAgent", &(&path, "KeyboardDisplay"))
            .await?;
        AGENT.set(true);
        manager
            .call_method("RequestDefaultAgent", &(&path,))
            .await?;
        Ok(())
    }

    fn answer(self: &Rc<Self>, ask: Ask) {
        let device = match &ask {
            Ask::Confirm { device, .. }
            | Ask::Passkey { device, .. }
            | Ask::PinCode { device, .. }
            | Ask::Display { device, .. } => device.clone(),
            Ask::Cancel => {
                if let Some((_, dialog)) = self.prompt.take() {
                    dialog.close();
                }
                return;
            }
        };
        let name = glib::markup_escape_text(&self.name(&device)).to_string();
        let big = |code: &str| {
            format!("<span size=\"xx-large\" weight=\"bold\" letter_spacing=\"4000\">{code}</span>")
        };
        if let Ask::Display { code, entered, .. } = &ask {
            let typed = entered
                .map(|n| {
                    format!(
                        "\n\n{}",
                        (0..code.len())
                            .map(|i| if i < n as usize { '●' } else { '○' })
                            .collect::<String>()
                    )
                })
                .unwrap_or_default();
            let body = format!(
                "{}\n\n{}{typed}",
                tr!("bluetooth-type-code", name = name.as_str()),
                big(code)
            );
            if let Some((d, dialog)) = &*self.prompt.borrow()
                && d == &device
                && dialog.is_mapped()
            {
                dialog.set_body(&body);
                return;
            }
            let dialog = self.prompt_dialog(&device, &body);
            dialog.add_responses(&[("cancel", &tr!("ui-cancel"))]);
            let (this, path) = (self.clone(), device.clone());
            dialog.connect_response(None, move |dialog, _| {
                let mine = this
                    .prompt
                    .borrow()
                    .as_ref()
                    .is_some_and(|(_, d)| d == dialog);
                if mine {
                    this.prompt.take();
                    let this = this.clone();
                    let path = path.clone();
                    glib::spawn_future_local(async move {
                        if let Ok(p) = bus::proxy(&this.sys.bus, BLUEZ, &path, DEVICE).await {
                            let _ = p.call_method("CancelPairing", &()).await;
                        }
                    });
                }
            });
            self.sys.ui.present(&dialog);
            return;
        }
        match ask {
            Ask::Confirm { passkey, reply, .. } => {
                let (body, no, yes) = match passkey {
                    Some(k) => (
                        format!(
                            "{}\n\n{}",
                            tr!("bluetooth-same-code", name = name.as_str()),
                            big(&format!("{k:06}"))
                        ),
                        tr!("bluetooth-code-differs"),
                        tr!("bluetooth-code-same"),
                    ),
                    None => (
                        tr!("bluetooth-wants-to-connect", name = name.as_str()),
                        tr!("bluetooth-deny"),
                        tr!("bluetooth-allow"),
                    ),
                };
                let dialog = self.prompt_dialog(&device, &body);
                dialog.add_responses(&[("no", &no), ("yes", &yes)]);
                dialog.set_response_appearance("yes", adw::ResponseAppearance::Suggested);
                dialog.set_close_response("no");
                dialog.connect_response(None, move |_, r| {
                    let _ = reply.try_send(r == "yes");
                });
                self.sys.ui.present(&dialog);
            }
            Ask::Passkey { reply, .. } => {
                let (dialog, entry) = self.entry_dialog(
                    &device,
                    &tr!("bluetooth-enter-code", name = name.as_str()),
                    gtk::InputPurpose::Digits,
                    |t| t.len() <= 6 && t.parse::<u32>().is_ok(),
                );
                dialog.connect_response(None, move |_, r| {
                    let _ = reply.try_send(if r == "ok" {
                        entry.text().parse().ok()
                    } else {
                        None
                    });
                });
                self.sys.ui.present(&dialog);
            }
            Ask::PinCode { reply, .. } => {
                let (dialog, entry) = self.entry_dialog(
                    &device,
                    &tr!("bluetooth-enter-pin", name = name.as_str()),
                    gtk::InputPurpose::FreeForm,
                    |t| (1..=16).contains(&t.len()),
                );
                dialog.connect_response(None, move |_, r| {
                    let _ = reply.try_send((r == "ok").then(|| entry.text().to_string()));
                });
                self.sys.ui.present(&dialog);
            }
            Ask::Display { .. } | Ask::Cancel => {}
        }
    }

    /// A dialog for the agent, replacing any it has open.
    fn prompt_dialog(&self, device: &str, body: &str) -> adw::AlertDialog {
        if let Some((_, old)) = self.prompt.take() {
            old.close();
        }
        let dialog = self.sys.ui.dialog(&tr!("bluetooth-pairing"), "");
        dialog.set_body_use_markup(true);
        dialog.set_body(body);
        self.prompt
            .replace(Some((device.to_owned(), dialog.clone())));
        dialog
    }

    fn entry_dialog(
        &self,
        device: &str,
        body: &str,
        purpose: gtk::InputPurpose,
        valid: fn(&str) -> bool,
    ) -> (adw::AlertDialog, gtk::Entry) {
        let dialog = self.prompt_dialog(device, body);
        let entry = gtk::Entry::new();
        entry.set_input_purpose(purpose);
        entry.set_activates_default(true);
        dialog.set_extra_child(Some(&entry));
        dialog.add_responses(&[
            ("cancel", &tr!("ui-cancel")),
            ("ok", &tr!("bluetooth-connect")),
        ]);
        dialog.set_response_appearance("ok", adw::ResponseAppearance::Suggested);
        dialog.set_default_response(Some("ok"));
        dialog.set_close_response("cancel");
        dialog.set_response_enabled("ok", false);
        let d = dialog.clone();
        entry.connect_changed(move |e| d.set_response_enabled("ok", valid(&e.text())));
        (dialog, entry)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_paired_devices_line() {
        subline_i18n::with_lang(subline_i18n::Lang::Ko, || {
            assert_eq!(state_line(true, Some(80)), "연결됨 · 배터리 80%");
            assert_eq!(state_line(true, None), "연결됨");
            assert_eq!(state_line(false, Some(80)), "연결 안 됨");
        });
    }
}
