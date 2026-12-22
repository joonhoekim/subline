use std::{rc::Rc, time::Instant};

use smithay::utils::{Logical, Point, Rectangle, Size};
use subline_i18n::tr;

use super::{Chosen, Note, Notes, groups};
use crate::look::{Role, role};
use crate::theme::{ROW, SPACE_L, SPACE_M, SPACE_S, SPACE_XS};
use crate::{
    look::pal,
    theme::{FONT, FONT_BODY, FONT_LABEL, RADIUS},
};
use crate::{
    panel::PageKit,
    render::ShellElement,
    state::Subline,
    surfaces::{Cx, Draw, Here},
    text::{Block, Paint},
};

pub const NOTE_W: i32 = 480;
pub(super) const ICON: i32 = 36;
pub(super) const SUMMARY_FONT: f32 = 18.0;
pub(super) const ACTION_H: i32 = 36;
pub(super) const BANNER_LINES: usize = 3;
pub(super) const PANEL_LINES: usize = 8;
pub const LIST_PAD: i32 = SPACE_M;
pub(super) const LIST_HEADER: i32 = 36;
pub(super) const EMPTY_H: i32 = 96;
/// A stacked group shows this much of each of up to two cards under its top one.
pub(super) const PEEK: i32 = 10;
pub(super) const GROUP_HEADER: i32 = 30;
pub(super) const COUNT_H: i32 = 20;
/// The app's icon in the row of a window waiting for attention.
pub(super) const ROW_ICON: i32 = 24;
/// The arrows' choice, around what it chose.
const CHOSEN_RING: i32 = 3;

pub(super) struct CardLayout {
    pub(super) size: Size<i32, Logical>,
    pub(super) header: Point<i32, Logical>,
    pub(super) summary: Option<(Point<i32, Logical>, Block)>,
    pub(super) body: Option<(Point<i32, Logical>, Block)>,
    pub(super) actions: Vec<(Rectangle<i32, Logical>, String, String)>,
}

pub(super) struct PanelLayout {
    pub(super) size: Size<i32, Logical>,
    pub(super) scroll_max: f64,
    pub(super) list: Rectangle<i32, Logical>,
    pub(super) cards: Vec<PanelCard>,
    /// Index and y of cards behind a stack, for sliding from their old positions.
    pub(super) hidden: Vec<(usize, i32)>,
    /// The row over each opened group: its key, its newest card, and how far it is open.
    pub(super) folds: Vec<(String, usize, Rectangle<i32, Logical>, f64)>,
    /// The windows waiting for attention, above the notifications, which start this far down.
    pub(super) rows: Vec<Rectangle<i32, Logical>>,
    pub(super) top: i32,
}

/// What the arrows go through: the strip of what is under way, the attention rows, then the
/// cards a finger can take.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Pick {
    Strip(crate::panel::Spot),
    Row(usize),
    /// Its place in the layout's cards.
    Card(usize),
}

impl PanelLayout {
    pub(super) fn picks(&self) -> Vec<Pick> {
        let rows = (0..self.rows.len()).map(Pick::Row);
        rows.chain(
            self.cards
                .iter()
                .enumerate()
                .filter(|(_, c)| c.hit.is_some())
                .map(|(i, _)| Pick::Card(i)),
        )
        .collect()
    }

    /// Where card `i` takes a finger.
    pub(super) fn card_rect(&self, i: usize) -> Rectangle<i32, Logical> {
        self.cards[i]
            .hit
            .unwrap_or(Rectangle::new(self.cards[i].at, self.cards[i].layout.size))
    }
}

pub(super) struct PanelCard {
    pub(super) index: usize,
    pub(super) at: Point<i32, Logical>,
    pub(super) layout: CardLayout,
    pub(super) alpha: f32,
    /// A stacked group takes a finger by its top card and the edges under it only.
    pub(super) hit: Option<Rectangle<i32, Logical>>,
    pub(super) stack: Option<Stack>,
}

pub(super) struct Stack {
    pub(super) key: String,
    pub(super) under: usize,
    pub(super) open: f64,
    pub(super) stacked: bool,
}

impl Stack {
    pub(super) fn peeks(&self) -> i32 {
        self.under.min(2) as i32
    }
}

pub(super) fn ago(since: Instant, now: Instant) -> String {
    match now.saturating_duration_since(since).as_secs() / 60 {
        0 => tr!("notify-now"),
        m @ 1..60 => tr!("notify-minutes-ago", m = m),
        m => tr!("notify-hours-ago", h = m / 60),
    }
}

