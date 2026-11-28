//! The calendar tab: a month of days that slides sideways under the finger, and what is on the
//! day picked. It only shows: events come from the calendar provider.

use std::time::{Duration, Instant};

use smithay::{
    input::keyboard::Keysym,
    utils::{Logical, Point, Rectangle, Size},
};
use subline_calendar::{
    Datelike, NaiveDate, NaiveDateTime, Occurrence, WEEKS, add_months, grid_start,
};
use subline_gesture::{VelocityTracker, projected};
use subline_i18n::tr;

use super::{PageInput, PageKit};
use crate::motion::Slide;
use crate::providers::Agenda;
use crate::theme::{SPACE_L, SPACE_S};
use crate::{
    look::pal,
    theme::{FONT, FONT_BODY, FONT_SMALL},
};
use crate::{
    render::ShellElement,
    surfaces::{Cx, Draw, Fx},
    text::Block,
    time,
};

const HEAD_H: i32 = 44;
const ARROW: i32 = 40;
const WEEKDAYS_H: i32 = 24;
const CELL_H: i32 = 44;
const DAY: i32 = 34;
const DOT: i32 = 5;
const DOTS: usize = 3;
pub(super) const LIST_HEAD_H: i32 = 30;
pub(super) const ROW_H: i32 = 36;
/// Rows of events under the month; the list keeps this height whatever the day.
pub(super) const ROWS: usize = 4;
const BAR_W: i32 = 4;
const TIME_W: i32 = 92;
/// Upcoming events are looked for this many days ahead, here and in the today column.
pub(super) const AHEAD_DAYS: i64 = 14;
const UPCOMING: usize = 3;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Hit {
    Previous,
    Next,
    /// The month's name: back to today.
    Title,
    /// One of the grid's days, counted from its first.
    Day(usize),
}

pub(super) struct CalendarLayout {
    pub(super) size: Size<i32, Logical>,
    pub(super) title: Rectangle<i32, Logical>,
    pub(super) previous: Rectangle<i32, Logical>,
    pub(super) next: Rectangle<i32, Logical>,
    pub(super) weekdays: Rectangle<i32, Logical>,
    /// The days, `WEEKS` rows of seven.
    pub(super) grid: Rectangle<i32, Logical>,
    /// A finger that goes sideways from here slides the months.
    pub(super) slides: Rectangle<i32, Logical>,
    pub(super) list_head: Rectangle<i32, Logical>,
    pub(super) rows: Vec<Rectangle<i32, Logical>>,
}

pub(super) fn layout(loc: Point<i32, Logical>, width: i32) -> CalendarLayout {
    let (x, inner) = (loc.x + SPACE_L, width - 2 * SPACE_L);
    let mut y = loc.y + SPACE_S;
    let previous = Rectangle::new((x, y + (HEAD_H - ARROW) / 2).into(), (ARROW, ARROW).into());
    let next = Rectangle::new(
        (x + inner - ARROW, previous.loc.y).into(),
        (ARROW, ARROW).into(),
    );
    let title = Rectangle::new((x + ARROW, y).into(), (inner - 2 * ARROW, HEAD_H).into());
    let top = y;
    y += HEAD_H;
    let weekdays = Rectangle::new((x, y).into(), (inner, WEEKDAYS_H).into());
    y += WEEKDAYS_H;
    let grid = Rectangle::new((x, y).into(), (inner, CELL_H * WEEKS as i32).into());
    y += grid.size.h;
    let slides = Rectangle::new((loc.x, top).into(), (width, y - top).into());
    y += SPACE_S;
    let list_head = Rectangle::new((x, y).into(), (inner, LIST_HEAD_H).into());
    y += LIST_HEAD_H;
    let rows = (0..ROWS as i32)
        .map(|i| Rectangle::new((x, y + i * ROW_H).into(), (inner, ROW_H).into()))
        .collect();
    y += ROW_H * ROWS as i32 + SPACE_L;
    CalendarLayout {
        size: (width, y - loc.y).into(),
        title,
        previous,
        next,
        weekdays,
        grid,
        slides,
        list_head,
        rows,
    }
}

