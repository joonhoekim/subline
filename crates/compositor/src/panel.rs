//! The panels that come out from under the strip, and the pages they show.

mod media;
mod monitor;

use std::time::Instant;

use smithay::{
    backend::renderer::{ImportAll, ImportMem, Renderer},
    input::keyboard::{Keysym, ModifiersState},
    utils::{Logical, Point, Rectangle, Size},
};
use subline_gesture::{TouchEvent, VelocityTracker, projected, rubber_band};

pub use media::MediaView;

use crate::providers::Consumer;
use crate::theme::{ACCENT, DIM_COOL, FONT, PANEL_BG, RADIUS_LARGE, WHITE};
use crate::{motion::Slide, render::ShellElement, state::Subline, strip::STRIP_H};

/// Where a panel comes out: the notifications from the strip's centre, control center from its right.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PanelKind {
    ControlCenter,
    Notifications,
}

/// What a panel shows. The notifications panel holds its pages as tabs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PageId {
    Notifications,
    Monitor,
    Media,
    ControlCenter,
}

impl PageId {
    fn title(self) -> &'static str {
        match self {
            Self::Notifications => "알림",
            Self::Monitor => "시스템",
            Self::Media => "미디어",
            Self::ControlCenter => "",
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::Notifications => "notifications",
            Self::Monitor => "monitor",
            Self::Media => "media",
            Self::ControlCenter => "control-center",
        }
    }
}

/// The tab header's height, drawn only while there is more than one tab.
const TAB_H: i32 = 44;
const TAB_PAD: i32 = 8;
/// How far past the first or last tab the pages give, in tabs.
const TAB_GIVE: f64 = 0.15;

fn header_h(tabs: usize) -> i32 {
    if tabs > 1 { TAB_H } else { 0 }
}

/// What a page is handed: a finger, or the pointer with its button held, which comes as a
/// finger; the wheel; keys.
#[derive(Debug, Clone, Copy)]
pub enum PageInput {
    Down { slot: u32, pos: Point<f64, Logical> },
    /// `panel_moved` once the panel itself follows the finger.
    Motion { t_us: u64, pos: Point<f64, Logical>, panel_moved: bool },
    Up { start: Point<f64, Logical>, panel_moved: bool },
    Cancel,
    /// Logical px, down and right positive.
    Scroll { pos: Point<f64, Logical>, delta: Point<f64, Logical> },
    // No page takes keys yet; the tabs do.
    #[allow(dead_code)]
    Key { sym: Keysym, mods: ModifiersState },
}

/// Where a finger landed on a panel.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Region {
    Header,
    Content,
}

/// A finger on the open panel.
#[derive(Debug, Clone, Copy)]
pub struct PanelFinger {
    pub slot: u32,
    pub start: Point<f64, Logical>,
    /// The reveal when it landed.
    pub from: f64,
    /// The panel follows it up or down.
    pub moved: bool,
    pub region: Region,
    /// Sideways over the header: the tabs follow it, from where they stood when it landed.
    pub switching: Option<f64>,
}

/// `reveal` 0 is tucked under the strip, 1 fully out. A display's own, with what its pages show.
pub struct Panel {
    pub kind: Option<PanelKind>,
    pub finger: Option<PanelFinger>,
    reveal: Slide,
    /// The notifications panel's tab, kept while it is away.
    pub tab: PageId,
    /// Where the tabs stand, counted in tabs from the first: whole at rest, between while they
    /// follow a finger or spring into place.
    pub slide: Slide,
    swipe: Option<VelocityTracker>,
    /// While pages slide across, what they are cut to.
    pub clip: Option<Rectangle<i32, Logical>>,
    pub notes: crate::notify::NotesView,
    pub cc: crate::control_center::CcView,
    pub media: MediaView,
}

impl std::fmt::Debug for Panel {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Panel")
            .field("kind", &self.kind)
            .field("finger", &self.finger)
            .field("reveal", &self.reveal)
            .field("tab", &self.tab)
            .finish_non_exhaustive()
    }
}

