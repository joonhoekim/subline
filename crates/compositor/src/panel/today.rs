//! The today column of the widened notifications panel: the date, what is coming in the next
//! two weeks, and clocks of other time zones. It scrolls within itself when taller than it may be.

use std::{
    rc::Rc,
    time::{Duration, Instant},
};

use smithay::utils::{Logical, Point, Rectangle};
use subline_calendar::{Datelike, NaiveDate, Occurrence, Timelike, Tz, zones::ZoneClock};
use subline_gesture::Axis;
use subline_i18n::tr;

use super::calendar::{AHEAD_DAYS, LIST_HEAD_H, ROW_H, event_row, time_of, upcoming};
use super::{PageId, PageInput, PageKit, Panel, PanelKind};
use crate::look::pal;
use crate::motion::Scroller;
use crate::theme::{FONT, FONT_BODY, FONT_CLOCK, FONT_SMALL, ROW, SPACE_L, SPACE_M};
use crate::{
    render::ShellElement,
    surfaces::{Cx, Draw, Fx},
    text::{Block, Paint},
    time,
    touch::TouchTrack,
};

/// The date's big line.
const DATE_FONT: f32 = FONT_CLOCK * 0.6;
const DATE_H: i32 = 40;
const WEEKDAY_H: i32 = 20;
/// How many events coming are shown.
const UPCOMING: usize = 5;

/// A line of the column below the date.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Line {
    /// The day the events under it are on, past today.
    Head(NaiveDate),
    /// The upcoming event at that index.
    Event(usize),
    /// No event coming.
    Nothing,
    /// The world clock at that index.
    Clock(usize),
}

/// Where the column's parts lie.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct TodayLayout {
    pub date: Rectangle<i32, Logical>,
    pub weekday: Rectangle<i32, Logical>,
    pub lines: Vec<(Rectangle<i32, Logical>, Line)>,
    /// All of it, from its top.
    pub h: i32,
}

/// The column at `loc`, `width` wide: the events on `days` (each the day it is listed under),
/// then `clocks` world clocks.
pub(super) fn layout(
    loc: Point<i32, Logical>,
    width: i32,
    days: &[NaiveDate],
    today: NaiveDate,
    clocks: usize,
) -> TodayLayout {
    let inner = width - 2 * SPACE_L;
    let x = loc.x + SPACE_L;
    let date = Rectangle::new((x, loc.y + SPACE_M).into(), (inner, DATE_H).into());
    let weekday = Rectangle::new((x, date.loc.y + DATE_H).into(), (inner, WEEKDAY_H).into());
    let mut y = weekday.loc.y + WEEKDAY_H + SPACE_M;
    let mut lines = Vec::new();
    let mut put = |y: &mut i32, h: i32, line: Line| {
        lines.push((Rectangle::new((x, *y).into(), (inner, h).into()), line));
        *y += h;
    };
    let mut last = today;
    for (i, day) in days.iter().enumerate() {
        if *day != last {
            put(&mut y, LIST_HEAD_H, Line::Head(*day));
            last = *day;
        }
        put(&mut y, ROW_H, Line::Event(i));
    }
    if days.is_empty() {
        put(&mut y, ROW_H, Line::Nothing);
    }
    if clocks > 0 {
        y += SPACE_M;
    }
    for i in 0..clocks {
        put(&mut y, ROW, Line::Clock(i));
    }
    TodayLayout {
        date,
        weekday,
        lines,
        h: y + SPACE_M - loc.y,
    }
}

/// The day an event is listed under: the day it starts, or today for one already under way.
fn day_of(o: &Occurrence, today: NaiveDate) -> NaiveDate {
    o.start.date().max(today)
}

/// A head over a day's events: "내일", "12월 2일 화".
fn head(day: NaiveDate, today: NaiveDate) -> String {
    if day == today + subline_calendar::Duration::days(1) {
        return tr!("today-tomorrow");
    }
    format!(
        "{} {}",
        time::month_day(day.month(), day.day()),
        time::weekday_short(day.weekday().num_days_from_sunday())
    )
}

/// "+9시간", "−7시간 30분"; nothing for the same time.
fn ahead_words(minutes: i32) -> String {
    let sign = if minutes < 0 { "−" } else { "+" };
    match (minutes.abs() / 60, minutes.abs() % 60) {
        (0, 0) => String::new(),
        (h, 0) => tr!("today-ahead-hours", sign = sign, h = h),
        (0, m) => tr!("today-ahead-minutes", sign = sign, m = m),
        (h, m) => tr!("today-ahead-hours-minutes", sign = sign, h = h, m = m),
    }
}

