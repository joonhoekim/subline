//! The panels that come out from under the top bar, and the pages they show.

mod calendar;
mod clipboard;
mod media;
pub(crate) mod monitor;
mod ongoing;
pub(crate) use ongoing::Spot;
mod tabs;
mod timer;
mod tray;

use std::time::Instant;

use smithay::{
    input::keyboard::{Keysym, ModifiersState},
    utils::{Logical, Point, Rectangle, Size},
};
use subline_gesture::{TouchEvent, VelocityTracker};

use tabs::{
    banded, header_h, region_at, snap_tab, stepped, tab_at, tab_header_elements, tab_step, tabs,
};

pub use calendar::CalendarView;
pub use clipboard::ClipView;
pub use media::MediaView;
pub use tray::TrayView;

use crate::providers::Consumer;
use crate::{look::pal, theme::RADIUS_LARGE};
use crate::{
    motion::{Reveal, Slide},
    render::ShellElement,
    state::Subline,
    surfaces::{Cx, Draw, Here},
    text::Paint,
};

/// Where a panel comes out: the notifications from the top bar's centre, control center and the
/// clipboard history from its right.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PanelKind {
    ControlCenter,
    Notifications,
    Clipboard,
}

/// What a panel shows. The notifications panel holds its pages as tabs.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum PageId {
    #[default]
    Notifications,
    Calendar,
    Timer,
    Monitor,
    Media,
    Tray,
    ControlCenter,
    Clipboard,
}

impl PageId {
    fn title(self) -> String {
        self.tab().map_or_else(String::new, |t| (t.title)())
    }

    pub fn name(self) -> &'static str {
        match self {
            PageId::Notifications => "notifications",
            PageId::Calendar => "calendar",
            PageId::Timer => "timer",
            PageId::Monitor => "monitor",
            PageId::Media => "media",
            PageId::Tray => "tray",
            PageId::ControlCenter => "control-center",
            PageId::Clipboard => "clipboard",
        }
    }
}

/// What a page is handed: a finger, or the pointer with its button held, which comes as a
/// finger; the wheel; keys.
#[derive(Debug, Clone, Copy)]
pub enum PageInput {
    Down {
        slot: u32,
        pos: Point<f64, Logical>,
    },
    /// `panel_moved` once the panel itself follows the finger.
    Motion {
        t_us: u64,
        pos: Point<f64, Logical>,
        panel_moved: bool,
    },
    Up {
        start: Point<f64, Logical>,
        panel_moved: bool,
    },
    Cancel,
    /// Logical px, down and right positive.
    Scroll {
        pos: Point<f64, Logical>,
        delta: Point<f64, Logical>,
    },
    Key {
        sym: Keysym,
        mods: ModifiersState,
    },
    KeyUp {
        sym: Keysym,
    },
    /// The right button: what holding a finger there opens, at once.
    Secondary {
        pos: Point<f64, Logical>,
    },
}

/// Which way a finger on a page that goes in a step (a detail, a menu) went, once it went far
/// enough to tell.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Way {
    /// It scrolls the body.
    Scroll,
    /// From a step in, back out.
    Back,
    /// It is the panel's.
    Panel,
}

/// Let go below this much of the way into a step, the page goes back out of it.
pub const BACK_PAST: f64 = 2.0 / 3.0;

impl Way {
    /// `d` from where it landed: right goes back where the page is a step in (`deep`), up and
    /// down scrolls a body that has more than shows (`scrolls`) unless it is at its end and
    /// pulled further (`at_end`: the panel closes), the rest is the panel's.
    pub fn of(d: Point<f64, Logical>, deep: bool, scrolls: bool, at_end: bool) -> Self {
        if deep && d.x > 0.0 && d.x.abs() > d.y.abs() {
            Way::Back
        } else if d.y.abs() >= d.x.abs() && scrolls && !(d.y < 0.0 && at_end) {
            Way::Scroll
        } else {
            Way::Panel
        }
    }
}

/// Where a finger landed on a panel.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Region {
    /// What is under way, above the tab header.
    Strip,
    Header,
    Content,
}

/// A finger on the open panel.
#[derive(Debug, Clone, Copy)]
pub struct PanelFinger {
    pub slot: u32,
    pub start: Point<f64, Logical>,
    /// The reveal when it landed, and where it was heading then.
    pub from: f64,
    pub target: f64,
    /// The panel follows it up or down.
    pub moved: bool,
    pub region: Region,
    /// Sideways over the header: the tabs follow it, from where they stood when it landed.
    pub switching: Option<f64>,
}

/// Little enough of one kind left out that the other comes in.
const HANDED_OVER: f64 = 0.05;

/// `reveal` 0 is tucked under the top bar, 1 fully out. A display's own, with what its pages show.
#[derive(Default)]
pub struct Panel {
    pub kind: Option<PanelKind>,
    pub finger: Option<PanelFinger>,
    reveal: Reveal,
    /// Called while the other kind is out: it comes once that one has gone in.
    next: Option<(PanelKind, f64)>,
    /// The notifications panel's tab, kept while it is away.
    pub tab: PageId,
    /// Where the tabs stand, counted in tabs from the first: whole at rest, between while they
    /// follow a finger or spring into place.
    pub slide: Slide,
    swipe: Option<VelocityTracker>,
    /// The reveal following a finger up or down, for its speed when let go.
    pull: Option<VelocityTracker>,
    /// While pages slide across, what they are cut to.
    pub clip: Option<Rectangle<i32, Logical>>,
    pub notes: crate::notify::NotesView,
    pub cc: crate::control_center::CcView,
    pub media: MediaView,
    pub calendar: CalendarView,
    pub tray: TrayView,
    pub clips: ClipView,
    pub strip: ongoing::StripView,
    pub timer: timer::TimerView,
    /// The middle of its background, and of its outline where the look outlines cards.
    bg: smithay::backend::renderer::element::solid::SolidColorBuffer,
    edge: smithay::backend::renderer::element::solid::SolidColorBuffer,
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

