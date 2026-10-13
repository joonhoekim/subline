use smithay::{
    backend::renderer::{ImportAll, ImportMem, Renderer},
    utils::{Logical, Point, Rectangle, Size},
};

use crate::theme::{ACCENT, FIELD_BG, FONT, FONT_SMALL, LONG_PRESS, MUTED, RAISED, TRACK, WHITE};
use crate::{render::ShellElement, state::Subline, text::Block};
use super::*;

pub(super) const W: i32 = 380;
pub const MARGIN: i32 = 8;
pub(super) const PAD: i32 = 16;
pub(super) const HEADER_H: i32 = 40;
pub(super) const BUTTON: i32 = 40;
pub(super) const BUTTON_ICON: i32 = 20;
pub(super) const GAP: i32 = 10;
pub(super) const PILL_H: i32 = 56;
pub(super) const SLIDER_H: i32 = 44;
pub(super) const SLIDER_LABEL: i32 = 56;
pub(super) const KNOB_D: i32 = 22;
pub(super) const TRACK_H: i32 = 6;
pub(super) const MEDIA_H: i32 = 64;
pub(super) const MEDIA_BUTTON: i32 = 40;
pub(super) const POWER_H: i32 = 52;
/// The keyboard tile's right end, which opens its menu.
pub(super) const CHEVRON: i32 = 44;
pub(super) const SUB_H: i32 = 60;
pub(super) const SWITCH: (i32, i32) = (40, 22);
pub(super) const SWITCH_KNOB: i32 = 18;

pub(super) const DETAIL_ON: [u8; 4] = [222, 234, 250, 255];
pub(super) const CARD: [u8; 4] = [46, 49, 56, 255];
pub(super) const DANGER: [u8; 4] = [120, 40, 34, 255];
pub(super) const HOLD_DANGER: [u8; 4] = [214, 64, 50, 255];

pub(super) struct Layout {
    pub(super) size: Size<i32, Logical>,
    pub(super) header: Point<i32, Logical>,
    pub(super) hits: Vec<(Rectangle<i32, Logical>, Hit)>,
    pub(super) sliders: Vec<(Point<i32, Logical>, Rectangle<i32, Logical>)>,
    pub(super) media: Option<Rectangle<i32, Logical>>,
    /// The keyboard tile's menu as far as it is open, and how open.
    pub(super) sub: Option<(Rectangle<i32, Logical>, f64)>,
}

impl Subline {
    pub(super) fn cc_layout(&self, loc: Point<i32, Logical>, width: i32) -> Layout {
        let (x, inner) = (loc.x + PAD, width - 2 * PAD);
        let mut hits = Vec::new();
        let mut y = loc.y + PAD;
        let header = Point::from((x, y + HEADER_H / 2));
        for (i, hit) in [Hit::Power, Hit::Settings, Hit::Screenshot].into_iter().enumerate() {
            let bx = loc.x + width - PAD - BUTTON - i as i32 * (BUTTON + GAP);
            hits.push((Rectangle::new((bx, y).into(), (BUTTON, BUTTON).into()), hit));
        }
        y += HEADER_H + GAP;
        let mut sliders = Vec::new();
        let mut media = None;
        let mut sub = None;
        if self.shell.panel.cc.power_menu {
            for hit in [Hit::Logout, Hit::Reboot, Hit::PowerOff, Hit::Cancel] {
                hits.push((Rectangle::new((x, y).into(), (inner, POWER_H).into()), hit));
                y += POWER_H + GAP;
            }
        } else {
            let pill_w = (inner - GAP) / 2;
            for i in 0..TOGGLES.len() {
                let mut rect = Rectangle::new((x + (i as i32 % 2) * (pill_w + GAP), y).into(), (pill_w, PILL_H).into());
                if i == KEYBOARD {
                    rect.size.w -= CHEVRON;
                    hits.push((Rectangle::new((rect.loc.x + rect.size.w, y).into(), (CHEVRON, PILL_H).into()), Hit::Expand));
                }
                hits.push((rect, Hit::Toggle(i)));
                if i % 2 == 1 {
                    y += PILL_H + GAP;
                }
                if i == KEYBOARD | 1 {
                    let open = self.shell.panel.cc.expand.value(self.frame).max(0.0);
                    let card = Rectangle::new((x, y).into(), (inner, (open * SUB_H as f64).round() as i32).into());
                    if card.size.h > 0 {
                        hits.push((card, Hit::Follow));
                        sub = Some((card, open));
                    }
                    y += (open * (SUB_H + GAP) as f64).round() as i32;
                }
            }
            for i in 0..SLIDERS.len() {
                let row = Rectangle::new((x, y).into(), (inner, SLIDER_H).into());
                let track = Rectangle::new((x + SLIDER_LABEL, y + (SLIDER_H - TRACK_H) / 2).into(), (inner - SLIDER_LABEL - KNOB_D / 2, TRACK_H).into());
                sliders.push((Point::from((x, y + SLIDER_H / 2)), track));
                hits.push((row, Hit::Slider(i)));
                y += SLIDER_H;
            }
            if self.providers.media.active().is_some() {
                y += GAP;
                let card = Rectangle::new((x, y).into(), (inner, MEDIA_H).into());
                let mut bx = x + inner - GAP - MEDIA_BUTTON;
                for method in ["Next", "PlayPause", "Previous"] {
                    hits.push((Rectangle::new((bx, y + (MEDIA_H - MEDIA_BUTTON) / 2).into(), (MEDIA_BUTTON, MEDIA_BUTTON).into()), Hit::Media(method)));
                    bx -= MEDIA_BUTTON + 4;
                }
                media = Some(card);
                y += MEDIA_H + GAP;
            }
        }
        Layout { size: (width, y - loc.y + PAD - GAP).into(), header, hits, sliders, media, sub }
    }