/// The height of a card's first line, the app and when, at the text size.
pub(super) fn header_h(paint: &mut Paint) -> i32 {
    paint
        .measure(
            "Ag",
            FONT_LABEL,
            Block {
                width: 0,
                lines: 1,
                bold: false,
            },
        )
        .h
}

pub(super) fn card_layout(note: &Note, paint: &mut Paint, width: i32, lines: usize) -> CardLayout {
    let text_x = SPACE_L + ICON + SPACE_M;
    let text_w = width - text_x - SPACE_L;
    let mut y = SPACE_L;
    let header = Point::from((text_x, y));
    y += header_h(paint);
    let mut place = |text: &str, size: f32, block: Block, y: &mut i32| {
        (!text.is_empty()).then(|| {
            *y += SPACE_XS;
            let at = Point::from((text_x, *y));
            *y += paint.measure(text, size, block).h;
            (at, block)
        })
    };
    let summary = place(
        &note.summary,
        SUMMARY_FONT,
        Block {
            width: text_w,
            lines: 2,
            bold: true,
        },
        &mut y,
    );
    let body = place(
        &note.body,
        FONT_BODY,
        Block {
            width: text_w,
            lines,
            bold: false,
        },
        &mut y,
    );
    let count = note.buttons().count();
    let mut actions = Vec::with_capacity(count);
    if count > 0 {
        y += SPACE_S + SPACE_XS;
        let n = count as i32;
        let w = (text_w - (n - 1) * SPACE_S) / n;
        for (i, (key, label)) in note.buttons().cloned().enumerate() {
            let rect = Rectangle::new(
                (text_x + i as i32 * (w + SPACE_S), y).into(),
                (w, ACTION_H).into(),
            );
            actions.push((rect, key, label));
        }
        y += ACTION_H;
    }
    let h = (y + SPACE_L).max(2 * SPACE_L + ICON);
    CardLayout {
        size: (width, h).into(),
        header,
        summary,
        body,
        actions,
    }
}

#[allow(clippy::too_many_arguments)]
pub(super) fn card_elements<R>(
    note: &mut Note,
    stamps: bool,
    draw: &mut Draw<R>,
    now: Instant,
    loc: Point<i32, Logical>,
    layout: &CardLayout,
    bg: [u8; 4],
    alpha: f32,
) -> Vec<ShellElement<R>>
where
    R: crate::bake::Bake,
{
    let Draw {
        renderer,
        paint,
        icons,
        scale,
    } = draw;
    let (renderer, scale) = (&mut **renderer, *scale);
    let app = if note.app.is_empty() {
        tr!("notify-unknown-app")
    } else {
        note.app.clone()
    };
    let when = if stamps {
        subline_desktop::time::stamp_at(note.came)
    } else {
        ago(note.arrived, now)
    };
    let header = if crate::parts::outlined() {
        format!("{} · {when}", app.to_uppercase())
    } else {
        format!("{app} · {when}")
    };
    let (summary, body, icon_name, desktop) = (
        note.summary.clone(),
        note.body.clone(),
        note.icon.clone(),
        note.desktop.clone(),
    );
    let mut elements = Vec::new();
    let text = |paint: &mut crate::text::Paint,
                renderer: &mut R,
                s: &str,
                size: f32,
                color,
                at: Point<i32, Logical>,
                block: Option<Block>| {
        let label = match block {
            Some(block) => paint.block(s, size, color, scale, block),
            None => paint.label(s, size, color, scale),
        };
        label.shell(renderer, loc + at, scale, alpha)
    };
    elements.extend(text(
        paint,
        renderer,
        &header,
        FONT_LABEL,
        pal().dim_cool,
        layout.header,
        None,
    ));
    if let Some((at, block)) = layout.summary {
        elements.extend(text(
            paint,
            renderer,
            &summary,
            SUMMARY_FONT,
            pal().white,
            at,
            Some(block),
        ));
    }
    if let Some((at, block)) = layout.body {
        elements.extend(text(
            paint,
            renderer,
            &body,
            FONT_BODY,
            pal().white,
            at,
            Some(block),
        ));
    }
    for (rect, _, label) in &layout.actions {
        elements.extend(crate::draw::centered(
            paint,
            renderer,
            label,
            FONT_BODY,
            pal().white,
            Rectangle::new(loc + rect.loc, rect.size),
            scale,
            alpha,
        ));
    }
    for (rect, _, _) in &layout.actions {
        let fill = if crate::parts::outlined() {
            pal().panel_bg
        } else {
            role(Role::NotesAction)
        };
        elements.extend(crate::parts::card(
            paint,
            renderer,
            Rectangle::new(loc + rect.loc, rect.size),
            ACTION_H / 2,
            fill,
            scale,
            alpha,
        ));
    }
    let icon_rect =
        Rectangle::<i32, Logical>::new(loc + Point::from((SPACE_L, SPACE_L)), (ICON, ICON).into());
    let px = (ICON as f64 * scale).round() as u32;
    let icon = match (note.image.as_mut(), icon_name, desktop) {
        (Some(image), _, _) => {
            let icon = image.at(px);
            let (w, h) = icon.pixels();
            let size = Size::from((
                (w as f64 / scale).round() as i32,
                (h as f64 / scale).round() as i32,
            ));
            let at = icon_rect.loc + Point::from(((ICON - size.w) / 2, (ICON - size.h) / 2));
            Some(icon.element(renderer, Rectangle::new(at, size), scale, alpha))
        }
        (None, Some(name), _) => icons
            .named(&name, px)
            .ready()
            .map(|i| i.element(renderer, icon_rect, scale, alpha)),
        (None, None, Some(desktop)) => icons
            .get(&desktop, px)
            .ready()
            .map(|i| i.element(renderer, icon_rect, scale, alpha)),
        _ => None,
    };
    match icon {
        Some(icon) => elements.extend(icon.map(ShellElement::Memory)),
        None => {
            let initial = crate::draw::Initial {
                name: &app,
                font: SUMMARY_FONT,
                tile: Some((role(Role::NotesIcon), ICON / 2)),
            };
            elements.extend(crate::draw::app_mark(
                paint,
                renderer,
                None,
                Some(initial),
                icon_rect,
                scale,
                alpha,
            ));
        }
    }
    let bg = if crate::parts::outlined() {
        pal().card_bg
    } else {
        bg
    };
    let card = crate::parts::card(
        paint,
        renderer,
        Rectangle::new(loc, layout.size),
        RADIUS,
        bg,
        scale,
        alpha,
    );
    elements.extend(crate::parts::glassed(
        Rectangle::new(loc, layout.size),
        RADIUS,
        bg,
        scale,
        alpha,
        card,
    ));
    elements
}