    /// Out or on its way out, or called to come once the other kind has gone in.
    pub fn wants(&self, kind: PanelKind) -> bool {
        (self.kind == Some(kind) && self.reveal.target() == 1.0)
            || self.next.is_some_and(|(k, _)| k == kind)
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
        self.next = None;
        if self.kind != Some(kind) {
            self.reveal = Reveal::at(0.0);
        }
        self.kind = Some(kind);
        self.reveal.hold(reveal);
    }

    pub fn settle(&mut self, kind: PanelKind, open: bool, now: Instant, omega: f64) {
        match self.kind {
            Some(other) if other != kind && self.reveal(now) > HANDED_OVER => {
                self.next = open.then_some((kind, omega));
                self.reveal.aim(false, now, omega);
                return;
            }
            Some(other) if other == kind => {}
            _ => self.reveal = Reveal::at(0.0),
        }
        self.next = None;
        self.kind = Some(kind);
        self.reveal.aim(open, now, omega);
    }

    /// Let go of at `velocity` (reveal/s): open if carried a third of the way from where it was heading.
    pub fn release(
        &mut self,
        kind: PanelKind,
        velocity: f64,
        now: Instant,
        decel_s: f64,
        omega: f64,
    ) -> bool {
        if self.kind != Some(kind) {
            self.reveal = Reveal::at(0.0);
        }
        self.kind = Some(kind);
        self.reveal
            .release(velocity, now, decel_s, 1.0 / 3.0, omega)
    }

    /// A finger lands: a panel on its way stops under it. Where it stood and where it was heading.
    fn grab(&mut self, now: Instant) -> (f64, f64) {
        if self.reveal.is_moving() {
            self.reveal.grab(now)
        } else {
            (self.reveal(now), self.reveal.target())
        }
    }

    /// The finger lifts without having moved it: on where it was heading.
    fn resume(&mut self, target: f64, now: Instant, omega: f64) {
        if self.reveal.is_held() {
            self.reveal.aim(target == 1.0, now, omega);
        }
    }

    pub fn tick(&mut self, now: Instant) -> bool {
        let moving = !self.reveal.settled(now, crate::motion::SETTLED);
        if let Some((next, omega)) = self
            .next
            .filter(|_| self.reveal.target() == 0.0 && self.reveal(now) <= HANDED_OVER)
        {
            self.next = None;
            self.kind = Some(next);
            self.reveal = Reveal::at(0.0);
            self.reveal.aim(true, now, omega);
            return true;
        }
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
            PanelKind::Clipboard => PageId::Clipboard,
        }
    }

    /// The page shown, if any.
    pub fn page(&self) -> Option<PageId> {
        self.kind.map(|kind| self.page_of(kind))
    }

    /// The notifications panel is out with `index` of its tabs in sight, still or sliding.
    fn sees(&self, index: Option<usize>, now: Instant) -> bool {
        self.shown(PanelKind::Notifications)
            && index.is_some_and(|i| (self.slide.value(now) - i as f64).abs() < 1.0)
    }
}

/// What the panel and its pages read and change besides their display: the notifications, the
/// system's state, and what the control center shows of the rest of the shell.
pub struct PageKit<'a> {
    pub notes: &'a mut crate::notify::Notes,
    pub providers: &'a mut crate::providers::Providers,
    /// Made only for drawing the control center.
    pub cc: Option<crate::control_center::CcFacts>,
    /// Made only while the clipboard panel shows.
    pub clip: Option<crate::clipboard::ClipFacts>,
    /// Windows waiting for attention, at the top of the notifications.
    pub attention: Vec<crate::attention::AttentionRow>,
    /// What is under way, as it stands at the frame's time.
    pub ongoing: Vec<crate::ongoing::OngoingRow>,
    /// Where the pointer is, while it shows.
    pub pointer: Option<Point<f64, Logical>>,
    pub timers: timer::TimerFacts,
}

impl Panel {
    fn page_size(
        &mut self,
        page: PageId,
        cx: &Cx,
        kit: &mut PageKit,
        paint: &mut Paint,
        max_h: i32,
    ) -> Size<i32, Logical> {
        match page {
            PageId::Notifications => self.notes_size(cx, kit, paint, max_h),
            PageId::Calendar => calendar::size(cx),
            PageId::Timer => timer::size(cx, kit, max_h),
            PageId::Monitor => monitor::size(cx, kit),
            PageId::Media => media::size(cx, kit),
            PageId::Tray => self.tray_size(cx, kit, paint, max_h),
            PageId::ControlCenter => self.cc_size(cx, kit),
            PageId::Clipboard => self.clip_size(cx, kit),
        }
    }

