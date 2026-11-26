use std::time::Instant;

use smithay::utils::{Logical, Point, Rectangle};
use subline_gesture::{Axis, TouchEvent};
use subline_ipc::View;

use super::{
    Dock, DockDrag, DockKit, DockTouch, GAP, Item, PAD, PRESSED, TILE, Target, others_pinned,
};
use crate::theme::LONG_PRESS;
use crate::{
    motion::{Motion, Slide},
    scene::Scene,
    surfaces::{Cx, Fx},
    touch::{LongPress, TouchTrack},
};

const LIFT: f64 = 1.1;
const UNPINNING: f64 = 0.75;
/// Logical px/s at the very ends of an overflowing row while an icon is held there.
const AUTOSCROLL: f64 = 360.0;

impl Dock {
    /// The wheel over the dock: an overflowing row goes along, within its ends.
    pub fn wheel(
        &mut self,
        cx: &mut Cx,
        scene: &Scene,
        kit: &mut DockKit,
        delta: Point<f64, Logical>,
    ) {
        let Some(max) = self
            .layout(cx, scene, kit)
            .map(|l| l.max_scroll)
            .filter(|m| *m > 0.0)
        else {
            return;
        };
        let by = if delta.x != 0.0 { delta.x } else { delta.y };
        let target = (self.scroll.slide.target + by).clamp(0.0, max);
        self.scroll
            .slide
            .aim(target, Instant::now(), cx.config.spring_omega);
        cx.redraw();
    }

    /// The right button on an icon opens its menu, as holding it does; elsewhere it closes one.
    pub fn secondary(
        &mut self,
        cx: &mut Cx,
        scene: &Scene,
        kit: &mut DockKit,
        pos: Point<f64, Logical>,
    ) {
        self.menu = match self.item_at(cx, scene, kit, pos) {
            Some(Some((_, item))) if self.menu.as_ref() != Some(&item.key) => Some(item.key),
            _ => None,
        };
        cx.redraw();
    }

    /// While a lifted icon is held near an end of an overflowing row, the row scrolls under it,
    /// faster the closer it is.
    pub(super) fn autoscroll(
        &mut self,
        cx: &mut Cx,
        scene: &Scene,
        kit: &mut DockKit,
        now: Instant,
    ) {
        let Some(DockTouch {
            track: TouchTrack { last, .. },
            target: Target::Drag(drag),
            ..
        }) = &self.touch
        else {
            return;
        };
        let (pos, scrolled_at) = (*last, drag.scrolled_at);
        let Some(layout) = self.layout(cx, scene, kit) else {
            return;
        };
        let edge = TILE as f64;
        let clip = layout.clip.to_f64();
        let depth = if pos.x < clip.loc.x + edge {
            -(clip.loc.x + edge - pos.x) / edge
        } else if pos.x > clip.loc.x + clip.size.w - edge {
            (pos.x - (clip.loc.x + clip.size.w - edge)) / edge
        } else {
            0.0
        }
        .clamp(-1.0, 1.0);
        let from = self.scroll.value(now);
        let room = if depth < 0.0 {
            from > 0.0
        } else {
            depth > 0.0 && from < layout.max_scroll
        };
        let at = room.then_some(now);
        if room {
            let dt = scrolled_at.map_or(0.0, |t| now.duration_since(t).as_secs_f64().min(0.05));
            self.scroll.slide =
                Slide::at((from + depth * AUTOSCROLL * dt).clamp(0.0, layout.max_scroll));
        }
        if let Some(Target::Drag(drag)) = self.touch.as_mut().map(|t| &mut t.target) {
            drag.scrolled_at = at;
        }
        if room {
            self.drag_to(cx, scene, kit, pos);
        }
    }

