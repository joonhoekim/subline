//! The notifications panel's tabs: which there are, and their header.

use std::time::Instant;

use smithay::{
    input::keyboard::{Keysym, ModifiersState},
    utils::{Logical, Point, Rectangle},
};
use subline_gesture::projected;
use subline_i18n::tr;

use super::{PageId, PageKit, Panel, PanelKind, Region};
use crate::theme::{SPACE_L, SPACE_M, SPACE_S};
use crate::{look::pal, theme::FONT};
use crate::{
    motion::Scroller, providers::Providers, render::ShellElement, surfaces::Cx, text::Paint,
};

/// A tab of the notifications panel.
pub(super) struct Tab {
    pub page: PageId,
    pub title: fn() -> String,
    /// The setting that turns it off; without one it is always there.
    pub flag: Option<&'static str>,
    /// Whether it has anything to show; without this it is there while its setting is on.
    pub present: Option<fn(&Providers) -> bool>,
}

/// The tabs in their order.
#[rustfmt::skip]
pub(super) static TABS: [Tab; 7] = [
    Tab { page: PageId::Notifications, title: || tr!("panel-notifications"), flag: None, present: None },
    Tab { page: PageId::Calendar, title: || tr!("panel-calendar"), flag: Some("panel.calendar_tab"), present: None },
    Tab { page: PageId::Timer, title: || tr!("panel-timer"), flag: Some("panel.timer_tab"), present: None },
    Tab { page: PageId::Monitor, title: || tr!("panel-system"), flag: Some("panel.system_tab"), present: None },
    Tab { page: PageId::Media, title: || tr!("panel-media"), flag: Some("panel.media_tab"), present: None },
    Tab { page: PageId::Files, title: || tr!("panel-files"), flag: Some("panel.files_tab"), present: None },
    Tab { page: PageId::Tray, title: || tr!("panel-tray"), flag: Some("panel.tray_tab"), present: Some(|p| p.tray.any_shown()) },
];

impl PageId {
    pub(super) fn tab(self) -> Option<&'static Tab> {
        TABS.iter().find(|t| t.page == self)
    }
}

/// The pages a panel holds, in order. The notifications panel's other tabs can be turned off,
/// and some are there only while they have something to show.
pub(super) fn tabs(
    settings: &subline_config::Settings,
    providers: &Providers,
    kind: PanelKind,
) -> Vec<PageId> {
    match kind {
        PanelKind::ControlCenter => vec![PageId::ControlCenter],
        PanelKind::Clipboard => vec![PageId::Clipboard],
        PanelKind::Notifications => TABS
            .iter()
            .filter(|t| {
                t.flag.is_none_or(|f| settings.flag(f)) && t.present.is_none_or(|p| p(providers))
            })
            .map(|t| t.page)
            .collect(),
    }
}

/// The tab header's height, drawn only while there is more than one tab.
pub(super) const TAB_H: i32 = 44;
/// How far past the first or last tab the pages give, in tabs.
const TAB_GIVE: f64 = 0.15;

pub(super) fn header_h(tabs: usize) -> i32 {
    if tabs > 1 { TAB_H } else { 0 }
}

/// The strip of what is under way lies along the panel's top, the header under it; with one tab
/// the header has no height and all under the strip is content.
pub(super) fn region_at(
    panel: Rectangle<i32, Logical>,
    strip_h: i32,
    header_h: i32,
    pos: Point<f64, Logical>,
) -> Region {
    if pos.y < (panel.loc.y + strip_h) as f64 {
        Region::Strip
    } else if pos.y < (panel.loc.y + strip_h + header_h) as f64 {
        Region::Header
    } else {
        Region::Content
    }
}

/// The tab header as laid out: each tab's cell, where the names show, and how far they scroll.
pub(super) struct Header {
    pub cells: Vec<Rectangle<i32, Logical>>,
    /// The header within its pads; names past it are cut off.
    pub view: Rectangle<i32, Logical>,
    /// How far the names scroll: 0 while they fit.
    pub max: f64,
}