impl Default for Panel {
    fn default() -> Self {
        Self {
            kind: None,
            finger: None,
            reveal: Slide::at(0.0),
            tab: PageId::Notifications,
            slide: Slide::at(0.0),
            swipe: None,
            clip: None,
            notes: Default::default(),
            cc: Default::default(),
            media: Default::default(),
        }
    }
}

impl Panel {
    pub fn reveal(&self, now: Instant) -> f64 {
        self.reveal.value(now).max(0.0)
    }

    pub fn is_open(&self, kind: PanelKind) -> bool {
        self.kind == Some(kind) && self.reveal.target == 1.0
    }

    /// Shown at all, open or on its way.
    pub fn shown(&self, kind: PanelKind) -> bool {
        self.kind == Some(kind)
    }

    /// `page` is the page shown, open or on its way.
    pub fn showing(&self, page: PageId) -> bool {
        self.page() == Some(page)
    }

    pub fn is_moving(&self) -> bool {
        self.reveal.motion.is_moving()
    }

    pub fn drag(&mut self, kind: PanelKind, reveal: f64) {
        if self.kind != Some(kind) {
            self.reveal = Slide::at(0.0);
        }
        self.kind = Some(kind);
        self.reveal.hold(reveal);
    }

    pub fn settle(&mut self, kind: PanelKind, open: bool, now: Instant, omega: f64) {
        if self.kind != Some(kind) {
            self.reveal = Slide::at(0.0);
        }
        self.kind = Some(kind);
        self.reveal.go(if open { 1.0 } else { 0.0 }, 0.0, now, omega);
    }

    pub fn tick(&mut self, now: Instant) -> bool {
        let moving = !self.reveal.settled(now, crate::motion::SETTLED);
        if !moving && self.reveal.target == 0.0 {
            self.kind = None;
        }
        moving
    }

    /// The page `kind` shows here.
    pub fn page_of(&self, kind: PanelKind) -> PageId {
        match kind {
            PanelKind::Notifications => self.tab,
            PanelKind::ControlCenter => PageId::ControlCenter,
        }
    }

    /// The page shown, if any.
    pub fn page(&self) -> Option<PageId> {
        self.kind.map(|kind| self.page_of(kind))
    }

    /// The notifications panel is out with `index` of its tabs in sight, still or sliding.
    fn sees(&self, index: Option<usize>, now: Instant) -> bool {
        self.shown(PanelKind::Notifications) && index.is_some_and(|i| (self.slide.value(now) - i as f64).abs() < 1.0)
    }
}

/// The header lies along the panel's top; with one tab it has no height and all is content.
pub fn region_at(panel: Rectangle<i32, Logical>, header_h: i32, pos: Point<f64, Logical>) -> Region {
    if pos.y < (panel.loc.y + header_h) as f64 { Region::Header } else { Region::Content }
}

/// The tabs' places in the header, side by side and equally wide.
pub fn tab_cells(header: Rectangle<i32, Logical>, count: usize) -> Vec<Rectangle<i32, Logical>> {
    let n = count.max(1) as i32;
    let w = (header.size.w - 2 * TAB_PAD) / n;
    (0..n).map(|i| Rectangle::new((header.loc.x + TAB_PAD + i * w, header.loc.y + TAB_PAD).into(), (w, header.size.h - TAB_PAD).into())).collect()
}

/// The tab under `x` in the header.
pub fn tab_at(header: Rectangle<i32, Logical>, count: usize, x: f64) -> usize {
    let w = (header.size.w - 2 * TAB_PAD) as f64 / count.max(1) as f64;
    (((x - (header.loc.x + TAB_PAD) as f64) / w).floor().max(0.0) as usize).min(count.saturating_sub(1))
}

/// Pulled past the first or the last tab, the pages give a little.
pub fn banded(pos: f64, last: usize) -> f64 {
    let last = last as f64;
    if pos < 0.0 {
        -rubber_band(-pos, TAB_GIVE)
    } else if pos > last {
        last + rubber_band(pos - last, TAB_GIVE)
    } else {
        pos
    }
}