/// The notification center takes this much of the display's logical width, within
/// `notes_width`'s bounds.
const PANEL_SHARE: f64 = 0.4;
/// The widest the notification center grows: a card's line no longer than this reads.
const PANEL_MAX_W: i32 = 720;

/// A card's width in the notification center on a display showing `view`.
pub(super) fn note_w(view: Rectangle<i32, Logical>) -> i32 {
    notes_width(view) - 2 * LIST_PAD
}

/// A banner's width on a display showing `view`: a card's as the narrowest panel has it.
pub(super) fn banner_w(view: Rectangle<i32, Logical>) -> i32 {
    NOTE_W.min(view.size.w - 2 * LIST_PAD)
}

/// The notification center's width on a display showing `view`, which its other tabs share:
/// `PANEL_SHARE` of the logical width (what `display.scale` leaves), from a card of `NOTE_W`
/// to `PANEL_MAX_W`, and never wider than the display.
pub fn notes_width(view: Rectangle<i32, Logical>) -> i32 {
    let w = view.size.w;
    let least = NOTE_W + 2 * LIST_PAD;
    ((PANEL_SHARE * w as f64).round() as i32)
        .clamp(least, PANEL_MAX_W)
        .min(w)
}

/// The banner on the display `cx` is made for: its note's id, where it is, its card.
pub(super) fn banner_layout(
    cx: &Cx,
    notes: &Notes,
    paint: &mut Paint,
) -> Option<(u32, Rectangle<i32, Logical>, CardLayout)> {
    let banner = notes.banner.as_ref()?;
    let note = notes.find(banner.id)?;
    let (rect, layout) = banner_place(cx, note, banner.reveal.value(cx.frame), paint);
    Some((banner.id, rect, layout))
}

/// Where a banner showing `note` stands, `reveal` of the way down.
fn banner_place(
    cx: &Cx,
    note: &Note,
    reveal: f64,
    paint: &mut Paint,
) -> (Rectangle<i32, Logical>, CardLayout) {
    let view = cx.viewport;
    let width = banner_w(view);
    let layout = card_layout(note, paint, width, BANNER_LINES);
    let home_y = view.loc.y + cx.insets.top + LIST_PAD / 2;
    let y = home_y - ((1.0 - reveal) * (home_y + layout.size.h) as f64).round() as i32;
    let x = view.loc.x + (view.size.w - width) / 2 + note.x.value(cx.frame).round() as i32;
    (Rectangle::new((x, y).into(), layout.size), layout)
}

