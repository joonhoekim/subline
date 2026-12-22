use std::{
    collections::HashMap,
    rc::Rc,
    sync::atomic::{AtomicU32, Ordering},
    time::{Duration, Instant},
};

use smithay::{
    desktop::Window,
    reexports::calloop::channel,
    utils::{Logical, Point},
};

use super::*;
use crate::{
    motion::{Reveal, Scroller, Slide},
    panel::{PageId, PanelKind},
    state::Subline,
    surfaces::Memo,
};

pub(super) const REVEAL_SETTLED: f64 = 0.002;
pub(super) const BANNER_TIME: Duration = Duration::from_secs(5);
pub(super) const KEPT: usize = 50;
/// Progress notes kept; past it the oldest go, as expired.
pub(super) const ONGOING_KEPT: usize = 16;

pub struct Note {
    pub id: u32,
    pub(super) app: String,
    /// Sent as pixels (image-data); before the icon named or at a path.
    pub(super) image: Option<NoteImage>,
    pub(super) icon: Option<String>,
    pub(super) desktop: Option<String>,
    /// The process that sent it and its connection's name, as the bus tells.
    pub(super) pid: Option<u32>,
    pub(super) sender: Option<String>,
    pub(super) summary: String,
    pub(super) body: String,
    /// (key, label); "default" is what a tap on the card does.
    pub(super) actions: Vec<(String, String)>,
    pub(super) critical: bool,
    pub(super) transient: bool,
    pub(super) resident: bool,
    /// The shell's own warning: its banner shows while quiet, and goes by itself.
    pub(super) urgent: bool,
    /// How far along, in percent: something under way, kept apart from the list.
    pub(super) progress: Option<u8>,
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

/// What a note's app is found by once the note is gone.
pub struct Sent {
    app: String,
    desktop: Option<String>,
    pid: Option<u32>,
}

impl Sent {
    fn of(note: &Note) -> Self {
        Self {
            app: note.app.clone(),
            desktop: note.desktop.clone(),
            pid: note.pid,
        }
    }
}

impl Note {
    pub(super) fn buttons(&self) -> impl Iterator<Item = &(String, String)> {
        self.actions
            .iter()
            .filter(|(key, _)| key != "default")
            .take(3)
    }

    pub(super) fn group(&self) -> String {
        self.desktop.as_deref().unwrap_or(&self.app).to_lowercase()
    }
}

#[derive(Default)]
pub struct Notes {
    /// Newest first.
    pub list: Vec<Note>,
    /// Notes telling how far something under way is, in the order they came: neither counted
    /// nor grouped with the list, nor cleared with it.
    pub ongoing: Vec<Note>,
    pub(super) banner: Option<Banner>,
    /// A banner on its way up and out: one another came after, or whose note went.
    pub(super) leaving: Option<Leaving>,
    pub quiet: bool,
    /// Cards tell the date and time a note came rather than how long ago.
    pub stamps: bool,
    pub bus: Bus,
}

pub(super) struct Banner {
    pub(super) id: u32,
    pub(super) reveal: Reveal,
    pub(super) until: Option<Instant>,
}

pub(super) struct Leaving {
    pub(super) id: u32,
    /// The note once it is gone from the list; till then the list's.
    pub(super) note: Option<Note>,
    pub(super) reveal: Reveal,
}

/// Where a note went in.
pub(super) enum Added {
    /// At the top of the list; those past the kept number went and are here.
    Listed(Vec<Note>),
    /// Among the ongoing, new there; the oldest past the kept number went and are here.
    Ongoing(Vec<Note>),
    /// In place of the ongoing note with its id.
    Changed,
}

/// How much one of the shell's own notes may interrupt.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Level {
    Plain,
    Urgent,
    Critical,
}

impl Notes {
    /// A note with progress takes the place of the ongoing one with its id, or goes after the
    /// ongoing; any other goes first in the list, in place of one with its id.
    pub(super) fn add(&mut self, mut note: Note) -> Added {
        let ongoing = self.ongoing.iter().position(|n| n.id == note.id);
        match (note.progress, ongoing) {
            (Some(_), Some(at)) => {
                let was = &mut self.ongoing[at];
                note.x = std::mem::take(&mut was.x);
                note.y = std::mem::take(&mut was.y);
                *was = note;
                Added::Changed
            }
            (Some(_), None) => {
                self.list.retain(|n| n.id != note.id);
                self.ongoing.push(note);
                let over = self.ongoing.len().saturating_sub(ONGOING_KEPT);
                Added::Ongoing(self.ongoing.drain(..over).collect())
            }
            (None, at) => {
                if let Some(at) = at {
                    self.ongoing.remove(at);
                }
                self.list.retain(|n| n.id != note.id);
                self.list.insert(0, note);
                Added::Listed(self.list.split_off(KEPT.min(self.list.len())))
            }
        }
    }

