//! The panels that come out from under the strip, as the shell keeps them: which is out and how
//! far, the finger on it, the notifications panel's tabs, and the header's geometry.

use std::time::Instant;

use subline_geom::{Point, Rect};
use subline_gesture::{TouchEvent, VelocityTracker, projected};
use subline_i18n::tr;
use subline_motion::{Reveal, SETTLED, Slide};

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
    pub fn title(self) -> String {
        match self {
            Self::Notifications => tr!("panel-notifications"),
            Self::Monitor => tr!("panel-system"),
            Self::Media => tr!("panel-media"),
            Self::ControlCenter => String::new(),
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
pub const TAB_H: i32 = 44;
const TAB_PAD: i32 = 8;
/// How far past the first or last tab the pages give, in tabs.
pub const TAB_GIVE: f64 = 0.15;

pub fn header_h(tabs: usize) -> i32 {
    if tabs > 1 { TAB_H } else { 0 }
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
    pub start: Point<f64>,
    /// The reveal when it landed.
    pub from: f64,
    /// The panel follows it up or down.
    pub moved: bool,
    pub region: Region,
    /// Sideways over the header: the tabs follow it, from where they stood when it landed.
    pub switching: Option<f64>,
}

/// A display's panel without its pages: `reveal` 0 is tucked under the strip, 1 fully out.
#[derive(Debug)]
pub struct PanelState {
    pub kind: Option<PanelKind>,
    pub finger: Option<PanelFinger>,
    reveal: Reveal,
    /// The notifications panel's tab, kept while it is away.
    pub tab: PageId,
    /// Where the tabs stand, counted in tabs from the first: whole at rest, between while they
    /// follow a finger or spring into place.
    pub slide: Slide,
    pub swipe: Option<VelocityTracker>,
}

impl Default for PanelState {
    fn default() -> Self {
        Self { kind: None, finger: None, reveal: Reveal::at(0.0), tab: PageId::Notifications, slide: Slide::at(0.0), swipe: None }
    }
}

impl PanelState {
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
        let moving = !self.reveal.settled(now, SETTLED);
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

    /// The tabs: one turned off is left, and they stand where the tab chosen is unless a finger
    /// has them.
    pub fn tabs_tick(&mut self, tabs: &[PageId], now: Instant) {
        let index = |page| tabs.iter().position(|t| *t == page);
        if !tabs.contains(&self.tab) {
            self.tab = PageId::Notifications;
        }
        let at = index(self.tab).unwrap_or(0) as f64;
        self.slide.settled(now, SETTLED);
        let held = self.finger.is_some_and(|f| f.switching.is_some());
        if !held && self.slide.target != at {
            self.slide = Slide::at(at);
        }
    }

    /// The notifications panel's tab `page` is in sight, of `tabs`.
    pub fn sees_page(&self, tabs: &[PageId], page: PageId, now: Instant) -> bool {
        self.sees(tabs.iter().position(|t| *t == page), now)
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

    /// To tab `index` of `tabs`, springing there from wherever the tabs stand.
    pub fn go_tab(&mut self, tabs: &[PageId], index: usize, velocity: f64, now: Instant, omega: f64) {
        let index = index.min(tabs.len() - 1);
        self.tab = tabs[index];
        self.slide.go(index as f64, velocity, now, omega);
    }
}

/// The header lies along the panel's top; with one tab it has no height and all is content.
pub fn region_at(panel: Rect, header_h: i32, pos: Point<f64>) -> Region {
    if pos.y < (panel.y + header_h) as f64 { Region::Header } else { Region::Content }
}

/// The tabs' places in the header, side by side and equally wide.
pub fn tab_cells(header: Rect, count: usize) -> Vec<Rect> {
    let n = count.max(1) as i32;
    let w = (header.w - 2 * TAB_PAD) / n;
    (0..n).map(|i| Rect::new(header.x + TAB_PAD + i * w, header.y + TAB_PAD, w, header.h - TAB_PAD)).collect()
}

/// The tab under `x` in the header.
pub fn tab_at(header: Rect, count: usize, x: f64) -> usize {
    let w = (header.w - 2 * TAB_PAD) as f64 / count.max(1) as f64;
    (((x - (header.x + TAB_PAD) as f64) / w).floor().max(0.0) as usize).min(count.saturating_sub(1))
}

/// Pulled past the first or the last tab, the pages give a little.
pub fn banded(pos: f64, last: usize) -> f64 {
    subline_motion::banded(pos, 0.0, last as f64, TAB_GIVE)
}

/// The tab a swipe across the header comes to rest on: where it was let go, carried on by its
/// speed [tabs/s], and no further than the next tab from where it began.
pub fn snap_tab(from: usize, pos: f64, velocity: f64, decel_s: f64, count: usize) -> usize {
    let aim = projected(pos, velocity, decel_s).round();
    let (lo, hi) = (from.saturating_sub(1) as f64, (from + 1).min(count.saturating_sub(1)) as f64);
    aim.clamp(lo, hi) as usize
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_panel_keeps_its_tab_while_away() {
        let mut panel = PanelState::default();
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
        let rect = Rect::new(100, 40, 500, 300);
        assert_eq!(header_h(1), 0);
        assert_eq!(region_at(rect, header_h(1), (300.0, 41.0).into()), Region::Content);
        assert_eq!(region_at(rect, header_h(3), (300.0, 41.0).into()), Region::Header);
        assert_eq!(region_at(rect, header_h(3), (300.0, 40.0 + TAB_H as f64).into()), Region::Content);
    }

    #[test]
    fn tabs_share_the_header() {
        let header = Rect::new(100, 40, 508, TAB_H);
        let cells = tab_cells(header, 3);
        assert_eq!(cells.iter().map(|c| c.x).collect::<Vec<_>>(), [108, 272, 436]);
        assert!(cells.iter().all(|c| c.w == 164));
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
    fn steps_go_round_or_stop_at_the_ends() {
        assert_eq!(stepped(2, 1, true, 3), 0, "Ctrl+Tab goes round");
        assert_eq!(stepped(0, -1, true, 3), 2);
        assert_eq!(stepped(2, 1, false, 3), 2, "Right stops at the end");
        assert_eq!(stepped(0, -1, false, 3), 0);
    }
}
