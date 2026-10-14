use std::{
    collections::HashMap,
    rc::Rc,
    sync::atomic::{AtomicU32, Ordering},
    time::Instant,
};

use smithay::utils::{Logical, Point};

use crate::{ipc::ipc_window, motion::Slide, panel::{PageId, PanelKind}, state::Subline, surfaces::Memo};
use super::*;

pub use subline_shell::notify::{BANNER_TIME, NoteTouch, groups, plain};

pub type Note = subline_shell::notify::Note<NoteImage>;
pub type Notes = subline_shell::notify::Notes<NoteImage, Bus>;
/// A display's notification panel as it is shown and touched there.
pub type NotesView = subline_shell::notify::NotesView<Memo<(Point<i32, Logical>, i32, u64), Rc<PanelLayout>>>;

/// The notification name on the session bus.
#[derive(Default)]
pub struct Bus {
    pub(super) conn: Option<zbus::blocking::Connection>,
    /// The name is being asked for.
    pub(super) starting: bool,
    /// This session serves notifications (the device, or --notifications), as far as
    /// `notifications.server` lets it.
    pub serve: bool,
}

impl Subline {
    /// `reason` as the spec counts: 1 expired, 2 dismissed, 3 closed by the app.
    pub(super) fn notes_remove(&mut self, id: u32, reason: u32) {
        let before = self.notes.list.len();
        let was = self.notes_places(Instant::now());
        self.notes.list.retain(|n| n.id != id);
        self.layouts_changed();
        if let Some(was) = was {
            self.notes_close_gap(was);
        }
        if self.notes.banner.as_ref().is_some_and(|b| b.id == id) {
            self.notes.banner = None;
        }
        if self.notes.list.len() != before {
            self.notes_closed(id, reason);
        }
    }

    pub(super) fn notes_places(&mut self, now: Instant) -> Option<(HashMap<u32, f64>, f64)> {
        let (panel, layout) = self.notes_panel_now(now)?;
        let places = layout.cards.iter().map(|c| (self.notes.list[c.index].id, c.at.y as f64)).collect();
        Some((places, panel.size.h as f64))
    }

    pub(super) fn notes_close_gap(&mut self, (was, was_h): (HashMap<u32, f64>, f64)) {
        let now = Instant::now();
        let omega = self.recognizer.config.spring_omega;
        let Some((places, h)) = self.notes_places(now) else { return };
        for note in &mut self.notes.list {
            if let (Some(old), Some(new)) = (was.get(&note.id), places.get(&note.id)) {
                note.y.hold(note.y.value(now) + old - new);
                note.y.go(0.0, 0.0, now, omega);
            }
        }
        let height = self.desk().shell.panel.notes.height.value(now);
        self.desk_mut().shell.panel.notes.height.hold(height + was_h - h);
        self.desk_mut().shell.panel.notes.height.go(0.0, 0.0, now, omega);
        self.layouts_changed();
    }

    /// Numbered apart from the bus's notifications.
    pub fn notes_post(&mut self, app: &str, summary: &str, body: &str, icon: Option<String>) {
        static NEXT: AtomicU32 = AtomicU32::new(1 << 31);
        let now = Instant::now();
        let note = Note {
            id: NEXT.fetch_add(1, Ordering::Relaxed),
            app: app.to_owned(),
            image: None,
            icon,
            desktop: None,
            summary: summary.to_owned(),
            body: body.to_owned(),
            actions: Vec::new(),
            critical: false,
            transient: false,
            resident: false,
            expires: None,
            arrived: now,
            x: Slide::default(),
            y: Slide::default(),
        };
        self.notes_message(Message::Notify(note));
    }

    pub fn notes_clear(&mut self) {
        for id in self.notes.list.iter().map(|n| n.id).collect::<Vec<_>>() {
            self.notes_remove(id, 2);
        }
    }

