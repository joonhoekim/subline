//! The panels that come out from under the strip, and the pages they show.

use std::time::Instant;

use smithay::{
    backend::renderer::{ImportAll, ImportMem, Renderer},
    input::keyboard::{Keysym, ModifiersState},
    utils::{Logical, Point, Rectangle, Size},
};
use subline_gesture::TouchEvent;

use crate::theme::{PANEL_BG, RADIUS_LARGE};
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
    ControlCenter,
}

const NOTIFICATION_TABS: [PageId; 1] = [PageId::Notifications];
/// The tab header's height, drawn only while there is more than one tab.
const TAB_H: i32 = 40;

impl PanelKind {
    pub fn tabs(self) -> &'static [PageId] {
        match self {
            Self::Notifications => &NOTIFICATION_TABS,
            Self::ControlCenter => &[PageId::ControlCenter],
        }
    }

    fn header_h(self) -> i32 {
        if self.tabs().len() > 1 { TAB_H } else { 0 }
    }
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
    // No page takes keys yet.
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
    /// Sideways over the header, this far: it switches tabs when it lifts.
    pub switching: Option<f64>,
}

/// `reveal` 0 is tucked under the strip, 1 fully out. A display's own, with what its pages show.
pub struct Panel {
    pub kind: Option<PanelKind>,
    pub finger: Option<PanelFinger>,
    reveal: Slide,
    /// The notifications panel's tab, kept while it is away.
    pub tab: usize,
    pub notes: crate::notify::NotesView,
    pub cc: crate::control_center::CcView,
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
        Self { kind: None, finger: None, reveal: Slide::at(0.0), tab: 0, notes: Default::default(), cc: Default::default() }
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
        let tabs = kind.tabs();
        match kind {
            PanelKind::Notifications => tabs[self.tab.min(tabs.len() - 1)],
            PanelKind::ControlCenter => tabs[0],
        }
    }

    /// The page shown, if any.
    pub fn page(&self) -> Option<PageId> {
        self.kind.map(|kind| self.page_of(kind))
    }

    /// One tab along per swipe, against the finger, and no further than the ends.
    pub fn swipe_tab(&mut self, kind: PanelKind, dx: f64) {
        if kind != PanelKind::Notifications {
            return;
        }
        let last = kind.tabs().len() - 1;
        self.tab = if dx < 0.0 { (self.tab + 1).min(last) } else { self.tab.saturating_sub(1) };
    }
}

/// The header lies along the panel's top; with one tab it has no height and all is content.
pub fn region_at(panel: Rectangle<i32, Logical>, header_h: i32, pos: Point<f64, Logical>) -> Region {
    if pos.y < (panel.loc.y + header_h) as f64 { Region::Header } else { Region::Content }
}

impl Subline {
    fn page_size(&mut self, page: PageId, max_h: i32) -> Size<i32, Logical> {
        match page {
            PageId::Notifications => self.notes_panel_size(max_h),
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
            PageId::ControlCenter => self.cc_elements(renderer, scale, rect),
        }
    }

    /// Every page's motion, on every display.
    pub fn pages_tick(&mut self, now: Instant) {
        self.notes_tick(now);
        self.cc_tick();
    }

    pub fn pages_animating(&self) -> bool {
        self.notes_animating() || self.cc_animating()
    }

    /// Where the panel rests when fully out.
    fn panel_home(&mut self, kind: PanelKind) -> Option<Rectangle<i32, Logical>> {
        let view = self.viewport()?;
        let page = self.shell.panel.page_of(kind);
        let header = kind.header_h();
        Some(match kind {
            PanelKind::Notifications => {
                let top = STRIP_H + crate::notify::LIST_PAD / 2;
                let mut size = self.page_size(page, view.size.h - top - crate::notify::LIST_PAD - header);
                size.h += header;
                Rectangle::new((view.loc.x + (view.size.w - size.w) / 2, view.loc.y + top).into(), size)
            }
            PanelKind::ControlCenter => {
                let mut size = self.page_size(page, view.size.h);
                size.h += header;
                let margin = crate::control_center::MARGIN;
                Rectangle::new((view.loc.x + view.size.w - margin - size.w, view.loc.y + STRIP_H + margin / 2).into(), size)
            }
        })
    }

