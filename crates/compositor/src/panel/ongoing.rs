//! The strip of what is under way, pinned above the notifications panel's tab header on every
//! tab: its rows and their buttons, the "+N more" that opens it in place, its fingers.

use std::time::Instant;

use smithay::utils::{Logical, Point, Rectangle};
use subline_gesture::Axis;
use subline_i18n::tr;
use subline_ipc::CountdownCommand;

use super::{PageId, PageKit, Panel, PanelKind};
use crate::look::{Role, pal, role};
use crate::motion::{Scroller, Slide};
use crate::notify::LIST_PAD;
use crate::ongoing::OngoingRow;
use crate::theme::{FONT, FONT_LABEL, FONT_SMALL, RADIUS, ROW, SPACE_M, SPACE_S, SPACE_XS};
use crate::{
    render::ShellElement,
    surfaces::{Cx, Draw, Fx},
    text::{Block, Paint},
    touch::TouchTrack,
};

/// Rows shown before the last of them turns into "+N more".
const SHOWN: usize = 4;
/// A row's round buttons.
const BUTTON: i32 = ROW - 2 * SPACE_S;
/// A progress row's app icon.
const ICON: i32 = 24;
/// Its bar.
const BAR_H: i32 = 3;

/// A display's strip as it is shown and touched there.
#[derive(Default)]
pub struct StripView {
    /// How tall it is drawn, following what its rows need; none while the panel is away.
    height: Option<Slide>,
    /// "+N more" was tapped: all the rows, up to half the panel's height.
    open: bool,
    scroll: Scroller,
    touch: Option<StripTouch>,
}

struct StripTouch {
    track: TouchTrack,
    /// The entry under the finger.
    entry: Option<usize>,
    /// Where the strip was scrolled when it landed.
    from: f64,
}

impl StripView {
    pub fn animating(&self) -> bool {
        self.height.is_some_and(|h| h.motion.is_moving()) || self.scroll.slide.motion.is_moving()
    }
}

/// What a place in the strip shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Entry {
    /// The row at this place among the strip's rows.
    Row(usize),
    /// In place of the rest, how many there are.
    More(usize),
}

pub(super) struct StripLayout {
    /// The rows' part, the pad above them left out.
    pub rows: Rectangle<i32, Logical>,
    pub entries: Vec<(Rectangle<i32, Logical>, Entry)>,
    /// What the strip needs, its pad included.
    pub h: i32,
    pub scroll_max: f64,
}

/// The strip's places from `loc`, `width` wide, for `rows` rows: four at most and the fourth
/// "+N more", or `open` all of them, scrolling past `max_h`.
pub(super) fn strip_layout(
    loc: Point<i32, Logical>,
    width: i32,
    rows: usize,
    open: bool,
    max_h: i32,
    scroll: f64,
) -> StripLayout {
    let entries: Vec<Entry> = if open || rows <= SHOWN {
        (0..rows).map(Entry::Row).collect()
    } else {
        (0..SHOWN - 1)
            .map(Entry::Row)
            .chain([Entry::More(rows - (SHOWN - 1))])
            .collect()
    };
    let n = entries.len() as i32;
    if n == 0 {
        return StripLayout {
            rows: Rectangle::new(loc, (width, 0).into()),
            entries: Vec::new(),
            h: 0,
            scroll_max: 0.0,
        };
    }
    let full = n * ROW + (n - 1) * SPACE_XS;
    let shown = if open { full.min(max_h) } else { full };
    let shift = scroll.round() as i32;
    let rows = Rectangle::new(
        loc + Point::from((LIST_PAD, LIST_PAD)),
        ((width - 2 * LIST_PAD).max(0), shown).into(),
    );
    StripLayout {
        rows,
        entries: entries
            .into_iter()
            .zip(0..)
            .map(|(e, i)| {
                (
                    Rectangle::new(
                        rows.loc + Point::from((0, i * (ROW + SPACE_XS) - shift)),
                        (rows.size.w, ROW).into(),
                    ),
                    e,
                )
            })
            .collect(),
        h: LIST_PAD + shown,
        scroll_max: (full - shown) as f64,
    }
}

/// A button on a row.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Button {
    /// The recording ends.
    Stop,
    Pause,
    Resume,
    /// A timer is cancelled, the stopwatch reset.
    End,
    /// A notification's first button, by its key.
    Action(String),
    /// The pointer over a notification: it goes, as swiped away.
    Dismiss,
}

