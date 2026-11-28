use std::time::Instant;

use smithay::{
    input::keyboard::{Keysym, ModifiersState},
    utils::{Logical, Point, Rectangle},
};
use subline_gesture::{Axis, TouchEvent};

use super::*;
use crate::{
    panel::{PageKit, PanelKind},
    state::Subline,
    surfaces::{Cx, Fx, Here},
    text::Paint,
    touch::TouchTrack,
};

/// A banner let go of goes the other way once carried past this share of the way.
const BANNER_TURNS: f64 = 0.25;

pub(super) struct NoteTouch {
    pub(super) track: TouchTrack,
    /// The card under the finger, if any; None on the banner means the banner.
    pub(super) id: Option<u32>,
    pub(super) stack: Option<String>,
    /// The attention row under the finger, while `attention.swipe` lets it be swiped.
    pub(super) row: Option<usize>,
    pub(super) banner: bool,
    pub(super) from: f64,
}

impl crate::panel::Panel {
    pub fn banner_claims(
        &mut self,
        cx: &Cx,
        notes: &Notes,
        paint: &mut Paint,
        event: TouchEvent,
    ) -> bool {
        match event {
            TouchEvent::Down { x, y, .. } => {
                let pos = cx.at(x, y);
                banner_layout(cx, notes, paint)
                    .is_some_and(|(_, rect, _)| rect.to_f64().contains(pos))
            }
            TouchEvent::Motion { slot, .. } | TouchEvent::Up { slot } => self
                .notes
                .touch
                .as_ref()
                .is_some_and(|t| t.banner && t.track.slot == slot),
            TouchEvent::Frame | TouchEvent::Cancel => {
                self.notes.touch.as_ref().is_some_and(|t| t.banner)
            }
        }
    }

    pub fn banner_touch(
        &mut self,
        cx: &mut Cx,
        notes: &mut Notes,
        paint: &mut Paint,
        t_us: u64,
        event: TouchEvent,
    ) {
        let now = Instant::now();
        let omega = cx.config.spring_omega;
        match event {
            TouchEvent::Down { slot, x, y } => {
                let pos = cx.at(x, y);
                let Some((id, _, _)) = banner_layout(cx, notes, paint) else {
                    return;
                };
                let from = notes.banner.as_mut().map_or(1.0, |b| b.reveal.grab(now).0);
                let track = TouchTrack::new(slot, pos, cx.config.velocity_window_us);
                self.notes.touch = Some(NoteTouch {
                    track,
                    id: Some(id),
                    stack: None,
                    row: None,
                    banner: true,
                    from,
                });
            }
            TouchEvent::Motion { x, y, .. } => {
                let pos = cx.at(x, y);
                let threshold = cx.mm(cx.config.move_threshold_mm);
                let height = banner_layout(cx, notes, paint).map_or(1.0, |(_, _, l)| {
                    (cx.insets.top + LIST_PAD / 2 + l.size.h) as f64
                });
                let Some(touch) = &mut self.notes.touch else {
                    return;
                };
                touch.track.last = pos;
                touch.track.lock_axis(threshold, Axis::Vertical);
                let d = touch.track.moved();
                let (id, from) = (touch.id, touch.from);
                match touch.track.axis {
                    Some(Axis::Horizontal) => {
                        touch.track.velocity.push(t_us, d.x);
                        if let Some(note) = id.and_then(|id| notes.find_mut(id)) {
                            note.x.hold(d.x);
                        }
                    }
                    Some(Axis::Vertical) => {
                        let reveal = from + d.y / height;
                        touch.track.velocity.push(t_us, reveal);
                        if let Some(b) = notes.banner.as_mut().filter(|b| Some(b.id) == id) {
                            b.reveal.pull(reveal, crate::theme::BANNER_GIVE);
                        }
                    }
                    None => {}
                }
            }
            TouchEvent::Up { .. } => {
                let Some(touch) = self.notes.touch.take() else {
                    return;
                };
                let Some(id) = touch.id else { return };
                let velocity = touch.track.velocity.velocity();
                let banner = notes.banner.as_mut().filter(|b| b.id == id);
                if touch.track.axis != Some(Axis::Vertical)
                    && let Some(b) = banner
                {
                    b.reveal.aim(b.reveal.is_open(), now, omega);
                }
                match touch.track.axis {
                    None => {
                        let key = banner_layout(cx, notes, paint).and_then(|(_, rect, layout)| {
                            let local = touch.track.start - rect.loc.to_f64();
                            layout
                                .actions
                                .iter()
                                .find(|(r, _, _)| r.to_f64().contains(local))
                                .map(|(_, k, _)| k.clone())
                        });
                        cx.fx.push(Fx::NoteActivate(id, key));
                    }
                    Some(Axis::Horizontal) => swipe_end(cx, notes, id, velocity, now),
                    Some(Axis::Vertical) => {
                        if let Some(b) = notes.banner.as_mut().filter(|b| b.id == id) {
                            let stays = b.reveal.release(
                                velocity,
                                now,
                                cx.config.projection_decel_s,
                                BANNER_TURNS,
                                omega,
                            );
                            if stays && b.until.is_some() {
                                b.until = Some(now + BANNER_TIME);
                                cx.fx.push(Fx::WakeAt(now + BANNER_TIME));
                            }
                        }
                    }
                }
            }
            TouchEvent::Cancel => {
                let id = self.notes.touch.take().and_then(|t| t.id);
                if let Some(b) = notes.banner.as_mut().filter(|b| Some(b.id) == id) {
                    b.reveal.aim(true, now, omega);
                }
            }
            TouchEvent::Frame => {}
        }
    }