/// The tab a swipe across the header comes to rest on: where it was let go, carried on by its
/// speed [tabs/s], and no further than the next tab from where it began.
pub fn snap_tab(from: usize, pos: f64, velocity: f64, decel_s: f64, count: usize) -> usize {
    let aim = projected(pos, velocity, decel_s).round();
    let (lo, hi) = (from.saturating_sub(1) as f64, (from + 1).min(count.saturating_sub(1)) as f64);
    aim.clamp(lo, hi) as usize
}

/// Ctrl+Tab and Ctrl+Shift+Tab go round the tabs; Left and Right stop at the ends. The step, and
/// whether it goes round.
pub fn tab_step(sym: Keysym, mods: ModifiersState) -> Option<(isize, bool)> {
    let other = mods.alt || mods.logo;
    match sym {
        Keysym::Tab | Keysym::ISO_Left_Tab if mods.ctrl && !other => Some((if mods.shift || sym == Keysym::ISO_Left_Tab { -1 } else { 1 }, true)),
        Keysym::Left | Keysym::Right if !(mods.ctrl || mods.shift || other) => Some((if sym == Keysym::Left { -1 } else { 1 }, false)),
        _ => None,
    }
}

/// `step` along from `index` of `count`.
pub fn stepped(index: usize, step: isize, wraps: bool, count: usize) -> usize {
    let n = count.max(1) as isize;
    let to = index as isize + step;
    if wraps { to.rem_euclid(n) as usize } else { to.clamp(0, n - 1) as usize }
}

impl Subline {
    /// The pages a panel holds, in order. The notifications panel's other tabs can be turned off.
    pub fn panel_tabs(&self, kind: PanelKind) -> Vec<PageId> {
        match kind {
            PanelKind::ControlCenter => vec![PageId::ControlCenter],
            PanelKind::Notifications => {
                let mut tabs = vec![PageId::Notifications];
                if self.settings.flag("panel.system_tab") {
                    tabs.push(PageId::Monitor);
                }
                if self.settings.flag("panel.media_tab") {
                    tabs.push(PageId::Media);
                }
                tabs
            }
        }
    }

    fn page_size(&mut self, page: PageId, max_h: i32) -> Size<i32, Logical> {
        match page {
            PageId::Notifications => self.notes_panel_size(max_h),
            PageId::Monitor => self.monitor_size(),
            PageId::Media => self.media_size(),
            PageId::ControlCenter => self.cc_size(),
        }
    }

    /// True if the page keeps it: a finger it moves with rather than the panel, a lift it acts on.
    fn page_input(&mut self, page: PageId, input: PageInput) -> bool {
        match (page, input) {
            (PageId::Notifications, PageInput::Down { slot, pos }) => {
                self.notes_panel_down(slot, pos);
                true
            }
            (PageId::Notifications, PageInput::Motion { t_us, pos, panel_moved }) => self.notes_panel_motion(t_us, pos, panel_moved),
            (PageId::Notifications, PageInput::Up { panel_moved, .. }) => self.notes_panel_up(panel_moved),
            (PageId::Notifications, PageInput::Cancel) => {
                self.notes_panel_cancel();
                true
            }
            (PageId::Notifications, PageInput::Scroll { pos, delta }) => self.notes_panel_scroll(pos, delta.y),
            (PageId::Media, input) => self.media_input(input),
            (PageId::Monitor, _) => false,
            (PageId::ControlCenter, PageInput::Down { pos, .. }) => {
                self.cc_down(pos);
                true
            }
            (PageId::ControlCenter, PageInput::Motion { pos, .. }) => self.cc_motion(pos),
            (PageId::ControlCenter, PageInput::Up { start, panel_moved }) => self.cc_up(start, !panel_moved),
            (PageId::ControlCenter, PageInput::Cancel | PageInput::Scroll { .. }) => false,
            (_, PageInput::Key { .. }) => false,
        }
    }

