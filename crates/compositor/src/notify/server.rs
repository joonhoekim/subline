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

use crate::{motion::{Reveal, Slide}, panel::PageId, state::Subline};
use super::*;

pub(super) const PATH: &str = "/org/freedesktop/Notifications";
pub(super) const IFACE: &str = "org.freedesktop.Notifications";

pub enum Message {
    Notify(Note),
    Close(u32),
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
    fn notify(
        &self,
        app_name: String,
        replaces_id: u32,
        app_icon: String,
        summary: String,
        body: String,
        actions: Vec<String>,
        hints: HashMap<String, OwnedValue>,
        expire_timeout: i32,
    ) -> u32 {
        let id = if replaces_id != 0 { replaces_id } else { self.next.fetch_add(1, Ordering::Relaxed) };
        let text = |key: &str| hints.get(key).and_then(|v| v.downcast_ref::<&str>().ok()).filter(|s| !s.is_empty()).map(str::to_owned);
        let flag = |key: &str| hints.get(key).and_then(|v| v.downcast_ref::<bool>().ok()).unwrap_or(false);
        let now = Instant::now();
        let image = ["image-data", "image_data", "icon_data"].iter().find_map(|key| hints.get(*key)).and_then(|v| image_data(v));
        let icon = text("image-path").or_else(|| text("image_path")).or(Some(app_icon).filter(|s| !s.is_empty()));
        let note = Note {
            id,
            app: app_name,
            image,
            icon: icon.map(|s| s.strip_prefix("file://").map(str::to_owned).unwrap_or(s)),
            desktop: text("desktop-entry"),
            summary: plain(&summary),
            body: plain(&body),
            actions: actions.chunks_exact(2).map(|p| (p[0].clone(), p[1].clone())).collect(),
            critical: hints.get("urgency").and_then(|v| v.downcast_ref::<u8>().ok()) == Some(2),
            transient: flag("transient"),
            resident: flag("resident"),
            expires: (expire_timeout > 0).then(|| now + Duration::from_millis(expire_timeout as u64)),
            arrived: now,
            x: Slide::default(),
            y: Slide::default(),
        };
        let _ = self.tx.lock().unwrap().send(Message::Notify(note));
        id
    }

    fn close_notification(&self, id: u32) {
        let _ = self.tx.lock().unwrap().send(Message::Close(id));
    }

    fn get_server_information(&self) -> (&'static str, &'static str, &'static str, &'static str) {
        ("subline", "subline", env!("CARGO_PKG_VERSION"), "1.2")
    }
}

/// Bodies may carry the spec's small markup even when it is not asked for; it is shown as text.
pub(super) fn plain(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut in_tag = false;
    for c in text.chars() {
        match c {
            '<' => in_tag = true,
            '>' if in_tag => in_tag = false,
            _ if !in_tag => out.push(c),
            _ => {}
        }
    }
    out.replace("&lt;", "<").replace("&gt;", ">").replace("&quot;", "\"").replace("&apos;", "'").replace("&amp;", "&").trim().to_owned()
}

impl Subline {
    /// Takes the session bus's notification name on a thread of its own, so a slow bus does not
    /// hold up the frames; another server holding it is left alone.
    fn notes_start(&mut self, handle: &LoopHandle<'static, crate::state::State>) {
        let (tx, rx) = channel::channel();
        let server = Server { next: AtomicU32::new(1), tx: Mutex::new(tx.clone()) };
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
        self.notes.starting = true;
        let spawned = std::thread::Builder::new().name("notifications".into()).spawn(move || {
            let conn = zbus::blocking::connection::Builder::session().and_then(|b| b.serve_at(PATH, server)).and_then(|b| b.name(IFACE)).and_then(|b| b.build());
            let _ = tx.send(Message::Served(conn));
        });
        if spawned.is_err() {
            self.notes.starting = false;
        }
    }

    fn notes_wanted(&self) -> bool {
        self.notes.serve && self.settings.flag("notifications.server")
    }

    fn notes_served(&mut self, conn: zbus::Result<zbus::blocking::Connection>) {
        self.notes.starting = false;
        match conn {
            Ok(conn) if self.notes_wanted() => {
                tracing::info!("notification server");
                self.notes.conn = Some(conn);
            }
            Ok(_) => {}
            Err(err) => tracing::warn!(%err, "no notification server"),
        }
    }

    /// Holds the notification name while this session serves notifications and the settings
    /// say so; let go, another daemon may take it.
    pub fn notes_follow(&mut self) {
        let want = self.notes_wanted();
        if want && self.notes.conn.is_none() && !self.notes.starting {
            let handle = self.loop_handle.clone();
            self.notes_start(&handle);
        } else if !want && self.notes.conn.take().is_some() {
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
                self.notes.list.retain(|n| n.id != id);
                let show = (!self.notes.quiet || note.critical) && !self.desk().shell.panel.showing(PageId::Notifications);
                let critical = note.critical;
                self.notes.list.insert(0, note);
                for gone in self.notes.list.split_off(KEPT.min(self.notes.list.len())) {
                    self.notes_closed(gone.id, 1);
                }
                if show {
                    let reveal = match self.notes.banner.take() {
                        Some(b) => b.reveal,
                        None => Reveal::at(0.0),
                    };
                    let mut banner = Banner { id, reveal, until: (!critical).then(|| now + BANNER_TIME) };
                    banner.reveal.go(true, 0.0, now, self.recognizer.config.spring_omega);
                    if let Some(until) = banner.until {
                        self.wake_at(until);
                    }
                    self.notes.banner = Some(banner);
                } else if self.notes.list[0].transient {
                    self.notes_remove(id, 1);
                }
                if let Some(at) = wake {
                    self.wake_at(at);
                }
            }
            Message::Close(id) => self.notes_remove(id, 3),
            Message::Served(conn) => self.notes_served(conn),
        }
        self.request_redraw();
    }

    pub(super) fn notes_closed(&self, id: u32, reason: u32) {
        if let Some(conn) = &self.notes.conn
            && let Err(err) = conn.emit_signal(None::<&str>, PATH, IFACE, "NotificationClosed", &(id, reason))
        {
            tracing::warn!(%err, "NotificationClosed");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn markup_is_shown_as_text() {
        assert_eq!(plain("<b>Done</b> &amp; saved to <i>~/a&lt;b&gt;</i> "), "Done & saved to ~/a<b>");
    }
}
