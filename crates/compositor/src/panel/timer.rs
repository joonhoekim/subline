//! The timer tab: the time to set in big figures, the presets and a minute either way, start;
//! the timers running, and the stopwatch.

use std::time::Duration;

use smithay::{
    input::keyboard::Keysym,
    utils::{Logical, Point, Rectangle, Size},
};
use subline_i18n::tr;
use subline_ipc::CountdownCommand;

use super::ongoing::{Button, buttons, press, row_elements, row_name};
use super::{PageInput, PageKit, Panel};
use crate::look::pal;
use crate::notify::{LIST_PAD, notes_width};
use crate::ongoing::{OngoingRow, TimerRow};
use crate::theme::{FONT, ROW, SPACE_M, SPACE_S, SPACE_XS};
use crate::{
    render::ShellElement,
    surfaces::{Cx, Draw, Fx},
    text::Paint,
};

/// The presets, in minutes.
const PRESETS: [u64; 8] = [1, 3, 5, 10, 15, 25, 30, 60];
const PRESET_COLUMNS: usize = 4;
/// What ±1 min keeps the set time within, in minutes.
const MINUTES: (u64, u64) = (1, 99);
/// The set time's figures: a seventh of their height.
const PITCH: f64 = 8.0;
/// "Start" while no more timers fit.
const FULL_ALPHA: f32 = 0.4;

/// What the timer tab keeps on a display: the time set, until then the last started.
#[derive(Debug, Default)]
pub struct TimerView {
    set: Option<Duration>,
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
    for (i, m) in PRESETS.iter().enumerate() {
        hits.push((grid(PRESET_COLUMNS, i, y), Hit::Preset(*m)));
    }
    y += (PRESETS.len().div_ceil(PRESET_COLUMNS) as i32) * (ROW + SPACE_S);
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

pub(super) fn size(cx: &Cx, kit: &PageKit) -> Size<i32, Logical> {
    layout(
        Point::default(),
        notes_width(cx.viewport),
        tab_rows(kit).len() - 1,
    )
    .size
}

impl Panel {
    fn timer_set(&self, kit: &PageKit) -> Duration {
        self.timer.set.unwrap_or(kit.timers.last_set)
    }

    fn timer_start(&self, cx: &mut Cx, kit: &PageKit) {
        let ms = self.timer_set(kit).as_millis() as u64;
        cx.fx.push(Fx::Countdown(CountdownCommand::Timer { ms }));
    }

    /// A tap on the presets, ±1 min and start, or on a row's buttons; ↑ and ↓ a minute on and
    /// back, Enter starts, Space pauses or resumes the first timer.
    pub(super) fn timer_input(
        &mut self,
        cx: &mut Cx,
        kit: &mut PageKit,
        paint: &mut Paint,
        input: PageInput,
    ) -> bool {
        let set = self.timer_set(kit);
        match input {
            PageInput::Down { .. } => true,
            PageInput::Up {
                start,
                panel_moved: false,
            } => {
                let Some(page) = self.page_rect(super::PageId::Timer, cx, kit, paint) else {
                    return false;
                };
                let rows = tab_rows(kit);
                let layout = layout(page.loc, page.size.w, rows.len() - 1);
                let within = |r: &Rectangle<i32, Logical>| r.to_f64().contains(start);
                if let Some((_, hit)) = layout.hits.iter().find(|(r, _)| within(r)) {
                    match hit {
                        Hit::Preset(m) => self.timer.set = Some(Duration::from_secs(m * 60)),
                        Hit::Minus => self.timer.set = Some(stepped(set, -1)),
                        Hit::Plus => self.timer.set = Some(stepped(set, 1)),
                        Hit::Start => self.timer_start(cx, kit),
                    }
                    cx.redraw();
                    return true;
                }
                for (row, rect) in rows.iter().zip(&layout.rows) {
                    if let Some((_, button)) = buttons(paint, row, *rect, false)
                        .into_iter()
                        .find(|(r, _)| within(r))
                    {
                        press(cx, kit, row, &button);
                        return true;
                    }
                }
                false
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
            PageInput::Up { .. }
            | PageInput::Motion { .. }
            | PageInput::Cancel
            | PageInput::Scroll { .. }
            | PageInput::Key { .. }
            | PageInput::KeyUp { .. }
            | PageInput::Secondary { .. } => false,
        }
    }

    pub(super) fn timer_elements<R>(
        &mut self,
        kit: &mut PageKit,
        draw: &mut Draw<R>,
        rect: Rectangle<i32, Logical>,
    ) -> Vec<ShellElement<R>>
    where
        R: crate::bake::Bake,
    {
        let set = self.timer_set(kit);
        let rows = tab_rows(kit);
        let layout = layout(rect.loc, rect.size.w, rows.len() - 1);
        let mut elements = Vec::new();
        for (row, r) in rows.iter().zip(&layout.rows) {
            let tenths = matches!(row, OngoingRow::Stopwatch { .. });
            elements.extend(row_elements(draw, row, *r, tenths, false, 1.0));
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
        elements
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
        let layout = layout(page.loc, page.size.w, rows.len() - 1);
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
}