    fn page_elements<R>(&mut self, page: PageId, renderer: &mut R, scale: f64, rect: Rectangle<i32, Logical>) -> Vec<ShellElement<R>>
    where
        R: Renderer + ImportAll + ImportMem,
        R::TextureId: Clone + Send + 'static,
    {
        match page {
            PageId::Notifications => self.notes_panel_elements(renderer, scale, rect),
            PageId::Monitor => self.monitor_elements(renderer, scale, rect),
            PageId::Media => self.media_elements(renderer, scale, rect),
            PageId::ControlCenter => self.cc_elements(renderer, scale, rect),
        }
    }

    /// Every page's motion, on every display; and the tabs: one turned off is left, and the
    /// monitor and the players are watched while their tab is in sight anywhere.
    pub fn pages_tick(&mut self, now: Instant) {
        self.notes_tick(now);
        self.cc_tick();
        let tabs = self.panel_tabs(PanelKind::Notifications);
        let index = |page| tabs.iter().position(|t| *t == page);
        for panel in self.panels_mut() {
            if !tabs.contains(&panel.tab) {
                panel.tab = PageId::Notifications;
            }
            let at = index(panel.tab).unwrap_or(0) as f64;
            panel.slide.settled(now, crate::motion::SETTLED);
            let held = panel.finger.is_some_and(|f| f.switching.is_some());
            if !held && panel.slide.target != at {
                panel.slide = Slide::at(at);
            }
        }
        let monitor = self.panels().filter(|p| p.sees(index(PageId::Monitor), now)).count();
        let media = self.panels().filter(|p| p.sees(index(PageId::Media), now)).count();
        self.providers_watch(Consumer::Monitor, monitor);
        self.providers_watch(Consumer::Media, media);
        self.media_tick(now);
    }

    pub fn pages_animating(&self) -> bool {
        self.notes_animating() || self.cc_animating() || self.panels().any(|p| p.slide.motion.is_moving())
    }

    /// Where the panel rests when fully out. While the tabs slide its height goes from one
    /// page's to the other's.
    fn panel_home(&mut self, kind: PanelKind) -> Option<Rectangle<i32, Logical>> {
        let view = self.viewport()?;
        let tabs = self.panel_tabs(kind);
        let header = header_h(tabs.len());
        Some(match kind {
            PanelKind::Notifications => {
                let top = STRIP_H + crate::notify::LIST_PAD / 2;
                let max_h = view.size.h - top - crate::notify::LIST_PAD - header;
                let last = tabs.len() - 1;
                let pos = self.desk.shell.panel.slide.value(self.frame).clamp(0.0, last as f64);
                let (a, b) = (pos.floor() as usize, pos.ceil() as usize);
                let mut size = self.page_size(tabs[a], max_h);
                if b != a {
                    let other = self.page_size(tabs[b], max_h).h;
                    size.h = (size.h as f64 + (other - size.h) as f64 * (pos - a as f64)).round() as i32;
                }
                size.h += header;
                Rectangle::new((view.loc.x + (view.size.w - size.w) / 2, view.loc.y + top).into(), size)
            }
            PanelKind::ControlCenter => {
                let mut size = self.page_size(PageId::ControlCenter, view.size.h);
                size.h += header;
                let margin = crate::control_center::MARGIN;
                Rectangle::new((view.loc.x + view.size.w - margin - size.w, view.loc.y + STRIP_H + margin / 2).into(), size)
            }
        })
    }

    pub fn panel_rect(&mut self, kind: PanelKind) -> Option<Rectangle<i32, Logical>> {
        if !self.desk.shell.panel.shown(kind) {
            return None;
        }
        let mut rect = self.panel_home(kind)?;
        let reveal = self.desk.shell.panel.reveal(self.frame);
        let shown = if reveal > 1.0 { 1.0 + subline_gesture::rubber_band(reveal - 1.0, crate::theme::PANEL_GIVE) } else { reveal };
        rect.loc.y -= ((1.0 - shown) * (rect.loc.y + rect.size.h) as f64).round() as i32;
        Some(rect)
    }

