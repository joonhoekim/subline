//! Apps keeping the screen from idling and the machine from sleeping, while their request lasts.

use std::collections::HashMap;

use zbus::{
    ObjectServer,
    message::Header,
    zvariant::{OwnedObjectPath, OwnedValue},
};

use super::{Message, Tell, hold, sender};
use crate::state::Subline;

pub(super) const IFACE: &str = "org.freedesktop.impl.portal.Inhibit";

const LOGOUT: u32 = 1;
const USER_SWITCH: u32 = 2;
const SUSPEND: u32 = 4;
const IDLE: u32 = 8;

#[derive(Debug, Clone)]
pub struct Inhibit {
    pub handle: OwnedObjectPath,
    pub caller: String,
    pub app_id: String,
    pub flags: u32,
    /// Why, as the app says it; empty where it does not.
    pub reason: String,
}

impl Inhibit {
    /// The screen is kept from idling, and the machine from sleeping with it.
    pub fn idle(&self) -> bool {
        self.flags & IDLE != 0
    }
}

#[derive(Debug, Default)]
pub struct Inhibits(Vec<Inhibit>);

impl Inhibits {
    /// An app keeps the screen from idling.
    pub fn idle(&self) -> bool {
        self.0.iter().any(Inhibit::idle)
    }

    /// An app keeps the machine from sleeping by itself.
    pub fn suspend(&self) -> bool {
        self.0.iter().any(|i| i.flags & SUSPEND != 0)
    }

    /// Those that keep the screen on or the machine awake.
    pub fn awake(&self) -> Vec<Inhibit> {
        self.0
            .iter()
            .filter(|i| i.flags & (IDLE | SUSPEND) != 0)
            .cloned()
            .collect()
    }

    pub(super) fn of_caller(&self, caller: &str) -> Vec<OwnedObjectPath> {
        self.0
            .iter()
            .filter(|i| i.caller == caller)
            .map(|i| i.handle.clone())
            .collect()
    }

    /// Whether there was one at `path`.
    pub(super) fn remove(&mut self, path: &OwnedObjectPath) -> bool {
        let before = self.0.len();
        self.0.retain(|i| &i.handle != path);
        self.0.len() != before
    }

    /// "app-id: idle, suspend", each with the flags it holds.
    pub fn names(&self) -> Vec<String> {
        self.0
            .iter()
            .map(|i| {
                let flags: Vec<&str> = [
                    (IDLE, "idle"),
                    (SUSPEND, "suspend"),
                    (LOGOUT, "logout"),
                    (USER_SWITCH, "user-switch"),
                ]
                .into_iter()
                .filter(|(f, _)| i.flags & f != 0)
                .map(|(_, n)| n)
                .collect();
                format!("{}: {}", i.app_id, flags.join(", "))
            })
            .collect()
    }
}

pub(super) struct Backend(pub(super) Tell);

#[zbus::interface(name = "org.freedesktop.impl.portal.Inhibit")]
impl Backend {
    // The arguments are the portal method's, in the order the D-Bus signature gives them.
    #[allow(clippy::too_many_arguments)]
    async fn inhibit(
        &self,
        handle: OwnedObjectPath,
        app_id: String,
        _window: String,
        flags: u32,
        options: HashMap<String, OwnedValue>,
        #[zbus(header)] header: Header<'_>,
        #[zbus(object_server)] server: &ObjectServer,
    ) {
        if hold(server, &handle, super::Request(self.0.clone())).await {
            self.0.send(Message::Inhibit(Inhibit {
                handle,
                caller: sender(&header),
                app_id,
                flags,
                reason: super::shortcuts::text(&options, "reason").unwrap_or_default(),
            }));
        }
    }

    async fn create_monitor(
        &self,
        _handle: OwnedObjectPath,
        session_handle: OwnedObjectPath,
        _app_id: String,
        _window: String,
        #[zbus(header)] header: Header<'_>,
        #[zbus(object_server)] server: &ObjectServer,
    ) -> u32 {
        if !hold(server, &session_handle, super::Session(self.0.clone())).await {
            return 2;
        }
        self.0.send(Message::Monitor {
            session: session_handle,
            caller: sender(&header),
        });
        0
    }

    fn query_end_response(&self, _session_handle: OwnedObjectPath) {}

    #[zbus(property, name = "version")]
    fn version(&self) -> u32 {
        3
    }
}

impl Subline {
    pub(super) fn portal_inhibit(&mut self, inhibit: Inhibit) {
        tracing::info!(
            app_id = inhibit.app_id,
            flags = inhibit.flags,
            "portal inhibit"
        );
        self.portal.inhibits.0.push(inhibit);
        self.power_event(subline_power::Event::Tick);
    }
}
