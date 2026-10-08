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
    backend::renderer::{ImportAll, ImportMem, Renderer},
    reexports::calloop::{
        LoopHandle, channel,
        timer::{TimeoutAction, Timer},
    },
    utils::{Logical, Point, Rectangle, Size},
};
use subline_gesture::TouchEvent;
use zbus::zvariant::OwnedValue;

use crate::{
    ipc::ipc_window,
    motion::Motion,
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

const WHITE: [u8; 4] = [235, 235, 235, 255];
const DIM: [u8; 4] = [160, 163, 170, 255];
const CARD_BG: [u8; 4] = [48, 51, 58, 255];
const BANNER_BG: [u8; 4] = [40, 43, 49, 255];
const ACTION_BG: [u8; 4] = [64, 68, 77, 255];
const ICON_BG: [u8; 4] = [70, 74, 84, 255];

pub enum Message {
    Notify(Note),
    Close(u32),
}

/// A value that springs to a target and can be held by a finger on the way.
#[derive(Debug, Default, Clone, Copy)]
struct Slide {
    target: f64,
    motion: Motion,
}

impl Slide {
    fn at(target: f64) -> Self {
        Self { target, motion: Motion::Still }
    }

    fn value(&self, now: Instant) -> f64 {
        self.target + self.motion.value(now)
    }

    fn hold(&mut self, value: f64) {
        self.motion = Motion::Drag { offset: value - self.target };
    }

    fn go(&mut self, target: f64, velocity: f64, now: Instant, omega: f64) {
        let value = self.value(now);
        self.target = target;
        self.motion = Motion::Drag { offset: value - target };
        self.motion.release(velocity, now, omega);
    }

    fn settled(&mut self, now: Instant, within: f64) -> bool {
        !self.motion.tick(now, within)
    }
}

pub struct Note {
    pub id: u32,
    app: String,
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
}

impl Note {
    fn buttons(&self) -> impl Iterator<Item = &(String, String)> {
        self.actions.iter().filter(|(key, _)| key != "default").take(3)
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
    banner: bool,
    axis: Axis,
    from: f64,
    last: (Point<f64, Logical>, Instant),
    velocity: f64,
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
        let note = Note {
            id,
            app: app_name,
            icon: text("image-path").or_else(|| text("image_path")).or(Some(app_icon).filter(|s| !s.is_empty())),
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

    fn wake_at(&self, at: Instant) {
        let _ = self.loop_handle.insert_source(Timer::from_deadline(at), |_, _, state| {
            state.request_redraw();
            TimeoutAction::Drop
        });
    }

    /// `reason` as the spec counts: 1 expired, 2 dismissed, 3 closed by the app.
    fn notes_remove(&mut self, id: u32, reason: u32) {
        let before = self.notes.list.len();
        self.notes.list.retain(|n| n.id != id);
        if self.notes.banner.as_ref().is_some_and(|b| b.id == id) {
            self.notes.banner = None;
        }
        if self.notes.list.len() != before {
            self.notes_closed(id, reason);
        }
    }

    fn notes_closed(&self, id: u32, reason: u32) {
        if let Some(conn) = &self.notes.conn
            && let Err(err) = conn.emit_signal(None::<&str>, PATH, IFACE, "NotificationClosed", &(id, reason))
        {
            tracing::warn!(%err, "NotificationClosed");
        }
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
    }

    pub fn notes_animating(&self) -> bool {
        self.notes.banner.as_ref().is_some_and(|b| b.reveal.motion.is_moving()) || self.notes.list.iter().any(|n| n.x.motion.is_moving())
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
        let icon = match (icon_name, desktop) {
            (Some(name), _) => self.icons.named(&name, px).ready().map(|i| i.element(renderer, icon_rect, scale, alpha)),
            (None, Some(desktop)) => self.icons.get(&desktop, px).ready().map(|i| i.element(renderer, icon_rect, scale, alpha)),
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
        let (size, _, _) = self.notes_panel_layout(Point::from((0, 0)), max_h);
        size
    }

    /// The cards that fit, by index, where they go, and how many are left out.
    fn notes_panel_layout(&mut self, loc: Point<i32, Logical>, max_h: i32) -> (Size<i32, Logical>, Vec<(usize, Point<i32, Logical>, CardLayout)>, usize) {
        let width = self.note_w();
        if self.notes.list.is_empty() {
            return ((width + 2 * LIST_PAD, EMPTY_H).into(), Vec::new(), 0);
        }
        let mut y = LIST_PAD + LIST_HEADER;
        let mut cards = Vec::new();
        for index in 0..self.notes.list.len() {
            let layout = self.card_layout(index, width, PANEL_LINES);
            if y + layout.size.h + LIST_PAD > max_h && !cards.is_empty() {
                break;
            }
            let at = loc + Point::from((LIST_PAD, y));
            y += layout.size.h + CARD_GAP;
            cards.push((index, at, layout));
        }
        let more = self.notes.list.len() - cards.len();
        if more > 0 {
            y += LIST_HEADER - CARD_GAP;
        }
        ((width + 2 * LIST_PAD, y - CARD_GAP + LIST_PAD).into(), cards, more)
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
        let (_, cards, more) = self.notes_panel_layout(panel.loc, panel.size.h);
        let title = self.paint.label("알림", HEADER_FONT, WHITE, scale);
        let mid = |h: i32| (LIST_HEADER - h) / 2;
        let at = panel.loc + Point::from((LIST_PAD + 4, LIST_PAD + mid(title.size.h)));
        elements.extend(title.element(renderer, at, scale, 1.0).map(ShellElement::Memory));
        let clear = Self::clear_rect(panel);
        let l = self.paint.label("모두 지우기", HEADER_FONT, DIM, scale);
        let at = Point::from((clear.loc.x + clear.size.w - l.size.w - 4, clear.loc.y + mid(l.size.h)));
        elements.extend(l.element(renderer, at, scale, 1.0).map(ShellElement::Memory));
        if more > 0 {
            let l = self.paint.label(&format!("알림 {more}개 더"), HEADER_FONT, DIM, scale);
            let at = Point::from((panel.loc.x + (panel.size.w - l.size.w) / 2, panel.loc.y + panel.size.h - LIST_PAD - LIST_HEADER + mid(l.size.h)));
            elements.extend(l.element(renderer, at, scale, 1.0).map(ShellElement::Memory));
        }
        for (index, at, layout) in cards {
            let x = self.notes.list[index].x.value(self.frame);
            let alpha = fade(x, layout.size.w);
            elements.extend(self.card_elements(renderer, scale, index, at + Point::from((x.round() as i32, 0)), &layout, CARD_BG, alpha));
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

    pub fn banner_touch(&mut self, event: TouchEvent) {
        let now = Instant::now();
        let omega = self.recognizer.config.spring_omega;
        match event {
            TouchEvent::Down { slot, x, y } => {
                let (Some(pos), Some((index, _, _))) = (self.denormalized(x, y), self.banner_layout()) else { return };
                let id = self.notes.list[index].id;
                let from = self.notes.banner.as_ref().map_or(1.0, |b| b.reveal.value(now));
                self.notes.touch = Some(NoteTouch { slot, start: pos, id: Some(id), banner: true, axis: Axis::Undecided, from, last: (pos, now), velocity: 0.0 });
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
                let dt = now.duration_since(touch.last.1).as_secs_f64().max(1e-3);
                let (id, axis, from) = (touch.id, touch.axis, touch.from);
                match axis {
                    Axis::Horizontal => {
                        touch.velocity = (pos.x - touch.last.0.x) / dt;
                        if let Some(note) = self.notes.list.iter_mut().find(|n| Some(n.id) == id) {
                            note.x.hold(d.x);
                        }
                    }
                    Axis::Vertical => {
                        touch.velocity = (pos.y - touch.last.0.y) / dt / height;
                        // Down past fully out it gives a little, like the panels.
                        let reveal = from + d.y / height;
                        let reveal = if reveal > 1.0 { 1.0 + subline_gesture::rubber_band(reveal - 1.0, 0.05) } else { reveal };
                        if let Some(b) = &mut self.notes.banner {
                            b.reveal.hold(reveal);
                        }
                    }
                    Axis::Undecided => {}
                }
                if let Some(touch) = &mut self.notes.touch {
                    touch.last = (pos, now);
                }
            }
            TouchEvent::Up { .. } => {
                let Some(touch) = self.notes.touch.take() else { return };
                let Some(id) = touch.id else { return };
                match touch.axis {
                    Axis::Undecided => {
                        let key = self.banner_layout().and_then(|(_, rect, layout)| {
                            let local = touch.start - rect.loc.to_f64();
                            layout.actions.iter().find(|(r, _, _)| r.to_f64().contains(local)).map(|(_, k, _)| k.clone())
                        });
                        self.notes_activate(id, key);
                    }
                    Axis::Horizontal => self.notes_swipe_end(id, touch.velocity, now),
                    Axis::Vertical => {
                        if let Some(b) = &mut self.notes.banner {
                            let away = b.reveal.value(now) < 0.75 || touch.velocity < -1.5;
                            b.reveal.go(if away { 0.0 } else { 1.0 }, touch.velocity, now, omega);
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

    fn mm_per_s(&self, px_per_s: f64) -> f64 {
        px_per_s.abs() / self.mm(1.0)
    }

    /// A finger came down in the notifications panel.
    pub fn notes_panel_down(&mut self, slot: u32, pos: Point<f64, Logical>) {
        let Some(panel) = self.notifications_rect() else { return };
        let (_, cards, _) = self.notes_panel_layout(panel.loc, panel.size.h);
        let id = cards.iter().find(|(_, at, l)| Rectangle::new(*at, l.size).to_f64().contains(pos)).map(|(i, _, _)| self.notes.list[*i].id);
        self.notes.touch = Some(NoteTouch { slot, start: pos, id, banner: false, axis: Axis::Undecided, from: 0.0, last: (pos, Instant::now()), velocity: 0.0 });
    }

    /// Whether the panel's finger is swiping a card sideways (and so not moving the panel).
    pub fn notes_panel_motion(&mut self, pos: Point<f64, Logical>, panel_moved: bool) -> bool {
        let threshold = self.mm(self.recognizer.config.move_threshold_mm);
        let now = Instant::now();
        let Some(touch) = &mut self.notes.touch else { return false };
        let d = pos - touch.start;
        if touch.axis == Axis::Undecided && !panel_moved && touch.id.is_some() && d.x.abs() > threshold && d.x.abs() > d.y.abs() {
            touch.axis = Axis::Horizontal;
        }
        if touch.axis != Axis::Horizontal {
            return false;
        }
        let dt = now.duration_since(touch.last.1).as_secs_f64().max(1e-3);
        touch.velocity = (pos.x - touch.last.0.x) / dt;
        touch.last = (pos, now);
        let id = touch.id;
        if let Some(note) = self.notes.list.iter_mut().find(|n| Some(n.id) == id) {
            note.x.hold(d.x);
        }
        true
    }

    /// The panel's finger lifted; true if a card swipe or tap took it.
    pub fn notes_panel_up(&mut self, panel_moved: bool) -> bool {
        let Some(touch) = self.notes.touch.take() else { return false };
        if touch.axis == Axis::Horizontal {
            if let Some(id) = touch.id {
                self.notes_swipe_end(id, touch.velocity, Instant::now());
            }
            return true;
        }
        if panel_moved {
            return false;
        }
        let Some(panel) = self.notifications_rect() else { return false };
        if !self.notes.list.is_empty() && Self::clear_rect(panel).to_f64().contains(touch.start) {
            self.notes_clear();
            return true;
        }
        let Some(id) = touch.id else { return false };
        let (_, cards, _) = self.notes_panel_layout(panel.loc, panel.size.h);
        let key = cards.iter().find(|(i, _, _)| self.notes.list[*i].id == id).and_then(|(_, at, layout)| {
            let local = touch.start - at.to_f64();
            layout.actions.iter().find(|(r, _, _)| r.to_f64().contains(local)).map(|(_, k, _)| k.clone())
        });
        self.notes_activate(id, key);
        true
    }

    pub fn notes_panel_cancel(&mut self) {
        if let Some(touch) = self.notes.touch.take()
            && let Some(id) = touch.id
            && let Some(note) = self.notes.list.iter_mut().find(|n| n.id == id)
        {
            note.x.go(0.0, 0.0, Instant::now(), self.recognizer.config.spring_omega);
        }
    }

    pub fn notes_state(&self) -> (Vec<subline_ipc::Notification>, Option<u32>) {
        let list = self.notes.list.iter().map(|n| subline_ipc::Notification { id: n.id, app: n.app.clone(), summary: n.summary.clone(), body: n.body.clone() }).collect();
        (list, self.notes.banner.as_ref().filter(|b| b.reveal.target == 1.0).map(|b| b.id))
    }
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
    fn age_in_words() {
        let now = Instant::now();
        let t = |s| now - Duration::from_secs(s);
        assert_eq!(ago(now, now), "지금");
        assert_eq!(ago(t(150), now), "2분 전");
        assert_eq!(ago(t(7300), now), "2시간 전");
    }
}