    fn press(&mut self, cx: &mut Cx, key: Option<String>, size: f64) {
        let (now, omega) = (Instant::now(), cx.config.spring_omega);
        if let Some(key) = key
            && self.press.as_ref().is_none_or(|(k, _)| *k != key)
        {
            self.press = Some((key, Slide::at(1.0)));
        }
        if let Some((_, slide)) = &mut self.press {
            slide.go(size, 0.0, now, omega);
        }
        cx.redraw();
    }

    /// Touches that start on the dock are the dock's, and so is every touch while its menu is
    /// open; any other touch closes a dock shown over the cell view and goes on to the app.
    pub fn claims(
        &mut self,
        cx: &mut Cx,
        scene: &Scene,
        kit: &mut DockKit,
        event: TouchEvent,
    ) -> bool {
        match event {
            TouchEvent::Down { slot, x, y } => {
                let pos = cx.at(x, y);
                if self.touch.is_some() {
                    return false;
                }
                let track = TouchTrack::new(slot, pos, cx.config.velocity_window_us);
                let now = Instant::now();
                let from = self.scroll.value(now);
                if self.menu.is_some()
                    && let Some(layout) = self.layout(cx, scene, kit)
                {
                    let target = match self.menu(cx, &layout) {
                        Some((panel, _, rows)) if panel.to_f64().contains(pos) => Target::Menu(
                            rows.into_iter()
                                .find(|(r, _)| r.to_f64().contains(pos))
                                .map(|(_, c)| c),
                        ),
                        _ => {
                            self.menu = None;
                            Target::Menu(None)
                        }
                    };
                    self.touch = Some(DockTouch {
                        track,
                        from,
                        target,
                    });
                    cx.redraw();
                    return true;
                }
                self.menu = None;
                let Some(hit) = self.item_at(cx, scene, kit, pos) else {
                    if scene.dock && scene.view == View::Cell {
                        cx.fx.push(Fx::DockShown(false));
                    }
                    return false;
                };
                let gliding = cx.mm(10.0);
                let (from, gliding) = self.scroll.grab(now, gliding);
                let target = match hit {
                    Some((_, item)) if !gliding => {
                        self.press(cx, Some(item.key.clone()), PRESSED);
                        let press = LongPress::arm(
                            cx.loop_handle,
                            LONG_PRESS,
                            cx.output.clone(),
                            |state, press, output| state.dock_held(&output, press),
                        );
                        Target::App {
                            key: item.key,
                            press,
                            held: false,
                        }
                    }
                    _ => Target::Backdrop,
                };
                self.touch = Some(DockTouch {
                    track,
                    from,
                    target,
                });
                true
            }
            TouchEvent::Motion { slot, .. } | TouchEvent::Up { slot } => {
                self.touch.as_ref().is_some_and(|t| t.track.slot == slot)
            }
            TouchEvent::Frame | TouchEvent::Cancel => self.touch.is_some(),
        }
    }

