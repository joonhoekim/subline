//! org.kde.StatusNotifierWatcher on the session bus, subline its host; the thread that reads the
//! items and the open menu, and the one that tells the apps.

use std::{
    collections::HashMap,
    sync::{Arc, Mutex, mpsc},
    time::Duration,
};

use smithay::reexports::calloop::channel;
use zbus::{
    MatchRule,
    blocking::{Connection, MessageIterator, Proxy, connection, fdo::DBusProxy},
    message::{Header, Type},
    zvariant::{OwnedValue, Value},
};

use super::{Commands, Item, Menu, Tray, TrayCommand, menu, read_props, registered};
use crate::providers::Update;

const WATCHER: &str = "org.kde.StatusNotifierWatcher";
const WATCHER_PATH: &str = "/StatusNotifierWatcher";
const ITEM: &str = "org.kde.StatusNotifierItem";
const MENU: &str = "com.canonical.dbusmenu";
/// An app that takes longer to answer is not waited for.
const CALL_TIMEOUT: Duration = Duration::from_secs(2);

pub(in crate::providers) enum Work {
    Register { service: String, sender: String },
    Host,
    Signal(zbus::Message),
    Command(TrayCommand),
}

struct Watcher {
    work: mpsc::Sender<Work>,
    items: Arc<Mutex<Vec<String>>>,
}

#[zbus::interface(name = "org.kde.StatusNotifierWatcher")]
impl Watcher {
    fn register_status_notifier_item(&self, service: &str, #[zbus(header)] header: Header<'_>) {
        let sender = header.sender().map(|s| s.to_string()).unwrap_or_default();
        let _ = self.work.send(Work::Register {
            service: service.to_owned(),
            sender,
        });
    }

    fn register_status_notifier_host(&self, service: &str) {
        tracing::debug!(service, "tray host");
        let _ = self.work.send(Work::Host);
    }

    #[zbus(property)]
    fn registered_status_notifier_items(&self) -> Vec<String> {
        self.items.lock().unwrap().clone()
    }

    #[zbus(property)]
    fn is_status_notifier_host_registered(&self) -> bool {
        true
    }

    #[zbus(property)]
    fn protocol_version(&self) -> i32 {
        0
    }
}

type Act = Box<dyn FnOnce(&Connection) -> zbus::Result<()> + Send>;

pub fn start(out: channel::Sender<Update>) -> Commands {
    let (tx, rx) = mpsc::channel::<Work>();
    let work = tx.clone();
    std::thread::Builder::new()
        .name("tray".into())
        .spawn(move || {
            if let Err(err) = run(work, rx, &out) {
                tracing::warn!(%err, "tray");
            }
        })
        .expect("tray thread");
    Commands(tx)
}

struct Watch {
    server: Connection,
    calls: Connection,
    acts: mpsc::Sender<Act>,
    keys: Arc<Mutex<Vec<String>>>,
    tray: Tray,
    /// The item whose menu is open.
    open: Option<String>,
}

impl Watch {
    fn props(&self, item: &Item) -> Option<HashMap<String, OwnedValue>> {
        Proxy::new(
            &self.calls,
            item.owner.as_str(),
            item.path.as_str(),
            "org.freedesktop.DBus.Properties",
        )
        .and_then(|p| p.call("GetAll", &(ITEM,)))
        .inspect_err(|err| tracing::debug!(%err, key = item.key, "tray item"))
        .ok()
    }

    fn register(&mut self, service: &str, sender: &str) {
        let (service, path) = registered(service, sender);
        let owner = if service.starts_with(':') {
            Some(service.clone())
        } else {
            DBusProxy::new(&self.calls)
                .ok()
                .and_then(|bus| bus.get_name_owner(service.as_str().try_into().ok()?).ok())
                .map(|o| o.to_string())
        };
        let Some(owner) = owner else { return };
        let key = format!("{service}{path}");
        let mut item = self.tray.item(&key).cloned().unwrap_or(Item {
            key: key.clone(),
            service,
            path,
            ..Item::default()
        });
        item.owner = owner;
        let Some(props) = self.props(&item) else {
            return;
        };
        read_props(&mut item, &props);
        tracing::debug!(key, id = item.id, "tray item");
        match self.tray.items.iter_mut().find(|i| i.key == key) {
            Some(slot) => *slot = item,
            None => {
                self.tray.items.push(item);
                self.keys_changed();
                self.emit("StatusNotifierItemRegistered", &key);
            }
        }
    }

    fn reread(&mut self, owner: &str, path: &str) {
        let mut keys: Vec<String> = self
            .tray
            .items
            .iter()
            .filter(|i| i.owner == owner && i.path == path)
            .map(|i| i.key.clone())
            .collect();
        if keys.is_empty() {
            keys = self
                .tray
                .items
                .iter()
                .filter(|i| i.owner == owner)
                .map(|i| i.key.clone())
                .collect();
        }
        for key in keys {
            let Some(item) = self.tray.item(&key).cloned() else {
                continue;
            };
            if let Some(props) = self.props(&item) {
                let mut item = item;
                read_props(&mut item, &props);
                if let Some(slot) = self.tray.items.iter_mut().find(|i| i.key == key) {
                    *slot = item;
                }
            }
        }
    }

