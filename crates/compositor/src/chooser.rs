//! The screen sharing picker, xdg-desktop-portal-wlr's chooser (`subline msg choose-share`): a
//! sheet up from the bottom of the keyboard's display with each display as it looks and each
//! window by its app. It follows a finger pulling it down and springs back, or goes.

use std::time::Instant;

use smithay::{
    backend::renderer::element::{solid::SolidColorBuffer, utils::RescaleRenderElement},
    desktop::Window,
    input::keyboard::Keysym,
    output::Output,
    utils::{IsAlive, Logical, Point, Rectangle, Size, Transform},
};
use subline_gesture::{Axis, TouchEvent};
use subline_i18n::tr;
use subline_ipc::{ChooserCard, ChooserState, ShareTarget};

use crate::theme::{SPACE_L, SPACE_M, SPACE_S};
use crate::{
    capture::ReadBack,
    draw::{WindowApp, app_mark},
    home::Home,
    look::pal,
    motion::{Reveal, SETTLED},
    render::ShellElement,
    state::Subline,
    surfaces::{Cx, Draw, Fx, Here},
    text::Label,
    theme::{FONT, FONT_LABEL, FONT_SMALL, RADIUS, RADIUS_LARGE, RADIUS_SMALL},
    touch::TouchTrack,
};

const TITLE_H: i32 = 32;
const HEAD_H: i32 = 26;
const MAX_W: i32 = 760;
const THUMB: (i32, i32) = (192, 120);
const DISPLAY_CARD: (i32, i32) = (208, 168);
const WINDOW_CARD: (i32, i32) = (132, 124);
const ICON: i32 = 56;
/// The thumbnails' width in pixels.
const THUMB_PX: f64 = 384.0;
/// A release that would leave less than this much of the sheet up puts it away.
const STAYS: f64 = 2.0 / 3.0;
const BACKDROP: f32 = 0.45;
const GIVE: f64 = 0.04;

/// Told what was picked, or none; once.
pub type Answer = Box<dyn FnOnce(Option<ShareTarget>)>;

enum Of {
    Display(Output),
    Window(Window),
}

struct Card {
    target: ShareTarget,
    of: Of,
    label: String,
    thumb: Option<Label>,
}

struct SheetTouch {
    track: TouchTrack,
    from: f64,
    card: Option<usize>,
}

struct Open {
    output: Output,
    cards: Vec<Card>,
    at: usize,
    reveal: Reveal,
    stage: Stage,
    /// Displays whose picture is still to be taken.
    thumbs: Vec<Output>,
}

enum Stage {
    /// How to answer whoever asked (`who`), and the finger on the sheet if one is.
    Asking {
        answer: Answer,
        who: usize,
        touch: Option<SheetTouch>,
    },
    /// Answered: on its way down.
    Going,
}

#[derive(Default)]
pub struct Chooser {
    open: Option<Open>,
    backdrop: Option<SolidColorBuffer>,
    /// While a display's picture is taken for it.
    hidden: bool,
}

/// The sheet laid out on `view`, `bottom` kept clear under it, `shown` of the way up.
struct Sheet {
    rect: Rectangle<i32, Logical>,
    title: Point<i32, Logical>,
    heads: Vec<(Point<i32, Logical>, bool)>,
    cards: Vec<Rectangle<i32, Logical>>,
}

fn sheet(
    view: Rectangle<i32, Logical>,
    bottom: i32,
    displays: usize,
    windows: usize,
    shown: f64,
) -> Sheet {
    let w = (view.size.w - 2 * SPACE_L).min(MAX_W);
    let inner = w - 2 * SPACE_L;
    let mut y = SPACE_L + TITLE_H;
    let (mut heads, mut cards) = (Vec::new(), Vec::new());
    for (count, card, display) in [
        (displays, DISPLAY_CARD, true),
        (windows, WINDOW_CARD, false),
    ] {
        let card = Size::<i32, Logical>::from(card);
        if count == 0 {
            continue;
        }
        heads.push((Point::from((SPACE_L, y)), display));
        y += HEAD_H;
        let per = ((inner + SPACE_M) / (card.w + SPACE_M)).max(1) as usize;
        for i in 0..count {
            let (row, col) = ((i / per) as i32, (i % per) as i32);
            cards.push(Rectangle::new(
                (
                    SPACE_L + col * (card.w + SPACE_M),
                    y + row * (card.h + SPACE_M),
                )
                    .into(),
                card,
            ));
        }
        y += count.div_ceil(per) as i32 * (card.h + SPACE_M) - SPACE_M + SPACE_L;
    }
    let h = (y - SPACE_L + SPACE_L).min(view.size.h - 2 * SPACE_L);
    let rest = view.loc.y + view.size.h - bottom - SPACE_L - h;
    let away = (h + SPACE_L + bottom) as f64;
    let origin = Point::<i32, Logical>::from((
        view.loc.x + (view.size.w - w) / 2,
        rest + ((1.0 - shown) * away).round() as i32,
    ));
    Sheet {
        rect: Rectangle::new(origin, (w, h).into()),
        title: origin + Point::from((SPACE_L, SPACE_L)),
        heads: heads.into_iter().map(|(p, d)| (origin + p, d)).collect(),
        cards: cards
            .into_iter()
            .map(|r| Rectangle::new(origin + r.loc, r.size))
            .collect(),
    }
}

