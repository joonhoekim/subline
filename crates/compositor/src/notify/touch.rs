use std::time::Instant;

use smithay::utils::{Logical, Point};
use subline_gesture::{Axis, TouchEvent};

use crate::{
    geom::{ToGeom, ToSmithay},
    motion::Slide,
    panel::PageKit,
    state::Subline,
    surfaces::{Cx, Fx, Here},
    text::Paint,
    touch::TouchTrack,
};
use super::*;

pub(super) struct NoteTouch {
    pub(super) track: TouchTrack,
    /// The card under the finger, if any; None on the banner means the banner.
    pub(super) id: Option<u32>,
    pub(super) stack: Option<String>,
    pub(super) banner: bool,
    pub(super) from: f64,
}

impl crate::panel::Panel {
    pub fn banner_claims(&mut self, cx: &Cx, notes: &Notes, paint: &mut Paint, event: TouchEvent) -> bool {
        match event {
            TouchEvent::Down { x, y, .. } => {
                let pos = cx.at(x, y);
                banner_layout(cx, notes, paint).is_some_and(|(_, rect, _)| rect.to_f64().contains(pos))
            }
            TouchEvent::Motion { slot, .. } | TouchEvent::Up { slot } => self.notes.touch.as_ref().is_some_and(|t| t.banner && t.track.slot == slot),
            TouchEvent::Frame | TouchEvent::Cancel => self.notes.touch.as_ref().is_some_and(|t| t.banner),
        }
    }

    pub fn banner_touch(&mut self, cx: &mut Cx, notes: &mut Notes, paint: &mut Paint, t_us: u64, event: TouchEvent) {
        let now = Instant::now();
        let omega = cx.config.spring_omega;
        match event {
            TouchEvent::Down { slot, x, y } => {
                let pos = cx.at(x, y);
                let Some((index, _, _)) = banner_layout(cx, notes, paint) else { return };
                let id = notes.list[index].id;
                let from = notes.banner.as_ref().map_or(1.0, |b| b.reveal.value(now));
                let track = TouchTrack::new(slot, pos.to_geom(), cx.config.velocity_window_us);
                self.notes.touch = Some(NoteTouch { track, id: Some(id), stack: None, banner: true, from });
            }
            TouchEvent::Motion { x, y, .. } => {
                let pos = cx.at(x, y);
                let threshold = cx.mm(cx.config.move_threshold_mm);
                let height = banner_layout(cx, notes, paint).map_or(1.0, |(_, _, l)| (cx.insets.top + LIST_PAD / 2 + l.size.h) as f64);
                let Some(touch) = &mut self.notes.touch else { return };
                touch.track.last = pos.to_geom();
                touch.track.lock_axis(threshold, Axis::Vertical);
                let d = touch.track.moved();
                let (id, from) = (touch.id, touch.from);
                match touch.track.axis {
                    Some(Axis::Horizontal) => {
                        touch.track.velocity.push(t_us, d.x);
                        if let Some(note) = notes.list.iter_mut().find(|n| Some(n.id) == id) {
                            note.x.hold(d.x);
                        }
                    }
                    Some(Axis::Vertical) => {
                        let reveal = from + d.y / height;
                        touch.track.velocity.push(t_us, reveal);
                        if let Some(b) = &mut notes.banner {
                            b.reveal.pull(reveal, crate::theme::BANNER_GIVE);
                        }
                    }
                    None => {}
                }
            }
            TouchEvent::Up { .. } => {
                let Some(touch) = self.notes.touch.take() else { return };
                let Some(id) = touch.id else { return };
                let velocity = touch.track.velocity.velocity();
                match touch.track.axis {
                    None => {
                        let key = banner_layout(cx, notes, paint).and_then(|(_, rect, layout)| {
                            let local = touch.track.start.to_smithay() - rect.loc.to_f64();
                            layout.actions.iter().find(|(r, _, _)| r.to_f64().contains(local)).map(|(_, k, _)| k.clone())
                        });
                        cx.fx.push(Fx::NoteActivate(id, key));
                    }
                    Some(Axis::Horizontal) => swipe_end(cx, notes, id, velocity, now),
                    Some(Axis::Vertical) => {
                        if let Some(b) = &mut notes.banner {
                            let away = b.reveal.value(now) < 0.75 || velocity < -1.5;
                            b.reveal.go(!away, velocity, now, omega);
                            if !away && b.until.is_some() {
                                b.until = Some(now + BANNER_TIME);
                                cx.fx.push(Fx::WakeAt(now + BANNER_TIME));
                            }
                        }
                    }
                }
            }
            TouchEvent::Cancel => {
                self.notes.touch = None;
                if let Some(b) = &mut notes.banner {
                    b.reveal.go(true, 0.0, now, omega);
                }
            }
            TouchEvent::Frame => {}
        }
    }