impl Button {
    pub fn name(&self) -> &'static str {
        match self {
            Button::Stop => "stop",
            Button::Pause => "pause",
            Button::Resume => "resume",
            Button::End => "end",
            Button::Action(_) => "action",
            Button::Dismiss => "dismiss",
        }
    }
}

/// A row's name for the state: its kind and its id.
pub(super) fn row_name(row: &OngoingRow) -> String {
    match row {
        OngoingRow::Recording { .. } => "recording".into(),
        OngoingRow::Timer(t) => format!("timer:{}", t.id),
        OngoingRow::Stopwatch { .. } => "stopwatch".into(),
        OngoingRow::Progress(p) => format!("progress:{}", p.id),
    }
}

/// The buttons along `rect`'s right end, the last first from the right; `hovered`, the pointer
/// over a notification's row gives it a ✕. A stopwatch never started has its start alone.
pub(super) fn buttons(
    paint: &mut Paint,
    row: &OngoingRow,
    rect: Rectangle<i32, Logical>,
    hovered: bool,
) -> Vec<(Rectangle<i32, Logical>, Button)> {
    let toggle = if row.paused() {
        Button::Resume
    } else {
        Button::Pause
    };
    let wanted: Vec<Button> = match row {
        OngoingRow::Recording { .. } => vec![Button::Stop],
        OngoingRow::Stopwatch { gone, paused: true } if gone.is_zero() => vec![Button::Resume],
        OngoingRow::Timer(_) | OngoingRow::Stopwatch { .. } => vec![toggle, Button::End],
        OngoingRow::Progress(p) => p
            .action
            .iter()
            .map(|(key, _)| Button::Action(key.clone()))
            .chain(hovered.then_some(Button::Dismiss))
            .collect(),
    };
    let mut right = rect.loc.x + rect.size.w - SPACE_S;
    let y = rect.loc.y + (rect.size.h - BUTTON) / 2;
    let mut placed: Vec<_> = wanted
        .into_iter()
        .rev()
        .map(|b| {
            let w = match (&b, row) {
                (Button::Action(_), OngoingRow::Progress(p)) => {
                    p.action.as_ref().map_or(BUTTON, |(_, label)| {
                        paint.width(label, FONT_LABEL) + 2 * SPACE_M
                    })
                }
                _ => BUTTON,
            };
            right -= w;
            let r = Rectangle::new((right, y).into(), (w, BUTTON).into());
            right -= SPACE_XS;
            (r, b)
        })
        .collect();
    placed.reverse();
    placed
}

/// What a button does to `row`.
pub(super) fn press(cx: &mut Cx, kit: &mut PageKit, row: &OngoingRow, button: &Button) {
    let now = cx.frame;
    let command = match (row, button) {
        (OngoingRow::Recording { .. }, Button::Stop) => {
            cx.fx.push(Fx::RecordingStop);
            None
        }
        (OngoingRow::Timer(t), Button::Pause) => Some(CountdownCommand::Pause(t.id)),
        (OngoingRow::Timer(t), Button::Resume) => Some(CountdownCommand::Resume(t.id)),
        (OngoingRow::Timer(t), Button::End) => Some(CountdownCommand::Cancel(t.id)),
        (OngoingRow::Stopwatch { .. }, Button::Pause) => Some(CountdownCommand::StopwatchPause),
        (OngoingRow::Stopwatch { .. }, Button::Resume) => Some(CountdownCommand::StopwatchStart),
        (OngoingRow::Stopwatch { .. }, Button::End) => Some(CountdownCommand::StopwatchReset),
        (OngoingRow::Progress(p), Button::Action(key)) => {
            cx.fx.push(Fx::NoteActivate(p.id, Some(key.clone())));
            None
        }
        (OngoingRow::Progress(p), Button::Dismiss) => {
            let w = crate::notify::notes_width(cx.viewport) as f64;
            kit.notes.ongoing_send(p.id, w, now, cx.config.spring_omega);
            None
        }
        (
            OngoingRow::Recording { .. }
            | OngoingRow::Timer(_)
            | OngoingRow::Stopwatch { .. }
            | OngoingRow::Progress(_),
            _,
        ) => None,
    };
    if let Some(command) = command {
        cx.fx.push(Fx::Countdown(command));
    }
    cx.redraw();
}