    /// True if the page keeps it: a finger it moves with rather than the panel, a lift it acts on.
    fn page_input(
        &mut self,
        page: PageId,
        cx: &mut Cx,
        kit: &mut PageKit,
        paint: &mut Paint,
        input: PageInput,
    ) -> bool {
        match (page, input) {
            (PageId::Notifications, PageInput::Down { slot, pos }) => {
                self.notes_down(cx, kit, paint, slot, pos);
                true
            }
            (
                PageId::Notifications,
                PageInput::Motion {
                    t_us,
                    pos,
                    panel_moved,
                },
            ) => self.notes_motion(cx, kit, paint, t_us, pos, panel_moved),
            (PageId::Notifications, PageInput::Up { panel_moved, .. }) => {
                self.notes_up(cx, kit, paint, panel_moved)
            }
            (PageId::Notifications, PageInput::Cancel) => {
                self.notes_cancel(cx, kit, paint);
                true
            }
            (PageId::Notifications, PageInput::Scroll { pos, delta }) => {
                self.notes_scroll(cx, kit, paint, pos, delta.y)
            }
            (PageId::Notifications, PageInput::Key { sym, mods }) => {
                self.notes_key(cx, kit, paint, sym, mods)
            }
            (PageId::Media, input) => self.media_input(cx, kit, paint, input),
            (PageId::Calendar, input) => self.calendar_input(cx, kit, paint, input),
            (PageId::Timer, input) => self.timer_input(cx, kit, paint, input),
            (PageId::Tray, input) => self.tray_input(cx, kit, paint, input),
            (PageId::Monitor, _) => false,
            (PageId::Clipboard, input) => self.clip_input(cx, kit, paint, input),
            (PageId::ControlCenter, PageInput::Down { slot, pos }) => {
                self.cc_down(cx, kit, paint, slot, pos);
                true
            }
            (
                PageId::ControlCenter,
                PageInput::Motion {
                    t_us,
                    pos,
                    panel_moved,
                },
            ) => self.cc_motion(cx, kit, paint, t_us, pos, panel_moved),
            (PageId::ControlCenter, PageInput::Up { start, panel_moved }) => {
                self.cc_up(cx, kit, paint, start, !panel_moved)
            }
            (PageId::ControlCenter, PageInput::Cancel) => {
                self.cc_cancel(cx);
                true
            }
            (PageId::ControlCenter, PageInput::Scroll { delta, .. }) => {
                self.cc_scroll(cx, kit, paint, delta.y)
            }
            (PageId::ControlCenter, PageInput::Key { sym, mods }) => self.cc_key(cx, sym, mods),
            (PageId::ControlCenter, PageInput::KeyUp { sym }) => self.cc_key_up(cx, sym),
            (
                PageId::Notifications | PageId::ControlCenter,
                PageInput::KeyUp { .. } | PageInput::Secondary { .. },
            ) => false,
        }
    }