    /// The panel below its tab header.
    fn content_rect(&mut self, kind: PanelKind) -> Option<Rectangle<i32, Logical>> {
        let mut rect = self.panel_rect(kind)?;
        let header = header_h(self.panel_tabs(kind).len());
        rect.loc.y += header;
        rect.size.h -= header;
        Some(rect)
    }

    /// The page's part of the panel, below the tab header, while it is the page shown.
    pub fn page_rect(&mut self, page: PageId) -> Option<Rectangle<i32, Logical>> {
        let kind = self.desk.shell.panel.kind.filter(|_| self.desk.shell.panel.page() == Some(page))?;
        self.content_rect(kind)
    }

    /// `y` is logical.
    pub fn panel_reveal_at(&mut self, kind: PanelKind, y: f64) -> Option<f64> {
        let home = self.panel_home(kind)?;
        let bottom = (home.loc.y + home.size.h) as f64;
        Some(y / bottom)
    }

    pub fn panel_claims(&mut self, event: TouchEvent) -> bool {
        match event {
            TouchEvent::Down { .. } => self.desk.shell.panel.kind.is_some(),
            TouchEvent::Motion { slot, .. } | TouchEvent::Up { slot } => self.desk.shell.panel.finger.is_some_and(|f| f.slot == slot),
            TouchEvent::Frame | TouchEvent::Cancel => self.desk.shell.panel.finger.is_some(),
        }
    }

    /// The notifications panel opened on its notifications, as from their count in the strip.
    pub fn panel_open_notifications(&mut self) {
        let (now, omega) = (Instant::now(), self.recognizer.config.spring_omega);
        self.desk.shell.panel.tab = PageId::Notifications;
        self.desk.shell.panel.slide = Slide::at(0.0);
        self.desk.shell.panel.settle(PanelKind::Notifications, true, now, omega);
    }

    /// To tab `index`, springing there from wherever the tabs stand.
    fn panel_go_tab(&mut self, index: usize, velocity: f64) {
        let tabs = self.panel_tabs(PanelKind::Notifications);
        let index = index.min(tabs.len() - 1);
        let (now, omega) = (Instant::now(), self.recognizer.config.spring_omega);
        self.desk.shell.panel.tab = tabs[index];
        self.desk.shell.panel.slide.go(index as f64, velocity, now, omega);
        self.request_redraw();
    }

