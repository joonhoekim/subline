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
    /// When it came on the device's clock, seconds since the epoch.
    pub(super) came: i64,
    /// The shell's own question: what its buttons do, by key, in place of telling an app.
    pub(super) answer: Option<fn(&mut Subline, &str)>,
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
    pub(super) banner: Option<Banner>,
    pub quiet: bool,
    /// Cards tell the date and time a note came rather than how long ago.
    pub stamps: bool,
}

pub(super) struct Banner {
    pub(super) id: u32,
    pub(super) reveal: Reveal,
    pub(super) until: Option<Instant>,
}

impl Notes {
    /// `note` goes first, in place of one with its id; those past the kept number go and are
    /// returned.
    pub(super) fn add(&mut self, note: Note) -> Vec<Note> {
        self.list.retain(|n| n.id != note.id);
        self.list.insert(0, note);
        self.list.split_off(KEPT.min(self.list.len()))
    }

    /// Whether a new note shows its banner: not while quiet unless it is critical, nor over a
    /// panel of notifications.
    pub(super) fn shows(&self, critical: bool, panel: bool) -> bool {
        (!self.quiet || critical) && !panel
    }

    /// The banner shows note `id`, coming on from where the last one was; it goes by itself
    /// after a while unless critical. When it goes, if it does.
    pub(super) fn banner_up(&mut self, id: u32, critical: bool, now: Instant, omega: f64) -> Option<Instant> {
        let reveal = match self.banner.take() {
            Some(b) => b.reveal,
            None => Reveal::at(0.0),
        };
        let mut banner = Banner { id, reveal, until: (!critical).then(|| now + BANNER_TIME) };
        banner.reveal.go(true, 0.0, now, omega);
        let until = banner.until;
        self.banner = Some(banner);
        until
    }

    /// The banner goes away when its time is up or the panel shows, unless a finger holds it.
    /// The note it showed, once it is gone, if that was transient.
    pub(super) fn banner_tick(&mut self, held: bool, panel: bool, now: Instant, omega: f64) -> Option<u32> {
        let banner = self.banner.as_mut()?;
        if !held && (panel || banner.until.is_some_and(|u| u <= now)) && banner.reveal.is_open() {
            banner.reveal.go(false, 0.0, now, omega);
        }
        if banner.reveal.settled(now, REVEAL_SETTLED) && banner.reveal.target() == 0.0 {
            let id = banner.id;
            self.banner = None;
            return self.list.iter().any(|n| n.id == id && n.transient).then_some(id);
        }
        None
    }

    pub(super) fn expired(&self, now: Instant) -> Vec<u32> {
        self.list.iter().filter(|n| n.expires.is_some_and(|e| e <= now)).map(|n| n.id).collect()
    }

    /// The notes swiped all the way off.
    pub(super) fn swiped_off(&mut self, now: Instant, settled: f64) -> Vec<u32> {
        self.list.iter_mut().filter_map(|n| (n.x.settled(now, settled) && n.x.target != 0.0).then_some(n.id)).collect()
    }

    /// Each app's notes, as the lock screen tells them without what they say: its name, its
    /// entry, how many, how many came after `since`, how long since the last; the last one's
    /// title only when `titles`. In the panel's order.
    pub fn per_app(&self, since: Instant, now: Instant, titles: bool) -> Vec<crate::lock::AppNotes> {
        groups(self)
            .into_iter()
            .map(|(_, members)| {
                let first = &self.list[members[0]];
                crate::lock::AppNotes {
                    app: first.app.clone(),
                    desktop: first.desktop.clone(),
                    count: members.len(),
                    new: members.iter().filter(|&&i| self.list[i].arrived > since).count(),
                    ago: now.saturating_duration_since(first.arrived).as_secs(),
                    came: self.stamps.then_some(first.came),
                    summary: titles.then(|| plain(&first.summary).replace(['\n', '\r'], " ")).filter(|s| !s.is_empty()),
                }
            })
            .collect()
    }

    pub(super) fn animating(&self) -> bool {
        self.banner.as_ref().is_some_and(|b| b.reveal.is_moving()) || self.list.iter().any(|n| n.x.motion.is_moving() || n.y.motion.is_moving())
    }
}