    pub(crate) fn notes_down(
        &mut self,
        cx: &Cx,
        kit: &mut PageKit,
        paint: &mut Paint,
        slot: u32,
        pos: Point<f64, Logical>,
    ) {
        let now = Instant::now();
        let Some((_, layout)) = self.notes_now(cx, kit, paint, now) else {
            return;
        };
        let gliding = cx.mm(10.0);
        let (from, gliding) = self.notes.scroll.grab(now, gliding);
        let under = layout
            .cards
            .iter()
            .find(|c| c.hit.is_some_and(|r| r.to_f64().contains(pos)))
            .filter(|_| !gliding && layout.list.to_f64().contains(pos));
        let id = under.map(|c| kit.notes.list[c.index].id);
        let stack = under
            .and_then(|c| c.stack.as_ref())
            .filter(|s| s.stacked)
            .map(|s| s.key.clone());
        let row = layout
            .rows
            .iter()
            .position(|r| r.to_f64().contains(pos))
            .filter(|_| cx.settings.flag("attention.swipe"));
        let track = TouchTrack::new(slot, pos, cx.config.velocity_window_us);
        self.notes.touch = Some(NoteTouch {
            track,
            id,
            stack,
            row,
            banner: false,
            from,
        });
    }

    /// True if the finger swipes a card or scrolls the list rather than moving the panel.
    pub(crate) fn notes_motion(
        &mut self,
        cx: &mut Cx,
        kit: &mut PageKit,
        paint: &mut Paint,
        t_us: u64,
        pos: Point<f64, Logical>,
        panel_moved: bool,
    ) -> bool {
        let threshold = cx.mm(cx.config.move_threshold_mm);
        let Some((_, layout)) = self.notes_now(cx, kit, paint, Instant::now()) else {
            return false;
        };
        let Some(touch) = &mut self.notes.touch else {
            return false;
        };
        touch.track.last = pos;
        let d = touch.track.moved();
        if touch.track.axis.is_none() && !panel_moved {
            let at_end = touch.from >= layout.scroll_max - 0.5;
            if (touch.id.is_some() || touch.row.is_some())
                && d.x.abs() > threshold
                && d.x.abs() > d.y.abs()
            {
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
                if let Some(row) = touch.row {
                    self.notes.row_x = Some((row, d.x));
                    cx.redraw();
                    return true;
                }
                for id in self.notes.swiped(kit.notes) {
                    if let Some(note) = kit.notes.list.iter_mut().find(|n| n.id == id) {
                        note.x.hold(d.x);
                    }
                }
            }
            Some(Axis::Vertical) => {
                let raw = touch.from - d.y;
                touch.track.velocity.push(t_us, raw);
                self.notes
                    .scroll
                    .fit(
                        0.0,
                        layout.scroll_max,
                        layout.list.size.h as f64 * crate::theme::GIVE,
                    )
                    .drag(raw);
                cx.redraw();
            }
            None => return false,
        }
        true
    }