/// A row: on its card, what it is and how far, and its buttons. `tenths` on the stopwatch.
pub(super) fn row_elements<R>(
    draw: &mut Draw<R>,
    row: &OngoingRow,
    rect: Rectangle<i32, Logical>,
    tenths: bool,
    hovered: bool,
    alpha: f32,
) -> Vec<ShellElement<R>>
where
    R: crate::bake::Bake,
{
    let marks = buttons(draw.paint, row, rect, hovered);
    let Draw {
        renderer,
        paint,
        icons,
        scale,
    } = draw;
    let (renderer, scale) = (&mut **renderer, *scale);
    let mut elements = Vec::new();
    let px = (BUTTON as f64 * 0.6 * scale).round() as u32;
    for (r, button) in &marks {
        let icon = match button {
            Button::Stop => "media-playback-stop-symbolic",
            Button::Pause => "media-playback-pause-symbolic",
            Button::Resume => "media-playback-start-symbolic",
            Button::End | Button::Dismiss => {
                elements.extend(crate::draw::close_disc(
                    paint,
                    renderer,
                    *r,
                    FONT,
                    pal().raised,
                    scale,
                    alpha,
                ));
                continue;
            }
            Button::Action(_) => {
                let label = match row {
                    OngoingRow::Progress(p) => p.action.as_ref().map(|(_, l)| l.as_str()),
                    OngoingRow::Recording { .. }
                    | OngoingRow::Timer(_)
                    | OngoingRow::Stopwatch { .. } => None,
                };
                elements.extend(crate::draw::pill(
                    paint,
                    renderer,
                    label.unwrap_or_default(),
                    FONT_LABEL,
                    pal().white,
                    pal().raised,
                    *r,
                    scale,
                    alpha,
                ));
                continue;
            }
        };
        let side = (BUTTON as f64 * 0.6).round() as i32;
        let at = Rectangle::new(
            r.loc + Point::from(((r.size.w - side) / 2, (r.size.h - side) / 2)),
            (side, side).into(),
        );
        if let Some(i) = icons.named(icon, px).ready() {
            elements.extend(i.shell(renderer, at, scale, alpha));
        }
        let bg = match button {
            Button::Resume => pal().accent,
            Button::Stop | Button::Pause | Button::End | Button::Action(_) | Button::Dismiss => {
                pal().raised
            }
        };
        elements.extend(
            paint
                .rounded(r.size, r.size.w / 2, bg, scale)
                .shell(renderer, r.loc, scale, alpha),
        );
    }
    let right = marks
        .first()
        .map_or(rect.loc.x + rect.size.w, |(r, _)| r.loc.x)
        - SPACE_M;
    let reading = row.reading(tenths);
    let color = if row.paused() {
        pal().dim_cool
    } else {
        pal().white
    };
    let mut x = rect.loc.x + SPACE_M;
    match row {
        OngoingRow::Progress(p) => {
            let icon = Rectangle::<i32, Logical>::new(
                (x, rect.loc.y + (ROW - ICON) / 2).into(),
                (ICON, ICON).into(),
            );
            let px = (ICON as f64 * scale).round() as u32;
            match p.app.as_deref().and_then(|a| icons.get(a, px).ready()) {
                Some(i) => elements.extend(i.shell(renderer, icon, scale, alpha)),
                None => {
                    let color = crate::icons::app_color(p.app.as_deref())
                        .map(|c| (c * 255.0).round() as u8);
                    elements.extend(
                        paint
                            .rounded(icon.size, 6, color, scale)
                            .shell(renderer, icon.loc, scale, alpha),
                    );
                }
            }
            x += ICON + SPACE_M;
            let w = crate::draw::tabular_width(paint, &reading, FONT_SMALL);
            let top = rect.loc.y + SPACE_XS;
            elements.extend(crate::draw::tabular(
                paint,
                renderer,
                &reading,
                FONT_SMALL,
                pal().dim_cool,
                Point::from((right - w, top + 1)),
                scale,
                alpha,
            ));
            let line = || Block {
                width: (right - w - SPACE_S - x).max(1),
                lines: 1,
                bold: false,
            };
            let summary = paint.block(&p.summary, FONT_LABEL, pal().white, scale, line());
            let summary_h = summary.size.h;
            elements.extend(summary.shell(renderer, Point::from((x, top)), scale, alpha));
            if !p.line.is_empty() {
                let l = paint.block(&p.line, FONT_SMALL, pal().dim_cool, scale, line());
                elements.extend(l.shell(renderer, Point::from((x, top + summary_h)), scale, alpha));
            }
            let bar = Rectangle::<i32, Logical>::new(
                (x, rect.loc.y + ROW - SPACE_XS - BAR_H).into(),
                (right - x, BAR_H).into(),
            );
            elements.extend(crate::draw::progress_fill(
                paint,
                renderer,
                bar,
                1,
                pal().accent,
                f64::from(p.percent) / 100.0,
                scale,
                alpha,
            ));
            elements.extend(
                paint
                    .rounded(bar.size, 1, pal().track, scale)
                    .shell(renderer, bar.loc, scale, alpha),
            );
        }
        OngoingRow::Recording { .. } | OngoingRow::Timer(_) | OngoingRow::Stopwatch { .. } => {
            if let OngoingRow::Recording { .. } = row {
                let dot = Rectangle::<i32, Logical>::new(
                    (x, rect.loc.y + (ROW - SPACE_S) / 2).into(),
                    (SPACE_S, SPACE_S).into(),
                );
                elements.extend(
                    paint
                        .rounded(dot.size, SPACE_S / 2, pal().red, scale)
                        .shell(renderer, dot.loc, scale, alpha),
                );
                x += SPACE_S + SPACE_S;
            }
            let w = crate::draw::tabular_width(paint, &reading, FONT);
            let time_h = paint.label("0", FONT, color, scale).size.h;
            elements.extend(crate::draw::tabular(
                paint,
                renderer,
                &reading,
                FONT,
                color,
                Point::from((right - w, rect.loc.y + (ROW - time_h) / 2)),
                scale,
                alpha,
            ));
            let name = paint.block(
                &row.name(),
                FONT_LABEL,
                pal().white,
                scale,
                Block {
                    width: (right - w - SPACE_M - x).max(1),
                    lines: 1,
                    bold: false,
                },
            );
            let at = Point::from((x, rect.loc.y + (ROW - name.size.h) / 2));
            elements.extend(name.shell(renderer, at, scale, alpha));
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

impl Panel {
    /// The rows the strip shows here: all but the timers and the stopwatch while the timer tab
    /// is in sight, which shows them.
    fn strip_rows<'a>(&self, cx: &Cx, kit: &'a PageKit) -> Vec<&'a OngoingRow> {
        let tabs = super::tabs(cx.settings, kit.providers, PanelKind::Notifications);
        let tab = self.sees_page(&tabs, PageId::Timer, cx.frame);
        kit.ongoing
            .iter()
            .filter(|r| !(tab && r.counts()))
            .collect()
    }

    /// The tallest the strip may grow open: half of the panel's most.
    fn strip_max(cx: &Cx) -> i32 {
        (cx.viewport.size.h - cx.insets.top - LIST_PAD * 3 / 2) / 2
    }

    /// The strip laid out from the top of the panel at `panel`.
    pub(super) fn strip_layout(
        &self,
        cx: &Cx,
        kit: &PageKit,
        panel: Rectangle<i32, Logical>,
    ) -> StripLayout {
        let rows = self.strip_rows(cx, kit).len();
        strip_layout(
            panel.loc,
            panel.size.w,
            rows,
            self.strip.open,
            Self::strip_max(cx),
            self.strip.scroll.value(cx.frame),
        )
    }

    /// How tall the strip is drawn on the panel of `kind`: none but on the notifications panel.
    pub(super) fn strip_h(&self, kind: PanelKind, cx: &Cx, kit: &PageKit) -> i32 {
        if kind != PanelKind::Notifications {
            return 0;
        }
        let target = self.strip_layout(cx, kit, Rectangle::default()).h;
        self.strip
            .height
            .map_or(target, |h| h.value(cx.frame).round() as i32)
    }

    /// Its height follows what its rows need; the panel away, it folds and is forgotten.
    pub fn strip_tick(&mut self, cx: &Cx, kit: &PageKit, now: Instant) {
        if !self.shown(PanelKind::Notifications) {
            self.strip = StripView::default();
            return;
        }
        let layout = self.strip_layout(cx, kit, Rectangle::default());
        if layout.scroll_max <= 0.0 && self.strip.touch.is_none() {
            self.strip.scroll = Scroller::default();
        } else if self.strip.scroll.slide.target > layout.scroll_max && self.strip.touch.is_none() {
            self.strip
                .scroll
                .slide
                .go(layout.scroll_max, 0.0, now, cx.config.spring_omega);
        }
        if self.strip_rows(cx, kit).len() <= SHOWN {
            self.strip.open = false;
        }
        let target = layout.h as f64;
        match &mut self.strip.height {
            None => self.strip.height = Some(Slide::at(target)),
            Some(h) if h.target != target => h.aim(target, now, cx.config.spring_omega),
            Some(h) => {
                h.settled(now, crate::motion::SETTLED_PX);
            }
        }
        self.strip
            .scroll
            .slide
            .settled(now, crate::motion::SETTLED_PX);
    }

    /// The strip's entries as the arrows go through them, before the notifications.
    pub(crate) fn strip_count(&self, cx: &Cx, kit: &PageKit) -> usize {
        self.strip_layout(cx, kit, Rectangle::default())
            .entries
            .len()
    }

    /// What a tap on entry `i` does: a timer's row goes to the timer tab, a notification does
    /// its default action, "+N more" opens the strip; the recording's row does nothing.
    pub(crate) fn strip_pick(&mut self, cx: &mut Cx, kit: &mut PageKit, i: usize) {
        let layout = self.strip_layout(cx, kit, Rectangle::default());
        match layout.entries.get(i).map(|(_, e)| *e) {
            Some(Entry::More(_)) => {
                self.strip.open = true;
                self.strip_tick(cx, kit, cx.frame);
            }
            Some(Entry::Row(r)) => match self.strip_rows(cx, kit).get(r).copied().cloned() {
                Some(OngoingRow::Progress(p)) => cx.fx.push(Fx::NoteActivate(p.id, None)),
                Some(OngoingRow::Timer(_) | OngoingRow::Stopwatch { .. }) => {
                    let tabs = super::tabs(cx.settings, kit.providers, PanelKind::Notifications);
                    if let Some(index) = tabs.iter().position(|t| *t == PageId::Timer) {
                        self.go_tab(cx, kit, index, 0.0);
                    }
                }
                Some(OngoingRow::Recording { .. }) | None => {}
            },
            None => {}
        }
        cx.redraw();
    }

    /// Delete on entry `i`: a notification goes, a timer ends, the stopwatch is reset.
    pub(crate) fn strip_delete(&mut self, cx: &mut Cx, kit: &mut PageKit, i: usize) {
        let layout = self.strip_layout(cx, kit, Rectangle::default());
        let Some(Entry::Row(r)) = layout.entries.get(i).map(|(_, e)| *e) else {
            return;
        };
        let Some(row) = self.strip_rows(cx, kit).get(r).copied().cloned() else {
            return;
        };
        let button = match row {
            OngoingRow::Progress(_) => Button::Dismiss,
            OngoingRow::Timer(_) | OngoingRow::Stopwatch { .. } => Button::End,
            OngoingRow::Recording { .. } => return,
        };
        press(cx, kit, &row, &button);
    }

    /// The strip's part of the panel of `kind` at `rect`, as drawn now.
    fn strip_rect(
        &self,
        cx: &Cx,
        kit: &PageKit,
        rect: Rectangle<i32, Logical>,
    ) -> Rectangle<i32, Logical> {
        Rectangle::new(
            rect.loc,
            (rect.size.w, self.strip_h(PanelKind::Notifications, cx, kit)).into(),
        )
    }

    /// A finger on the strip, or the pointer with its button held: true if the strip keeps it
    /// (a row swiped, the strip scrolled, a tap) rather than the panel.
    pub(super) fn strip_input(
        &mut self,
        cx: &mut Cx,
        kit: &mut PageKit,
        paint: &mut Paint,
        input: super::PageInput,
    ) -> bool {
        use super::PageInput;
        let now = cx.frame;
        let Some(panel) = self.rect(PanelKind::Notifications, cx, kit, paint) else {
            return false;
        };
        let layout = self.strip_layout(cx, kit, panel);
        let rows = self.strip_rows(cx, kit);
        let progress = |entry: Option<usize>| match entry.map(|e| layout.entries[e].1) {
            Some(Entry::Row(r)) => match rows.get(r) {
                Some(OngoingRow::Progress(p)) => Some(p.id),
                Some(_) | None => None,
            },
            Some(Entry::More(_)) | None => None,
        };
        match input {
            PageInput::Down { slot, pos } => {
                let (from, gliding) = self.strip.scroll.grab(now, cx.mm(10.0));
                let entry = layout
                    .entries
                    .iter()
                    .position(|(r, _)| r.to_f64().contains(pos))
                    .filter(|_| !gliding && layout.rows.to_f64().contains(pos));
                self.strip.touch = Some(StripTouch {
                    track: TouchTrack::new(slot, pos, cx.config.velocity_window_us),
                    entry,
                    from,
                });
                true
            }
            PageInput::Motion {
                t_us,
                pos,
                panel_moved,
            } => {
                let threshold = cx.mm(cx.config.move_threshold_mm);
                let Some(touch) = &mut self.strip.touch else {
                    return false;
                };
                touch.track.last = pos;
                let d = touch.track.moved();
                let swiped = progress(touch.entry);
                if touch.track.axis.is_none() && !panel_moved {
                    let at_end = touch.from >= layout.scroll_max - 0.5;
                    if swiped.is_some() && d.x.abs() > threshold && d.x.abs() > d.y.abs() {
                        touch.track.axis = Some(Axis::Horizontal);
                    } else if d.y.abs() > threshold
                        && d.y.abs() >= d.x.abs()
                        && layout.scroll_max > 0.0
                        && !(d.y < 0.0 && at_end)
                    {
                        touch.track.axis = Some(Axis::Vertical);
                    }
                }
                match touch.track.axis {
                    Some(Axis::Horizontal) => {
                        touch.track.velocity.push(t_us, d.x);
                        if let Some(id) = swiped {
                            kit.notes.ongoing_hold(id, d.x);
                        }
                    }
                    Some(Axis::Vertical) => {
                        let raw = touch.from - d.y;
                        touch.track.velocity.push(t_us, raw);
                        self.strip
                            .scroll
                            .fit(
                                0.0,
                                layout.scroll_max,
                                layout.rows.size.h as f64 * crate::theme::GIVE,
                            )
                            .drag(raw);
                    }
                    None => return false,
                }
                cx.redraw();
                true
            }
            PageInput::Up { panel_moved, .. } => {
                let Some(touch) = self.strip.touch.take() else {
                    return false;
                };
                let scroll = self.strip.scroll.within(0.0, layout.scroll_max);
                match touch.track.axis {
                    Some(Axis::Vertical) => {
                        scroll.release(touch.track.velocity.velocity(), now, cx.config);
                        return true;
                    }
                    Some(Axis::Horizontal) => {
                        if let Some(id) = progress(touch.entry) {
                            crate::notify::swipe_end(
                                cx,
                                kit.notes,
                                id,
                                touch.track.velocity.velocity(),
                                now,
                            );
                        }
                        cx.redraw();
                        return true;
                    }
                    None => scroll.settle(now, cx.config.spring_omega),
                }
                if panel_moved {
                    return false;
                }
                let Some(entry) = touch.entry else {
                    return true;
                };
                let start = touch.track.start;
                if let (Some(row), (rect, Entry::Row(_))) = (
                    match layout.entries[entry].1 {
                        Entry::Row(r) => rows.get(r).copied().cloned(),
                        Entry::More(_) => None,
                    },
                    layout.entries[entry],
                ) {
                    let hovered = kit.pointer.is_some_and(|p| rect.to_f64().contains(p));
                    if let Some((_, button)) = buttons(paint, &row, rect, hovered)
                        .into_iter()
                        .find(|(r, _)| r.to_f64().contains(start))
                    {
                        press(cx, kit, &row, &button);
                        return true;
                    }
                }
                self.strip_pick(cx, kit, entry);
                true
            }
            PageInput::Cancel => {
                if let Some(touch) = self.strip.touch.take()
                    && let Some(id) = progress(touch.entry)
                {
                    kit.notes.ongoing_send(id, 0.0, now, cx.config.spring_omega);
                }
                self.strip
                    .scroll
                    .within(0.0, layout.scroll_max)
                    .settle(now, cx.config.spring_omega);
                true
            }
            PageInput::Scroll { delta, .. } => {
                if layout.scroll_max <= 0.0 || self.strip.touch.is_some() || delta.y == 0.0 {
                    return false;
                }
                self.strip.scroll.within(0.0, layout.scroll_max).wheel(
                    delta.y,
                    now,
                    cx.config.spring_omega,
                );
                true
            }
            PageInput::Key { .. } | PageInput::KeyUp { .. } | PageInput::Secondary { .. } => false,
        }
    }

    /// The strip on the panel at `panel`: its rows, each where a finger has swiped it, cut to
    /// the strip as tall as it is drawn.
    pub(super) fn strip_elements<R>(
        &mut self,
        cx: &Cx,
        kit: &mut PageKit,
        draw: &mut Draw<R>,
        panel: Rectangle<i32, Logical>,
    ) -> Vec<ShellElement<R>>
    where
        R: crate::bake::Bake,
    {
        let strip = self.strip_rect(cx, kit, panel);
        if strip.size.h <= 0 {
            return Vec::new();
        }
        let layout = self.strip_layout(cx, kit, panel);
        let rows = self.strip_rows(cx, kit);
        let chosen = self
            .notes
            .chosen()
            .filter(|_| self.page() == Some(PageId::Notifications));
        let mut elements = Vec::new();
        for (i, (rect, entry)) in layout.entries.iter().enumerate() {
            let mut parts = Vec::new();
            match *entry {
                Entry::Row(r) => {
                    let Some(row) = rows.get(r) else { continue };
                    let x = match row {
                        OngoingRow::Progress(p) => kit.notes.ongoing_x(p.id, cx.frame),
                        OngoingRow::Recording { .. }
                        | OngoingRow::Timer(_)
                        | OngoingRow::Stopwatch { .. } => 0.0,
                    };
                    let at =
                        Rectangle::new(rect.loc + Point::from((x.round() as i32, 0)), rect.size);
                    let hovered = kit.pointer.is_some_and(|p| rect.to_f64().contains(p));
                    parts.extend(row_elements(
                        draw,
                        row,
                        at,
                        false,
                        hovered,
                        crate::notify::fade(x, rect.size.w),
                    ));
                }
                Entry::More(n) => {
                    parts.extend(crate::draw::centered(
                        draw.paint,
                        &mut *draw.renderer,
                        &tr!("ongoing-more", n = n),
                        FONT_LABEL,
                        pal().dim_cool,
                        *rect,
                        draw.scale,
                        1.0,
                    ));
                    parts.extend(
                        draw.paint
                            .rounded(
                                rect.size,
                                crate::parts::radius(RADIUS),
                                role(Role::NotesCard),
                                draw.scale,
                            )
                            .shell(&mut *draw.renderer, rect.loc, draw.scale, 1.0),
                    );
                }
            }
            if chosen == Some(i) {
                parts.extend(crate::notify::chosen_ring(draw, *rect));
            }
            elements.extend(parts);
        }
        let view = cx.viewport;
        let (x, w) = self
            .clip
            .map_or((view.loc.x, view.size.w), |c| (c.loc.x, c.size.w));
        let bottom = (strip.loc.y + strip.size.h).min(layout.rows.loc.y + layout.rows.size.h);
        let clip = Rectangle::<i32, Logical>::new(
            (x, layout.rows.loc.y).into(),
            (w, (bottom - layout.rows.loc.y).max(0)).into(),
        )
        .to_physical_precise_round(draw.scale);
        crate::draw::cropped(elements, clip, draw.scale)
    }

    /// The strip's rows and buttons on the open panel, by name, from the display's corner.
    pub(super) fn strip_hits(
        &self,
        cx: &Cx,
        kit: &PageKit,
        paint: &mut Paint,
        panel: Rectangle<i32, Logical>,
    ) -> Vec<subline_ipc::ButtonRect> {
        let layout = self.strip_layout(cx, kit, panel);
        let rows = self.strip_rows(cx, kit);
        let origin = cx.viewport.loc;
        let named = |name: String, r: Rectangle<i32, Logical>| subline_ipc::ButtonRect {
            name,
            rect: [r.loc.x - origin.x, r.loc.y - origin.y, r.size.w, r.size.h],
        };
        let mut hits = Vec::new();
        for (rect, entry) in &layout.entries {
            match *entry {
                Entry::More(_) => hits.push(named("more".into(), *rect)),
                Entry::Row(r) => {
                    let Some(row) = rows.get(r) else { continue };
                    let name = row_name(row);
                    for (b, button) in buttons(paint, row, *rect, false) {
                        hits.push(named(format!("{name}:{}", button.name()), b));
                    }
                    hits.push(named(name, *rect));
                }
            }
        }
        hits
    }
}