pub(super) fn clear_rect(panel: Rectangle<i32, Logical>) -> Rectangle<i32, Logical> {
    Rectangle::new(
        (
            panel.loc.x + panel.size.w - LIST_PAD - 120,
            panel.loc.y + LIST_PAD,
        )
            .into(),
        (120, LIST_HEADER).into(),
    )
}

impl crate::panel::Panel {
    pub(crate) fn notes_size(
        &mut self,
        cx: &Cx,
        kit: &mut PageKit,
        paint: &mut Paint,
        max_h: i32,
    ) -> Size<i32, Logical> {
        self.notes_layout(cx, kit, paint, Point::from((0, 0)), max_h, 0.0)
            .size
    }

    /// Past `max_h` the panel stops growing and the list scrolls instead.
    pub(super) fn notes_layout(
        &mut self,
        cx: &Cx,
        kit: &mut PageKit,
        paint: &mut Paint,
        loc: Point<i32, Logical>,
        max_h: i32,
        scroll: f64,
    ) -> Rc<PanelLayout> {
        let rows = kit.attention.len();
        let (stamp, key) = (cx.stamp, (loc, max_h, scroll.to_bits(), rows));
        if let Some(layout) = self.notes.layout.get(stamp, &key) {
            return layout;
        }
        let layout = Rc::new(self.notes_layout_now(cx, kit.notes, rows, paint, loc, max_h, scroll));
        self.notes.layout.put(stamp, key, layout)
    }

    #[allow(clippy::too_many_arguments)]
    fn notes_layout_now(
        &self,
        cx: &Cx,
        notes: &Notes,
        rows: usize,
        paint: &mut Paint,
        loc: Point<i32, Logical>,
        max_h: i32,
        scroll: f64,
    ) -> PanelLayout {
        let frame = cx.frame;
        let width = note_w(cx.viewport);
        let panel_w = width + 2 * LIST_PAD;
        let first = LIST_PAD + LIST_HEADER;
        let rows: Vec<Rectangle<i32, Logical>> = (0..rows as i32)
            .map(|i| {
                Rectangle::new(
                    loc + Point::from((LIST_PAD, first + i * (ROW + SPACE_XS))),
                    (width, ROW).into(),
                )
            })
            .collect();
        let top = rows.last().map_or(0, |r| r.loc.y + r.size.h - loc.y);
        let mut layout = self.notes_below(
            notes,
            paint,
            loc + Point::from((0, top)),
            (max_h - top).max(EMPTY_H),
            scroll,
            width,
            panel_w,
            frame,
        );
        layout.size.h += top;
        (layout.rows, layout.top) = (rows, top);
        layout
    }