    /// The page takes the finger first; whatever it leaves moves the panel up or down. Over
    /// the tab header a tap picks a tab and a sideways swipe pulls the pages across.
    pub fn panel_touch(&mut self, t_us: u64, event: TouchEvent) {
        let (now, omega) = (Instant::now(), self.recognizer.config.spring_omega);
        let Some(kind) = self.desk.shell.panel.kind else { return };
        let page = self.desk.shell.panel.page_of(kind);
        let tabs = self.panel_tabs(kind).len();
        match event {
            TouchEvent::Down { slot, x, y } => {
                let Some(pos) = self.denormalized(x, y) else { return };
                match self.panel_rect(kind).filter(|r| r.to_f64().contains(pos)) {
                    Some(rect) => {
                        let region = region_at(rect, header_h(tabs), pos);
                        let from = self.desk.shell.panel.reveal(now);
                        self.desk.shell.panel.finger = Some(PanelFinger { slot, start: pos, from, moved: false, region, switching: None });
                        if region == Region::Content {
                            self.page_input(page, PageInput::Down { slot, pos });
                        }
                    }
                    None => self.desk.shell.panel.settle(kind, false, now, omega),
                }
            }
            TouchEvent::Motion { x, y, .. } => {
                let (Some(pos), Some(finger)) = (self.denormalized(x, y), self.desk.shell.panel.finger) else { return };
                if finger.region == Region::Content && self.page_input(page, PageInput::Motion { t_us, pos, panel_moved: finger.moved }) {
                    return;
                }
                let threshold = self.mm(self.recognizer.config.move_threshold_mm);
                let d = pos - finger.start;
                let across = finger.region == Region::Header && !finger.moved && tabs > 1 && d.x.abs() > threshold && d.x.abs() > d.y.abs();
                if finger.switching.is_some() || across {
                    let from = match finger.switching {
                        Some(from) => from,
                        None => {
                            self.desk.shell.panel.swipe = Some(VelocityTracker::new(self.recognizer.config.velocity_window_us));
                            self.desk.shell.panel.slide.value(now)
                        }
                    };
                    self.desk.shell.panel.finger = Some(PanelFinger { switching: Some(from), ..finger });
                    let w = self.panel_rect(kind).map_or(1.0, |r| r.size.w.max(1) as f64);
                    let pulled = from - d.x / w;
                    if let Some(swipe) = &mut self.desk.shell.panel.swipe {
                        swipe.push(t_us, pulled);
                    }
                    self.desk.shell.panel.slide.hold(banded(pulled, tabs - 1));
                    return;
                }
                if finger.moved || d.y.abs() > threshold {
                    self.desk.shell.panel.finger = Some(PanelFinger { moved: true, ..finger });
                    let bottom = self.panel_home(kind).map_or(1.0, |r| (r.loc.y + r.size.h) as f64);
                    self.desk.shell.panel.drag(kind, finger.from + d.y / bottom);
                }
            }
            TouchEvent::Up { .. } => {
                let Some(finger) = self.desk.shell.panel.finger.take() else { return };
                if let Some(from) = finger.switching {
                    let velocity = self.desk.shell.panel.swipe.take().map_or(0.0, |s| s.velocity());
                    let pos = self.desk.shell.panel.slide.value(now);
                    let start = (from.round().max(0.0) as usize).min(tabs - 1);
                    let to = snap_tab(start, pos, velocity, self.recognizer.config.projection_decel_s, tabs);
                    self.panel_go_tab(to, velocity);
                    return;
                }
                if finger.region == Region::Header && !finger.moved {
                    if tabs > 1
                        && let Some(rect) = self.panel_rect(kind)
                    {
                        let header = Rectangle::new(rect.loc, (rect.size.w, TAB_H).into());
                        self.panel_go_tab(tab_at(header, tabs, finger.start.x), 0.0);
                    }
                    return;
                }
                if finger.region == Region::Content && self.page_input(page, PageInput::Up { start: finger.start, panel_moved: finger.moved }) {
                    return;
                }
                if finger.moved {
                    let open = self.desk.shell.panel.reveal(now) > 0.67;
                    self.desk.shell.panel.settle(kind, open, now, omega);
                }
            }
            TouchEvent::Cancel => {
                if let Some(finger) = self.desk.shell.panel.finger.take()
                    && finger.switching.is_some()
                {
                    let index = self.panel_tabs(kind).iter().position(|t| *t == self.desk.shell.panel.tab).unwrap_or(0);
                    self.panel_go_tab(index, 0.0);
                }
                self.page_input(page, PageInput::Cancel);
            }
            TouchEvent::Frame => {}
        }
    }

    /// The wheel over a panel is the panel's, whether or not its page scrolls.
    pub fn panel_scroll(&mut self, pos: Point<f64, Logical>, delta: Point<f64, Logical>) -> bool {
        let Some(kind) = self.desk.shell.panel.kind else { return false };
        let page = self.desk.shell.panel.page_of(kind);
        if !self.panel_rect(kind).is_some_and(|r| r.to_f64().contains(pos)) {
            return false;
        }
        if self.page_rect(page).is_some_and(|r| r.to_f64().contains(pos)) && self.page_input(page, PageInput::Scroll { pos, delta }) {
            self.request_redraw();
        }
        true
    }

