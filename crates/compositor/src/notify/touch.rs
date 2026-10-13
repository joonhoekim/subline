use std::time::Instant;

use smithay::utils::{Logical, Point};
use subline_gesture::{Axis, TouchEvent};

use crate::{state::Subline, touch::TouchTrack};
use super::*;

pub(super) struct NoteTouch {
    pub(super) track: TouchTrack,
    /// The card under the finger, if any; None on the banner means the banner.
    pub(super) id: Option<u32>,
    pub(super) stack: Option<String>,
    pub(super) banner: bool,
    pub(super) from: f64,
}

impl Subline {
    pub fn banner_claims(&mut self, event: TouchEvent) -> bool {
        match event {
            TouchEvent::Down { x, y, .. } => {
                let Some(pos) = self.denormalized(x, y) else { return false };
                self.banner_layout().is_some_and(|(_, rect, _)| rect.to_f64().contains(pos))
            }
            TouchEvent::Motion { slot, .. } | TouchEvent::Up { slot } => self.desk().shell.panel.notes.touch.as_ref().is_some_and(|t| t.banner && t.track.slot == slot),
            TouchEvent::Frame | TouchEvent::Cancel => self.desk().shell.panel.notes.touch.as_ref().is_some_and(|t| t.banner),
        }
    }

    pub fn banner_touch(&mut self, t_us: u64, event: TouchEvent) {
        let now = Instant::now();
        let omega = self.recognizer.config.spring_omega;
        match event {
            TouchEvent::Down { slot, x, y } => {
                let (Some(pos), Some((index, _, _))) = (self.denormalized(x, y), self.banner_layout()) else { return };
                let id = self.notes.list[index].id;
                let from = self.notes.banner.as_ref().map_or(1.0, |b| b.reveal.value(now));
                let track = TouchTrack::new(slot, pos, self.recognizer.config.velocity_window_us);
                self.desk_mut().shell.panel.notes.touch = Some(NoteTouch { track, id: Some(id), stack: None, banner: true, from });
            }
            TouchEvent::Motion { x, y, .. } => {
                let Some(pos) = self.denormalized(x, y) else { return };
                let threshold = self.mm(self.recognizer.config.move_threshold_mm);
                let height = self.banner_layout().map_or(1.0, |(_, _, l)| (self.insets().top + LIST_PAD / 2 + l.size.h) as f64);
                let Some(touch) = &mut self.desk_mut().shell.panel.notes.touch else { return };
                touch.track.last = pos;
                touch.track.lock_axis(threshold, Axis::Vertical);
                let d = touch.track.moved();
                let (id, from) = (touch.id, touch.from);
                match touch.track.axis {
                    Some(Axis::Horizontal) => {
                        touch.track.velocity.push(t_us, d.x);
                        if let Some(note) = self.notes.list.iter_mut().find(|n| Some(n.id) == id) {
                            note.x.hold(d.x);
                        }
                    }
                    Some(Axis::Vertical) => {
                        let reveal = from + d.y / height;
                        touch.track.velocity.push(t_us, reveal);
                        if let Some(b) = &mut self.notes.banner {
                            b.reveal.pull(reveal, crate::theme::BANNER_GIVE);
                        }
                    }
                    None => {}
                }
            }
            TouchEvent::Up { .. } => {
                let Some(touch) = self.desk_mut().shell.panel.notes.touch.take() else { return };
                let Some(id) = touch.id else { return };
                let velocity = touch.track.velocity.velocity();
                match touch.track.axis {
                    None => {
                        let key = self.banner_layout().and_then(|(_, rect, layout)| {
                            let local = touch.track.start - rect.loc.to_f64();
                            layout.actions.iter().find(|(r, _, _)| r.to_f64().contains(local)).map(|(_, k, _)| k.clone())
                        });
                        self.notes_activate(id, key);
                    }
                    Some(Axis::Horizontal) => self.notes_swipe_end(id, velocity, now),
                    Some(Axis::Vertical) => {
                        if let Some(b) = &mut self.notes.banner {
                            let away = b.reveal.value(now) < 0.75 || velocity < -1.5;
                            b.reveal.go(!away, velocity, now, omega);
                            if !away && b.until.is_some() {
                                b.until = Some(now + BANNER_TIME);
                                self.wake_at(now + BANNER_TIME);
                            }
                        }
                    }
                }
            }
            TouchEvent::Cancel => {
                self.desk_mut().shell.panel.notes.touch = None;
                if let Some(b) = &mut self.notes.banner {
                    b.reveal.go(true, 0.0, now, omega);
                }
            }
            TouchEvent::Frame => {}
        }
    }