    fn gone(&mut self, name: &str) {
        let gone: Vec<String> = self
            .tray
            .items
            .iter()
            .filter(|i| i.owner == name || i.service == name)
            .map(|i| i.key.clone())
            .collect();
        if gone.is_empty() {
            return;
        }
        self.tray.items.retain(|i| !gone.contains(&i.key));
        if self
            .tray
            .menu
            .as_ref()
            .is_some_and(|m| gone.contains(&m.item))
        {
            self.tray.menu = None;
            self.open = None;
        }
        self.keys_changed();
        for key in gone {
            self.emit("StatusNotifierItemUnregistered", &key);
        }
    }

    fn keys_changed(&self) {
        *self.keys.lock().unwrap() = self.tray.items.iter().map(|i| i.key.clone()).collect();
    }

    fn emit(&self, member: &str, key: &str) {
        if let Err(err) =
            self.server
                .emit_signal(None::<&str>, WATCHER_PATH, WATCHER, member, &(key,))
        {
            tracing::debug!(%err, member, "tray signal");
        }
    }

    fn menu_proxy(&self, key: &str) -> Option<Proxy<'_>> {
        let item = self.tray.item(key)?;
        Proxy::new(&self.calls, item.owner.clone(), item.menu.clone()?, MENU).ok()
    }

    fn read_menu(&mut self) {
        let Some(key) = self.open.clone() else { return };
        let layout = self.menu_proxy(&key).and_then(|p| {
            p.call_method("GetLayout", &(0i32, -1i32, Vec::<&str>::new()))
                .inspect_err(|err| tracing::debug!(%err, key, "tray menu"))
                .ok()
                .and_then(|reply| {
                    let (_, (id, props, children)) = reply
                        .body()
                        .deserialize::<(u32, (i32, HashMap<String, OwnedValue>, Vec<OwnedValue>))>()
                        .inspect_err(|err| tracing::debug!(%err, "tray menu layout"))
                        .ok()?;
                    menu::layout(id, &props, &children)
                })
        });
        self.tray.menu = layout.map(|root| Menu { item: key, root });
    }

    /// True if the app says what is shown needs reading again.
    fn about_to_show(&self, key: &str, id: i32) -> bool {
        self.menu_proxy(key)
            .and_then(|p| p.call::<_, _, bool>("AboutToShow", &(id,)).ok())
            .unwrap_or(false)
    }

    fn act(
        &self,
        key: &str,
        iface: &'static str,
        path: Option<String>,
        method: &'static str,
        body: ActBody,
    ) {
        let Some(item) = self.tray.item(key) else {
            return;
        };
        let Some(path) = path.or_else(|| Some(item.path.clone())) else {
            return;
        };
        let owner = item.owner.clone();
        let _ = self.acts.send(Box::new(move |conn: &Connection| {
            let proxy = Proxy::new(conn, owner, path, iface)?;
            match body {
                ActBody::Point(x, y) => proxy.call_method(method, &(x, y)),
                ActBody::Scroll(delta, orientation) => {
                    proxy.call_method(method, &(delta, orientation))
                }
                ActBody::Event(id) => {
                    proxy.call_method(method, &(id, "clicked", Value::from(0i32), 0u32))
                }
            }
            .map(|_| ())
        }));
    }

    fn command(&mut self, command: TrayCommand) {
        match command {
            TrayCommand::Activate { key, x, y } => {
                self.act(&key, ITEM, None, "Activate", ActBody::Point(x, y))
            }
            TrayCommand::ContextMenu { key, x, y } => {
                self.act(&key, ITEM, None, "ContextMenu", ActBody::Point(x, y))
            }
            TrayCommand::Scroll {
                key,
                delta,
                horizontal,
            } => self.act(
                &key,
                ITEM,
                None,
                "Scroll",
                ActBody::Scroll(delta, if horizontal { "horizontal" } else { "vertical" }),
            ),
            TrayCommand::OpenMenu(key) => {
                self.open = Some(key.clone());
                self.about_to_show(&key, 0);
                self.read_menu();
            }
            TrayCommand::CloseMenu => {
                self.open = None;
                self.tray.menu = None;
            }
            TrayCommand::AboutToShow { key, id } => {
                if self.open.as_deref() == Some(key.as_str()) && self.about_to_show(&key, id) {
                    self.read_menu();
                }
            }
            TrayCommand::Clicked { key, id } => {
                let menu = self.tray.item(&key).and_then(|i| i.menu.clone());
                if menu.is_some() {
                    self.act(&key, MENU, menu, "Event", ActBody::Event(id));
                }
            }
        }
    }

    fn signal(&mut self, message: &zbus::Message) {
        let header = message.header();
        let (Some(member), Some(sender)) = (header.member(), header.sender()) else {
            return;
        };
        let (member, sender) = (member.as_str(), sender.as_str());
        let path = header.path().map(|p| p.as_str()).unwrap_or_default();
        match header.interface().map(|i| i.as_str()) {
            Some(ITEM) => self.reread(sender, path),
            Some(MENU) if matches!(member, "LayoutUpdated" | "ItemsPropertiesUpdated") => {
                let ours = self
                    .open
                    .as_ref()
                    .and_then(|k| self.tray.item(k))
                    .is_some_and(|i| i.owner == sender && i.menu.as_deref() == Some(path));
                if ours {
                    self.read_menu();
                }
            }
            Some("org.freedesktop.DBus") if member == "NameOwnerChanged" => {
                if let Ok((name, _, new)) = message.body().deserialize::<(String, String, String)>()
                    && new.is_empty()
                {
                    self.gone(&name);
                }
            }
            _ => {}
        }
    }
}