    /// Note `id`, in the list or among the ongoing.
    pub(super) fn find(&self, id: u32) -> Option<&Note> {
        self.list.iter().chain(&self.ongoing).find(|n| n.id == id)
    }

    pub(super) fn find_mut(&mut self, id: u32) -> Option<&mut Note> {
        self.list
            .iter_mut()
            .chain(&mut self.ongoing)
            .find(|n| n.id == id)
    }

    /// Whether a new note shows its banner: not while quiet unless it is critical, nor over a
    /// panel of notifications.
    pub(super) fn shows(&self, critical: bool, panel: bool) -> bool {
        (!self.quiet || critical) && !panel
    }

    /// The banner shows note `id`, coming on from where the last one was; it goes by itself
    /// after a while unless critical. When it goes, if it does.
    pub(super) fn banner_up(
        &mut self,
        id: u32,
        critical: bool,
        now: Instant,
        omega: f64,
    ) -> Option<Instant> {
        let reveal = match self.banner.take() {
            Some(b) if b.id == id => b.reveal,
            Some(b) => {
                self.banner_leaves(b, None, now, omega);
                Reveal::at(0.0)
            }
            None => Reveal::at(0.0),
        };
        let mut banner = Banner {
            id,
            reveal,
            until: (!critical).then(|| now + BANNER_TIME),
        };
        banner.reveal.aim(true, now, omega);
        let until = banner.until;
        self.banner = Some(banner);
        until
    }

    /// The banner goes away when its time is up or the panel shows, unless a finger holds it.
    /// The note it showed, once it is gone, if that was transient.
    pub(super) fn banner_tick(
        &mut self,
        held: bool,
        panel: bool,
        now: Instant,
        omega: f64,
    ) -> Option<u32> {
        if self
            .leaving
            .as_mut()
            .is_some_and(|l| l.reveal.settled(now, REVEAL_SETTLED))
        {
            self.leaving = None;
        }
        let banner = self.banner.as_mut()?;
        if !held && (panel || banner.until.is_some_and(|u| u <= now)) && banner.reveal.is_open() {
            banner.reveal.aim(false, now, omega);
        }
        if banner.reveal.settled(now, REVEAL_SETTLED) && banner.reveal.target() == 0.0 {
            let id = banner.id;
            self.banner = None;
            return self
                .list
                .iter()
                .any(|n| n.id == id && n.transient)
                .then_some(id);
        }
        None
    }

    /// `banner` goes up and out from where it is, drawing `note` once that is gone from the list.
    fn banner_leaves(&mut self, mut banner: Banner, note: Option<Note>, now: Instant, omega: f64) {
        banner.reveal.aim(false, now, omega);
        self.leaving = Some(Leaving {
            id: banner.id,
            note,
            reveal: banner.reveal,
        });
    }

    /// Note `id` is gone from the list: a banner showing it leaves with it.
    fn banner_gone(&mut self, note: Note, now: Instant, omega: f64) {
        if let Some(banner) = self.banner.take_if(|b| b.id == note.id) {
            self.banner_leaves(banner, Some(note), now, omega);
        } else if let Some(leaving) = self
            .leaving
            .as_mut()
            .filter(|l| l.id == note.id && l.note.is_none())
        {
            leaving.note = Some(note);
        }
    }

    pub(super) fn leaving_note(&self) -> Option<&Note> {
        let leaving = self.leaving.as_ref()?;
        leaving.note.as_ref().or_else(|| self.find(leaving.id))
    }

    pub(super) fn leaving_note_mut(&mut self) -> Option<&mut Note> {
        let leaving = self.leaving.as_mut()?;
        let id = leaving.id;
        match &mut leaving.note {
            Some(note) => Some(note),
            None => self
                .list
                .iter_mut()
                .chain(&mut self.ongoing)
                .find(|n| n.id == id),
        }
    }

    pub(super) fn expired(&self, now: Instant) -> Vec<u32> {
        self.list
            .iter()
            .chain(&self.ongoing)
            .filter(|n| n.expires.is_some_and(|e| e <= now))
            .map(|n| n.id)
            .collect()
    }

