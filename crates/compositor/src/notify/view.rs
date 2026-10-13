use std::time::Instant;

use smithay::{
    backend::renderer::{ImportAll, ImportMem, Renderer},
    utils::{Logical, Point, Rectangle, Size},
};

use crate::theme::{ACCENT, DIM_COOL, FONT, FONT_BODY, FONT_LABEL, RADIUS, WHITE};
use crate::{render::ShellElement, state::Subline, text::Block};

pub const NOTE_W: i32 = 480;
pub(super) const PAD: i32 = 16;
pub(super) const ICON: i32 = 36;
pub(super) const ICON_GAP: i32 = 12;
pub(super) const SUMMARY_FONT: f32 = 18.0;
pub(super) const LINE_GAP: i32 = 4;
pub(super) const ACTION_H: i32 = 36;
pub(super) const ACTION_GAP: i32 = 8;
pub(super) const BANNER_LINES: usize = 3;
pub(super) const PANEL_LINES: usize = 8;
pub const LIST_PAD: i32 = 12;
pub(super) const LIST_HEADER: i32 = 36;
pub(super) const CARD_GAP: i32 = 8;
pub(super) const EMPTY_H: i32 = 96;
/// A stacked group shows this much of each of up to two cards under its top one.
pub(super) const PEEK: i32 = 10;
pub(super) const PEEK_INSET: i32 = 12;
pub(super) const GROUP_HEADER: i32 = 30;
pub(super) const COUNT_H: i32 = 20;

pub(super) const CARD_BG: [u8; 4] = [48, 51, 58, 255];
pub(super) const BANNER_BG: [u8; 4] = [40, 43, 49, 255];
pub(super) const ACTION_BG: [u8; 4] = [64, 68, 77, 255];
pub(super) const ICON_BG: [u8; 4] = [70, 74, 84, 255];
pub(super) const PEEK_BG: [[u8; 4]; 2] = [[74, 78, 88, 255], [58, 62, 71, 255]];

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
    /// The row over each opened group: its key, its newest card, and how far it is open.
    pub(super) folds: Vec<(String, usize, Rectangle<i32, Logical>, f64)>,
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
        0 => "지금".to_owned(),
        m @ 1..60 => format!("{m}분 전"),
        m => format!("{}시간 전", m / 60),
    }
}

