//! The timer tab: the time to set in big figures, hours, minutes and seconds each with a +
//! above and a − below, chips that add minutes, what the timer does when it ends, start; the
//! timers running, and the stopwatch.

use std::time::{Duration, Instant};

use smithay::{
    input::keyboard::Keysym,
    utils::{Logical, Point, Rectangle, Size},
};
use subline_countdown::{Ends, LONGEST};
use subline_i18n::tr;
use subline_ipc::CountdownCommand;

use super::ongoing::{Button, Spot, buttons, press, row_elements, row_name};
use super::{PageInput, PageKit, Panel};
use crate::look::pal;
use crate::motion::Scroller;
use crate::notify::{LIST_PAD, notes_width};
use crate::ongoing::{Fine, OngoingRow};
use crate::theme::{FONT, ROW, SPACE_M, SPACE_S, SPACE_XS};
use crate::{
    render::ShellElement,
    surfaces::{Cx, Draw, Fx},
    text::Paint,
    touch::TouchTrack,
};
use subline_gesture::Axis;

/// The chips, in minutes they add.
const ADDS: [u64; 7] = [1, 3, 5, 10, 15, 20, 30];
/// The chips go four to a row, or all on one where each is still this wide.
const ADD_MIN_W: i32 = 76;
/// The set time's figures: a seventh of their height.
const PITCH: f64 = 8.0;
/// "Start" while there is no time set or no more timers fit.
const DIM_ALPHA: f32 = 0.4;
/// The line under the figures the arrows step.
const UNDERLINE: i32 = 3;

/// What the timer tab keeps on a display: the time being set (kept while the panel is away,
/// zero once started), the figures the arrows step, how far it is scrolled where it is taller
/// than the panel may be, a finger on it.
#[derive(Default)]
pub struct TimerView {
    set: Duration,
    field: Field,
    scroll: Scroller,
    touch: Option<TimerTouch>,
}

struct TimerTouch {
    track: TouchTrack,
    /// What it landed on: a button of the tab's, or a row's by what the row is.
    on: Option<Landed>,
    /// Held on a + or a −.
    repeat: Option<Repeat>,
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

/// A + or a − held, as a key is: it steps once on the lift, or again and again once held long.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Repeat {
    /// It starts stepping then.
    Waiting(Instant),
    /// It stepped; the next step then.
    Stepping(Instant),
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
    /// What it offers the next timer to do when it ends.
    pub ends: Ends,
    pub full: bool,
}

/// The hours, the minutes or the seconds of the time set.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(super) enum Field {
    Hours,
    #[default]
    Minutes,
    Seconds,
}

impl Field {
    const ALL: [Field; 3] = [Field::Hours, Field::Minutes, Field::Seconds];

    fn unit(self) -> u64 {
        match self {
            Field::Hours => 3600,
            Field::Minutes => 60,
            Field::Seconds => 1,
        }
    }

