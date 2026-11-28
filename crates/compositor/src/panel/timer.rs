//! The timer tab: the time to set in big figures, the presets and a minute either way, start;
//! the timers running, and the stopwatch.

use std::time::{Duration, Instant};

use smithay::{
    input::keyboard::Keysym,
    utils::{Logical, Point, Rectangle, Size},
};
use subline_i18n::tr;
use subline_ipc::CountdownCommand;

use super::ongoing::{Button, Spot, buttons, press, row_elements, row_name};
use super::{PageInput, PageKit, Panel};
use crate::look::pal;
use crate::motion::Scroller;
use crate::notify::{LIST_PAD, notes_width};
use crate::ongoing::{Fine, OngoingRow, TimerRow};
use crate::theme::{FONT, ROW, SPACE_M, SPACE_S, SPACE_XS};
use crate::{
    render::ShellElement,
    surfaces::{Cx, Draw, Fx},
    text::Paint,
    touch::TouchTrack,
};
use subline_gesture::Axis;

/// The presets, in minutes.
const PRESETS: [u64; 8] = [1, 3, 5, 10, 15, 25, 30, 60];
/// The presets go four to a row, or all on one where each is still this wide.
const PRESET_MIN_W: i32 = 76;
/// What ±1 min keeps the set time within, in minutes.
const MINUTES: (u64, u64) = (1, 99);
/// The set time's figures: a seventh of their height.
const PITCH: f64 = 8.0;
/// "Start" while no more timers fit.
const FULL_ALPHA: f32 = 0.4;

/// What the timer tab keeps on a display: the time set (until then the last started), how far
/// it is scrolled where it is taller than the panel may be, a finger on it.
#[derive(Default)]
pub struct TimerView {
    set: Option<Duration>,
    scroll: Scroller,
    touch: Option<TimerTouch>,
}

struct TimerTouch {
    track: TouchTrack,
    /// What it landed on: a button of the tab's, or a row's by what the row is.
    on: Option<Landed>,
    /// Where the tab was scrolled when it landed.
    from: f64,
    /// It went further than a tap goes.
    moved: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum Landed {
    Hit(Hit),
    Row(Spot, Button),
}

impl TimerView {
    /// Away, it is scrolled back to the top.
    pub fn tick(&mut self, shown: bool, now: Instant) {
        if !shown {
            self.scroll = Scroller::default();
            self.touch = None;
        }
        self.scroll.slide.settled(now, crate::motion::SETTLED_PX);
    }