    fn page_elements<R>(
        &mut self,
        page: PageId,
        cx: &mut Cx,
        kit: &mut PageKit,
        draw: &mut Draw<R>,
        rect: Rectangle<i32, Logical>,
    ) -> Vec<ShellElement<R>>
    where
        R: crate::bake::Bake,
    {
        match page {
            PageId::Notifications => self.notes_elements(cx, kit, draw, rect),
            PageId::Calendar => self.calendar_elements(cx, kit, draw, rect),
            PageId::Timer => self.timer_elements(cx, kit, draw, rect),
            PageId::Monitor => monitor::elements(cx, kit, draw, rect),
            PageId::Media => self.media_elements(cx, kit, draw, rect),
            PageId::Tray => self.tray_elements(cx, kit, draw, rect),
            PageId::ControlCenter => self.cc_elements(cx, kit, draw, rect),
            PageId::Clipboard => self.clip_elements(cx, kit, draw, rect),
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
    fn home(
        &mut self,
        kind: PanelKind,
        cx: &Cx,
        kit: &mut PageKit,
        paint: &mut Paint,
    ) -> Rectangle<i32, Logical> {
        let view = cx.viewport;
        let tabs = tabs(cx.settings, kit.providers, kind);
        let header = header_h(tabs.len()) + self.strip_h(kind, cx, kit);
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
                    size.h =
                        (size.h as f64 + (other - size.h) as f64 * (pos - a as f64)).round() as i32;
                }
                size.h += header;
                Rectangle::new(
                    (view.loc.x + (view.size.w - size.w) / 2, view.loc.y + top).into(),
                    size,
                )
            }
            PanelKind::ControlCenter | PanelKind::Clipboard => {
                let mut size = self.page_size(self.page_of(kind), cx, kit, paint, view.size.h);
                size.h += header;
                let margin = crate::control_center::MARGIN;
                Rectangle::new(
                    (
                        view.loc.x + view.size.w - margin - size.w,
                        view.loc.y + cx.insets.top + margin / 2,
                    )
                        .into(),
                    size,
                )
            }
        }
    }

    pub fn rect(
        &mut self,
        kind: PanelKind,
        cx: &Cx,
        kit: &mut PageKit,
        paint: &mut Paint,
    ) -> Option<Rectangle<i32, Logical>> {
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
    fn content_rect(
        &mut self,
        kind: PanelKind,
        cx: &Cx,
        kit: &mut PageKit,
        paint: &mut Paint,
    ) -> Option<Rectangle<i32, Logical>> {
        let mut rect = self.rect(kind, cx, kit, paint)?;
        let header =
            header_h(tabs(cx.settings, kit.providers, kind).len()) + self.strip_h(kind, cx, kit);
        rect.loc.y += header;
        rect.size.h -= header;
        Some(rect)
    }

    /// The page's part of the panel, below the tab header, while it is the page shown.
    pub fn page_rect(
        &mut self,
        page: PageId,
        cx: &Cx,
        kit: &mut PageKit,
        paint: &mut Paint,
    ) -> Option<Rectangle<i32, Logical>> {
        let kind = self.kind.filter(|_| self.page() == Some(page))?;
        self.content_rect(kind, cx, kit, paint)
    }

    /// `y` is logical.
    pub fn reveal_at(
        &mut self,
        kind: PanelKind,
        cx: &Cx,
        kit: &mut PageKit,
        paint: &mut Paint,
        y: f64,
    ) -> f64 {
        let home = self.home(kind, cx, kit, paint);
        let bottom = (home.loc.y + home.size.h) as f64;
        y / bottom
    }

    pub fn claims(&self, event: TouchEvent) -> bool {
        match event {
            TouchEvent::Down { .. } => self.kind.is_some(),
            TouchEvent::Motion { slot, .. } | TouchEvent::Up { slot } => {
                self.finger.is_some_and(|f| f.slot == slot)
            }
            TouchEvent::Frame | TouchEvent::Cancel => self.finger.is_some(),
        }
    }

    /// The notifications panel opened on its notifications, as from their count in the top bar.
    pub fn open_notifications(&mut self, now: Instant, omega: f64) {
        self.tab = PageId::Notifications;
        self.slide = Slide::at(0.0);
        self.settle(PanelKind::Notifications, true, now, omega);
    }

    /// The notifications panel opened on `page`, the tab at `index`.
    pub fn open_tab(&mut self, page: PageId, index: usize, now: Instant, omega: f64) {
        self.tab = page;
        self.slide = Slide::at(index as f64);
        self.settle(PanelKind::Notifications, true, now, omega);
    }

    /// To tab `index`, springing there from wherever the tabs stand.
    fn go_tab(&mut self, cx: &mut Cx, kit: &PageKit, index: usize, velocity: f64) {
        let tabs = tabs(cx.settings, kit.providers, PanelKind::Notifications);
        let index = index.min(tabs.len() - 1);
        let (now, omega) = (Instant::now(), cx.config.spring_omega);
        self.tab = tabs[index];
        self.slide.go(index as f64, velocity, now, omega);
        cx.redraw();
    }

    /// The page takes the finger first; whatever it leaves moves the panel up or down. Over
    /// the tab header a tap picks a tab and a sideways swipe pulls the pages across.
    pub fn touch(
        &mut self,
        cx: &mut Cx,
        kit: &mut PageKit,
        paint: &mut Paint,
        t_us: u64,
        event: TouchEvent,
    ) {
        let (now, omega) = (Instant::now(), cx.config.spring_omega);
        let Some(kind) = self.kind else { return };
        let page = self.page_of(kind);
        let count = tabs(cx.settings, kit.providers, kind).len();
        match event {
            TouchEvent::Down { slot, x, y } => {
                let pos = cx.at(x, y);
                match self
                    .rect(kind, cx, kit, paint)
                    .filter(|r| r.to_f64().contains(pos))
                {
                    Some(rect) => {
                        let strip = self.strip_h(kind, cx, kit);
                        let region = region_at(rect, strip, header_h(count), pos);
                        let (from, target) = self.grab(now);
                        let mut pull = VelocityTracker::new(cx.config.velocity_window_us);
                        pull.push(t_us, from);
                        self.pull = Some(pull);
                        self.finger = Some(PanelFinger {
                            slot,
                            start: pos,
                            from,
                            target,
                            moved: false,
                            region,
                            switching: None,
                        });
                        self.region_input(
                            region,
                            page,
                            cx,
                            kit,
                            paint,
                            PageInput::Down { slot, pos },
                        );
                    }
                    None => self.settle(kind, false, now, omega),
                }
            }
            TouchEvent::Motion { x, y, .. } => {
                let pos = cx.at(x, y);
                let Some(finger) = self.finger else { return };
                if self.region_input(
                    finger.region,
                    page,
                    cx,
                    kit,
                    paint,
                    PageInput::Motion {
                        t_us,
                        pos,
                        panel_moved: finger.moved,
                    },
                ) {
                    return;
                }
                let threshold = cx.mm(cx.config.move_threshold_mm);
                let d = pos - finger.start;
                let across = finger.region == Region::Header
                    && !finger.moved
                    && count > 1
                    && d.x.abs() > threshold
                    && d.x.abs() > d.y.abs();
                if finger.switching.is_some() || across {
                    let from = match finger.switching {
                        Some(from) => from,
                        None => {
                            self.swipe = Some(VelocityTracker::new(cx.config.velocity_window_us));
                            self.slide.value(now)
                        }
                    };
                    self.finger = Some(PanelFinger {
                        switching: Some(from),
                        ..finger
                    });
                    let w = self
                        .rect(kind, cx, kit, paint)
                        .map_or(1.0, |r| r.size.w.max(1) as f64);
                    let pulled = from - d.x / w;
                    if let Some(swipe) = &mut self.swipe {
                        swipe.push(t_us, pulled);
                    }
                    self.slide.hold(banded(pulled, count - 1));
                    return;
                }
                if finger.moved || d.y.abs() > threshold {
                    self.finger = Some(PanelFinger {
                        moved: true,
                        ..finger
                    });
                    let home = self.home(kind, cx, kit, paint);
                    let bottom = (home.loc.y + home.size.h) as f64;
                    let raw = finger.from + d.y / bottom;
                    if let Some(pull) = &mut self.pull {
                        pull.push(t_us, raw);
                    }
                    self.drag(kind, raw);
                }
            }
            TouchEvent::Up { .. } => {
                let Some(finger) = self.finger.take() else {
                    return;
                };
                let pull = self.pull.take();
                if !finger.moved {
                    self.resume(finger.target, now, omega);
                }
                if let Some(from) = finger.switching {
                    let velocity = self.swipe.take().map_or(0.0, |s| s.velocity());
                    let pos = self.slide.value(now);
                    let start = (from.round().max(0.0) as usize).min(count - 1);
                    let to = snap_tab(start, pos, velocity, cx.config.projection_decel_s, count);
                    self.go_tab(cx, kit, to, velocity);
                    return;
                }
                if finger.region == Region::Header && !finger.moved {
                    if count > 1
                        && let Some(rect) = self.rect(kind, cx, kit, paint)
                    {
                        let cells = tabs::header_cells(
                            paint,
                            below(rect, self.strip_h(kind, cx, kit)),
                            &tabs(cx.settings, kit.providers, kind),
                        );
                        self.go_tab(cx, kit, tab_at(&cells, finger.start.x), 0.0);
                    }
                    return;
                }
                if self.region_input(
                    finger.region,
                    page,
                    cx,
                    kit,
                    paint,
                    PageInput::Up {
                        start: finger.start,
                        panel_moved: finger.moved,
                    },
                ) {
                    return;
                }
                if finger.moved {
                    let velocity = pull.map_or(0.0, |p| p.velocity());
                    self.release(kind, velocity, now, cx.config.projection_decel_s, omega);
                }
            }
            TouchEvent::Cancel => {
                self.pull = None;
                let finger = self.finger.take();
                if let Some(finger) = finger {
                    self.resume(finger.target, now, omega);
                }
                if let Some(finger) = finger
                    && finger.switching.is_some()
                {
                    let index = tabs(cx.settings, kit.providers, kind)
                        .iter()
                        .position(|t| *t == self.tab)
                        .unwrap_or(0);
                    self.go_tab(cx, kit, index, 0.0);
                }
                if let Some(region) = finger.map(|f| f.region) {
                    self.region_input(region, page, cx, kit, paint, PageInput::Cancel);
                }
            }
            TouchEvent::Frame => {}
        }
    }

    /// The wheel over a panel is the panel's, whether or not its page scrolls.
    pub fn scroll(
        &mut self,
        cx: &mut Cx,
        kit: &mut PageKit,
        paint: &mut Paint,
        pos: Point<f64, Logical>,
        delta: Point<f64, Logical>,
    ) -> bool {
        let Some(kind) = self.kind else { return false };
        let page = self.page_of(kind);
        if !self
            .rect(kind, cx, kit, paint)
            .is_some_and(|r| r.to_f64().contains(pos))
        {
            return false;
        }
        let rect = self.rect(kind, cx, kit, paint);
        let strip = self.strip_h(kind, cx, kit);
        let over = |r: Rectangle<i32, Logical>| r.to_f64().contains(pos);
        let taken = if rect.is_some_and(|r| over(Rectangle::new(r.loc, (r.size.w, strip).into()))) {
            self.strip_input(cx, kit, paint, PageInput::Scroll { pos, delta })
        } else {
            self.page_rect(page, cx, kit, paint).is_some_and(over)
                && self.page_input(page, cx, kit, paint, PageInput::Scroll { pos, delta })
        };
        if taken {
            cx.redraw();
        }
        true
    }

    /// What the finger landed on takes it first: the strip, or the page.
    fn region_input(
        &mut self,
        region: Region,
        page: PageId,
        cx: &mut Cx,
        kit: &mut PageKit,
        paint: &mut Paint,
        input: PageInput,
    ) -> bool {
        match region {
            Region::Strip => self.strip_input(cx, kit, paint, input),
            Region::Content => self.page_input(page, cx, kit, paint, input),
            Region::Header => false,
        }
    }

    /// A key goes to the panel shown on this display before the app: the tabs' keys, then the
    /// page. True if either took it.
    pub fn key(
        &mut self,
        cx: &mut Cx,
        kit: &mut PageKit,
        paint: &mut Paint,
        sym: Keysym,
        mods: ModifiersState,
    ) -> bool {
        let Some(kind) = self.kind.filter(|k| self.is_open(*k)) else {
            return false;
        };
        let tabs = tabs(cx.settings, kit.providers, kind);
        if tabs.len() > 1
            && let Some((step, wraps)) = tab_step(sym, mods)
        {
            let index = tabs.iter().position(|t| *t == self.tab).unwrap_or(0);
            self.go_tab(cx, kit, stepped(index, step, wraps, tabs.len()), 0.0);
            return true;
        }
        let page = self.page_of(kind);
        if self.page_input(page, cx, kit, paint, PageInput::Key { sym, mods }) {
            return true;
        }
        // Esc a page does not use (it goes back a step itself, where it has steps) closes the panel.
        if sym == Keysym::Escape && !(mods.ctrl || mods.alt || mods.logo || mods.shift) {
            self.settle(kind, false, Instant::now(), cx.config.spring_omega);
            cx.redraw();
            return true;
        }
        false
    }

    pub fn render<R>(
        &mut self,
        cx: &mut Cx,
        kit: &mut PageKit,
        draw: &mut Draw<R>,
    ) -> Vec<ShellElement<R>>
    where
        R: crate::bake::Bake,
    {
        let mut elements = Vec::new();
        let Some(kind) = self.kind else {
            return elements;
        };
        let (Some(panel), Some(content)) = (
            self.rect(kind, cx, kit, draw.paint),
            self.content_rect(kind, cx, kit, draw.paint),
        ) else {
            return elements;
        };
        let tabs = tabs(cx.settings, kit.providers, kind);
        let strip = self.strip_h(kind, cx, kit);
        let pos = if tabs.len() > 1 {
            self.slide.value(cx.frame)
        } else {
            0.0
        };
        let at = tabs
            .iter()
            .position(|t| *t == self.page_of(kind))
            .unwrap_or(0);
        if (pos - at as f64).abs() < crate::motion::SETTLED {
            elements.extend(self.page_elements(tabs[at], cx, kit, draw, content));
        } else {
            let view = cx.viewport.size.h;
            let max_h = view
                - cx.insets.top
                - crate::notify::LIST_PAD * 3 / 2
                - header_h(tabs.len())
                - strip;
            self.clip = Some(content);
            let clip = content.to_physical_precise_round(draw.scale);
            for (i, page) in tabs
                .iter()
                .enumerate()
                .filter(|(i, _)| (pos - *i as f64).abs() < 1.0)
            {
                let size = self.page_size(*page, cx, kit, draw.paint, max_h);
                let x = content.loc.x + ((i as f64 - pos) * content.size.w as f64).round() as i32;
                let rect =
                    Rectangle::new((x, content.loc.y).into(), (content.size.w, size.h).into());
                let page = self.page_elements(*page, cx, kit, draw, rect);
                elements.extend(crate::draw::cropped(page, clip, draw.scale));
            }
            self.clip = None;
        }
        if strip > 0 {
            elements.extend(self.strip_elements(cx, kit, draw, panel));
        }
        let Draw {
            renderer,
            paint,
            scale,
            ..
        } = draw;
        let (renderer, scale) = (&mut **renderer, *scale);
        if tabs.len() > 1 {
            elements.extend(tab_header_elements(
                paint,
                renderer,
                scale,
                below(panel, strip),
                &tabs,
                pos,
            ));
        }
        let radius = crate::parts::radius(RADIUS_LARGE);
        let mut backdrop = Vec::new();
        if crate::parts::outlined() {
            let (inner, r) = crate::parts::inside(panel, radius);
            backdrop.extend(crate::draw::rounded_slab(
                paint,
                renderer,
                &mut self.bg,
                inner,
                r,
                pal().panel_bg,
                scale,
                1.0,
            ));
            if crate::parts::see_through(pal().panel_bg) {
                backdrop.extend(
                    paint
                        .ring(panel.size, radius, crate::parts::edge(), pal().edge, scale)
                        .shell(renderer, panel.loc, scale, 1.0),
                );
            } else {
                backdrop.extend(crate::draw::rounded_slab(
                    paint,
                    renderer,
                    &mut self.edge,
                    panel,
                    radius,
                    pal().edge,
                    scale,
                    1.0,
                ));
            }
        } else {
            backdrop.extend(crate::draw::rounded_slab(
                paint,
                renderer,
                &mut self.bg,
                panel,
                radius,
                pal().panel_bg,
                scale,
                1.0,
            ));
        }
        elements.extend(crate::parts::glassed(
            panel,
            radius,
            pal().panel_bg,
            scale,
            1.0,
            backdrop,
        ));
        elements
    }
}

