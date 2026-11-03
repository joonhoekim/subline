use std::time::Instant;

use smithay::{
    input::keyboard::{Keysym, ModifiersState},
    utils::{Logical, Point},
};

use super::items::{Act, Item, Slider};
use super::model::{CcTouch, Hit, Hold, Way};
use super::tiles::Tap;
use super::view::CcLayout;
use super::*;
use crate::theme::{GIVE, LONG_PRESS};
use crate::{
    panel::PageKit,
    providers::MediaCommand,
    surfaces::{Cx, Fx},
    text::Paint,
    touch::{LongPress, TouchTrack},
};

/// Let go below this much of the way in, a detail goes back to the tiles.
const BACK_PAST: f64 = 2.0 / 3.0;

impl crate::panel::Panel {
    fn cc_now(&mut self, cx: &Cx, kit: &mut PageKit, paint: &mut Paint) -> Option<CcLayout> {
        let panel = self.page_rect(crate::panel::PageId::ControlCenter, cx, kit, paint)?;
        Some(self.cc_layout(cx, kit.providers, panel.loc, panel.size.w))
    }

    /// The layout of the control center shown here, for IPC.
    pub(super) fn cc_layout_now(&mut self, cx: &Cx, kit: &mut PageKit, paint: &mut Paint) -> Option<CcLayout> {
        self.cc_now(cx, kit, paint)
    }

    fn slider_value(layout: &CcLayout, slider: Slider, x: f64) -> Option<f64> {
        let (_, _, track) = layout.bodies.first()?.sliders.iter().find(|(s, _, _)| *s == slider)?;
        Some(((x - track.loc.x as f64) / track.size.w as f64).clamp(0.0, 1.0))
    }

    fn cc_hold(&mut self, cx: &Cx, hit: Hit) {
        let press = LongPress::arm(cx.loop_handle, LONG_PRESS, cx.output.clone(), |state, press, output| state.cc_held(&output, press));
        self.cc.hold = Some(Hold { hit, press, fired: false });
    }

    /// A slider takes the finger at once, where it landed; a power item to hold or a tile with a
    /// detail starts its long press; a glide stops under it.
    pub(crate) fn cc_down(&mut self, cx: &mut Cx, kit: &mut PageKit, paint: &mut Paint, slot: u32, pos: Point<f64, Logical>) {
        let now = Instant::now();
        let Some(layout) = self.cc_now(cx, kit, paint) else { return };
        let body = self.cc.body();
        let (from, gliding) = self.cc.scroll[body].grab(now, cx.mm(10.0));
        let sliding = self.cc.depth.is_moving() && self.cc.detail.is_some();
        let depth = self.cc.depth.value(now).clamp(0.0, 1.0);
        if sliding {
            self.cc.depth.hold(depth);
        }
        let caught = gliding || sliding;
        let hit = if caught { None } else { layout.hit(pos) };
        let row = match hit {
            Some(Hit::Row(i)) => layout.bodies.get(1).and_then(|b| b.rows.get(i)).map(|(_, r)| r.key.clone()),
            _ => None,
        };
        self.cc.touch = Some(CcTouch { track: TouchTrack::new(slot, pos, cx.config.velocity_window_us), from, depth, way: None, row, caught });
        match hit {
            Some(Hit::Slider(slider)) => {
                if let Some(v) = Self::slider_value(&layout, slider, pos.x) {
                    self.cc_slide(cx, kit, slider, v);
                }
            }
            Some(hit @ Hit::Item(item)) if item.held() => self.cc_hold(cx, hit),
            Some(hit @ Hit::Tile(tile)) if tile.row().detail.is_some() || tile.row().menu.is_some() && super::view::icons_layout(cx.settings) => self.cc_hold(cx, hit),
            _ => {}
        }
    }