    pub fn touch(
        &mut self,
        cx: &mut Cx,
        scene: &Scene,
        kit: &mut DockKit,
        t_us: u64,
        event: TouchEvent,
    ) {
        match event {
            TouchEvent::Motion { x, y, .. } => {
                let pos = cx.at(x, y);
                let threshold = cx.mm(cx.config.move_threshold_mm);
                match &mut self.touch {
                    Some(
                        touch @ DockTouch {
                            target: Target::Drag(_),
                            ..
                        },
                    ) => {
                        touch.track.last = pos;
                        self.drag_to(cx, scene, kit, pos);
                        return;
                    }
                    Some(DockTouch {
                        target:
                            Target::App {
                                key, held: true, ..
                            },
                        track,
                        ..
                    }) => {
                        track.last = pos;
                        if track.past(threshold) {
                            let (key, start) = (key.clone(), track.start);
                            self.lift(cx, scene, kit, &key, start, pos);
                            return;
                        }
                    }
                    _ => {}
                }
                let Some(max) = self.layout(cx, scene, kit).map(|l| l.max_scroll) else {
                    return;
                };
                let give = cx.viewport.size.w as f64 * crate::theme::DOCK_GIVE;
                let Some(touch) = &mut self.touch else { return };
                touch.track.last = pos;
                let d = touch.track.moved();
                let mut released = false;
                let held = matches!(touch.target, Target::App { held: true, .. });
                if !held && let Some(axis) = touch.track.lock_axis(threshold, Axis::Horizontal) {
                    released = matches!(touch.target, Target::App { .. });
                    if axis == Axis::Horizontal
                        && max > 0.0
                        && !matches!(touch.target, Target::Menu(_))
                    {
                        self.scroll.slide.hold(touch.from);
                    }
                }
                let (axis, from) = (touch.track.axis, touch.from);
                if axis == Some(Axis::Horizontal) && self.scroll.slide.is_held() {
                    let raw = from - d.x;
                    touch.track.velocity.push(t_us, raw);
                    self.scroll.fit(0.0, max, give).drag(raw);
                    cx.redraw();
                }
                if released {
                    self.press(cx, None, 1.0);
                }
                let menu = matches!(
                    self.touch.as_ref().map(|t| &t.target),
                    Some(Target::Menu(_))
                );
                if axis == Some(Axis::Vertical) && !menu && d.y > 2.0 * threshold {
                    self.touch = None;
                    if scene.view == View::Cell {
                        cx.fx.push(Fx::DockShown(false));
                    }
                }
            }
            TouchEvent::Up { .. } => {
                let Some(touch) = self.touch.take() else {
                    return;
                };
                if self.scroll.slide.is_held() {
                    self.scroll_release(cx, scene, kit, touch.track.velocity.velocity());
                }
                match touch.target {
                    Target::App {
                        key, held: false, ..
                    } if touch.track.axis.is_none() => {
                        self.press(cx, None, 1.0);
                        self.activate(cx, scene, kit, &key);
                    }
                    Target::App { .. } => self.press(cx, None, 1.0),
                    Target::Menu(Some(choice)) if touch.track.axis.is_none() => {
                        self.choose(cx, scene, kit, choice)
                    }
                    Target::Drag(drag) => self.drop(cx, scene, kit, *drag, touch.track.last, true),
                    _ => {}
                }
                cx.redraw();
            }
            TouchEvent::Cancel => {
                if let Some(touch) = self.touch.take() {
                    if let Target::Drag(drag) = touch.target {
                        self.drop(cx, scene, kit, *drag, touch.track.last, false);
                        return;
                    }
                    if self.scroll.slide.is_held() {
                        self.scroll_release(cx, scene, kit, 0.0);
                    }
                    self.press(cx, None, 1.0);
                }
            }
            _ => {}
        }
    }

    /// The held app comes out of the row under the finger; its menu closes.
    fn lift(
        &mut self,
        cx: &mut Cx,
        scene: &Scene,
        kit: &mut DockKit,
        key: &str,
        start: Point<f64, Logical>,
        pos: Point<f64, Logical>,
    ) {
        let Some(layout) = self.layout(cx, scene, kit) else {
            return;
        };
        let Some((tile, item)) = layout.tiles.iter().find(|(_, i)| i.key == key).cloned() else {
            return;
        };
        if item.drawer.is_some() {
            return;
        }
        let (pinned, entry, from) = others_pinned(kit, &item);
        let now = Instant::now();
        self.scroll.slide = Slide::at(self.scroll.value(now).clamp(0.0, layout.max_scroll));
        self.menu = None;
        let drag = DockDrag {
            entry: entry.unwrap_or_else(|| item.key.clone()),
            item,
            pinned,
            from,
            slot: from,
            grab: tile.loc.to_f64() - start,
            origin: (layout.backdrop.loc.x + PAD) as f64,
            unpinning: Slide::at(0.0),
            scrolled_at: None,
            keep: false,
        };
        let Some(touch) = &mut self.touch else { return };
        touch.target = Target::Drag(Box::new(drag));
        touch.track.last = pos;
        self.placed.remove(key);
        self.press(cx, Some(key.to_owned()), LIFT);
        self.drag_to(cx, scene, kit, pos);
    }