/// Day `i` of the grid, rows of seven from the top left.
pub(super) fn cell(grid: Rectangle<i32, Logical>, i: usize) -> Rectangle<i32, Logical> {
    let (col, row) = ((i % 7) as i32, (i / 7) as i32);
    let x0 = grid.loc.x + grid.size.w * col / 7;
    let x1 = grid.loc.x + grid.size.w * (col + 1) / 7;
    Rectangle::new(
        (x0, grid.loc.y + row * CELL_H).into(),
        (x1 - x0, CELL_H).into(),
    )
}

impl CalendarLayout {
    pub(super) fn hit(&self, pos: Point<f64, Logical>) -> Option<Hit> {
        if self.previous.to_f64().contains(pos) {
            return Some(Hit::Previous);
        }
        if self.next.to_f64().contains(pos) {
            return Some(Hit::Next);
        }
        if self.title.to_f64().contains(pos) {
            return Some(Hit::Title);
        }
        (0..WEEKS * 7)
            .find(|i| cell(self.grid, *i).to_f64().contains(pos))
            .map(Hit::Day)
    }
}

/// The month a slide comes to rest on, counted from where it began: where it was let go,
/// carried on by its speed [months/s], one month at most.
pub(super) fn snap_month(from: f64, pos: f64, velocity: f64, decel_s: f64) -> f64 {
    projected(pos, velocity, decel_s)
        .round()
        .clamp(from - 1.0, from + 1.0)
}

/// What is not over at `from` and starts within `AHEAD_DAYS` of it, the first `n` by their start.
pub(super) fn upcoming(agenda: &Agenda, from: NaiveDateTime, n: usize) -> Vec<&Occurrence> {
    let until = from + subline_calendar::Duration::days(AHEAD_DAYS);
    let mut next: Vec<&Occurrence> = agenda
        .occurrences
        .iter()
        .filter(|o| (o.end > from || o.start >= from) && o.start < until)
        .collect();
    next.sort_by_key(|o| (o.start, !o.all_day));
    next.truncate(n);
    next
}

/// What a row's time says, on `day`: the start, or "~end" on the last day of one that began
/// before, else all day.
pub(super) fn time_of(o: &Occurrence, day: NaiveDate) -> String {
    if o.all_day {
        return tr!("calendar-all-day");
    }
    if o.start.date() == day {
        return o.start.format("%H:%M").to_string();
    }
    if o.end.date() == day && o.end.time() > subline_calendar::NaiveTime::MIN {
        return format!("~{}", o.end.format("%H:%M"));
    }
    tr!("calendar-all-day")
}

/// What the list under the month holds.
#[derive(Debug, PartialEq)]
pub(super) enum List<'a> {
    /// The day's events; `more` past those shown.
    Day {
        events: Vec<&'a Occurrence>,
        more: usize,
    },
    /// Nothing today: what comes next.
    Upcoming(Vec<&'a Occurrence>),
    Nothing,
}

pub(super) fn list<'a>(agenda: &'a Agenda, day: NaiveDate, today: NaiveDate) -> List<'a> {
    let mut events: Vec<&Occurrence> = agenda.on(day).collect();
    events.sort_by_key(|o| (!o.all_day && o.start.date() == day, o.start));
    if events.is_empty() && day == today {
        let from = (today + subline_calendar::Duration::days(1))
            .and_time(subline_calendar::NaiveTime::MIN);
        let next = upcoming(agenda, from, UPCOMING);
        return if next.is_empty() {
            List::Nothing
        } else {
            List::Upcoming(next)
        };
    }
    if events.is_empty() {
        return List::Nothing;
    }
    let more = if events.len() > ROWS {
        events.len() - (ROWS - 1)
    } else {
        0
    };
    events.truncate(if more > 0 { ROWS - 1 } else { ROWS });
    List::Day { events, more }
}

fn date(year: i32, month: u32, day: u32) -> NaiveDate {
    NaiveDate::from_ymd_opt(year, month, day).unwrap_or_default()
}

pub(super) fn today() -> NaiveDate {
    let (y, m, d) = time::today();
    date(y, m, d)
}

