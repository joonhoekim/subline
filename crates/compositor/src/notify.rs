//! Notifications (5장): subline is the session's notification server
//! (`org.freedesktop.Notifications`). A new notification comes down from under the strip as a
//! banner and goes back up after a while; every one stays in the notifications panel until it is
//! swiped away, acted on, or its app takes it back. Cards are as tall as what they say.

use std::{
    collections::HashMap,
    sync::{
        Mutex,
        atomic::{AtomicU32, Ordering},
    },
    time::{Duration, Instant},
};

use smithay::{
    backend::renderer::{ImportAll, ImportMem, Renderer, element::utils::CropRenderElement},
    reexports::calloop::{
        LoopHandle, channel,
        timer::{TimeoutAction, Timer},
    },
    utils::{Logical, Physical, Point, Rectangle, Size},
};
use subline_gesture::{TouchEvent, VelocityTracker, projected, rubber_band};
use zbus::zvariant::{OwnedValue, Value};

use crate::{
    icons::Icon,
    ipc::ipc_window,
    motion::{Motion, Slide},
    render::ShellElement,
    shell::PanelKind,
    state::Subline,
    strip::STRIP_H,
    text::Block,
};

const PATH: &str = "/org/freedesktop/Notifications";
const IFACE: &str = "org.freedesktop.Notifications";

/// How long a banner stays when nothing holds it [잠정].
const BANNER_TIME: Duration = Duration::from_secs(5);
/// The oldest notifications go past this many.
const KEPT: usize = 50;
/// An image sent with a notification is kept no larger than this (px), enough for its icon at 3×.
const IMAGE_KEPT: u32 = 128;

pub const NOTE_W: i32 = 480;
const PAD: i32 = 16;
const ICON: i32 = 36;
const ICON_GAP: i32 = 12;
const APP_FONT: f32 = 13.0;
const SUMMARY_FONT: f32 = 18.0;
const BODY_FONT: f32 = 16.0;
const LINE_GAP: i32 = 4;
const ACTION_H: i32 = 36;
const ACTION_GAP: i32 = 8;
const CARD_RADIUS: i32 = 16;
/// Body lines a banner shows; the panel shows more.
const BANNER_LINES: usize = 3;
const PANEL_LINES: usize = 8;
pub const LIST_PAD: i32 = 12;
const LIST_HEADER: i32 = 36;
const CARD_GAP: i32 = 8;
const EMPTY_H: i32 = 96;
const HEADER_FONT: f32 = 15.0;
/// A stacked group shows this much of each of up to two cards under its top one [잠정].
const PEEK: i32 = 10;
const PEEK_INSET: i32 = 12;
/// The row over an opened group: its app, and "접기".
const GROUP_HEADER: i32 = 30;
const COUNT_H: i32 = 20;

const WHITE: [u8; 4] = [235, 235, 235, 255];
const DIM: [u8; 4] = [160, 163, 170, 255];
const CARD_BG: [u8; 4] = [48, 51, 58, 255];
const BANNER_BG: [u8; 4] = [40, 43, 49, 255];
const ACTION_BG: [u8; 4] = [64, 68, 77, 255];
const ICON_BG: [u8; 4] = [70, 74, 84, 255];
const PEEK_BG: [[u8; 4]; 2] = [[74, 78, 88, 255], [58, 62, 71, 255]];
const COUNT_BG: [u8; 4] = [53, 132, 228, 255];

pub enum Message {
    Notify(Note),
    Close(u32),
}

pub struct Note {
    pub id: u32,
    app: String,
    /// Sent as pixels (image-data); before the icon named or at a path.
    image: Option<NoteImage>,
    icon: Option<String>,
    desktop: Option<String>,
    summary: String,
    body: String,
    /// (key, label); "default" is what a tap on the card does.
    actions: Vec<(String, String)>,
    critical: bool,
    transient: bool,
    resident: bool,
    expires: Option<Instant>,
    arrived: Instant,
    /// Sideways, swiped away to ±its width.
    x: Slide,
    /// Down from its place in the panel, after a card above it went (logical px).
    y: Slide,
}

impl Note {
    fn buttons(&self) -> impl Iterator<Item = &(String, String)> {
        self.actions.iter().filter(|(key, _)| key != "default").take(3)
    }

    /// Its app's group in the panel: the desktop entry, or else the app's name.
    fn group(&self) -> String {
        self.desktop.as_deref().unwrap_or(&self.app).to_lowercase()
    }
}

/// Premultiplied B, G, R, A, `w` by `h`.
type Pixels = (Vec<u8>, u32, u32);

struct NoteImage {
    pixels: Pixels,
    /// Shrunk for the icon at the last size drawn (device px).
    shown: Option<(u32, Icon)>,
}

impl NoteImage {
    fn at(&mut self, px: u32) -> &Icon {
        if self.shown.as_ref().is_none_or(|(at, _)| *at != px) {
            let (pixels, w, h) = &self.pixels;
            let (bgra, w, h) = shrink(pixels, *w, *h, px);
            self.shown = Some((px, Icon::from_pixels(&bgra, w, h)));
        }
        &self.shown.as_ref().unwrap().1
    }
}

/// Where a card's parts sit, relative to its top left.
struct CardLayout {
    size: Size<i32, Logical>,
    header: Point<i32, Logical>,
    summary: Option<(Point<i32, Logical>, Block)>,
    body: Option<(Point<i32, Logical>, Block)>,
    actions: Vec<(Rectangle<i32, Logical>, String, String)>,
}

#[derive(Default)]
pub struct Notes {
    /// Newest first.
    pub list: Vec<Note>,
    conn: Option<zbus::blocking::Connection>,
    banner: Option<Banner>,
    touch: Option<NoteTouch>,
    /// How far down the panel's list is scrolled (logical px).
    scroll: Slide,
    /// Groups opened in the panel, by key: 1 laid out, 0 stacked. One not here is stacked.
    groups: HashMap<String, Slide>,
    /// Taller than its cards need, after one went: the panel's bottom follows the cards up.
    height: Slide,
    /// Do not disturb: no banners but critical ones.
    pub quiet: bool,
}

