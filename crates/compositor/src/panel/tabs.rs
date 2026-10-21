//! The notifications panel's tabs: which there are, and their header.

use smithay::{
    backend::renderer::{ImportAll, ImportMem, Renderer},
    input::keyboard::{Keysym, ModifiersState},
    utils::{Logical, Point, Rectangle},
};
use subline_gesture::projected;
use subline_i18n::tr;

use super::{PageId, PanelKind, Region};
use crate::{theme::FONT, look::pal};
use crate::{providers::Providers, render::ShellElement, text::Paint};

/// A tab of the notifications panel.
pub(super) struct Tab {
    pub page: PageId,
    /// As the IPC state names it.
    pub name: &'static str,
    pub title: fn() -> String,
    /// The setting that turns it off; without one it is always there.
    pub flag: Option<&'static str>,
    /// Whether it has anything to show; without this it is there while its setting is on.
    pub present: Option<fn(&Providers) -> bool>,
}

/// The tabs in their order.
pub(super) static TABS: [Tab; 5] = [
    Tab { page: PageId::Notifications, name: "notifications", title: || tr!("panel-notifications"), flag: None, present: None },
    Tab { page: PageId::Calendar, name: "calendar", title: || tr!("panel-calendar"), flag: Some("panel.calendar_tab"), present: None },
    Tab { page: PageId::Monitor, name: "monitor", title: || tr!("panel-system"), flag: Some("panel.system_tab"), present: None },
    Tab { page: PageId::Media, name: "media", title: || tr!("panel-media"), flag: Some("panel.media_tab"), present: None },
    Tab { page: PageId::Tray, name: "tray", title: || tr!("panel-tray"), flag: Some("panel.tray_tab"), present: Some(|p| p.tray.any_shown()) },
];

impl PageId {
    pub(super) fn tab(self) -> Option<&'static Tab> {
        TABS.iter().find(|t| t.page == self)
    }
}

/// The pages a panel holds, in order. The notifications panel's other tabs can be turned off,
/// and some are there only while they have something to show.
pub(super) fn tabs(settings: &subline_config::Settings, providers: &Providers, kind: PanelKind) -> Vec<PageId> {
    match kind {
        PanelKind::ControlCenter => vec![PageId::ControlCenter],
        PanelKind::Clipboard => vec![PageId::Clipboard],
        PanelKind::Notifications => TABS.iter().filter(|t| t.flag.is_none_or(|f| settings.flag(f)) && t.present.is_none_or(|p| p(providers))).map(|t| t.page).collect(),
    }
}

/// The tab header's height, drawn only while there is more than one tab.
pub(super) const TAB_H: i32 = 44;
const TAB_PAD: i32 = 8;
/// How far past the first or last tab the pages give, in tabs.
const TAB_GIVE: f64 = 0.15;

pub(super) fn header_h(tabs: usize) -> i32 {
    if tabs > 1 { TAB_H } else { 0 }
}

/// The header lies along the panel's top; with one tab it has no height and all is content.
pub(super) fn region_at(panel: Rectangle<i32, Logical>, header_h: i32, pos: Point<f64, Logical>) -> Region {
    if pos.y < (panel.loc.y + header_h) as f64 { Region::Header } else { Region::Content }
}

/// The tabs' places in the header, side by side and equally wide.
pub(super) fn tab_cells(header: Rectangle<i32, Logical>, count: usize) -> Vec<Rectangle<i32, Logical>> {
    let n = count.max(1) as i32;
    let w = (header.size.w - 2 * TAB_PAD) / n;
    (0..n).map(|i| Rectangle::new((header.loc.x + TAB_PAD + i * w, header.loc.y + TAB_PAD).into(), (w, header.size.h - TAB_PAD).into())).collect()
}

/// The tab under `x` in the header.
pub(super) fn tab_at(header: Rectangle<i32, Logical>, count: usize, x: f64) -> usize {
    let w = (header.size.w - 2 * TAB_PAD) as f64 / count.max(1) as f64;
    (((x - (header.loc.x + TAB_PAD) as f64) / w).floor().max(0.0) as usize).min(count.saturating_sub(1))
}

