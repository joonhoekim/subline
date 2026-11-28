//! Where a panel lies: its plate, the tab column on it, the today column beside that and the
//! handle under them; how far the notifications panel is widened, and the fingers and keys that
//! widen it.

use std::time::Instant;

use smithay::{
    input::keyboard::{Keysym, ModifiersState},
    utils::{Logical, Point, Rectangle},
};
use subline_gesture::VelocityTracker;

use super::tabs::{header_h, tabs};
use super::{PageId, PageInput, PageKit, Panel, PanelKind};
use crate::look::pal;
use crate::theme::{ROW, SPACE_M};
use crate::{
    motion::Reveal,
    render::ShellElement,
    surfaces::{Cx, Draw, Fx},
    text::Paint,
};

/// How far past either size the finger widening it pulls it, compressed.
const WIDE_GIVE: f64 = 0.05;
/// A pull from the top widens the panel only where that begins this far above the screen's end.
const STAGE_TWO_ROOM_MM: f64 = 15.0;
/// The handle's pill.
const HANDLE: (i32, i32) = (36, 5);

/// A panel's parts as drawn now.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct Rects {
    /// The plate: its outline and background.
    pub panel: Rectangle<i32, Logical>,
    /// The strip, the tab header and the pages.
    pub column: Rectangle<i32, Logical>,
    /// The today column, on the notifications panel while it is widened at all.
    pub today: Option<Rectangle<i32, Logical>>,
    /// Along the plate's bottom, where the panel widens.
    pub handle: Option<Rectangle<i32, Logical>>,
}

/// How far the notifications panel is widened, and what widens it.
#[derive(Debug, Default)]
pub struct Expand {
    /// 0 the tab column alone, 1 the today column beside it.
    wide: Reveal,
    finger: Option<Widener>,
}

/// What moves `wide` with a finger.
#[derive(Debug)]
enum Widener {
    Handle(HandleFinger),
    Pull(TopPull),
}

/// A finger on the handle.
#[derive(Debug)]
struct HandleFinger {
    start: f64,
    /// `wide` when it landed.
    from: f64,
    moved: bool,
    velocity: VelocityTracker,
}

/// The pull from the top edge bringing the notifications panel out. Distances are from the
/// collapsed panel as it was when the pull began.
#[derive(Debug, Clone, Copy)]
enum TopPull {
    /// Its bottom, and where the second stage begins where there is one.
    Out { bottom: f64, second: Option<f64> },
    /// Past `at`: the finger widens it.
    Widening { bottom: f64, at: f64 },
}

/// Whether the panel of `kind` widens on the display `cx` is made for: the notifications panel,
/// where the work area is wide enough for both columns.
fn offered(kind: PanelKind, cx: &Cx) -> bool {
    let w = crate::notify::notes_width(cx.viewport);
    kind == PanelKind::Notifications
        && cx.settings.flag("panel.expand")
        && 2 * w + SPACE_M <= cx.viewport.size.w - 2 * SPACE_M
}

/// How tall the page of the notifications panel may grow under a `header` that tall.
pub(super) fn page_max_h(kind: PanelKind, cx: &Cx, header: i32) -> i32 {
    (cx.viewport.size.h
        - cx.insets.top
        - crate::notify::LIST_PAD * 3 / 2
        - header
        - handle_h(kind, cx))
    .max(0)
}

fn handle_h(kind: PanelKind, cx: &Cx) -> i32 {
    if offered(kind, cx) { ROW } else { 0 }
}

/// Ctrl+Down widens, Ctrl+Up narrows.
fn expand_key(sym: Keysym, mods: ModifiersState) -> Option<bool> {
    if !mods.ctrl || mods.alt || mods.logo || mods.shift {
        return None;
    }
    match sym {
        Keysym::Down => Some(true),
        Keysym::Up => Some(false),
        _ => None,
    }
}