    pub(super) fn notes_swipe_end(&mut self, id: u32, velocity: f64, now: Instant) {
        let (omega, w) = (self.recognizer.config.spring_omega, self.note_w() as f64);
        let fast = self.mm_per_s(velocity) > self.recognizer.config.edge_flick_mm_s;
        let Some(note) = self.notes.list.iter_mut().find(|n| n.id == id) else { return };
        let x = note.x.value(now);
        let flick = fast && velocity.signum() == x.signum();
        let target = if x.abs() > w / 3.0 || flick { x.signum() * (w + 2.0 * LIST_PAD as f64) } else { 0.0 };
        note.x.go(target, velocity, now, omega);
    }

    pub fn notes_panel_down(&mut self, slot: u32, pos: Point<f64, Logical>) {
        let now = Instant::now();
        let Some((_, layout)) = self.notes_panel_now(now) else { return };
        let gliding = self.mm(10.0);
        let (from, gliding) = self.desk_mut().shell.panel.notes.scroll.grab(now, gliding);
        let under = layout.cards.iter().find(|c| c.hit.is_some_and(|r| r.to_f64().contains(pos))).filter(|_| !gliding && layout.list.to_f64().contains(pos));
        let id = under.map(|c| self.notes.list[c.index].id);
        let stack = under.and_then(|c| c.stack.as_ref()).filter(|s| s.stacked).map(|s| s.key.clone());
        let track = TouchTrack::new(slot, pos, self.recognizer.config.velocity_window_us);
        self.desk_mut().shell.panel.notes.touch = Some(NoteTouch { track, id, stack, banner: false, from });
    }

    /// True if the finger swipes a card or scrolls the list rather than moving the panel.
    pub fn notes_panel_motion(&mut self, t_us: u64, pos: Point<f64, Logical>, panel_moved: bool) -> bool {
        let threshold = self.mm(self.recognizer.config.move_threshold_mm);
        let Some((_, layout)) = self.notes_panel_now(Instant::now()) else { return false };
        let Some(touch) = &mut self.desk_mut().shell.panel.notes.touch else { return false };
        touch.track.last = pos;
        let d = touch.track.moved();
        if touch.track.axis.is_none() && !panel_moved {
            let at_end = touch.from >= layout.scroll_max - 0.5;
            if touch.id.is_some() && d.x.abs() > threshold && d.x.abs() > d.y.abs() {
                touch.track.axis = Some(Axis::Horizontal);
            } else if d.y.abs() > threshold
                && d.y.abs() >= d.x.abs()
                && layout.scroll_max > 0.0
                && layout.list.to_f64().contains(touch.track.start)
                && !(d.y < 0.0 && at_end)
            {
                touch.track.axis = Some(Axis::Vertical);
            }
        }
        match touch.track.axis {
            Some(Axis::Horizontal) => {
                touch.track.velocity.push(t_us, d.x);
                for id in self.notes_swiped() {
                    if let Some(note) = self.notes.list.iter_mut().find(|n| n.id == id) {
                        note.x.hold(d.x);
                    }
                }
            }
            Some(Axis::Vertical) => {
                let raw = touch.from - d.y;
                touch.track.velocity.push(t_us, raw);
                self.desk_mut().shell.panel.notes.scroll.fit(0.0, layout.scroll_max, layout.list.size.h as f64 * crate::theme::GIVE).drag(raw);
                self.request_redraw();
            }
            None => return false,
        }
        true
    }