    /// How far the progress note `id` is swiped sideways.
    pub(crate) fn ongoing_x(&self, id: u32, now: Instant) -> f64 {
        self.ongoing
            .iter()
            .find(|n| n.id == id)
            .map_or(0.0, |n| n.x.value(now))
    }

    /// The progress note `id` held by a finger `x` sideways.
    pub(crate) fn ongoing_hold(&mut self, id: u32, x: f64) {
        if let Some(note) = self.ongoing.iter_mut().find(|n| n.id == id) {
            note.x.hold(x);
        }
    }

    /// The progress note `id` sent `x` sideways: back with 0, off (and gone) with its width.
    pub(crate) fn ongoing_send(&mut self, id: u32, x: f64, now: Instant, omega: f64) {
        if let Some(note) = self.ongoing.iter_mut().find(|n| n.id == id) {
            note.x.go(x, 0.0, now, omega);
        }
    }

    /// The notes swiped all the way off.
    pub(super) fn swiped_off(&mut self, now: Instant, settled: f64) -> Vec<u32> {
        self.list
            .iter_mut()
            .chain(&mut self.ongoing)
            .filter_map(|n| (n.x.settled(now, settled) && n.x.target != 0.0).then_some(n.id))
            .collect()
    }

    /// Each app's notes, as the lock screen tells them without what they say: its name, its
    /// entry, how many, how many came after `since`, how long since the last; the last one's
    /// title only when `titles`. In the panel's order.
    pub fn per_app(
        &self,
        since: Instant,
        now: Instant,
        titles: bool,
    ) -> Vec<crate::lock::AppNotes> {
        groups(self)
            .into_iter()
            .map(|(_, members)| {
                let first = &self.list[members[0]];
                crate::lock::AppNotes {
                    app: first.app.clone(),
                    desktop: first.desktop.clone(),
                    count: members.len(),
                    new: members
                        .iter()
                        .filter(|&&i| self.list[i].arrived > since)
                        .count(),
                    ago: now.saturating_duration_since(first.arrived).as_secs(),
                    came: self.stamps.then_some(first.came),
                    summary: titles
                        .then(|| plain(&first.summary).replace(['\n', '\r'], " "))
                        .filter(|s| !s.is_empty()),
                }
            })
            .collect()
    }

    pub(super) fn animating(&self) -> bool {
        self.banner.as_ref().is_some_and(|b| b.reveal.is_moving())
            || self.leaving.is_some()
            || self
                .list
                .iter()
                .chain(&self.ongoing)
                .any(|n| n.x.motion.is_moving() || n.y.motion.is_moving())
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
    out.replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&apos;", "'")
        .replace("&amp;", "&")
        .trim()
        .to_owned()
}

/// Where the page is, how tall it may be, how far scrolled, and the attention rows above it.
pub(super) type LayoutKey = (Point<i32, Logical>, i32, u64, usize);

/// What the arrows chose: an entry of the strip, a window waiting for attention, a note.
#[derive(Debug, Clone, PartialEq)]
pub(super) enum Chosen {
    Strip(crate::panel::Spot),
    Window(smithay::desktop::Window),
    Note(u32),
}

/// A display's notification center as it is shown and touched there.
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
    pub(super) layout: Memo<LayoutKey, Rc<PanelLayout>>,
    /// What the arrows chose, by what it is.
    pub(super) chosen: Option<Chosen>,
    /// An attention row a finger swipes, and how far.
    pub(super) row_x: Option<(usize, f64)>,
}

impl NotesView {
    /// What the arrows chose in the strip.
    pub(crate) fn chosen_spot(&self) -> Option<crate::panel::Spot> {
        match self.chosen {
            Some(Chosen::Strip(spot)) => Some(spot),
            Some(Chosen::Window(_) | Chosen::Note(_)) | None => None,
        }
    }

    /// The notes the finger swipes: its card, or its stack's.
    pub(super) fn swiped(&self, notes: &Notes) -> Vec<u32> {
        let Some(touch) = &self.touch else {
            return Vec::new();
        };
        match &touch.stack {
            Some(group) => notes
                .list
                .iter()
                .filter(|n| n.group() == *group)
                .map(|n| n.id)
                .collect(),
            None => touch.id.into_iter().collect(),
        }
    }