/// Pulled past the first or the last tab, the pages give a little.
pub(super) fn banded(pos: f64, last: usize) -> f64 {
    crate::motion::banded(pos, 0.0, last as f64, TAB_GIVE)
}

/// The tab a swipe across the header comes to rest on: where it was let go, carried on by its
/// speed [tabs/s], and no further than the next tab from where it began.
pub(super) fn snap_tab(from: usize, pos: f64, velocity: f64, decel_s: f64, count: usize) -> usize {
    let aim = projected(pos, velocity, decel_s).round();
    let (lo, hi) = (from.saturating_sub(1) as f64, (from + 1).min(count.saturating_sub(1)) as f64);
    aim.clamp(lo, hi) as usize
}

/// Ctrl+Tab and Ctrl+Shift+Tab go round the tabs; Left and Right stop at the ends. The step, and
/// whether it goes round.
pub(super) fn tab_step(sym: Keysym, mods: ModifiersState) -> Option<(isize, bool)> {
    let other = mods.alt || mods.logo;
    match sym {
        Keysym::Tab | Keysym::ISO_Left_Tab if mods.ctrl && !other => Some((if mods.shift || sym == Keysym::ISO_Left_Tab { -1 } else { 1 }, true)),
        Keysym::Left | Keysym::Right if !(mods.ctrl || mods.shift || other) => Some((if sym == Keysym::Left { -1 } else { 1 }, false)),
        _ => None,
    }
}

/// `step` along from `index` of `count`.
pub(super) fn stepped(index: usize, step: isize, wraps: bool, count: usize) -> usize {
    let n = count.max(1) as isize;
    let to = index as isize + step;
    if wraps { to.rem_euclid(n) as usize } else { to.clamp(0, n - 1) as usize }
}

/// The tabs' names, and behind them a mark that goes where the tabs stand.
pub(super) fn tab_header_elements<R>(paint: &mut Paint, renderer: &mut R, scale: f64, panel: Rectangle<i32, Logical>, tabs: &[PageId], pos: f64) -> Vec<ShellElement<R>>
where
    R: Renderer + ImportAll + ImportMem,
    R::TextureId: Clone + Send + 'static,
{
    let mut elements = Vec::new();
    let header = Rectangle::new(panel.loc, (panel.size.w, TAB_H).into());
    let cells = tab_cells(header, tabs.len());
    let near = (pos.round().max(0.0) as usize).min(tabs.len() - 1);
    for (cell, page) in cells.iter().zip(tabs) {
        let color = if *page == tabs[near] { pal().white } else { pal().dim_cool };
        elements.extend(crate::draw::centered(paint, renderer, &page.title(), FONT, color, *cell, scale, 1.0));
    }
    let first = cells[0];
    let x = first.loc.x + (pos * first.size.w as f64).round() as i32;
    let mark = Rectangle::<i32, Logical>::new((x + 2, first.loc.y).into(), (first.size.w - 4, first.size.h).into());
    if crate::parts::outlined() {
        elements.extend(crate::parts::edged(paint, renderer, mark, mark.size.h / 2, pal().panel_bg, pal().lit, scale, 1.0));
    } else {
        elements.extend(paint.rounded(mark.size, crate::parts::radius(mark.size.h / 2), pal().accent, scale).shell(renderer, mark.loc, scale, 1.0));
    }
    elements
}


#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_tab_s_flag_is_a_setting() {
        assert_eq!(TABS[0].page, PageId::Notifications, "the first is always there");
        assert!(TABS[0].flag.is_none());
        for tab in &TABS {
            assert!(tab.flag.is_none_or(|f| subline_config::Knob::get(f).is_some()), "{}", tab.name);
            assert_eq!(tab.page.tab().map(|t| t.name), Some(tab.name));
        }
        assert!(PageId::ControlCenter.tab().is_none());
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