    pub(crate) fn notes_down(&mut self, cx: &Cx, kit: &mut PageKit, paint: &mut Paint, slot: u32, pos: Point<f64, Logical>) {
        let now = Instant::now();
        let Some((_, layout)) = self.notes_now(cx, kit, paint, now) else { return };
        let gliding = cx.mm(10.0);
        let (from, gliding) = self.notes.scroll.grab(now, gliding);
        let under = layout.cards.iter().find(|c| c.hit.is_some_and(|r| r.to_f64().contains(pos))).filter(|_| !gliding && layout.list.to_f64().contains(pos));
        let id = under.map(|c| kit.notes.list[c.index].id);
        let stack = under.and_then(|c| c.stack.as_ref()).filter(|s| s.stacked).map(|s| s.key.clone());
        let track = TouchTrack::new(slot, pos.to_geom(), cx.config.velocity_window_us);
        self.notes.touch = Some(NoteTouch { track, id, stack, banner: false, from });
    }

    /// True if the finger swipes a card or scrolls the list rather than moving the panel.
    pub(crate) fn notes_motion(&mut self, cx: &mut Cx, kit: &mut PageKit, paint: &mut Paint, t_us: u64, pos: Point<f64, Logical>, panel_moved: bool) -> bool {
        let threshold = cx.mm(cx.config.move_threshold_mm);
        let Some((_, layout)) = self.notes_now(cx, kit, paint, Instant::now()) else { return false };
        let Some(touch) = &mut self.notes.touch else { return false };
        touch.track.last = pos.to_geom();
        let d = touch.track.moved();
        if touch.track.axis.is_none() && !panel_moved {
            let at_end = touch.from >= layout.scroll_max - 0.5;
            if touch.id.is_some() && d.x.abs() > threshold && d.x.abs() > d.y.abs() {
                touch.track.axis = Some(Axis::Horizontal);
            } else if d.y.abs() > threshold
                && d.y.abs() >= d.x.abs()
                && layout.scroll_max > 0.0
                && layout.list.to_f64().contains(touch.track.start.to_smithay())
                && !(d.y < 0.0 && at_end)
            {
                touch.track.axis = Some(Axis::Vertical);
            }
        }
        match touch.track.axis {
            Some(Axis::Horizontal) => {
                touch.track.velocity.push(t_us, d.x);
                for id in self.notes_swiped(kit.notes) {
                    if let Some(note) = kit.notes.list.iter_mut().find(|n| n.id == id) {
                        note.x.hold(d.x);
                    }
                }
            }
            Some(Axis::Vertical) => {
                let raw = touch.from - d.y;
                touch.track.velocity.push(t_us, raw);
                self.notes.scroll.fit(0.0, layout.scroll_max, layout.list.size.h as f64 * crate::theme::GIVE).drag(raw);
                cx.redraw();
            }
            None => return false,
        }
        true
    }

    /// The panel's finger lifted; true if a card swipe, a scroll or a tap took it.
    pub(crate) fn notes_up(&mut self, cx: &mut Cx, kit: &mut PageKit, paint: &mut Paint, panel_moved: bool) -> bool {
        let now = Instant::now();
        let Some(touch) = self.notes.touch.take() else { return false };
        let Some((panel, layout)) = self.notes_now(cx, kit, paint, now) else { return false };
        if self.notes_scroll_release(cx, &layout, (touch.track.axis == Some(Axis::Vertical)).then(|| touch.track.velocity.velocity()), now) {
            return true;
        }
        if touch.track.axis == Some(Axis::Horizontal) {
            let velocity = touch.track.velocity.velocity();
            self.notes.touch = Some(touch);
            for id in self.notes_swiped(kit.notes) {
                swipe_end(cx, kit.notes, id, velocity, now);
            }
            self.notes.touch = None;
            return true;
        }
        if panel_moved {
            return false;
        }
        let start = touch.track.start.to_smithay();
        if !kit.notes.list.is_empty() && clear_rect(panel).to_f64().contains(start) {
            cx.fx.push(Fx::NotesClear);
            return true;
        }
        if let Some((key, ..)) = layout.folds.iter().find(|(_, _, rect, _)| rect.to_f64().contains(start)) {
            self.notes_open_group(cx, key.clone(), false);
            return true;
        }
        let Some(id) = touch.id else { return false };
        let key = layout.cards.iter().find(|c| kit.notes.list[c.index].id == id).and_then(|c| {
            let local = start - c.at.to_f64();
            c.layout.actions.iter().find(|(r, _, _)| r.to_f64().contains(local)).map(|(_, k, _)| k.clone())
        });
        // A stacked group's buttons are its top card's; anywhere else, a tap opens it.
        if key.is_none()
            && let Some(group) = touch.stack
        {
            self.notes_open_group(cx, group, true);
            return true;
        }
        cx.fx.push(Fx::NoteActivate(id, key));
        true
    }