    fn name(self) -> &'static str {
        match self {
            Field::Hours => "h",
            Field::Minutes => "m",
            Field::Seconds => "s",
        }
    }

    /// What it reads in `set`.
    fn of(self, set: Duration) -> u64 {
        let secs = set.as_secs();
        match self {
            Field::Hours => secs / 3600,
            Field::Minutes => secs / 60 % 60,
            Field::Seconds => secs % 60,
        }
    }

    /// The next one left (`by` -1) or right (1), staying at the ends.
    fn beside(self, by: isize) -> Field {
        let i = Field::ALL.iter().position(|f| *f == self).unwrap_or(1);
        Field::ALL[i.saturating_add_signed(by).min(Field::ALL.len() - 1)]
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Sign {
    Plus,
    Minus,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Hit {
    Step(Field, Sign),
    /// A chip: this many minutes more.
    Add(u64),
    Sound,
    Notify,
    /// The time set back to zero.
    Clear,
    Start,
}

impl Hit {
    fn name(self) -> String {
        match self {
            Hit::Step(field, Sign::Plus) => format!("plus:{}", field.name()),
            Hit::Step(field, Sign::Minus) => format!("minus:{}", field.name()),
            Hit::Add(m) => format!("add:{m}"),
            Hit::Sound => "sound".into(),
            Hit::Notify => "notify".into(),
            Hit::Clear => "clear".into(),
            Hit::Start => "start".into(),
        }
    }
}

pub(super) struct TimerLayout {
    pub size: Size<i32, Logical>,
    /// The set time's figures: the hours, the minutes, the seconds.
    pub fields: [Rectangle<i32, Logical>; 3],
    /// The colons between them.
    pub colons: [Rectangle<i32, Logical>; 2],
    pub hits: Vec<(Rectangle<i32, Logical>, Hit)>,
    /// A row for each timer, then the stopwatch's.
    pub rows: Vec<Rectangle<i32, Logical>>,
}

impl TimerLayout {
    /// All three figures and the colons between.
    pub fn figures(&self) -> Rectangle<i32, Logical> {
        self.fields[0].merge(self.fields[2])
    }
}

/// From `loc`, `width` wide, with `timers` timers running.
pub(super) fn layout(loc: Point<i32, Logical>, width: i32, timers: usize) -> TimerLayout {
    let x = loc.x + LIST_PAD;
    let inner = width - 2 * LIST_PAD;
    let mut y = loc.y + LIST_PAD;
    let mut hits = Vec::new();

    let digits = crate::parts::numeral_size("00", PITCH);
    let colon = crate::parts::numeral_size(":", PITCH);
    let all = 3 * digits.w + 2 * colon.w + 4 * SPACE_S;
    let step_w = digits.w.max(ROW);
    let figures_y = y + ROW + SPACE_XS;
    let minus_y = figures_y + digits.h + SPACE_S + UNDERLINE;
    let mut left = x + (inner - all) / 2;
    let mut fields = [Rectangle::default(); 3];
    let mut colons = [Rectangle::default(); 2];
    for (i, field) in Field::ALL.into_iter().enumerate() {
        fields[i] = Rectangle::new((left, figures_y).into(), digits);
        let step_x = left + (digits.w - step_w) / 2;
        for (sign, at) in [(Sign::Plus, y), (Sign::Minus, minus_y)] {
            hits.push((
                Rectangle::new((step_x, at).into(), (step_w, ROW).into()),
                Hit::Step(field, sign),
            ));
        }
        left += digits.w + SPACE_S;
        if let Some(c) = colons.get_mut(i) {
            *c = Rectangle::new((left, figures_y).into(), colon);
            left += colon.w + SPACE_S;
        }
    }
    y = minus_y + ROW + SPACE_M;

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
    let n = ADDS.len();
    let columns = if inner - (n as i32 - 1) * SPACE_S >= n as i32 * ADD_MIN_W {
        n
    } else {
        4
    };
    for (i, m) in ADDS.iter().enumerate() {
        hits.push((grid(columns, i, y), Hit::Add(*m)));
    }
    y += (n.div_ceil(columns) as i32) * (ROW + SPACE_S);
    for (i, hit) in [Hit::Sound, Hit::Notify, Hit::Clear]
        .into_iter()
        .enumerate()
    {
        hits.push((grid(3, i, y), hit));
    }
    y += ROW + SPACE_S;
    hits.push((
        Rectangle::new((x, y).into(), (inner, ROW).into()),
        Hit::Start,
    ));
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
        fields,
        colons,
        hits,
        rows,
    }
}

/// `set` a unit of `field` on or back, carried into or borrowed from the field above, within
/// zero and 99:59:59.
fn stepped(set: Duration, field: Field, sign: Sign) -> Duration {
    let unit = Duration::from_secs(field.unit());
    match sign {
        Sign::Plus => (set + unit).min(LONGEST),
        Sign::Minus => set.saturating_sub(unit),
    }
}

/// `set` with `minutes` more, up to 99:59:59.
fn added(set: Duration, minutes: u64) -> Duration {
    (set + Duration::from_secs(minutes * 60)).min(LONGEST)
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
    /// Whether "start" would start a timer.
    fn timer_startable(&self, kit: &PageKit) -> bool {
        !self.timer.set.is_zero() && !kit.timers.full
    }

    /// The time set started as a timer, doing what the tab offers when it ends; the time set
    /// goes back to zero, the chips adding to it.
    fn timer_start(&mut self, cx: &mut Cx, kit: &PageKit) {
        if !self.timer_startable(kit) {
            return;
        }
        let Ends { sound, notify } = kit.timers.ends;
        let ms = u64::try_from(self.timer.set.as_millis()).unwrap_or(u64::MAX);
        cx.fx
            .push(Fx::Countdown(CountdownCommand::Timer { ms, sound, notify }));
        self.timer.set = Duration::ZERO;
    }

    fn timer_hit(&mut self, cx: &mut Cx, kit: &PageKit, hit: Hit) {
        let set = self.timer.set;
        let Ends { sound, notify } = kit.timers.ends;
        let ends = |sound, notify| Fx::Countdown(CountdownCommand::Ends { sound, notify });
        match hit {
            Hit::Step(field, sign) => self.timer.set = stepped(set, field, sign),
            Hit::Add(m) => self.timer.set = added(set, m),
            Hit::Sound => cx.fx.push(ends(!sound, notify)),
            Hit::Notify => cx.fx.push(ends(sound, !notify)),
            Hit::Clear => self.timer.set = Duration::ZERO,
            Hit::Start => self.timer_start(cx, kit),
        }
    }

    /// A + or a − held steps again, at the keyboard's repeat delay and rate, until the finger
    /// lifts or moves.
    pub(super) fn timer_hold(&mut self, cx: &mut Cx, now: Instant) {
        let view = &mut self.timer;
        let Some(touch) = &mut view.touch else {
            return;
        };
        let (Some(Landed::Hit(Hit::Step(field, sign))), Some(repeat)) = (&touch.on, touch.repeat)
        else {
            return;
        };
        let due = match repeat {
            Repeat::Waiting(at) | Repeat::Stepping(at) => at,
        };
        if touch.moved || touch.track.axis.is_some() || now < due {
            return;
        }
        let every =
            Duration::from_secs_f64(1.0 / cx.settings.number("keyboard.repeat_rate").max(1.0));
        view.set = stepped(view.set, *field, *sign);
        let next = (due + every).max(now);
        touch.repeat = Some(Repeat::Stepping(next));
        cx.fx.push(Fx::WakeAt(next));
        cx.redraw();
    }

    /// ← and → choose the figures the arrows step, before they go to the next tab: past the
    /// hours or the seconds they do. Whether it took the key.
    pub(super) fn timer_arrow(
        &mut self,
        sym: Keysym,
        mods: smithay::input::keyboard::ModifiersState,
    ) -> bool {
        let by = match sym {
            Keysym::Left => -1,
            Keysym::Right => 1,
            _ => return false,
        };
        if mods.ctrl || mods.shift || mods.alt || mods.logo {
            return false;
        }
        let to = self.timer.field.beside(by);
        let moved = to != self.timer.field;
        self.timer.field = to;
        moved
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

    /// A tap on a + or a −, a chip, what to do at the end, clear and start, or on a row's
    /// buttons; a + or a − held repeats; up and down it scrolls where it is taller than the
    /// panel may be. ↑ and ↓ step the figures chosen, Enter starts, Space pauses or resumes the
    /// first timer.
    pub(super) fn timer_input(
        &mut self,
        cx: &mut Cx,
        kit: &mut PageKit,
        paint: &mut Paint,
        input: PageInput,
    ) -> bool {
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
                let repeat = matches!(on, Some(Landed::Hit(Hit::Step(..)))).then(|| {
                    let delay = Duration::from_millis(
                        cx.settings.number("keyboard.repeat_delay_ms") as u64,
                    );
                    cx.fx.push(Fx::WakeAt(now + delay));
                    Repeat::Waiting(now + delay)
                });
                self.timer.touch = Some(TimerTouch {
                    track: TouchTrack::new(slot, pos, cx.config.velocity_window_us),
                    on,
                    repeat,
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
                    Some(Landed::Hit(Hit::Step(..)))
                        if matches!(touch.repeat, Some(Repeat::Stepping(_))) => {}
                    Some(Landed::Hit(hit)) => self.timer_hit(cx, kit, hit),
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
                let field = self.timer.field;
                match sym {
                    Keysym::Up => self.timer_hit(cx, kit, Hit::Step(field, Sign::Plus)),
                    Keysym::Down => self.timer_hit(cx, kit, Hit::Step(field, Sign::Minus)),
                    Keysym::Return | Keysym::KP_Enter => self.timer_start(cx, kit),
                    Keysym::space => {
                        let first = kit
                            .ongoing
                            .iter()
                            .filter(|r| matches!(r, OngoingRow::Timer(_)))
                            .find_map(|row| {
                                let rect = Rectangle::default();
                                let (_, toggle) =
                                    buttons(paint, row, rect, false).into_iter().next()?;
                                Some((row.clone(), toggle))
                            });
                        if let Some((row, toggle)) = first {
                            press(cx, kit, &row, &toggle);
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
        let set = self.timer.set;
        let startable = self.timer_startable(kit);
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
        let ends = kit.timers.ends;
        let toggle = |on: bool| if on { pal().accent } else { pal().raised };
        for (r, hit) in &layout.hits {
            let (text, bg, alpha) = match hit {
                Hit::Step(_, Sign::Plus) => ("+".to_string(), pal().raised, 1.0),
                Hit::Step(_, Sign::Minus) => ("−".to_string(), pal().raised, 1.0),
                Hit::Add(m) => (tr!("timer-add", minutes = *m), pal().raised, 1.0),
                Hit::Sound => (tr!("timer-sound"), toggle(ends.sound), 1.0),
                Hit::Notify => (tr!("timer-notify"), toggle(ends.notify), 1.0),
                Hit::Clear => (tr!("timer-clear"), pal().raised, 1.0),
                Hit::Start => (
                    tr!("timer-start"),
                    pal().accent,
                    if startable { 1.0 } else { DIM_ALPHA },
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
        let figures = Field::ALL
            .into_iter()
            .zip(layout.fields)
            .map(|(field, r)| (format!("{:02}", field.of(set)), r))
            .chain(layout.colons.map(|r| (":".to_string(), r)));
        for (text, r) in figures {
            elements.extend(crate::parts::numeral(
                paint,
                renderer,
                &text,
                PITCH,
                pal().white,
                r.loc,
                scale,
                1.0,
            ));
        }
        let chosen = layout.fields[Field::ALL
            .iter()
            .position(|f| *f == self.timer.field)
            .unwrap_or(1)];
        let line = underline(chosen);
        elements.extend(
            paint
                .rounded(line.size, UNDERLINE / 2, pal().accent, scale)
                .shell(renderer, line.loc, scale, 1.0),
        );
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
    /// shown: "set:300" the time set in seconds, "chosen:m" the line under the figures the
    /// arrows step, "plus:h", "minus:s", "add:5", "sound" and "notify" (with ":on" while on),
    /// "clear", "start" (with ":dim" while it starts nothing), and the rows and their buttons as
    /// the strip names them.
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
        let field = self.timer.field;
        let chosen = layout.fields[Field::ALL.iter().position(|f| *f == field).unwrap_or(1)];
        let mut hits = vec![
            named(
                format!("set:{}", self.timer.set.as_secs()),
                layout.figures(),
            ),
            named(format!("chosen:{}", field.name()), underline(chosen)),
        ];
        let ends = kit.timers.ends;
        let startable = self.timer_startable(kit);
        hits.extend(layout.hits.iter().map(|(r, h)| {
            let state = match h {
                Hit::Sound if ends.sound => ":on",
                Hit::Notify if ends.notify => ":on",
                Hit::Start if !startable => ":dim",
                Hit::Step(..)
                | Hit::Add(_)
                | Hit::Sound
                | Hit::Notify
                | Hit::Clear
                | Hit::Start => "",
            };
            named(format!("{}{state}", h.name()), *r)
        }));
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

/// The line under figures `r`.
fn underline(r: Rectangle<i32, Logical>) -> Rectangle<i32, Logical> {
    Rectangle::new(
        (r.loc.x, r.loc.y + r.size.h + SPACE_S / 2).into(),
        (r.size.w, UNDERLINE).into(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hms(h: u64, m: u64, s: u64) -> Duration {
        Duration::from_secs(h * 3600 + m * 60 + s)
    }

    #[test]
    fn a_step_carries_and_borrows_and_stays_within_zero_and_ninety_nine_hours() {
        assert_eq!(
            stepped(hms(0, 0, 59), Field::Seconds, Sign::Plus),
            hms(0, 1, 0)
        );
        assert_eq!(
            stepped(hms(1, 0, 0), Field::Minutes, Sign::Minus),
            hms(0, 59, 0)
        );
        assert_eq!(
            stepped(hms(0, 0, 30), Field::Minutes, Sign::Minus),
            Duration::ZERO
        );
        assert_eq!(stepped(hms(99, 30, 0), Field::Hours, Sign::Plus), LONGEST);
        assert_eq!(stepped(LONGEST, Field::Seconds, Sign::Plus), LONGEST);
        assert_eq!(added(hms(0, 5, 0), 5), hms(0, 10, 0), "chips add");
        assert_eq!(added(hms(99, 50, 0), 30), LONGEST);
        assert_eq!(Field::Hours.of(hms(12, 34, 56)), 12);
        assert_eq!(Field::Minutes.of(hms(12, 34, 56)), 34);
        assert_eq!(Field::Seconds.of(hms(12, 34, 56)), 56);
        assert_eq!(Field::Hours.beside(-1), Field::Hours);
        assert_eq!(Field::Minutes.beside(1), Field::Seconds);
        assert_eq!(Field::Seconds.beside(1), Field::Seconds);
    }

    #[test]
    fn the_rows_follow_the_buttons() {
        let l = layout(Point::from((0, 0)), 504, 2);
        assert_eq!(l.hits.len(), 6 + ADDS.len() + 4);
        assert_eq!(l.rows.len(), 3, "two timers and the stopwatch");
        let start = l.hits.iter().find(|(_, h)| *h == Hit::Start).unwrap().0;
        assert!(l.rows[0].loc.y > start.loc.y + start.size.h);
        assert_eq!(
            l.size.h,
            l.rows[2].loc.y + ROW + LIST_PAD,
            "the stopwatch last"
        );
        for (i, field) in Field::ALL.into_iter().enumerate() {
            let step = |sign| {
                l.hits
                    .iter()
                    .find(|(_, h)| *h == Hit::Step(field, sign))
                    .unwrap()
                    .0
            };
            let (plus, minus, figures) = (step(Sign::Plus), step(Sign::Minus), l.fields[i]);
            assert!(plus.loc.y + plus.size.h <= figures.loc.y, "+ above");
            assert!(
                underline(figures).loc.y + UNDERLINE <= minus.loc.y,
                "− below the line"
            );
            assert_eq!(
                plus.loc.x + plus.size.w / 2,
                figures.loc.x + figures.size.w / 2,
                "over its figures"
            );
        }
    }

    #[test]
    fn a_wide_panel_puts_the_chips_on_one_row() {
        let add_ys = |width| {
            let l = layout(Point::from((0, 0)), width, 0);
            let mut ys: Vec<i32> = l
                .hits
                .iter()
                .filter(|(_, h)| matches!(h, Hit::Add(_)))
                .map(|(r, _)| r.loc.y)
                .collect();
            ys.dedup();
            ys.len()
        };
        assert_eq!(add_ys(504), 2);
        assert_eq!(add_ys(720), 1);
    }
}
