//! Relative motion from a held space bar. The app owns line breaks, selection and caret placement.

use super::*;
use crate::protocols::text_input::Content;

const COLUMN_MM: f64 = 2.5;
const LINE_MM: f64 = 4.0;
const EDGE_MM: f64 = 1.5;
const EDGE_DELAY: Duration = Duration::from_millis(350);
const EDGE_INTERVAL: Duration = Duration::from_millis(110);

pub(super) struct Cursor {
    pub(super) slot: u32,
    pub(super) selecting: bool,
    anchor: Point<f64, Logical>,
    heading: Option<u32>,
    edge: Option<(u32, Instant)>,
}

impl Cursor {
    fn new(slot: u32, anchor: Point<f64, Logical>) -> Self {
        Self {
            slot,
            selecting: false,
            anchor,
            heading: None,
            edge: None,
        }
    }

    fn motion(&mut self, pos: Point<f64, Logical>, mm: f64, vertical: bool) -> Vec<u32> {
        let mut steps = Vec::new();
        let dx = COLUMN_MM * mm;
        let dy = LINE_MM * mm;
        // Bound the work of one motion, even on a jump across displays.
        loop {
            let x = (pos.x - self.anchor.x) / dx;
            let y = if vertical {
                (pos.y - self.anchor.y) / dy
            } else {
                0.0
            };
            if x.abs().max(y.abs()) < 1.0 {
                break;
            }
            if steps.len() == 32 {
                self.anchor = pos;
                break;
            }
            if x.abs() >= y.abs() {
                self.anchor.x += x.signum() * dx;
                steps.push(if x < 0.0 { code::LEFT } else { code::RIGHT });
            } else {
                self.anchor.y += y.signum() * dy;
                steps.push(if y < 0.0 { code::UP } else { code::DOWN });
            }
        }
        if let Some(&last) = steps.last() {
            self.heading = Some(last);
        }
        steps
    }

    fn edge_at(
        &self,
        pos: Point<f64, Logical>,
        view: Rectangle<f64, Logical>,
        band: f64,
    ) -> Option<u32> {
        let near = |key| match key {
            code::LEFT => pos.x <= view.loc.x + band,
            code::RIGHT => pos.x >= view.loc.x + view.size.w - band,
            code::UP => pos.y <= view.loc.y + band,
            code::DOWN => pos.y >= view.loc.y + view.size.h - band,
            _ => false,
        };
        self.heading.filter(|&k| near(k))
    }
}

impl Subline {
    fn osk_cursor_target(&self) -> bool {
        self.osk.is_up()
            && !self.lock.locked()
            && self.field.is_none()
            && self.text_inputs.focus().is_some()
    }

    pub(super) fn osk_cursor_start(&mut self, slot: u32, anchor: Point<f64, Logical>) {
        if !self.osk_cursor_target() || self.osk.touches.len() != 1 || self.osk.board.mods.any() {
            return;
        }
        self.osk.cursor = Some(Cursor::new(slot, anchor));
        let touch = self.osk.touch(slot);
        (touch.done, touch.swiped) = (true, true);
        if self.settings.flag("haptics.keys") {
            self.cue_felt(crate::feedback::Cue::Tick, slot != POINTER_SLOT);
        }
        self.request_redraw();
    }

    pub(super) fn osk_cursor_select(&mut self, slot: u32) {
        let touch = self.osk.touch(slot);
        (touch.done, touch.swiped) = (true, true);
        if let Some(cursor) = &mut self.osk.cursor {
            cursor.selecting = true;
        }
        self.request_redraw();
    }

    pub(super) fn osk_cursor_move(&mut self, slot: u32, pos: Point<f64, Logical>) {
        let Some(view) = self.osk_view() else { return };
        let mm = self.mm(1.0).max(1.0);
        let vertical = self.text_inputs.content() != Some(Content::Terminal);
        let Some(cursor) = self.osk.cursor.as_mut().filter(|c| c.slot == slot) else {
            return;
        };
        let steps = cursor.motion(pos, mm, vertical);
        let edge = cursor.edge_at(pos, view.to_f64(), EDGE_MM * mm);
        if cursor.edge.map(|(key, _)| key) != edge {
            cursor.edge = edge.map(|key| (key, Instant::now()));
            if let Some(token) = cursor.edge {
                let _ = self.loop_handle.insert_source(
                    Timer::from_duration(EDGE_DELAY),
                    move |_, _, state| {
                        if state.osk.cursor.as_ref().and_then(|c| c.edge) != Some(token) {
                            return TimeoutAction::Drop;
                        }
                        state.osk_cursor_step(token.0);
                        TimeoutAction::ToDuration(EDGE_INTERVAL)
                    },
                );
            }
        }
        for key in steps {
            self.osk_cursor_step(key);
        }
    }

    fn osk_cursor_step(&mut self, code: u32) {
        if !self.osk_cursor_target() {
            self.osk.cursor = None;
            return;
        }
        let Some(cursor) = &self.osk.cursor else {
            return;
        };
        let stroke = Stroke {
            shift: cursor.selecting,
            ..Stroke::plain(code)
        };
        let press = self.languages.press_at(code, stroke.shift);
        if !self.compose(&press) {
            self.osk_tap_key(stroke);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn movement_accumulates_per_axis_and_reverses_without_jitter() {
        let mut c = Cursor::new(0, (100.0, 200.0).into());
        let mut go = |x, y| c.motion((x, y).into(), 4.0, true);
        assert!(go(109.0, 185.0).is_empty());
        assert_eq!(go(111.0, 183.0), [code::RIGHT, code::UP]);
        assert!(go(109.0, 185.0).is_empty());
        assert_eq!(go(90.0, 200.0), [code::LEFT, code::LEFT, code::DOWN]);
    }

    #[test]
    fn edge_repeat_requires_travel_but_not_a_whole_step_inside_the_band() {
        let view = Rectangle::new((200.0, 0.0).into(), (100.0, 100.0).into());
        let mut c = Cursor::new(0, (201.0, 90.0).into());
        assert_eq!(c.edge_at(c.anchor, view, EDGE_MM), None);
        let mut go = |x, y| {
            let pos = (x, y).into();
            c.motion(pos, 1.0, true);
            c.edge_at(pos, view, EDGE_MM)
        };
        assert_eq!(go(201.0, 98.0), None);
        assert_eq!(go(201.0, 99.5), Some(code::DOWN));
        assert_eq!(go(201.0, 97.0), None);
    }

    #[test]
    fn horizontal_only_never_sends_or_repeats_history_keys() {
        let view = Rectangle::new((0.0, 0.0).into(), (100.0, 100.0).into());
        let mut c = Cursor::new(0, (50.0, 95.0).into());
        let top = (55.0, 0.0).into();
        assert_eq!(c.motion(top, 2.0, false), [code::RIGHT]);
        assert_eq!(c.edge_at(top, view, 3.0), None);
    }
}