struct Banner {
    id: u32,
    /// 0 tucked under the strip, 1 out.
    reveal: Slide,
    until: Option<Instant>,
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Axis {
    Undecided,
    Vertical,
    Horizontal,
}

struct NoteTouch {
    slot: u32,
    start: Point<f64, Logical>,
    /// The card under the finger, if any; None on the banner means the banner.
    id: Option<u32>,
    /// The group, when the card is a stacked group's top: a swipe takes the group, a tap opens it.
    stack: Option<String>,
    banner: bool,
    /// Vertical in the panel is the list scrolling; the panel moving is the panel's own.
    axis: Axis,
    /// The banner's reveal, or the list's scroll, when the finger came down.
    from: f64,
    /// Along the axis once it is decided.
    velocity: VelocityTracker,
}

/// The notifications panel's contents for the panel where it is.
struct PanelLayout {
    size: Size<i32, Logical>,
    scroll_max: f64,
    /// Where the list shows, under the header: cards scroll through it and are cut off at its ends.
    list: Rectangle<i32, Logical>,
    cards: Vec<PanelCard>,
    /// The row over each opened group: its key, its newest card, and how far it is open.
    folds: Vec<(String, usize, Rectangle<i32, Logical>, f64)>,
}

struct PanelCard {
    index: usize,
    at: Point<i32, Logical>,
    layout: CardLayout,
    /// Cards under a group's top one show as the group opens.
    alpha: f32,
    /// Where a finger takes it: a stacked group by its top card and the edges under it, and the
    /// cards under that not at all.
    hit: Option<Rectangle<i32, Logical>>,
    stack: Option<Stack>,
}

/// On a group's top card.
struct Stack {
    key: String,
    /// The cards under it.
    under: usize,
    /// 1 laid out, 0 stacked.
    open: f64,
    stacked: bool,
}

impl Stack {
    fn peeks(&self) -> i32 {
        self.under.min(2) as i32
    }
}

struct Server {
    next: AtomicU32,
    tx: Mutex<channel::Sender<Message>>,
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

/// The spec's (iiibiiay) image: width, height, rowstride, has_alpha, bits_per_sample, channels, data.
fn image_data(value: &Value) -> Option<NoteImage> {
    let (w, h, stride, alpha, bits, channels, data) = <(i32, i32, i32, bool, i32, i32, Vec<u8>)>::try_from(value).ok()?;
    let (pixels, w, h) = image_pixels(w, h, stride, alpha, bits, channels, &data)?;
    Some(NoteImage { pixels: shrink(&pixels, w, h, IMAGE_KEPT), shown: None })
}

/// 8-bit RGB or RGBA rows `stride` bytes apart, as premultiplied B, G, R, A.
fn image_pixels(w: i32, h: i32, stride: i32, alpha: bool, bits: i32, channels: i32, data: &[u8]) -> Option<Pixels> {
    let (w, h, stride, n) = (usize::try_from(w).ok()?, usize::try_from(h).ok()?, usize::try_from(stride).ok()?, usize::try_from(channels).ok()?);
    if bits != 8 || n != if alpha { 4 } else { 3 } || w == 0 || h == 0 || stride < w * n || data.len() < (h - 1) * stride + w * n {
        return None;
    }
    let mut out = Vec::with_capacity(w * h * 4);
    for row in data.chunks(stride).take(h) {
        for p in row[..w * n].chunks_exact(n) {
            let a = if alpha { p[3] as u32 } else { 255 };
            out.extend_from_slice(&[(p[2] as u32 * a / 255) as u8, (p[1] as u32 * a / 255) as u8, (p[0] as u32 * a / 255) as u8, a as u8]);
        }
    }
    Some((out, w as u32, h as u32))
}

/// Fits premultiplied pixels within `px` square, each one the average of those it covers;
/// smaller ones stay as they are.
fn shrink(pixels: &[u8], w: u32, h: u32, px: u32) -> Pixels {
    if w.max(h) <= px {
        return (pixels.to_vec(), w, h);
    }
    let k = px as f64 / w.max(h) as f64;
    let (nw, nh) = (((w as f64 * k).round() as u32).max(1), ((h as f64 * k).round() as u32).max(1));
    let mut out = Vec::with_capacity((nw * nh * 4) as usize);
    for y in 0..nh {
        let (y0, y1) = (y * h / nh, ((y + 1) * h / nh).max(y * h / nh + 1));
        for x in 0..nw {
            let (x0, x1) = (x * w / nw, ((x + 1) * w / nw).max(x * w / nw + 1));
            let mut sum = [0u32; 4];
            for sy in y0..y1 {
                for sx in x0..x1 {
                    let i = ((sy * w + sx) * 4) as usize;
                    for c in 0..4 {
                        sum[c] += pixels[i + c] as u32;
                    }
                }
            }
            let count = (y1 - y0) * (x1 - x0);
            out.extend(sum.map(|s| ((s + count / 2) / count) as u8));
        }
    }
    (out, nw, nh)
}

/// Bodies may carry the spec's small markup even when it is not asked for; it is shown as text.
fn plain(text: &str) -> String {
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

fn ago(since: Instant, now: Instant) -> String {
    match now.saturating_duration_since(since).as_secs() / 60 {
        0 => "지금".to_owned(),
        m @ 1..60 => format!("{m}분 전"),
        m => format!("{}시간 전", m / 60),
    }
}

impl Subline {
    /// Takes the session bus's notification name; another server holding it is left alone.
    pub fn notes_start(&mut self, handle: &LoopHandle<'static, Subline>) {
        let (tx, rx) = channel::channel();
        let server = Server { next: AtomicU32::new(1), tx: Mutex::new(tx) };
        let conn = zbus::blocking::connection::Builder::session().and_then(|b| b.serve_at(PATH, server)).and_then(|b| b.name(IFACE)).and_then(|b| b.build());
        match conn {
            Ok(conn) => {
                tracing::info!("notification server");
                self.notes.conn = Some(conn);
                let _ = handle.insert_source(rx, |event, _, state| {
                    if let channel::Event::Msg(message) = event {
                        state.notes_message(message);
                    }
                });
            }
            Err(err) => tracing::warn!(%err, "no notification server"),
        }
    }

    fn notes_message(&mut self, message: Message) {
        let now = Instant::now();
        match message {
            Message::Notify(note) => {
                let id = note.id;
                tracing::debug!(id, app = note.app, summary = note.summary, "notification");
                let wake = note.expires;
                self.notes.list.retain(|n| n.id != id);
                let show = (!self.notes.quiet || note.critical) && !self.shell.panel.shown(PanelKind::Notifications);
                let critical = note.critical;
                self.notes.list.insert(0, note);
                for gone in self.notes.list.split_off(KEPT.min(self.notes.list.len())) {
                    self.notes_closed(gone.id, 1);
                }
                if show {
                    let reveal = match self.notes.banner.take() {
                        Some(b) => b.reveal,
                        None => Slide::at(0.0),
                    };
                    let mut banner = Banner { id, reveal, until: (!critical).then(|| now + BANNER_TIME) };
                    banner.reveal.go(1.0, 0.0, now, self.recognizer.config.spring_omega);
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
        }
        self.request_redraw();
    }

    pub fn wake_at(&self, at: Instant) {
        let _ = self.loop_handle.insert_source(Timer::from_deadline(at), |_, _, state| {
            state.request_redraw();
            TimeoutAction::Drop
        });
    }

    /// `reason` as the spec counts: 1 expired, 2 dismissed, 3 closed by the app.
    fn notes_remove(&mut self, id: u32, reason: u32) {
        let before = self.notes.list.len();
        let was = self.notes_places(Instant::now());
        self.notes.list.retain(|n| n.id != id);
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

    /// Where each card is in the open panel, and how tall the panel is.
    fn notes_places(&mut self, now: Instant) -> Option<(HashMap<u32, f64>, f64)> {
        let (panel, layout) = self.notes_panel_now(now)?;
        let places = layout.cards.iter().map(|c| (self.notes.list[c.index].id, c.at.y as f64)).collect();
        Some((places, panel.size.h as f64))
    }

    /// The cards left where they were and spring to their new places, the panel's bottom with them.
    fn notes_close_gap(&mut self, (was, was_h): (HashMap<u32, f64>, f64)) {
        let now = Instant::now();
        let omega = self.recognizer.config.spring_omega;
        let Some((places, h)) = self.notes_places(now) else { return };
        for note in &mut self.notes.list {
            if let (Some(old), Some(new)) = (was.get(&note.id), places.get(&note.id)) {
                note.y.hold(note.y.value(now) + old - new);
                note.y.go(0.0, 0.0, now, omega);
            }
        }
        self.notes.height.hold(self.notes.height.value(now) + was_h - h);
        self.notes.height.go(0.0, 0.0, now, omega);
    }

    fn notes_closed(&self, id: u32, reason: u32) {
        if let Some(conn) = &self.notes.conn
            && let Err(err) = conn.emit_signal(None::<&str>, PATH, IFACE, "NotificationClosed", &(id, reason))
        {
            tracing::warn!(%err, "NotificationClosed");
        }
    }

    /// A notification of the shell's own (a saved screenshot), numbered apart from the bus's.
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

    /// A tap on a card or banner: its action, or else its app's window.
    fn notes_activate(&mut self, id: u32, key: Option<String>) {
        let Some(note) = self.notes.list.iter().find(|n| n.id == id) else { return };
        let key = key.or_else(|| note.actions.iter().any(|(k, _)| k == "default").then(|| "default".to_owned()));
        let resident = note.resident;
        match key {
            Some(key) => {
                if let Some(conn) = &self.notes.conn
                    && let Err(err) = conn.emit_signal(None::<&str>, PATH, IFACE, "ActionInvoked", &(id, key.as_str()))
                {
                    tracing::warn!(%err, "ActionInvoked");
                }
            }
            None => {
                let names: Vec<String> = [note.desktop.as_deref(), Some(note.app.as_str())].into_iter().flatten().map(str::to_lowercase).collect();
                let window = self.ribbon.windows().find(|w| {
                    ipc_window(w).app_id.map(|a| a.to_lowercase()).is_some_and(|a| names.iter().any(|n| *n == a || a.rsplit('.').next() == Some(n)))
                });
                if let Some(window) = window.cloned() {
                    self.ribbon.focus_window(&window);
                    self.set_view(subline_ipc::View::Ribbon);
                    self.relayout();
                }
            }
        }
        if !resident {
            self.notes_remove(id, 2);
        }
        if self.shell.panel.shown(PanelKind::Notifications) {
            self.shell.panel.settle(PanelKind::Notifications, false, Instant::now(), self.recognizer.config.spring_omega);
        }
    }

    pub fn notes_tick(&mut self, now: Instant) {
        let omega = self.recognizer.config.spring_omega;
        for note in &mut self.notes.list {
            note.y.settled(now, 0.5);
        }
        self.notes.height.settled(now, 0.5);
        let expired: Vec<u32> = self.notes.list.iter().filter(|n| n.expires.is_some_and(|e| e <= now)).map(|n| n.id).collect();
        for id in expired {
            self.notes_remove(id, 1);
        }
        let swiped: Vec<u32> = self.notes.list.iter_mut().filter_map(|n| (n.x.settled(now, 0.5) && n.x.target != 0.0).then_some(n.id)).collect();
        for id in swiped {
            self.notes_remove(id, 2);
        }
        let held = self.notes.touch.as_ref().is_some_and(|t| t.banner);
        let panel = self.shell.panel.shown(PanelKind::Notifications);
        if let Some(banner) = &mut self.notes.banner {
            if !held && (panel || banner.until.is_some_and(|u| u <= now)) && banner.reveal.target == 1.0 {
                banner.reveal.go(0.0, 0.0, now, omega);
            }
            if banner.reveal.settled(now, 0.002) && banner.reveal.target == 0.0 {
                let id = banner.id;
                self.notes.banner = None;
                if self.notes.list.iter().any(|n| n.id == id && n.transient) {
                    self.notes_remove(id, 1);
                }
            }
        }
        // A group stays open while the panel is out and it has more than one card.
        let groups = self.notes_groups();
        self.notes.groups.retain(|key, open| {
            let settled = open.settled(now, 0.002);
            panel && !(settled && open.target == 0.0) && groups.iter().any(|(k, members)| k == key && members.len() > 1)
        });
        if !panel {
            self.notes.scroll = Slide::default();
        } else if self.notes.touch.as_ref().is_none_or(|t| t.banner)
            && let Some((_, layout)) = self.notes_panel_now(now)
            && self.notes.scroll.target > layout.scroll_max
        {
            // The list got shorter under it: back to its new end.
            self.notes.scroll.go(layout.scroll_max, 0.0, now, omega);
        }
        self.notes.scroll.settled(now, 0.5);
    }

    pub fn notes_animating(&self) -> bool {
        self.notes.banner.as_ref().is_some_and(|b| b.reveal.motion.is_moving())
            || self.notes.list.iter().any(|n| n.x.motion.is_moving())
            || self.notes.scroll.motion.is_moving()
            || self.notes.groups.values().any(|g| g.motion.is_moving())
            || self.notes.list.iter().any(|n| n.y.motion.is_moving())
            || self.notes.height.motion.is_moving()
    }

    /// The panel's groups, newest first, each with its notifications by index, newest first.
    fn notes_groups(&self) -> Vec<(String, Vec<usize>)> {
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

    fn notes_open_group(&mut self, key: String, open: bool) {
        let (now, omega) = (Instant::now(), self.recognizer.config.spring_omega);
        self.notes.groups.entry(key).or_insert_with(|| Slide::at(0.0)).go(if open { 1.0 } else { 0.0 }, 0.0, now, omega);
    }

    fn card_layout(&mut self, index: usize, width: i32, lines: usize) -> CardLayout {
        let note = &self.notes.list[index];
        let text_x = PAD + ICON + ICON_GAP;
        let text_w = width - text_x - PAD;
        let mut y = PAD;
        let header = Point::from((text_x, y));
        y += (APP_FONT * 1.25).ceil() as i32;
        let (summary, body) = (note.summary.clone(), note.body.clone());
        let buttons: Vec<(String, String)> = note.buttons().cloned().collect();
        let mut place = |text: &str, size: f32, block: Block, y: &mut i32| {
            (!text.is_empty()).then(|| {
                *y += LINE_GAP;
                let at = Point::from((text_x, *y));
                *y += self.paint.measure(text, size, block).h;
                (at, block)
            })
        };
        let summary = place(&summary, SUMMARY_FONT, Block { width: text_w, lines: 2, bold: true }, &mut y);
        let body = place(&body, BODY_FONT, Block { width: text_w, lines, bold: false }, &mut y);
        let mut actions = Vec::new();
        if !buttons.is_empty() {
            y += ACTION_GAP + LINE_GAP;
            let n = buttons.len() as i32;
            let w = (text_w - (n - 1) * ACTION_GAP) / n;
            for (i, (key, label)) in buttons.into_iter().enumerate() {
                let rect = Rectangle::new((text_x + i as i32 * (w + ACTION_GAP), y).into(), (w, ACTION_H).into());
                actions.push((rect, key, label));
            }
            y += ACTION_H;
        }
        let h = (y + PAD).max(2 * PAD + ICON);
        CardLayout { size: (width, h).into(), header, summary, body, actions }
    }

    fn card_elements<R>(&mut self, renderer: &mut R, scale: f64, index: usize, loc: Point<i32, Logical>, layout: &CardLayout, bg: [u8; 4], alpha: f32) -> Vec<ShellElement<R>>
    where
        R: Renderer + ImportAll + ImportMem,
        R::TextureId: Clone + Send + 'static,
    {
        let now = self.frame;
        let note = &self.notes.list[index];
        let app = if note.app.is_empty() { "알림".to_owned() } else { note.app.clone() };
        let header = format!("{app} · {}", ago(note.arrived, now));
        let (summary, body, icon_name, desktop) = (note.summary.clone(), note.body.clone(), note.icon.clone(), note.desktop.clone());
        let mut elements = Vec::new();
        let text = |paint: &mut crate::text::Paint, renderer: &mut R, s: &str, size: f32, color, at: Point<i32, Logical>, block: Option<Block>| {
            let label = match block {
                Some(block) => paint.block(s, size, color, scale, block),
                None => paint.label(s, size, color, scale),
            };
            label.element(renderer, loc + at, scale, alpha).map(ShellElement::Memory)
        };
        elements.extend(text(&mut self.paint, renderer, &header, APP_FONT, DIM, layout.header, None));
        if let Some((at, block)) = layout.summary {
            elements.extend(text(&mut self.paint, renderer, &summary, SUMMARY_FONT, WHITE, at, Some(block)));
        }
        if let Some((at, block)) = layout.body {
            elements.extend(text(&mut self.paint, renderer, &body, BODY_FONT, WHITE, at, Some(block)));
        }
        for (rect, _, label) in &layout.actions {
            let l = self.paint.label(label, BODY_FONT, WHITE, scale);
            let at = loc + rect.loc + Point::from(((rect.size.w - l.size.w) / 2, (rect.size.h - l.size.h) / 2));
            elements.extend(l.element(renderer, at, scale, alpha).map(ShellElement::Memory));
        }
        for (rect, _, _) in &layout.actions {
            elements.extend(self.paint.rounded(rect.size, ACTION_H / 2, ACTION_BG, scale).element(renderer, loc + rect.loc, scale, alpha).map(ShellElement::Memory));
        }
        let icon_rect = Rectangle::<i32, Logical>::new(loc + Point::from((PAD, PAD)), (ICON, ICON).into());
        let px = (ICON as f64 * scale).round() as u32;
        let icon = match (self.notes.list[index].image.as_mut(), icon_name, desktop) {
            (Some(image), _, _) => {
                let icon = image.at(px);
                // Not square, it fits the icon's place, centered.
                let (w, h) = icon.pixels();
                let size = Size::from(((w as f64 / scale).round() as i32, (h as f64 / scale).round() as i32));
                let at = icon_rect.loc + Point::from(((ICON - size.w) / 2, (ICON - size.h) / 2));
                Some(icon.element(renderer, Rectangle::new(at, size), scale, alpha))
            }
            (None, Some(name), _) => self.icons.named(&name, px).ready().map(|i| i.element(renderer, icon_rect, scale, alpha)),
            (None, None, Some(desktop)) => self.icons.get(&desktop, px).ready().map(|i| i.element(renderer, icon_rect, scale, alpha)),
            _ => None,
        };
        match icon {
            Some(icon) => elements.extend(icon.map(ShellElement::Memory)),
            None => {
                let initial: String = app.chars().next().map(|c| c.to_uppercase().collect()).unwrap_or_default();
                let l = self.paint.label(&initial, SUMMARY_FONT, WHITE, scale);
                let at = icon_rect.loc + Point::from(((ICON - l.size.w) / 2, (ICON - l.size.h) / 2));
                elements.extend(l.element(renderer, at, scale, alpha).map(ShellElement::Memory));
                elements.extend(self.paint.rounded(icon_rect.size, ICON / 2, ICON_BG, scale).element(renderer, icon_rect.loc, scale, alpha).map(ShellElement::Memory));
            }
        }
        elements.extend(self.paint.rounded(layout.size, CARD_RADIUS, bg, scale).element(renderer, loc, scale, alpha).map(ShellElement::Memory));
        elements
    }

    fn note_w(&self) -> i32 {
        self.view().map_or(NOTE_W, |v| NOTE_W.min(v.size.w - 2 * LIST_PAD))
    }

    fn banner_layout(&mut self) -> Option<(usize, Rectangle<i32, Logical>, CardLayout)> {
        let banner = self.notes.banner.as_ref()?;
        let (id, reveal) = (banner.id, banner.reveal.value(self.frame));
        let index = self.notes.list.iter().position(|n| n.id == id)?;
        let view = self.view()?;
        let width = self.note_w();
        let layout = self.card_layout(index, width, BANNER_LINES);
        let home_y = view.loc.y + STRIP_H + LIST_PAD / 2;
        let y = home_y - ((1.0 - reveal) * (home_y + layout.size.h) as f64).round() as i32;
        let x = view.loc.x + (view.size.w - width) / 2 + self.notes.list[index].x.value(self.frame).round() as i32;
        Some((index, Rectangle::new((x, y).into(), layout.size), layout))
    }

    pub fn banner_elements<R>(&mut self, renderer: &mut R, scale: f64) -> Vec<ShellElement<R>>
    where
        R: Renderer + ImportAll + ImportMem,
        R::TextureId: Clone + Send + 'static,
    {
        let Some((index, rect, layout)) = self.banner_layout() else { return Vec::new() };
        let alpha = fade(self.notes.list[index].x.value(self.frame), rect.size.w);
        self.card_elements(renderer, scale, index, rect.loc, &layout, BANNER_BG, alpha)
    }

    /// The panel's size for what it lists, at most `max_h` tall.
    pub fn notes_panel_size(&mut self, max_h: i32) -> Size<i32, Logical> {
        self.notes_panel_layout(Point::from((0, 0)), max_h, 0.0).size
    }

    /// Every card, newest first, with the list scrolled down by `scroll`. An app's notifications
    /// stack under its newest one until the stack is opened; opening, the cards slide down out
    /// from under it. Past `max_h` the panel stops growing and the list scrolls instead.
    fn notes_panel_layout(&mut self, loc: Point<i32, Logical>, max_h: i32, scroll: f64) -> PanelLayout {
        let width = self.note_w();
        let panel_w = width + 2 * LIST_PAD;
        if self.notes.list.is_empty() {
            let list = Rectangle::new(loc, (panel_w, EMPTY_H + self.notes.height.value(self.frame).round() as i32).into());
            return PanelLayout { size: list.size, scroll_max: 0.0, list, cards: Vec::new(), folds: Vec::new() };
        }
        let top = LIST_PAD + LIST_HEADER;
        let shift = scroll.round() as i32;
        let mut y = top;
        let (mut cards, mut folds) = (Vec::new(), Vec::new());
        for (key, members) in self.notes_groups() {
            let slide = self.notes.groups.get(&key).filter(|_| members.len() > 1);
            let open = if members.len() > 1 { slide.map_or(0.0, |s| s.value(self.frame).clamp(0.0, 1.0)) } else { 1.0 };
            let stacked = members.len() > 1 && slide.is_none_or(|s| s.target == 0.0);
            if members.len() > 1 && open > 0.0 {
                let h = (GROUP_HEADER as f64 * open).round() as i32;
                folds.push((key.clone(), members[0], Rectangle::new(loc + Point::from((LIST_PAD, y - shift)), (width, h).into()), open));
                y += h;
            }
            let (group_top, mut laid) = (y, 0);
            let mut stacked_h = 0;
            for (k, &index) in members.iter().enumerate() {
                let layout = self.card_layout(index, width, PANEL_LINES);
                let h = layout.size.h;
                let settling = self.notes.list[index].y.value(self.frame).round() as i32;
                let at = loc + Point::from((LIST_PAD, group_top + (laid as f64 * open).round() as i32 - shift + settling));
                let stack = (k == 0 && members.len() > 1).then(|| Stack { key: key.clone(), under: members.len() - 1, open, stacked });
                if let Some(stack) = &stack {
                    stacked_h = h + PEEK * stack.peeks();
                }
                let hit = match (stacked, k) {
                    (false, _) => Some(Rectangle::new(at, layout.size)),
                    (true, 0) => Some(Rectangle::new(at, (width, stacked_h).into())),
                    (true, _) => None,
                };
                let alpha = if k == 0 { 1.0 } else { open as f32 };
                cards.push(PanelCard { index, at, layout, alpha, hit, stack });
                laid += h + CARD_GAP;
            }
            let laid_h = laid - CARD_GAP;
            let stacked_h = if members.len() > 1 { stacked_h } else { laid_h };
            y = group_top + (stacked_h as f64 + (laid_h - stacked_h) as f64 * open).round() as i32 + CARD_GAP;
        }
        let full = y - CARD_GAP + LIST_PAD;
        let h = (full + self.notes.height.value(self.frame).round() as i32).min(max_h);
        let list = Rectangle::new(loc + Point::from((0, top)), (panel_w, h - top - LIST_PAD).into());
        PanelLayout { size: (panel_w, h).into(), scroll_max: (full - h) as f64, list, cards, folds }
    }

    /// The panel where it is now, if out, and what it shows.
    fn notes_panel_now(&mut self, now: Instant) -> Option<(Rectangle<i32, Logical>, PanelLayout)> {
        let panel = self.notifications_rect()?;
        let scroll = self.notes.scroll.value(now);
        Some((panel, self.notes_panel_layout(panel.loc, panel.size.h, scroll)))
    }

    fn clear_rect(panel: Rectangle<i32, Logical>) -> Rectangle<i32, Logical> {
        Rectangle::new((panel.loc.x + panel.size.w - LIST_PAD - 120, panel.loc.y + LIST_PAD).into(), (120, LIST_HEADER).into())
    }

    pub fn notes_panel_elements<R>(&mut self, renderer: &mut R, scale: f64, panel: Rectangle<i32, Logical>) -> Vec<ShellElement<R>>
    where
        R: Renderer + ImportAll + ImportMem,
        R::TextureId: Clone + Send + 'static,
    {
        let mut elements = Vec::new();
        if self.notes.list.is_empty() {
            let l = self.paint.label("알림 없음", HEADER_FONT, DIM, scale);
            let at = panel.loc + Point::from(((panel.size.w - l.size.w) / 2, (panel.size.h - l.size.h) / 2));
            elements.extend(l.element(renderer, at, scale, 1.0).map(ShellElement::Memory));
            return elements;
        }
        let Some(view) = self.view() else { return elements };
        let scroll = self.notes.scroll.value(self.frame);
        let layout = self.notes_panel_layout(panel.loc, panel.size.h, scroll);
        let title = self.paint.label("알림", HEADER_FONT, WHITE, scale);
        let mid = |h: i32| (LIST_HEADER - h) / 2;
        let at = panel.loc + Point::from((LIST_PAD + 4, LIST_PAD + mid(title.size.h)));
        elements.extend(title.element(renderer, at, scale, 1.0).map(ShellElement::Memory));
        let clear = Self::clear_rect(panel);
        let l = self.paint.label("모두 지우기", HEADER_FONT, DIM, scale);
        let at = Point::from((clear.loc.x + clear.size.w - l.size.w - 4, clear.loc.y + mid(l.size.h)));
        elements.extend(l.element(renderer, at, scale, 1.0).map(ShellElement::Memory));
        let list = layout.list;
        // Cut off at the list's top and bottom only: a card swiped sideways leaves the panel.
        let clip = Rectangle::<i32, Logical>::new((view.loc.x, list.loc.y).into(), (view.size.w, list.size.h).into()).to_physical_precise_round(scale);
        let shown = |elements: &mut Vec<ShellElement<R>>, rect: Rectangle<i32, Logical>, parts: Vec<ShellElement<R>>| {
            if rect.loc.y < list.loc.y || rect.loc.y + rect.size.h > list.loc.y + list.size.h {
                elements.extend(cropped(parts, clip, scale));
            } else {
                elements.extend(parts);
            }
        };
        let within = |rect: Rectangle<i32, Logical>| rect.loc.y + rect.size.h > list.loc.y && rect.loc.y < list.loc.y + list.size.h;
        for (_, index, rect, open) in layout.folds {
            if !within(rect) {
                continue;
            }
            let alpha = open as f32;
            let app = &self.notes.list[index].app;
            let name = if app.is_empty() { "알림".to_owned() } else { app.clone() };
            let mut parts = Vec::new();
            for (text, right) in [(name.as_str(), false), ("접기", true)] {
                let l = self.paint.label(text, APP_FONT, DIM, scale);
                let x = if right { rect.loc.x + rect.size.w - 4 - l.size.w } else { rect.loc.x + 4 };
                let at = Point::from((x, rect.loc.y + (GROUP_HEADER - l.size.h) / 2 - (GROUP_HEADER - rect.size.h)));
                parts.extend(l.element(renderer, at, scale, alpha).map(ShellElement::Memory));
            }
            shown(&mut elements, rect, parts);
        }
        for card in layout.cards {
            let (index, at, size) = (card.index, card.at, card.layout.size);
            let extent = Rectangle::new(at, (size.w, size.h + card.stack.as_ref().filter(|s| s.open < 1.0).map_or(0, |s| PEEK * s.peeks())).into());
            if !within(extent) || card.alpha <= 0.01 {
                continue;
            }
            let x = self.notes.list[index].x.value(self.frame);
            let alpha = fade(x, size.w);
            let at = at + Point::from((x.round() as i32, 0));
            let mut parts = Vec::new();
            let stack = card.stack.as_ref().filter(|s| s.open < 1.0);
            // A stacked group: how many are under the top card, over it, and their edges below it.
            let stack_alpha = alpha * (1.0 - stack.map_or(1.0, |s| s.open)) as f32;
            if let Some(stack) = stack {
                let l = self.paint.label(&format!("+{}", stack.under), APP_FONT, WHITE, scale);
                let count = Rectangle::new((at.x + size.w - PAD - l.size.w - 14, at.y + PAD + ((APP_FONT * 1.25).ceil() as i32 - COUNT_H) / 2).into(), (l.size.w + 14, COUNT_H).into());
                let label_at = count.loc + Point::from((7, (COUNT_H - l.size.h) / 2));
                parts.extend(l.element(renderer, label_at, scale, stack_alpha).map(ShellElement::Memory));
                parts.extend(self.paint.rounded(count.size, COUNT_H / 2, COUNT_BG, scale).element(renderer, count.loc, scale, stack_alpha).map(ShellElement::Memory));
            }
            parts.extend(self.card_elements(renderer, scale, index, at, &card.layout, CARD_BG, alpha * card.alpha));
            if let Some(stack) = stack {
                let alpha = stack_alpha;
                for k in 1..=stack.peeks() {
                    let inset = PEEK_INSET * k;
                    let peek = Rectangle::<i32, Logical>::new((at.x + inset, at.y + size.h + PEEK * k - 2 * CARD_RADIUS).into(), (size.w - 2 * inset, 2 * CARD_RADIUS).into());
                    let color = PEEK_BG[k as usize - 1];
                    parts.extend(self.paint.rounded(peek.size, CARD_RADIUS, color, scale).element(renderer, peek.loc, scale, alpha).map(ShellElement::Memory));
                }
            }
            shown(&mut elements, extent, parts);
        }
        elements
    }

    /// The banner's finger: pushed up it goes away for now, sideways it is dismissed, tapped it acts.
    pub fn banner_claims(&mut self, event: TouchEvent) -> bool {
        match event {
            TouchEvent::Down { x, y, .. } => {
                let Some(pos) = self.denormalized(x, y) else { return false };
                self.banner_layout().is_some_and(|(_, rect, _)| rect.to_f64().contains(pos))
            }
            TouchEvent::Motion { slot, .. } | TouchEvent::Up { slot } => self.notes.touch.as_ref().is_some_and(|t| t.banner && t.slot == slot),
            TouchEvent::Frame | TouchEvent::Cancel => self.notes.touch.as_ref().is_some_and(|t| t.banner),
        }
    }

    pub fn banner_touch(&mut self, t_us: u64, event: TouchEvent) {
        let now = Instant::now();
        let omega = self.recognizer.config.spring_omega;
        match event {
            TouchEvent::Down { slot, x, y } => {
                let (Some(pos), Some((index, _, _))) = (self.denormalized(x, y), self.banner_layout()) else { return };
                let id = self.notes.list[index].id;
                let from = self.notes.banner.as_ref().map_or(1.0, |b| b.reveal.value(now));
                let velocity = VelocityTracker::new(self.recognizer.config.velocity_window_us);
                self.notes.touch = Some(NoteTouch { slot, start: pos, id: Some(id), stack: None, banner: true, axis: Axis::Undecided, from, velocity });
            }
            TouchEvent::Motion { x, y, .. } => {
                let Some(pos) = self.denormalized(x, y) else { return };
                let threshold = self.mm(self.recognizer.config.move_threshold_mm);
                // From fully out to tucked away: where it is now would move with the finger.
                let height = self.banner_layout().map_or(1.0, |(_, _, l)| (STRIP_H + LIST_PAD / 2 + l.size.h) as f64);
                let Some(touch) = &mut self.notes.touch else { return };
                let d = pos - touch.start;
                if touch.axis == Axis::Undecided && d.x.hypot(d.y) > threshold {
                    touch.axis = if d.x.abs() > d.y.abs() { Axis::Horizontal } else { Axis::Vertical };
                }
                let (id, axis, from) = (touch.id, touch.axis, touch.from);
                match axis {
                    Axis::Horizontal => {
                        touch.velocity.push(t_us, d.x);
                        if let Some(note) = self.notes.list.iter_mut().find(|n| Some(n.id) == id) {
                            note.x.hold(d.x);
                        }
                    }
                    Axis::Vertical => {
                        let reveal = from + d.y / height;
                        touch.velocity.push(t_us, reveal);
                        // Down past fully out it gives a little, like the panels.
                        let reveal = if reveal > 1.0 { 1.0 + rubber_band(reveal - 1.0, 0.05) } else { reveal };
                        if let Some(b) = &mut self.notes.banner {
                            b.reveal.hold(reveal);
                        }
                    }
                    Axis::Undecided => {}
                }
            }
            TouchEvent::Up { .. } => {
                let Some(touch) = self.notes.touch.take() else { return };
                let Some(id) = touch.id else { return };
                let velocity = touch.velocity.velocity();
                match touch.axis {
                    Axis::Undecided => {
                        let key = self.banner_layout().and_then(|(_, rect, layout)| {
                            let local = touch.start - rect.loc.to_f64();
                            layout.actions.iter().find(|(r, _, _)| r.to_f64().contains(local)).map(|(_, k, _)| k.clone())
                        });
                        self.notes_activate(id, key);
                    }
                    Axis::Horizontal => self.notes_swipe_end(id, velocity, now),
                    Axis::Vertical => {
                        if let Some(b) = &mut self.notes.banner {
                            let away = b.reveal.value(now) < 0.75 || velocity < -1.5;
                            b.reveal.go(if away { 0.0 } else { 1.0 }, velocity, now, omega);
                            if !away && b.until.is_some() {
                                b.until = Some(now + BANNER_TIME);
                                self.wake_at(now + BANNER_TIME);
                            }
                        }
                    }
                }
            }
            TouchEvent::Cancel => {
                self.notes.touch = None;
                if let Some(b) = &mut self.notes.banner {
                    b.reveal.go(1.0, 0.0, now, omega);
                }
            }
            TouchEvent::Frame => {}
        }
    }

    /// A card let go sideways: far or fast enough, it flies off and is dismissed.
    fn notes_swipe_end(&mut self, id: u32, velocity: f64, now: Instant) {
        let (omega, w) = (self.recognizer.config.spring_omega, self.note_w() as f64);
        let fast = self.mm_per_s(velocity) > self.recognizer.config.edge_flick_mm_s;
        let Some(note) = self.notes.list.iter_mut().find(|n| n.id == id) else { return };
        let x = note.x.value(now);
        let flick = fast && velocity.signum() == x.signum();
        let target = if x.abs() > w / 3.0 || flick { x.signum() * (w + 2.0 * LIST_PAD as f64) } else { 0.0 };
        note.x.go(target, velocity, now, omega);
    }

    pub fn mm_per_s(&self, px_per_s: f64) -> f64 {
        px_per_s.abs() / self.mm(1.0)
    }

    /// A finger came down in the notifications panel. One that catches the list gliding stops it
    /// there and does no more.
    pub fn notes_panel_down(&mut self, slot: u32, pos: Point<f64, Logical>) {
        let now = Instant::now();
        let Some((_, layout)) = self.notes_panel_now(now) else { return };
        let gliding = self.notes.scroll.motion.velocity(now).abs() > self.mm(10.0);
        let from = self.notes.scroll.value(now);
        if matches!(self.notes.scroll.motion, Motion::Spring { .. }) {
            self.notes.scroll.hold(from);
        }
        let under = layout.cards.iter().find(|c| c.hit.is_some_and(|r| r.to_f64().contains(pos))).filter(|_| !gliding && layout.list.to_f64().contains(pos));
        let id = under.map(|c| self.notes.list[c.index].id);
        let stack = under.and_then(|c| c.stack.as_ref()).filter(|s| s.stacked).map(|s| s.key.clone());
        let velocity = VelocityTracker::new(self.recognizer.config.velocity_window_us);
        self.notes.touch = Some(NoteTouch { slot, start: pos, id, stack, banner: false, axis: Axis::Undecided, from, velocity });
    }

    /// Whether the panel's finger is swiping a card sideways or scrolling the list (and so not
    /// moving the panel). Pushed up from the list's end, or held by its header, the panel goes.
    pub fn notes_panel_motion(&mut self, t_us: u64, pos: Point<f64, Logical>, panel_moved: bool) -> bool {
        let threshold = self.mm(self.recognizer.config.move_threshold_mm);
        let Some((_, layout)) = self.notes_panel_now(Instant::now()) else { return false };
        let Some(touch) = &mut self.notes.touch else { return false };
        let d = pos - touch.start;
        if touch.axis == Axis::Undecided && !panel_moved {
            let at_end = touch.from >= layout.scroll_max - 0.5;
            if touch.id.is_some() && d.x.abs() > threshold && d.x.abs() > d.y.abs() {
                touch.axis = Axis::Horizontal;
            } else if d.y.abs() > threshold
                && d.y.abs() >= d.x.abs()
                && layout.scroll_max > 0.0
                && layout.list.to_f64().contains(touch.start)
                && !(d.y < 0.0 && at_end)
            {
                touch.axis = Axis::Vertical;
            }
        }
        match touch.axis {
            Axis::Horizontal => {
                touch.velocity.push(t_us, d.x);
                for id in self.notes_swiped() {
                    if let Some(note) = self.notes.list.iter_mut().find(|n| n.id == id) {
                        note.x.hold(d.x);
                    }
                }
            }
            Axis::Vertical => {
                let raw = touch.from - d.y;
                touch.velocity.push(t_us, raw);
                // Past either end the list gives a little, and no more.
                let (max, limit) = (layout.scroll_max, layout.list.size.h as f64 * 0.1);
                let shown = if raw < 0.0 {
                    -rubber_band(-raw, limit)
                } else if raw > max {
                    max + rubber_band(raw - max, limit)
                } else {
                    raw
                };
                self.notes.scroll.hold(shown);
                self.request_redraw();
            }
            Axis::Undecided => return false,
        }
        true
    }

    /// The panel's finger lifted; true if a card swipe, a scroll or a tap took it.
    pub fn notes_panel_up(&mut self, panel_moved: bool) -> bool {
        let now = Instant::now();
        let Some(touch) = self.notes.touch.take() else { return false };
        let Some((panel, layout)) = self.notes_panel_now(now) else { return false };
        if self.notes_scroll_release(&layout, (touch.axis == Axis::Vertical).then(|| touch.velocity.velocity()), now) {
            return true;
        }
        if touch.axis == Axis::Horizontal {
            let velocity = touch.velocity.velocity();
            self.notes.touch = Some(touch);
            for id in self.notes_swiped() {
                self.notes_swipe_end(id, velocity, now);
            }
            self.notes.touch = None;
            return true;
        }
        if panel_moved {
            return false;
        }
        if !self.notes.list.is_empty() && Self::clear_rect(panel).to_f64().contains(touch.start) {
            self.notes_clear();
            return true;
        }
        if let Some((key, ..)) = layout.folds.into_iter().find(|(_, _, rect, _)| rect.to_f64().contains(touch.start)) {
            self.notes_open_group(key, false);
            return true;
        }
        let Some(id) = touch.id else { return false };
        let key = layout.cards.iter().find(|c| self.notes.list[c.index].id == id).and_then(|c| {
            let local = touch.start - c.at.to_f64();
            c.layout.actions.iter().find(|(r, _, _)| r.to_f64().contains(local)).map(|(_, k, _)| k.clone())
        });
        // A stacked group's buttons are its top card's; anywhere else, a tap opens it.
        if key.is_none()
            && let Some(group) = touch.stack
        {
            self.notes_open_group(group, true);
            return true;
        }
        self.notes_activate(id, key);
        true
    }

    /// The cards the panel's finger swipes: the one under it, or a stacked group's every one.
    fn notes_swiped(&self) -> Vec<u32> {
        let Some(touch) = &self.notes.touch else { return Vec::new() };
        match &touch.stack {
            Some(group) => self.notes.list.iter().filter(|n| n.group() == *group).map(|n| n.id).collect(),
            None => touch.id.into_iter().collect(),
        }
    }

    /// Lets the list go: on with the finger's speed if it was scrolling (true), or else back
    /// within its ends from where a finger caught it.
    fn notes_scroll_release(&mut self, layout: &PanelLayout, velocity: Option<f64>, now: Instant) -> bool {
        let config = &self.recognizer.config;
        let (decel, omega) = (config.projection_decel_s, config.spring_omega);
        let (scroll, max) = (&mut self.notes.scroll, layout.scroll_max);
        let current = scroll.value(now);
        match velocity {
            Some(velocity) => {
                let target = projected(current, velocity, decel).clamp(0.0, max);
                let inside = (0.0..=max).contains(&current);
                scroll.go(target, if inside { velocity } else { 0.0 }, now, omega);
                true
            }
            None => {
                if matches!(scroll.motion, Motion::Drag { .. }) {
                    scroll.go(current.clamp(0.0, max), 0.0, now, omega);
                }
                false
            }
        }
    }

    pub fn notes_panel_cancel(&mut self) {
        let now = Instant::now();
        if let Some((_, layout)) = self.notes_panel_now(now) {
            self.notes_scroll_release(&layout, None, now);
        }
        for id in self.notes_swiped() {
            if let Some(note) = self.notes.list.iter_mut().find(|n| n.id == id) {
                note.x.go(0.0, 0.0, now, self.recognizer.config.spring_omega);
            }
        }
        self.notes.touch = None;
    }

    pub fn notes_state(&self) -> (Vec<subline_ipc::Notification>, Option<u32>) {
        let list = self.notes.list.iter().map(|n| subline_ipc::Notification { id: n.id, app: n.app.clone(), summary: n.summary.clone(), body: n.body.clone() }).collect();
        (list, self.notes.banner.as_ref().filter(|b| b.reveal.target == 1.0).map(|b| b.id))
    }
}

fn cropped<R>(elements: Vec<ShellElement<R>>, clip: Rectangle<i32, Physical>, scale: f64) -> Vec<ShellElement<R>>
where
    R: Renderer + ImportAll + ImportMem,
    R::TextureId: Clone + Send + 'static,
{
    elements
        .into_iter()
        .filter_map(|e| match e {
            ShellElement::Memory(m) => CropRenderElement::from_element(m, scale, clip).map(ShellElement::Cropped),
            other => Some(other),
        })
        .collect()
}

/// Fades a card as it is swiped toward its width.
fn fade(x: f64, width: i32) -> f32 {
    (1.0 - x.abs() / width as f64).clamp(0.0, 1.0) as f32
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn markup_is_shown_as_text() {
        assert_eq!(plain("<b>Done</b> &amp; saved to <i>~/a&lt;b&gt;</i> "), "Done & saved to ~/a<b>");
    }

    #[test]
    fn image_data_becomes_premultiplied_argb() {
        // RGBA, half-transparent red then opaque blue on a row; green and clear below.
        let rgba = [255, 0, 0, 128, 0, 0, 255, 255, 0, 255, 0, 255, 9, 9, 9, 0];
        let (px, w, h) = image_pixels(2, 2, 8, true, 8, 4, &rgba).unwrap();
        assert_eq!((w, h), (2, 2));
        assert_eq!(px, [0, 0, 128, 128, 255, 0, 0, 255, 0, 255, 0, 255, 0, 0, 0, 0]);
        // RGB rows padded to 8 bytes.
        let rgb = [10, 20, 30, 40, 50, 60, 0, 0, 70, 80, 90, 100, 110, 120, 0, 0];
        let (px, _, _) = image_pixels(2, 2, 8, false, 8, 3, &rgb).unwrap();
        assert_eq!(px[..8], [30, 20, 10, 255, 60, 50, 40, 255]);
        assert_eq!(px[8..], [90, 80, 70, 255, 120, 110, 100, 255]);
        assert!(image_pixels(2, 2, 8, false, 8, 4, &rgb).is_none(), "channels must match alpha");
        assert!(image_pixels(2, 2, 8, true, 8, 4, &rgba[..12]).is_none(), "short data");
        assert!(image_pixels(2, 2, 8, true, 16, 4, &rgba).is_none(), "8 bits a sample only");
    }

    #[test]
    fn large_images_shrink_by_averaging() {
        let px: Vec<u8> = [[0u8, 0, 0, 255], [200, 100, 50, 255], [100, 100, 100, 255], [100, 100, 100, 255]].concat();
        let (out, w, h) = shrink(&px, 4, 1, 2);
        assert_eq!((w, h), (2, 1));
        assert_eq!(out, [100, 50, 25, 255, 100, 100, 100, 255]);
        assert_eq!(shrink(&px, 4, 1, 8), (px.clone(), 4, 1), "small enough stays");
    }

    #[test]
    fn age_in_words() {
        let now = Instant::now();
        let t = |s| now - Duration::from_secs(s);
        assert_eq!(ago(now, now), "지금");
        assert_eq!(ago(t(150), now), "2분 전");
        assert_eq!(ago(t(7300), now), "2시간 전");
    }
}