impl Header {
    /// The tab under `x`, taken within the part in sight: the pads beside it are the tabs at
    /// its ends, not ones scrolled away.
    pub fn tab_at(&self, x: f64) -> usize {
        let (lo, hi) = (self.view.loc.x, self.view.loc.x + self.view.size.w - 1);
        tab_at(&self.cells, x.clamp(lo as f64, hi as f64))
    }

    /// The part of tab `i` in sight, if any.
    pub fn seen(&self, i: usize) -> Option<Rectangle<i32, Logical>> {
        self.cells
            .get(i)
            .and_then(|c| c.intersection(self.view))
            .filter(|c| c.size.w > 0)
    }
}

/// Over this much at either end the names fade where more of them goes on past it.
const FADE: i32 = 2 * SPACE_L;

/// What each tab's name needs.
fn needs(paint: &mut Paint, tabs: &[PageId]) -> Vec<i32> {
    tabs.iter()
        .map(|p| paint.width(&p.title(), FONT) + 2 * SPACE_M)
        .collect()
}

/// The tabs' places in the header at the top of `column`, scrolled by `scroll` where their
/// names do not fit.
pub(super) fn header(
    paint: &mut Paint,
    column: Rectangle<i32, Logical>,
    tabs: &[PageId],
    scroll: f64,
) -> Header {
    lay_header(
        Rectangle::new(column.loc, (column.size.w, TAB_H).into()),
        &needs(paint, tabs),
        scroll,
    )
}

/// Side by side as `tab_cells` has them while the names fit; else each as wide as its name
/// needs, in a row that scrolls.
fn lay_header(header: Rectangle<i32, Logical>, needs: &[i32], scroll: f64) -> Header {
    let view = Rectangle::new(
        (header.loc.x + SPACE_S, header.loc.y + SPACE_S).into(),
        (header.size.w - 2 * SPACE_S, header.size.h - SPACE_S).into(),
    );
    let max = (needs.iter().sum::<i32>() - view.size.w).max(0) as f64;
    if max <= 0.0 {
        return Header {
            cells: tab_cells(header, needs),
            view,
            max,
        };
    }
    let mut x = view.loc.x - scroll.clamp(0.0, max).round() as i32;
    let cells = needs
        .iter()
        .map(|w| {
            x += w;
            Rectangle::new((x - w, view.loc.y).into(), (*w, view.size.h).into())
        })
        .collect();
    Header { cells, view, max }
}

/// Where the header scrolls to with tab `index` in sight, moving as little as it may: clear of
/// the fading ends where it can be. `lo..=hi` of the scroll.
fn in_sight(needs: &[i32], index: usize, room: i32) -> (f64, f64) {
    let start: i32 = needs[..index.min(needs.len())].iter().sum();
    let end = start + needs.get(index).copied().unwrap_or(0);
    ((end + FADE - room) as f64, (start - FADE) as f64)
}

impl Panel {
    /// The header keeps the tab chosen in sight; with names that fit it does not scroll.
    pub(super) fn header_tick(
        &mut self,
        cx: &Cx,
        kit: &mut PageKit,
        paint: &mut Paint,
        now: Instant,
    ) {
        let tabs = tabs(cx.settings, kit.providers, PanelKind::Notifications);
        let Some(column) = self.column_rect(PanelKind::Notifications, cx, kit, paint) else {
            return;
        };
        let needs = needs(paint, &tabs);
        let laid = lay_header(
            Rectangle::new(column.loc, (column.size.w, TAB_H).into()),
            &needs,
            0.0,
        );
        if tabs.len() < 2 || laid.max <= 0.0 {
            self.header = Scroller::default();
            return;
        }
        let index = tabs.iter().position(|t| *t == self.tab).unwrap_or(0);
        let (lo, hi) = in_sight(&needs, index, laid.view.size.w);
        self.header
            .within(0.0, laid.max)
            .show(lo, hi, now, cx.config.spring_omega);
        self.header.slide.settled(now, crate::motion::SETTLED_PX);
    }