    /// The panel's finger lifted; true if a card swipe, a scroll or a tap took it.
    pub(crate) fn notes_up(
        &mut self,
        cx: &mut Cx,
        kit: &mut PageKit,
        paint: &mut Paint,
        panel_moved: bool,
    ) -> bool {
        let now = Instant::now();
        let Some(touch) = self.notes.touch.take() else {
            return false;
        };
        let Some((panel, layout)) = self.notes_now(cx, kit, paint, now) else {
            return false;
        };
        if self.notes_scroll_release(
            cx,
            &layout,
            (touch.track.axis == Some(Axis::Vertical)).then(|| touch.track.velocity.velocity()),
            now,
        ) {
            return true;
        }
        if touch.track.axis == Some(Axis::Horizontal)
            && let Some(row) = touch.row
        {
            let velocity = touch.track.velocity.velocity();
            let x = self.notes.row_x.take().map_or(0.0, |(_, x)| x);
            let flick = velocity.abs() / cx.mm(1.0) > cx.config.edge_flick_mm_s
                && velocity.signum() == x.signum();
            if (x.abs() > note_w(cx.viewport) as f64 / 3.0 || flick)
                && let Some(r) = kit.attention.get(row)
            {
                cx.fx.push(Fx::AttentionDrop(r.window.clone()));
            }
            cx.redraw();
            return true;
        }
        if touch.track.axis == Some(Axis::Horizontal) {
            let velocity = touch.track.velocity.velocity();
            self.notes.touch = Some(touch);
            for id in self.notes.swiped(kit.notes) {
                swipe_end(cx, kit.notes, id, velocity, now);
            }
            self.notes.touch = None;
            return true;
        }
        if panel_moved {
            return false;
        }
        let start = touch.track.start;
        if let Some(i) = layout.rows.iter().position(|r| r.to_f64().contains(start)) {
            self.notes_pick(cx, kit, &layout, Pick::Row(i));
            return true;
        }
        let below = Rectangle::new(panel.loc + Point::from((0, layout.top)), panel.size);
        if !kit.notes.list.is_empty() && clear_rect(below).to_f64().contains(start) {
            cx.fx.push(Fx::NotesClear);
            return true;
        }
        if let Some((key, ..)) = layout
            .folds
            .iter()
            .find(|(_, _, rect, _)| rect.to_f64().contains(start))
        {
            self.notes
                .open_group(key.clone(), false, Instant::now(), cx.config.spring_omega);
            return true;
        }
        let Some(id) = touch.id else { return false };
        let key = layout
            .cards
            .iter()
            .find(|c| kit.notes.list[c.index].id == id)
            .and_then(|c| {
                let local = start - c.at.to_f64();
                c.layout
                    .actions
                    .iter()
                    .find(|(r, _, _)| r.to_f64().contains(local))
                    .map(|(_, k, _)| k.clone())
            });
        // A stacked group's buttons are its top card's; anywhere else, a tap opens it.
        if key.is_none()
            && let Some(group) = touch.stack
        {
            self.notes
                .open_group(group, true, Instant::now(), cx.config.spring_omega);
            return true;
        }
        cx.fx.push(Fx::NoteActivate(id, key));
        true
    }