    /// The notifications under the attention rows, from `loc`.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn notes_below(
        &self,
        notes: &Notes,
        paint: &mut Paint,
        loc: Point<i32, Logical>,
        max_h: i32,
        scroll: f64,
        width: i32,
        panel_w: i32,
        frame: Instant,
    ) -> PanelLayout {
        if notes.list.is_empty() {
            let list = Rectangle::new(
                loc,
                (
                    panel_w,
                    EMPTY_H + self.notes.height.value(frame).round() as i32,
                )
                    .into(),
            );
            return PanelLayout {
                size: list.size,
                scroll_max: 0.0,
                list,
                cards: Vec::new(),
                hidden: Vec::new(),
                folds: Vec::new(),
                rows: Vec::new(),
                top: 0,
            };
        }
        let top = LIST_PAD + LIST_HEADER;
        let shift = scroll.round() as i32;
        let mut y = top;
        let (mut cards, mut folds) = (Vec::new(), Vec::new());
        let mut hidden = Vec::new();
        for (key, members) in groups(notes) {
            let slide = self.notes.groups.get(&key).filter(|_| members.len() > 1);
            let open = if members.len() > 1 {
                slide.map_or(0.0, |s| s.value(frame).clamp(0.0, 1.0))
            } else {
                1.0
            };
            let stacked = members.len() > 1 && slide.is_none_or(|s| s.target == 0.0);
            if members.len() > 1 && open > 0.0 {
                let h = (GROUP_HEADER as f64 * open).round() as i32;
                folds.push((
                    key.clone(),
                    members[0],
                    Rectangle::new(loc + Point::from((LIST_PAD, y - shift)), (width, h).into()),
                    open,
                ));
                y += h;
            }
            let (group_top, mut laid) = (y, 0);
            let mut stacked_h = 0;
            for (k, &index) in members.iter().enumerate() {
                let note = &notes.list[index];
                let settling = note.y.value(frame).round() as i32;
                let at = loc
                    + Point::from((
                        LIST_PAD,
                        group_top + (laid as f64 * open).round() as i32 - shift + settling,
                    ));
                // A finger may still lift on a button pressed before the card was covered.
                if k > 0 && stacked && open == 0.0 && note.buttons().next().is_none() {
                    hidden.push((index, at.y));
                    continue;
                }
                let layout = card_layout(note, paint, width, PANEL_LINES);
                let h = layout.size.h;
                let stack = (k == 0 && members.len() > 1).then(|| Stack {
                    key: key.clone(),
                    under: members.len() - 1,
                    open,
                    stacked,
                });
                if let Some(stack) = &stack {
                    stacked_h = h + PEEK * stack.peeks();
                }
                let hit = match (stacked, k) {
                    (false, _) => Some(Rectangle::new(at, layout.size)),
                    (true, 0) => Some(Rectangle::new(at, (width, stacked_h).into())),
                    (true, _) => None,
                };
                let alpha = if k == 0 { 1.0 } else { open as f32 };
                cards.push(PanelCard {
                    index,
                    at,
                    layout,
                    alpha,
                    hit,
                    stack,
                });
                laid += h + SPACE_S;
            }
            let laid_h = laid - SPACE_S;
            let stacked_h = if members.len() > 1 { stacked_h } else { laid_h };
            y = group_top
                + (stacked_h as f64 + (laid_h - stacked_h) as f64 * open).round() as i32
                + SPACE_S;
        }
        let full = y - SPACE_S + LIST_PAD;
        let h = (full + self.notes.height.value(frame).round() as i32).min(max_h);
        let list = Rectangle::new(
            loc + Point::from((0, top)),
            (panel_w, h - top - LIST_PAD).into(),
        );
        PanelLayout {
            size: (panel_w, h).into(),
            scroll_max: (full - h) as f64,
            list,
            cards,
            hidden,
            folds,
            rows: Vec::new(),
            top: 0,
        }
    }

    /// What the arrows go through: the strip's entries first.
    pub(super) fn notes_picks(&self, cx: &Cx, kit: &PageKit, layout: &PanelLayout) -> Vec<Pick> {
        (0..self.strip_count(cx, kit))
            .filter_map(|i| self.strip_spot(cx, kit, i))
            .map(Pick::Strip)
            .chain(layout.picks())
            .collect()
    }

    /// What `pick` is, as the arrows' choice keeps it while the list changes around it.
    pub(super) fn notes_chosen_of(kit: &PageKit, layout: &PanelLayout, pick: Pick) -> Chosen {
        match pick {
            Pick::Strip(spot) => Chosen::Strip(spot),
            Pick::Row(i) => Chosen::Window(kit.attention[i].window.clone()),
            Pick::Card(i) => Chosen::Note(kit.notes.list[layout.cards[i].index].id),
        }
    }

    /// Where among `picks` the arrows' choice is, while it is still there.
    pub(super) fn notes_chosen_at(
        &self,
        kit: &PageKit,
        layout: &PanelLayout,
        picks: &[Pick],
    ) -> Option<usize> {
        let chosen = self.notes.chosen.as_ref()?;
        picks
            .iter()
            .position(|p| Self::notes_chosen_of(kit, layout, *p) == *chosen)
    }

    /// The notifications page as it stands at `now`: its rectangle and its layout.
    pub(super) fn notes_now(
        &mut self,
        cx: &Cx,
        kit: &mut PageKit,
        paint: &mut Paint,
        now: Instant,
    ) -> Option<(Rectangle<i32, Logical>, Rc<PanelLayout>)> {
        let panel = self.page_rect(crate::panel::PageId::Notifications, cx, kit, paint)?;
        let scroll = self.notes.scroll.value(now);
        Some((
            panel,
            self.notes_layout(cx, kit, paint, panel.loc, panel.size.h, scroll),
        ))
    }

    pub(crate) fn notes_elements<R>(
        &mut self,
        cx: &Cx,
        kit: &mut PageKit,
        draw: &mut Draw<R>,
        panel: Rectangle<i32, Logical>,
    ) -> Vec<ShellElement<R>>
    where
        R: crate::bake::Bake,
    {
        let mut elements = Vec::new();
        let scale = draw.scale;
        let scroll = self.notes.scroll.value(cx.frame);
        let layout = self.notes_layout(cx, kit, draw.paint, panel.loc, panel.size.h, scroll);
        let picks = self.notes_picks(cx, kit, &layout);
        let chosen = self
            .notes_chosen_at(kit, &layout, &picks)
            .and_then(|c| picks.get(c).copied());
        let mid = |h: i32| (LIST_HEADER - h) / 2;
        let ring = chosen_ring;
        if !layout.rows.is_empty() {
            let title = draw
                .paint
                .label(&tr!("attention-title"), FONT, pal().white, scale);
            let at = panel.loc + Point::from((LIST_PAD + 4, LIST_PAD + mid(title.size.h)));
            elements.extend(title.shell(&mut *draw.renderer, at, scale, 1.0));
            for (i, (rect, row)) in layout.rows.iter().zip(&kit.attention).enumerate() {
                let x = self
                    .notes
                    .row_x
                    .filter(|(r, _)| *r == i)
                    .map_or(0.0, |(_, x)| x);
                let at = Rectangle::new(rect.loc + Point::from((x.round() as i32, 0)), rect.size);
                elements.extend(attention_row(draw, row, at, fade(x, rect.size.w)));
                if chosen == Some(Pick::Row(i)) {
                    elements.extend(ring(draw, *rect));
                }
            }
        }
        let panel = Rectangle::new(
            panel.loc + Point::from((0, layout.top)),
            (panel.size.w, panel.size.h - layout.top).into(),
        );
        if kit.notes.list.is_empty() {
            elements.extend(crate::draw::centered(
                draw.paint,
                &mut *draw.renderer,
                &tr!("notify-none"),
                FONT,
                pal().dim_cool,
                panel,
                scale,
                1.0,
            ));
            return elements;
        }
        let view = cx.viewport;
        let title = draw
            .paint
            .label(&tr!("notify-title"), FONT, pal().white, scale);
        let at = panel.loc + Point::from((LIST_PAD + 4, LIST_PAD + mid(title.size.h)));
        elements.extend(title.shell(&mut *draw.renderer, at, scale, 1.0));
        let clear = clear_rect(panel);
        let l = draw
            .paint
            .label(&tr!("notify-clear-all"), FONT, pal().dim_cool, scale);
        let at = Point::from((
            clear.loc.x + clear.size.w - l.size.w - 4,
            clear.loc.y + mid(l.size.h),
        ));
        elements.extend(l.shell(&mut *draw.renderer, at, scale, 1.0));
        let list = layout.list;
        // Cut off at the list's top and bottom only: a card swiped sideways leaves the panel,
        // unless the panel's tabs are sliding.
        let (x, w) = self
            .clip
            .map_or((view.loc.x, view.size.w), |c| (c.loc.x, c.size.w));
        let clip = Rectangle::<i32, Logical>::new((x, list.loc.y).into(), (w, list.size.h).into())
            .to_physical_precise_round(scale);
        let shown = |elements: &mut Vec<ShellElement<R>>,
                     rect: Rectangle<i32, Logical>,
                     parts: Vec<ShellElement<R>>| {
            if rect.loc.y < list.loc.y || rect.loc.y + rect.size.h > list.loc.y + list.size.h {
                elements.extend(crate::draw::cropped(parts, clip, scale));
            } else {
                elements.extend(parts);
            }
        };
        let within = |rect: Rectangle<i32, Logical>| {
            rect.loc.y + rect.size.h > list.loc.y && rect.loc.y < list.loc.y + list.size.h
        };
        for &(_, index, rect, open) in &layout.folds {
            if !within(rect) {
                continue;
            }
            let alpha = open as f32;
            let app = &kit.notes.list[index].app;
            let name = if app.is_empty() {
                tr!("notify-unknown-app")
            } else {
                app.clone()
            };
            let mut parts = Vec::new();
            for (text, right) in [(name, false), (tr!("notify-fold"), true)] {
                let l = draw.paint.label(&text, FONT_LABEL, pal().dim_cool, scale);
                let x = if right {
                    rect.loc.x + rect.size.w - 4 - l.size.w
                } else {
                    rect.loc.x + 4
                };
                let at = Point::from((
                    x,
                    rect.loc.y + (GROUP_HEADER - l.size.h) / 2 - (GROUP_HEADER - rect.size.h),
                ));
                parts.extend(l.shell(&mut *draw.renderer, at, scale, alpha));
            }
            shown(&mut elements, rect, parts);
        }
        for (k, card) in layout.cards.iter().enumerate() {
            let (index, at, size) = (card.index, card.at, card.layout.size);
            let extent = Rectangle::new(
                at,
                (
                    size.w,
                    size.h
                        + card
                            .stack
                            .as_ref()
                            .filter(|s| s.open < 1.0)
                            .map_or(0, |s| PEEK * s.peeks()),
                )
                    .into(),
            );
            if !within(extent) || card.alpha <= 0.01 {
                continue;
            }
            let x = kit.notes.list[index].x.value(cx.frame);
            let alpha = fade(x, size.w);
            let at = at + Point::from((x.round() as i32, 0));
            let mut parts = Vec::new();
            let stack = card.stack.as_ref().filter(|s| s.open < 1.0);
            let stack_alpha = alpha * (1.0 - stack.map_or(1.0, |s| s.open)) as f32;
            if let Some(stack) = stack {
                let text = format!("+{}", stack.under);
                let w = draw
                    .paint
                    .label(&text, FONT_LABEL, pal().white, scale)
                    .size
                    .w;
                let count = Rectangle::new(
                    (
                        at.x + size.w - SPACE_L - w - 14,
                        at.y + SPACE_L + (header_h(draw.paint) - COUNT_H) / 2,
                    )
                        .into(),
                    (w + 14, COUNT_H).into(),
                );
                parts.extend(crate::draw::pill(
                    draw.paint,
                    &mut *draw.renderer,
                    &text,
                    FONT_LABEL,
                    pal().white,
                    pal().accent,
                    count,
                    scale,
                    stack_alpha,
                ));
            }
            parts.extend(card_elements(
                &mut kit.notes.list[index],
                kit.notes.stamps,
                draw,
                cx.frame,
                at,
                &card.layout,
                role(Role::NotesCard),
                alpha * card.alpha,
            ));
            if let Some(stack) = stack {
                let alpha = stack_alpha;
                for k in 1..=stack.peeks() {
                    let inset = SPACE_M * k;
                    let peek = Rectangle::<i32, Logical>::new(
                        (at.x + inset, at.y + size.h + PEEK * k - 2 * RADIUS).into(),
                        (size.w - 2 * inset, 2 * RADIUS).into(),
                    );
                    let color = [role(Role::NotesPeek), role(Role::NotesPeekUnder)][k as usize - 1];
                    parts.extend(
                        draw.paint
                            .rounded(peek.size, crate::parts::radius(RADIUS), color, scale)
                            .shell(&mut *draw.renderer, peek.loc, scale, alpha),
                    );
                }
            }
            if chosen == Some(Pick::Card(k)) {
                parts.extend(ring(draw, layout.card_rect(k)));
            }
            shown(&mut elements, extent, parts);
        }
        elements
    }
}