    pub(super) fn header_scroll(&self, now: Instant) -> f64 {
        self.header.value(now)
    }

    pub(super) fn header_moving(&self) -> bool {
        self.header.slide.motion.is_moving()
    }
}

/// The tabs' places in the header, side by side: equally wide, but a tab whose name `needs`
/// more is as wide as that and the others share what is left.
fn tab_cells(header: Rectangle<i32, Logical>, needs: &[i32]) -> Vec<Rectangle<i32, Logical>> {
    let room = header.size.w - 2 * SPACE_S;
    let mut wide = vec![false; needs.len()];
    let share = loop {
        let rest = wide.iter().filter(|w| !**w).count() as i32;
        let left = room
            - needs
                .iter()
                .zip(&wide)
                .filter(|(_, w)| **w)
                .map(|(n, _)| n)
                .sum::<i32>();
        let share = left / rest.max(1);
        let mut grew = false;
        for (need, wide) in needs.iter().zip(&mut wide) {
            if !*wide && *need > share {
                (*wide, grew) = (true, true);
            }
        }
        if !grew {
            break share;
        }
    };
    let mut x = header.loc.x + SPACE_S;
    needs
        .iter()
        .zip(&wide)
        .map(|(need, wide)| {
            let w = if *wide { *need } else { share };
            x += w;
            Rectangle::new(
                (x - w, header.loc.y + SPACE_S).into(),
                (w, header.size.h - SPACE_S).into(),
            )
        })
        .collect()
}

/// The tab under `x` in the header; the pads are the ends'.
pub(super) fn tab_at(cells: &[Rectangle<i32, Logical>], x: f64) -> usize {
    cells.iter().rposition(|c| x >= c.loc.x as f64).unwrap_or(0)
}

/// Where the mark stands at `pos`, between the tabs it is between and past the ends as far.
fn mark_at(cells: &[Rectangle<i32, Logical>], pos: f64) -> (i32, i32) {
    let Some(last) = cells.len().checked_sub(2) else {
        return (cells[0].loc.x, cells[0].size.w);
    };
    let a = (pos.floor().max(0.0) as usize).min(last);
    let (from, to) = (cells[a], cells[a + 1]);
    let t = pos - a as f64;
    let x = from.loc.x as f64 + t * (to.loc.x - from.loc.x) as f64;
    let w = from.size.w as f64 + t.clamp(0.0, 1.0) * (to.size.w - from.size.w) as f64;
    (x.round() as i32, w.round() as i32)
}

/// Pulled past the first or the last tab, the pages give a little.
pub(super) fn banded(pos: f64, last: usize) -> f64 {
    crate::motion::banded(pos, 0.0, last as f64, TAB_GIVE)
}

/// The tab a swipe across the header comes to rest on: where it was let go, carried on by its
/// speed [tabs/s], and no further than the next tab from where it began.
pub(super) fn snap_tab(from: usize, pos: f64, velocity: f64, decel_s: f64, count: usize) -> usize {
    let aim = projected(pos, velocity, decel_s).round();
    let (lo, hi) = (
        from.saturating_sub(1) as f64,
        (from + 1).min(count.saturating_sub(1)) as f64,
    );
    aim.clamp(lo, hi) as usize
}

/// Ctrl+Tab and Ctrl+Shift+Tab go round the tabs; Left and Right stop at the ends. The step, and
/// whether it goes round.
pub(super) fn tab_step(sym: Keysym, mods: ModifiersState) -> Option<(isize, bool)> {
    let other = mods.alt || mods.logo;
    match sym {
        Keysym::Tab | Keysym::ISO_Left_Tab if mods.ctrl && !other => Some((
            if mods.shift || sym == Keysym::ISO_Left_Tab {
                -1
            } else {
                1
            },
            true,
        )),
        Keysym::Left | Keysym::Right if !(mods.ctrl || mods.shift || other) => {
            Some((if sym == Keysym::Left { -1 } else { 1 }, false))
        }
        _ => None,
    }
}