    /// A group opened (laid out) or folded back into its stack.
    pub(super) fn open_group(&mut self, key: String, open: bool, now: Instant, omega: f64) {
        self.groups
            .entry(key)
            .or_insert_with(|| Slide::at(0.0))
            .aim(if open { 1.0 } else { 0.0 }, now, omega);
    }

    /// Groups the panel no longer shows, or that folded back or went down to one card, are
    /// forgotten; a panel not shown is scrolled back to the top.
    pub(super) fn tick_groups(
        &mut self,
        shown: bool,
        groups: &[(String, Vec<usize>)],
        now: Instant,
    ) {
        self.groups.retain(|key, open| {
            let settled = open.settled(now, REVEAL_SETTLED);
            shown
                && !(settled && open.target == 0.0)
                && groups
                    .iter()
                    .any(|(k, members)| k == key && members.len() > 1)
        });
        if !shown {
            self.scroll = Scroller::default();
        }
    }

    pub(super) fn animating(&self) -> bool {
        self.scroll.slide.motion.is_moving()
            || self.groups.values().any(|g| g.motion.is_moving())
            || self.height.motion.is_moving()
    }
}

/// The notification name on the session bus.
#[derive(Default)]
pub struct Bus {
    pub(super) conn: Option<zbus::blocking::Connection>,
    /// The name is being asked for.
    pub(super) starting: bool,
    /// Into the loop, from the bus and what asks it.
    pub(super) tx: Option<channel::Sender<Message>>,
    /// This session serves notifications (the device, or --notifications), as far as
    /// `notifications.server` lets it.
    pub serve: bool,
}

impl Subline {
    /// `reason` as the spec counts: 1 expired, 2 dismissed, 3 closed by the app.
    pub(super) fn notes_remove(&mut self, id: u32, reason: u32) {
        let now = Instant::now();
        let note = if let Some(at) = self.notes.ongoing.iter().position(|n| n.id == id) {
            self.layouts_changed();
            self.notes.ongoing.remove(at)
        } else {
            let was = self.notes_places(now);
            let Some(at) = self.notes.list.iter().position(|n| n.id == id) else {
                return;
            };
            let note = self.notes.list.remove(at);
            self.layouts_changed();
            if let Some(was) = was {
                self.notes_slide_from(was);
            }
            note
        };
        self.notes
            .banner_gone(note, now, self.recognizer.config.spring_omega);
        self.notes_closed(id, reason);
    }

    pub(super) fn notes_places(&mut self, now: Instant) -> Option<(HashMap<u32, f64>, f64)> {
        let (panel, layout) = self.notes_panel_now(now)?;
        let places = layout
            .cards
            .iter()
            .map(|c| (c.index, c.at.y))
            .chain(layout.hidden.iter().copied())
            .map(|(index, y)| (self.notes.list[index].id, y as f64))
            .collect();
        Some((places, panel.size.h as f64))
    }

    /// The cards that moved in the list, and the panel's height, slide from where they were; a
    /// card new to it comes down with those it pushed.
    pub(super) fn notes_slide_from(&mut self, (was, was_h): (HashMap<u32, f64>, f64)) {
        let now = Instant::now();
        let omega = self.recognizer.config.spring_omega;
        let Some((places, h)) = self.notes_places(now) else {
            return;
        };
        let pushed = places
            .iter()
            .filter_map(|(id, new)| was.get(id).map(|old| new - old))
            .fold(0.0, f64::max);
        for note in &mut self.notes.list {
            match (was.get(&note.id), places.get(&note.id)) {
                (Some(old), Some(new)) => note.y.motion.shift(old - new, now, omega),
                (None, Some(_)) if pushed > 0.0 => note.y.motion.shift(-pushed, now, omega),
                _ => {}
            }
        }
        self.desk_mut()
            .shell
            .panel
            .notes
            .height
            .motion
            .shift(was_h - h, now, omega);
        self.layouts_changed();
    }

    /// The shell asks: a button for each of `actions` (key, label), and `answer` does what the
    /// one pressed says. It stays until answered or put away.
    pub fn notes_post_asking(
        &mut self,
        app: &str,
        summary: &str,
        body: &str,
        actions: Vec<(String, String)>,
        answer: fn(&mut Subline, &str),
    ) {
        self.notes_post_with(
            app,
            summary,
            body,
            None,
            actions,
            Some(answer),
            Level::Plain,
        );
    }

    /// The shell's own question `summary` put away, answered elsewhere.
    pub fn notes_withdraw_asking(&mut self, summary: &str) {
        for id in self
            .notes
            .list
            .iter()
            .filter(|n| n.summary == summary && n.answer.is_some())
            .map(|n| n.id)
            .collect::<Vec<_>>()
        {
            self.notes_remove(id, 3);
        }
    }

