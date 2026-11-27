//! The xdg-desktop-portal backend for what only the compositor knows: setting the background
//! picture (Files' "Set as Background"), the appearance apps follow (dark style, accent), apps
//! keeping the screen and the machine awake (Inhibit), and apps' global shortcuts. The portal
//! finds it through `subline.portal`.
//!
//! One thread serves it on the session bus. What it hears comes to the compositor over a calloop
//! channel; a call that needs the compositor's answer carries a channel of its own back. What
//! the compositor tells apps goes to the thread as something to do with the bus.

mod inhibit;
mod settings;
pub mod shortcuts;
mod wallpaper;

use std::sync::{Arc, Mutex, mpsc};

use smithay::reexports::calloop::channel;
use zbus::{
    ObjectServer,
    blocking::Connection,
    message::Header,
    object_server::SignalEmitter,
    zvariant::{OwnedObjectPath, Value},
};

use crate::state::Subline;

pub use settings::Appearance;

const NAME: &str = "org.freedesktop.impl.portal.desktop.subline";
const PATH: &str = "/org/freedesktop/portal/desktop";

/// What the portal thread heard, for the compositor.
pub enum Message {
    Served,
    Inhibit(inhibit::Inhibit),
    Monitor {
        session: OwnedObjectPath,
        caller: String,
    },
    Shortcuts(shortcuts::Message),
    /// A request or session the portal closed.
    Closed(OwnedObjectPath),
    /// A connection left the bus.
    Gone(String),
}

/// Something to do with the bus, on the portal thread.
type Out = Box<dyn FnOnce(&Connection) + Send>;

/// The way to the compositor, for the interfaces on the portal thread.
#[derive(Clone)]
pub(crate) struct Tell(Arc<Mutex<channel::Sender<Message>>>);

impl Tell {
    fn send(&self, message: Message) {
        let _ = self.0.lock().unwrap().send(message);
    }
}

fn sender(header: &Header<'_>) -> String {
    header.sender().map(|s| s.to_string()).unwrap_or_default()
}

#[derive(Default)]
pub struct Portal {
    out: Option<mpsc::Sender<Out>>,
    appearance: Arc<Mutex<Appearance>>,
    pub inhibits: inhibit::Inhibits,
    /// Sessions told whether the screen is locked, with who asked.
    monitors: Vec<(OwnedObjectPath, String)>,
    pub shortcuts: shortcuts::Shortcuts,
    served: bool,
}

/// A request that holds until it is closed (an inhibit).
struct Request(Tell);

#[zbus::interface(name = "org.freedesktop.impl.portal.Request")]
impl Request {
    fn close(&self, #[zbus(header)] header: Header<'_>) {
        if let Some(path) = header.path() {
            self.0.send(Message::Closed(path.to_owned().into()));
        }
    }
}

struct Session(Tell);

#[zbus::interface(name = "org.freedesktop.impl.portal.Session")]
impl Session {
    fn close(&self, #[zbus(header)] header: Header<'_>) {
        if let Some(path) = header.path() {
            self.0.send(Message::Closed(path.to_owned().into()));
        }
    }

    #[zbus(signal)]
    async fn closed(emitter: &SignalEmitter<'_>) -> zbus::Result<()>;

    #[zbus(property, name = "version")]
    fn version(&self) -> u32 {
        1
    }
}

/// Serves `object` at `path` from inside a call, for as long as it is not taken away.
async fn hold<T: zbus::object_server::Interface>(
    server: &ObjectServer,
    path: &OwnedObjectPath,
    object: T,
) -> bool {
    match server.at(path.as_ref(), object).await {
        Ok(added) => added,
        Err(err) => {
            tracing::warn!(%err, %path, "portal object");
            false
        }
    }
}

/// Hears connections leave the bus; the portal's requests and sessions go with theirs.
fn watch_gone(conn: &Connection, tell: Tell) {
    let conn = conn.clone();
    let _ = std::thread::Builder::new()
        .name("portal-gone".into())
        .spawn(move || {
            let Ok(proxy) = zbus::blocking::fdo::DBusProxy::new(&conn) else {
                return;
            };
            let Ok(changes) = proxy.receive_name_owner_changed() else {
                return;
            };
            for change in changes {
                let Ok(args) = change.args() else { continue };
                if args.new_owner().is_none() && args.name().starts_with(':') {
                    tell.send(Message::Gone(args.name().to_string()));
                }
            }
        });
}

impl Subline {
    /// Serves the backend on the session bus for as long as the compositor runs.
    pub fn portal_start(&mut self) {
        let (tx, rx) = channel::channel();
        let inserted = self.loop_handle.insert_source(rx, |event, _, state| {
            if let channel::Event::Msg(message) = event {
                state.portal_message(message);
            }
        });
        if inserted.is_err() {
            return;
        }
        let (out, todo) = mpsc::channel::<Out>();
        self.portal.out = Some(out);
        let tell = Tell(Arc::new(Mutex::new(tx)));
        let appearance = self.portal.appearance.clone();
        let spawned = std::thread::Builder::new()
            .name("portal".into())
            .spawn(move || {
                let built = zbus::blocking::connection::Builder::session()
                    .and_then(|b| b.serve_at(PATH, wallpaper::Wallpaper))
                    .and_then(|b| b.serve_at(PATH, settings::Settings(appearance)))
                    .and_then(|b| b.serve_at(PATH, inhibit::Backend(tell.clone())))
                    .and_then(|b| b.serve_at(PATH, shortcuts::Backend(tell.clone())))
                    .and_then(|b| b.name(NAME))
                    .and_then(|b| b.build());
                match built {
                    Ok(conn) => {
                        watch_gone(&conn, tell.clone());
                        tell.send(Message::Served);
                        for f in todo {
                            f(&conn);
                        }
                    }
                    Err(err) => tracing::warn!(%err, "no portal backend"),
                }
            });
        if let Err(err) = spawned {
            tracing::warn!(%err, "no portal backend");
        }
    }