/// The notifications for the shell: the banner, and the panel's page on the display at hand.
impl Subline {
    /// The banner on display `here`, the keyboard's.
    pub fn banner_elements<R>(
        &mut self,
        here: &Here,
        renderer: &mut R,
        scale: f64,
    ) -> Vec<ShellElement<R>>
    where
        R: crate::bake::Bake,
    {
        self.parts(here, |p| {
            let mut elements = Vec::new();
            let stamps = p.notes.stamps;
            if let Some((id, rect, layout)) = banner_layout(&p.cx, p.notes, p.paint)
                && let Some(note) = p.notes.find_mut(id)
            {
                let alpha = fade(note.x.value(p.cx.frame), rect.size.w);
                elements.extend(card_elements(
                    note,
                    stamps,
                    &mut crate::surfaces::draw!(p, renderer, scale),
                    p.cx.frame,
                    rect.loc,
                    &layout,
                    role(Role::NotesBanner),
                    alpha,
                ));
            }
            let reveal = p.notes.leaving.as_ref().map(|l| l.reveal.value(p.cx.frame));
            if let (Some(reveal), Some(note)) = (reveal, p.notes.leaving_note()) {
                let (rect, layout) = banner_place(&p.cx, note, reveal, p.paint);
                let alpha = fade(note.x.value(p.cx.frame), rect.size.w);
                let note = p.notes.leaving_note_mut().expect("just found");
                elements.extend(card_elements(
                    note,
                    stamps,
                    &mut crate::surfaces::draw!(p, renderer, scale),
                    p.cx.frame,
                    rect.loc,
                    &layout,
                    role(Role::NotesBanner),
                    alpha,
                ));
            }
            elements
        })
    }