    /// Numbered apart from the bus's notifications.
    pub fn notes_post(&mut self, app: &str, summary: &str, body: &str, icon: Option<String>) {
        self.notes_post_with(app, summary, body, icon, Vec::new(), None, Level::Plain);
    }

    /// The shell's warning, shown even while quiet: something asked for just now did not happen.
    pub fn notes_warn(&mut self, app: &str, summary: &str, body: &str) {
        self.notes_post_with(app, summary, body, None, Vec::new(), None, Level::Urgent);
    }

    /// As `notes_warn`, with a button to the settings app's page where it is put right.
    pub fn notes_warn_settings(
        &mut self,
        app: &str,
        summary: &str,
        body: &str,
        page: &'static str,
    ) {
        let actions = vec![(
            page.to_owned(),
            subline_i18n::tr!("notification-open-settings"),
        )];
        self.notes_post_with(
            app,
            summary,
            body,
            None,
            actions,
            Some(|s, page| s.open_settings(Some(page))),
            Level::Urgent,
        );
    }

    /// What cannot wait: shown even while quiet, and it stays.
    pub fn notes_alarm(&mut self, app: &str, summary: &str, body: &str, icon: Option<String>) {
        self.notes_post_with(app, summary, body, icon, Vec::new(), None, Level::Critical);
    }

    /// As `notes_alarm`, asking as `notes_post_asking` does.
    pub fn notes_alarm_asking(
        &mut self,
        app: &str,
        summary: &str,
        body: &str,
        actions: Vec<(String, String)>,
        answer: fn(&mut Subline, &str),
    ) {
        self.notes_post_with(
            app,
            summary,
            body,
            None,
            actions,
            Some(answer),
            Level::Critical,
        );
    }

    #[allow(clippy::too_many_arguments)]
    fn notes_post_with(
        &mut self,
        app: &str,
        summary: &str,
        body: &str,
        icon: Option<String>,
        actions: Vec<(String, String)>,
        answer: Option<fn(&mut Subline, &str)>,
        level: Level,
    ) {
        static NEXT: AtomicU32 = AtomicU32::new(1 << 31);
        let now = Instant::now();
        let note = Note {
            id: NEXT.fetch_add(1, Ordering::Relaxed),
            app: app.to_owned(),
            image: None,
            icon,
            desktop: None,
            pid: None,
            sender: None,
            summary: summary.to_owned(),
            body: body.to_owned(),
            actions,
            critical: level == Level::Critical,
            transient: false,
            resident: false,
            urgent: level == Level::Urgent,
            progress: None,
            expires: None,
            arrived: now,
            came: subline_desktop::time::epoch(),
            answer,
            x: Slide::default(),
            y: Slide::default(),
        };
        self.notes_message(Message::Notify(Box::new(note)));
    }

    pub fn notes_clear(&mut self) {
        for id in self.notes.list.iter().map(|n| n.id).collect::<Vec<_>>() {
            self.notes_remove(id, 2);
        }
    }

    pub fn notes_activate(&mut self, id: u32, key: Option<String>) {
        let Some(note) = self.notes.find(id) else {
            return;
        };
        let key = key.or_else(|| {
            note.actions
                .iter()
                .any(|(k, _)| k == "default")
                .then(|| "default".to_owned())
        });
        let resident = note.resident;
        match (key, note.answer) {
            (Some(key), Some(answer)) => answer(self, &key),
            (None, Some(_)) => {}
            (Some(key), None) => {
                self.notes_look_for_sender(id);
                // Sent first so the app can bring its window forward when it acts.
                let token = self
                    .protocols
                    .activation
                    .create_external_token(None)
                    .0
                    .to_string();
                if let Some(conn) = &self.notes.bus.conn
                    && let Err(err) = conn.emit_signal(
                        None::<&str>,
                        PATH,
                        IFACE,
                        "ActivationToken",
                        &(id, token.as_str()),
                    )
                {
                    tracing::warn!(%err, "ActivationToken");
                }
                if let Some(conn) = &self.notes.bus.conn
                    && let Err(err) = conn.emit_signal(
                        None::<&str>,
                        PATH,
                        IFACE,
                        "ActionInvoked",
                        &(id, key.as_str()),
                    )
                {
                    tracing::warn!(%err, "ActionInvoked");
                }
            }
            (None, None) => {
                let sent = Sent::of(note);
                self.notes_go_to_sender(&sent);
            }
        }
        if !resident {
            self.notes_remove(id, 2);
        }
        if self.desk().shell.panel.shown(PanelKind::Notifications) {
            self.displays.desk_mut().shell.panel.settle(
                PanelKind::Notifications,
                false,
                Instant::now(),
                self.recognizer.config.spring_omega,
            );
        }
    }