/// `rect` below its top `h`.
fn below(rect: Rectangle<i32, Logical>, h: i32) -> Rectangle<i32, Logical> {
    Rectangle::new(
        rect.loc + Point::from((0, h)),
        (rect.size.w, rect.size.h - h).into(),
    )
}

/// The panels of the displays, for the shell.
impl Subline {
    /// The pages a panel holds here.
    pub fn panel_tabs(&self, kind: PanelKind) -> Vec<PageId> {
        tabs(&self.settings, &self.providers, kind)
    }

    /// The notifications panel's tabs, for IPC: where each is on the display at hand.
    pub fn panel_tabs_state(&mut self) -> Vec<subline_ipc::ButtonRect> {
        let Some(here) = self
            .here_at_hand()
            .filter(|_| self.desk().shell.panel.is_open(PanelKind::Notifications))
        else {
            return Vec::new();
        };
        self.with_panel(&here, false, |panel, cx, kit, paint, _| {
            let pages = tabs(cx.settings, kit.providers, PanelKind::Notifications);
            let Some(rect) = panel
                .rect(PanelKind::Notifications, cx, kit, paint)
                .filter(|_| pages.len() > 1)
            else {
                return Vec::new();
            };
            let origin = cx.viewport.loc;
            let strip = panel.strip_h(PanelKind::Notifications, cx, kit);
            let cells = tabs::header_cells(paint, below(rect, strip), &pages);
            pages
                .iter()
                .zip(cells)
                .map(|(page, r)| subline_ipc::ButtonRect {
                    name: page.name().into(),
                    rect: [r.loc.x - origin.x, r.loc.y - origin.y, r.size.w, r.size.h],
                })
                .collect()
        })
    }