struct CalendarTouch {
    start: Point<f64, Logical>,
    hit: Option<Hit>,
    moved: bool,
    /// Sideways over the month: the months follow it, from where they stood when it landed.
    sliding: Option<f64>,
    /// It landed on months still sliding, which it stopped: not a tap.
    caught: bool,
}

/// A display's calendar tab as it is shown and touched there. Out of sight it goes back to
/// today.
#[derive(Default)]
pub struct CalendarView {
    /// The month at the slide's 0; None is today's.
    month: Option<(i32, u32)>,
    /// The day picked; None is today.
    chosen: Option<NaiveDate>,
    /// Where the months stand, in months from `month`.
    slide: Slide,
    touch: Option<CalendarTouch>,
    swipe: Option<VelocityTracker>,
    wake: Option<Instant>,
    /// The wheel turned since it last moved a month, logical px.
    wheel: f64,
}

/// How far the wheel turns for a month.
const WHEEL_MONTH: f64 = 60.0;

impl CalendarView {
    fn month(&self, today: NaiveDate) -> (i32, u32) {
        self.month.unwrap_or((today.year(), today.month()))
    }

    fn chosen(&self, today: NaiveDate) -> NaiveDate {
        self.chosen.unwrap_or(today)
    }

    /// The months in sight: `month` and the one sliding in.
    fn sliding(&self, now: Instant, today: NaiveDate) -> Vec<(i32, (i32, u32))> {
        let pos = self.slide.value(now);
        let (y, m) = self.month(today);
        let (a, b) = (pos.floor() as i32, pos.ceil() as i32);
        (a..=b).map(|k| (k, add_months(y, m, k))).collect()
    }

    /// The days to read: the months in sight, and the days ahead of today for what comes next.
    pub(super) fn days(&self, now: Instant, today: NaiveDate) -> (NaiveDate, NaiveDate) {
        let months = self.sliding(now, today);
        let (first, last) = (months[0].1, months[months.len() - 1].1);
        let from = grid_start(first.0, first.1).min(today);
        let to = (grid_start(last.0, last.1) + subline_calendar::Duration::days(7 * WEEKS as i64))
            .max(today + subline_calendar::Duration::days(AHEAD_DAYS + 1));
        (from, to)
    }

    /// To `day`'s month with `day` picked.
    pub(super) fn show(&mut self, day: NaiveDate) {
        let today = today();
        *self = Self {
            month: Some((day.year(), day.month())),
            chosen: (day != today).then_some(day),
            wake: self.wake,
            ..Default::default()
        };
    }

    pub(super) fn animating(&self) -> bool {
        self.slide.motion.is_moving()
    }

    /// Settled on another month, that month is the one at 0.
    fn tick(&mut self, now: Instant) {
        if self.slide.settled(now, crate::motion::SETTLED)
            && self.slide.target != 0.0
            && self.touch.as_ref().is_none_or(|t| t.sliding.is_none())
        {
            let today = today();
            let (y, m) = self.month(today);
            let (y, m) = add_months(y, m, self.slide.target as i32);
            self.month = Some((y, m));
            self.slide = Slide::at(0.0);
            let chosen = self.chosen(today);
            if (chosen.year(), chosen.month()) != (y, m) {
                self.chosen = ((today.year(), today.month()) != (y, m)).then(|| date(y, m, 1));
            }
        }
    }

    fn go(&mut self, cx: &mut Cx, target: f64, velocity: f64) {
        self.slide
            .go(target, velocity, Instant::now(), cx.config.spring_omega);
        cx.redraw();
    }

    fn tap(&mut self, cx: &mut Cx, hit: Hit) {
        let today = today();
        let at = self.slide.target;
        match hit {
            Hit::Previous => self.go(cx, at - 1.0, 0.0),
            Hit::Next => self.go(cx, at + 1.0, 0.0),
            Hit::Title => {
                *self = Self::default();
                cx.redraw();
            }
            Hit::Day(i) => {
                let (y, m) = self.month(today);
                let shown = add_months(y, m, at as i32);
                let day = grid_start(shown.0, shown.1) + subline_calendar::Duration::days(i as i64);
                self.chosen = (day != today).then_some(day);
                let step = (day.year() * 12 + day.month() as i32) - (shown.0 * 12 + shown.1 as i32);
                if step != 0 {
                    self.go(cx, at + step as f64, 0.0);
                }
                cx.redraw();
            }
        }
    }
}

