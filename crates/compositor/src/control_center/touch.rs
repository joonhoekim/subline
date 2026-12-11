use std::time::Instant;

use smithay::{
    input::keyboard::{Keysym, ModifiersState},
    utils::{Logical, Point},
};

use super::items::{PowerAct, PowerItem, Slider};
use super::model::{CcTouch, Hit, Hold};
use super::tiles::Tap;
use super::view::CcLayout;
use super::*;
use crate::theme::{GIVE, LONG_PRESS};
use crate::{
    panel::{BACK_PAST, PageKit, Way},
    providers::MediaCommand,
    surfaces::{Cx, Fx},
    text::Paint,
    touch::{LongPress, TouchTrack},
};

/// How far past its first and last the tiles' page gives, in pages.
const PAGE_GIVE: f64 = 0.15;
/// After the wheel turned a page, how long it turns no other.
const PAGE_WHEEL: std::time::Duration = std::time::Duration::from_millis(350);

impl crate::panel::Panel {
    /// The layout of the control center shown here.
    pub(super) fn cc_now(
        &mut self,
        cx: &Cx,
        kit: &mut PageKit,
        paint: &mut Paint,
    ) -> Option<CcLayout> {
        let panel = self.page_rect(crate::panel::PageId::ControlCenter, cx, kit, paint)?;
        Some(self.cc_layout(cx, kit.providers, panel.loc, panel.size.w))
    }

    /// `body`: the one the finger is on, as a detail has its slider too.
    fn slider_value(layout: &CcLayout, body: usize, slider: Slider, x: f64) -> Option<f64> {
        let track = layout
            .bodies
            .get(body)?
            .sliders
            .iter()
            .find(|s| s.slider == slider)?
            .track;
        Some(((x - track.loc.x as f64) / track.size.w as f64).clamp(0.0, 1.0))
    }

    fn cc_hold(&mut self, cx: &Cx, hit: Hit) {
        let press = LongPress::arm(
            cx.loop_handle,
            LONG_PRESS,
            cx.output.clone(),
            |state, press, output| state.cc_held(&output, press),
        );
        self.cc.hold = Some(Hold {
            hit,
            press,
            fired: false,
        });
    }

    /// A slider takes the finger at once, where it landed; a power item to hold or a tile with a
    /// detail starts its long press; a glide stops under it.
    pub(crate) fn cc_down(
        &mut self,
        cx: &mut Cx,
        kit: &mut PageKit,
        paint: &mut Paint,
        slot: u32,
        pos: Point<f64, Logical>,
    ) {
        let now = Instant::now();
        let Some(layout) = self.cc_now(cx, kit, paint) else {
            return;
        };
        let body = self.cc.body();
        let (from, gliding) = self.cc.scroll[body].grab(now, cx.mm(10.0));
        let sliding = self.cc.depth.is_moving() && self.cc.detail.is_some();
        let depth = self.cc.depth.value(now).clamp(0.0, 1.0);
        if sliding {
            self.cc.depth.hold(depth);
        }
        let (page, turning) = self.cc.page.grab(now, 0.2);
        let on_tiles = layout
            .bodies
            .first()
            .and_then(|b| b.tiles)
            .is_some_and(|r| r.to_f64().contains(pos));
        let caught = gliding || sliding || turning && body == 0 && on_tiles;
        let hit = if caught { None } else { layout.hit(pos) };
        let row = match hit {
            Some(Hit::Row(i) | Hit::Step(i, _)) => layout
                .bodies
                .get(1)
                .and_then(|b| b.rows.get(i))
                .map(|(_, r)| r.key.clone()),
            _ => None,
        };
        self.cc.touch = Some(CcTouch {
            track: TouchTrack::new(slot, pos, cx.config.velocity_window_us),
            from,
            depth,
            way: None,
            row,
            tile: match hit {
                Some(Hit::Tile(tile)) => Some(tile),
                _ => None,
            },
            caught,
            page,
            turning: false,
        });
        match hit {
            Some(Hit::Slider(slider)) => {
                if let Some(v) = Self::slider_value(&layout, body, slider, pos.x) {
                    self.cc_slide(cx, kit, slider, v);
                }
            }
            Some(hit @ Hit::Item(item)) if item.held() => self.cc_hold(cx, hit),
            Some(hit @ Hit::Tile(tile)) if super::tiles::tile_row(tile).detail.is_some() => {
                self.cc_hold(cx, hit)
            }
            _ => {}
        }
    }

