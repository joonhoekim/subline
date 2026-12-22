use std::{
    collections::HashMap,
    sync::{
        Mutex,
        atomic::{AtomicU32, Ordering},
    },
    time::{Duration, Instant},
};

use smithay::reexports::calloop::{LoopHandle, channel};
use zbus::zvariant::OwnedValue;

use super::*;
use crate::{motion::Slide, panel::PageId, state::Subline};

pub(super) const PATH: &str = "/org/freedesktop/Notifications";
pub(super) const IFACE: &str = "org.freedesktop.Notifications";

pub enum Message {
    Notify(Box<Note>),
    Close(u32),
    /// A note was acted on whose sender had left the bus.
    SenderGone(Sent),
    /// The name taken (or not), from the thread that asked the bus for it.
    Served(zbus::Result<zbus::blocking::Connection>),
}

pub(super) struct Server {
    pub(super) next: AtomicU32,
    pub(super) tx: Mutex<channel::Sender<Message>>,
}

#[zbus::interface(name = "org.freedesktop.Notifications")]
impl Server {
    fn get_capabilities(&self) -> Vec<&'static str> {
        vec!["body", "actions", "persistence", "icon-static"]
    }

    #[allow(clippy::too_many_arguments)]
    async fn notify(
        &self,
        app_name: String,
        replaces_id: u32,
        app_icon: String,
        summary: String,
        body: String,
        actions: Vec<String>,
        hints: HashMap<String, OwnedValue>,
        expire_timeout: i32,
        #[zbus(header)] header: zbus::message::Header<'_>,
        #[zbus(connection)] conn: &zbus::Connection,
    ) -> u32 {
        // Asked now, while the sender (notify-send, say) is still there.
        let pid = match (header.sender(), zbus::fdo::DBusProxy::new(conn).await) {
            (Some(sender), Ok(bus)) => bus
                .get_connection_unix_process_id(sender.clone().into())
                .await
                .ok(),
            _ => None,
        };
        let id = if replaces_id != 0 {
            replaces_id
        } else {
            self.next.fetch_add(1, Ordering::Relaxed)
        };
        let text = |key: &str| {
            hints
                .get(key)
                .and_then(|v| v.downcast_ref::<&str>().ok())
                .filter(|s| !s.is_empty())
                .map(str::to_owned)
        };
        let flag = |key: &str| {
            hints
                .get(key)
                .and_then(|v| v.downcast_ref::<bool>().ok())
                .unwrap_or(false)
        };
        // Volume and brightness scripts send a value with these to stand in for an OSD.
        let synchronous = [
            "synchronous",
            "x-canonical-private-synchronous",
            "private-synchronous",
            "x-dunst-stack-tag",
        ]
        .iter()
        .any(|key| hints.contains_key(*key));
        let progress = hints
            .get("value")
            .and_then(int)
            .filter(|_| !synchronous)
            .map(|v| v.clamp(0, 100) as u8);
        let now = Instant::now();
        let image = ["image-data", "image_data", "icon_data"]
            .iter()
            .find_map(|key| hints.get(*key))
            .and_then(|v| image_data(v));
        let icon = text("image-path")
            .or_else(|| text("image_path"))
            .or(Some(app_icon).filter(|s| !s.is_empty()));
        let note = Note {
            id,
            app: app_name,
            image,
            icon: icon.map(|s| s.strip_prefix("file://").map(str::to_owned).unwrap_or(s)),
            desktop: text("desktop-entry"),
            pid,
            sender: header.sender().map(|s| s.to_string()),
            summary: plain(&summary),
            body: plain(&body),
            actions: actions
                .as_chunks::<2>()
                .0
                .iter()
                .map(|p| (p[0].clone(), p[1].clone()))
                .collect(),
            critical: hints
                .get("urgency")
                .and_then(|v| v.downcast_ref::<u8>().ok())
                == Some(2),
            transient: flag("transient"),
            resident: flag("resident"),
            urgent: false,
            progress,
            expires: (expire_timeout > 0)
                .then(|| now + Duration::from_millis(expire_timeout as u64)),
            arrived: now,
            came: subline_desktop::time::epoch(),
            answer: None,
            x: Slide::default(),
            y: Slide::default(),
        };
        let _ = self
            .tx
            .lock()
            .unwrap()
            .send(Message::Notify(Box::new(note)));
        id
    }

    fn close_notification(&self, id: u32) {
        let _ = self.tx.lock().unwrap().send(Message::Close(id));
    }

    fn get_server_information(&self) -> (&'static str, &'static str, &'static str, &'static str) {
        ("subline", "subline", env!("CARGO_PKG_VERSION"), "1.2")
    }
}