    /// The notifications page on the display at hand as it stands at `now`.
    pub(super) fn notes_panel_now(
        &mut self,
        now: Instant,
    ) -> Option<(Rectangle<i32, Logical>, Rc<PanelLayout>)> {
        self.with_panel_here(|panel, cx, kit, paint| panel.notes_now(cx, kit, paint, now))
            .flatten()
    }
}

/// A window waiting for attention: its app's icon, its title, and its grid's number.
fn attention_row<R>(
    draw: &mut Draw<R>,
    row: &crate::attention::AttentionRow,
    rect: Rectangle<i32, Logical>,
    alpha: f32,
) -> Vec<ShellElement<R>>
where
    R: crate::bake::Bake,
{
    let Draw {
        renderer,
        paint,
        icons,
        scale,
    } = draw;
    let (renderer, scale) = (&mut **renderer, *scale);
    let mut elements = Vec::new();
    let icon = Rectangle::<i32, Logical>::new(
        (rect.loc.x + SPACE_L, rect.loc.y + (ROW - ROW_ICON) / 2).into(),
        (ROW_ICON, ROW_ICON).into(),
    );
    let px = (ROW_ICON as f64 * scale).round() as u32;
    let mut right = rect.loc.x + rect.size.w - SPACE_L;
    if let Some(grid) = row.grid {
        let l = paint.label(
            &tr!("attention-grid", n = grid),
            FONT_LABEL,
            pal().dim_cool,
            scale,
        );
        right -= l.size.w;
        elements.extend(l.shell(
            renderer,
            Point::from((right, rect.loc.y + (ROW - l.size.h) / 2)),
            scale,
            alpha,
        ));
        right -= SPACE_M;
    }
    let text_x = icon.loc.x + ROW_ICON + SPACE_M;
    let title = if row.title.is_empty() {
        row.app_id.clone().unwrap_or_default()
    } else {
        row.title.clone()
    };
    let l = paint.block(
        &title,
        FONT_BODY,
        pal().white,
        scale,
        Block {
            width: (right - text_x).max(1),
            lines: 1,
            bold: false,
        },
    );
    elements.extend(l.shell(
        renderer,
        Point::from((text_x, rect.loc.y + (ROW - l.size.h) / 2)),
        scale,
        alpha,
    ));
    match row
        .app_id
        .as_deref()
        .and_then(|id| icons.get(id, px).ready())
    {
        Some(i) => elements.extend(i.shell(renderer, icon, scale, alpha)),
        None => {
            let color =
                crate::icons::app_color(row.app_id.as_deref()).map(|c| (c * 255.0).round() as u8);
            elements.extend(
                paint
                    .rounded(icon.size, 6, color, scale)
                    .shell(renderer, icon.loc, scale, alpha),
            );
        }
    }
    elements.extend(
        paint
            .rounded(
                rect.size,
                crate::parts::radius(RADIUS),
                role(Role::NotesCard),
                scale,
            )
            .shell(renderer, rect.loc, scale, alpha),
    );
    elements
}