/// `step` along from `index` of `count`.
pub(super) fn stepped(index: usize, step: isize, wraps: bool, count: usize) -> usize {
    let n = count.max(1) as isize;
    let to = index as isize + step;
    if wraps {
        to.rem_euclid(n) as usize
    } else {
        to.clamp(0, n - 1) as usize
    }
}

/// The tabs' names, and behind them a mark that goes where the tabs stand. Scrolled, the
/// names are cut off at the header's pads and fade toward an end that more of them lie past.
pub(super) fn tab_header_elements<R>(
    paint: &mut Paint,
    renderer: &mut R,
    scale: f64,
    column: Rectangle<i32, Logical>,
    tabs: &[PageId],
    pos: f64,
    scroll: f64,
) -> Vec<ShellElement<R>>
where
    R: crate::bake::Bake,
{
    let mut elements = Vec::new();
    let header = header(paint, column, tabs, scroll);
    let cells = &header.cells;
    let near = (pos.round().max(0.0) as usize).min(tabs.len() - 1);
    let bands = fade_bands(&header, scroll);
    for (cell, page) in cells.iter().zip(tabs) {
        let color = if *page == tabs[near] {
            pal().white
        } else {
            pal().dim_cool
        };
        let label = paint.label(&page.title(), FONT, color, scale);
        let loc = label.centered_in(*cell);
        if header.max <= 0.0 {
            elements.extend(label.shell(renderer, loc, scale, 1.0));
            continue;
        }
        let drawn = Rectangle::new(loc, label.size);
        for (band, alpha) in bands.iter().filter(|(b, _)| b.overlaps(drawn)) {
            let piece = label.shell(renderer, loc, scale, *alpha);
            elements.extend(crate::draw::cropped(
                piece.into_iter().collect(),
                band.to_physical_precise_round(scale),
                scale,
            ));
        }
    }
    let (x, w) = mark_at(cells, pos);
    let mark = Rectangle::<i32, Logical>::new(
        (x + 2, cells[0].loc.y).into(),
        (w - 4, cells[0].size.h).into(),
    );
    let mut marks = Vec::new();
    if crate::parts::outlined() {
        marks.extend(crate::parts::edged(
            paint,
            renderer,
            mark,
            mark.size.h / 2,
            pal().panel_bg,
            pal().lit,
            scale,
            1.0,
        ));
    } else {
        marks.extend(
            paint
                .rounded(
                    mark.size,
                    crate::parts::radius(mark.size.h / 2),
                    pal().accent,
                    scale,
                )
                .shell(renderer, mark.loc, scale, 1.0),
        );
    }
    if header.max > 0.0 {
        marks = crate::draw::cropped(marks, header.view.to_physical_precise_round(scale), scale);
    }
    elements.extend(marks);
    elements
}

/// Steps of a fading end.
const FADE_STEPS: i32 = 8;