/// An event's row as the list under the month draws it: its calendar's colour as a bar (none for
/// a row that is no event), when, and its title.
pub(super) fn event_row<R>(
    paint: &mut crate::text::Paint,
    renderer: &mut R,
    scale: f64,
    r: Rectangle<i32, Logical>,
    when: &str,
    title: String,
    bar: Option<[u8; 4]>,
) -> Vec<ShellElement<R>>
where
    R: crate::bake::Bake,
{
    let mut elements = Vec::new();
    let mid = r.loc.y + r.size.h / 2;
    let t = paint.label(when, FONT_SMALL, pal().muted, scale);
    elements.extend(t.shell(
        renderer,
        Point::from((r.loc.x + BAR_W + 10, mid - t.size.h / 2)),
        scale,
        1.0,
    ));
    let title = if title.is_empty() && bar.is_some() {
        tr!("calendar-untitled")
    } else {
        title
    };
    let x = r.loc.x + BAR_W + 10 + TIME_W;
    let one = Block {
        width: r.loc.x + r.size.w - x,
        lines: 1,
        bold: false,
    };
    let color = if bar.is_some() {
        pal().white
    } else {
        pal().dim_cool
    };
    let t = paint.block(&title, FONT, color, scale, one);
    elements.extend(t.shell(renderer, Point::from((x, mid - t.size.h / 2)), scale, 1.0));
    if let Some(bar) = bar {
        let mark = Rectangle::<i32, Logical>::new(
            (r.loc.x, r.loc.y + 7).into(),
            (BAR_W, r.size.h - 14).into(),
        );
        elements.extend(
            paint
                .rounded(mark.size, BAR_W / 2, bar, scale)
                .shell(renderer, mark.loc, scale, 1.0),
        );
    }
    elements
}

pub(super) fn size(cx: &Cx) -> Size<i32, Logical> {
    layout(Point::from((0, 0)), crate::notify::notes_width(cx.viewport)).size
}

impl super::Panel {
    fn calendar_layout(
        &mut self,
        cx: &Cx,
        kit: &mut PageKit,
        paint: &mut crate::text::Paint,
    ) -> Option<CalendarLayout> {
        let rect = self.page_rect(super::PageId::Calendar, cx, kit, paint)?;
        Some(layout(rect.loc, rect.size.w))
    }