    /// `f` with the bus, on the portal thread; nothing without the backend.
    fn portal_do(&self, f: impl FnOnce(&Connection) + Send + 'static) {
        if let Some(out) = &self.portal.out {
            let _ = out.send(Box::new(f));
        }
    }

    /// A signal of the backend's, to whoever listens.
    fn portal_signal<B>(
        &self,
        path: OwnedObjectPath,
        iface: &'static str,
        member: &'static str,
        body: B,
    ) where
        B: serde::Serialize + zbus::zvariant::DynamicType + Send + 'static,
    {
        self.portal_do(move |conn| {
            if let Err(err) = conn.emit_signal(None::<()>, &path, iface, member, &body) {
                tracing::warn!(%err, member, "portal signal");
            }
        });
    }

    /// Takes away the request or session at `path`.
    fn portal_drop(&self, path: OwnedObjectPath) {
        self.portal_do(move |conn| {
            let server = conn.object_server();
            let _ = server.remove::<Request, _>(&path);
            if server.remove::<Session, _>(&path).unwrap_or(false) {
                let _ = conn.emit_signal(
                    None::<()>,
                    &path,
                    "org.freedesktop.impl.portal.Session",
                    "Closed",
                    &(),
                );
            }
        });
    }

    fn portal_message(&mut self, message: Message) {
        match message {
            Message::Served => {
                self.portal.served = true;
                tracing::info!("portal backend");
            }
            Message::Inhibit(inhibit) => self.portal_inhibit(inhibit),
            Message::Monitor { session, caller } => {
                let locked = self.lock.locked();
                self.portal.monitors.push((session.clone(), caller));
                self.portal_monitor_tell(session, locked);
            }
            Message::Shortcuts(message) => self.portal_shortcuts(message),
            Message::Closed(path) => {
                self.portal_closed(&path);
                self.portal_drop(path);
            }
            Message::Gone(name) => {
                let mut paths = self.portal.inhibits.of_caller(&name);
                paths.extend(
                    self.portal
                        .monitors
                        .iter()
                        .filter(|(_, c)| *c == name)
                        .map(|(p, _)| p.clone()),
                );
                paths.extend(self.portal.shortcuts.sessions_of(&name));
                for path in paths {
                    self.portal_closed(&path);
                    self.portal_drop(path);
                }
            }
        }
    }

    /// What `path` stood for ends.
    fn portal_closed(&mut self, path: &OwnedObjectPath) {
        if self.portal.inhibits.remove(path) {
            self.power_event(subline_power::Event::Tick);
        }
        self.portal.monitors.retain(|(p, _)| p != path);
        self.portal.shortcuts.session_closed(path);
    }

    /// The appearance the settings ask for; apps listening hear what changed.
    pub fn portal_appearance(&mut self, dark: bool, accent: [u8; 3]) {
        let new = Appearance::new(dark, accent);
        let old = std::mem::replace(&mut *self.portal.appearance.lock().unwrap(), new);
        if old == new {
            return;
        }
        for ((key, value), (_, was)) in new.values().into_iter().zip(old.values()) {
            if value != was {
                self.portal_signal(
                    PATH.try_into().unwrap(),
                    settings::SETTINGS,
                    "SettingChanged",
                    (settings::APPEARANCE, key, Value::from(value)),
                );
            }
        }
    }

    /// The session locked or let go: the portal's monitors hear it.
    pub fn portal_locked(&mut self, locked: bool) {
        for (session, _) in self.portal.monitors.clone() {
            self.portal_monitor_tell(session, locked);
        }
    }

    fn portal_monitor_tell(&self, session: OwnedObjectPath, locked: bool) {
        let state: std::collections::HashMap<&str, Value> = [
            ("screensaver-active", Value::from(locked)),
            ("session-state", Value::from(1u32)),
        ]
        .into();
        let state: std::collections::HashMap<String, zbus::zvariant::OwnedValue> = state
            .into_iter()
            .map(|(k, v)| {
                (
                    k.to_owned(),
                    zbus::zvariant::OwnedValue::try_from(v).expect("no fds"),
                )
            })
            .collect();
        self.portal_signal(
            PATH.try_into().unwrap(),
            inhibit::IFACE,
            "StateChanged",
            (session, state),
        );
    }
}