impl Panel {
    /// Where the panel rests when fully out. While the tabs slide its height goes from one
    /// page's to the other's.
    fn home(
        &mut self,
        kind: PanelKind,
        cx: &Cx,
        kit: &mut PageKit,
        paint: &mut Paint,
    ) -> Rectangle<i32, Logical> {
        let view = cx.viewport;
        let tabs = tabs(cx.settings, kit.providers, kind);
        let header = header_h(tabs.len()) + self.strip_h(kind, cx, kit);
        match kind {
            PanelKind::Notifications => {
                let top = cx.insets.top + crate::notify::LIST_PAD / 2;
                let max_h = page_max_h(kind, cx, header);
                let last = tabs.len() - 1;
                let pos = self.slide.value(cx.frame).clamp(0.0, last as f64);
                let (a, b) = (pos.floor() as usize, pos.ceil() as usize);
                let mut size = self.page_size(tabs[a], cx, kit, paint, max_h);
                if b != a {
                    let other = self.page_size(tabs[b], cx, kit, paint, max_h).h;
                    size.h =
                        (size.h as f64 + (other - size.h) as f64 * (pos - a as f64)).round() as i32;
                }
                size.h += header;
                Rectangle::new(
                    (view.loc.x + (view.size.w - size.w) / 2, view.loc.y + top).into(),
                    size,
                )
            }
            PanelKind::ControlCenter | PanelKind::Clipboard => {
                let mut size = self.page_size(self.page_of(kind), cx, kit, paint, view.size.h);
                size.h += header;
                let margin = crate::control_center::MARGIN;
                Rectangle::new(
                    (
                        view.loc.x + view.size.w - margin - size.w,
                        view.loc.y + cx.insets.top + margin / 2,
                    )
                        .into(),
                    size,
                )
            }
        }
    }

    /// Where the panel's parts rest when it is all the way out, at its width now.
    fn rest(&mut self, kind: PanelKind, cx: &Cx, kit: &mut PageKit, paint: &mut Paint) -> Rects {
        let column = self.home(kind, cx, kit, paint);
        let handle_h = handle_h(kind, cx);
        let w = match kind {
            PanelKind::Notifications => self.wide(cx.frame),
            PanelKind::ControlCenter | PanelKind::Clipboard => 0.0,
        };
        let view = cx.viewport;
        let cw = column.size.w;
        let right = view.loc.x + view.size.w - SPACE_M;
        let short = (column.loc.x + 2 * cw + SPACE_M - right).max(0);
        let x = column.loc.x - (w * short as f64).round() as i32;
        let today_h = if w > 0.0 {
            let max_h = view.size.h - (column.loc.y - view.loc.y) - crate::notify::LIST_PAD;
            self.today_h(cx, kit, max_h - handle_h)
        } else {
            0
        };
        let h = column.size.h + (w * (today_h - column.size.h).max(0) as f64).round() as i32;
        let panel = Rectangle::new(
            (x, column.loc.y).into(),
            (
                cw + (w * (SPACE_M + cw) as f64).round() as i32,
                h + handle_h,
            )
                .into(),
        );
        Rects {
            panel,
            column: Rectangle::new((x, column.loc.y).into(), column.size),
            today: (w > 0.0).then(|| {
                Rectangle::new(
                    (x + cw + SPACE_M, column.loc.y).into(),
                    (cw, today_h).into(),
                )
            }),
            handle: (handle_h > 0).then(|| {
                Rectangle::new(
                    (x, panel.loc.y + panel.size.h - handle_h).into(),
                    (panel.size.w, handle_h).into(),
                )
            }),
        }
    }

    pub(super) fn rects(
        &mut self,
        kind: PanelKind,
        cx: &Cx,
        kit: &mut PageKit,
        paint: &mut Paint,
    ) -> Option<Rects> {
        if !self.shown(kind) {
            return None;
        }
        let rest = self.rest(kind, cx, kit, paint);
        let reveal = self.reveal(cx.frame);
        let shown = Reveal::past_open(reveal, crate::theme::PANEL_GIVE);
        let dy = -((1.0 - shown) * (rest.panel.loc.y + rest.panel.size.h) as f64).round() as i32;
        let down =
            |r: Rectangle<i32, Logical>| Rectangle::new(r.loc + Point::from((0, dy)), r.size);
        Some(Rects {
            panel: down(rest.panel),
            column: down(rest.column),
            today: rest.today.map(down),
            handle: rest.handle.map(down),
        })
    }

    /// The plate, while `kind` is shown.
    pub fn panel_rect(
        &mut self,
        kind: PanelKind,
        cx: &Cx,
        kit: &mut PageKit,
        paint: &mut Paint,
    ) -> Option<Rectangle<i32, Logical>> {
        self.rects(kind, cx, kit, paint).map(|r| r.panel)
    }

    /// The tab column: the strip, the tab header and the page.
    pub(super) fn column_rect(
        &mut self,
        kind: PanelKind,
        cx: &Cx,
        kit: &mut PageKit,
        paint: &mut Paint,
    ) -> Option<Rectangle<i32, Logical>> {
        self.rects(kind, cx, kit, paint).map(|r| r.column)
    }