    /// True while the page has the finger (and so the panel stays put): a slider, a power item
    /// held, a scroll, a detail pulled back.
    pub(crate) fn cc_motion(
        &mut self,
        cx: &mut Cx,
        kit: &mut PageKit,
        paint: &mut Paint,
        t_us: u64,
        pos: Point<f64, Logical>,
        panel_moved: bool,
    ) -> bool {
        if let Some((slider, _)) = self.cc.slider {
            let body = self.cc.body();
            if let Some(v) = self
                .cc_now(cx, kit, paint)
                .and_then(|l| Self::slider_value(&l, body, slider, pos.x))
            {
                self.cc_slide(cx, kit, slider, v);
            }
            return true;
        }
        if self.cc.hold.is_some_and(|h| matches!(h.hit, Hit::Item(_))) {
            return true;
        }
        let Some(layout) = self.cc_now(cx, kit, paint) else {
            return false;
        };
        let threshold = cx.mm(cx.config.move_threshold_mm);
        let body = self.cc.body();
        let in_detail = body == 1;
        let Some(touch) = &mut self.cc.touch else {
            return false;
        };
        touch.track.last = pos;
        let d = touch.track.moved();
        let width = layout.clip.size.w.max(1) as f64;
        if touch.way.is_none() && !touch.turning && !panel_moved && d.x.hypot(d.y) > threshold {
            if self.cc.hold.is_some_and(|h| !h.fired) {
                self.cc.hold = None;
            }
            let on_tiles = layout
                .bodies
                .first()
                .and_then(|b| b.tiles)
                .is_some_and(|r| r.to_f64().contains(touch.track.start));
            touch.turning = self.cc.detail.is_none()
                && self.cc.pages > 1
                && on_tiles
                && d.x.abs() > d.y.abs()
                && layout.clip.to_f64().contains(touch.track.start);
        }
        if touch.turning {
            let raw = touch.page - d.x / width;
            touch.track.velocity.push(t_us, raw);
            self.cc
                .page
                .fit(0.0, (self.cc.pages - 1) as f64, PAGE_GIVE)
                .drag(raw);
            cx.redraw();
            return true;
        }
        if touch.way.is_none() && !panel_moved && d.x.hypot(d.y) > threshold {
            let at_end = touch.from >= layout.scroll_max[body] - 0.5;
            let scrolls =
                layout.scroll_max[body] > 0.0 && layout.clip.to_f64().contains(touch.track.start);
            touch.way = Some(Way::of(d, in_detail, scrolls, at_end));
        }
        match touch.way {
            Some(Way::Back) => {
                let raw = touch.depth - d.x / width;
                touch.track.velocity.push(t_us, raw);
                self.cc.depth.pull_within(raw, crate::theme::PANEL_GIVE);
            }
            Some(Way::Scroll) => {
                let raw = touch.from - d.y;
                touch.track.velocity.push(t_us, raw);
                self.cc.scroll[body]
                    .fit(
                        0.0,
                        layout.scroll_max[body],
                        layout.clip.size.h as f64 * GIVE,
                    )
                    .drag(raw);
            }
            Some(Way::Panel) | None => return false,
        }
        cx.redraw();
        true
    }