    pub(super) fn cc_width(&self) -> i32 {
        self.viewport().map_or(W, |v| W.min(v.size.w - 2 * MARGIN))
    }

    pub fn cc_size(&self) -> Size<i32, Logical> {
        self.cc_layout(Point::from((0, 0)), self.cc_width()).size
    }

    pub fn cc_elements<R>(&mut self, renderer: &mut R, scale: f64, panel: Rectangle<i32, Logical>) -> Vec<ShellElement<R>>
    where
        R: Renderer + ImportAll + ImportMem,
        R::TextureId: Clone + Send + 'static,
    {
        let layout = self.cc_layout(panel.loc, panel.size.w);
        // Front to back: text and icons, then knobs and fills, then pills and tracks.
        let mut texts: Vec<(String, f32, Point<i32, Logical>, [u8; 4], bool)> = Vec::new();
        let mut icons: Vec<(&'static str, Rectangle<i32, Logical>)> = Vec::new();
        let mut shapes: Vec<(Rectangle<i32, Logical>, i32, [u8; 4])> = Vec::new();
        let mut fills: Vec<(Rectangle<i32, Logical>, [u8; 4], f64)> = Vec::new();
        let hold = self.shell.panel.cc.hold.map(|(hit, at)| (hit, (self.frame.saturating_duration_since(at).as_secs_f64() / LONG_PRESS.as_secs_f64()).min(1.0)));
        texts.push((self.cc_battery_text(), FONT, layout.header, WHITE, true));
        let toggles = self.cc_toggles();
        let media = self.providers.media.active().cloned();
        let center = |r: &Rectangle<i32, Logical>, side: i32| Rectangle::new((r.loc.x + (r.size.w - side) / 2, r.loc.y + (r.size.h - side) / 2).into(), (side, side).into());
        for (rect, hit) in &layout.hits {
            match *hit {
                Hit::Screenshot | Hit::Settings | Hit::Power => {
                    let icon = match hit {
                        Hit::Screenshot => "camera-photo-symbolic",
                        Hit::Settings => "preferences-system-symbolic",
                        _ => "system-shutdown-symbolic",
                    };
                    icons.push((icon, center(rect, BUTTON_ICON)));
                    let on = *hit == Hit::Power && self.shell.panel.cc.power_menu;
                    shapes.push((*rect, BUTTON / 2, if on { ACCENT } else { RAISED }));
                }
                Hit::Expand => {
                    let open = self.shell.panel.cc.expand.value(self.frame) > 0.5;
                    let on = toggles[KEYBOARD].0 == Some(true);
                    icons.push((if open { "pan-down-symbolic" } else { "pan-end-symbolic" }, center(rect, BUTTON_ICON)));
                    let line = Rectangle::new((rect.loc.x, rect.loc.y + 14).into(), (1, rect.size.h - 28).into());
                    shapes.push((line, 0, if on { DETAIL_ON } else { MUTED }));
                }
                Hit::Follow => {}
                Hit::Toggle(i) => {
                    let (on, detail) = &toggles[i];
                    let name_at = rect.loc + Point::from((PAD, rect.size.h / 2 - 9));
                    texts.push((TOGGLES[i].to_owned(), FONT, name_at, if on.is_some() { WHITE } else { MUTED }, true));
                    let detail_color = if *on == Some(true) { DETAIL_ON } else { MUTED };
                    texts.push((detail.clone(), FONT_SMALL, rect.loc + Point::from((PAD, rect.size.h / 2 + 10)), detail_color, true));
                    let color = match on {
                        Some(true) => ACCENT,
                        Some(false) => RAISED,
                        None => FIELD_BG,
                    };
                    let pill = if i == KEYBOARD { Rectangle::new(rect.loc, (rect.size.w + CHEVRON, rect.size.h).into()) } else { *rect };
                    shapes.push((pill, PILL_H / 2, color));
                }
                Hit::Media(method) => {
                    let icon = match method {
                        "Previous" => "media-skip-backward-symbolic",
                        "Next" => "media-skip-forward-symbolic",
                        _ if media.as_ref().is_some_and(|m| m.playing()) => "media-playback-pause-symbolic",
                        _ => "media-playback-start-symbolic",
                    };
                    icons.push((icon, center(rect, BUTTON_ICON)));
                }
                Hit::Logout | Hit::Reboot | Hit::PowerOff | Hit::Cancel => {
                    let (label, icon, color) = match hit {
                        Hit::Logout => ("로그아웃", Some("system-log-out-symbolic"), RAISED),
                        Hit::Reboot => ("다시 시작", Some("system-reboot-symbolic"), RAISED),
                        Hit::PowerOff => ("전원 끄기", Some("system-shutdown-symbolic"), DANGER),
                        _ => ("취소", None, CARD),
                    };
                    let mut at = rect.loc + Point::from((PAD, rect.size.h / 2));
                    if let Some(icon) = icon {
                        icons.push((icon, Rectangle::new((at.x, at.y - BUTTON_ICON / 2).into(), (BUTTON_ICON, BUTTON_ICON).into())));
                        at.x += BUTTON_ICON + 12;
                    }
                    texts.push((label.to_owned(), FONT, at, WHITE, true));
                    if *hit != Hit::Cancel {
                        let hint = self.paint.label("길게 누르기", FONT_SMALL, DETAIL_ON, scale).size.w;
                        texts.push(("길게 누르기".to_owned(), FONT_SMALL, rect.loc + Point::from((rect.size.w - PAD - hint, rect.size.h / 2)), DETAIL_ON, true));
                    }
                    if let Some((_, p)) = hold.filter(|(h, _)| h == hit) {
                        fills.push((*rect, if *hit == Hit::PowerOff { HOLD_DANGER } else { ACCENT }, p));
                    }
                    shapes.push((*rect, POWER_H / 2, color));
                }
                Hit::Slider(_) => {}
            }
        }
        let held = self.shell.panel.cc.slider;
        let values = [self.providers.brightness().unwrap_or(0.5), self.providers.audio.volume.unwrap_or(0.0)];
        for (i, ((at, track), name)) in layout.sliders.iter().zip(SLIDERS).enumerate() {
            let value = held.filter(|h| h.0 == i).map_or(values[i], |h| h.1);
            let available = i == 0 || self.providers.audio.volume.is_some();
            let name = if i == 1 && self.providers.audio.muted { "음소거" } else { name };
            texts.push((name.to_owned(), FONT, *at, MUTED, true));
            let fill_w = ((track.size.w as f64 * value).round() as i32).max(track.size.h);
            if available {
                let knob = Rectangle::new((track.loc.x + fill_w - KNOB_D / 2, track.loc.y + TRACK_H / 2 - KNOB_D / 2).into(), (KNOB_D, KNOB_D).into());
                shapes.push((knob, KNOB_D / 2, WHITE));
                shapes.push((Rectangle::new(track.loc, (fill_w, track.size.h).into()), TRACK_H / 2, ACCENT));
            }
            shapes.push((*track, TRACK_H / 2, TRACK));
        }
        if let Some(card) = layout.media {
            shapes.push((card, 16, CARD));
        }

        let mut elements = Vec::new();
        if let Some((card, open)) = layout.sub {
            elements.extend(self.cc_sub_elements(renderer, scale, card, open));
        }
        if let (Some(card), Some(m)) = (layout.media, &media) {
            let text_w = card.size.w - 2 * PAD - 3 * (MEDIA_BUTTON + 4);
            let one = Block { width: text_w, lines: 1, bold: false };
            let title = if m.title.is_empty() { m.player.trim_start_matches("org.mpris.MediaPlayer2.").to_owned() } else { m.title.clone() };
            let label = self.paint.block(&title, FONT, WHITE, scale, one);
            elements.extend(label.element(renderer, card.loc + Point::from((PAD, card.size.h / 2 - 20)), scale, 1.0).map(ShellElement::Memory));
            if !m.artist.is_empty() {
                let label = self.paint.block(&m.artist, FONT_SMALL, MUTED, scale, one);
                elements.extend(label.element(renderer, card.loc + Point::from((PAD, card.size.h / 2 + 2)), scale, 1.0).map(ShellElement::Memory));
            }
        }
        for (text, size, at, color, center_y) in &texts {
            let label = self.paint.label(text, *size, *color, scale);
            let at = *at - Point::from((0, if *center_y { label.size.h / 2 } else { 0 }));
            elements.extend(label.element(renderer, at, scale, 1.0).map(ShellElement::Memory));
        }
        let px = (BUTTON_ICON as f64 * scale).round() as u32;
        for (name, rect) in icons {
            if let Some(icon) = self.icons.named(name, px).ready() {
                elements.extend(icon.element(renderer, rect, scale, 1.0).map(ShellElement::Memory));
            }
        }
        for (rect, color, p) in fills {
            elements.extend(crate::draw::progress_fill(&mut self.paint, renderer, rect, rect.size.h / 2, color, p, scale, 1.0));
        }
        for (rect, radius, color) in shapes {
            elements.extend(self.paint.rounded(rect.size, radius, color, scale).element(renderer, rect.loc, scale, 1.0).map(ShellElement::Memory));
        }
        elements
    }

    /// The keyboard tile's menu: one row, following the physical keyboard. Its words fade in
    /// as it opens.
    pub(super) fn cc_sub_elements<R>(&mut self, renderer: &mut R, scale: f64, card: Rectangle<i32, Logical>, open: f64) -> Vec<ShellElement<R>>
    where
        R: Renderer + ImportAll + ImportMem,
        R::TextureId: Clone + Send + 'static,
    {
        let alpha = ((open - 0.4) / 0.6).clamp(0.0, 1.0) as f32;
        let follow = self.settings.flag("keyboard.follow_physical");
        let mid = card.loc.y + card.size.h / 2;
        let mut elements = Vec::new();
        if alpha > 0.0 {
            let x = card.loc.x + PAD;
            let lines = [("물리 키보드 따라가기", FONT, WHITE, mid - 10), ("키보드가 연결돼 있으면 띄우지 않음", FONT_SMALL, MUTED, mid + 10)];
            for (text, size, color, y) in lines {
                let label = self.paint.label(text, size, color, scale);
                let at = Point::from((x, y - label.size.h / 2));
                elements.extend(label.element(renderer, at, scale, alpha).map(ShellElement::Memory));
            }
            let track = Rectangle::new((card.loc.x + card.size.w - PAD - SWITCH.0, mid - SWITCH.1 / 2).into(), SWITCH.into());
            let inset = (SWITCH.1 - SWITCH_KNOB) / 2;
            let kx = if follow { track.loc.x + track.size.w - inset - SWITCH_KNOB } else { track.loc.x + inset };
            let knob = Rectangle::new((kx, mid - SWITCH_KNOB / 2).into(), (SWITCH_KNOB, SWITCH_KNOB).into());
            for (rect, color) in [(knob, WHITE), (track, if follow { ACCENT } else { TRACK })] {
                let shape = self.paint.rounded(rect.size, rect.size.h / 2, color, scale);
                elements.extend(shape.element(renderer, rect.loc, scale, alpha).map(ShellElement::Memory));
            }
        }
        let shape = self.paint.rounded(card.size, 16.min(card.size.h / 2), CARD, scale);
        elements.extend(shape.element(renderer, card.loc, scale, 1.0).map(ShellElement::Memory));
        elements
    }
}