    /// True while the page has the finger (and so the panel stays put): a slider, a power item
    /// held, a scroll, a detail pulled back.
    pub(crate) fn cc_motion(&mut self, cx: &mut Cx, kit: &mut PageKit, paint: &mut Paint, t_us: u64, pos: Point<f64, Logical>, panel_moved: bool) -> bool {
        if let Some((slider, _)) = self.cc.slider {
            if let Some(v) = self.cc_now(cx, kit, paint).and_then(|l| Self::slider_value(&l, slider, pos.x)) {
                self.cc_slide(cx, kit, slider, v);
            }
            return true;
        }
        if self.cc.hold.is_some_and(|h| matches!(h.hit, Hit::Item(_))) {
            return true;
        }
        let Some(layout) = self.cc_now(cx, kit, paint) else { return false };
        let threshold = cx.mm(cx.config.move_threshold_mm);
        let body = self.cc.body();
        let in_detail = body == 1;
        let Some(touch) = &mut self.cc.touch else { return false };
        touch.track.last = pos;
        let d = touch.track.moved();
        if touch.way.is_none() && !panel_moved && d.x.hypot(d.y) > threshold {
            if self.cc.hold.is_some_and(|h| !h.fired) {
                self.cc.hold = None;
            }
            let at_end = touch.from >= layout.scroll_max[body] - 0.5;
            touch.way = Some(if in_detail && d.x > 0.0 && d.x.abs() > d.y.abs() {
                Way::Back
            } else if d.y.abs() >= d.x.abs() && layout.scroll_max[body] > 0.0 && layout.clip.to_f64().contains(touch.track.start) && !(d.y < 0.0 && at_end) {
                Way::Scroll
            } else {
                Way::Panel
            });
        }
        let width = layout.clip.size.w.max(1) as f64;
        match touch.way {
            Some(Way::Back) => {
                let raw = touch.depth - d.x / width;
                touch.track.velocity.push(t_us, raw);
                self.cc.depth.pull_within(raw, crate::theme::PANEL_GIVE);
            }
            Some(Way::Scroll) => {
                let raw = touch.from - d.y;
                touch.track.velocity.push(t_us, raw);
                self.cc.scroll[body].fit(0.0, layout.scroll_max[body], layout.clip.size.h as f64 * GIVE).drag(raw);
            }
            Some(Way::Panel) | None => return false,
        }
        cx.redraw();
        true
    }

    pub(crate) fn cc_up(&mut self, cx: &mut Cx, kit: &mut PageKit, paint: &mut Paint, start: Point<f64, Logical>, tap: bool) -> bool {
        let (now, omega) = (Instant::now(), cx.config.spring_omega);
        if let Some((slider, _)) = self.cc.slider.take() {
            if slider.row().feedback {
                cx.fx.push(Fx::Cue(crate::feedback::Cue::VolumeChange));
            }
            return true;
        }
        let touch = self.cc.touch.take();
        let held = self.cc.hold.take();
        if held.is_some_and(|h| h.fired || matches!(h.hit, Hit::Item(_))) {
            return true;
        }
        let Some(layout) = self.cc_now(cx, kit, paint) else { return false };
        let body = self.cc.body();
        if let Some(touch) = &touch {
            match touch.way {
                Some(Way::Back) => {
                    let velocity = touch.track.velocity.velocity();
                    let stay = self.cc.depth.opens(now, velocity, cx.config.projection_decel_s, BACK_PAST);
                    if stay {
                        self.cc.depth.go(true, velocity, now, omega);
                    } else {
                        self.cc.back(Some(velocity), now, omega);
                    }
                    cx.redraw();
                    return true;
                }
                Some(Way::Scroll) => {
                    let scroll = &mut self.cc.scroll[body];
                    scroll.fit(0.0, layout.scroll_max[body], scroll.give);
                    scroll.release(touch.track.velocity.velocity(), now, cx.config);
                    cx.redraw();
                    return true;
                }
                _ => {
                    let scroll = &mut self.cc.scroll[body];
                    scroll.fit(0.0, layout.scroll_max[body], scroll.give);
                    scroll.settle(now, omega);
                    if self.cc.depth.is_held() {
                        let back = self.cc.depth.value(now) < 0.5;
                        self.cc.depth.aim(!back, now, omega);
                    }
                }
            }
            if touch.caught {
                return true;
            }
        }
        if !tap {
            return false;
        }
        let Some(hit) = layout.hit(start) else { return true };
        match hit {
            Hit::Button(button) => (button.row().tap)(self, cx),
            Hit::Tile(tile) => self.cc_tile_tap(cx, kit, tile),
            Hit::Expand(tile) => {
                if let Some(menu) = tile.row().menu {
                    let reveal = &mut self.cc.expand[menu as usize];
                    let open = reveal.target() <= 0.5;
                    reveal.aim(open, now, omega);
                }
            }
            Hit::Menu(menu) => (menu.row().tap)(cx),
            Hit::Item(item) => match item.row().act {
                Act::Now(event) => {
                    self.cc.power_menu = false;
                    self.cc_close(cx);
                    cx.fx.push(Fx::Power(event));
                }
                Act::Close => self.cc.power_menu = false,
                Act::Held(_) => {}
            },
            Hit::Media(method) => kit.providers.media_command(match method {
                "Next" => MediaCommand::Next,
                "Previous" => MediaCommand::Previous,
                _ => MediaCommand::PlayPause,
            }),
            Hit::More(detail) => self.cc.open_detail(detail, now, omega),
            Hit::Slider(_) => {}
            Hit::Back | Hit::Switch(_) | Hit::Row(_) | Hit::Field | Hit::Join => {
                let rows: Vec<_> = layout.bodies.get(1).map(|b| b.rows.iter().map(|(_, r)| r.clone()).collect()).unwrap_or_default();
                if let Hit::Row(i) = hit
                    && rows.get(i).map(|r| &r.key) != touch.as_ref().and_then(|t| t.row.as_ref())
                {
                    return true;
                }
                if let Some(detail) = self.cc.detail {
                    self.cc_detail_tap(cx, kit, detail, hit, &rows);
                }
            }
        }
        cx.redraw();
        true
    }