    /// A key goes to the panel shown on this display before the app: the tabs' keys, then the
    /// page. True if either took it.
    pub fn panel_key(&mut self, sym: Keysym, mods: ModifiersState) -> bool {
        let Some(kind) = self.desk.shell.panel.kind.filter(|k| self.desk.shell.panel.is_open(*k)) else { return false };
        let tabs = self.panel_tabs(kind);
        if tabs.len() > 1
            && let Some((step, wraps)) = tab_step(sym, mods)
        {
            let index = tabs.iter().position(|t| *t == self.desk.shell.panel.tab).unwrap_or(0);
            self.panel_go_tab(stepped(index, step, wraps, tabs.len()), 0.0);
            return true;
        }
        let page = self.desk.shell.panel.page_of(kind);
        self.page_input(page, PageInput::Key { sym, mods })
    }

    pub fn panel_elements<R>(&mut self, renderer: &mut R, scale: f64) -> Vec<ShellElement<R>>
    where
        R: Renderer + ImportAll + ImportMem,
        R::TextureId: Clone + Send + 'static,
    {
        let mut elements = Vec::new();
        let Some(kind) = self.desk.shell.panel.kind else { return elements };
        let (Some(panel), Some(content)) = (self.panel_rect(kind), self.content_rect(kind)) else { return elements };
        let tabs = self.panel_tabs(kind);
        let pos = if tabs.len() > 1 { self.desk.shell.panel.slide.value(self.frame) } else { 0.0 };
        let at = tabs.iter().position(|t| *t == self.desk.shell.panel.page_of(kind)).unwrap_or(0);
        if (pos - at as f64).abs() < crate::motion::SETTLED {
            elements.extend(self.page_elements(tabs[at], renderer, scale, content));
        } else {
            let view = self.viewport().map_or(content.size.h, |v| v.size.h);
            let max_h = view - STRIP_H - crate::notify::LIST_PAD * 3 / 2 - header_h(tabs.len());
            self.desk.shell.panel.clip = Some(content);
            let clip = content.to_physical_precise_round(scale);
            for (i, page) in tabs.iter().enumerate().filter(|(i, _)| (pos - *i as f64).abs() < 1.0) {
                let size = self.page_size(*page, max_h);
                let x = content.loc.x + ((i as f64 - pos) * content.size.w as f64).round() as i32;
                let rect = Rectangle::new((x, content.loc.y).into(), (content.size.w, size.h).into());
                let page = self.page_elements(*page, renderer, scale, rect);
                elements.extend(crate::draw::cropped(page, clip, scale));
            }
            self.desk.shell.panel.clip = None;
        }
        if tabs.len() > 1 {
            elements.extend(self.tab_header_elements(renderer, scale, panel, &tabs, pos));
        }
        elements.extend(self.paint.rounded(panel.size, RADIUS_LARGE, PANEL_BG, scale).element(renderer, panel.loc, scale, 1.0).map(ShellElement::Memory));
        elements
    }

