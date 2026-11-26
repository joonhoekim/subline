//! A finger, the wheel and keys on the tray tab: a tap acts, a hold opens the menu, a pull to
//! the right goes back a step, a long menu scrolls.

use smithay::{
    input::keyboard::{Keysym, ModifiersState},
    utils::{Logical, Point, Rectangle},
};
use subline_gesture::projected;

use super::*;
use crate::panel::PageInput;
use crate::providers::Providers;
use crate::theme::{GIVE, LONG_PRESS, PANEL_GIVE};

impl Panel {
    pub(super) fn tray_open_menu(
        &mut self,
        providers: &Providers,
        key: &str,
        now: Instant,
        omega: f64,
    ) {
        self.tray.menu = Some((key.to_owned(), Vec::new()));
        self.tray.go(1, None, now, omega);
        providers.tray_command(TrayCommand::OpenMenu(key.to_owned()));
    }

    fn tray_back(&mut self, velocity: Option<f64>, now: Instant, omega: f64) {
        let level = self.tray.level();
        if level > 0 {
            self.tray.go(level - 1, velocity, now, omega);
        }
    }

    fn tray_close(&mut self, cx: &mut Cx) {
        self.tray.away = true;
        self.settle(
            PanelKind::Notifications,
            false,
            Instant::now(),
            cx.config.spring_omega,
        );
    }

    fn tray_tap(&mut self, cx: &mut Cx, kit: &mut PageKit, hit: Hit, pos: Point<f64, Logical>) {
        let (now, omega) = (Instant::now(), cx.config.spring_omega);
        let tray = kit.providers.tray.clone();
        match hit {
            Hit::Item(key) => {
                let Some(item) = tray.item(&key) else { return };
                if item.item_is_menu && item.menu.is_some() {
                    self.tray_open_menu(kit.providers, &key, now, omega);
                } else {
                    kit.providers.tray_command(TrayCommand::Activate {
                        key,
                        x: pos.x.round() as i32,
                        y: pos.y.round() as i32,
                    });
                    self.tray_close(cx);
                }
            }
            Hit::Back => self.tray_back(None, now, omega),
            Hit::Row(id) => {
                let level = self.tray.level();
                let Some(row) = self
                    .tray
                    .node(&tray, level)
                    .and_then(|n| n.children.iter().find(|c| c.id == id))
                else {
                    return;
                };
                if !row.enabled {
                    return;
                }
                let Some((key, path)) = &mut self.tray.menu else {
                    return;
                };
                let key = key.clone();
                if row.submenu {
                    path.truncate(level - 1);
                    path.push(id);
                    self.tray.go(level + 1, None, now, omega);
                    kit.providers
                        .tray_command(TrayCommand::AboutToShow { key, id });
                } else {
                    kit.providers.tray_command(TrayCommand::Clicked { key, id });
                    self.tray_close(cx);
                }
            }
        }
        cx.redraw();
    }

    /// True while it keeps the finger: a menu pulled back or scrolled, an item held, a tap.
    pub(crate) fn tray_input(
        &mut self,
        cx: &mut Cx,
        kit: &mut PageKit,
        paint: &mut Paint,
        input: PageInput,
    ) -> bool {
        let Some(rect) = self.tray_rect(cx, kit, paint) else {
            return false;
        };
        match input {
            PageInput::Down { slot, pos } => {
                self.tray_down(cx, kit, rect, slot, pos);
                true
            }
            PageInput::Motion {
                t_us,
                pos,
                panel_moved,
            } => self.tray_motion(cx, kit, rect, t_us, pos, panel_moved),
            PageInput::Up { start, panel_moved } => self.tray_up(cx, kit, rect, start, panel_moved),
            PageInput::Cancel => {
                let (now, omega) = (Instant::now(), cx.config.spring_omega);
                self.tray.touch = None;
                self.tray.hold = None;
                self.tray.scroll.settle(now, omega);
                self.tray_rest(now, omega);
                true
            }
            PageInput::Scroll { pos, delta } => self.tray_wheel(cx, kit, rect, pos, delta),
            PageInput::Key { sym, mods } => self.tray_key(cx, sym, mods),
            PageInput::KeyUp { .. } => false,
            PageInput::Secondary { pos } => self.tray_secondary(cx, kit, rect, pos),
        }
    }