    pub(crate) fn cc_cancel(&mut self, cx: &mut Cx) {
        let (now, omega) = (Instant::now(), cx.config.spring_omega);
        self.cc.touch = None;
        self.cc.hold = None;
        self.cc.slider = None;
        for scroll in &mut self.cc.scroll {
            scroll.settle(now, omega);
        }
        if self.cc.depth.is_held() {
            let back = self.cc.depth.value(now) < 0.5;
            self.cc.depth.aim(!back, now, omega);
        }
    }

    /// The wheel scrolls a body that does not fit, within its ends.
    pub(crate) fn cc_scroll(&mut self, cx: &mut Cx, kit: &mut PageKit, paint: &mut Paint, dy: f64) -> bool {
        let Some(layout) = self.cc_now(cx, kit, paint) else { return false };
        let body = self.cc.body();
        if self.cc.touch.is_some() || dy == 0.0 || layout.scroll_max[body] <= 0.0 {
            return false;
        }
        let slide = &mut self.cc.scroll[body].slide;
        let target = (slide.target + dy).clamp(0.0, layout.scroll_max[body]);
        slide.aim(target, Instant::now(), cx.config.spring_omega);
        true
    }

    /// A tile's tap, from the tile or from its detail's switch.
    pub(super) fn cc_tile_tap(&mut self, cx: &mut Cx, kit: &mut PageKit, tile: Tile) {
        let row = tile.row();
        match row.tap {
            Tap::Page(tap) => tap(kit),
            Tap::Shell(_) => cx.fx.push(Fx::Tile(tile)),
        }
        if row.closes {
            self.cc_close(cx);
        }
    }

    /// A key while control center shows: Esc goes back from a detail; while the power menu
    /// shows, its letters act (held for what cannot be taken back, as a button is) and Esc
    /// closes.
    pub(crate) fn cc_key(&mut self, cx: &mut Cx, sym: Keysym, mods: ModifiersState) -> bool {
        if mods.ctrl || mods.alt || mods.logo {
            return false;
        }
        let (now, omega) = (Instant::now(), cx.config.spring_omega);
        if sym == Keysym::Escape && self.cc.detail_shown().is_some() {
            self.cc.back(None, now, omega);
            cx.redraw();
            return true;
        }
        if !self.cc.power_menu {
            return false;
        }
        if sym == Keysym::Escape {
            self.cc_close(cx);
            cx.redraw();
            return true;
        }
        let Some(item) = Item::by_key(sym) else { return false };
        self.cc.keys = true;
        match item.row().act {
            Act::Now(event) => {
                self.cc.power_menu = false;
                self.cc_close(cx);
                cx.fx.push(Fx::Power(event));
            }
            // A key held repeats where the host repeats it: the first press holds.
            _ if self.cc.hold.is_some_and(|h| h.hit == Hit::Item(item)) => {}
            Act::Held(_) => self.cc_hold(cx, Hit::Item(item)),
            Act::Close => self.cc.power_menu = false,
        }
        cx.redraw();
        true
    }

    /// A letter let go before its hold filled: nothing happens, the fill goes.
    pub(crate) fn cc_key_up(&mut self, cx: &mut Cx, sym: Keysym) -> bool {
        let Some(item) = Item::by_key(sym) else { return false };
        if !self.cc.hold.is_some_and(|h| h.hit == Hit::Item(item)) {
            return false;
        }
        self.cc.hold = None;
        cx.redraw();
        true
    }

    fn cc_slide(&mut self, cx: &mut Cx, kit: &mut PageKit, slider: Slider, value: f64) {
        self.cc.slider = Some((slider, value));
        (slider.row().set)(kit, value);
        cx.redraw();
    }
}