    /// True while it keeps the finger: sideways over the month it slides the months; a tap acts
    /// on lifting; up or down is the panel's.
    pub(super) fn calendar_input(
        &mut self,
        cx: &mut Cx,
        kit: &mut PageKit,
        paint: &mut crate::text::Paint,
        input: PageInput,
    ) -> bool {
        let now = Instant::now();
        match input {
            PageInput::Down { pos, .. } => {
                let Some(layout) = self.calendar_layout(cx, kit, paint) else {
                    return false;
                };
                let view = &mut self.calendar;
                let caught = view.slide.motion.is_moving();
                if caught {
                    let at = view.slide.value(now);
                    view.slide.hold(at);
                }
                let hit = layout.hit(pos);
                view.touch = Some(CalendarTouch {
                    start: pos,
                    hit,
                    moved: false,
                    sliding: None,
                    caught,
                });
                true
            }
            PageInput::Motion {
                t_us,
                pos,
                panel_moved,
            } => {
                let threshold = cx.mm(cx.config.move_threshold_mm);
                let Some(layout) = self.calendar_layout(cx, kit, paint) else {
                    return false;
                };
                let width = layout.grid.size.w.max(1) as f64;
                let slides = self
                    .calendar
                    .touch
                    .as_ref()
                    .is_some_and(|t| layout.slides.to_f64().contains(t.start));
                let view = &mut self.calendar;
                let Some(touch) = &mut view.touch else {
                    return false;
                };
                let d = pos - touch.start;
                if touch.sliding.is_none()
                    && !touch.moved
                    && !panel_moved
                    && d.x.hypot(d.y) > threshold
                {
                    if slides && d.x.abs() > d.y.abs() {
                        touch.sliding = Some(view.slide.value(now));
                        view.swipe = Some(VelocityTracker::new(cx.config.velocity_window_us));
                    } else {
                        touch.moved = true;
                    }
                }
                let Some(from) = touch.sliding else {
                    return false;
                };
                let pulled = from - d.x / width;
                if let Some(swipe) = &mut view.swipe {
                    swipe.push(t_us, pulled);
                }
                view.slide.hold(pulled);
                cx.redraw();
                true
            }
            PageInput::Up { panel_moved, .. } => {
                let view = &mut self.calendar;
                let Some(touch) = view.touch.take() else {
                    return false;
                };
                if let Some(from) = touch.sliding {
                    let velocity = view.swipe.take().map_or(0.0, |s| s.velocity());
                    let target = snap_month(
                        from.round(),
                        view.slide.value(now),
                        velocity,
                        cx.config.projection_decel_s,
                    );
                    view.go(cx, target, velocity);
                    return true;
                }
                if touch.caught {
                    let at = view.slide.value(now).round();
                    view.go(cx, at, 0.0);
                }
                if panel_moved || touch.moved {
                    return false;
                }
                match touch.hit {
                    Some(hit) if !touch.caught => {
                        view.tap(cx, hit);
                        true
                    }
                    _ => touch.caught,
                }
            }
            PageInput::Cancel => {
                let view = &mut self.calendar;
                if view
                    .touch
                    .take()
                    .is_some_and(|t| t.sliding.is_some() || t.caught)
                {
                    let at = view.slide.value(now).round();
                    view.go(cx, at, 0.0);
                }
                view.swipe = None;
                true
            }
            // Down or right is the next month, as a finger going left or up is.
            PageInput::Scroll { delta, .. } => {
                let view = &mut self.calendar;
                view.wheel += if delta.y != 0.0 { delta.y } else { delta.x };
                let months = (view.wheel / WHEEL_MONTH).trunc();
                if months != 0.0 {
                    view.wheel -= months * WHEEL_MONTH;
                    let at = view.slide.target.round() + months.signum();
                    view.go(cx, at, 0.0);
                }
                true
            }
            PageInput::Key {
                sym: sym @ (Keysym::Page_Up | Keysym::Page_Down),
                ..
            } => {
                let view = &mut self.calendar;
                let at =
                    view.slide.target.round() + if sym == Keysym::Page_Down { 1.0 } else { -1.0 };
                view.go(cx, at, 0.0);
                true
            }
            PageInput::Key { .. } | PageInput::KeyUp { .. } | PageInput::Secondary { .. } => false,
        }
    }

    /// Out of sight it goes back to today's month and today; a settled slide moves the month on.
    pub fn calendar_tick(&mut self, in_sight: bool, now: Instant) {
        if !in_sight {
            if self.calendar.month.is_some()
                || self.calendar.chosen.is_some()
                || self.calendar.slide.target != 0.0
            {
                self.calendar = CalendarView {
                    wake: self.calendar.wake,
                    ..Default::default()
                };
            }
            self.calendar.touch = None;
            return;
        }
        self.calendar.tick(now);
    }

    /// The month shown or sprung to, "2026-10".
    pub fn calendar_month(&self) -> String {
        let (y, m) = self.calendar.month(today());
        let (y, m) = add_months(y, m, self.calendar.slide.target.round() as i32);
        format!("{y}-{m:02}")
    }

    /// The day picked, "2026-10-13".
    pub fn calendar_day(&self) -> String {
        self.calendar.chosen(today()).format("%Y-%m-%d").to_string()
    }

    /// The days this display's calendar tab reads while in sight.
    pub fn calendar_days(&self, now: Instant) -> (NaiveDate, NaiveDate) {
        self.calendar.days(now, today())
    }

