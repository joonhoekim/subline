//! The media tab: the active player's art, track and position, its buttons, and the other
//! players to switch to.

use std::{
    sync::Arc,
    time::{Duration, Instant},
};

use smithay::{
    backend::renderer::{ImportAll, ImportMem, Renderer},
    utils::{Logical, Point, Rectangle, Size},
};

use super::PageInput;
use crate::icons::Icon;
use crate::picture::{Pixels, shrink};
use crate::providers::{MediaCommand, Player};
use crate::theme::{ACCENT, DIM_COOL, FONT, FONT_SMALL, MUTED, RADIUS, RAISED, TRACK, WHITE};
use crate::{render::ShellElement, state::Subline, text::Block};

const PAD: i32 = 16;
pub(super) const ART: i32 = 96;
const ART_GAP: i32 = 14;
const TITLE_FONT: f32 = 18.0;
const TRACK_H: i32 = 6;
const KNOB: i32 = 16;
/// The position bar takes a finger this tall, around the track.
pub(super) const SEEK_H: i32 = 32;
const TIMES_H: i32 = 18;
const BUTTON: i32 = 52;
const PLAY: i32 = 64;
const BUTTON_GAP: i32 = 28;
const ICON: i32 = 24;
const OTHERS_H: i32 = 26;
pub(super) const ROW_H: i32 = 48;
const ROW_ICON: i32 = 28;
const EMPTY_H: i32 = 96;
/// A position asked for is shown until the player tells where it is, or this long.
const SENT_FOR: Duration = Duration::from_millis(1500);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Hit {
    /// The art and the words beside it: the player is brought forward.
    Art,
    Seek,
    Previous,
    PlayPause,
    Next,
    /// One of the other players, in the order shown.
    Player(usize),
}

pub(super) struct Layout {
    pub(super) size: Size<i32, Logical>,
    pub(super) art: Rectangle<i32, Logical>,
    /// Where the title, artist and album go, beside the art.
    pub(super) words: Rectangle<i32, Logical>,
    pub(super) track: Rectangle<i32, Logical>,
    pub(super) times: i32,
    pub(super) hits: Vec<(Rectangle<i32, Logical>, Hit)>,
    pub(super) others: Option<i32>,
}

/// Top-left at `loc`, with `others` other players listed under the buttons.
pub(super) fn layout(loc: Point<i32, Logical>, width: i32, others: usize) -> Layout {
    let (x, inner) = (loc.x + PAD, width - 2 * PAD);
    let mut hits = Vec::new();
    let mut y = loc.y + PAD;
    let art = Rectangle::new((x, y).into(), (ART, ART).into());
    let words = Rectangle::new((x + ART + ART_GAP, y).into(), (inner - ART - ART_GAP, ART).into());
    hits.push((Rectangle::new(art.loc, (inner, ART).into()), Hit::Art));
    y += ART + PAD;
    let track = Rectangle::new((x, y + (SEEK_H - TRACK_H) / 2).into(), (inner, TRACK_H).into());
    hits.push((Rectangle::new((x - KNOB, y).into(), (inner + 2 * KNOB, SEEK_H).into()), Hit::Seek));
    y += SEEK_H;
    let times = y + TIMES_H / 2;
    y += TIMES_H + 8;
    let mid = loc.x + width / 2;
    let row = y + (PLAY - BUTTON) / 2;
    hits.push((Rectangle::new((mid - PLAY / 2 - BUTTON_GAP - BUTTON, row).into(), (BUTTON, BUTTON).into()), Hit::Previous));
    hits.push((Rectangle::new((mid - PLAY / 2, y).into(), (PLAY, PLAY).into()), Hit::PlayPause));
    hits.push((Rectangle::new((mid + PLAY / 2 + BUTTON_GAP, row).into(), (BUTTON, BUTTON).into()), Hit::Next));
    y += PLAY + PAD;
    let mut list = None;
    if others > 0 {
        list = Some(y + OTHERS_H / 2);
        y += OTHERS_H;
        for i in 0..others {
            hits.push((Rectangle::new((x, y).into(), (inner, ROW_H).into()), Hit::Player(i)));
            y += ROW_H;
        }
        y += PAD / 2;
    }
    Layout { size: (width, y - loc.y).into(), art, words, track, times, hits, others: list }
}