    /// The tab column below its tab header.
    pub(super) fn content_rect(
        &mut self,
        kind: PanelKind,
        cx: &Cx,
        kit: &mut PageKit,
        paint: &mut Paint,
    ) -> Option<Rectangle<i32, Logical>> {
        let mut rect = self.column_rect(kind, cx, kit, paint)?;
        let header =
            header_h(tabs(cx.settings, kit.providers, kind).len()) + self.strip_h(kind, cx, kit);
        rect.loc.y += header;
        rect.size.h -= header;
        Some(rect)
    }

    /// The page's part of the panel, below the tab header, while it is the page shown.
    pub fn page_rect(
        &mut self,
        page: PageId,
        cx: &Cx,
        kit: &mut PageKit,
        paint: &mut Paint,
    ) -> Option<Rectangle<i32, Logical>> {
        let kind = self.kind.filter(|_| self.page() == Some(page))?;
        self.content_rect(kind, cx, kit, paint)
    }

    /// `y` is logical.
    pub fn reveal_at(
        &mut self,
        kind: PanelKind,
        cx: &Cx,
        kit: &mut PageKit,
        paint: &mut Paint,
        y: f64,
    ) -> f64 {
        y / self.home_bottom(kind, cx, kit, paint)
    }

    /// How far down the panel rests when fully out, for a finger moving it.
    pub(super) fn home_bottom(
        &mut self,
        kind: PanelKind,
        cx: &Cx,
        kit: &mut PageKit,
        paint: &mut Paint,
    ) -> f64 {
        let rest = self.rest(kind, cx, kit, paint).panel;
        (rest.loc.y + rest.size.h) as f64
    }

    /// How far the notifications panel is widened, 0..1.
    pub fn wide(&self, now: Instant) -> f64 {
        self.expand.wide.value(now).clamp(0.0, 1.0)
    }

    /// Widened all the way and staying so.
    pub fn widened(&self, now: Instant) -> bool {
        self.expand.wide.is_open() && self.expand.wide.value(now) >= 1.0 - crate::motion::SETTLED
    }

    /// Heading to widened.
    pub fn widening(&self) -> bool {
        self.expand.wide.is_open()
    }

    pub(super) fn wide_moving(&self) -> bool {
        self.expand.wide.is_moving()
    }

    /// Away, it comes back collapsed.
    pub(super) fn expand_forget(&mut self) {
        self.expand = Expand::default();
        self.today.forget();
    }

    /// Called out again: collapsed, from where it is if it is still going away.
    pub(super) fn reopen(&mut self, omega: f64) {
        if !self.shown(PanelKind::Notifications) {
            self.expand_forget();
        } else if !self.wants(PanelKind::Notifications) {
            self.expand.wide.aim(false, Instant::now(), omega);
        }
    }

    /// Where it no longer fits, it narrows.
    pub(super) fn expand_tick(&mut self, cx: &Cx, now: Instant) {
        if !offered(PanelKind::Notifications, cx) && self.expand.wide.is_open() {
            self.expand.wide.aim(false, now, cx.config.spring_omega);
        }
        self.expand.wide.settled(now, crate::motion::SETTLED);
    }

    /// A finger lands on the panel: widening or narrowing, it stops under it.
    pub(super) fn wide_grab(&mut self, now: Instant) {
        if self.expand.wide.is_moving() {
            self.expand.wide.grab(now);
        }
    }

    /// A finger lifts that did not widen it: on where it was heading.
    pub(super) fn wide_resume(&mut self, now: Instant, omega: f64) {
        if self.expand.wide.is_held() && self.expand.finger.is_none() {
            let open = self.expand.wide.is_open();
            self.expand.wide.aim(open, now, omega);
        }
    }

    /// To widened or back, where the panel of `kind` widens.
    fn widen(&mut self, kind: PanelKind, cx: &mut Cx, open: bool) {
        if offered(kind, cx) {
            self.expand
                .wide
                .aim(open, Instant::now(), cx.config.spring_omega);
            cx.redraw();
        }
    }