/// "내일", "어제", or nothing on the same day.
fn days_words(days: i64) -> String {
    match days {
        d if d > 0 => tr!("today-tomorrow"),
        d if d < 0 => tr!("today-yesterday"),
        _ => String::new(),
    }
}

/// A clock's line under its city: the day there and how far ahead, "내일 · +9시간".
fn clock_note(clock: &ZoneClock) -> String {
    [days_words(clock.days), ahead_words(clock.ahead_min)]
        .into_iter()
        .filter(|w| !w.is_empty())
        .collect::<Vec<_>>()
        .join(" · ")
}

/// A finger on the column.
#[derive(Debug)]
struct TodayTouch {
    track: TouchTrack,
    /// The line it landed on, until it moves; none where it landed on a glide.
    line: Option<Line>,
    /// Where the column was scrolled when it landed.
    from: f64,
}

/// A display's today column as it is scrolled and touched there.
#[derive(Debug, Default)]
pub struct TodayView {
    scroll: Scroller,
    touch: Option<TodayTouch>,
    wake: Option<Instant>,
    /// Zone names already warned of as unknown.
    warned: Vec<String>,
    /// What it showed at that frame.
    facts: Option<(Instant, Rc<Facts>)>,
}

impl TodayView {
    /// The panel away: back to its top.
    pub(super) fn forget(&mut self) {
        self.scroll = Scroller::default();
        self.touch = None;
        self.facts = None;
    }

    pub(super) fn animating(&self) -> bool {
        self.scroll.slide.motion.is_moving()
    }
}

/// The column as scrolled, what it shows, and how far it scrolls.
struct Scrolled {
    layout: TodayLayout,
    facts: Rc<Facts>,
    max: f64,
}

/// What the column shows now.
#[derive(Debug)]
struct Facts {
    today: NaiveDate,
    events: Vec<Occurrence>,
    clocks: Vec<ZoneClock>,
}

impl Panel {
    /// What the column shows, read once a frame.
    fn today_facts(&mut self, cx: &Cx, kit: &PageKit) -> Rc<Facts> {
        if let Some((at, facts)) = &self.today.facts
            && *at == cx.frame
        {
            return facts.clone();
        }
        let facts = Rc::new(self.today_read(cx, kit));
        self.today.facts = Some((cx.frame, facts.clone()));
        facts
    }

    fn today_read(&mut self, cx: &Cx, kit: &PageKit) -> Facts {
        let n = time::now();
        let today = NaiveDate::from_ymd_opt(n.year, n.month, n.day).unwrap_or_default();
        let now = today
            .and_hms_opt(n.hour, n.minute, n.second)
            .unwrap_or_default();
        let events = upcoming(&kit.providers.calendar, now, UPCOMING)
            .into_iter()
            .cloned()
            .collect();
        let epoch = time::epoch();
        let mut clocks = Vec::new();
        for name in &cx.settings.panel_clocks {
            match subline_calendar::zones::zone_clock(name, epoch, Tz::LOCAL) {
                Some(clock) => clocks.push(clock),
                None if !self.today.warned.contains(name) => {
                    tracing::warn!(zone = %name, "panel.clocks: no such time zone");
                    self.today.warned.push(name.clone());
                }
                None => {}
            }
        }
        Facts {
            today,
            events,
            clocks,
        }
    }

    fn today_layout(
        &mut self,
        cx: &Cx,
        kit: &PageKit,
        loc: Point<i32, Logical>,
    ) -> (TodayLayout, Rc<Facts>) {
        let facts = self.today_facts(cx, kit);
        let days: Vec<NaiveDate> = facts
            .events
            .iter()
            .map(|o| day_of(o, facts.today))
            .collect();
        let width = crate::notify::notes_width(cx.viewport);
        (
            layout(loc, width, &days, facts.today, facts.clocks.len()),
            facts,
        )
    }

    /// How tall the today column is, at most `max_h`.
    pub(super) fn today_h(&mut self, cx: &Cx, kit: &mut PageKit, max_h: i32) -> i32 {
        self.today_layout(cx, kit, Point::from((0, 0)))
            .0
            .h
            .min(max_h)
    }

    /// The days the today column reads while it shows.
    pub fn today_days(&self, now: Instant) -> Option<(NaiveDate, NaiveDate)> {
        (self.shown(PanelKind::Notifications) && self.wide(now) > 0.0).then(|| {
            let today = super::calendar::today();
            (
                today,
                today + subline_calendar::Duration::days(AHEAD_DAYS + 1),
            )
        })
    }