    pub fn animating(&self) -> bool {
        self.scroll.slide.motion.is_moving()
    }
}

/// What the timer tab reads of the timers besides what is under way.
#[derive(Debug, Clone, Copy)]
pub struct TimerFacts {
    pub last_set: Duration,
    pub full: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Hit {
    Preset(u64),
    Minus,
    Plus,
    Start,
}

impl Hit {
    fn name(self) -> String {
        match self {
            Hit::Preset(m) => format!("preset:{m}"),
            Hit::Minus => "minus".into(),
            Hit::Plus => "plus".into(),
            Hit::Start => "start".into(),
        }
    }
}

pub(super) struct TimerLayout {
    pub size: Size<i32, Logical>,
    /// The set time's figures.
    pub set: Rectangle<i32, Logical>,
    pub hits: Vec<(Rectangle<i32, Logical>, Hit)>,
    /// A row for each timer, then the stopwatch's.
    pub rows: Vec<Rectangle<i32, Logical>>,
}

/// From `loc`, `width` wide, with `timers` timers running.
pub(super) fn layout(loc: Point<i32, Logical>, width: i32, timers: usize) -> TimerLayout {
    let x = loc.x + LIST_PAD;
    let inner = width - 2 * LIST_PAD;
    let mut y = loc.y + LIST_PAD;
    let figures = crate::parts::numeral_size("00:00", PITCH);
    let set = Rectangle::new((x, y).into(), (inner, figures.h + 2 * SPACE_S).into());
    y += set.size.h + SPACE_M;
    let mut hits = Vec::new();
    let grid = |columns: usize, i: usize, y: i32| {
        let n = columns as i32;
        let w = (inner - (n - 1) * SPACE_S) / n;
        Rectangle::new(
            (
                x + (i % columns) as i32 * (w + SPACE_S),
                y + (i / columns) as i32 * (ROW + SPACE_S),
            )
                .into(),
            (w, ROW).into(),
        )
    };
    let all = PRESETS.len();
    let columns = if inner - (all as i32 - 1) * SPACE_S >= all as i32 * PRESET_MIN_W {
        all
    } else {
        4
    };
    for (i, m) in PRESETS.iter().enumerate() {
        hits.push((grid(columns, i, y), Hit::Preset(*m)));
    }
    y += (all.div_ceil(columns) as i32) * (ROW + SPACE_S);
    for (i, hit) in [Hit::Minus, Hit::Plus, Hit::Start].into_iter().enumerate() {
        hits.push((grid(3, i, y), hit));
    }
    y += ROW + SPACE_M;
    let rows = (0..=timers)
        .map(|i| {
            Rectangle::new(
                (x, y + i as i32 * (ROW + SPACE_XS)).into(),
                (inner, ROW).into(),
            )
        })
        .collect::<Vec<_>>();
    y += (timers as i32 + 1) * (ROW + SPACE_XS) - SPACE_XS + LIST_PAD;
    TimerLayout {
        size: (width, y - loc.y).into(),
        set,
        hits,
        rows,
    }
}

/// `set` a minute on (`by` 1) or back (-1), in whole minutes within 1 and 99.
fn stepped(set: Duration, by: i64) -> Duration {
    let minutes = set.as_secs().div_ceil(60) as i64 + by;
    Duration::from_secs(minutes.clamp(MINUTES.0 as i64, MINUTES.1 as i64) as u64 * 60)
}

/// `05:00`.
fn figures(set: Duration) -> String {
    let s = set.as_secs();
    format!("{:02}:{:02}", s / 60, s % 60)
}

/// The tab's rows: the timers as the strip shows them, then the stopwatch, idle at zero
/// while it is not.
fn tab_rows(kit: &PageKit) -> Vec<OngoingRow> {
    let timers = kit
        .ongoing
        .iter()
        .filter(|r| matches!(r, OngoingRow::Timer(_)))
        .cloned();
    let stopwatch = kit
        .ongoing
        .iter()
        .find(|r| matches!(r, OngoingRow::Stopwatch { .. }))
        .cloned()
        .unwrap_or(OngoingRow::Stopwatch {
            gone: Duration::ZERO,
            paused: true,
        });
    timers.chain([stopwatch]).collect()
}

/// As tall as it needs, up to `max_h`; past that it scrolls.
pub(super) fn size(cx: &Cx, kit: &PageKit, max_h: i32) -> Size<i32, Logical> {
    let size = layout(
        Point::default(),
        notes_width(cx.viewport),
        tab_rows(kit).len() - 1,
    )
    .size;
    (size.w, size.h.min(max_h)).into()
}

fn spot_of(row: &OngoingRow) -> Spot {
    Spot::Row(row.kind(), row.id())
}

impl Panel {
    fn timer_set(&self, kit: &PageKit) -> Duration {
        self.timer.set.unwrap_or(kit.timers.last_set)
    }

    fn timer_start(&self, cx: &mut Cx, kit: &PageKit) {
        let ms = self.timer_set(kit).as_millis() as u64;
        cx.fx.push(Fx::Countdown(CountdownCommand::Timer { ms }));
    }