/// A hint's integer, whichever width the app sent it in.
fn int(value: &OwnedValue) -> Option<i64> {
    let wide = |v: u64| i64::try_from(v).unwrap_or(i64::MAX);
    value
        .downcast_ref::<i32>()
        .map(i64::from)
        .or_else(|_| value.downcast_ref::<u32>().map(i64::from))
        .or_else(|_| value.downcast_ref::<i64>())
        .or_else(|_| value.downcast_ref::<u64>().map(wide))
        .or_else(|_| value.downcast_ref::<i16>().map(i64::from))
        .or_else(|_| value.downcast_ref::<u16>().map(i64::from))
        .or_else(|_| value.downcast_ref::<u8>().map(i64::from))
        .ok()
}

impl Subline {
    /// Takes the session bus's notification name on a thread of its own, so a slow bus does not
    /// hold up the frames; another server holding it is left alone.
    fn notes_start(&mut self, handle: &LoopHandle<'static, crate::state::State>) {
        let (tx, rx) = channel::channel();
        let server = Server {
            next: AtomicU32::new(1),
            tx: Mutex::new(tx.clone()),
        };
        if handle
            .insert_source(rx, |event, _, state| {
                if let channel::Event::Msg(message) = event {
                    state.notes_message(message);
                }
            })
            .is_err()
        {
            return;
        }
        self.notes.bus.starting = true;
        self.notes.bus.tx = Some(tx.clone());
        let spawned = std::thread::Builder::new()
            .name("notifications".into())
            .spawn(move || {
                let conn = zbus::blocking::connection::Builder::session()
                    .and_then(|b| b.serve_at(PATH, server))
                    .and_then(|b| b.name(IFACE))
                    .and_then(|b| b.build());
                let _ = tx.send(Message::Served(conn));
            });
        if spawned.is_err() {
            self.notes.bus.starting = false;
        }
    }

    fn notes_wanted(&self) -> bool {
        self.notes.bus.serve && self.settings.flag("notifications.server")
    }

    fn notes_served(&mut self, conn: zbus::Result<zbus::blocking::Connection>) {
        self.notes.bus.starting = false;
        match conn {
            Ok(conn) if self.notes_wanted() => {
                tracing::info!("notification server");
                self.notes.bus.conn = Some(conn);
            }
            Ok(_) => {}
            Err(err) => tracing::warn!(%err, "no notification server"),
        }
    }

    /// Holds the notification name while this session serves notifications and the settings
    /// say so; let go, another daemon may take it.
    pub fn notes_follow(&mut self) {
        self.notes.stamps = self.settings.choice("notifications.time_format") == "absolute";
        let want = self.notes_wanted();
        if want && self.notes.bus.conn.is_none() && !self.notes.bus.starting {
            let handle = self.loop_handle.clone();
            self.notes_start(&handle);
        } else if !want && self.notes.bus.conn.take().is_some() {
            tracing::info!("notification server let go");
        }
    }

    pub(super) fn notes_message(&mut self, message: Message) {
        let now = Instant::now();
        self.layouts_changed();
        match message {
            Message::Notify(note) => {
                let id = note.id;
                tracing::debug!(id, app = note.app, summary = note.summary, "notification");
                let wake = note.expires;
                let show = self.notes.shows(
                    note.critical || note.urgent,
                    self.desk().shell.panel.showing(PageId::Notifications),
                );
                let critical = note.critical;
                let was = self.notes_places(now);
                let (listed, banner) = match self.notes.add(*note) {
                    Added::Listed(gone) => {
                        for gone in gone {
                            self.notes_closed(gone.id, 1);
                        }
                        (true, true)
                    }
                    Added::Ongoing(gone) => {
                        for gone in gone {
                            self.notes_closed(gone.id, 1);
                        }
                        (false, critical)
                    }
                    Added::Changed => (false, false),
                };
                if let Some(was) = was {
                    self.layouts_changed();
                    self.notes_slide_from(was);
                }
                if show && banner {
                    if let Some(until) =
                        self.notes
                            .banner_up(id, critical, now, self.recognizer.config.spring_omega)
                    {
                        self.wake_at(until);
                    }
                } else if listed && self.notes.list[0].transient {
                    self.notes_remove(id, 1);
                }
                if let Some(at) = wake {
                    self.wake_at(at);
                }
            }
            Message::SenderGone(sent) => self.notes_sender_gone(&sent),
            Message::Close(id) => self.notes_remove(id, 3),
            Message::Served(conn) => self.notes_served(conn),
        }
        self.request_redraw();
    }

    pub(super) fn notes_closed(&self, id: u32, reason: u32) {
        if let Some(conn) = &self.notes.bus.conn
            && let Err(err) = conn.emit_signal(
                None::<&str>,
                PATH,
                IFACE,
                "NotificationClosed",
                &(id, reason),
            )
        {
            tracing::warn!(%err, "NotificationClosed");
        }
    }
}