    /// The strip's rows and buttons on the open notifications panel at hand, for IPC.
    pub fn panel_ongoing_state(&mut self) -> Vec<subline_ipc::ButtonRect> {
        let Some(here) = self
            .here_at_hand()
            .filter(|_| self.desk().shell.panel.is_open(PanelKind::Notifications))
        else {
            return Vec::new();
        };
        self.with_panel(&here, false, |panel, cx, kit, paint, _| {
            match panel.rect(PanelKind::Notifications, cx, kit, paint) {
                Some(rect) => panel.strip_hits(cx, kit, paint, rect),
                None => Vec::new(),
            }
        })
    }

    /// The timer tab's buttons and rows while it shows on the open panel at hand, for IPC.
    pub fn panel_timer_state(&mut self) -> Vec<subline_ipc::ButtonRect> {
        let Some(here) = self
            .here_at_hand()
            .filter(|_| self.desk().shell.panel.is_open(PanelKind::Notifications))
        else {
            return Vec::new();
        };
        self.with_panel(&here, false, |panel, cx, kit, paint, _| {
            panel.timer_hits(cx, kit, paint)
        })
    }

    /// `f` with display `here`'s panel, what its pages read, and the drawing tools.
    pub fn with_panel<T>(
        &mut self,
        here: &Here,
        cc: bool,
        f: impl FnOnce(&mut Panel, &mut Cx, &mut PageKit, &mut Paint, &mut crate::icons::Icons) -> T,
    ) -> T {
        let cc = cc.then(|| self.cc_facts());
        let clip = self
            .displays
            .list
            .get(here.display)
            .is_some_and(|d| d.desk.shell.panel.shown(PanelKind::Clipboard))
            .then(|| self.clip_facts());
        let attention = self.attention_rows();
        let ongoing = self.ongoing_rows(here.frame);
        let timers = timer::TimerFacts {
            last_set: self.countdowns.model.last_set(),
            full: self.countdowns.model.full(),
        };
        let pointer = self
            .seat
            .get_pointer()
            .filter(|_| self.cursor.visible)
            .map(|p| p.current_location());
        self.parts(here, |p| {
            let mut kit = PageKit {
                notes: &mut *p.notes,
                providers: &mut *p.providers,
                cc,
                clip,
                attention,
                ongoing,
                pointer,
                timers,
            };
            f(
                &mut p.desk.shell.panel,
                &mut p.cx,
                &mut kit,
                &mut *p.paint,
                &mut *p.icons,
            )
        })
    }

    /// Whether the panel out on `here`'s display lies over `at`: what is drawn under it there
    /// (the tour's card) does not take that finger.
    pub fn panel_covers(&mut self, here: &Here, at: Point<f64, Logical>) -> bool {
        self.with_panel(here, false, |panel, cx, kit, paint, _| {
            panel.kind.is_some_and(|kind| {
                panel
                    .rect(kind, cx, kit, paint)
                    .is_some_and(|r| r.to_f64().contains(at))
            })
        })
    }