    pub(crate) fn cc_up(
        &mut self,
        cx: &mut Cx,
        kit: &mut PageKit,
        paint: &mut Paint,
        start: Point<f64, Logical>,
        tap: bool,
    ) -> bool {
        let (now, omega) = (Instant::now(), cx.config.spring_omega);
        if !self.cc.touch.as_ref().is_some_and(|t| t.turning) {
            self.cc.page_settle(now, omega);
        }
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
        let Some(layout) = self.cc_now(cx, kit, paint) else {
            return false;
        };
        let body = self.cc.body();
        if let Some(touch) = touch.as_ref().filter(|t| t.turning) {
            let velocity = touch.track.velocity.velocity();
            let (from, last) = (touch.page.round(), (self.cc.pages - 1) as f64);
            let to = subline_gesture::projected(
                self.cc.page.value(now),
                velocity,
                cx.config.projection_decel_s,
            )
            .round()
            .clamp(from - 1.0, from + 1.0)
            .clamp(0.0, last);
            self.cc.page.slide.go(to, velocity, now, omega);
            cx.redraw();
            return true;
        }
        if let Some(touch) = &touch {
            match touch.way {
                Some(Way::Back) => {
                    let velocity = touch.track.velocity.velocity();
                    let stay =
                        self.cc
                            .depth
                            .opens(now, velocity, cx.config.projection_decel_s, BACK_PAST);
                    if stay {
                        self.cc.depth.go(true, velocity, now, omega);
                    } else {
                        self.cc.back(Some(velocity), now, omega);
                    }
                    cx.redraw();
                    return true;
                }
                Some(Way::Scroll) => {
                    self.cc.scroll[body]
                        .within(0.0, layout.scroll_max[body])
                        .release(touch.track.velocity.velocity(), now, cx.config);
                    cx.redraw();
                    return true;
                }
                _ => {
                    self.cc.scroll[body]
                        .within(0.0, layout.scroll_max[body])
                        .settle(now, omega);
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
        // A finger that went sideways tapped nothing, whether or not there were pages to turn.
        if touch.as_ref().is_some_and(|t| {
            t.track.moved().x.hypot(t.track.moved().y) > cx.mm(cx.config.move_threshold_mm)
        }) {
            return true;
        }
        let Some(hit) = layout.hit(start) else {
            return true;
        };
        match hit {
            Hit::Button(button) => (button.row().tap)(self, cx),
            Hit::Tile(tile) if touch.as_ref().and_then(|t| t.tile) == Some(tile) => {
                self.cc_tile_tap(cx, kit, tile)
            }
            Hit::Tile(_) => {}
            Hit::Item(item) => match item.row().act {
                PowerAct::Now(event) => {
                    self.cc.power_menu = false;
                    self.cc_close(cx);
                    cx.fx.push(Fx::Power(event));
                }
                PowerAct::Close => self.cc.power_menu = false,
                PowerAct::Held(_) => {}
            },
            Hit::Media(method) => kit.providers.media_command(match method {
                "Next" => MediaCommand::Next,
                "Previous" => MediaCommand::Previous,
                _ => MediaCommand::PlayPause,
            }),
            Hit::More(detail) => self.cc.open_detail(detail, now, omega),
            Hit::Page(page) => self.cc.page.slide.aim(page as f64, now, omega),
            Hit::Mute => {
                kit.providers.audio.muted = !kit.providers.audio.muted;
                kit.providers
                    .send(crate::providers::SystemCommand::ToggleMute);
            }
            Hit::Slider(_) => {}
            Hit::Back | Hit::Switch(_) | Hit::Row(_) | Hit::Step(..) => {
                let rows: Vec<_> = layout
                    .bodies
                    .get(1)
                    .map(|b| b.rows.iter().map(|(_, r)| r.clone()).collect())
                    .unwrap_or_default();
                if let Hit::Row(i) | Hit::Step(i, _) = hit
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
        self.cc.page_settle(now, omega);
        if self.cc.depth.is_held() {
            let back = self.cc.depth.value(now) < 0.5;
            self.cc.depth.aim(!back, now, omega);
        }
    }

    /// The wheel scrolls a body that does not fit, within its ends.
    pub(crate) fn cc_scroll(
        &mut self,
        cx: &mut Cx,
        kit: &mut PageKit,
        paint: &mut Paint,
        dy: f64,
    ) -> bool {
        let Some(layout) = self.cc_now(cx, kit, paint) else {
            return false;
        };
        let body = self.cc.body();
        if self.cc.touch.is_some() || dy == 0.0 {
            return false;
        }
        if layout.scroll_max[body] <= 0.0 {
            // A wheel sends a burst, a touchpad many small ones: one page for them all.
            let now = Instant::now();
            if self.cc.detail.is_some()
                || self.cc.power_menu
                || self.cc.pages < 2
                || self
                    .cc
                    .wheeled
                    .is_some_and(|at| now.duration_since(at) < PAGE_WHEEL)
            {
                return false;
            }
            self.cc.wheeled = Some(now);
            let to =
                (self.cc.page.slide.target + dy.signum()).clamp(0.0, (self.cc.pages - 1) as f64);
            self.cc.page.slide.aim(to, now, cx.config.spring_omega);
            return true;
        }
        self.cc.scroll[body]
            .within(0.0, layout.scroll_max[body])
            .wheel(dy, Instant::now(), cx.config.spring_omega);
        true
    }

    /// A tile's tap, from the tile or from its detail's switch.
    pub(super) fn cc_tile_tap(&mut self, cx: &mut Cx, kit: &mut PageKit, tile: Tile) {
        let row = super::tiles::tile_row(tile);
        match row.tap {
            Tap::Page(tap) => tap(kit),
            Tap::Shell(_) => cx.fx.push(Fx::Tile(tile)),
            Tap::Detail => {
                if let Some(detail) = row.detail {
                    self.cc
                        .open_detail(detail, Instant::now(), cx.config.spring_omega);
                }
            }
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
        let Some(item) = PowerItem::by_key(sym) else {
            return false;
        };
        self.cc.keys = true;
        match item.row().act {
            PowerAct::Now(event) => {
                self.cc.power_menu = false;
                self.cc_close(cx);
                cx.fx.push(Fx::Power(event));
            }
            // A key held repeats where the host repeats it: the first press holds.
            _ if self.cc.hold.is_some_and(|h| h.hit == Hit::Item(item)) => {}
            PowerAct::Held(_) => self.cc_hold(cx, Hit::Item(item)),
            PowerAct::Close => self.cc.power_menu = false,
        }
        cx.redraw();
        true
    }

    /// A letter let go before its hold filled: nothing happens, the fill goes.
    pub(crate) fn cc_key_up(&mut self, cx: &mut Cx, sym: Keysym) -> bool {
        let Some(item) = PowerItem::by_key(sym) else {
            return false;
        };
        if !self.cc.hold.is_some_and(|h| h.hit == Hit::Item(item)) {
            return false;
        }
        self.cc.hold = None;
        cx.redraw();
        true
    }

    /// Reaching either end of a slider is felt. One with steps goes from one to the next.
    fn cc_slide(&mut self, cx: &mut Cx, kit: &mut PageKit, slider: Slider, value: f64) {
        let value = match (slider.row().steps)(kit.providers) {
            Some(steps) => (value * steps as f64).round() / steps as f64,
            None => value,
        };
        let was = self.cc.slider.replace((slider, value)).map(|(_, v)| v);
        if was == Some(value) {
            return;
        }
        if (value <= 0.0 || value >= 1.0) && was.is_some_and(|w| w != value) {
            cx.fx.push(Fx::Cue(crate::feedback::Cue::Tick));
        }
        (slider.row().set)(kit, value);
        cx.redraw();
    }
}