/// The arrows' choice: a ring around `rect`.
pub(crate) fn chosen_ring<R>(
    draw: &mut Draw<R>,
    rect: Rectangle<i32, Logical>,
) -> Option<ShellElement<R>>
where
    R: crate::bake::Bake,
{
    let rect = Rectangle::<i32, Logical>::new(
        (rect.loc.x - CHOSEN_RING, rect.loc.y - CHOSEN_RING).into(),
        (rect.size.w + 2 * CHOSEN_RING, rect.size.h + 2 * CHOSEN_RING).into(),
    );
    draw.paint
        .rounded(
            rect.size,
            crate::parts::radius(RADIUS) + CHOSEN_RING,
            pal().accent,
            draw.scale,
        )
        .shell(&mut *draw.renderer, rect.loc, draw.scale, 1.0)
}

pub(crate) fn fade(x: f64, width: i32) -> f32 {
    (1.0 - x.abs() / width as f64).clamp(0.0, 1.0) as f32
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;

    #[test]
    fn the_panel_takes_a_share_of_the_logical_width_within_its_bounds() {
        let w = |w: i32| notes_width(Rectangle::from_size((w, 900).into()));
        assert_eq!(w(952), 504, "the narrowest panel, as it always was");
        assert_eq!(w(400), 400, "no wider than the display");
        assert_eq!(w(1280), 512);
        assert_eq!(w(1520), 608);
        assert_eq!(w(1920), 720);
        assert_eq!(w(3840), 720, "no wider than a line reads");
        assert_eq!(
            note_w(Rectangle::from_size((1520, 900).into())),
            608 - 2 * LIST_PAD
        );
        assert_eq!(banner_w(Rectangle::from_size((1920, 900).into())), NOTE_W);
    }

    #[test]
    fn age_in_words() {
        let now = Instant::now();
        let t = |s| now - Duration::from_secs(s);
        subline_i18n::with_lang(subline_i18n::Lang::Ko, || {
            assert_eq!(ago(now, now), "지금");
            assert_eq!(ago(t(150), now), "2분 전");
            assert_eq!(ago(t(7300), now), "2시간 전");
        });
        subline_i18n::with_lang(subline_i18n::Lang::En, || {
            assert_eq!(ago(t(70), now), "1 min ago");
            assert_eq!(ago(t(7300), now), "2 h ago");
        });
    }
}
