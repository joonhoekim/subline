//! The panels that come out from under the strip, and the pages they show.

mod calendar;
mod media;
mod monitor;

use std::time::Instant;

use smithay::{
    backend::renderer::{ImportAll, ImportMem, Renderer},
    input::keyboard::{Keysym, ModifiersState},
    utils::{Logical, Point, Rectangle, Size},
};
use subline_gesture::{TouchEvent, VelocityTracker, projected};
use subline_i18n::tr;

pub use calendar::CalendarView;
pub use media::MediaView;

use crate::providers::Consumer;
use crate::theme::{ACCENT, DIM_COOL, FONT, PANEL_BG, RADIUS_LARGE, WHITE};
use crate::{
    motion::{Reveal, Slide},
    render::ShellElement,
    state::Subline,
    surfaces::{Cx, Draw, Here},
    text::Paint,
};

/// Where a panel comes out: the notifications from the strip's centre, control center from its right.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PanelKind {
    ControlCenter,
    Notifications,
}

/// What a panel shows. The notifications panel holds its pages as tabs.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum PageId {
    #[default]
    Notifications,
    Calendar,
    Monitor,
    Media,
    ControlCenter,
}

impl PageId {
    fn title(self) -> String {
        match self {
            Self::Notifications => tr!("panel-notifications"),
            Self::Calendar => tr!("panel-calendar"),
            Self::Monitor => tr!("panel-system"),
            Self::Media => tr!("panel-media"),
            Self::ControlCenter => String::new(),
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::Notifications => "notifications",
            Self::Calendar => "calendar",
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
#[derive(Default)]
pub struct Panel {
    pub kind: Option<PanelKind>,
    pub finger: Option<PanelFinger>,
    reveal: Reveal,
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
    pub calendar: CalendarView,
    /// The middle of its background.
    bg: smithay::backend::renderer::element::solid::SolidColorBuffer,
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

impl Panel {
    pub fn reveal(&self, now: Instant) -> f64 {
        self.reveal.value(now).max(0.0)
    }

    pub fn is_open(&self, kind: PanelKind) -> bool {
        self.kind == Some(kind) && self.reveal.is_open()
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
        self.reveal.is_moving()
    }

    pub fn drag(&mut self, kind: PanelKind, reveal: f64) {
        if self.kind != Some(kind) {
            self.reveal = Reveal::at(0.0);
        }
        self.kind = Some(kind);
        self.reveal.hold(reveal);
    }

    pub fn settle(&mut self, kind: PanelKind, open: bool, now: Instant, omega: f64) {
        if self.kind != Some(kind) {
            self.reveal = Reveal::at(0.0);
        }
        self.kind = Some(kind);
        self.reveal.go(open, 0.0, now, omega);
    }

    pub fn tick(&mut self, now: Instant) -> bool {
        let moving = !self.reveal.settled(now, crate::motion::SETTLED);
        if !moving && self.reveal.target() == 0.0 {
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
    crate::motion::banded(pos, 0.0, last as f64, TAB_GIVE)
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

/// The pages a panel holds, in order. The notifications panel's other tabs can be turned off.
pub fn tabs(settings: &subline_config::Settings, kind: PanelKind) -> Vec<PageId> {
    match kind {
        PanelKind::ControlCenter => vec![PageId::ControlCenter],
        PanelKind::Notifications => {
            let mut tabs = vec![PageId::Notifications];
            if settings.flag("panel.calendar_tab") {
                tabs.push(PageId::Calendar);
            }
            if settings.flag("panel.system_tab") {
                tabs.push(PageId::Monitor);
            }
            if settings.flag("panel.media_tab") {
                tabs.push(PageId::Media);
            }
            tabs
        }
    }
}

/// What the panel and its pages read and change besides their display: the notifications, the
/// system's state, and what the control center shows of the rest of the shell.
pub struct PageKit<'a> {
    pub notes: &'a mut crate::notify::Notes,
    pub providers: &'a mut crate::providers::Providers,
    /// Made only for drawing the control center.
    pub cc: Option<crate::control_center::CcFacts>,
}

impl Panel {
    fn page_size(&mut self, page: PageId, cx: &Cx, kit: &mut PageKit, paint: &mut Paint, max_h: i32) -> Size<i32, Logical> {
        match page {
            PageId::Notifications => self.notes_size(cx, kit, paint, max_h),
            PageId::Calendar => calendar::size(cx),
            PageId::Monitor => monitor::size(cx, kit),
            PageId::Media => media::size(cx, kit),
            PageId::ControlCenter => self.cc_size(cx, kit),
        }
    }

    /// True if the page keeps it: a finger it moves with rather than the panel, a lift it acts on.
    fn page_input(&mut self, page: PageId, cx: &mut Cx, kit: &mut PageKit, paint: &mut Paint, input: PageInput) -> bool {
        match (page, input) {
            (PageId::Notifications, PageInput::Down { slot, pos }) => {
                self.notes_down(cx, kit, paint, slot, pos);
                true
            }
            (PageId::Notifications, PageInput::Motion { t_us, pos, panel_moved }) => self.notes_motion(cx, kit, paint, t_us, pos, panel_moved),
            (PageId::Notifications, PageInput::Up { panel_moved, .. }) => self.notes_up(cx, kit, paint, panel_moved),
            (PageId::Notifications, PageInput::Cancel) => {
                self.notes_cancel(cx, kit, paint);
                true
            }
            (PageId::Notifications, PageInput::Scroll { pos, delta }) => self.notes_scroll(cx, kit, paint, pos, delta.y),
            (PageId::Media, input) => self.media_input(cx, kit, paint, input),
            (PageId::Calendar, input) => self.calendar_input(cx, kit, paint, input),
            (PageId::Monitor, _) => false,
            (PageId::ControlCenter, PageInput::Down { pos, .. }) => {
                self.cc_down(cx, kit, paint, pos);
                true
            }
            (PageId::ControlCenter, PageInput::Motion { pos, .. }) => self.cc_motion(cx, kit, paint, pos),
            (PageId::ControlCenter, PageInput::Up { start, panel_moved }) => self.cc_up(cx, kit, paint, start, !panel_moved),
            (PageId::ControlCenter, PageInput::Cancel | PageInput::Scroll { .. }) => false,
            (_, PageInput::Key { .. }) => false,
        }
    }

    fn page_elements<R>(&mut self, page: PageId, cx: &mut Cx, kit: &mut PageKit, draw: &mut Draw<R>, rect: Rectangle<i32, Logical>) -> Vec<ShellElement<R>>
    where
        R: Renderer + ImportAll + ImportMem,
        R::TextureId: Clone + Send + 'static,
    {
        match page {
            PageId::Notifications => self.notes_elements(cx, kit, draw, rect),
            PageId::Calendar => self.calendar_elements(cx, kit, draw, rect),
            PageId::Monitor => monitor::elements(cx, kit, draw, rect),
            PageId::Media => self.media_elements(cx, kit, draw, rect),
            PageId::ControlCenter => self.cc_elements(cx, kit, draw, rect),
        }
    }

    /// The tabs: one turned off is left, and they stand where the tab chosen is unless a finger
    /// has them.
    pub fn tabs_tick(&mut self, tabs: &[PageId], now: Instant) {
        let index = |page| tabs.iter().position(|t| *t == page);
        if !tabs.contains(&self.tab) {
            self.tab = PageId::Notifications;
        }
        let at = index(self.tab).unwrap_or(0) as f64;
        self.slide.settled(now, crate::motion::SETTLED);
        let held = self.finger.is_some_and(|f| f.switching.is_some());
        if !held && self.slide.target != at {
            self.slide = Slide::at(at);
        }
    }

    /// The notifications panel's tab `page` is in sight, of `tabs`.
    pub fn sees_page(&self, tabs: &[PageId], page: PageId, now: Instant) -> bool {
        self.sees(tabs.iter().position(|t| *t == page), now)
    }

    /// Where the panel rests when fully out. While the tabs slide its height goes from one
    /// page's to the other's.
    fn home(&mut self, kind: PanelKind, cx: &Cx, kit: &mut PageKit, paint: &mut Paint) -> Rectangle<i32, Logical> {
        let view = cx.viewport;
        let tabs = tabs(cx.settings, kind);
        let header = header_h(tabs.len());
        match kind {
            PanelKind::Notifications => {
                let top = cx.insets.top + crate::notify::LIST_PAD / 2;
                let max_h = view.size.h - top - crate::notify::LIST_PAD - header;
                let last = tabs.len() - 1;
                let pos = self.slide.value(cx.frame).clamp(0.0, last as f64);
                let (a, b) = (pos.floor() as usize, pos.ceil() as usize);
                let mut size = self.page_size(tabs[a], cx, kit, paint, max_h);
                if b != a {
                    let other = self.page_size(tabs[b], cx, kit, paint, max_h).h;
                    size.h = (size.h as f64 + (other - size.h) as f64 * (pos - a as f64)).round() as i32;
                }
                size.h += header;
                Rectangle::new((view.loc.x + (view.size.w - size.w) / 2, view.loc.y + top).into(), size)
            }
            PanelKind::ControlCenter => {
                let mut size = self.page_size(PageId::ControlCenter, cx, kit, paint, view.size.h);
                size.h += header;
                let margin = crate::control_center::MARGIN;
                Rectangle::new((view.loc.x + view.size.w - margin - size.w, view.loc.y + cx.insets.top + margin / 2).into(), size)
            }
        }
    }

    pub fn rect(&mut self, kind: PanelKind, cx: &Cx, kit: &mut PageKit, paint: &mut Paint) -> Option<Rectangle<i32, Logical>> {
        if !self.shown(kind) {
            return None;
        }
        let mut rect = self.home(kind, cx, kit, paint);
        let reveal = self.reveal(cx.frame);
        let shown = Reveal::past_open(reveal, crate::theme::PANEL_GIVE);
        rect.loc.y -= ((1.0 - shown) * (rect.loc.y + rect.size.h) as f64).round() as i32;
        Some(rect)
    }

    /// The panel below its tab header.
    fn content_rect(&mut self, kind: PanelKind, cx: &Cx, kit: &mut PageKit, paint: &mut Paint) -> Option<Rectangle<i32, Logical>> {
        let mut rect = self.rect(kind, cx, kit, paint)?;
        let header = header_h(tabs(cx.settings, kind).len());
        rect.loc.y += header;
        rect.size.h -= header;
        Some(rect)
    }

    /// The page's part of the panel, below the tab header, while it is the page shown.
    pub fn page_rect(&mut self, page: PageId, cx: &Cx, kit: &mut PageKit, paint: &mut Paint) -> Option<Rectangle<i32, Logical>> {
        let kind = self.kind.filter(|_| self.page() == Some(page))?;
        self.content_rect(kind, cx, kit, paint)
    }

    /// `y` is logical.
    pub fn reveal_at(&mut self, kind: PanelKind, cx: &Cx, kit: &mut PageKit, paint: &mut Paint, y: f64) -> f64 {
        let home = self.home(kind, cx, kit, paint);
        let bottom = (home.loc.y + home.size.h) as f64;
        y / bottom
    }

    pub fn claims(&self, event: TouchEvent) -> bool {
        match event {
            TouchEvent::Down { .. } => self.kind.is_some(),
            TouchEvent::Motion { slot, .. } | TouchEvent::Up { slot } => self.finger.is_some_and(|f| f.slot == slot),
            TouchEvent::Frame | TouchEvent::Cancel => self.finger.is_some(),
        }
    }

    /// The notifications panel opened on its notifications, as from their count in the strip.
    pub fn open_notifications(&mut self, now: Instant, omega: f64) {
        self.tab = PageId::Notifications;
        self.slide = Slide::at(0.0);
        self.settle(PanelKind::Notifications, true, now, omega);
    }

    /// To tab `index`, springing there from wherever the tabs stand.
    fn go_tab(&mut self, cx: &mut Cx, index: usize, velocity: f64) {
        let tabs = tabs(cx.settings, PanelKind::Notifications);
        let index = index.min(tabs.len() - 1);
        let (now, omega) = (Instant::now(), cx.config.spring_omega);
        self.tab = tabs[index];
        self.slide.go(index as f64, velocity, now, omega);
        cx.redraw();
    }

    /// The page takes the finger first; whatever it leaves moves the panel up or down. Over
    /// the tab header a tap picks a tab and a sideways swipe pulls the pages across.
    pub fn touch(&mut self, cx: &mut Cx, kit: &mut PageKit, paint: &mut Paint, t_us: u64, event: TouchEvent) {
        let (now, omega) = (Instant::now(), cx.config.spring_omega);
        let Some(kind) = self.kind else { return };
        let page = self.page_of(kind);
        let count = tabs(cx.settings, kind).len();
        match event {
            TouchEvent::Down { slot, x, y } => {
                let pos = cx.at(x, y);
                match self.rect(kind, cx, kit, paint).filter(|r| r.to_f64().contains(pos)) {
                    Some(rect) => {
                        let region = region_at(rect, header_h(count), pos);
                        let from = self.reveal(now);
                        self.finger = Some(PanelFinger { slot, start: pos, from, moved: false, region, switching: None });
                        if region == Region::Content {
                            self.page_input(page, cx, kit, paint, PageInput::Down { slot, pos });
                        }
                    }
                    None => self.settle(kind, false, now, omega),
                }
            }
            TouchEvent::Motion { x, y, .. } => {
                let pos = cx.at(x, y);
                let Some(finger) = self.finger else { return };
                if finger.region == Region::Content && self.page_input(page, cx, kit, paint, PageInput::Motion { t_us, pos, panel_moved: finger.moved }) {
                    return;
                }
                let threshold = cx.mm(cx.config.move_threshold_mm);
                let d = pos - finger.start;
                let across = finger.region == Region::Header && !finger.moved && count > 1 && d.x.abs() > threshold && d.x.abs() > d.y.abs();
                if finger.switching.is_some() || across {
                    let from = match finger.switching {
                        Some(from) => from,
                        None => {
                            self.swipe = Some(VelocityTracker::new(cx.config.velocity_window_us));
                            self.slide.value(now)
                        }
                    };
                    self.finger = Some(PanelFinger { switching: Some(from), ..finger });
                    let w = self.rect(kind, cx, kit, paint).map_or(1.0, |r| r.size.w.max(1) as f64);
                    let pulled = from - d.x / w;
                    if let Some(swipe) = &mut self.swipe {
                        swipe.push(t_us, pulled);
                    }
                    self.slide.hold(banded(pulled, count - 1));
                    return;
                }
                if finger.moved || d.y.abs() > threshold {
                    self.finger = Some(PanelFinger { moved: true, ..finger });
                    let home = self.home(kind, cx, kit, paint);
                    let bottom = (home.loc.y + home.size.h) as f64;
                    self.drag(kind, finger.from + d.y / bottom);
                }
            }
            TouchEvent::Up { .. } => {
                let Some(finger) = self.finger.take() else { return };
                if let Some(from) = finger.switching {
                    let velocity = self.swipe.take().map_or(0.0, |s| s.velocity());
                    let pos = self.slide.value(now);
                    let start = (from.round().max(0.0) as usize).min(count - 1);
                    let to = snap_tab(start, pos, velocity, cx.config.projection_decel_s, count);
                    self.go_tab(cx, to, velocity);
                    return;
                }
                if finger.region == Region::Header && !finger.moved {
                    if count > 1
                        && let Some(rect) = self.rect(kind, cx, kit, paint)
                    {
                        let header = Rectangle::new(rect.loc, (rect.size.w, TAB_H).into());
                        self.go_tab(cx, tab_at(header, count, finger.start.x), 0.0);
                    }
                    return;
                }
                if finger.region == Region::Content && self.page_input(page, cx, kit, paint, PageInput::Up { start: finger.start, panel_moved: finger.moved }) {
                    return;
                }
                if finger.moved {
                    let open = self.reveal(now) > 0.67;
                    self.settle(kind, open, now, omega);
                }
            }
            TouchEvent::Cancel => {
                if let Some(finger) = self.finger.take()
                    && finger.switching.is_some()
                {
                    let index = tabs(cx.settings, kind).iter().position(|t| *t == self.tab).unwrap_or(0);
                    self.go_tab(cx, index, 0.0);
                }
                self.page_input(page, cx, kit, paint, PageInput::Cancel);
            }
            TouchEvent::Frame => {}
        }
    }

    /// The wheel over a panel is the panel's, whether or not its page scrolls.
    pub fn scroll(&mut self, cx: &mut Cx, kit: &mut PageKit, paint: &mut Paint, pos: Point<f64, Logical>, delta: Point<f64, Logical>) -> bool {
        let Some(kind) = self.kind else { return false };
        let page = self.page_of(kind);
        if !self.rect(kind, cx, kit, paint).is_some_and(|r| r.to_f64().contains(pos)) {
            return false;
        }
        if self.page_rect(page, cx, kit, paint).is_some_and(|r| r.to_f64().contains(pos)) && self.page_input(page, cx, kit, paint, PageInput::Scroll { pos, delta }) {
            cx.redraw();
        }
        true
    }

    /// A key goes to the panel shown on this display before the app: the tabs' keys, then the
    /// page. True if either took it.
    pub fn key(&mut self, cx: &mut Cx, kit: &mut PageKit, paint: &mut Paint, sym: Keysym, mods: ModifiersState) -> bool {
        let Some(kind) = self.kind.filter(|k| self.is_open(*k)) else { return false };
        let tabs = tabs(cx.settings, kind);
        if tabs.len() > 1
            && let Some((step, wraps)) = tab_step(sym, mods)
        {
            let index = tabs.iter().position(|t| *t == self.tab).unwrap_or(0);
            self.go_tab(cx, stepped(index, step, wraps, tabs.len()), 0.0);
            return true;
        }
        let page = self.page_of(kind);
        self.page_input(page, cx, kit, paint, PageInput::Key { sym, mods })
    }

    pub fn render<R>(&mut self, cx: &mut Cx, kit: &mut PageKit, draw: &mut Draw<R>) -> Vec<ShellElement<R>>
    where
        R: Renderer + ImportAll + ImportMem,
        R::TextureId: Clone + Send + 'static,
    {
        let mut elements = Vec::new();
        let Some(kind) = self.kind else { return elements };
        let (Some(panel), Some(content)) = (self.rect(kind, cx, kit, draw.paint), self.content_rect(kind, cx, kit, draw.paint)) else { return elements };
        let tabs = tabs(cx.settings, kind);
        let pos = if tabs.len() > 1 { self.slide.value(cx.frame) } else { 0.0 };
        let at = tabs.iter().position(|t| *t == self.page_of(kind)).unwrap_or(0);
        if (pos - at as f64).abs() < crate::motion::SETTLED {
            elements.extend(self.page_elements(tabs[at], cx, kit, draw, content));
        } else {
            let view = cx.viewport.size.h;
            let max_h = view - cx.insets.top - crate::notify::LIST_PAD * 3 / 2 - header_h(tabs.len());
            self.clip = Some(content);
            let clip = content.to_physical_precise_round(draw.scale);
            for (i, page) in tabs.iter().enumerate().filter(|(i, _)| (pos - *i as f64).abs() < 1.0) {
                let size = self.page_size(*page, cx, kit, draw.paint, max_h);
                let x = content.loc.x + ((i as f64 - pos) * content.size.w as f64).round() as i32;
                let rect = Rectangle::new((x, content.loc.y).into(), (content.size.w, size.h).into());
                let page = self.page_elements(*page, cx, kit, draw, rect);
                elements.extend(crate::draw::cropped(page, clip, draw.scale));
            }
            self.clip = None;
        }
        let Draw { renderer, paint, scale, .. } = draw;
        let (renderer, scale) = (&mut **renderer, *scale);
        if tabs.len() > 1 {
            elements.extend(tab_header_elements(paint, renderer, scale, panel, &tabs, pos));
        }
        elements.extend(crate::draw::rounded_slab(paint, renderer, &mut self.bg, panel, RADIUS_LARGE, PANEL_BG, scale, 1.0));
        elements
    }
}

/// The tabs' names, and behind them a mark that goes where the tabs stand.
fn tab_header_elements<R>(paint: &mut Paint, renderer: &mut R, scale: f64, panel: Rectangle<i32, Logical>, tabs: &[PageId], pos: f64) -> Vec<ShellElement<R>>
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
        elements.extend(crate::draw::centered(paint, renderer, &page.title(), FONT, color, *cell, scale, 1.0));
    }
    let first = cells[0];
    let x = first.loc.x + (pos * first.size.w as f64).round() as i32;
    let mark = Rectangle::<i32, Logical>::new((x + 2, first.loc.y).into(), (first.size.w - 4, first.size.h).into());
    elements.extend(paint.rounded(mark.size, mark.size.h / 2, ACCENT, scale).shell(renderer, mark.loc, scale, 1.0));
    elements
}

/// The panels of the displays, for the shell.
impl Subline {
    /// The pages a panel holds here.
    pub fn panel_tabs(&self, kind: PanelKind) -> Vec<PageId> {
        tabs(&self.settings, kind)
    }

    /// `f` with display `here`'s panel, what its pages read, and the drawing tools.
    pub fn with_panel<T>(&mut self, here: &Here, cc: bool, f: impl FnOnce(&mut Panel, &mut Cx, &mut PageKit, &mut Paint, &mut crate::icons::Icons) -> T) -> T {
        let cc = cc.then(|| self.cc_facts());
        self.parts(here, |p| {
            let mut kit = PageKit { notes: &mut *p.notes, providers: &mut *p.providers, cc };
            f(&mut p.desk.shell.panel, &mut p.cx, &mut kit, &mut *p.paint, &mut *p.icons)
        })
    }

    /// `f` with the panel of the display at hand.
    pub(crate) fn with_panel_here<T>(&mut self, f: impl FnOnce(&mut Panel, &mut Cx, &mut PageKit, &mut Paint) -> T) -> Option<T> {
        let here = self.here_at_hand()?;
        Some(self.with_panel(&here, false, |panel, cx, kit, paint, _| f(panel, cx, kit, paint)))
    }

    /// Every page's motion, on every display; and the tabs: one turned off is left.
    pub fn pages_tick(&mut self, now: Instant) {
        self.notes_tick(now);
        self.cc_tick();
        let tabs = self.panel_tabs(PanelKind::Notifications);
        for panel in self.panels_mut() {
            panel.tabs_tick(&tabs, now);
            let in_sight = panel.sees_page(&tabs, PageId::Calendar, now);
            panel.calendar_tick(in_sight, now);
        }
        self.pages_watch(now);
        self.media_tick(now);
    }

    /// The monitor, the players and the calendars are watched while their tab is in sight
    /// anywhere, on a screen that is on and not locked; the calendars for the days in sight.
    pub fn pages_watch(&mut self, now: Instant) {
        let tabs = self.panel_tabs(PanelKind::Notifications);
        let shown = !self.power.display_off && !self.lock.locked;
        let seeing = |page| if shown { self.panels().filter(|p| p.sees_page(&tabs, page, now)).count() } else { 0 };
        let (monitor, media) = (seeing(PageId::Monitor), seeing(PageId::Media));
        self.providers_watch(Consumer::Monitor, monitor);
        self.providers_watch(Consumer::Media, media);
        let calendars: Vec<_> = if shown { self.panels().filter(|p| p.sees_page(&tabs, PageId::Calendar, now)).map(|p| p.calendar_days(now)).collect() } else { Vec::new() };
        self.providers_watch(Consumer::Calendar, calendars.len());
        let days = calendars.into_iter().reduce(|(a, b), (c, d)| (a.min(c), b.max(d)));
        self.providers.calendar_want(days);
    }

    pub fn pages_animating(&self) -> bool {
        self.notes_animating() || self.cc_animating() || self.panels().any(|p| p.slide.motion.is_moving() || p.calendar.animating())
    }

    /// `y` is logical.
    pub fn panel_reveal_at(&mut self, kind: PanelKind, y: f64) -> Option<f64> {
        self.with_panel_here(|panel, cx, kit, paint| panel.reveal_at(kind, cx, kit, paint, y))
    }

    /// The notifications panel opened on its notifications, as from their count in the strip.
    pub fn panel_open_notifications(&mut self) {
        let (now, omega) = (Instant::now(), self.recognizer.config.spring_omega);
        self.desk_mut().shell.panel.open_notifications(now, omega);
    }

    /// A finger on display `here`'s panel.
    pub fn panel_touch(&mut self, here: &Here, t_us: u64, event: TouchEvent) {
        self.with_panel(here, false, |panel, cx, kit, paint, _| panel.touch(cx, kit, paint, t_us, event));
    }

    /// The wheel over a panel is the panel's, whether or not its page scrolls.
    pub fn panel_scroll(&mut self, pos: Point<f64, Logical>, delta: Point<f64, Logical>) -> bool {
        self.with_panel_here(|panel, cx, kit, paint| panel.scroll(cx, kit, paint, pos, delta)).unwrap_or(false)
    }

    /// A key goes to the panel shown on this display before the app.
    pub fn panel_key(&mut self, sym: Keysym, mods: ModifiersState) -> bool {
        self.with_panel_here(|panel, cx, kit, paint| panel.key(cx, kit, paint, sym, mods)).unwrap_or(false)
    }

    pub fn panel_elements<R>(&mut self, here: &Here, renderer: &mut R, scale: f64) -> Vec<ShellElement<R>>
    where
        R: Renderer + ImportAll + ImportMem,
        R::TextureId: Clone + Send + 'static,
    {
        let cc = self.displays.list[here.display].desk.shell.panel.page() == Some(PageId::ControlCenter);
        self.with_panel(here, cc, |panel, cx, kit, paint, icons| panel.render(cx, kit, &mut Draw { renderer, paint, icons, scale }))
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