    pub fn panel_rect(&mut self, kind: PanelKind) -> Option<Rectangle<i32, Logical>> {
        if !self.shell.panel.shown(kind) {
            return None;
        }
        let mut rect = self.panel_home(kind)?;
        let reveal = self.shell.panel.reveal(self.frame);
        let shown = if reveal > 1.0 { 1.0 + subline_gesture::rubber_band(reveal - 1.0, crate::theme::PANEL_GIVE) } else { reveal };
        rect.loc.y -= ((1.0 - shown) * (rect.loc.y + rect.size.h) as f64).round() as i32;
        Some(rect)
    }

    /// The page's part of the panel, below the tab header, while it is the page shown.
    pub fn page_rect(&mut self, page: PageId) -> Option<Rectangle<i32, Logical>> {
        let kind = self.shell.panel.kind.filter(|_| self.shell.panel.page() == Some(page))?;
        let mut rect = self.panel_rect(kind)?;
        let header = kind.header_h();
        rect.loc.y += header;
        rect.size.h -= header;
        Some(rect)
    }

    /// `y` is logical.
    pub fn panel_reveal_at(&mut self, kind: PanelKind, y: f64) -> Option<f64> {
        let home = self.panel_home(kind)?;
        let bottom = (home.loc.y + home.size.h) as f64;
        Some(y / bottom)
    }

    pub fn panel_claims(&mut self, event: TouchEvent) -> bool {
        match event {
            TouchEvent::Down { .. } => self.shell.panel.kind.is_some(),
            TouchEvent::Motion { slot, .. } | TouchEvent::Up { slot } => self.shell.panel.finger.is_some_and(|f| f.slot == slot),
            TouchEvent::Frame | TouchEvent::Cancel => self.shell.panel.finger.is_some(),
        }
    }

    /// The page takes the finger first; whatever it leaves moves the panel up or down. Over
    /// the tab header a sideways swipe switches tabs.
    pub fn panel_touch(&mut self, t_us: u64, event: TouchEvent) {
        let (now, omega) = (Instant::now(), self.recognizer.config.spring_omega);
        let Some(kind) = self.shell.panel.kind else { return };
        let page = self.shell.panel.page_of(kind);
        match event {
            TouchEvent::Down { slot, x, y } => {
                let Some(pos) = self.denormalized(x, y) else { return };
                match self.panel_rect(kind).filter(|r| r.to_f64().contains(pos)) {
                    Some(rect) => {
                        let region = region_at(rect, kind.header_h(), pos);
                        let from = self.shell.panel.reveal(now);
                        self.shell.panel.finger = Some(PanelFinger { slot, start: pos, from, moved: false, region, switching: None });
                        if region == Region::Content {
                            self.page_input(page, PageInput::Down { slot, pos });
                        }
                    }
                    None => self.shell.panel.settle(kind, false, now, omega),
                }
            }
            TouchEvent::Motion { x, y, .. } => {
                let (Some(pos), Some(finger)) = (self.denormalized(x, y), self.shell.panel.finger) else { return };
                if finger.region == Region::Content && self.page_input(page, PageInput::Motion { t_us, pos, panel_moved: finger.moved }) {
                    return;
                }
                let threshold = self.mm(self.recognizer.config.move_threshold_mm);
                let d = pos - finger.start;
                if finger.switching.is_some() || finger.region == Region::Header && !finger.moved && d.x.abs() > threshold && d.x.abs() > d.y.abs() {
                    self.shell.panel.finger = Some(PanelFinger { switching: Some(d.x), ..finger });
                    return;
                }
                if finger.moved || d.y.abs() > threshold {
                    self.shell.panel.finger = Some(PanelFinger { moved: true, ..finger });
                    let bottom = self.panel_home(kind).map_or(1.0, |r| (r.loc.y + r.size.h) as f64);
                    self.shell.panel.drag(kind, finger.from + d.y / bottom);
                }
            }
            TouchEvent::Up { .. } => {
                let Some(finger) = self.shell.panel.finger.take() else { return };
                if let Some(dx) = finger.switching {
                    self.shell.panel.swipe_tab(kind, dx);
                    return;
                }
                if finger.region == Region::Content && self.page_input(page, PageInput::Up { start: finger.start, panel_moved: finger.moved }) {
                    return;
                }
                if finger.moved {
                    let open = self.shell.panel.reveal(now) > 0.67;
                    self.shell.panel.settle(kind, open, now, omega);
                }
            }
            TouchEvent::Cancel => {
                self.shell.panel.finger = None;
                self.page_input(page, PageInput::Cancel);
            }
            TouchEvent::Frame => {}
        }
    }