    fn notes_swiped(&self, notes: &Notes) -> Vec<u32> {
        let Some(touch) = &self.notes.touch else { return Vec::new() };
        match &touch.stack {
            Some(group) => notes.list.iter().filter(|n| n.group() == *group).map(|n| n.id).collect(),
            None => touch.id.into_iter().collect(),
        }
    }

    /// True if the list was scrolling and glides on; otherwise it springs back within its ends.
    fn notes_scroll_release(&mut self, cx: &Cx, layout: &PanelLayout, velocity: Option<f64>, now: Instant) -> bool {
        let scroll = &mut self.notes.scroll;
        let give = scroll.give;
        scroll.fit(0.0, layout.scroll_max, give);
        match velocity {
            Some(velocity) => {
                scroll.release(velocity, now, cx.config);
                true
            }
            None => {
                scroll.settle(now, cx.config.spring_omega);
                false
            }
        }
    }

    /// The wheel scrolls the list within its ends, unless a finger has it.
    pub(crate) fn notes_scroll(&mut self, cx: &Cx, kit: &mut PageKit, paint: &mut Paint, pos: Point<f64, Logical>, dy: f64) -> bool {
        let now = Instant::now();
        let Some((_, layout)) = self.notes_now(cx, kit, paint, now) else { return false };
        let held = self.notes.touch.as_ref().is_some_and(|t| !t.banner);
        if held || dy == 0.0 || layout.scroll_max <= 0.0 || !layout.list.to_f64().contains(pos) {
            return false;
        }
        let omega = cx.config.spring_omega;
        let scroll = &mut self.notes.scroll.slide;
        let target = (scroll.target + dy).clamp(0.0, layout.scroll_max);
        scroll.go(target, 0.0, now, omega);
        true
    }

    pub(crate) fn notes_cancel(&mut self, cx: &Cx, kit: &mut PageKit, paint: &mut Paint) {
        let now = Instant::now();
        if let Some((_, layout)) = self.notes_now(cx, kit, paint, now) {
            self.notes_scroll_release(cx, &layout, None, now);
        }
        for id in self.notes_swiped(kit.notes) {
            if let Some(note) = kit.notes.list.iter_mut().find(|n| n.id == id) {
                note.x.go(0.0, 0.0, now, cx.config.spring_omega);
            }
        }
        self.notes.touch = None;
    }

    /// A group opened (laid out) or folded back into its stack.
    fn notes_open_group(&mut self, cx: &Cx, key: String, open: bool) {
        let (now, omega) = (Instant::now(), cx.config.spring_omega);
        self.notes.groups.entry(key).or_insert_with(|| Slide::at(0.0)).go(if open { 1.0 } else { 0.0 }, 0.0, now, omega);
    }

    /// A list scrolled past its end since it shrank comes back within it.
    pub(crate) fn notes_clamp(&mut self, cx: &Cx, kit: &mut PageKit, paint: &mut Paint, now: Instant) {
        if self.shown(crate::panel::PanelKind::Notifications)
            && self.notes.touch.as_ref().is_none_or(|t| t.banner)
            && let Some((_, layout)) = self.notes_now(cx, kit, paint, now)
            && self.notes.scroll.slide.target > layout.scroll_max
        {
            self.notes.scroll.slide.go(layout.scroll_max, 0.0, now, cx.config.spring_omega);
        }
    }
}

/// A card let go sideways goes off if far enough or flicked, else back.
fn swipe_end(cx: &Cx, notes: &mut Notes, id: u32, velocity: f64, now: Instant) {
    let (omega, w) = (cx.config.spring_omega, note_w(cx.viewport) as f64);
    let fast = velocity.abs() / cx.mm(1.0) > cx.config.edge_flick_mm_s;
    let Some(note) = notes.list.iter_mut().find(|n| n.id == id) else { return };
    let x = note.x.value(now);
    let flick = fast && velocity.signum() == x.signum();
    let target = if x.abs() > w / 3.0 || flick { x.signum() * (w + 2.0 * LIST_PAD as f64) } else { 0.0 };
    note.x.go(target, velocity, now, omega);
}

/// The banner's fingers on display `here`, the one they landed on.
impl Subline {
    pub fn banner_claims(&mut self, here: &Here, event: TouchEvent) -> bool {
        self.parts(here, |p| p.desk.shell.panel.banner_claims(&p.cx, p.notes, p.paint, event))
    }

    pub fn banner_touch(&mut self, here: &Here, t_us: u64, event: TouchEvent) {
        self.parts(here, |p| p.desk.shell.panel.banner_touch(&mut p.cx, p.notes, p.paint, t_us, event));
    }
}
