//! The system tab scrolls where it is taller than the display has room for, as the files tab
//! does: a finger, the wheel and the arrows move it, and a finger pulling on at its end closes
//! the panel.

use std::time::Instant;

use smithay::{
    input::keyboard::Keysym,
    utils::{Logical, Point, Rectangle},
};

use super::full_h;
use crate::panel::{PageId, PageInput, PageKit, Panel, Way};
use crate::theme::{GIVE, ROW};
use crate::{motion::Scroller, surfaces::Cx, text::Paint, touch::TouchTrack};

struct MonitorTouch {
    track: TouchTrack,
    /// The scroll when it landed.
    from: f64,
    scrolling: bool,
}

/// What the system tab keeps on a display.
#[derive(Default)]
pub struct MonitorView {
    scroll: Scroller,
    touch: Option<MonitorTouch>,
}

impl MonitorView {
    /// The panel away, it is scrolled back to the top.
    pub fn tick(&mut self, shown: bool, now: Instant) {
        if !shown {
            *self = Self::default();
        }
        self.scroll.slide.settled(now, crate::motion::SETTLED_PX);
    }

    pub fn animating(&self) -> bool {
        self.scroll.slide.motion.is_moving()
    }
}

impl Panel {
    /// How far the page at `rect` is scrolled, kept within what there is now.
    pub(super) fn monitor_scrolled(
        &mut self,
        cx: &Cx,
        kit: &PageKit,
        rect: Rectangle<i32, Logical>,
    ) -> i32 {
        self.monitor_sync(cx, kit, rect);
        self.monitor.scroll.value(cx.frame).round() as i32
    }

    /// The most it scrolls.
    fn monitor_sync(&mut self, cx: &Cx, kit: &PageKit, rect: Rectangle<i32, Logical>) -> f64 {
        let max = (full_h(cx, kit) - rect.size.h).max(0) as f64;
        let view = &mut self.monitor;
        let scroll = view.scroll.within(0.0, max);
        if view.touch.is_none() && scroll.slide.target > max {
            scroll.slide.aim(max, cx.frame, cx.config.spring_omega);
        }
        max
    }

    pub(in crate::panel) fn monitor_input(
        &mut self,
        cx: &mut Cx,
        kit: &mut PageKit,
        paint: &mut Paint,
        input: PageInput,
    ) -> bool {
        let Some(rect) = self.page_rect(PageId::Monitor, cx, kit, paint) else {
            return false;
        };
        let (now, omega) = (cx.frame, cx.config.spring_omega);
        let max = self.monitor_sync(cx, kit, rect);
        let view = &mut self.monitor;
        match input {
            PageInput::Down { slot, pos } => {
                let (from, _) = view
                    .scroll
                    .fit(0.0, max, rect.size.h as f64 * GIVE)
                    .grab(now, f64::INFINITY);
                view.touch = Some(MonitorTouch {
                    track: TouchTrack::new(slot, pos, cx.config.velocity_window_us),
                    from,
                    scrolling: false,
                });
                false
            }
            PageInput::Motion {
                t_us,
                pos,
                panel_moved,
            } => {
                let Some(touch) = &mut view.touch else {
                    return false;
                };
                touch.track.last = pos;
                let d: Point<f64, Logical> = touch.track.moved();
                if !touch.scrolling
                    && !panel_moved
                    && d.y.abs() > cx.mm(cx.config.move_threshold_mm)
                {
                    let at_end = touch.from >= max - 0.5;
                    touch.scrolling = Way::of(d, false, max > 0.0, at_end) == Way::Scroll;
                }
                if !touch.scrolling {
                    return false;
                }
                let raw = touch.from - d.y;
                touch.track.velocity.push(t_us, raw);
                view.scroll.drag(raw);
                cx.redraw();
                true
            }
            PageInput::Up { .. } => {
                let Some(touch) = view.touch.take() else {
                    return false;
                };
                if touch.scrolling {
                    let velocity = touch.track.velocity.velocity();
                    view.scroll.release(velocity, now, cx.config);
                    cx.redraw();
                } else {
                    view.scroll.settle(now, omega);
                }
                touch.scrolling
            }
            PageInput::Cancel => {
                view.touch = None;
                view.scroll.settle(now, omega);
                true
            }
            PageInput::Scroll { delta, .. } => {
                if max <= 0.0 || delta.y == 0.0 || view.touch.is_some() {
                    return false;
                }
                view.scroll.wheel(delta.y, now, omega);
                cx.redraw();
                true
            }
            PageInput::Key { sym, mods } => {
                let page = (rect.size.h - ROW) as f64;
                let by = match sym {
                    Keysym::Up => -ROW as f64,
                    Keysym::Down => ROW as f64,
                    Keysym::Page_Up => -page,
                    Keysym::Page_Down => page,
                    _ => return false,
                };
                if max <= 0.0 || mods.ctrl || mods.alt || mods.logo {
                    return false;
                }
                view.scroll.wheel(by, now, omega);
                cx.redraw();
                true
            }
            PageInput::KeyUp { .. } | PageInput::Secondary { .. } => false,
        }
    }
}