    pub(super) fn calendar_elements<R>(
        &mut self,
        cx: &mut Cx,
        kit: &mut PageKit,
        draw: &mut Draw<R>,
        rect: Rectangle<i32, Logical>,
    ) -> Vec<ShellElement<R>>
    where
        R: crate::bake::Bake,
    {
        let today = today();
        let accent = super::monitor::accent(cx);
        let l = layout(rect.loc, rect.size.w);
        let agenda = kit.providers.calendar.clone();
        let view = &self.calendar;
        let now = cx.frame;
        let pos = view.slide.value(now);
        let (y0, m0) = view.month(today);
        let chosen = view.chosen(today);
        let months = view.sliding(now, today);
        let clip = match self.clip {
            Some(c) => c.intersection(l.grid),
            None => Some(l.grid),
        };
        let mut elements = Vec::new();
        let mut shapes: Vec<(Rectangle<i32, Logical>, i32, [u8; 4])> = Vec::new();
        let (paint, renderer, scale) = (&mut *draw.paint, &mut *draw.renderer, draw.scale);

        let near = add_months(y0, m0, pos.round() as i32);
        let bold = Block {
            width: l.title.size.w,
            lines: 1,
            bold: true,
        };
        let title = paint.block(
            &time::month_title(near.0, near.1),
            FONT_BODY,
            pal().white,
            scale,
            bold,
        );
        elements.extend(title.shell(renderer, title.centered_in(l.title), scale, 1.0));
        for (r, mark) in [(l.previous, "‹"), (l.next, "›")] {
            elements.extend(crate::draw::centered(
                paint,
                renderer,
                mark,
                22.0,
                pal().white,
                r,
                scale,
                1.0,
            ));
            shapes.push((r, r.size.w / 2, pal().raised));
        }
        for i in 0..7 {
            let c = Rectangle::new(
                (cell(l.grid, i).loc.x, l.weekdays.loc.y).into(),
                (cell(l.grid, i).size.w, WEEKDAYS_H).into(),
            );
            elements.extend(crate::draw::centered(
                paint,
                renderer,
                &time::weekday_short(i as u32),
                FONT_SMALL,
                pal().muted,
                c,
                scale,
                1.0,
            ));
        }

        let mut grid_elements = Vec::new();
        let mut grid_shapes: Vec<(Rectangle<i32, Logical>, i32, [u8; 4])> = Vec::new();
        for (k, (y, m)) in months {
            let dx = ((k as f64 - pos) * l.grid.size.w as f64).round() as i32;
            let start = grid_start(y, m);
            for i in 0..WEEKS * 7 {
                let day = start + subline_calendar::Duration::days(i as i64);
                let mut c = cell(l.grid, i);
                c.loc.x += dx;
                let mid = c.loc + Point::from((c.size.w / 2, c.size.h / 2));
                let circle = Rectangle::new(
                    (mid.x - DAY / 2, mid.y - DAY / 2 - 2).into(),
                    (DAY, DAY).into(),
                );
                let inside = day.month() == m;
                let color = if inside || day == today {
                    pal().white
                } else {
                    pal().faint_cool
                };
                let number = paint.label(&day.day().to_string(), FONT, color, scale);
                let at = Point::from((
                    mid.x - number.size.w / 2,
                    circle.loc.y + (DAY - number.size.h) / 2,
                ));
                grid_elements.extend(number.shell(renderer, at, scale, 1.0));
                if day == today {
                    grid_shapes.push((circle, DAY / 2, accent));
                } else if day == chosen && inside {
                    let inner =
                        Rectangle::new(circle.loc + Point::from((2, 2)), (DAY - 4, DAY - 4).into());
                    grid_shapes.push((inner, DAY / 2 - 2, pal().panel_bg));
                    grid_shapes.push((circle, DAY / 2, accent));
                }
                let mut colors: Vec<[u8; 4]> = Vec::new();
                for o in agenda.on(day) {
                    let c = agenda.color(o);
                    if !colors.contains(&c) && colors.len() < DOTS {
                        colors.push(c);
                    }
                }
                let n = colors.len() as i32;
                let x0 = mid.x - (n * DOT + (n - 1).max(0) * 3) / 2;
                for (j, color) in colors.into_iter().enumerate() {
                    let dot = Rectangle::new(
                        (x0 + j as i32 * (DOT + 3), circle.loc.y + DAY + 2).into(),
                        (DOT, DOT).into(),
                    );
                    let color = if inside {
                        color
                    } else {
                        [color[0], color[1], color[2], 110]
                    };
                    grid_shapes.push((dot, DOT / 2, color));
                }
            }
        }
        for (r, radius, color) in grid_shapes {
            grid_elements.extend(
                paint
                    .rounded(r.size, radius, color, scale)
                    .shell(renderer, r.loc, scale, 1.0),
            );
        }
        if let Some(clip) = clip {
            elements.extend(crate::draw::cropped(
                grid_elements,
                clip.to_physical_precise_round(scale),
                scale,
            ));
        }

        let list = list(&agenda, chosen, today);
        let head = match (&list, chosen == today) {
            (List::Upcoming(_), _) => tr!("calendar-upcoming"),
            (_, true) => tr!("calendar-today"),
            _ => time::date_of(chosen.year(), chosen.month(), chosen.day()),
        };
        let h = paint.label(&head, FONT_SMALL, pal().muted, scale);
        let at = Point::from((
            l.list_head.loc.x,
            l.list_head.loc.y + (l.list_head.size.h - h.size.h) / 2,
        ));
        elements.extend(h.shell(renderer, at, scale, 1.0));
        let rows: Vec<(Option<&Occurrence>, String, String)> = match &list {
            List::Day { events, more } => {
                let mut rows: Vec<_> = events
                    .iter()
                    .map(|o| (Some(*o), time_of(o, chosen), o.title.clone()))
                    .collect();
                if *more > 0 {
                    rows.push((None, String::new(), tr!("calendar-more", n = *more as i64)));
                }
                rows
            }
            List::Upcoming(next) => next
                .iter()
                .map(|o| {
                    let when = if o.all_day {
                        tr!("calendar-all-day")
                    } else {
                        o.start.format("%H:%M").to_string()
                    };
                    (
                        Some(*o),
                        format!("{}/{} {when}", o.start.month(), o.start.day()),
                        o.title.clone(),
                    )
                })
                .collect(),
            List::Nothing => Vec::new(),
        };
        if rows.is_empty() {
            let area = Rectangle::new(
                l.rows[0].loc,
                (l.rows[0].size.w, ROW_H * ROWS as i32).into(),
            );
            elements.extend(crate::draw::centered(
                paint,
                renderer,
                &tr!("calendar-nothing"),
                FONT,
                pal().dim_cool,
                area,
                scale,
                1.0,
            ));
        }
        for ((o, when, title), r) in rows.into_iter().zip(&l.rows) {
            let bar = o.map(|o| agenda.color(o));
            elements.extend(event_row(paint, renderer, scale, *r, &when, title, bar));
        }
        for (r, radius, color) in shapes {
            elements.extend(
                paint
                    .rounded(r.size, radius, color, scale)
                    .shell(renderer, r.loc, scale, 1.0),
            );
        }
        let midnight = now + Duration::from_secs(time::to_midnight());
        if self.calendar.wake.is_none_or(|w| w <= now) {
            self.calendar.wake = Some(midnight);
            cx.fx.push(Fx::WakeAt(midnight));
        }
        elements
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use subline_calendar::NaiveDateTime;

    fn at(text: &str) -> NaiveDateTime {
        NaiveDateTime::parse_from_str(text, "%Y-%m-%d %H:%M").unwrap()
    }

    fn o(title: &str, start: &str, end: &str, all_day: bool) -> Occurrence {
        Occurrence {
            calendar: 0,
            title: title.into(),
            start: at(start),
            end: at(end),
            all_day,
        }
    }

    #[test]
    fn the_tab_lays_out_top_down() {
        let l = layout(Point::from((224, 82)), 504);
        assert!(
            l.title.loc.x > l.previous.loc.x + ARROW - 1
                && l.next.loc.x >= l.title.loc.x + l.title.size.w
        );
        assert_eq!(l.grid.loc.y, l.weekdays.loc.y + WEEKDAYS_H);
        assert_eq!(cell(l.grid, 0).loc, l.grid.loc);
        let last = cell(l.grid, WEEKS * 7 - 1);
        assert_eq!(
            (last.loc.x + last.size.w, last.loc.y + last.size.h),
            (l.grid.loc.x + l.grid.size.w, l.grid.loc.y + l.grid.size.h),
            "the days fill the grid"
        );
        assert!(l.list_head.loc.y >= l.grid.loc.y + l.grid.size.h);
        assert_eq!(l.size.h, l.rows[ROWS - 1].loc.y + ROW_H + SPACE_L - 82);
        assert_eq!(l.hit(Point::from((250.0, 110.0))), Some(Hit::Previous));
        assert_eq!(
            l.hit(cell(l.grid, 10).to_f64().loc + Point::from((5.0, 5.0))),
            Some(Hit::Day(10))
        );
        assert_eq!(l.hit(l.rows[0].to_f64().loc), None);
        assert!(
            l.slides.contains(l.title.loc)
                && l.slides.contains(cell(l.grid, 41).loc)
                && !l.slides.contains(l.list_head.loc)
        );
    }

    #[test]
    fn a_slide_goes_one_month_at_most() {
        let decel = 0.15;
        assert_eq!(snap_month(0.0, 0.4, 0.0, decel), 0.0);
        assert_eq!(snap_month(0.0, 0.6, 0.0, decel), 1.0);
        assert_eq!(
            snap_month(0.0, -0.2, -5.0, decel),
            -1.0,
            "a flick carries it"
        );
        assert_eq!(snap_month(0.0, 2.3, 0.0, decel), 1.0);
        assert_eq!(
            snap_month(3.0, 3.1, 9.0, decel),
            4.0,
            "from where it began, with no end"
        );
    }

    #[test]
    fn rows_say_when() {
        let day = NaiveDate::from_ymd_opt(2026, 10, 14).unwrap();
        subline_i18n::with_lang(subline_i18n::Lang::Ko, || {
            assert_eq!(
                time_of(&o("a", "2026-10-14 09:30", "2026-10-14 10:00", false), day),
                "09:30"
            );
            assert_eq!(
                time_of(&o("b", "2026-10-13 22:00", "2026-10-14 02:00", false), day),
                "~02:00"
            );
            assert_eq!(
                time_of(&o("c", "2026-10-12 22:00", "2026-10-16 02:00", false), day),
                "종일",
                "a middle day"
            );
            assert_eq!(
                time_of(&o("d", "2026-10-14 00:00", "2026-10-15 00:00", true), day),
                "종일"
            );
        });
    }

    #[test]
    fn the_list_is_the_days_or_what_comes_next() {
        let today = NaiveDate::from_ymd_opt(2026, 10, 13).unwrap();
        let day = |d| NaiveDate::from_ymd_opt(2026, 10, d).unwrap();
        let agenda = Agenda {
            occurrences: vec![
                o("trip", "2026-10-14 00:00", "2026-10-16 00:00", true),
                o("one", "2026-10-14 09:00", "2026-10-14 10:00", false),
                o("two", "2026-10-14 11:00", "2026-10-14 12:00", false),
                o("three", "2026-10-14 13:00", "2026-10-14 14:00", false),
                o("four", "2026-10-14 15:00", "2026-10-14 16:00", false),
                o("later", "2026-11-20 15:00", "2026-11-20 16:00", false),
            ],
            ..Agenda::default()
        };
        let titles =
            |events: &[&Occurrence]| events.iter().map(|o| o.title.clone()).collect::<Vec<_>>();
        match list(&agenda, day(14), today) {
            List::Day { events, more } => {
                assert_eq!(
                    titles(&events),
                    ["trip", "one", "two"],
                    "all day first; the last row says how many more"
                );
                assert_eq!(more, 2);
            }
            other => panic!("{other:?}"),
        }
        match list(&agenda, day(15), today) {
            List::Day { events, more } => {
                assert_eq!((titles(&events), more), (vec!["trip".to_owned()], 0))
            }
            other => panic!("{other:?}"),
        }
        match list(&agenda, today, today) {
            List::Upcoming(next) => assert_eq!(
                titles(&next),
                ["trip", "one", "two"],
                "nothing today: what comes next, not too far"
            ),
            other => panic!("{other:?}"),
        }
        assert_eq!(list(&agenda, day(20), today), List::Nothing);
    }
}