    /// The arrows choose among the attention rows and the cards, Enter does what a tap would,
    /// Delete lets the one chosen go, Esc puts the panel in.
    pub(crate) fn notes_key(
        &mut self,
        cx: &mut Cx,
        kit: &mut PageKit,
        paint: &mut Paint,
        sym: Keysym,
        mods: ModifiersState,
    ) -> bool {
        if mods.ctrl || mods.alt || mods.logo {
            return false;
        }
        let now = Instant::now();
        let omega = cx.config.spring_omega;
        let Some((_, layout)) = self.notes_now(cx, kit, paint, now) else {
            return false;
        };
        let picks = self.notes_picks(cx, kit, &layout);
        let last = picks.len().saturating_sub(1);
        let chosen = self.notes_chosen_at(kit, &layout, &picks);
        // What was chosen went: the keys that act on it do nothing, and start over.
        let gone = self.notes.chosen.is_some() && chosen.is_none();
        if gone {
            self.notes.chosen = None;
        }
        let choose = |at: usize| Self::notes_chosen_of(kit, &layout, picks[at]);
        match sym {
            Keysym::Up | Keysym::Down if picks.is_empty() => {}
            Keysym::Up => {
                self.notes.chosen = Some(choose(chosen.map_or(0, |c| c.saturating_sub(1))))
            }
            Keysym::Down => {
                self.notes.chosen = Some(choose(chosen.map_or(0, |c| (c + 1).min(last))))
            }
            Keysym::Return | Keysym::KP_Enter if gone => {}
            Keysym::Return | Keysym::KP_Enter => {
                if let Some(&pick) = picks.get(chosen.unwrap_or(0)) {
                    self.notes_pick(cx, kit, &layout, pick);
                }
            }
            Keysym::Delete => {
                // What took its place is chosen next, as in a list one deletes down.
                if let Some(c) = chosen {
                    let next = if c + 1 < picks.len() {
                        Some(c + 1)
                    } else {
                        c.checked_sub(1)
                    };
                    self.notes.chosen = next.map(choose);
                }
                match chosen.and_then(|c| picks.get(c)) {
                    Some(&Pick::Strip(spot)) => self.strip_delete(cx, kit, spot),
                    Some(&Pick::Row(i)) => cx
                        .fx
                        .push(Fx::AttentionDrop(kit.attention[i].window.clone())),
                    Some(&Pick::Card(i)) => {
                        let w = note_w(cx.viewport) as f64 + 2.0 * LIST_PAD as f64;
                        let group = layout.cards[i]
                            .stack
                            .as_ref()
                            .filter(|s| s.stacked)
                            .map(|s| s.key.clone());
                        let id = kit.notes.list[layout.cards[i].index].id;
                        for note in kit.notes.list.iter_mut().filter(|n| {
                            n.id == id || group.as_ref().is_some_and(|g| n.group() == *g)
                        }) {
                            note.x.go(w, 0.0, now, omega);
                        }
                    }
                    None => {}
                }
            }
            Keysym::Escape => {
                self.notes.chosen = None;
                self.settle(PanelKind::Notifications, false, now, omega);
            }
            _ => return false,
        }
        let now_chosen = self
            .notes_chosen_at(kit, &layout, &picks)
            .and_then(|c| picks.get(c).copied());
        if let Some(Pick::Strip(spot)) = now_chosen {
            self.strip_show(cx, kit, spot);
        }
        if let Some(Pick::Card(i)) = now_chosen {
            let (rect, list) = (layout.card_rect(i), layout.list);
            let scroll = self.notes.scroll.value(now);
            let past = if rect.loc.y < list.loc.y {
                (rect.loc.y - list.loc.y) as f64
            } else {
                ((rect.loc.y + rect.size.h) - (list.loc.y + list.size.h)).max(0) as f64
            };
            if past != 0.0 {
                self.notes.scroll.fit(0.0, layout.scroll_max, 0.0).slide.go(
                    (scroll + past).clamp(0.0, layout.scroll_max),
                    0.0,
                    now,
                    omega,
                );
            }
        }
        cx.redraw();
        true
    }

    /// What a tap on `pick` does: an attention row goes to its window, a card does its default
    /// action, a stacked group opens.
    fn notes_pick(&mut self, cx: &mut Cx, kit: &mut PageKit, layout: &PanelLayout, pick: Pick) {
        match pick {
            Pick::Strip(spot) => self.strip_pick(cx, kit, spot),
            Pick::Row(i) => {
                cx.fx.push(Fx::GoToWindow(kit.attention[i].window.clone()));
                self.notes.chosen = None;
                self.settle(
                    PanelKind::Notifications,
                    false,
                    Instant::now(),
                    cx.config.spring_omega,
                );
            }
            Pick::Card(i) => {
                let card = &layout.cards[i];
                match card.stack.as_ref().filter(|s| s.stacked) {
                    Some(stack) => self.notes.open_group(
                        stack.key.clone(),
                        true,
                        Instant::now(),
                        cx.config.spring_omega,
                    ),
                    None => {
                        self.notes.chosen = None;
                        cx.fx
                            .push(Fx::NoteActivate(kit.notes.list[card.index].id, None));
                    }
                }
            }
        }
        cx.redraw();
    }