    /// The panel's finger lifted; true if a card swipe, a scroll or a tap took it.
    pub fn notes_panel_up(&mut self, panel_moved: bool) -> bool {
        let now = Instant::now();
        let Some(touch) = self.desk_mut().shell.panel.notes.touch.take() else { return false };
        let Some((panel, layout)) = self.notes_panel_now(now) else { return false };
        if self.notes_scroll_release(&layout, (touch.track.axis == Some(Axis::Vertical)).then(|| touch.track.velocity.velocity()), now) {
            return true;
        }
        if touch.track.axis == Some(Axis::Horizontal) {
            let velocity = touch.track.velocity.velocity();
            self.desk_mut().shell.panel.notes.touch = Some(touch);
            for id in self.notes_swiped() {
                self.notes_swipe_end(id, velocity, now);
            }
            self.desk_mut().shell.panel.notes.touch = None;
            return true;
        }
        if panel_moved {
            return false;
        }
        let start = touch.track.start;
        if !self.notes.list.is_empty() && Self::clear_rect(panel).to_f64().contains(start) {
            self.notes_clear();
            return true;
        }
        if let Some((key, ..)) = layout.folds.iter().find(|(_, _, rect, _)| rect.to_f64().contains(start)) {
            self.notes_open_group(key.clone(), false);
            return true;
        }
        let Some(id) = touch.id else { return false };
        let key = layout.cards.iter().find(|c| self.notes.list[c.index].id == id).and_then(|c| {
            let local = start - c.at.to_f64();
            c.layout.actions.iter().find(|(r, _, _)| r.to_f64().contains(local)).map(|(_, k, _)| k.clone())
        });
        // A stacked group's buttons are its top card's; anywhere else, a tap opens it.
        if key.is_none()
            && let Some(group) = touch.stack
        {
            self.notes_open_group(group, true);
            return true;
        }
        self.notes_activate(id, key);
        true
    }

    pub(super) fn notes_swiped(&self) -> Vec<u32> {
        let Some(touch) = &self.desk().shell.panel.notes.touch else { return Vec::new() };
        match &touch.stack {
            Some(group) => self.notes.list.iter().filter(|n| n.group() == *group).map(|n| n.id).collect(),
            None => touch.id.into_iter().collect(),
        }
    }

    /// True if the list was scrolling and glides on; otherwise it springs back within its ends.
    pub(super) fn notes_scroll_release(&mut self, layout: &PanelLayout, velocity: Option<f64>, now: Instant) -> bool {
        let scroll = &mut self.displays.desk_mut().shell.panel.notes.scroll;
        let give = scroll.give;
        scroll.fit(0.0, layout.scroll_max, give);
        match velocity {
            Some(velocity) => {
                scroll.release(velocity, now, &self.recognizer.config);
                true
            }
            None => {
                scroll.settle(now, self.recognizer.config.spring_omega);
                false
            }
        }
    }

    /// The wheel scrolls the list within its ends, unless a finger has it.
    pub fn notes_panel_scroll(&mut self, pos: Point<f64, Logical>, dy: f64) -> bool {
        let now = Instant::now();
        let Some((_, layout)) = self.notes_panel_now(now) else { return false };
        let held = self.desk().shell.panel.notes.touch.as_ref().is_some_and(|t| !t.banner);
        if held || dy == 0.0 || layout.scroll_max <= 0.0 || !layout.list.to_f64().contains(pos) {
            return false;
        }
        let omega = self.recognizer.config.spring_omega;
        let scroll = &mut self.desk_mut().shell.panel.notes.scroll.slide;
        let target = (scroll.target + dy).clamp(0.0, layout.scroll_max);
        scroll.go(target, 0.0, now, omega);
        true
    }

    pub fn notes_panel_cancel(&mut self) {
        let now = Instant::now();
        if let Some((_, layout)) = self.notes_panel_now(now) {
            self.notes_scroll_release(&layout, None, now);
        }
        for id in self.notes_swiped() {
            if let Some(note) = self.notes.list.iter_mut().find(|n| n.id == id) {
                note.x.go(0.0, 0.0, now, self.recognizer.config.spring_omega);
            }
        }
        self.desk_mut().shell.panel.notes.touch = None;
    }
}