/// The header's view in strips and how opaque each draws the names: whole in the middle,
/// fading in steps toward an end that more names lie past.
fn fade_bands(header: &Header, scroll: f64) -> Vec<(Rectangle<i32, Logical>, f32)> {
    let view = header.view;
    let (left, right) = (scroll > 0.5, scroll < header.max - 0.5);
    let step = FADE / FADE_STEPS;
    let strip = |x: i32, w: i32| Rectangle::new((x, view.loc.y).into(), (w, view.size.h).into());
    let from = view.loc.x + if left { FADE } else { 0 };
    let to = view.loc.x + view.size.w - if right { FADE } else { 0 };
    let mut bands = vec![(strip(from, to - from), 1.0)];
    for i in 0..FADE_STEPS {
        let alpha = (i as f32 + 0.5) / FADE_STEPS as f32;
        if left {
            bands.push((strip(view.loc.x + i * step, step), alpha));
        }
        if right {
            bands.push((strip(to + FADE - (i + 1) * step, step), alpha));
        }
    }
    bands
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_tab_s_flag_is_a_setting() {
        assert_eq!(
            TABS[0].page,
            PageId::Notifications,
            "the first is always there"
        );
        assert!(TABS[0].flag.is_none());
        for tab in &TABS {
            assert!(
                tab.flag
                    .is_none_or(|f| subline_config::Knob::get(f).is_some()),
                "{}",
                tab.page.name()
            );
            assert!(std::ptr::eq(tab.page.tab().unwrap(), tab), "one tab a page");
        }
        assert!(PageId::ControlCenter.tab().is_none());
    }

    #[test]
    fn with_one_tab_all_of_the_panel_is_content() {
        let rect = Rectangle::new((100, 40).into(), (500, 300).into());
        assert_eq!(header_h(1), 0);
        assert_eq!(
            region_at(rect, 0, header_h(1), (300.0, 41.0).into()),
            Region::Content
        );
        assert_eq!(
            region_at(rect, 0, header_h(3), (300.0, 41.0).into()),
            Region::Header
        );
        assert_eq!(
            region_at(rect, 0, header_h(3), (300.0, 40.0 + TAB_H as f64).into()),
            Region::Content
        );
        assert_eq!(
            region_at(rect, 60, header_h(3), (300.0, 99.0).into()),
            Region::Strip,
            "the strip is over the header"
        );
        assert_eq!(
            region_at(rect, 60, header_h(3), (300.0, 100.0).into()),
            Region::Header
        );
    }

    #[test]
    fn tabs_share_the_header() {
        let header = Rectangle::new((100, 40).into(), (508, TAB_H).into());
        let cells = tab_cells(header, &[60, 164, 100]);
        assert_eq!(
            cells.iter().map(|c| c.loc.x).collect::<Vec<_>>(),
            [108, 272, 436]
        );
        assert!(
            cells.iter().all(|c| c.size.w == 164),
            "names that fit: alike"
        );
        assert_eq!(tab_at(&cells, 100.0), 0, "the pad is the first's");
        assert_eq!(tab_at(&cells, 300.0), 1);
        assert_eq!(tab_at(&cells, 607.0), 2);
        assert_eq!(mark_at(&cells, 0.5), (190, 164));
    }

    #[test]
    fn a_name_too_long_widens_its_tab_and_the_others_share_the_rest() {
        let header = Rectangle::new((0, 0).into(), (496, TAB_H).into());
        let cells = tab_cells(header, &[130, 60, 80, 60, 50]);
        assert_eq!(
            cells.iter().map(|c| c.size.w).collect::<Vec<_>>(),
            [130, 87, 87, 87, 87]
        );
        assert_eq!(
            cells.iter().map(|c| c.loc.x).collect::<Vec<_>>(),
            [8, 138, 225, 312, 399]
        );
        assert_eq!(tab_at(&cells, 137.0), 0);
        assert_eq!(tab_at(&cells, 138.0), 1);
        assert_eq!(mark_at(&cells, 0.0), (8, 130));
        assert_eq!(
            mark_at(&cells, 0.5),
            (73, 109),
            "between two, it goes from one's place and size to the other's"
        );
        assert_eq!(mark_at(&cells, 4.0), (399, 87));
        assert!(
            mark_at(&cells, -0.1).0 < 8 && mark_at(&cells, 4.1).0 > 399,
            "pulled past the ends it goes on"
        );
        let cells = tab_cells(header, &[100, 100, 90, 60, 60]);
        assert_eq!(
            cells.iter().map(|c| c.size.w).collect::<Vec<_>>(),
            [100, 100, 93, 93, 93],
            "two too long"
        );
    }

    #[test]
    fn names_that_do_not_fit_scroll_at_their_own_widths() {
        let header = Rectangle::new((0, 0).into(), (316, TAB_H).into());
        let needs = [120, 80, 100, 90];
        let fits = lay_header(header, &needs[..2], 0.0);
        assert_eq!(fits.max, 0.0);
        assert_eq!(fits.cells[0].size.w, 150, "fitting, they share the header");
        let row = lay_header(header, &needs, 0.0);
        assert_eq!(row.max, 90.0, "390 of names in 300");
        assert_eq!(
            row.cells
                .iter()
                .map(|c| (c.loc.x, c.size.w))
                .collect::<Vec<_>>(),
            [(8, 120), (128, 80), (208, 100), (308, 90)]
        );
        assert!(row.seen(3).is_none(), "the last is out of sight");
        let end = lay_header(header, &needs, 90.0);
        assert_eq!(end.cells[3].loc.x + 90, 308, "the last ends at the pad");
        assert_eq!(end.seen(0).map(|c| (c.loc.x, c.size.w)), Some((8, 30)));
        assert_eq!(lay_header(header, &needs, 500.0).cells[0].loc.x, -82);
        assert_eq!(
            end.tab_at(2.0),
            0,
            "the pad: the first, cut off but in sight"
        );
        let mid = lay_header(header, &needs, 45.0);
        assert_eq!(
            mid.tab_at(315.0),
            3,
            "the pad on the right: the last in sight"
        );
        assert_eq!(mid.tab_at(150.0), 1);
    }

    #[test]
    fn the_header_moves_as_little_as_shows_the_tab() {
        let needs = [120, 80, 100, 90];
        let (lo, hi) = in_sight(&needs, 2, 300);
        assert_eq!((lo, hi), (32.0, 168.0));
        let mut scroll = Scroller::default();
        let now = Instant::now();
        scroll.within(0.0, 90.0).show(lo, hi, now, 20.0);
        assert_eq!(scroll.slide.target, 32.0, "from the start, only so far");
        scroll.slide = crate::motion::Slide::at(90.0);
        scroll.show(lo, hi, now, 20.0);
        assert_eq!(scroll.slide.target, 90.0, "in sight already: it stays");
        let (lo, hi) = in_sight(&needs, 0, 300);
        scroll.show(lo, hi, now, 20.0);
        assert_eq!(scroll.slide.target, 0.0);
    }

    #[test]
    fn a_scrolled_header_fades_only_toward_more() {
        let header = Rectangle::new((0, 0).into(), (316, TAB_H).into());
        let row = lay_header(header, &[120, 80, 100, 90], 0.0);
        let bands = fade_bands(&row, 0.0);
        assert_eq!(
            bands[0],
            (Rectangle::new((8, 8).into(), (268, 36).into()), 1.0)
        );
        assert!(bands[1..].iter().all(|(b, a)| b.loc.x >= 276 && *a < 1.0));
        let both = fade_bands(&row, 40.0);
        assert_eq!(both[0].0.loc.x, 8 + FADE);
        assert_eq!(both.len(), 1 + 2 * FADE_STEPS as usize);
        let covered: i32 = both.iter().map(|(b, _)| b.size.w).sum();
        assert_eq!(covered, 300, "the strips cover the view once");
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
        assert!(
            banded(-1.0, 2) > -TAB_GIVE && banded(-1.0, 2) < 0.0,
            "past the first it gives a little"
        );
        assert!(banded(3.0, 2) < 2.0 + TAB_GIVE);
    }

    #[test]
    fn keys_step_through_the_tabs() {
        let none = ModifiersState::default();
        let ctrl = ModifiersState { ctrl: true, ..none };
        let ctrl_shift = ModifiersState {
            shift: true,
            ..ctrl
        };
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