    pub fn notes_activate(&mut self, id: u32, key: Option<String>) {
        let Some(note) = self.notes.list.iter().find(|n| n.id == id) else { return };
        let key = key.or_else(|| note.actions.iter().any(|(k, _)| k == "default").then(|| "default".to_owned()));
        let resident = note.resident;
        match key {
            Some(key) => {
                // Sent first so the app can bring its window forward when it acts.
                let token = self.protocols.activation.create_external_token(None).0.to_string();
                if let Some(conn) = &self.notes.server.conn
                    && let Err(err) = conn.emit_signal(None::<&str>, PATH, IFACE, "ActivationToken", &(id, token.as_str()))
                {
                    tracing::warn!(%err, "ActivationToken");
                }
                if let Some(conn) = &self.notes.server.conn
                    && let Err(err) = conn.emit_signal(None::<&str>, PATH, IFACE, "ActionInvoked", &(id, key.as_str()))
                {
                    tracing::warn!(%err, "ActionInvoked");
                }
            }
            None => {
                let names: Vec<String> = [note.desktop.as_deref(), Some(note.app.as_str())].into_iter().flatten().map(str::to_lowercase).collect();
                let window = self.all_windows().find(|w| {
                    ipc_window(w).app_id.map(|a| a.to_lowercase()).is_some_and(|a| names.iter().any(|n| *n == a || a.rsplit('.').next() == Some(n)))
                });
                if let Some(window) = window.cloned() {
                    self.go_to_window(&window);
                }
            }
        }
        if !resident {
            self.notes_remove(id, 2);
        }
        if self.desk().shell.panel.shown(PanelKind::Notifications) {
            self.displays.desk_mut().shell.panel.settle(PanelKind::Notifications, false, Instant::now(), self.recognizer.config.spring_omega);
        }
    }

    pub fn notes_tick(&mut self, now: Instant) {
        let omega = self.recognizer.config.spring_omega;
        for note in &mut self.notes.list {
            note.y.settled(now, crate::motion::SETTLED_PX);
        }
        for panel in self.panels_mut() {
            panel.notes.height.settled(now, crate::motion::SETTLED_PX);
        }
        for id in self.notes.expired(now) {
            self.notes_remove(id, 1);
        }
        for id in self.notes.swiped_off(now, crate::motion::SETTLED_PX) {
            self.notes_remove(id, 2);
        }
        let held = self.panels().any(|p| p.notes.touch.as_ref().is_some_and(|t| t.banner));
        // Banners come up on the display with the keyboard.
        let panel = self.keyboard_index().map_or(&self.desk().shell.panel, |k| self.panel_of_display(k)).showing(PageId::Notifications);
        if let Some(id) = self.notes.banner_tick(held, panel, now, omega) {
            self.notes_remove(id, 1);
        }
        let groups = groups(&self.notes);
        let mut open = false;
        for panel in self.panels_mut() {
            let shown = panel.shown(PanelKind::Notifications);
            open |= shown;
            panel.notes.tick_groups(shown, &groups, now);
        }
        if open {
            for here in (0..self.displays.list.len()).filter_map(|i| self.here(i)).collect::<Vec<_>>() {
                self.with_panel(&here, false, |panel, cx, kit, paint, _| panel.notes_clamp(cx, kit, paint, now));
            }
        }
        for panel in self.panels_mut() {
            panel.notes.scroll.slide.settled(now, crate::motion::SETTLED_PX);
        }
    }

    pub fn notes_animating(&self) -> bool {
        self.notes.animating() || self.panels().any(|p| p.notes.animating())
    }

    pub fn notes_state(&self) -> (Vec<subline_ipc::Notification>, Option<u32>) {
        let list = self.notes.list.iter().map(|n| subline_ipc::Notification { id: n.id, app: n.app.clone(), summary: n.summary.clone(), body: n.body.clone() }).collect();
        (list, self.notes.banner.as_ref().filter(|b| b.reveal.is_open()).map(|b| b.id))
    }
}