    /// The tab on the page at `page`, scrolled as it is now, and how far it may scroll.
    fn timer_layout(
        &self,
        kit: &PageKit,
        page: Rectangle<i32, Logical>,
        now: Instant,
    ) -> (TimerLayout, f64) {
        let full = layout(page.loc, page.size.w, tab_rows(kit).len() - 1);
        let max = (full.size.h - page.size.h).max(0) as f64;
        let scroll = self.timer.scroll.value(now).clamp(0.0, max).round() as i32;
        (
            layout(
                page.loc - Point::from((0, scroll)),
                page.size.w,
                tab_rows(kit).len() - 1,
            ),
            max,
        )
    }

    /// A tap on the presets, ±1 min and start, or on a row's buttons; up and down it scrolls
    /// where it is taller than the panel may be. ↑ and ↓ a minute on and back, Enter starts,
    /// Space pauses or resumes the first timer.
    pub(super) fn timer_input(
        &mut self,
        cx: &mut Cx,
        kit: &mut PageKit,
        paint: &mut Paint,
        input: PageInput,
    ) -> bool {
        let set = self.timer_set(kit);
        let now = cx.frame;
        let page = self.page_rect(super::PageId::Timer, cx, kit, paint);
        match input {
            PageInput::Down { slot, pos } => {
                let Some(page) = page else { return false };
                let (layout, _) = self.timer_layout(kit, page, now);
                let (from, _) = self.timer.scroll.grab(now, f64::INFINITY);
                let within = |r: &Rectangle<i32, Logical>| r.to_f64().contains(pos);
                let rows = tab_rows(kit);
                let on = layout
                    .hits
                    .iter()
                    .find(|(r, _)| within(r))
                    .map(|(_, h)| Landed::Hit(*h))
                    .or_else(|| {
                        rows.iter().zip(&layout.rows).find_map(|(row, rect)| {
                            buttons(paint, row, *rect, false)
                                .into_iter()
                                .find(|(r, _)| within(r))
                                .map(|(_, b)| Landed::Row(spot_of(row), b))
                        })
                    });
                self.timer.touch = Some(TimerTouch {
                    track: TouchTrack::new(slot, pos, cx.config.velocity_window_us),
                    on,
                    from,
                    moved: false,
                });
                true
            }
            PageInput::Motion {
                t_us,
                pos,
                panel_moved,
            } => {
                let Some(page) = page else { return false };
                let (_, max) = self.timer_layout(kit, page, now);
                let threshold = cx.mm(cx.config.move_threshold_mm);
                let Some(touch) = &mut self.timer.touch else {
                    return false;
                };
                touch.track.last = pos;
                let d = touch.track.moved();
                touch.moved |= d.x.hypot(d.y) > threshold;
                if touch.track.axis.is_none()
                    && !panel_moved
                    && d.y.abs() > threshold
                    && d.y.abs() >= d.x.abs()
                    && max > 0.0
                    && !(d.y < 0.0 && touch.from >= max - 0.5)
                {
                    touch.track.axis = Some(Axis::Vertical);
                }
                if touch.track.axis != Some(Axis::Vertical) {
                    return false;
                }
                let raw = touch.from - d.y;
                touch.track.velocity.push(t_us, raw);
                self.timer
                    .scroll
                    .fit(0.0, max, page.size.h as f64 * crate::theme::GIVE)
                    .drag(raw);
                cx.redraw();
                true
            }
            PageInput::Up { panel_moved, .. } => {
                let Some(touch) = self.timer.touch.take() else {
                    return false;
                };
                let max = page.map_or(0.0, |p| self.timer_layout(kit, p, now).1);
                let scroll = self.timer.scroll.within(0.0, max);
                if touch.track.axis == Some(Axis::Vertical) {
                    scroll.release(touch.track.velocity.velocity(), now, cx.config);
                    return true;
                }
                scroll.settle(now, cx.config.spring_omega);
                if panel_moved || touch.moved {
                    return false;
                }
                match touch.on {
                    Some(Landed::Hit(hit)) => match hit {
                        Hit::Preset(m) => self.timer.set = Some(Duration::from_secs(m * 60)),
                        Hit::Minus => self.timer.set = Some(stepped(set, -1)),
                        Hit::Plus => self.timer.set = Some(stepped(set, 1)),
                        Hit::Start => self.timer_start(cx, kit),
                    },
                    Some(Landed::Row(spot, button)) => {
                        let row = tab_rows(kit).into_iter().find(|r| spot_of(r) == spot);
                        if let Some(row) = row {
                            press(cx, kit, &row, &button);
                        }
                    }
                    None => return false,
                }
                cx.redraw();
                true
            }
            PageInput::Cancel => {
                self.timer.touch = None;
                self.timer.scroll.settle(now, cx.config.spring_omega);
                true
            }
            PageInput::Scroll { delta, .. } => {
                let max = page.map_or(0.0, |p| self.timer_layout(kit, p, now).1);
                if max <= 0.0 || self.timer.touch.is_some() || delta.y == 0.0 {
                    return false;
                }
                self.timer
                    .scroll
                    .within(0.0, max)
                    .wheel(delta.y, now, cx.config.spring_omega);
                true
            }
            PageInput::Key { sym, mods } if !(mods.ctrl || mods.alt || mods.logo) => {
                match sym {
                    Keysym::Up => self.timer.set = Some(stepped(set, 1)),
                    Keysym::Down => self.timer.set = Some(stepped(set, -1)),
                    Keysym::Return | Keysym::KP_Enter => self.timer_start(cx, kit),
                    Keysym::space => {
                        let first = kit.ongoing.iter().find_map(|r| match r {
                            OngoingRow::Timer(t) => Some(t.clone()),
                            OngoingRow::Recording { .. }
                            | OngoingRow::Stopwatch { .. }
                            | OngoingRow::Progress(_) => None,
                        });
                        if let Some(t @ TimerRow { paused, .. }) = first {
                            let button = if paused {
                                Button::Resume
                            } else {
                                Button::Pause
                            };
                            press(cx, kit, &OngoingRow::Timer(t), &button);
                        }
                    }
                    _ => return false,
                }
                cx.redraw();
                true
            }
            PageInput::Key { .. } | PageInput::KeyUp { .. } | PageInput::Secondary { .. } => false,
        }
    }