    /// The window of what sent a note comes forward; whether there is one.
    fn notes_go_to_sender(&mut self, sent: &Sent) -> bool {
        let desktop = sent.desktop.as_deref();
        let names: Vec<String> = [
            desktop,
            desktop.and_then(|d| d.strip_suffix(".desktop")),
            Some(sent.app.as_str()),
        ]
        .into_iter()
        .flatten()
        .map(str::to_lowercase)
        .collect();
        let named = |w: &&Window| {
            crate::state::window_app_id(w)
                .map(|a| a.to_lowercase())
                .is_some_and(|a| {
                    names
                        .iter()
                        .any(|n| *n == a || a.rsplit('.').next() == Some(n))
                })
        };
        let pid = sent
            .pid
            .filter(|_| self.settings.flag("notifications.find_by_pid"));
        let by_pid = |w: &&Window| pid.is_some() && self.window_pid(w) == pid;
        let all: Vec<Window> = self
            .all_windows()
            .chain(self.drawers.windows())
            .cloned()
            .collect();
        let all = crate::switcher::by_recent(self.switcher.recent(), &all);
        let window = all.iter().find(by_pid).or_else(|| all.iter().find(named));
        if let Some(window) = window {
            self.go_to_window(window);
        }
        window.is_some()
    }

    /// Asks the bus whether what sent note `id` is there to hear that it was acted on, before it
    /// is told: it may end as soon as it hears. The answer is waited for on a thread of its own,
    /// and `Message::SenderGone` says when it is not there.
    fn notes_look_for_sender(&self, id: u32) {
        let (Some(note), Some(conn), Some(tx)) = (
            self.notes.find(id),
            &self.notes.bus.conn,
            self.notes.bus.tx.clone(),
        ) else {
            return;
        };
        let Some(sender) = &note.sender else {
            return;
        };
        let ask = zbus::Message::method_call("/org/freedesktop/DBus", "NameHasOwner")
            .and_then(|m| m.destination("org.freedesktop.DBus"))
            .and_then(|m| m.interface("org.freedesktop.DBus"))
            .and_then(|m| m.build(&(sender,)));
        let answers = zbus::blocking::MessageIterator::from(conn);
        let ask = match ask.and_then(|ask| conn.send(&ask).map(|()| ask)) {
            Ok(ask) => ask.primary_header().serial_num(),
            Err(err) => {
                tracing::warn!(%err, "NameHasOwner");
                return;
            }
        };
        let sent = Sent::of(note);
        let spawned = std::thread::Builder::new()
            .name("note-sender".into())
            .spawn(move || {
                let answer = answers
                    .map_while(Result::ok)
                    .find(|m| m.header().reply_serial() == Some(ask));
                let there = answer.map(|m| m.body().deserialize::<bool>());
                if matches!(there, Some(Ok(false))) {
                    let _ = tx.send(Message::SenderGone(sent));
                }
            });
        if spawned.is_err() {
            tracing::warn!("notifications: no thread");
        }
    }