    /// Ctrl+Down and Ctrl+Up on the open notifications panel: true if taken.
    pub(super) fn expand_key(
        &mut self,
        kind: PanelKind,
        cx: &mut Cx,
        sym: Keysym,
        mods: ModifiersState,
    ) -> bool {
        match expand_key(sym, mods).filter(|_| offered(kind, cx)) {
            Some(open) => {
                self.widen(kind, cx, open);
                true
            }
            None => false,
        }
    }

    /// The action: widened or back; while it is not out, out widened.
    pub fn toggle_expand(&mut self, cx: &mut Cx) {
        let kind = PanelKind::Notifications;
        if !offered(kind, cx) {
            return;
        }
        if !self.wants(kind) {
            self.reopen(cx.config.spring_omega);
            self.settle(kind, true, Instant::now(), cx.config.spring_omega);
            self.widen(kind, cx, true);
            return;
        }
        let open = !self.expand.wide.is_open();
        self.widen(kind, cx, open);
    }

    /// A finger on the handle: a tap widens or narrows, up or down it follows over
    /// `gesture.panel_expand_mm` and is let go as thrown. The panel itself stays.
    pub(super) fn handle_input(&mut self, cx: &mut Cx, input: PageInput) -> bool {
        let (now, omega) = (Instant::now(), cx.config.spring_omega);
        let span = cx
            .mm(cx.settings.number("gesture.panel_expand_mm"))
            .max(1.0);
        match input {
            PageInput::Down { pos, .. } => {
                self.expand.finger = Some(Widener::Handle(HandleFinger {
                    start: pos.y,
                    from: self.expand.wide.value(cx.frame),
                    moved: false,
                    velocity: VelocityTracker::new(cx.config.velocity_window_us),
                }));
            }
            PageInput::Motion { t_us, pos, .. } => {
                let threshold = cx.mm(cx.config.move_threshold_mm);
                let Some(Widener::Handle(f)) = &mut self.expand.finger else {
                    return true;
                };
                let d = pos.y - f.start;
                if !f.moved && d.abs() <= threshold {
                    return true;
                }
                f.moved = true;
                let raw = f.from + d / span;
                f.velocity.push(t_us, raw);
                self.expand.wide.pull_within(raw, WIDE_GIVE);
                cx.redraw();
            }
            PageInput::Up { .. } => {
                let Some(Widener::Handle(f)) = self.expand.finger.take() else {
                    return true;
                };
                if f.moved {
                    self.expand.wide.release(
                        f.velocity.velocity(),
                        now,
                        cx.config.projection_decel_s,
                        1.0 / 3.0,
                        omega,
                    );
                } else {
                    let open = !self.expand.wide.is_open();
                    self.expand.wide.aim(open, now, omega);
                }
                cx.redraw();
            }
            PageInput::Cancel => {
                self.expand.finger = None;
                self.wide_resume(now, omega);
            }
            PageInput::Scroll { .. }
            | PageInput::Key { .. }
            | PageInput::KeyUp { .. }
            | PageInput::Secondary { .. } => return false,
        }
        true
    }

    /// The finger of a pull from the top edge at `y` (logical, from the top): the panel out with
    /// it; past the collapsed panel's end and a third of `gesture.panel_expand_mm` more, widening
    /// with it as the handle does.
    pub fn edge_drag(
        &mut self,
        kind: PanelKind,
        cx: &mut Cx,
        kit: &mut PageKit,
        paint: &mut Paint,
        y: f64,
    ) {
        let span = cx
            .mm(cx.settings.number("gesture.panel_expand_mm"))
            .max(1.0);
        let pull = match self.expand.finger {
            Some(Widener::Pull(pull)) => pull,
            Some(Widener::Handle(_)) | None => {
                self.reopen(cx.config.spring_omega);
                let bottom = self.home_bottom(kind, cx, kit, paint).max(1.0);
                let at = bottom + span / 3.0;
                let end = (cx.viewport.loc.y + cx.viewport.size.h) as f64;
                let second = (offered(kind, cx)
                    && !self.expand.wide.is_open()
                    && at < end - cx.mm(STAGE_TWO_ROOM_MM))
                .then_some(at);
                TopPull::Out { bottom, second }
            }
        };
        let pull = match pull {
            TopPull::Out {
                bottom,
                second: Some(at),
            } if y >= at => {
                cx.fx.push(Fx::Cue(crate::feedback::Cue::Tick));
                TopPull::Widening { bottom, at }
            }
            TopPull::Widening { bottom, at } if y < at => {
                self.expand.wide = Reveal::at(0.0);
                TopPull::Out {
                    bottom,
                    second: Some(at),
                }
            }
            pull => pull,
        };
        self.expand.finger = Some(Widener::Pull(pull));
        match pull {
            TopPull::Out { bottom, .. } => self.drag(kind, y / bottom),
            TopPull::Widening { bottom, at } => {
                self.drag(kind, at / bottom);
                self.expand.wide.pull_within((y - at) / span, WIDE_GIVE);
            }
        }
        cx.redraw();
    }