    /// True if the list was scrolling and glides on; otherwise it springs back within its ends.
    fn notes_scroll_release(
        &mut self,
        cx: &Cx,
        layout: &PanelLayout,
        velocity: Option<f64>,
        now: Instant,
    ) -> bool {
        let scroll = self.notes.scroll.within(0.0, layout.scroll_max);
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
    pub(crate) fn notes_scroll(
        &mut self,
        cx: &Cx,
        kit: &mut PageKit,
        paint: &mut Paint,
        pos: Point<f64, Logical>,
        dy: f64,
    ) -> bool {
        let now = Instant::now();
        let Some((_, layout)) = self.notes_now(cx, kit, paint, now) else {
            return false;
        };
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
        self.notes.row_x = None;
        if let Some((_, layout)) = self.notes_now(cx, kit, paint, now) {
            self.notes_scroll_release(cx, &layout, None, now);
        }
        for id in self.notes.swiped(kit.notes) {
            if let Some(note) = kit.notes.list.iter_mut().find(|n| n.id == id) {
                note.x.go(0.0, 0.0, now, cx.config.spring_omega);
            }
        }
        self.notes.touch = None;
    }

    /// A list scrolled past its end since it shrank comes back within it.
    pub(crate) fn notes_clamp(
        &mut self,
        cx: &Cx,
        kit: &mut PageKit,
        paint: &mut Paint,
        now: Instant,
    ) {
        if self.shown(crate::panel::PanelKind::Notifications)
            && self.notes.touch.as_ref().is_none_or(|t| t.banner)
            && let Some((_, layout)) = self.notes_now(cx, kit, paint, now)
            && self.notes.scroll.slide.target > layout.scroll_max
        {
            self.notes
                .scroll
                .slide
                .go(layout.scroll_max, 0.0, now, cx.config.spring_omega);
        }
    }
}

/// A card or the banner let go sideways goes off if far enough or flicked, else back.
pub(crate) fn swipe_end(cx: &Cx, notes: &mut Notes, id: u32, velocity: f64, now: Instant) {
    let w = if notes.banner.as_ref().is_some_and(|b| b.id == id) {
        banner_w(cx.viewport)
    } else {
        note_w(cx.viewport)
    };
    let (omega, w) = (cx.config.spring_omega, w as f64);
    let fast = velocity.abs() / cx.mm(1.0) > cx.config.edge_flick_mm_s;
    let Some(note) = notes.find_mut(id) else {
        return;
    };
    let x = note.x.value(now);
    let flick = fast && velocity.signum() == x.signum();
    let target = if x.abs() > w / 3.0 || flick {
        x.signum() * (w + 2.0 * LIST_PAD as f64)
    } else {
        0.0
    };
    note.x.go(target, velocity, now, omega);
}

/// The banner's fingers on display `here`, the one they landed on.
impl Subline {
    pub fn banner_claims(&mut self, here: &Here, event: TouchEvent) -> bool {
        self.parts(here, |p| {
            p.desk
                .shell
                .panel
                .banner_claims(&p.cx, p.notes, p.paint, event)
        })
    }

    /// The banner shows at `pos`.
    pub fn banner_covers(&mut self, here: &Here, pos: Point<f64, Logical>) -> bool {
        self.parts(here, |p| {
            banner_layout(&p.cx, p.notes, p.paint)
                .is_some_and(|(_, rect, _)| rect.to_f64().contains(pos))
        })
    }

    pub fn banner_touch(&mut self, here: &Here, t_us: u64, event: TouchEvent) {
        self.parts(here, |p| {
            p.desk
                .shell
                .panel
                .banner_touch(&mut p.cx, p.notes, p.paint, t_us, event)
        });
    }
}
