//! Notifications as the shell keeps them: the list, newest first, the banner over it, grouping
//! by app, and a display's panel of them as it is scrolled, opened and touched. `I` is the
//! platform's picture a notification brought, `S` its server's end, `L` the panel's layout as it
//! keeps it between frames.

use std::{
    collections::HashMap,
    time::{Duration, Instant},
};

use subline_motion::{Reveal, Scroller, Slide};

use crate::touch::TouchTrack;

pub const REVEAL_SETTLED: f64 = 0.002;
pub const BANNER_TIME: Duration = Duration::from_secs(5);
pub const KEPT: usize = 50;

pub struct Note<I> {
    pub id: u32,
    pub app: String,
    /// Sent as pixels (image-data); before the icon named or at a path.
    pub image: Option<I>,
    pub icon: Option<String>,
    pub desktop: Option<String>,
    pub summary: String,
    pub body: String,
    /// (key, label); "default" is what a tap on the card does.
    pub actions: Vec<(String, String)>,
    pub critical: bool,
    pub transient: bool,
    pub resident: bool,
    pub expires: Option<Instant>,
    pub arrived: Instant,
    pub x: Slide,
    /// Down from its place in the panel, after a card above it went (logical px).
    pub y: Slide,
}

impl<I> Note<I> {
    pub fn buttons(&self) -> impl Iterator<Item = &(String, String)> {
        self.actions.iter().filter(|(key, _)| key != "default").take(3)
    }

    pub fn group(&self) -> String {
        self.desktop.as_deref().unwrap_or(&self.app).to_lowercase()
    }
}

pub struct Notes<I, S> {
    /// Newest first.
    pub list: Vec<Note<I>>,
    pub server: S,
    pub banner: Option<Banner>,
    pub quiet: bool,
}

impl<I, S: Default> Default for Notes<I, S> {
    fn default() -> Self {
        Self { list: Vec::new(), server: S::default(), banner: None, quiet: false }
    }
}

pub struct Banner {
    pub id: u32,
    pub reveal: Reveal,
    pub until: Option<Instant>,
}

impl<I, S> Notes<I, S> {
    /// `note` goes first, in place of one with its id; those past the kept number go and are
    /// returned.
    pub fn add(&mut self, note: Note<I>) -> Vec<Note<I>> {
        self.list.retain(|n| n.id != note.id);
        self.list.insert(0, note);
        self.list.split_off(KEPT.min(self.list.len()))
    }

    /// Whether a new note shows its banner: not while quiet unless it is critical, nor over a
    /// panel of notifications.
    pub fn shows(&self, critical: bool, panel: bool) -> bool {
        (!self.quiet || critical) && !panel
    }

    /// The banner shows note `id`, coming on from where the last one was; it goes by itself
    /// after a while unless critical. When it goes, if it does.
    pub fn banner_up(&mut self, id: u32, critical: bool, now: Instant, omega: f64) -> Option<Instant> {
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
    pub fn banner_tick(&mut self, held: bool, panel: bool, now: Instant, omega: f64) -> Option<u32> {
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

    pub fn expired(&self, now: Instant) -> Vec<u32> {
        self.list.iter().filter(|n| n.expires.is_some_and(|e| e <= now)).map(|n| n.id).collect()
    }

    /// The notes swiped all the way off.
    pub fn swiped_off(&mut self, now: Instant, settled: f64) -> Vec<u32> {
        self.list.iter_mut().filter_map(|n| (n.x.settled(now, settled) && n.x.target != 0.0).then_some(n.id)).collect()
    }

    /// A card let go sideways goes off if far enough or flicked, else back; `w` is its width and
    /// `off` how far past it it goes.
    pub fn swipe_end(&mut self, id: u32, velocity: f64, fast: bool, w: f64, off: f64, now: Instant, omega: f64) {
        let Some(note) = self.list.iter_mut().find(|n| n.id == id) else { return };
        let x = note.x.value(now);
        let flick = fast && velocity.signum() == x.signum();
        let target = if x.abs() > w / 3.0 || flick { x.signum() * (w + off) } else { 0.0 };
        note.x.go(target, velocity, now, omega);
    }

    pub fn animating(&self) -> bool {
        self.banner.as_ref().is_some_and(|b| b.reveal.is_moving()) || self.list.iter().any(|n| n.x.motion.is_moving() || n.y.motion.is_moving())
    }
}

/// The notes in groups by app, newest first, as the panel lists them.
pub fn groups<I, S>(notes: &Notes<I, S>) -> Vec<(String, Vec<usize>)> {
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
pub fn plain(text: &str) -> String {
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

pub struct NoteTouch {
    pub track: TouchTrack,
    /// The card under the finger, if any; None on the banner means the banner.
    pub id: Option<u32>,
    pub stack: Option<String>,
    pub banner: bool,
    pub from: f64,
}

/// A display's notification panel as it is shown and touched there.
#[derive(Default)]
pub struct NotesView<L> {
    /// On the panel, or on the banner where the banner is.
    pub touch: Option<NoteTouch>,
    /// Logical px.
    pub scroll: Scroller,
    /// Groups opened in the panel, by key: 1 laid out, 0 stacked. One not here is stacked.
    pub groups: HashMap<String, Slide>,
    /// Taller than its cards need, after one went: the panel's bottom follows the cards up.
    pub height: Slide,
    pub layout: L,
}

impl<L> NotesView<L> {
    /// The notes the finger swipes: its card, or its stack's.
    pub fn swiped<I, S>(&self, notes: &Notes<I, S>) -> Vec<u32> {
        let Some(touch) = &self.touch else { return Vec::new() };
        match &touch.stack {
            Some(group) => notes.list.iter().filter(|n| n.group() == *group).map(|n| n.id).collect(),
            None => touch.id.into_iter().collect(),
        }
    }

    /// A group opened (laid out) or folded back into its stack.
    pub fn open_group(&mut self, key: String, open: bool, now: Instant, omega: f64) {
        self.groups.entry(key).or_insert_with(|| Slide::at(0.0)).go(if open { 1.0 } else { 0.0 }, 0.0, now, omega);
    }

    /// Groups the panel no longer shows, or that folded back or went down to one card, are
    /// forgotten; a panel not shown is scrolled back to the top.
    pub fn tick_groups(&mut self, shown: bool, groups: &[(String, Vec<usize>)], now: Instant) {
        self.groups.retain(|key, open| {
            let settled = open.settled(now, REVEAL_SETTLED);
            shown && !(settled && open.target == 0.0) && groups.iter().any(|(k, members)| k == key && members.len() > 1)
        });
        if !shown {
            self.scroll = Scroller::default();
        }
    }

    pub fn animating(&self) -> bool {
        self.scroll.slide.motion.is_moving() || self.groups.values().any(|g| g.motion.is_moving()) || self.height.motion.is_moving()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn note(id: u32, app: &str) -> Note<()> {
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
        let mut notes = Notes::<(), ()>::default();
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
        let mut notes = Notes::<(), ()>::default();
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
        let mut notes = Notes::<(), ()>::default();
        assert!(notes.shows(false, false));
        assert!(!notes.shows(true, true), "not over the panel");
        notes.quiet = true;
        assert!(!notes.shows(false, false));
        assert!(notes.shows(true, false));
    }
}