    /// The pull from the top let go at `speed` (logical px/s, down positive): true if it was
    /// widening, and then the panel stays out and widens or not as thrown.
    pub fn edge_release(&mut self, cx: &mut Cx, speed: f64) -> bool {
        let (now, omega) = (Instant::now(), cx.config.spring_omega);
        let Some(Widener::Pull(pull)) = self.expand.finger.take() else {
            return false;
        };
        if !matches!(pull, TopPull::Widening { .. }) {
            self.wide_resume(now, omega);
            return false;
        }
        let span = cx
            .mm(cx.settings.number("gesture.panel_expand_mm"))
            .max(1.0);
        self.settle(PanelKind::Notifications, true, now, omega);
        self.expand.wide.release(
            speed / span,
            now,
            cx.config.projection_decel_s,
            1.0 / 3.0,
            omega,
        );
        cx.redraw();
        true
    }

    /// The handle's pill and the today column, cut to the plate as it widens.
    pub(super) fn expand_elements<R>(
        &mut self,
        cx: &mut Cx,
        kit: &mut PageKit,
        draw: &mut Draw<R>,
        rects: Rects,
    ) -> Vec<ShellElement<R>>
    where
        R: crate::bake::Bake,
    {
        let mut elements = Vec::new();
        if let Some(handle) = rects.handle {
            let (w, h) = HANDLE;
            let at = Point::from((
                handle.loc.x + (handle.size.w - w) / 2,
                handle.loc.y + (handle.size.h - h) / 2,
            ));
            elements.extend(
                draw.paint
                    .rounded((w, h).into(), h / 2, pal().faint_cool, draw.scale)
                    .shell(&mut *draw.renderer, at, draw.scale, 1.0),
            );
        }
        if let Some(today) = rects.today {
            let column = self.today_elements(cx, kit, draw, today);
            let clip = rects.panel.to_physical_precise_round(draw.scale);
            elements.extend(crate::draw::cropped(column, clip, draw.scale));
        }
        elements
    }

    /// The handle and the today column on the open notifications panel, for IPC.
    pub(super) fn expand_state(
        &mut self,
        cx: &Cx,
        kit: &mut PageKit,
        paint: &mut Paint,
    ) -> Option<subline_ipc::PanelExpandState> {
        let rects = self.rects(PanelKind::Notifications, cx, kit, paint)?;
        let (rows, clocks) = match rects.today {
            Some(today) => self.today_hits(cx, kit, today),
            None => (Vec::new(), Vec::new()),
        };
        let origin = cx.viewport.loc;
        let at = |r: Rectangle<i32, Logical>| {
            [r.loc.x - origin.x, r.loc.y - origin.y, r.size.w, r.size.h]
        };
        Some(subline_ipc::PanelExpandState {
            wide: (self.wide(cx.frame) * 1000.0).round() as u32,
            widening: self.widening(),
            handle: rects.handle.map(at),
            column: at(rects.column),
            today: rects.today.map(at),
            rows,
            clocks,
        })
    }
}

/// `rect` below its top `h`.
pub(super) fn below(rect: Rectangle<i32, Logical>, h: i32) -> Rectangle<i32, Logical> {
    Rectangle::new(
        rect.loc + Point::from((0, h)),
        (rect.size.w, rect.size.h - h).into(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn called_back_while_going_away_it_narrows_from_where_it_is() {
        let (mut panel, now) = (Panel::default(), Instant::now());
        panel.settle(PanelKind::Notifications, true, now, 20.0);
        panel.expand.wide = Reveal::at(1.0);
        panel.settle(PanelKind::Notifications, false, now, 20.0);
        panel.open_notifications(now, 20.0);
        assert_eq!(panel.wide(now), 1.0, "no jump");
        assert!(!panel.widening(), "but on its way to collapsed");
        let mut away = Panel::default();
        away.expand.wide = Reveal::at(1.0);
        away.open_notifications(now, 20.0);
        assert_eq!(away.wide(now), 0.0, "not shown, it comes collapsed");
    }
}
