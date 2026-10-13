use std::{
    collections::HashMap,
    rc::Rc,
    sync::atomic::{AtomicU32, Ordering},
    time::{Duration, Instant},
};

use smithay::utils::{Logical, Point};

use crate::{ipc::ipc_window, motion::{Reveal, Scroller, Slide}, panel::{PageId, PanelKind}, state::Subline, surfaces::Memo};
use super::*;

pub(super) const REVEAL_SETTLED: f64 = 0.002;
pub(super) const BANNER_TIME: Duration = Duration::from_secs(5);
pub(super) const KEPT: usize = 50;

pub struct Note {
    pub id: u32,
    pub(super) app: String,
    /// Sent as pixels (image-data); before the icon named or at a path.
    pub(super) image: Option<NoteImage>,
    pub(super) icon: Option<String>,
    pub(super) desktop: Option<String>,
    pub(super) summary: String,
    pub(super) body: String,
    /// (key, label); "default" is what a tap on the card does.
    pub(super) actions: Vec<(String, String)>,
    pub(super) critical: bool,
    pub(super) transient: bool,
    pub(super) resident: bool,
    pub(super) expires: Option<Instant>,
    pub(super) arrived: Instant,
    pub(super) x: Slide,
    /// Down from its place in the panel, after a card above it went (logical px).
    pub(super) y: Slide,
}

impl Note {
    pub(super) fn buttons(&self) -> impl Iterator<Item = &(String, String)> {
        self.actions.iter().filter(|(key, _)| key != "default").take(3)
    }

    pub(super) fn group(&self) -> String {
        self.desktop.as_deref().unwrap_or(&self.app).to_lowercase()
    }
}

#[derive(Default)]
pub struct Notes {
    /// Newest first.
    pub list: Vec<Note>,
    pub(super) conn: Option<zbus::blocking::Connection>,
    /// This session serves notifications (the device, or --notifications), as far as
    /// `notifications.server` lets it.
    pub serve: bool,
    pub(super) banner: Option<Banner>,
    pub quiet: bool,
}

/// A display's notification panel as it is shown and touched there.
#[derive(Default)]
pub struct NotesView {
    /// On the panel, or on the banner where the banner is.
    pub(super) touch: Option<NoteTouch>,
    /// Logical px.
    pub(super) scroll: Scroller,
    /// Groups opened in the panel, by key: 1 laid out, 0 stacked. One not here is stacked.
    pub(super) groups: HashMap<String, Slide>,
    /// Taller than its cards need, after one went: the panel's bottom follows the cards up.
    pub(super) height: Slide,
    pub(super) layout: Memo<(Point<i32, Logical>, i32, u64), Rc<PanelLayout>>,
}

pub(super) struct Banner {
    pub(super) id: u32,
    pub(super) reveal: Reveal,
    pub(super) until: Option<Instant>,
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