    /// The right button on an item does what holding it does: its menu slides in, or the app is
    /// asked for its own.
    fn tray_secondary(
        &mut self,
        cx: &mut Cx,
        kit: &mut PageKit,
        rect: Rectangle<i32, Logical>,
        pos: Point<f64, Logical>,
    ) -> bool {
        let (now, omega) = (Instant::now(), cx.config.spring_omega);
        let tray = kit.providers.tray.clone();
        let Some(Hit::Item(key)) = self.tray_hit(&tray, rect, pos, now) else {
            return false;
        };
        let Some(item) = tray.item(&key) else {
            return false;
        };
        if item.menu.is_some() {
            self.tray_open_menu(kit.providers, &key, now, omega);
        } else {
            kit.providers.tray_command(TrayCommand::ContextMenu {
                key,
                x: pos.x.round() as i32,
                y: pos.y.round() as i32,
            });
            self.settle(PanelKind::Notifications, false, now, omega);
        }
        cx.redraw();
        true
    }

    /// A step held by a finger that let go without pulling goes to the nearer step.
    fn tray_rest(&mut self, now: Instant, omega: f64) {
        if self.tray.depth.is_held() {
            let level = self.tray.depth.value(now).round();
            self.tray.depth.go(level, 0.0, now, omega);
        }
    }

    /// A slide or a glide stops under the finger, and it taps nothing; an item starts its hold.
    fn tray_down(
        &mut self,
        cx: &mut Cx,
        kit: &mut PageKit,
        rect: Rectangle<i32, Logical>,
        slot: u32,
        pos: Point<f64, Logical>,
    ) {
        let now = Instant::now();
        let tray = kit.providers.tray.clone();
        let sliding = self.tray.depth.motion.is_moving();
        let depth = self.tray.depth.value(now);
        if sliding {
            self.tray.depth.hold(depth);
        }
        let max = self.tray_scroll_max(&tray, rect);
        let (from, gliding) = self
            .tray
            .scroll
            .fit(0.0, max, rect.size.h as f64 * GIVE)
            .grab(now, cx.mm(10.0));
        let caught = sliding || gliding;
        let hit = if caught {
            None
        } else {
            self.tray_hit(&tray, rect, pos, now)
        };
        if let Some(Hit::Item(key)) = &hit
            && tray
                .item(key)
                .is_some_and(|i| i.menu.is_some() || !i.item_is_menu)
        {
            let press = LongPress::arm(
                cx.loop_handle,
                LONG_PRESS,
                cx.output.clone(),
                |state, press, output: Output| state.tray_held(&output, press),
            );
            self.tray.hold = Some(Hold {
                key: key.clone(),
                pos,
                press,
                fired: false,
            });
        }
        self.tray.touch = Some(TrayTouch {
            track: TouchTrack::new(slot, pos, cx.config.velocity_window_us),
            hit,
            way: None,
            depth,
            from,
            caught,
        });
    }

    /// Past the threshold the finger picks its way: right in a menu goes back, up and down a
    /// long menu scrolls, anything else is the panel's.
    fn tray_motion(
        &mut self,
        cx: &mut Cx,
        kit: &mut PageKit,
        rect: Rectangle<i32, Logical>,
        t_us: u64,
        pos: Point<f64, Logical>,
        panel_moved: bool,
    ) -> bool {
        let threshold = cx.mm(cx.config.move_threshold_mm);
        let level = self.tray.level();
        let max = self.tray_scroll_max(&kit.providers.tray, rect);
        let fired = self.tray.hold.as_ref().is_some_and(|h| h.fired);
        let Some(touch) = &mut self.tray.touch else {
            return false;
        };
        touch.track.last = pos;
        let d = touch.track.moved();
        if touch.way.is_none() && !panel_moved && d.x.hypot(d.y) > threshold {
            if !fired {
                self.tray.hold = None;
            }
            let at_end = touch.from >= max - 0.5;
            touch.way = Some(Way::of(d, level > 0, max > 0.0, at_end));
        }
        if fired {
            return true;
        }
        match touch.way {
            Some(Way::Back) => {
                let raw = touch.depth - d.x / rect.size.w.max(1) as f64;
                touch.track.velocity.push(t_us, raw);
                let top = level as f64;
                self.tray
                    .depth
                    .hold(crate::motion::banded(raw, top - 1.0, top, PANEL_GIVE));
            }
            Some(Way::Scroll) => {
                let raw = touch.from - d.y;
                touch.track.velocity.push(t_us, raw);
                self.tray
                    .scroll
                    .fit(0.0, max, rect.size.h as f64 * GIVE)
                    .drag(raw);
            }
            Some(Way::Panel) | None => return false,
        }
        cx.redraw();
        true
    }