enum ActBody {
    Point(i32, i32),
    Scroll(i32, &'static str),
    Event(i32),
}

fn run(
    work: mpsc::Sender<Work>,
    rx: mpsc::Receiver<Work>,
    out: &channel::Sender<Update>,
) -> zbus::Result<()> {
    let keys = Arc::new(Mutex::new(Vec::new()));
    // zbus asks for names with ReplaceExisting by default: another watcher that allows
    // replacement would lose its name.
    let server = match connection::Builder::session()?
        .serve_at(
            WATCHER_PATH,
            Watcher {
                work: work.clone(),
                items: keys.clone(),
            },
        )?
        .replace_existing_names(false)
        .name(WATCHER)?
        .build()
    {
        Ok(server) => server,
        Err(err) => {
            tracing::warn!(%err, "no tray: another watcher has the name");
            return Ok(());
        }
    };
    let host = format!("org.kde.StatusNotifierHost-{}", std::process::id());
    server.request_name(host.as_str())?;
    tracing::info!("tray watcher");
    let calls = connection::Builder::session()?
        .method_timeout(CALL_TIMEOUT)
        .build()?;
    // Signals over a connection of their own: an unfiltered queue would hold every reply too.
    let signals = Connection::session()?;
    let rules = [
        MatchRule::builder()
            .msg_type(Type::Signal)
            .interface(ITEM)?
            .build(),
        MatchRule::builder()
            .msg_type(Type::Signal)
            .interface(MENU)?
            .build(),
        MatchRule::builder()
            .msg_type(Type::Signal)
            .sender("org.freedesktop.DBus")?
            .member("NameOwnerChanged")?
            .build(),
    ];
    let messages = MessageIterator::from(&signals);
    let bus = DBusProxy::new(&signals)?;
    for rule in rules {
        bus.add_match_rule(rule)?;
    }
    std::thread::Builder::new()
        .name("tray-signals".into())
        .spawn(move || {
            for message in messages.flatten() {
                if message.message_type() == Type::Signal
                    && work.send(Work::Signal(message)).is_err()
                {
                    break;
                }
            }
        })
        .map_err(|e| zbus::Error::Failure(e.to_string()))?;
    let (acts, acts_rx) = mpsc::channel::<Act>();
    let act_conn = connection::Builder::session()?
        .method_timeout(CALL_TIMEOUT)
        .build()?;
    std::thread::Builder::new()
        .name("tray-calls".into())
        .spawn(move || {
            for act in acts_rx {
                if let Err(err) = act(&act_conn) {
                    tracing::debug!(%err, "tray call");
                }
            }
        })
        .map_err(|e| zbus::Error::Failure(e.to_string()))?;
    if let Err(err) = server.emit_signal(
        None::<&str>,
        WATCHER_PATH,
        WATCHER,
        "StatusNotifierHostRegistered",
        &(),
    ) {
        tracing::debug!(%err, "tray host signal");
    }
    let mut watch = Watch {
        server,
        calls,
        acts,
        keys,
        tray: Tray::default(),
        open: None,
    };
    let mut sent = Tray::default();
    for job in rx {
        match job {
            Work::Register { service, sender } => watch.register(&service, &sender),
            Work::Host => {
                let _ = watch.server.emit_signal(
                    None::<&str>,
                    WATCHER_PATH,
                    WATCHER,
                    "StatusNotifierHostRegistered",
                    &(),
                );
            }
            Work::Signal(message) => watch.signal(&message),
            Work::Command(command) => watch.command(command),
        }
        if watch.tray != sent {
            sent = watch.tray.clone();
            if out.send(Update::Tray(Arc::new(sent.clone()))).is_err() {
                break;
            }
        }
    }
    Ok(())
}