    /// A note was acted on and nobody heard: its app comes forward all the same, opened anew
    /// where it has no window.
    pub(super) fn notes_sender_gone(&mut self, sent: &Sent) {
        if self.lock.locked() || self.notes_go_to_sender(sent) {
            return;
        }
        if let Some(app) = sent.desktop.as_deref().and_then(|d| self.home.of_entry(d)) {
            self.app_launch(app, None);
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
        let held = self
            .panels()
            .any(|p| p.notes.touch.as_ref().is_some_and(|t| t.banner));
        // Banners come up on the display with the keyboard.
        let panel = self
            .keyboard_index()
            .map_or(&self.desk().shell.panel, |k| self.panel_of_display(k))
            .showing(PageId::Notifications);
        if let Some(id) = self.notes.banner_tick(held, panel, now, omega) {
            self.notes_remove(id, 1);
        }
        let groups =
            if !self.notes.list.is_empty() && self.panels().any(|p| !p.notes.groups.is_empty()) {
                groups(&self.notes)
            } else {
                Vec::new()
            };
        let mut open = false;
        for panel in self.panels_mut() {
            let shown = panel.shown(PanelKind::Notifications);
            open |= shown;
            panel.notes.tick_groups(shown, &groups, now);
        }
        if open {
            for here in (0..self.displays.list.len())
                .filter_map(|i| self.here(i))
                .collect::<Vec<_>>()
            {
                self.with_panel(&here, false, |panel, cx, kit, paint, _| {
                    panel.notes_clamp(cx, kit, paint, now)
                });
            }
        }
        for panel in self.panels_mut() {
            panel
                .notes
                .scroll
                .slide
                .settled(now, crate::motion::SETTLED_PX);
        }
    }

    pub fn notes_animating(&self) -> bool {
        self.notes.animating() || self.panels().any(|p| p.notes.animating())
    }

    /// The notes telling their progress, as the strip shows them.
    pub fn notes_progress(&self) -> Vec<crate::ongoing::ProgressRow> {
        self.notes
            .ongoing
            .iter()
            .map(|n| crate::ongoing::ProgressRow {
                id: n.id,
                app: n.desktop.clone().or_else(|| n.icon.clone()),
                summary: n.summary.clone(),
                line: plain(&n.body).lines().next().unwrap_or_default().to_owned(),
                percent: n.progress.unwrap_or(0),
                action: n.buttons().next().cloned(),
            })
            .collect()
    }

    pub fn notes_state(&self) -> (Vec<subline_ipc::Notification>, Option<u32>) {
        let list = self
            .notes
            .list
            .iter()
            .map(|n| subline_ipc::Notification {
                id: n.id,
                app: n.app.clone(),
                summary: n.summary.clone(),
                body: n.body.clone(),
            })
            .collect();
        (
            list,
            self.notes
                .banner
                .as_ref()
                .filter(|b| b.reveal.is_open())
                .map(|b| b.id),
        )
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
            pid: None,
            sender: None,
            summary: String::new(),
            body: String::new(),
            actions: Vec::new(),
            critical: false,
            transient: false,
            resident: false,
            urgent: false,
            progress: None,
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
        assert_eq!(
            plain("<b>Done</b> &amp; saved to <i>~/a&lt;b&gt;</i> "),
            "Done & saved to ~/a<b>"
        );
    }

    #[test]
    fn a_note_replaces_its_id_and_the_oldest_go_past_the_kept() {
        let mut notes = Notes::default();
        let listed = |added| match added {
            Added::Listed(gone) => gone,
            Added::Ongoing(_) | Added::Changed => panic!("not listed"),
        };
        for id in 0..KEPT as u32 {
            assert!(listed(notes.add(note(id, "a"))).is_empty());
        }
        let mut again = note(3, "b");
        again.summary = "again".into();
        assert!(listed(notes.add(again)).is_empty());
        assert_eq!(notes.list.len(), KEPT);
        assert_eq!(
            (notes.list[0].id, notes.list[0].summary.as_str()),
            (3, "again")
        );
        let gone = listed(notes.add(note(100, "a")));
        assert_eq!(gone.iter().map(|n| n.id).collect::<Vec<_>>(), [0]);
    }

    #[test]
    fn progress_is_kept_apart_and_changes_in_place_until_it_ends() {
        let mut notes = Notes::default();
        let progress = |id, percent| Note {
            progress: Some(percent),
            ..note(id, "a")
        };
        notes.add(note(1, "a"));
        assert!(matches!(notes.add(progress(2, 10)), Added::Ongoing(_)));
        assert!(matches!(notes.add(progress(3, 50)), Added::Ongoing(_)));
        assert!(matches!(notes.add(progress(2, 40)), Added::Changed));
        let ongoing = |notes: &Notes| {
            notes
                .ongoing
                .iter()
                .map(|n| (n.id, n.progress))
                .collect::<Vec<_>>()
        };
        assert_eq!(ongoing(&notes), [(2, Some(40)), (3, Some(50))], "in place");
        assert_eq!(notes.list.len(), 1);
        assert!(matches!(notes.add(note(2, "a")), Added::Listed(_)));
        assert_eq!(ongoing(&notes), [(3, Some(50))]);
        assert_eq!(
            notes.list.iter().map(|n| n.id).collect::<Vec<_>>(),
            [2, 1],
            "done, it heads the list"
        );
        assert!(matches!(notes.add(progress(1, 5)), Added::Ongoing(_)));
        assert_eq!(notes.list.iter().map(|n| n.id).collect::<Vec<_>>(), [2]);
        assert_eq!(notes.find(1).and_then(|n| n.progress), Some(5));
        for id in 10..10 + ONGOING_KEPT as u32 {
            notes.add(progress(id, 1));
        }
        assert_eq!(notes.ongoing.len(), ONGOING_KEPT);
        assert_eq!(notes.ongoing[0].id, 10, "the oldest went");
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
        assert_eq!(
            groups(&notes),
            [
                ("chat".to_owned(), vec![0, 2]),
                ("mail".to_owned(), vec![1, 3])
            ]
        );
    }

    #[test]
    fn a_stack_keeps_positions_without_measuring_covered_text() {
        let mut notes = Notes::default();
        let mut button = note(3, "Mail");
        button.actions.push(("reply".into(), "Reply".into()));
        notes.add(button);
        let mut covered = note(1, "Mail");
        covered.body = "Hidden body".into();
        covered.y = Slide::at(7.0);
        notes.add(covered);
        notes.add(note(2, "Mail"));
        let mut panel = crate::panel::Panel::default();
        let mut paint = crate::text::Paint::default();
        let now = Instant::now();
        let mut layout = |panel: &crate::panel::Panel| {
            let page = panel.notes_below(
                &notes,
                &mut paint,
                (10, 20).into(),
                600,
                12.0,
                NOTE_W,
                NOTE_W + 2 * LIST_PAD,
                now,
            );
            (page, paint.rasters.iter().sum::<u64>())
        };
        let (closed, measures) = layout(&panel);
        assert_eq!(closed.hidden, [(1, closed.cards[0].at.y + 7)]);
        assert_eq!(closed.cards[1].layout.actions[0].1, "reply");
        assert_eq!(closed.picks(), [Pick::Card(0)]);
        panel.notes.groups.insert("mail".into(), Slide::at(1.0));
        let (open, more) = layout(&panel);
        assert_eq!(more, measures + 1);
        assert!(open.hidden.is_empty());
        assert_eq!(open.picks(), [Pick::Card(0), Pick::Card(1), Pick::Card(2)]);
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
    fn a_banner_another_comes_after_leaves_up_as_the_new_one_comes_down() {
        let (mut notes, t0, omega) = (Notes::default(), Instant::now(), 20.0);
        notes.add(note(1, "a"));
        notes.banner_up(1, true, t0, omega);
        let t1 = t0 + Duration::from_secs(2);
        assert_eq!(notes.banner_tick(false, false, t1, omega), None);
        notes.banner_up(1, true, t1, omega);
        assert!(
            notes.leaving.is_none(),
            "the same note again stays where it is"
        );
        notes.add(note(2, "a"));
        notes.banner_up(2, true, t1, omega);
        let leaving = notes.leaving.as_ref().expect("the first leaves");
        assert_eq!((leaving.id, leaving.reveal.target()), (1, 0.0));
        assert!(leaving.reveal.value(t1) > 0.99, "from where it was");
        let banner = notes.banner.as_ref().unwrap();
        assert_eq!(banner.id, 2);
        assert!(
            banner.reveal.value(t1) < 0.01,
            "the new one comes from above"
        );
        let t2 = t1 + Duration::from_secs(2);
        notes.banner_tick(false, false, t2, omega);
        assert!(notes.leaving.is_none());
        assert_eq!(notes.leaving_note().map(|n| n.id), None);
        assert!(notes.banner.as_ref().is_some_and(|b| b.reveal.is_open()));
    }

    #[test]
    fn a_banner_whose_note_goes_leaves_with_it() {
        let (mut notes, t0, omega) = (Notes::default(), Instant::now(), 20.0);
        notes.add(note(1, "a"));
        notes.banner_up(1, true, t0, omega);
        let t1 = t0 + Duration::from_secs(2);
        notes.banner_tick(false, false, t1, omega);
        let gone = notes.list.remove(0);
        notes.banner_gone(gone, t1, omega);
        assert!(notes.banner.is_none());
        assert_eq!(
            notes.leaving_note().map(|n| n.id),
            Some(1),
            "still drawn on its way out"
        );
        assert!(notes.leaving.as_ref().unwrap().reveal.value(t1) > 0.99);
        assert!(notes.animating());
        notes.banner_tick(false, false, t1 + Duration::from_secs(2), omega);
        assert!(notes.leaving.is_none() && !notes.animating());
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