    /// A pull back goes a step out if it was pulled or thrown far enough; a scroll glides on; a
    /// tap acts.
    fn tray_up(
        &mut self,
        cx: &mut Cx,
        kit: &mut PageKit,
        rect: Rectangle<i32, Logical>,
        start: Point<f64, Logical>,
        panel_moved: bool,
    ) -> bool {
        let (now, omega) = (Instant::now(), cx.config.spring_omega);
        let touch = self.tray.touch.take();
        let hold = self.tray.hold.take();
        if hold.is_some_and(|h| h.fired) {
            return true;
        }
        let Some(touch) = touch else { return false };
        let max = self.tray_scroll_max(&kit.providers.tray, rect);
        match touch.way {
            Some(Way::Back) => {
                let velocity = touch.track.velocity.velocity();
                let top = self.tray.level() as f64;
                let into = projected(
                    self.tray.depth.value(now),
                    velocity,
                    cx.config.projection_decel_s,
                ) - (top - 1.0);
                if into > BACK_PAST {
                    self.tray.depth.go(top, velocity, now, omega);
                } else {
                    self.tray_back(Some(velocity), now, omega);
                }
                cx.redraw();
                return true;
            }
            Some(Way::Scroll) => {
                let scroll = &mut self.tray.scroll;
                scroll.fit(0.0, max, scroll.give);
                scroll.release(touch.track.velocity.velocity(), now, cx.config);
                cx.redraw();
                return true;
            }
            _ => {}
        }
        let give = self.tray.scroll.give;
        self.tray.scroll.fit(0.0, max, give).settle(now, omega);
        self.tray_rest(now, omega);
        if touch.caught {
            return true;
        }
        if panel_moved || touch.way.is_some() {
            return false;
        }
        let Some(hit) = touch.hit else { return true };
        self.tray_tap(cx, kit, hit, start);
        true
    }

    /// Over an item the wheel is the app's; over a long menu it scrolls it.
    fn tray_wheel(
        &mut self,
        cx: &mut Cx,
        kit: &mut PageKit,
        rect: Rectangle<i32, Logical>,
        pos: Point<f64, Logical>,
        delta: Point<f64, Logical>,
    ) -> bool {
        let (now, omega) = (Instant::now(), cx.config.spring_omega);
        let tray = kit.providers.tray.clone();
        if self.tray.level() == 0 {
            let Some(Hit::Item(key)) = self.tray_hit(&tray, rect, pos, now) else {
                return false;
            };
            let horizontal = delta.x.abs() > delta.y.abs();
            let delta = if horizontal { delta.x } else { delta.y }.round() as i32;
            if delta != 0 {
                kit.providers.tray_command(TrayCommand::Scroll {
                    key,
                    delta,
                    horizontal,
                });
            }
            return false;
        }
        let max = self.tray_scroll_max(&tray, rect);
        if self.tray.touch.is_some() || delta.y == 0.0 || max <= 0.0 {
            return false;
        }
        let slide = &mut self.tray.scroll.slide;
        let target = (slide.target + delta.y).clamp(0.0, max);
        slide.aim(target, now, omega);
        true
    }

    /// Esc goes back a step.
    fn tray_key(&mut self, cx: &mut Cx, sym: Keysym, mods: ModifiersState) -> bool {
        if sym != Keysym::Escape || mods.ctrl || mods.alt || mods.logo || self.tray.level() == 0 {
            return false;
        }
        self.tray_back(None, Instant::now(), cx.config.spring_omega);
        cx.redraw();
        true
    }
}