    pub(super) fn timer_elements<R>(
        &mut self,
        cx: &Cx,
        kit: &mut PageKit,
        draw: &mut Draw<R>,
        rect: Rectangle<i32, Logical>,
    ) -> Vec<ShellElement<R>>
    where
        R: crate::bake::Bake,
    {
        let set = self.timer_set(kit);
        let rows = tab_rows(kit);
        let (layout, max) = self.timer_layout(kit, rect, cx.frame);
        let mut elements = Vec::new();
        for (row, r) in rows.iter().zip(&layout.rows) {
            elements.extend(row_elements(draw, row, *r, Fine::Tenths, false, 1.0));
        }
        let Draw {
            renderer,
            paint,
            scale,
            ..
        } = draw;
        let (renderer, scale) = (&mut **renderer, *scale);
        for (r, hit) in &layout.hits {
            let (text, bg, alpha) = match hit {
                Hit::Preset(m) => (
                    tr!("ongoing-minutes", minutes = *m),
                    if set == Duration::from_secs(m * 60) {
                        pal().accent
                    } else {
                        pal().raised
                    },
                    1.0,
                ),
                Hit::Minus => (tr!("timer-minus"), pal().raised, 1.0),
                Hit::Plus => (tr!("timer-plus"), pal().raised, 1.0),
                Hit::Start => (
                    tr!("timer-start"),
                    pal().accent,
                    if kit.timers.full { FULL_ALPHA } else { 1.0 },
                ),
            };
            elements.extend(crate::draw::pill(
                paint,
                renderer,
                &text,
                FONT,
                pal().white,
                bg,
                *r,
                scale,
                alpha,
            ));
        }
        let text = figures(set);
        let size = crate::parts::numeral_size(&text, PITCH);
        let at = layout.set.loc
            + Point::from((
                (layout.set.size.w - size.w) / 2,
                (layout.set.size.h - size.h) / 2,
            ));
        elements.extend(crate::parts::numeral(
            paint,
            renderer,
            &text,
            PITCH,
            pal().white,
            at,
            scale,
            1.0,
        ));
        if max <= 0.0 {
            return elements;
        }
        let view = cx.viewport;
        let (x, w) = self
            .clip
            .map_or((view.loc.x, view.size.w), |c| (c.loc.x, c.size.w));
        let clip = Rectangle::<i32, Logical>::new((x, rect.loc.y).into(), (w, rect.size.h).into())
            .to_physical_precise_round(scale);
        crate::draw::cropped(elements, clip, scale)
    }