    /// Home's app `app` held and moved comes here as if lifted from the row, the finger's
    /// `track` with it, `grab` from the finger to its corner: let go among the pinned apps it is
    /// pinned there. False when there is no dock to take it.
    pub(super) fn adopt(
        &mut self,
        cx: &mut Cx,
        scene: &Scene,
        kit: &mut DockKit,
        track: TouchTrack,
        app: usize,
        grab: Point<f64, Logical>,
    ) -> bool {
        let Some(key) = kit.home.app(app).map(|a| a.id.clone()) else {
            return false;
        };
        let item = Item {
            key: key.clone(),
            app: Some(app),
            windows: Vec::new(),
            pinned: false,
            focused: false,
            drawer: None,
        };
        let (pinned, entry, from) = others_pinned(kit, &item);
        let drag = DockDrag {
            entry: entry.unwrap_or_else(|| key.clone()),
            item,
            slot: Some(from.unwrap_or(pinned.len())),
            pinned,
            from,
            grab,
            origin: 0.0,
            unpinning: Slide::at(0.0),
            scrolled_at: None,
            keep: true,
        };
        let now = Instant::now();
        let pos = track.last;
        self.menu = None;
        self.touch = Some(DockTouch {
            track,
            from: self.scroll.value(now),
            target: Target::Drag(Box::new(drag)),
        });
        // The row's start with the app in it, as it is wherever it lands.
        let Some(layout) = self.layout_now(cx, scene, kit) else {
            self.touch = None;
            return false;
        };
        if let Some(Target::Drag(drag)) = self.touch.as_mut().map(|t| &mut t.target) {
            drag.origin = (layout.backdrop.loc.x + PAD) as f64;
            drag.slot = drag.from;
        }
        self.press(cx, Some(key), LIFT);
        self.drag_to(cx, scene, kit, pos);
        true
    }

    /// Where the lifted icon would land: among the pinned apps by its center, or unpinned once it
    /// is past them or lifted clear of the dock. Over the overview, held over a tile or a cell it would
    /// open its app there instead.
    fn drag_to(&mut self, cx: &mut Cx, scene: &Scene, kit: &mut DockKit, pos: Point<f64, Logical>) {
        let (now, omega) = (Instant::now(), cx.config.spring_omega);
        let Some(layout) = self.layout(cx, scene, kit) else {
            return;
        };
        let scroll = self.scroll.value(now);
        let Some(Target::Drag(drag)) = self.touch.as_ref().map(|t| &t.target) else {
            return;
        };
        let corner = pos + drag.grab;
        let out = corner.y < (layout.backdrop.loc.y - TILE) as f64;
        let launchable = drag.item.app.is_some();
        let open = if out && launchable && scene.view == View::Overview {
            scene.tile_target(pos, None, || None)
        } else {
            None
        };
        let was_open = kit.target.as_ref().map(|t| t.landing.clone());
        let opening = open.is_some();
        if was_open != open.as_ref().map(|t| t.landing.clone()) && (opening || was_open.is_some()) {
            cx.fx.push(Fx::Cue(crate::feedback::Cue::Tick));
        }
        *kit.target = open;
        let Some(Target::Drag(drag)) = self.touch.as_mut().map(|t| &mut t.target) else {
            return;
        };
        let k = ((corner.x - drag.origin + scroll) / (TILE + GAP) as f64)
            .round()
            .max(0.0) as usize;
        let slot = (!out && k <= drag.pinned.len())
            .then_some(k)
            .or(if drag.keep { drag.from } else { None });
        let (was, unpinning) = (
            drag.from.is_some() && drag.slot.is_none(),
            drag.from.is_some() && slot.is_none() && !opening,
        );
        drag.slot = slot;
        if was != unpinning {
            drag.unpinning
                .go(if unpinning { 1.0 } else { 0.0 }, 0.0, now, omega);
            let key = drag.item.key.clone();
            self.press(cx, Some(key), if unpinning { UNPINNING } else { LIFT });
            cx.fx.push(Fx::Cue(crate::feedback::Cue::Tick));
        }
        cx.redraw();
    }