/// Where a finger at `x` puts the position, 0..1 of the track.
pub(super) fn seek_fraction(track: Rectangle<i32, Logical>, x: f64) -> f64 {
    ((x - track.loc.x as f64) / track.size.w.max(1) as f64).clamp(0.0, 1.0)
}

/// [µs] as "1:05", or "1:02:03" from an hour.
pub(super) fn clock(us: i64) -> String {
    let s = us.max(0) / 1_000_000;
    if s >= 3600 { format!("{}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60) } else { format!("{}:{:02}", s / 60, s % 60) }
}

struct MediaTouch {
    hit: Option<Hit>,
    start: Point<f64, Logical>,
    moved: bool,
}

/// A display's media tab as it is shown and touched there.
#[derive(Default)]
pub struct MediaView {
    touch: Option<MediaTouch>,
    /// The position bar held, 0..1.
    seek: Option<f64>,
    /// A position asked for [µs], and when.
    sent: Option<(i64, Instant)>,
    /// The art, shrunk for the size it was last drawn at (device px).
    art: Option<(Arc<Pixels>, u32, Icon)>,
    wake: Option<Instant>,
}

impl Subline {
    fn media_others(&self) -> Vec<Player> {
        let Some(active) = self.providers.active_player() else { return Vec::new() };
        self.providers.media.others(active).cloned().collect()
    }

    pub(super) fn media_size(&mut self) -> Size<i32, Logical> {
        let width = self.notes_width();
        if self.providers.active_player().is_none() {
            return (width, EMPTY_H).into();
        }
        layout(Point::from((0, 0)), width, self.media_others().len()).size
    }

    fn media_layout(&mut self) -> Option<Layout> {
        self.providers.active_player()?;
        let rect = self.page_rect(super::PageId::Media)?;
        Some(layout(rect.loc, rect.size.w, self.media_others().len()))
    }

    fn media_hit(&mut self, pos: Point<f64, Logical>) -> Option<Hit> {
        self.media_layout()?.hits.iter().find(|(r, _)| r.to_f64().contains(pos)).map(|(_, h)| *h)
    }

    /// Where the track is [µs]: held, asked for, or as the player goes.
    fn media_position(&self, player: &Player, now: Instant) -> i64 {
        let length = player.length.unwrap_or(0);
        if let Some(f) = self.desk.shell.panel.media.seek {
            return (f * length as f64) as i64;
        }
        match self.desk.shell.panel.media.sent {
            Some((at, when)) if now.saturating_duration_since(when) < SENT_FOR => {
                let gone = if player.playing() { now.saturating_duration_since(when).as_micros() as i64 } else { 0 };
                (at + gone).min(length.max(at))
            }
            _ => player.position(now),
        }
    }

    /// True while it keeps the finger: the position bar holds it from the first touch; a tap
    /// acts on lifting.
    pub(super) fn media_input(&mut self, input: PageInput) -> bool {
        match input {
            PageInput::Down { pos, .. } => {
                let hit = self.media_hit(pos);
                self.desk.shell.panel.media.touch = Some(MediaTouch { hit, start: pos, moved: false });
                if hit == Some(Hit::Seek) {
                    self.media_seek(pos.x);
                }
                true
            }
            PageInput::Motion { pos, .. } => {
                let threshold = self.mm(self.recognizer.config.move_threshold_mm);
                let Some(touch) = &mut self.desk.shell.panel.media.touch else { return false };
                let d = pos - touch.start;
                touch.moved |= d.x.hypot(d.y) > threshold;
                if self.desk.shell.panel.media.seek.is_some() {
                    self.media_seek(pos.x);
                    return true;
                }
                false
            }
            PageInput::Up { panel_moved, .. } => {
                let Some(touch) = self.desk.shell.panel.media.touch.take() else { return false };
                if let Some(f) = self.desk.shell.panel.media.seek.take() {
                    let length = self.providers.active_player().and_then(|p| p.length).unwrap_or(0);
                    if length > 0 {
                        let position = (f * length as f64) as i64;
                        self.desk.shell.panel.media.sent = Some((position, Instant::now()));
                        self.providers.media_command(MediaCommand::SetPosition(position));
                    }
                    self.request_redraw();
                    return true;
                }
                if panel_moved || touch.moved {
                    return false;
                }
                match touch.hit {
                    Some(Hit::Art) => self.providers.media_command(MediaCommand::Raise),
                    Some(Hit::Previous) => self.providers.media_command(MediaCommand::Previous),
                    Some(Hit::PlayPause) => self.providers.media_command(MediaCommand::PlayPause),
                    Some(Hit::Next) => self.providers.media_command(MediaCommand::Next),
                    Some(Hit::Player(i)) => {
                        if let Some(p) = self.media_others().get(i) {
                            self.providers.choose_player(&p.player);
                        }
                    }
                    Some(Hit::Seek) | None => return false,
                }
                self.request_redraw();
                true
            }
            PageInput::Cancel => {
                self.desk.shell.panel.media.touch = None;
                self.desk.shell.panel.media.seek = None;
                true
            }
            PageInput::Scroll { .. } | PageInput::Key { .. } => false,
        }
    }

    fn media_seek(&mut self, x: f64) {
        let Some(layout) = self.media_layout() else { return };
        self.desk.shell.panel.media.seek = Some(seek_fraction(layout.track, x));
        self.request_redraw();
    }

    /// A tab out of sight lets go of its finger; a position asked for is forgotten in time.
    pub(super) fn media_tick(&mut self, now: Instant) {
        for panel in self.panels_mut() {
            if !panel.showing(super::PageId::Media) {
                panel.media.touch = None;
                panel.media.seek = None;
            }
            if panel.media.sent.is_some_and(|(_, when)| now.saturating_duration_since(when) >= SENT_FOR) {
                panel.media.sent = None;
            }
        }
    }

    pub(super) fn media_elements<R>(&mut self, renderer: &mut R, scale: f64, rect: Rectangle<i32, Logical>) -> Vec<ShellElement<R>>
    where
        R: Renderer + ImportAll + ImportMem,
        R::TextureId: Clone + Send + 'static,
    {
        let mut elements = Vec::new();
        let Some(player) = self.providers.active_player().cloned() else {
            let l = self.paint.label("재생 중인 미디어가 없어요", FONT, DIM_COOL, scale);
            let at = rect.loc + Point::from(((rect.size.w - l.size.w) / 2, (EMPTY_H - l.size.h) / 2));
            elements.extend(l.element(renderer, at, scale, 1.0).map(ShellElement::Memory));
            return elements;
        };
        let others = self.media_others();
        let layout = layout(rect.loc, rect.size.w, others.len());
        let now = self.frame;
        let mut shapes: Vec<(Rectangle<i32, Logical>, i32, [u8; 4])> = Vec::new();

        let words = layout.words;
        let title = if player.title.is_empty() { player.name() } else { player.title.clone() };
        let mut y = words.loc.y;
        let block = |lines, bold| Block { width: words.size.w, lines, bold };
        for (text, size, color, b) in [(title.as_str(), TITLE_FONT, WHITE, block(2, true)), (player.artist.as_str(), FONT, WHITE, block(1, false)), (player.album.as_str(), FONT_SMALL, MUTED, block(1, false))] {
            if text.is_empty() {
                continue;
            }
            let h = self.paint.measure(text, size, b).h;
            let label = self.paint.block(text, size, color, scale, b);
            elements.extend(label.element(renderer, Point::from((words.loc.x, y)), scale, 1.0).map(ShellElement::Memory));
            y += h + 4;
        }
        let name = self.paint.label(&player.name(), FONT_SMALL, DIM_COOL, scale);
        let at = Point::from((words.loc.x, words.loc.y + words.size.h - name.size.h));
        if at.y >= y {
            elements.extend(name.element(renderer, at, scale, 1.0).map(ShellElement::Memory));
        }
        elements.extend(self.media_art_elements(renderer, scale, &player, layout.art));

        let length = player.length.filter(|l| *l > 0);
        let position = self.media_position(&player, now);
        let fraction = length.map_or(0.0, |l| position as f64 / l as f64).clamp(0.0, 1.0);
        let track = layout.track;
        if length.is_some() {
            let fill = ((track.size.w as f64 * fraction).round() as i32).max(TRACK_H);
            let knob = Rectangle::new((track.loc.x + fill - KNOB / 2, track.loc.y + TRACK_H / 2 - KNOB / 2).into(), (KNOB, KNOB).into());
            shapes.push((knob, KNOB / 2, WHITE));
            shapes.push((Rectangle::new(track.loc, (fill, TRACK_H).into()), TRACK_H / 2, ACCENT));
        }
        shapes.push((track, TRACK_H / 2, TRACK));
        let times = [(clock(position), false), (length.map_or_else(|| "--:--".to_owned(), clock), true)];
        for (text, right) in times {
            let l = self.paint.label(&text, FONT_SMALL, MUTED, scale);
            let x = if right { track.loc.x + track.size.w - l.size.w } else { track.loc.x };
            elements.extend(l.element(renderer, Point::from((x, layout.times - l.size.h / 2)), scale, 1.0).map(ShellElement::Memory));
        }

        let mut icons: Vec<(&str, Rectangle<i32, Logical>)> = Vec::new();
        let center = |r: &Rectangle<i32, Logical>, side: i32| Rectangle::new((r.loc.x + (r.size.w - side) / 2, r.loc.y + (r.size.h - side) / 2).into(), (side, side).into());
        for (r, hit) in &layout.hits {
            let (icon, color) = match hit {
                Hit::Previous => ("media-skip-backward-symbolic", RAISED),
                Hit::Next => ("media-skip-forward-symbolic", RAISED),
                Hit::PlayPause if player.playing() => ("media-playback-pause-symbolic", ACCENT),
                Hit::PlayPause => ("media-playback-start-symbolic", ACCENT),
                _ => continue,
            };
            icons.push((icon, center(r, ICON)));
            shapes.push((*r, r.size.w / 2, color));
        }
        let px = (ICON as f64 * scale).round() as u32;
        for (name, r) in icons {
            if let Some(icon) = self.icons.named(name, px).ready() {
                elements.extend(icon.element(renderer, r, scale, 1.0).map(ShellElement::Memory));
            }
        }

        if let Some(mid) = layout.others {
            let l = self.paint.label("다른 플레이어", FONT_SMALL, MUTED, scale);
            elements.extend(l.element(renderer, Point::from((track.loc.x, mid - l.size.h / 2)), scale, 1.0).map(ShellElement::Memory));
            for (r, hit) in &layout.hits {
                let Hit::Player(i) = *hit else { continue };
                let Some(p) = others.get(i) else { continue };
                let icon = Rectangle::new((r.loc.x + 8, r.loc.y + (r.size.h - ROW_ICON) / 2).into(), (ROW_ICON, ROW_ICON).into());
                elements.extend(self.app_mark_elements(renderer, scale, p, icon));
                let text_x = icon.loc.x + ROW_ICON + 12;
                let text_w = r.loc.x + r.size.w - 8 - text_x;
                let one = Block { width: text_w, lines: 1, bold: false };
                let state = if p.playing() { "재생 중" } else { "일시 정지" };
                let detail = if p.title.is_empty() { state.to_owned() } else { format!("{} · {state}", p.title) };
                let lines = [(p.name(), FONT, WHITE, r.loc.y + r.size.h / 2 - 10), (detail, FONT_SMALL, MUTED, r.loc.y + r.size.h / 2 + 10)];
                for (text, size, color, mid) in lines {
                    let l = self.paint.block(&text, size, color, scale, one);
                    let at = Point::from((text_x, mid - l.size.h / 2));
                    elements.extend(l.element(renderer, at, scale, 1.0).map(ShellElement::Memory));
                }
                shapes.push((*r, RADIUS, RAISED));
            }
        }

        for (r, radius, color) in shapes {
            elements.extend(self.paint.rounded(r.size, radius, color, scale).element(renderer, r.loc, scale, 1.0).map(ShellElement::Memory));
        }
        if player.playing() {
            let into = position.rem_euclid(1_000_000) as u64;
            let next = now + Duration::from_micros(1_000_000 - into);
            if self.desk.shell.panel.media.wake.is_none_or(|w| w <= now) {
                self.desk.shell.panel.media.wake = Some(next);
                self.wake_at(next);
            }
        }
        elements
    }

    /// The album art, else the player's icon, else its initial on its colour.
    fn media_art_elements<R>(&mut self, renderer: &mut R, scale: f64, player: &Player, rect: Rectangle<i32, Logical>) -> Vec<ShellElement<R>>
    where
        R: Renderer + ImportAll + ImportMem,
        R::TextureId: Clone + Send + 'static,
    {
        let Some(art) = &player.art else { return self.app_mark_elements(renderer, scale, player, rect) };
        let px = (rect.size.w as f64 * scale).round() as u32;
        let view = &mut self.desk.shell.panel.media;
        if view.art.as_ref().is_none_or(|(kept, at, _)| !Arc::ptr_eq(kept, art) || *at != px) {
            let (pixels, w, h) = &**art;
            let (bgra, w, h) = shrink(pixels, *w, *h, px);
            view.art = Some((art.clone(), px, Icon::from_pixels(&bgra, w, h)));
        }
        let icon = &view.art.as_ref().unwrap().2;
        let (w, h) = icon.pixels();
        let k = rect.size.w as f64 / w.max(h) as f64;
        let size = Size::from(((w as f64 * k).round() as i32, (h as f64 * k).round() as i32));
        let at = rect.loc + Point::from(((rect.size.w - size.w) / 2, (rect.size.h - size.h) / 2));
        icon.element(renderer, Rectangle::new(at, size), scale, 1.0).map(ShellElement::Memory).into_iter().collect()
    }

    fn app_mark_elements<R>(&mut self, renderer: &mut R, scale: f64, player: &Player, rect: Rectangle<i32, Logical>) -> Vec<ShellElement<R>>
    where
        R: Renderer + ImportAll + ImportMem,
        R::TextureId: Clone + Send + 'static,
    {
        let mut elements = Vec::new();
        let px = (rect.size.w as f64 * scale).round() as u32;
        let app = player.app_id();
        if let Some(icon) = self.icons.get(&app, px).ready() {
            elements.extend(icon.element(renderer, rect, scale, 1.0).map(ShellElement::Memory));
            return elements;
        }
        let name = player.name();
        let initial: String = name.chars().next().map(|c| c.to_uppercase().collect()).unwrap_or_default();
        let size = (rect.size.h as f32 * 0.45).max(FONT_SMALL);
        let label = self.paint.label(&initial, size, WHITE, scale);
        let at = rect.loc + Point::from(((rect.size.w - label.size.w) / 2, (rect.size.h - label.size.h) / 2));
        elements.extend(label.element(renderer, at, scale, 1.0).map(ShellElement::Memory));
        let color = crate::icons::app_color(Some(&name)).map(|c| (c * 255.0) as u8);
        elements.extend(self.paint.rounded(rect.size, rect.size.w / 5, color, scale).element(renderer, rect.loc, scale, 1.0).map(ShellElement::Memory));
        elements
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_tab_lays_out_top_down() {
        let l = layout(Point::from((100, 50)), 504, 2);
        assert_eq!(l.art, Rectangle::new((116, 66).into(), (ART, ART).into()));
        let hit = |h| l.hits.iter().find(|(_, x)| *x == h).unwrap().0;
        assert!(hit(Hit::Seek).contains(l.track.loc), "the bar takes a finger around its track");
        assert!(hit(Hit::Seek).loc.y >= l.art.loc.y + ART);
        let (prev, play, next) = (hit(Hit::Previous), hit(Hit::PlayPause), hit(Hit::Next));
        assert_eq!(play.loc.x + PLAY / 2, 100 + 504 / 2, "play in the middle");
        assert!(prev.loc.x + prev.size.w < play.loc.x && play.loc.x + play.size.w < next.loc.x);
        assert_eq!(hit(Hit::Player(1)).loc.y, hit(Hit::Player(0)).loc.y + ROW_H);
        assert_eq!(l.size.h, hit(Hit::Player(1)).loc.y + ROW_H + PAD / 2 - 50);
        let alone = layout(Point::from((100, 50)), 504, 0);
        assert!(alone.others.is_none());
        assert_eq!(alone.size.h, l.size.h - OTHERS_H - 2 * ROW_H - PAD / 2);
    }

    #[test]
    fn seeking_follows_the_finger_along_the_track() {
        let track = Rectangle::new((116, 200).into(), (472, TRACK_H).into());
        assert_eq!(seek_fraction(track, 116.0), 0.0);
        assert_eq!(seek_fraction(track, 116.0 + 118.0), 0.25);
        assert_eq!(seek_fraction(track, 10.0), 0.0, "before the start is the start");
        assert_eq!(seek_fraction(track, 900.0), 1.0);
        assert_eq!(clock(65_400_000), "1:05");
        assert_eq!(clock(3_723_000_000), "1:02:03");
        assert_eq!(clock(-5), "0:00");
    }
}