    /// The tab's buttons and rows by name, from the display's corner, while it is the page
    /// shown: "set:300" the time set in seconds, "preset:5", "minus", "plus", "start", and the
    /// rows and their buttons as the strip names them.
    pub(super) fn timer_hits(
        &mut self,
        cx: &Cx,
        kit: &mut PageKit,
        paint: &mut Paint,
    ) -> Vec<subline_ipc::ButtonRect> {
        let Some(page) = self.page_rect(super::PageId::Timer, cx, kit, paint) else {
            return Vec::new();
        };
        let rows = tab_rows(kit);
        let (layout, _) = self.timer_layout(kit, page, cx.frame);
        let origin = cx.viewport.loc;
        let named = |name: String, r: Rectangle<i32, Logical>| subline_ipc::ButtonRect {
            name,
            rect: [r.loc.x - origin.x, r.loc.y - origin.y, r.size.w, r.size.h],
        };
        let mut hits = vec![named(
            format!("set:{}", self.timer_set(kit).as_secs()),
            layout.set,
        )];
        hits.extend(layout.hits.iter().map(|(r, h)| named(h.name(), *r)));
        for (row, r) in rows.iter().zip(&layout.rows) {
            let name = row_name(row);
            for (b, button) in buttons(paint, row, *r, false) {
                hits.push(named(format!("{name}:{}", button.name()), b));
            }
            hits.push(named(name, *r));
        }
        hits
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_minute_on_or_back_stays_within_one_and_ninety_nine() {
        let min = |m: u64| Duration::from_secs(m * 60);
        assert_eq!(stepped(min(5), 1), min(6));
        assert_eq!(stepped(min(1), -1), min(1));
        assert_eq!(stepped(min(99), 1), min(99));
        assert_eq!(stepped(Duration::from_secs(30), 1), min(2), "whole minutes");
        assert_eq!(figures(min(60)), "60:00");
    }

    #[test]
    fn the_rows_follow_the_buttons() {
        let l = layout(Point::from((0, 0)), 504, 2);
        assert_eq!(l.hits.len(), PRESETS.len() + 3);
        assert_eq!(l.rows.len(), 3, "two timers and the stopwatch");
        let start = l.hits.iter().find(|(_, h)| *h == Hit::Start).unwrap().0;
        assert!(l.rows[0].loc.y > start.loc.y + start.size.h);
        assert_eq!(
            l.size.h,
            l.rows[2].loc.y + ROW + LIST_PAD,
            "the stopwatch last"
        );
    }

    #[test]
    fn a_wide_panel_puts_the_presets_on_one_row() {
        let preset_ys = |width| {
            let l = layout(Point::from((0, 0)), width, 0);
            let mut ys: Vec<i32> = l
                .hits
                .iter()
                .filter(|(_, h)| matches!(h, Hit::Preset(_)))
                .map(|(r, _)| r.loc.y)
                .collect();
            ys.dedup();
            ys.len()
        };
        assert_eq!(preset_ys(504), 2);
        assert_eq!(preset_ys(720), 1);
    }
}