    /// The lifted icon springs from under the finger into its place, or shrinks away where it was
    /// let go if it left the dock. Cancelled, it goes back where it was.
    fn drop(
        &mut self,
        cx: &mut Cx,
        scene: &Scene,
        kit: &mut DockKit,
        drag: DockDrag,
        pos: Point<f64, Logical>,
        commit: bool,
    ) {
        let (now, omega) = (Instant::now(), cx.config.spring_omega);
        let open = kit.target.take().filter(|_| commit).zip(drag.item.app);
        let slot = if commit && open.is_none() {
            drag.slot
        } else {
            drag.from
        };
        if slot != drag.from {
            self.pin(cx, kit, drag.outcome(slot));
        }
        if let Some((target, app)) = open {
            tracing::info!(app = drag.item.key, landing = ?target.landing, "dock open at");
            let mut size = Slide::at(self.size(&drag.item.key, now));
            size.go(0.5, 0.0, now, omega);
            let center = pos + drag.grab + Point::from((TILE as f64 / 2.0, TILE as f64 / 2.0));
            self.ghost = Some((drag.item, center, size));
            self.press = None;
            let middle = target.preview.loc + target.preview.size.downscale(2.0).to_point();
            cx.fx.push(Fx::OpenAt(
                app,
                target.landing,
                Rectangle::new(middle.to_i32_round(), (1, 1).into()),
            ));
            cx.redraw();
            return;
        }
        self.track(cx, scene, kit, now);
        let Some(layout) = self.layout(cx, scene, kit) else {
            self.press = None;
            return;
        };
        let corner = pos + drag.grab;
        let key = drag.item.key.clone();
        match layout.tiles.iter().find(|(_, i)| i.key == key) {
            Some((tile, _)) => {
                let mut x = Motion::Drag {
                    offset: corner.x - tile.loc.x as f64,
                };
                let mut y = Motion::Drag {
                    offset: corner.y - tile.loc.y as f64,
                };
                x.release(0.0, now, omega);
                y.release(0.0, now, omega);
                self.shifts.insert(key.clone(), (x, y));
                self.press(cx, Some(key), 1.0);
            }
            None => {
                let mut size = Slide::at(self.size(&key, now));
                size.go(0.5, 0.0, now, omega);
                let center = corner + Point::from((TILE as f64 / 2.0, TILE as f64 / 2.0));
                self.ghost = Some((drag.item, center, size));
                self.press = None;
            }
        }
        cx.redraw();
    }

    fn scroll_release(&mut self, cx: &mut Cx, scene: &Scene, kit: &mut DockKit, velocity: f64) {
        let Some(max) = self.layout(cx, scene, kit).map(|l| l.max_scroll) else {
            return;
        };
        let give = self.scroll.give;
        self.scroll
            .fit(0.0, max, give)
            .release(velocity, Instant::now(), cx.config);
        cx.redraw();
    }

    /// A press held long enough opens the app's menu.
    pub fn held(&mut self, cx: &mut Cx, press: LongPress) {
        let Some(DockTouch {
            target:
                Target::App {
                    key,
                    press: since,
                    held,
                },
            track: TouchTrack { axis: None, .. },
            ..
        }) = &mut self.touch
        else {
            return;
        };
        if *since != press {
            return;
        }
        *held = true;
        self.menu = Some(key.clone());
        cx.fx.push(Fx::Cue(crate::feedback::Cue::Tick));
        cx.redraw();
    }
}