    /// The column at `rect` as scrolled now.
    fn today_scrolled(
        &mut self,
        cx: &Cx,
        kit: &PageKit,
        rect: Rectangle<i32, Logical>,
    ) -> Scrolled {
        let scroll = self.today.scroll.value(cx.frame).round() as i32;
        let (layout, facts) = self.today_layout(cx, kit, rect.loc - Point::from((0, scroll)));
        let max = (layout.h - rect.size.h).max(0) as f64;
        Scrolled { layout, facts, max }
    }

    /// A finger or the wheel on the today column: up or down it scrolls a column taller than it
    /// shows; a tap on an event goes to the calendar tab on its day. True if it keeps it.
    pub(super) fn today_input(
        &mut self,
        cx: &mut Cx,
        kit: &mut PageKit,
        paint: &mut Paint,
        input: PageInput,
    ) -> bool {
        let Some(rect) = self
            .rects(PanelKind::Notifications, cx, kit, paint)
            .and_then(|r| r.today)
        else {
            return false;
        };
        let now = cx.frame;
        let Scrolled {
            layout: l,
            facts,
            max,
        } = self.today_scrolled(cx, kit, rect);
        let threshold = cx.mm(cx.config.move_threshold_mm);
        match input {
            PageInput::Down { slot, pos } => {
                let (from, gliding) = self.today.scroll.grab(now, cx.mm(10.0));
                let line = l
                    .lines
                    .iter()
                    .find(|(r, _)| r.to_f64().contains(pos) && rect.to_f64().contains(pos))
                    .map(|(_, line)| *line)
                    .filter(|_| !gliding);
                self.today.touch = Some(TodayTouch {
                    track: TouchTrack::new(slot, pos, cx.config.velocity_window_us),
                    line,
                    from,
                });
                false
            }
            PageInput::Motion {
                t_us,
                pos,
                panel_moved,
            } => {
                let Some(touch) = &mut self.today.touch else {
                    return false;
                };
                touch.track.last = pos;
                let d = touch.track.moved();
                if d.x.hypot(d.y) > threshold {
                    touch.line = None;
                }
                let at_end = touch.from >= max - 0.5;
                if touch.track.axis.is_none()
                    && !panel_moved
                    && d.y.abs() > threshold
                    && d.y.abs() >= d.x.abs()
                    && max > 0.0
                    && !(d.y < 0.0 && at_end)
                {
                    touch.track.axis = Some(Axis::Vertical);
                }
                if touch.track.axis != Some(Axis::Vertical) {
                    return false;
                }
                let raw = touch.from - d.y;
                touch.track.velocity.push(t_us, raw);
                self.today
                    .scroll
                    .fit(0.0, max, rect.size.h as f64 * crate::theme::GIVE)
                    .drag(raw);
                cx.redraw();
                true
            }
            PageInput::Up { panel_moved, .. } => {
                let Some(touch) = self.today.touch.take() else {
                    return false;
                };
                let scroll = self.today.scroll.within(0.0, max);
                if touch.track.axis == Some(Axis::Vertical) {
                    scroll.release(touch.track.velocity.velocity(), now, cx.config);
                    return true;
                }
                scroll.settle(now, cx.config.spring_omega);
                match touch.line.filter(|_| !panel_moved) {
                    Some(Line::Event(i)) => {
                        if let Some(o) = facts.events.get(i) {
                            self.today_open(cx, kit, day_of(o, facts.today));
                        }
                        true
                    }
                    Some(Line::Head(_) | Line::Nothing | Line::Clock(_)) | None => false,
                }
            }
            PageInput::Cancel => {
                self.today.touch = None;
                self.today
                    .scroll
                    .within(0.0, max)
                    .settle(now, cx.config.spring_omega);
                true
            }
            PageInput::Scroll { delta, .. } => {
                if max <= 0.0 || delta.y == 0.0 {
                    return false;
                }
                self.today
                    .scroll
                    .within(0.0, max)
                    .wheel(delta.y, now, cx.config.spring_omega);
                true
            }
            PageInput::Key { .. } | PageInput::KeyUp { .. } | PageInput::Secondary { .. } => false,
        }
    }

    /// The calendar tab, on `day`; nothing where that tab is off.
    fn today_open(&mut self, cx: &mut Cx, kit: &PageKit, day: NaiveDate) {
        let tabs = super::tabs::tabs(cx.settings, kit.providers, PanelKind::Notifications);
        let Some(index) = tabs.iter().position(|t| *t == PageId::Calendar) else {
            return;
        };
        self.calendar.show(day);
        self.go_tab(cx, kit, index, 0.0);
    }