/// What a key does while the sheet is up: false for a modifier, which the keyboard needs.
pub fn key_while_open(sym: Keysym) -> Option<Key> {
    match sym {
        Keysym::Escape => Some(Key::Cancel),
        Keysym::Return | Keysym::KP_Enter => Some(Key::Pick),
        Keysym::Left | Keysym::Up | Keysym::ISO_Left_Tab => Some(Key::Step(-1)),
        Keysym::Right | Keysym::Down | Keysym::Tab => Some(Key::Step(1)),
        sym if (Keysym::Shift_L.raw()..=Keysym::Hyper_R.raw()).contains(&sym.raw())
            || sym == Keysym::ISO_Level3_Shift =>
        {
            None
        }
        _ => Some(Key::Swallow),
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Key {
    Step(isize),
    Pick,
    Cancel,
    Swallow,
}

impl Open {
    fn asking(&self) -> bool {
        matches!(self.stage, Stage::Asking { .. })
    }

    fn touch(&self) -> Option<&SheetTouch> {
        match &self.stage {
            Stage::Asking { touch, .. } => touch.as_ref(),
            Stage::Going => None,
        }
    }

    fn counts(&self) -> (usize, usize) {
        let displays = self
            .cards
            .iter()
            .filter(|c| matches!(c.of, Of::Display(_)))
            .count();
        (displays, self.cards.len() - displays)
    }

    fn sheet(&self, here: &Here, now: Instant) -> Sheet {
        let (displays, windows) = self.counts();
        sheet(
            here.viewport,
            here.insets.bottom,
            displays,
            windows,
            self.reveal.value(now),
        )
    }

    /// Answers, and the sheet goes down.
    fn answer(&mut self, target: Option<ShareTarget>, velocity: f64, now: Instant, omega: f64) {
        if let Stage::Asking { answer, .. } = std::mem::replace(&mut self.stage, Stage::Going) {
            tracing::info!(?target, "screen share picked");
            answer(target);
        }
        self.reveal.go(false, velocity, now, omega);
    }

    fn pick(&mut self, at: usize, now: Instant, omega: f64) {
        let target = self.cards.get(at).map(|c| c.target.clone());
        self.answer(target, 0.0, now, omega);
    }
}

impl Chooser {
    /// Up and not yet answered.
    pub fn is_open(&self) -> bool {
        self.open.as_ref().is_some_and(Open::asking)
    }

    /// Up and not yet answered on `output`.
    pub fn up_on(&self, output: &Output) -> bool {
        self.open
            .as_ref()
            .is_some_and(|o| o.asking() && &o.output == output)
    }

    pub fn animating(&self) -> bool {
        self.open.as_ref().is_some_and(|o| o.reveal.is_moving())
    }

    pub fn tick(&mut self, now: Instant) {
        if let Some(open) = &mut self.open
            && open.reveal.settled(now, SETTLED)
            && !open.asking()
            && open.reveal.target() == 0.0
        {
            self.open = None;
        }
    }

    pub fn claims(&self, output: &Output, event: TouchEvent) -> bool {
        let Some(open) = self.open.as_ref().filter(|o| o.asking()) else {
            return false;
        };
        match event {
            TouchEvent::Down { .. } => open.touch().is_none() && &open.output == output,
            TouchEvent::Motion { slot, .. } | TouchEvent::Up { slot } => {
                open.touch().is_some_and(|t| t.track.slot == slot)
            }
            TouchEvent::Cancel => open.touch().is_some(),
            TouchEvent::Frame => false,
        }
    }

    pub fn touch(&mut self, cx: &mut Cx, t_us: u64, event: TouchEvent) {
        let now = Instant::now();
        let omega = cx.config.spring_omega;
        let Some(open) = &mut self.open else { return };
        tracing::trace!(?event, "screen share picker touch");
        match event {
            TouchEvent::Down { slot, x, y } => {
                let pos = cx.at(x, y);
                let sheet = open.sheet(cx, now);
                let card = sheet.cards.iter().position(|r| r.to_f64().contains(pos));
                let from = open.reveal.value(now);
                let Stage::Asking { touch, .. } = &mut open.stage else {
                    return;
                };
                open.reveal.hold(from);
                *touch = Some(SheetTouch {
                    track: TouchTrack::new(slot, pos, cx.config.velocity_window_us),
                    from,
                    card,
                });
                cx.redraw();
            }
            TouchEvent::Motion { x, y, .. } => {
                let pos = cx.at(x, y);
                let threshold = cx.mm(cx.config.move_threshold_mm);
                let away = (open.sheet(cx, now).rect.size.h + SPACE_L + cx.insets.bottom) as f64;
                let Stage::Asking {
                    touch: Some(touch), ..
                } = &mut open.stage
                else {
                    return;
                };
                touch.track.last = pos;
                touch.track.lock_axis(threshold, Axis::Vertical);
                if touch.track.axis.is_some() {
                    touch.card = None;
                }
                if touch.track.axis == Some(Axis::Vertical) {
                    let raw = (touch.from - touch.track.moved().y / away).max(0.0);
                    touch.track.velocity.push(t_us, raw);
                    open.reveal.pull(raw, GIVE);
                    cx.redraw();
                }
            }
            TouchEvent::Up { .. } => {
                let Stage::Asking { touch, .. } = &mut open.stage else {
                    return;
                };
                let Some(touch) = touch.take() else {
                    return;
                };
                cx.redraw();
                match touch.track.axis {
                    None => {
                        let sheet = open.sheet(cx, now);
                        let start = touch.track.start;
                        if let Some(card) = touch
                            .card
                            .filter(|&c| sheet.cards[c].to_f64().contains(start))
                        {
                            cx.fx.push(Fx::Cue(crate::feedback::Cue::Tap));
                            open.pick(card, now, omega);
                        } else if !sheet.rect.to_f64().contains(start) {
                            open.answer(None, 0.0, now, omega);
                        } else {
                            open.reveal.aim(true, now, omega);
                        }
                    }
                    Some(Axis::Vertical) => {
                        let velocity = touch.track.velocity.velocity();
                        if open
                            .reveal
                            .opens(now, velocity, cx.config.projection_decel_s, STAYS)
                        {
                            open.reveal.go(true, velocity, now, omega);
                        } else {
                            open.answer(None, velocity, now, omega);
                        }
                    }
                    Some(Axis::Horizontal) => open.reveal.aim(true, now, omega),
                }
            }
            TouchEvent::Cancel => {
                if let Stage::Asking { touch, .. } = &mut open.stage {
                    *touch = None;
                }
                open.reveal.aim(true, now, omega);
                cx.redraw();
            }
            TouchEvent::Frame => {}
        }
    }

    pub fn render<R>(
        &mut self,
        cx: &Cx,
        draw: &mut Draw<R>,
        home: &mut Home,
    ) -> Vec<ShellElement<R>>
    where
        R: crate::bake::Bake,
    {
        let Some(open) = self
            .open
            .as_ref()
            .filter(|o| o.output == cx.output && !self.hidden)
        else {
            return Vec::new();
        };
        let Draw {
            renderer,
            paint,
            icons,
            scale,
        } = draw;
        let (renderer, scale) = (&mut **renderer, *scale);
        let now = cx.frame;
        let shown = open.reveal.value(now).clamp(0.0, 1.0) as f32;
        let sheet = open.sheet(cx, now);
        let mut elements = Vec::new();
        let title = paint.label(&tr!("share-title"), FONT, pal().white, scale);
        elements.extend(title.shell(renderer, sheet.title, scale, 1.0));
        for (at, display) in &sheet.heads {
            let head = paint.label(
                &if *display {
                    tr!("share-displays")
                } else {
                    tr!("share-windows")
                },
                FONT_LABEL,
                pal().faint,
                scale,
            );
            elements.extend(head.shell(renderer, *at, scale, 1.0));
        }
        let bottom = sheet.rect.loc.y + sheet.rect.size.h;
        let mut backs = Vec::new();
        for (i, (card, rect)) in open.cards.iter().zip(&sheet.cards).enumerate() {
            if rect.loc.y + rect.size.h > bottom - SPACE_S {
                continue;
            }
            let pressed = open.touch().is_some_and(|t| t.card == Some(i));
            let label_w = rect.size.w - 12;
            let text = paint.fit(&card.label, FONT_SMALL, label_w);
            let label = paint.label(&text, FONT_SMALL, pal().white, scale);
            let below = |h: i32| {
                Point::from((
                    rect.loc.x + (rect.size.w - label.size.w) / 2,
                    rect.loc.y + h,
                ))
            };
            match &card.of {
                Of::Display(_) => {
                    let thumb_box = Size::<i32, Logical>::from(THUMB);
                    let frame = Rectangle::new(
                        rect.loc + Point::from(((rect.size.w - thumb_box.w) / 2, 8)),
                        thumb_box,
                    );
                    elements.extend(label.shell(renderer, below(8 + thumb_box.h + 12), scale, 1.0));
                    if let Some(thumb) = &card.thumb {
                        let k = (thumb_box.w as f64 / thumb.size.w as f64)
                            .min(thumb_box.h as f64 / thumb.size.h as f64);
                        let size = Size::from((
                            (thumb.size.w as f64 * k).round() as i32,
                            (thumb.size.h as f64 * k).round() as i32,
                        ));
                        let at = frame.loc
                            + Point::from(((thumb_box.w - size.w) / 2, (thumb_box.h - size.h) / 2));
                        elements.extend(thumb.shell_sized(renderer, at, size, scale, 1.0));
                    }
                    elements.extend(
                        paint
                            .rounded(thumb_box, RADIUS_SMALL / 2, pal().hole, scale)
                            .shell(renderer, frame.loc, scale, 1.0),
                    );
                }
                Of::Window(window) => {
                    let info = crate::ipc::ipc_window(window);
                    let app_id = info.app_id.unwrap_or_default();
                    let app = WindowApp::of(home, icons, &app_id);
                    let icon_rect = Rectangle::new(
                        rect.loc + Point::from(((rect.size.w - ICON) / 2, 14)),
                        (ICON, ICON).into(),
                    );
                    elements.extend(label.shell(renderer, below(14 + ICON + 14), scale, 1.0));
                    elements.extend(app_mark(
                        paint,
                        renderer,
                        app.icon(icons, ICON, scale),
                        Some(app.initial()),
                        icon_rect,
                        scale,
                        1.0,
                    ));
                }
            }
            let color = if pressed || (i == open.at && open.touch().is_none()) {
                pal().raised
            } else {
                pal().hole
            };
            backs.push((*rect, color));
        }
        for (rect, color) in backs {
            elements.extend(
                paint
                    .rounded(rect.size, RADIUS, color, scale)
                    .shell(renderer, rect.loc, scale, 1.0),
            );
        }
        elements.extend(
            paint
                .rounded(sheet.rect.size, RADIUS_LARGE, pal().osd_bg, scale)
                .shell(renderer, sheet.rect.loc, scale, 1.0),
        );
        let backdrop = self
            .backdrop
            .get_or_insert_with(|| SolidColorBuffer::new((1, 1), [0.0; 4]));
        elements.push(ShellElement::Solid(crate::draw::solid(
            backdrop,
            cx.viewport,
            [0.0, 0.0, 0.0, BACKDROP * shown],
            scale,
            1.0,
        )));
        elements
    }

    pub fn state(&self, here: &Here, now: Instant) -> Option<ChooserState> {
        let open = self.open.as_ref().filter(|o| o.asking())?;
        let sheet = open.sheet(here, now);
        let corner = here.viewport.loc;
        let cards = open
            .cards
            .iter()
            .zip(&sheet.cards)
            .map(|(c, r)| ChooserCard {
                target: c.target.clone(),
                label: c.label.clone(),
                rect: [r.loc.x - corner.x, r.loc.y - corner.y, r.size.w, r.size.h],
            })
            .collect();
        Some(ChooserState {
            output: open.output.name(),
            cards,
            at: open.at,
            shown: (open.reveal.value(now).max(0.0) * 1000.0).round() as u32,
        })
    }
}

impl Subline {
    /// Puts the sheet up for whoever `who` is (one asker at a time), with what was asked for.
    pub fn chooser_open(
        &mut self,
        displays: bool,
        windows: bool,
        answer: Answer,
        who: usize,
    ) -> Result<(), String> {
        if self.lock.locked() {
            return Err("the session is locked".into());
        }
        if self.chooser.is_open() {
            return Err("the screen sharing picker is up already".into());
        }
        if self.picker.is_open() {
            return Err("the colour picker is up".into());
        }
        if !displays && !windows {
            return Err("nothing to pick from".into());
        }
        let output = self
            .current_output()
            .or(self.main_output())
            .cloned()
            .ok_or("no display")?;
        let mut cards = Vec::new();
        if displays {
            for d in &self.displays.list {
                let o = &d.output;
                cards.push(Card {
                    target: ShareTarget::Display(o.name()),
                    of: Of::Display(o.clone()),
                    label: o.name(),
                    thumb: None,
                });
            }
        }
        if windows {
            for (window, id) in self.foreign_toplevel_ids() {
                let info = crate::ipc::ipc_window(&window);
                let label = info
                    .title
                    .filter(|t| !t.is_empty())
                    .or(info.app_id)
                    .unwrap_or_default();
                cards.push(Card {
                    target: ShareTarget::Window(id),
                    of: Of::Window(window),
                    label,
                    thumb: None,
                });
            }
        }
        let thumbs: Vec<Output> = cards
            .iter()
            .filter_map(|c| {
                if let Of::Display(o) = &c.of {
                    Some(o.clone())
                } else {
                    None
                }
            })
            .collect();
        let mut reveal = Reveal::at(0.0);
        reveal.aim(true, Instant::now(), self.recognizer.config.spring_omega);
        self.switcher_cancel();
        self.chooser.open = Some(Open {
            output,
            cards,
            at: 0,
            reveal,
            stage: Stage::Asking {
                answer,
                who,
                touch: None,
            },
            thumbs: thumbs.clone(),
        });
        for o in &thumbs {
            self.queue_redraw(o);
        }
        self.request_redraw();
        Ok(())
    }

    /// Whoever asked is gone: the sheet goes.
    pub fn chooser_gone(&mut self, who: usize) {
        if self
            .chooser
            .open
            .as_ref()
            .is_some_and(|o| matches!(o.stage, Stage::Asking { who: w, .. } if w == who))
        {
            self.chooser_cancel();
        }
    }

    pub fn chooser_cancel(&mut self) {
        let omega = self.recognizer.config.spring_omega;
        if let Some(open) = self.chooser.open.as_mut().filter(|o| o.asking()) {
            open.answer(None, 0.0, Instant::now(), omega);
            self.request_redraw();
        }
    }

    /// A key while the sheet is up; whether it is taken.
    pub fn chooser_key(&mut self, sym: Keysym) -> bool {
        let omega = self.recognizer.config.spring_omega;
        let Some(key) = key_while_open(sym) else {
            return false;
        };
        let Some(open) = self.chooser.open.as_mut() else {
            return false;
        };
        let now = Instant::now();
        match key {
            Key::Step(by) => open.at = crate::switcher::step(open.at, open.cards.len(), by),
            Key::Pick => open.pick(open.at, now, omega),
            Key::Cancel => open.answer(None, 0.0, now, omega),
            Key::Swallow => {}
        }
        self.request_redraw();
        true
    }

    /// Once a frame: the sheet goes when the lock comes, or when its display or the windows go.
    pub fn chooser_tick(&mut self, now: Instant) {
        let gone = self.chooser.open.as_ref().is_some_and(|o| {
            self.displays.index(&o.output).is_none()
                || o.cards.iter().any(|c| match &c.of {
                    Of::Window(w) => !w.alive(),
                    Of::Display(d) => self.displays.index(d).is_none(),
                })
        });
        if gone && let Some(open) = &mut self.chooser.open {
            open.cards.retain(|c| match &c.of {
                Of::Window(w) => w.alive(),
                Of::Display(d) => self.displays.index(d).is_some(),
            });
            open.at = open.at.min(open.cards.len().saturating_sub(1));
            if self.displays.index(&open.output).is_none() || open.cards.is_empty() {
                self.chooser_cancel();
            }
        }
        if self.lock.locked() {
            self.chooser_cancel();
        }
        self.chooser.tick(now);
    }

    pub fn chooser_state(&self) -> Option<ChooserState> {
        let open = self.chooser.open.as_ref()?;
        let here = self
            .displays
            .index(&open.output)
            .and_then(|i| self.here(i))?;
        self.chooser.state(&here, Instant::now())
    }

    /// Whether `output`'s frame is to take its picture for the sheet first.
    pub fn chooser_thumb_due(&mut self, output: &Output) -> bool {
        let Some(open) = &mut self.chooser.open else {
            return false;
        };
        let Some(i) = open.thumbs.iter().position(|o| o == output) else {
            return false;
        };
        open.thumbs.swap_remove(i);
        true
    }

    /// `output` as it looks without the sheet, made small for its card.
    pub fn chooser_thumb_with<R: ReadBack>(&mut self, renderer: &mut R, output: &Output) {
        let Some(view) = self.space.output_geometry(output) else {
            return;
        };
        let scale = output.current_scale().fractional_scale();
        self.chooser.hidden = true;
        let elements = self.output_elements(
            renderer,
            output,
            scale,
            subline_ipc::Rendition::Clean { cursor: false },
        );
        self.chooser.hidden = false;
        let k = THUMB_PX / (view.size.w as f64 * scale);
        let px = Size::from((
            (view.size.w as f64 * scale * k).round() as i32,
            (view.size.h as f64 * scale * k).round() as i32,
        ));
        let small: Vec<_> = elements
            .into_iter()
            .map(|e| RescaleRenderElement::from_element(e, Point::default(), k))
            .collect();
        let rgba = match renderer.read_back(px, scale, Transform::Normal, &small) {
            Ok(rgba) => rgba,
            Err(err) => return tracing::warn!(%err, "screen share picker: no picture"),
        };
        let bgra: Vec<u8> = rgba
            .as_chunks::<4>()
            .0
            .iter()
            .flat_map(|p| [p[2], p[1], p[0], 0xff])
            .collect();
        let size = Size::from((
            (px.w as f64 / 2.0).round() as i32,
            (px.h as f64 / 2.0).round() as i32,
        ));
        let Some(open) = &mut self.chooser.open else {
            return;
        };
        if let Some(card) = open
            .cards
            .iter_mut()
            .find(|c| matches!(&c.of, Of::Display(o) if o == output))
        {
            card.thumb = Some(Label::from_pixels(&bgra, (px.w, px.h), size));
        }
        let shown = open.output.clone();
        self.queue_redraw(&shown);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_sheet_rests_at_the_bottom_and_wraps_its_cards() {
        let view = Rectangle::new((0, 0).into(), (952, 1520).into());
        let up = sheet(view, 0, 2, 7, 1.0);
        assert_eq!(
            up.rect.loc.y + up.rect.size.h,
            1520 - SPACE_L,
            "on the bottom margin"
        );
        assert_eq!(up.cards.len(), 9);
        assert_eq!(up.cards[0].loc.y, up.cards[1].loc.y, "displays in a row");
        assert!(
            up.cards[2].loc.y > up.cards[0].loc.y + DISPLAY_CARD.1,
            "windows below them"
        );
        let per = up
            .cards
            .iter()
            .skip(2)
            .filter(|c| c.loc.y == up.cards[2].loc.y)
            .count();
        assert_eq!(per, 5, "as many as fit across");
        assert!(up.cards.iter().all(|c| up.rect.contains_rect(*c)));
        let down = sheet(view, 0, 2, 7, 0.0);
        assert!(down.rect.loc.y >= 1520, "away under the bottom");
    }

    #[test]
    fn keys_while_up() {
        assert_eq!(key_while_open(Keysym::Escape), Some(Key::Cancel));
        assert_eq!(key_while_open(Keysym::Return), Some(Key::Pick));
        assert_eq!(key_while_open(Keysym::Tab), Some(Key::Step(1)));
        assert_eq!(key_while_open(Keysym::Shift_L), None);
        assert_eq!(key_while_open(Keysym::a), Some(Key::Swallow));
    }
}