/// The notes in groups by app, newest first, as the panel lists them.
pub(super) fn groups(notes: &Notes) -> Vec<(String, Vec<usize>)> {
    let mut groups: Vec<(String, Vec<usize>)> = Vec::new();
    for (index, note) in notes.list.iter().enumerate() {
        let key = note.group();
        match groups.iter_mut().find(|(k, _)| *k == key) {
            Some((_, members)) => members.push(index),
            None => groups.push((key, vec![index])),
        }
    }
    groups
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

impl NotesView {
    /// The notes the finger swipes: its card, or its stack's.
    pub(super) fn swiped(&self, notes: &Notes) -> Vec<u32> {
        let Some(touch) = &self.touch else { return Vec::new() };
        match &touch.stack {
            Some(group) => notes.list.iter().filter(|n| n.group() == *group).map(|n| n.id).collect(),
            None => touch.id.into_iter().collect(),
        }
    }

    /// A group opened (laid out) or folded back into its stack.
    pub(super) fn open_group(&mut self, key: String, open: bool, now: Instant, omega: f64) {
        self.groups.entry(key).or_insert_with(|| Slide::at(0.0)).go(if open { 1.0 } else { 0.0 }, 0.0, now, omega);
    }

    /// Groups the panel no longer shows, or that folded back or went down to one card, are
    /// forgotten; a panel not shown is scrolled back to the top.
    pub(super) fn tick_groups(&mut self, shown: bool, groups: &[(String, Vec<usize>)], now: Instant) {
        self.groups.retain(|key, open| {
            let settled = open.settled(now, REVEAL_SETTLED);
            shown && !(settled && open.target == 0.0) && groups.iter().any(|(k, members)| k == key && members.len() > 1)
        });
        if !shown {
            self.scroll = Scroller::default();
        }
    }

    pub(super) fn animating(&self) -> bool {
        self.scroll.slide.motion.is_moving() || self.groups.values().any(|g| g.motion.is_moving()) || self.height.motion.is_moving()
    }
}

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

    /// The shell asks: a button for each of `actions` (key, label), and `answer` does what the
    /// one pressed says. It stays until answered or put away.
    pub fn notes_post_asking(&mut self, app: &str, summary: &str, body: &str, actions: Vec<(String, String)>, answer: fn(&mut Subline, &str)) {
        self.notes_post_with(app, summary, body, None, actions, Some(answer));
    }

    /// Numbered apart from the bus's notifications.
    pub fn notes_post(&mut self, app: &str, summary: &str, body: &str, icon: Option<String>) {
        self.notes_post_with(app, summary, body, icon, Vec::new(), None);
    }

    fn notes_post_with(&mut self, app: &str, summary: &str, body: &str, icon: Option<String>, actions: Vec<(String, String)>, answer: Option<fn(&mut Subline, &str)>) {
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
            actions,
            critical: false,
            transient: false,
            resident: false,
            expires: None,
            arrived: now,
            came: subline_desktop::time::epoch(),
            answer,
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
        match (key, note.answer) {
            (Some(key), Some(answer)) => answer(self, &key),
            (None, Some(_)) => {}
            (Some(key), None) => {
                // Sent first so the app can bring its window forward when it acts.
                let token = self.protocols.activation.create_external_token(None).0.to_string();
                if let Some(conn) = &self.note_bus.conn
                    && let Err(err) = conn.emit_signal(None::<&str>, PATH, IFACE, "ActivationToken", &(id, token.as_str()))
                {
                    tracing::warn!(%err, "ActivationToken");
                }
                if let Some(conn) = &self.note_bus.conn
                    && let Err(err) = conn.emit_signal(None::<&str>, PATH, IFACE, "ActionInvoked", &(id, key.as_str()))
                {
                    tracing::warn!(%err, "ActionInvoked");
                }
            }
            (None, None) => {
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

#[cfg(test)]
mod tests {
    use super::*;

    fn note(id: u32, app: &str) -> Note {
        let now = Instant::now();
        Note {
            id,
            app: app.into(),
            image: None,
            icon: None,
            desktop: None,
            summary: String::new(),
            body: String::new(),
            actions: Vec::new(),
            critical: false,
            transient: false,
            resident: false,
            expires: None,
            arrived: now,
            came: subline_desktop::time::epoch(),
            answer: None,
            x: Slide::default(),
            y: Slide::default(),
        }
    }

    #[test]
    fn markup_is_shown_as_text() {
        assert_eq!(plain("<b>Done</b> &amp; saved to <i>~/a&lt;b&gt;</i> "), "Done & saved to ~/a<b>");
    }

    #[test]
    fn a_note_replaces_its_id_and_the_oldest_go_past_the_kept() {
        let mut notes = Notes::default();
        for id in 0..KEPT as u32 {
            assert!(notes.add(note(id, "a")).is_empty());
        }
        let mut again = note(3, "b");
        again.summary = "again".into();
        assert!(notes.add(again).is_empty());
        assert_eq!(notes.list.len(), KEPT);
        assert_eq!((notes.list[0].id, notes.list[0].summary.as_str()), (3, "again"));
        let gone = notes.add(note(100, "a"));
        assert_eq!(gone.iter().map(|n| n.id).collect::<Vec<_>>(), [0]);
    }

    #[test]
    fn notes_group_by_app_in_the_order_they_came() {
        let mut notes = Notes::default();
        for (id, app) in [(1, "Mail"), (2, "chat"), (3, "mail")] {
            notes.add(note(id, app));
        }
        let mut entry = note(4, "Mail");
        entry.desktop = Some("Chat".into());
        notes.add(entry);
        assert_eq!(groups(&notes), [("chat".to_owned(), vec![0, 2]), ("mail".to_owned(), vec![1, 3])]);
    }

    #[test]
    fn a_quiet_shell_shows_only_critical_banners() {
        let mut notes = Notes::default();
        assert!(notes.shows(false, false));
        assert!(!notes.shows(true, true), "not over the panel");
        notes.quiet = true;
        assert!(!notes.shows(false, false));
        assert!(notes.shows(true, false));
    }

    #[test]
    fn the_lock_screen_tells_when_as_the_cards_do() {
        let mut notes = Notes::default();
        let mut mail = note(1, "Mail");
        mail.came = 1_791_884_460;
        notes.add(mail);
        let now = Instant::now();
        assert_eq!(notes.per_app(now, now, false)[0].came, None, "how long ago");
        notes.stamps = true;
        assert_eq!(notes.per_app(now, now, false)[0].came, Some(1_791_884_460));
    }
}