    /// `f` with the panel of the display at hand.
    pub(crate) fn with_panel_here<T>(
        &mut self,
        f: impl FnOnce(&mut Panel, &mut Cx, &mut PageKit, &mut Paint) -> T,
    ) -> Option<T> {
        let here = self.here_at_hand()?;
        Some(self.with_panel(&here, false, |panel, cx, kit, paint, _| {
            f(panel, cx, kit, paint)
        }))
    }

    /// Every page's motion, on every display; and the tabs: one turned off is left.
    pub fn pages_tick(&mut self, now: Instant) {
        self.notes_tick(now);
        self.cc_tick();
        self.clipboard_follow();
        let tabs = self.panel_tabs(PanelKind::Notifications);
        for panel in self.panels_mut() {
            panel.tabs_tick(&tabs, now);
            let in_sight = panel.sees_page(&tabs, PageId::Calendar, now);
            panel.calendar_tick(in_sight, now);
            panel.clips.tick(now);
            let shown = panel.shown(PanelKind::Notifications);
            panel.timer.tick(shown, now);
        }
        for here in (0..self.displays.list.len())
            .filter_map(|i| self.here(i))
            .collect::<Vec<_>>()
        {
            self.with_panel(&here, false, |panel, cx, kit, _, _| {
                panel.strip_tick(cx, kit, now)
            });
        }
        self.ongoing_tick(now);
        self.pages_watch(now);
        self.media_tick(now);
        self.tray_tick(now);
    }

    /// The monitor, the players and the calendars are watched while their tab is in sight
    /// anywhere, on a screen that is on and not locked; the calendars for the days in sight. The
    /// monitor also while a top bar shows its readings.
    pub fn pages_watch(&mut self, now: Instant) {
        let tabs = self.panel_tabs(PanelKind::Notifications);
        let shown = !self.power.display_off && !self.lock.locked();
        let seeing = |page| {
            if shown {
                self.panels()
                    .filter(|p| p.sees_page(&tabs, page, now))
                    .count()
            } else {
                0
            }
        };
        let (monitor, media) = (seeing(PageId::Monitor), seeing(PageId::Media));
        self.providers_watch(Consumer::Monitor, monitor);
        // A screen off shows no top bar: its battery, network and Bluetooth wait for it to come on.
        self.providers_watch(Consumer::TopBar, (!self.power.display_off) as usize);
        let bars = if shown && self.top_bar_reserve() > 0 && self.settings.flag("top_bar.monitor") {
            (0..self.displays.list.len())
                .filter(|&d| !self.top_bar_covered(d))
                .count()
        } else {
            0
        };
        self.providers_watch(Consumer::TopBarMonitor, bars);
        let audio = shown
            && self.top_bar_reserve() > 0
            && self
                .settings
                .text("top_bar.marks")
                .split([',', ' '])
                .any(|w| w == "mic" || w == "volume");
        self.providers_watch(Consumer::TopBarAudio, audio as usize);
        self.providers_watch(Consumer::Media, media);
        let mut calendars: Vec<_> = if shown {
            self.panels()
                .filter(|p| p.sees_page(&tabs, PageId::Calendar, now))
                .map(|p| p.calendar_days(now))
                .collect()
        } else {
            Vec::new()
        };
        // The own lock screen shows today, and the battery.
        let lock = self.lock.own() && !self.power.display_off;
        if lock && let Some(day) = crate::lock::today() {
            calendars.push((day, day + subline_calendar::Duration::days(1)));
        }
        self.providers_watch(Consumer::Lock, lock as usize);
        self.providers_watch(Consumer::Calendar, calendars.len());
        let days = calendars
            .into_iter()
            .reduce(|(a, b), (c, d)| (a.min(c), b.max(d)));
        self.providers.calendar_want(days);
    }

    pub fn pages_animating(&self) -> bool {
        self.notes_animating()
            || self.cc_animating()
            || self.panels().any(|p| {
                p.slide.motion.is_moving()
                    || p.calendar.animating()
                    || p.clips.animating()
                    || p.strip.animating()
                    || p.timer.animating()
            })
            || self.tray_animating()
    }

    /// `y` is logical.
    pub fn panel_reveal_at(&mut self, kind: PanelKind, y: f64) -> Option<f64> {
        self.with_panel_here(|panel, cx, kit, paint| panel.reveal_at(kind, cx, kit, paint, y))
    }

    /// The notifications panel opened on its notifications, as from their count in the top bar.
    pub fn panel_open_notifications(&mut self) {
        let (now, omega) = (Instant::now(), self.recognizer.config.spring_omega);
        self.desk_mut().shell.panel.open_notifications(now, omega);
    }

    /// The notifications panel opened on `page`, if it has that tab.
    pub fn panel_open_tab(&mut self, page: PageId) {
        let (now, omega) = (Instant::now(), self.recognizer.config.spring_omega);
        let Some(index) = self
            .panel_tabs(PanelKind::Notifications)
            .iter()
            .position(|t| *t == page)
        else {
            return;
        };
        self.desk_mut()
            .shell
            .panel
            .open_tab(page, index, now, omega);
    }

    /// A finger on display `here`'s panel.
    pub fn panel_touch(&mut self, here: &Here, t_us: u64, event: TouchEvent) {
        self.with_panel(here, false, |panel, cx, kit, paint, _| {
            panel.touch(cx, kit, paint, t_us, event)
        });
    }

    /// The wheel over a panel is the panel's, whether or not its page scrolls.
    pub fn panel_scroll(&mut self, pos: Point<f64, Logical>, delta: Point<f64, Logical>) -> bool {
        self.with_panel_here(|panel, cx, kit, paint| panel.scroll(cx, kit, paint, pos, delta))
            .unwrap_or(false)
    }