    pub(super) fn today_elements<R>(
        &mut self,
        cx: &mut Cx,
        kit: &mut PageKit,
        draw: &mut Draw<R>,
        rect: Rectangle<i32, Logical>,
    ) -> Vec<ShellElement<R>>
    where
        R: crate::bake::Bake,
    {
        let Scrolled {
            layout: l, facts, ..
        } = self.today_scrolled(cx, kit, rect);
        let agenda = &kit.providers.calendar;
        let (paint, renderer, scale) = (&mut *draw.paint, &mut *draw.renderer, draw.scale);
        let mut elements = Vec::new();
        let today = facts.today;
        let date = paint.label(
            &time::month_day(today.month(), today.day()),
            DATE_FONT,
            pal().white,
            scale,
        );
        let at = Point::from((l.date.loc.x, l.date.loc.y + (DATE_H - date.size.h) / 2));
        elements.extend(date.shell(renderer, at, scale, 1.0));
        let weekday = time::weekday_name(today.weekday().num_days_from_sunday());
        let day = paint.label(&weekday, FONT_SMALL, pal().muted, scale);
        let at = Point::from((
            l.weekday.loc.x,
            l.weekday.loc.y + (WEEKDAY_H - day.size.h) / 2,
        ));
        elements.extend(day.shell(renderer, at, scale, 1.0));
        for (r, line) in &l.lines {
            match *line {
                Line::Head(day) => {
                    let h = paint.label(&head(day, today), FONT_SMALL, pal().muted, scale);
                    let at = Point::from((r.loc.x, r.loc.y + (r.size.h - h.size.h) / 2));
                    elements.extend(h.shell(renderer, at, scale, 1.0));
                }
                Line::Event(i) => {
                    let Some(o) = facts.events.get(i) else {
                        continue;
                    };
                    let when = time_of(o, day_of(o, today));
                    let bar = Some(agenda.color(o));
                    elements.extend(event_row(
                        paint,
                        renderer,
                        scale,
                        *r,
                        &when,
                        o.title.clone(),
                        bar,
                    ));
                }
                Line::Nothing => {
                    elements.extend(crate::draw::centered(
                        paint,
                        renderer,
                        &tr!("today-nothing"),
                        FONT,
                        pal().dim_cool,
                        *r,
                        scale,
                        1.0,
                    ));
                }
                Line::Clock(i) => {
                    let Some(clock) = facts.clocks.get(i) else {
                        continue;
                    };
                    elements.extend(clock_elements(paint, renderer, scale, *r, clock));
                }
            }
        }
        let clip = rect.to_physical_precise_round(scale);
        let elements = crate::draw::cropped(elements, clip, scale);
        let midnight = cx.frame + Duration::from_secs(time::to_midnight());
        if self.today.wake.is_none_or(|w| w <= cx.frame) {
            self.today.wake = Some(midnight);
            cx.fx.push(Fx::WakeAt(midnight));
        }
        elements
    }

    /// The today column's lines on the notifications panel, for IPC: "event:<n>" from the first
    /// coming, "clock:<city>"; and its clocks as they read.
    pub(super) fn today_hits(
        &mut self,
        cx: &Cx,
        kit: &mut PageKit,
        rect: Rectangle<i32, Logical>,
    ) -> (Vec<subline_ipc::ButtonRect>, Vec<subline_ipc::WorldClock>) {
        let Scrolled {
            layout: l, facts, ..
        } = self.today_scrolled(cx, kit, rect);
        let origin = cx.viewport.loc;
        let hits = l
            .lines
            .iter()
            .filter_map(|(r, line)| {
                let name = match *line {
                    Line::Event(i) => format!("event:{i}"),
                    Line::Clock(i) => format!("clock:{}", facts.clocks.get(i)?.city),
                    Line::Head(_) | Line::Nothing => return None,
                };
                Some(subline_ipc::ButtonRect {
                    name,
                    rect: [r.loc.x - origin.x, r.loc.y - origin.y, r.size.w, r.size.h],
                })
            })
            .collect();
        let clocks = facts
            .clocks
            .iter()
            .map(|c| subline_ipc::WorldClock {
                city: c.city.clone(),
                time: c.time.format("%H:%M").to_string(),
                note: clock_note(c),
            })
            .collect();
        (hits, clocks)
    }
}