    pub(super) fn notes_activate(&mut self, id: u32, key: Option<String>) {
        let Some(note) = self.notes.list.iter().find(|n| n.id == id) else { return };
        let key = key.or_else(|| note.actions.iter().any(|(k, _)| k == "default").then(|| "default".to_owned()));
        let resident = note.resident;
        match key {
            Some(key) => {
                // Sent first so the app can bring its window forward when it acts.
                let token = self.protocols.activation.create_external_token(None).0.to_string();
                if let Some(conn) = &self.notes.conn
                    && let Err(err) = conn.emit_signal(None::<&str>, PATH, IFACE, "ActivationToken", &(id, token.as_str()))
                {
                    tracing::warn!(%err, "ActivationToken");
                }
                if let Some(conn) = &self.notes.conn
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
        let expired: Vec<u32> = self.notes.list.iter().filter(|n| n.expires.is_some_and(|e| e <= now)).map(|n| n.id).collect();
        for id in expired {
            self.notes_remove(id, 1);
        }
        let swiped: Vec<u32> = self.notes.list.iter_mut().filter_map(|n| (n.x.settled(now, crate::motion::SETTLED_PX) && n.x.target != 0.0).then_some(n.id)).collect();
        for id in swiped {
            self.notes_remove(id, 2);
        }
        let held = self.panels().any(|p| p.notes.touch.as_ref().is_some_and(|t| t.banner));
        // Banners come up on the display with the keyboard.
        let panel = self.keyboard_index().map_or(&self.desk().shell.panel, |k| self.panel_of_screen(k)).showing(PageId::Notifications);
        if let Some(banner) = &mut self.notes.banner {
            if !held && (panel || banner.until.is_some_and(|u| u <= now)) && banner.reveal.is_open() {
                banner.reveal.go(false, 0.0, now, omega);
            }
            if banner.reveal.settled(now, REVEAL_SETTLED) && banner.reveal.target() == 0.0 {
                let id = banner.id;
                self.notes.banner = None;
                if self.notes.list.iter().any(|n| n.id == id && n.transient) {
                    self.notes_remove(id, 1);
                }
            }
        }
        let groups = self.notes_groups();
        let mut open = false;
        for panel in self.panels_mut() {
            let shown = panel.shown(PanelKind::Notifications);
            open |= shown;
            panel.notes.groups.retain(|key, open| {
                let settled = open.settled(now, REVEAL_SETTLED);
                shown && !(settled && open.target == 0.0) && groups.iter().any(|(k, members)| k == key && members.len() > 1)
            });
            if !shown {
                panel.notes.scroll = Scroller::default();
            }
        }
        if open {
            self.on_each_display(|state| {
                if state.desk().shell.panel.shown(PanelKind::Notifications)
                    && state.desk().shell.panel.notes.touch.as_ref().is_none_or(|t| t.banner)
                    && let Some((_, layout)) = state.notes_panel_now(now)
                    && state.desk().shell.panel.notes.scroll.slide.target > layout.scroll_max
                {
                    state.desk_mut().shell.panel.notes.scroll.slide.go(layout.scroll_max, 0.0, now, omega);
                }
            });
        }
        for panel in self.panels_mut() {
            panel.notes.scroll.slide.settled(now, crate::motion::SETTLED_PX);
        }
    }

    pub fn notes_animating(&self) -> bool {
        self.notes.banner.as_ref().is_some_and(|b| b.reveal.is_moving())
            || self.notes.list.iter().any(|n| n.x.motion.is_moving() || n.y.motion.is_moving())
            || self.panels().any(|p| {
                let v = &p.notes;
                v.scroll.slide.motion.is_moving() || v.groups.values().any(|g| g.motion.is_moving()) || v.height.motion.is_moving()
            })
    }

    pub(super) fn notes_groups(&self) -> Vec<(String, Vec<usize>)> {
        let mut groups: Vec<(String, Vec<usize>)> = Vec::new();
        for (index, note) in self.notes.list.iter().enumerate() {
            let key = note.group();
            match groups.iter_mut().find(|(k, _)| *k == key) {
                Some((_, members)) => members.push(index),
                None => groups.push((key, vec![index])),
            }
        }
        groups
    }

    pub(super) fn notes_open_group(&mut self, key: String, open: bool) {
        let (now, omega) = (Instant::now(), self.recognizer.config.spring_omega);
        self.desk_mut().shell.panel.notes.groups.entry(key).or_insert_with(|| Slide::at(0.0)).go(if open { 1.0 } else { 0.0 }, 0.0, now, omega);
    }

    pub fn notes_state(&self) -> (Vec<subline_ipc::Notification>, Option<u32>) {
        let list = self.notes.list.iter().map(|n| subline_ipc::Notification { id: n.id, app: n.app.clone(), summary: n.summary.clone(), body: n.body.clone() }).collect();
        (list, self.notes.banner.as_ref().filter(|b| b.reveal.is_open()).map(|b| b.id))
    }
}