    /// The right button on the panel at hand: its page's, if the page does anything with it.
    pub fn panel_secondary(&mut self, pos: Point<f64, Logical>) {
        self.with_panel_here(|panel, cx, kit, paint| {
            let Some(kind) = panel.kind.filter(|k| panel.is_open(*k)) else {
                return;
            };
            let page = panel.page_of(kind);
            if panel
                .page_rect(page, cx, kit, paint)
                .is_some_and(|r| r.to_f64().contains(pos))
                && panel.page_input(page, cx, kit, paint, PageInput::Secondary { pos })
            {
                cx.redraw();
            }
        });
    }

    /// A key goes to the panel shown on this display before the app.
    pub fn panel_key(&mut self, sym: Keysym, mods: ModifiersState) -> bool {
        self.with_panel_here(|panel, cx, kit, paint| panel.key(cx, kit, paint, sym, mods))
            .unwrap_or(false)
    }

    /// A key let go, for the page that took its press.
    pub fn panel_key_up(&mut self, sym: Keysym) -> bool {
        self.with_panel_here(|panel, cx, kit, paint| {
            let Some(kind) = panel.kind else { return false };
            let page = panel.page_of(kind);
            panel.page_input(page, cx, kit, paint, PageInput::KeyUp { sym })
        })
        .unwrap_or(false)
    }

    pub fn panel_elements<R>(
        &mut self,
        here: &Here,
        renderer: &mut R,
        scale: f64,
    ) -> Vec<ShellElement<R>>
    where
        R: crate::bake::Bake,
    {
        let cc =
            self.displays.list[here.display].desk.shell.panel.page() == Some(PageId::ControlCenter);
        self.with_panel(here, cc, |panel, cx, kit, paint, icons| {
            panel.render(
                cx,
                kit,
                &mut Draw {
                    renderer,
                    paint,
                    icons,
                    scale,
                },
            )
        })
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
        assert_eq!(
            panel.page(),
            Some(PageId::ControlCenter),
            "control center has no tabs"
        );
        assert_eq!(panel.tab, PageId::Monitor);
    }

    #[test]
    fn a_panel_let_go_keeps_the_fingers_speed() {
        let (mut panel, now) = (Panel::default(), Instant::now());
        panel.drag(PanelKind::Notifications, 0.5);
        assert!(panel.release(PanelKind::Notifications, 3.0, now, 0.0, 20.0));
        let velocity = panel.reveal.slide.motion.velocity(now);
        assert!((velocity - 3.0).abs() < 1e-6, "{velocity}");
        assert!(
            !panel.release(PanelKind::Notifications, -3.0, now, 0.0, 20.0),
            "a third short of open closes"
        );
        panel.drag(PanelKind::Notifications, 0.4);
        assert!(
            panel.release(PanelKind::Notifications, 0.0, now, 0.0, 20.0),
            "closing, a third out opens it again"
        );
        panel.drag(PanelKind::Notifications, 0.6);
        assert!(
            !panel.release(PanelKind::Notifications, 0.0, now, 0.0, 20.0),
            "open, a third in closes it"
        );
        panel.drag(PanelKind::Notifications, 0.2);
        assert!(
            panel.release(PanelKind::Notifications, 1.0, now, 0.4, 20.0),
            "a flick opens it short of a third"
        );
        panel.drag(PanelKind::Notifications, 0.8);
        assert!(
            !panel.release(PanelKind::Notifications, -1.0, now, 0.4, 20.0),
            "and closes it short of a third in"
        );
    }

    #[test]
    fn a_finger_holds_a_moving_panel_and_a_tap_sends_it_on() {
        let (mut panel, now) = (Panel::default(), Instant::now());
        panel.settle(PanelKind::ControlCenter, true, now, 20.0);
        let later = now + std::time::Duration::from_millis(50);
        let shown = panel.reveal(later);
        let (from, target) = panel.grab(later);
        assert_eq!((from, target), (shown, 1.0));
        assert!(0.0 < from && from < 1.0);
        let much_later = later + std::time::Duration::from_secs(1);
        assert_eq!(panel.reveal(much_later), from, "held where it was");
        panel.resume(target, much_later, 20.0);
        assert!(panel.is_open(PanelKind::ControlCenter));
        assert!(
            panel.reveal(much_later + std::time::Duration::from_secs(2)) > 0.999,
            "tapped, it goes on out"
        );
    }

    #[test]
    fn the_other_kind_comes_once_the_first_has_gone_in() {
        let (mut panel, now) = (Panel::default(), Instant::now());
        panel.settle(PanelKind::Notifications, true, now, 20.0);
        let mut t = now + std::time::Duration::from_secs(2);
        while panel.tick(t) {}
        panel.settle(PanelKind::ControlCenter, true, t, 20.0);
        assert!(
            panel.shown(PanelKind::Notifications) && !panel.reveal.is_open(),
            "notifications go in first"
        );
        let mut came = None;
        while panel.tick(t) {
            if came.is_none() && panel.shown(PanelKind::ControlCenter) {
                came = Some(panel.reveal(t));
            }
            t += std::time::Duration::from_millis(8);
        }
        assert!(
            came.is_some_and(|r| r < 0.1),
            "control center starts from tucked away: {came:?}"
        );
        assert!(panel.is_open(PanelKind::ControlCenter) && panel.reveal(t) > 0.999);
        panel.settle(PanelKind::Notifications, true, t, 20.0);
        panel.settle(PanelKind::ControlCenter, true, t, 20.0);
        assert!(
            panel.is_open(PanelKind::ControlCenter),
            "called back before it went, it stays"
        );
    }

    #[test]
    fn a_still_panel_is_not_held() {
        let (mut panel, now) = (Panel::default(), Instant::now());
        panel.settle(PanelKind::ControlCenter, true, now, 20.0);
        let later = now + std::time::Duration::from_secs(5);
        while panel.tick(later) {}
        assert_eq!(panel.grab(later), (1.0, 1.0));
        assert!(!panel.reveal.is_held());
    }
}