impl Subline {
    pub(super) fn card_layout(&mut self, index: usize, width: i32, lines: usize) -> CardLayout {
        let note = &self.notes.list[index];
        let text_x = PAD + ICON + ICON_GAP;
        let text_w = width - text_x - PAD;
        let mut y = PAD;
        let header = Point::from((text_x, y));
        y += (FONT_LABEL * 1.25).ceil() as i32;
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
        let body = place(&body, FONT_BODY, Block { width: text_w, lines, bold: false }, &mut y);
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

    pub(super) fn card_elements<R>(&mut self, renderer: &mut R, scale: f64, index: usize, loc: Point<i32, Logical>, layout: &CardLayout, bg: [u8; 4], alpha: f32) -> Vec<ShellElement<R>>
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
        elements.extend(text(&mut self.paint, renderer, &header, FONT_LABEL, DIM_COOL, layout.header, None));
        if let Some((at, block)) = layout.summary {
            elements.extend(text(&mut self.paint, renderer, &summary, SUMMARY_FONT, WHITE, at, Some(block)));
        }
        if let Some((at, block)) = layout.body {
            elements.extend(text(&mut self.paint, renderer, &body, FONT_BODY, WHITE, at, Some(block)));
        }
        for (rect, _, label) in &layout.actions {
            let l = self.paint.label(label, FONT_BODY, WHITE, scale);
            let at = loc + rect.loc + Point::from(((rect.size.w - l.size.w) / 2, (rect.size.h - l.size.h) / 2));
            elements.extend(l.element(renderer, at, scale, alpha).map(ShellElement::Memory));
        }
        for (rect, _, _) in &layout.actions {
            elements.extend(self.paint.rounded(rect.size, ACTION_H / 2, ACTION_BG, scale).element(renderer, loc + rect.loc, scale, alpha).map(ShellElement::Memory));
        }
        let icon_rect = Rectangle::<i32, Logical>::new(loc + Point::from((PAD, PAD)), (ICON, ICON).into());
        let px = (ICON as f64 * scale).round() as u32;
        let icon = match (self.notes.list[index].image.as_mut(), icon_name, desktop) {
            (Some(image), _, _) => {
                let icon = image.at(px);
                let (w, h) = icon.pixels();
                let size = Size::from(((w as f64 / scale).round() as i32, (h as f64 / scale).round() as i32));
                let at = icon_rect.loc + Point::from(((ICON - size.w) / 2, (ICON - size.h) / 2));
                Some(icon.element(renderer, Rectangle::new(at, size), scale, alpha))
            }
            (None, Some(name), _) => self.icons.named(&name, px).ready().map(|i| i.element(renderer, icon_rect, scale, alpha)),
            (None, None, Some(desktop)) => self.icons.get(&desktop, px).ready().map(|i| i.element(renderer, icon_rect, scale, alpha)),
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
        elements.extend(self.paint.rounded(layout.size, RADIUS, bg, scale).element(renderer, loc, scale, alpha).map(ShellElement::Memory));
        elements
    }

    pub(super) fn note_w(&self) -> i32 {
        self.viewport().map_or(NOTE_W, |v| NOTE_W.min(v.size.w - 2 * LIST_PAD))
    }

    /// The notifications panel's width, which its other tabs share.
    pub fn notes_width(&self) -> i32 {
        self.note_w() + 2 * LIST_PAD
    }

    pub(super) fn banner_layout(&mut self) -> Option<(usize, Rectangle<i32, Logical>, CardLayout)> {
        let banner = self.notes.banner.as_ref()?;
        let (id, reveal) = (banner.id, banner.reveal.value(self.frame));
        let index = self.notes.list.iter().position(|n| n.id == id)?;
        let view = self.viewport()?;
        let width = self.note_w();
        let layout = self.card_layout(index, width, BANNER_LINES);
        let home_y = view.loc.y + self.insets().top + LIST_PAD / 2;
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

    pub fn notes_panel_size(&mut self, max_h: i32) -> Size<i32, Logical> {
        self.notes_panel_layout(Point::from((0, 0)), max_h, 0.0).size
    }

    /// Past `max_h` the panel stops growing and the list scrolls instead.
    pub(super) fn notes_panel_layout(&mut self, loc: Point<i32, Logical>, max_h: i32, scroll: f64) -> PanelLayout {
        let width = self.note_w();
        let panel_w = width + 2 * LIST_PAD;
        if self.notes.list.is_empty() {
            let list = Rectangle::new(loc, (panel_w, EMPTY_H + self.desk.shell.panel.notes.height.value(self.frame).round() as i32).into());
            return PanelLayout { size: list.size, scroll_max: 0.0, list, cards: Vec::new(), folds: Vec::new() };
        }
        let top = LIST_PAD + LIST_HEADER;
        let shift = scroll.round() as i32;
        let mut y = top;
        let (mut cards, mut folds) = (Vec::new(), Vec::new());
        for (key, members) in self.notes_groups() {
            let slide = self.desk.shell.panel.notes.groups.get(&key).filter(|_| members.len() > 1);
            let open = if members.len() > 1 { slide.map_or(0.0, |s| s.value(self.frame).clamp(0.0, 1.0)) } else { 1.0 };
            let stacked = members.len() > 1 && slide.is_none_or(|s| s.target == 0.0);
            if members.len() > 1 && open > 0.0 {
                let h = (GROUP_HEADER as f64 * open).round() as i32;
                folds.push((key.clone(), members[0], Rectangle::new(loc + Point::from((LIST_PAD, y - shift)), (width, h).into()), open));
                y += h;
            }
            let (group_top, mut laid) = (y, 0);
            let mut stacked_h = 0;
            for (k, &index) in members.iter().enumerate() {
                let layout = self.card_layout(index, width, PANEL_LINES);
                let h = layout.size.h;
                let settling = self.notes.list[index].y.value(self.frame).round() as i32;
                let at = loc + Point::from((LIST_PAD, group_top + (laid as f64 * open).round() as i32 - shift + settling));
                let stack = (k == 0 && members.len() > 1).then(|| Stack { key: key.clone(), under: members.len() - 1, open, stacked });
                if let Some(stack) = &stack {
                    stacked_h = h + PEEK * stack.peeks();
                }
                let hit = match (stacked, k) {
                    (false, _) => Some(Rectangle::new(at, layout.size)),
                    (true, 0) => Some(Rectangle::new(at, (width, stacked_h).into())),
                    (true, _) => None,
                };
                let alpha = if k == 0 { 1.0 } else { open as f32 };
                cards.push(PanelCard { index, at, layout, alpha, hit, stack });
                laid += h + CARD_GAP;
            }
            let laid_h = laid - CARD_GAP;
            let stacked_h = if members.len() > 1 { stacked_h } else { laid_h };
            y = group_top + (stacked_h as f64 + (laid_h - stacked_h) as f64 * open).round() as i32 + CARD_GAP;
        }
        let full = y - CARD_GAP + LIST_PAD;
        let h = (full + self.desk.shell.panel.notes.height.value(self.frame).round() as i32).min(max_h);
        let list = Rectangle::new(loc + Point::from((0, top)), (panel_w, h - top - LIST_PAD).into());
        PanelLayout { size: (panel_w, h).into(), scroll_max: (full - h) as f64, list, cards, folds }
    }

    pub(super) fn notes_panel_now(&mut self, now: Instant) -> Option<(Rectangle<i32, Logical>, PanelLayout)> {
        let panel = self.page_rect(crate::panel::PageId::Notifications)?;
        let scroll = self.desk.shell.panel.notes.scroll.value(now);
        Some((panel, self.notes_panel_layout(panel.loc, panel.size.h, scroll)))
    }

    pub(super) fn clear_rect(panel: Rectangle<i32, Logical>) -> Rectangle<i32, Logical> {
        Rectangle::new((panel.loc.x + panel.size.w - LIST_PAD - 120, panel.loc.y + LIST_PAD).into(), (120, LIST_HEADER).into())
    }

    pub fn notes_panel_elements<R>(&mut self, renderer: &mut R, scale: f64, panel: Rectangle<i32, Logical>) -> Vec<ShellElement<R>>
    where
        R: Renderer + ImportAll + ImportMem,
        R::TextureId: Clone + Send + 'static,
    {
        let mut elements = Vec::new();
        if self.notes.list.is_empty() {
            let l = self.paint.label("알림 없음", FONT, DIM_COOL, scale);
            let at = panel.loc + Point::from(((panel.size.w - l.size.w) / 2, (panel.size.h - l.size.h) / 2));
            elements.extend(l.element(renderer, at, scale, 1.0).map(ShellElement::Memory));
            return elements;
        }
        let Some(view) = self.viewport() else { return elements };
        let scroll = self.desk.shell.panel.notes.scroll.value(self.frame);
        let layout = self.notes_panel_layout(panel.loc, panel.size.h, scroll);
        let title = self.paint.label("알림", FONT, WHITE, scale);
        let mid = |h: i32| (LIST_HEADER - h) / 2;
        let at = panel.loc + Point::from((LIST_PAD + 4, LIST_PAD + mid(title.size.h)));
        elements.extend(title.element(renderer, at, scale, 1.0).map(ShellElement::Memory));
        let clear = Self::clear_rect(panel);
        let l = self.paint.label("모두 지우기", FONT, DIM_COOL, scale);
        let at = Point::from((clear.loc.x + clear.size.w - l.size.w - 4, clear.loc.y + mid(l.size.h)));
        elements.extend(l.element(renderer, at, scale, 1.0).map(ShellElement::Memory));
        let list = layout.list;
        // Cut off at the list's top and bottom only: a card swiped sideways leaves the panel,
        // unless the panel's tabs are sliding.
        let (x, w) = self.desk.shell.panel.clip.map_or((view.loc.x, view.size.w), |c| (c.loc.x, c.size.w));
        let clip = Rectangle::<i32, Logical>::new((x, list.loc.y).into(), (w, list.size.h).into()).to_physical_precise_round(scale);
        let shown = |elements: &mut Vec<ShellElement<R>>, rect: Rectangle<i32, Logical>, parts: Vec<ShellElement<R>>| {
            if rect.loc.y < list.loc.y || rect.loc.y + rect.size.h > list.loc.y + list.size.h {
                elements.extend(crate::draw::cropped(parts, clip, scale));
            } else {
                elements.extend(parts);
            }
        };
        let within = |rect: Rectangle<i32, Logical>| rect.loc.y + rect.size.h > list.loc.y && rect.loc.y < list.loc.y + list.size.h;
        for (_, index, rect, open) in layout.folds {
            if !within(rect) {
                continue;
            }
            let alpha = open as f32;
            let app = &self.notes.list[index].app;
            let name = if app.is_empty() { "알림".to_owned() } else { app.clone() };
            let mut parts = Vec::new();
            for (text, right) in [(name.as_str(), false), ("접기", true)] {
                let l = self.paint.label(text, FONT_LABEL, DIM_COOL, scale);
                let x = if right { rect.loc.x + rect.size.w - 4 - l.size.w } else { rect.loc.x + 4 };
                let at = Point::from((x, rect.loc.y + (GROUP_HEADER - l.size.h) / 2 - (GROUP_HEADER - rect.size.h)));
                parts.extend(l.element(renderer, at, scale, alpha).map(ShellElement::Memory));
            }
            shown(&mut elements, rect, parts);
        }
        for card in layout.cards {
            let (index, at, size) = (card.index, card.at, card.layout.size);
            let extent = Rectangle::new(at, (size.w, size.h + card.stack.as_ref().filter(|s| s.open < 1.0).map_or(0, |s| PEEK * s.peeks())).into());
            if !within(extent) || card.alpha <= 0.01 {
                continue;
            }
            let x = self.notes.list[index].x.value(self.frame);
            let alpha = fade(x, size.w);
            let at = at + Point::from((x.round() as i32, 0));
            let mut parts = Vec::new();
            let stack = card.stack.as_ref().filter(|s| s.open < 1.0);
            let stack_alpha = alpha * (1.0 - stack.map_or(1.0, |s| s.open)) as f32;
            if let Some(stack) = stack {
                let l = self.paint.label(&format!("+{}", stack.under), FONT_LABEL, WHITE, scale);
                let count = Rectangle::new((at.x + size.w - PAD - l.size.w - 14, at.y + PAD + ((FONT_LABEL * 1.25).ceil() as i32 - COUNT_H) / 2).into(), (l.size.w + 14, COUNT_H).into());
                let label_at = count.loc + Point::from((7, (COUNT_H - l.size.h) / 2));
                parts.extend(l.element(renderer, label_at, scale, stack_alpha).map(ShellElement::Memory));
                parts.extend(self.paint.rounded(count.size, COUNT_H / 2, ACCENT, scale).element(renderer, count.loc, scale, stack_alpha).map(ShellElement::Memory));
            }
            parts.extend(self.card_elements(renderer, scale, index, at, &card.layout, CARD_BG, alpha * card.alpha));
            if let Some(stack) = stack {
                let alpha = stack_alpha;
                for k in 1..=stack.peeks() {
                    let inset = PEEK_INSET * k;
                    let peek = Rectangle::<i32, Logical>::new((at.x + inset, at.y + size.h + PEEK * k - 2 * RADIUS).into(), (size.w - 2 * inset, 2 * RADIUS).into());
                    let color = PEEK_BG[k as usize - 1];
                    parts.extend(self.paint.rounded(peek.size, RADIUS, color, scale).element(renderer, peek.loc, scale, alpha).map(ShellElement::Memory));
                }
            }
            shown(&mut elements, extent, parts);
        }
        elements
    }
}

pub(super) fn fade(x: f64, width: i32) -> f32 {
    (1.0 - x.abs() / width as f64).clamp(0.0, 1.0) as f32
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;

    #[test]
    fn age_in_words() {
        let now = Instant::now();
        let t = |s| now - Duration::from_secs(s);
        assert_eq!(ago(now, now), "지금");
        assert_eq!(ago(t(150), now), "2분 전");
        assert_eq!(ago(t(7300), now), "2시간 전");
    }
}