/// A world clock's row: the city and under it the day there and how far ahead; the time at the
/// right.
fn clock_elements<R>(
    paint: &mut Paint,
    renderer: &mut R,
    scale: f64,
    r: Rectangle<i32, Logical>,
    clock: &ZoneClock,
) -> Vec<ShellElement<R>>
where
    R: crate::bake::Bake,
{
    let mut elements = Vec::new();
    let time = paint.label(
        &format!("{:02}:{:02}", clock.time.hour(), clock.time.minute()),
        FONT_BODY,
        pal().white,
        scale,
    );
    let tw = time.size.w;
    let at = Point::from((
        r.loc.x + r.size.w - tw,
        r.loc.y + (r.size.h - time.size.h) / 2,
    ));
    elements.extend(time.shell(renderer, at, scale, 1.0));
    let one = Block {
        width: r.size.w - tw - SPACE_M,
        lines: 1,
        bold: false,
    };
    let note = clock_note(clock);
    let note_h = if note.is_empty() {
        0
    } else {
        paint.label(&note, FONT_SMALL, pal().muted, scale).size.h
    };
    let city = paint.block(&clock.city, FONT, pal().white, scale, one);
    let city_h = city.size.h;
    let top = r.loc.y + (r.size.h - city_h - note_h) / 2;
    elements.extend(city.shell(renderer, Point::from((r.loc.x, top)), scale, 1.0));
    if !note.is_empty() {
        let n = paint.label(&note, FONT_SMALL, pal().muted, scale);
        elements.extend(n.shell(renderer, Point::from((r.loc.x, top + city_h)), scale, 1.0));
    }
    elements
}

#[cfg(test)]
mod tests {
    use super::*;
    use subline_calendar::NaiveDateTime;

    fn day(m: u32, d: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(2026, m, d).unwrap()
    }

    fn o(title: &str, start: &str, end: &str) -> Occurrence {
        let at = |t: &str| NaiveDateTime::parse_from_str(t, "%Y-%m-%d %H:%M").unwrap();
        Occurrence {
            calendar: 0,
            title: title.into(),
            start: at(start),
            end: at(end),
            all_day: false,
        }
    }

    #[test]
    fn what_comes_next_is_not_over_and_within_two_weeks() {
        let agenda = crate::providers::Agenda {
            occurrences: vec![
                o("later", "2026-10-20 10:00", "2026-10-20 11:00"),
                o("over", "2026-10-13 08:00", "2026-10-13 09:00"),
                o("now", "2026-10-13 09:00", "2026-10-13 10:00"),
                o("far", "2026-10-28 10:00", "2026-10-28 11:00"),
                o("soon", "2026-10-13 12:00", "2026-10-13 13:00"),
            ],
            ..Default::default()
        };
        let now = day(10, 13).and_hms_opt(9, 41, 0).unwrap();
        let titles: Vec<&str> = upcoming(&agenda, now, UPCOMING)
            .iter()
            .map(|o| o.title.as_str())
            .collect();
        assert_eq!(titles, ["now", "soon", "later"]);
    }

    #[test]
    fn days_past_today_have_a_head_and_no_events_one_line() {
        let today = day(10, 13);
        let l = layout(
            Point::from((0, 0)),
            504,
            &[today, day(10, 14), day(10, 14), day(10, 16)],
            today,
            2,
        );
        let lines: Vec<Line> = l.lines.iter().map(|(_, l)| *l).collect();
        assert_eq!(
            lines,
            [
                Line::Event(0),
                Line::Head(day(10, 14)),
                Line::Event(1),
                Line::Event(2),
                Line::Head(day(10, 16)),
                Line::Event(3),
                Line::Clock(0),
                Line::Clock(1),
            ]
        );
        assert!(l.lines.windows(2).all(|w| w[0].0.loc.y < w[1].0.loc.y));
        let empty = layout(Point::from((0, 0)), 504, &[], today, 0);
        assert_eq!(
            empty.lines.iter().map(|(_, l)| *l).collect::<Vec<_>>(),
            [Line::Nothing]
        );
        assert!(empty.h < l.h);
    }

    #[test]
    fn a_clock_says_its_day_and_how_far_ahead() {
        let clock = |days, ahead_min| ZoneClock {
            city: "Seoul".into(),
            time: day(10, 13).and_hms_opt(18, 41, 0).unwrap(),
            days,
            ahead_min,
        };
        subline_i18n::with_lang(subline_i18n::Lang::Ko, || {
            assert_eq!(clock_note(&clock(0, 540)), "+9시간");
            assert_eq!(clock_note(&clock(1, 540)), "내일 · +9시간");
            assert_eq!(clock_note(&clock(-1, -450)), "어제 · −7시간 30분");
            assert_eq!(clock_note(&clock(0, 30)), "+30분");
            assert_eq!(clock_note(&clock(0, 0)), "");
        });
        assert_eq!(head(day(10, 16), day(10, 13)).is_empty(), false);
    }
}