    /// The wheel over a panel is the panel's, whether or not its page scrolls.
    pub fn panel_scroll(&mut self, pos: Point<f64, Logical>, delta: Point<f64, Logical>) -> bool {
        let Some(kind) = self.shell.panel.kind else { return false };
        let page = self.shell.panel.page_of(kind);
        if !self.panel_rect(kind).is_some_and(|r| r.to_f64().contains(pos)) {
            return false;
        }
        if self.page_rect(page).is_some_and(|r| r.to_f64().contains(pos)) && self.page_input(page, PageInput::Scroll { pos, delta }) {
            self.request_redraw();
        }
        true
    }

    /// A key goes to the page shown on this display before the app; true if the page took it.
    pub fn panel_key(&mut self, sym: Keysym, mods: ModifiersState) -> bool {
        self.shell.panel.page().is_some_and(|page| self.page_input(page, PageInput::Key { sym, mods }))
    }

    pub fn panel_elements<R>(&mut self, renderer: &mut R, scale: f64) -> Vec<ShellElement<R>>
    where
        R: Renderer + ImportAll + ImportMem,
        R::TextureId: Clone + Send + 'static,
    {
        let mut elements = Vec::new();
        let Some(kind) = self.shell.panel.kind else { return elements };
        let page = self.shell.panel.page_of(kind);
        let Some(panel) = self.panel_rect(kind) else { return elements };
        if let Some(rect) = self.page_rect(page) {
            elements.extend(self.page_elements(page, renderer, scale, rect));
        }
        elements.extend(self.paint.rounded(panel.size, RADIUS_LARGE, PANEL_BG, scale).element(renderer, panel.loc, scale, 1.0).map(ShellElement::Memory));
        elements
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_notifications_panel_hosts_one_tab_for_now() {
        let mut panel = Panel::default();
        assert_eq!(panel.page(), None);
        panel.settle(PanelKind::Notifications, true, Instant::now(), 20.0);
        assert_eq!(panel.page(), Some(PageId::Notifications));
        for dx in [-80.0, 80.0, -80.0] {
            panel.swipe_tab(PanelKind::Notifications, dx);
            assert_eq!(panel.tab, 0, "one tab: nowhere to go");
        }
        panel.tab = 5;
        assert_eq!(panel.page(), Some(PageId::Notifications), "a tab past the last is the last");
        panel.settle(PanelKind::ControlCenter, true, Instant::now(), 20.0);
        assert_eq!(panel.page(), Some(PageId::ControlCenter));
        panel.swipe_tab(PanelKind::ControlCenter, -80.0);
        assert_eq!(panel.tab, 5, "control center has no tabs");
    }

    #[test]
    fn with_one_tab_all_of_the_panel_is_content() {
        let rect = Rectangle::new((100, 40).into(), (500, 300).into());
        assert_eq!(PanelKind::Notifications.header_h(), 0);
        assert_eq!(region_at(rect, PanelKind::Notifications.header_h(), (300.0, 41.0).into()), Region::Content);
        assert_eq!(region_at(rect, TAB_H, (300.0, 41.0).into()), Region::Header);
        assert_eq!(region_at(rect, TAB_H, (300.0, 40.0 + TAB_H as f64).into()), Region::Content);
    }
}
