//! Where a panel lies: its plate, the tab column on it, and the today column beside that.

use smithay::utils::{Logical, Point, Rectangle};

use super::tabs::{header_h, tabs};
use super::{PageId, PageKit, Panel, PanelKind};
use crate::{motion::Reveal, surfaces::Cx, text::Paint};

/// A panel's parts as drawn now.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct Rects {
    /// The plate: its outline and background.
    pub panel: Rectangle<i32, Logical>,
    /// The strip, the tab header and the pages.
    pub column: Rectangle<i32, Logical>,
    /// The today column, on the notifications panel while it is wide.
    pub today: Option<Rectangle<i32, Logical>>,
}

impl Panel {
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

    pub(super) fn rects(
        &mut self,
        kind: PanelKind,
        cx: &Cx,
        kit: &mut PageKit,
        paint: &mut Paint,
    ) -> Option<Rects> {
        if !self.shown(kind) {
            return None;
        }
        let mut rect = self.home(kind, cx, kit, paint);
        let reveal = self.reveal(cx.frame);
        let shown = Reveal::past_open(reveal, crate::theme::PANEL_GIVE);
        rect.loc.y -= ((1.0 - shown) * (rect.loc.y + rect.size.h) as f64).round() as i32;
        Some(Rects {
            panel: rect,
            column: rect,
            today: None,
        })
    }

    /// The plate, while `kind` is shown.
    pub fn panel_rect(
        &mut self,
        kind: PanelKind,
        cx: &Cx,
        kit: &mut PageKit,
        paint: &mut Paint,
    ) -> Option<Rectangle<i32, Logical>> {
        self.rects(kind, cx, kit, paint).map(|r| r.panel)
    }

    /// The tab column: the strip, the tab header and the page.
    pub(super) fn column_rect(
        &mut self,
        kind: PanelKind,
        cx: &Cx,
        kit: &mut PageKit,
        paint: &mut Paint,
    ) -> Option<Rectangle<i32, Logical>> {
        self.rects(kind, cx, kit, paint).map(|r| r.column)
    }

    /// The tab column below its tab header.
    pub(super) fn content_rect(
        &mut self,
        kind: PanelKind,
        cx: &Cx,
        kit: &mut PageKit,
        paint: &mut Paint,
    ) -> Option<Rectangle<i32, Logical>> {
        let mut rect = self.column_rect(kind, cx, kit, paint)?;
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
        y / self.home_bottom(kind, cx, kit, paint)
    }

    /// How far down the panel rests when fully out, for a finger moving it.
    pub(super) fn home_bottom(
        &mut self,
        kind: PanelKind,
        cx: &Cx,
        kit: &mut PageKit,
        paint: &mut Paint,
    ) -> f64 {
        let home = self.home(kind, cx, kit, paint);
        (home.loc.y + home.size.h) as f64
    }
}

/// `rect` below its top `h`.
pub(super) fn below(rect: Rectangle<i32, Logical>, h: i32) -> Rectangle<i32, Logical> {
    Rectangle::new(
        rect.loc + Point::from((0, h)),
        (rect.size.w, rect.size.h - h).into(),
    )
}