    /// The tabs' names, and behind them a mark that goes where the tabs stand.
    fn tab_header_elements<R>(&mut self, renderer: &mut R, scale: f64, panel: Rectangle<i32, Logical>, tabs: &[PageId], pos: f64) -> Vec<ShellElement<R>>
    where
        R: Renderer + ImportAll + ImportMem,
        R::TextureId: Clone + Send + 'static,
    {
        let mut elements = Vec::new();
        let header = Rectangle::new(panel.loc, (panel.size.w, TAB_H).into());
        let cells = tab_cells(header, tabs.len());
        let near = (pos.round().max(0.0) as usize).min(tabs.len() - 1);
        for (cell, page) in cells.iter().zip(tabs) {
            let color = if *page == tabs[near] { WHITE } else { DIM_COOL };
            let label = self.paint.label(page.title(), FONT, color, scale);
            let at = cell.loc + Point::from(((cell.size.w - label.size.w) / 2, (cell.size.h - label.size.h) / 2));
            elements.extend(label.element(renderer, at, scale, 1.0).map(ShellElement::Memory));
        }
        let first = cells[0];
        let x = first.loc.x + (pos * first.size.w as f64).round() as i32;
        let mark = Rectangle::<i32, Logical>::new((x + 2, first.loc.y).into(), (first.size.w - 4, first.size.h).into());
        elements.extend(self.paint.rounded(mark.size, mark.size.h / 2, ACCENT, scale).element(renderer, mark.loc, scale, 1.0).map(ShellElement::Memory));
        elements
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_panel_keeps_its_tab_while_away() {
        let mut panel = Panel::default();
        assert_eq!(panel.page(), None);
        panel.tab = PageId::Monitor;
        panel.settle(PanelKind::Notifications, true, Instant::now(), 20.0);
        assert_eq!(panel.page(), Some(PageId::Monitor));
        assert!(panel.showing(PageId::Monitor));
        panel.settle(PanelKind::ControlCenter, true, Instant::now(), 20.0);
        assert_eq!(panel.page(), Some(PageId::ControlCenter), "control center has no tabs");
        assert_eq!(panel.tab, PageId::Monitor);
    }

    #[test]
    fn with_one_tab_all_of_the_panel_is_content() {
        let rect = Rectangle::new((100, 40).into(), (500, 300).into());
        assert_eq!(header_h(1), 0);
        assert_eq!(region_at(rect, header_h(1), (300.0, 41.0).into()), Region::Content);
        assert_eq!(region_at(rect, header_h(3), (300.0, 41.0).into()), Region::Header);
        assert_eq!(region_at(rect, header_h(3), (300.0, 40.0 + TAB_H as f64).into()), Region::Content);
    }

    #[test]
    fn tabs_share_the_header() {
        let header = Rectangle::new((100, 40).into(), (508, TAB_H).into());
        let cells = tab_cells(header, 3);
        assert_eq!(cells.iter().map(|c| c.loc.x).collect::<Vec<_>>(), [108, 272, 436]);
        assert!(cells.iter().all(|c| c.size.w == 164));
        assert_eq!(tab_at(header, 3, 100.0), 0, "the pad is the first's");
        assert_eq!(tab_at(header, 3, 300.0), 1);
        assert_eq!(tab_at(header, 3, 607.0), 2);
    }

    #[test]
    fn a_swipe_springs_to_the_nearest_tab_and_one_at_most() {
        let decel = 0.15;
        assert_eq!(snap_tab(0, 0.4, 0.0, decel, 3), 0, "not halfway: back");
        assert_eq!(snap_tab(0, 0.6, 0.0, decel, 3), 1);
        assert_eq!(snap_tab(0, 0.2, 4.0, decel, 3), 1, "a flick carries it");
        assert_eq!(snap_tab(1, 1.1, -5.0, decel, 3), 0);
        assert_eq!(snap_tab(0, 1.9, 0.0, decel, 3), 1, "one tab per swipe");
        assert_eq!(snap_tab(2, 2.1, 9.0, decel, 3), 2, "nothing past the last");
        assert_eq!(snap_tab(0, -0.1, -9.0, decel, 3), 0);
        assert_eq!(banded(1.0, 2), 1.0);
        assert!(banded(-1.0, 2) > -TAB_GIVE && banded(-1.0, 2) < 0.0, "past the first it gives a little");
        assert!(banded(3.0, 2) < 2.0 + TAB_GIVE);
    }

    #[test]
    fn keys_step_through_the_tabs() {
        let none = ModifiersState::default();
        let ctrl = ModifiersState { ctrl: true, ..none };
        let ctrl_shift = ModifiersState { shift: true, ..ctrl };
        assert_eq!(tab_step(Keysym::Tab, ctrl), Some((1, true)));
        assert_eq!(tab_step(Keysym::ISO_Left_Tab, ctrl_shift), Some((-1, true)));
        assert_eq!(tab_step(Keysym::Tab, none), None, "plain Tab is the app's");
        assert_eq!(tab_step(Keysym::Right, none), Some((1, false)));
        assert_eq!(tab_step(Keysym::Left, ctrl), None);
        assert_eq!(stepped(2, 1, true, 3), 0, "Ctrl+Tab goes round");
        assert_eq!(stepped(0, -1, true, 3), 2);
        assert_eq!(stepped(2, 1, false, 3), 2, "Right stops at the end");
        assert_eq!(stepped(0, -1, false, 3), 0);
    }
}
