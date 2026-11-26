//! Alt+Tab: windows by when they last had the keyboard, a strip of them while the modifier is
//! held, the one picked gone to when it is let go.

use std::time::Instant;

use smithay::{
    desktop::Window,
    input::keyboard::{Keysym, ModifiersState},
    utils::{IsAlive, Logical, Point, Rectangle, Size},
};

use crate::{
    draw::{Initial, app_mark, app_tile_color},
    home::Home,
    look::pal,
    motion::{Reveal, SETTLED, Slide},
    render::ShellElement,
    state::Subline,
    surfaces::{Cx, Draw},
    theme::{FONT_SMALL, RADIUS_LARGE, RADIUS_SMALL},
};

const CARD: i32 = 112;
const CARD_H: i32 = 112;
const ICON: i32 = 56;
const GAP: i32 = 8;
const PAD: i32 = 12;
const MARGIN: i32 = 24;

/// The modifiers that keep the strip up: those held when it came.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Held {
    alt: bool,
    logo: bool,
    ctrl: bool,
}

impl Held {
    pub fn of(mods: &ModifiersState) -> Self {
        Self {
            alt: mods.alt,
            logo: mods.logo,
            ctrl: mods.ctrl,
        }
    }

    fn any(self) -> bool {
        self.alt || self.logo || self.ctrl
    }

    /// Whether one of them is still down.
    fn still(self, mods: &ModifiersState) -> bool {
        (self.alt && mods.alt) || (self.logo && mods.logo) || (self.ctrl && mods.ctrl)
    }
}

#[derive(Debug)]
struct Open {
    windows: Vec<Window>,
    at: usize,
    held: Held,
    reveal: Reveal,
    /// The picked card's highlight, in cards.
    pick: Slide,
}

impl Open {
    fn step(&mut self, by: isize, now: Instant, omega: f64) {
        self.at = step(self.at, self.windows.len(), by);
        self.pick.aim(self.at as f64, now, omega);
    }
}

#[derive(Debug, Default)]
pub struct Switcher {
    /// Windows that had the keyboard, the latest first.
    recent: Vec<Window>,
    open: Option<Open>,
    /// Let go of and fading; keys have already gone on.
    leaving: Option<Open>,
}

/// `recent` first, the latest first, then the rest of `all` in its order; only what is in `all`.
pub fn by_recent<W: PartialEq + Clone>(recent: &[W], all: &[W]) -> Vec<W> {
    let mut out: Vec<W> = recent.iter().filter(|w| all.contains(w)).cloned().collect();
    out.extend(all.iter().filter(|w| !recent.contains(w)).cloned());
    out
}

/// `at` moved `by` among `len`, around the ends.
pub fn step(at: usize, len: usize, by: isize) -> usize {
    if len == 0 {
        return 0;
    }
    (at as isize + by).rem_euclid(len as isize) as usize
}

/// Which cards show, `first..first + shown`, so `at` is among them; at most `fits`.
pub fn shown(len: usize, at: usize, fits: usize) -> (usize, usize) {
    let shown = len.min(fits.max(1));
    let first = at.saturating_sub(shown / 2).min(len - shown);
    (first, shown)
}

/// What a key does while the strip is up.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SwitcherKey {
    Step(isize),
    Pick,
    Cancel,
    /// Not for the strip, and not for an app either while it is up.
    Swallow,
    /// A modifier, which the keyboard's state needs.
    Pass,
}

pub fn key_while_open(sym: Keysym) -> SwitcherKey {
    match sym {
        Keysym::Escape => SwitcherKey::Cancel,
        Keysym::Return | Keysym::KP_Enter => SwitcherKey::Pick,
        Keysym::Left | Keysym::ISO_Left_Tab => SwitcherKey::Step(-1),
        Keysym::Right | Keysym::Tab => SwitcherKey::Step(1),
        sym if (Keysym::Shift_L.raw()..=Keysym::Hyper_R.raw()).contains(&sym.raw())
            || sym == Keysym::ISO_Level3_Shift =>
        {
            SwitcherKey::Pass
        }
        _ => SwitcherKey::Swallow,
    }
}

impl Switcher {
    pub fn is_open(&self) -> bool {
        self.open.is_some()
    }

    /// The windows that had the keyboard, the latest first.
    pub fn recent(&self) -> &[Window] {
        &self.recent
    }

    /// The window that has the keyboard now.
    pub fn focused(&mut self, window: Option<&Window>) {
        let Some(window) = window else { return };
        if self.recent.first() != Some(window) {
            self.recent.retain(|w| w != window && w.alive());
            self.recent.insert(0, window.clone());
        }
    }

    /// The windows listed, the one picked, how much of the strip shows and where the highlight
    /// is (in cards), while it is up.
    pub fn state(&self, now: Instant) -> Option<(Vec<&Window>, usize, f64, f64)> {
        self.open.as_ref().map(|o| {
            (
                o.windows.iter().collect(),
                o.at,
                o.reveal.value(now),
                o.pick.value(now),
            )
        })
    }

    /// Down at once for the keys; the strip fades. The window picked.
    fn close(&mut self, now: Instant, omega: f64) -> Option<Window> {
        let mut open = self.open.take()?;
        let picked = open.windows.get(open.at).cloned();
        open.reveal.aim(false, now, omega);
        self.leaving = Some(open);
        picked
    }

    pub fn animating(&self) -> bool {
        self.leaving.is_some()
            || self
                .open
                .as_ref()
                .is_some_and(|o| o.reveal.is_moving() || o.pick.motion.is_moving())
    }

    pub fn tick(&mut self, now: Instant) {
        if let Some(open) = &mut self.open {
            open.reveal.settled(now, SETTLED);
            open.pick.settled(now, SETTLED);
        }
        if self
            .leaving
            .as_mut()
            .is_some_and(|l| l.reveal.settled(now, SETTLED))
        {
            self.leaving = None;
        }
    }

    pub fn render<R>(
        &mut self,
        cx: &Cx,
        draw: &mut Draw<R>,
        home: &mut Home,
    ) -> Vec<ShellElement<R>>
    where
        R: crate::bake::Bake,
    {
        let now = cx.frame;
        let Some(open) = self.open.as_ref().or(self.leaving.as_ref()) else {
            return Vec::new();
        };
        let t = open.reveal.value(now).clamp(0.0, 1.0);
        if t <= 0.0 {
            return Vec::new();
        }
        let alpha = t as f32;
        let grow = if crate::motion::reduced() {
            1.0
        } else {
            cx.settings.number("gesture.switcher_grow")
        };
        let k = grow + (1.0 - grow) * t;
        let Draw {
            renderer,
            paint,
            icons,
            scale,
        } = draw;
        let (renderer, scale) = (&mut **renderer, *scale);
        let area = cx.work_area();
        let fits = ((area.size.w - 2 * MARGIN - 2 * PAD + GAP) / (CARD + GAP)).max(1) as usize;
        let (first, count) = shown(open.windows.len(), open.at, fits);
        let width = count as i32 * (CARD + GAP) - GAP + 2 * PAD;
        let height = CARD_H + 2 * PAD;
        let panel = Rectangle::<i32, Logical>::new(
            (
                area.loc.x + (area.size.w - width) / 2,
                area.loc.y + (area.size.h - height) / 2,
            )
                .into(),
            (width, height).into(),
        );
        let middle = panel.loc.to_f64() + panel.size.to_f64().to_point().downscale(2.0);
        let place = |r: Rectangle<i32, Logical>| {
            let at = |v: i32, o: f64| (o + (v as f64 - o) * k).round() as i32;
            Rectangle::<i32, Logical>::new(
                (at(r.loc.x, middle.x), at(r.loc.y, middle.y)).into(),
                (
                    (r.size.w as f64 * k).round() as i32,
                    (r.size.h as f64 * k).round() as i32,
                )
                    .into(),
            )
        };
        let put = |label: &crate::text::Label, renderer: &mut R, loc: Point<i32, Logical>| match k
            >= 0.999
        {
            true => label.shell(renderer, loc, scale, alpha),
            false => {
                let r = place(Rectangle::new(loc, label.size));
                label.shell_sized(renderer, r.loc, r.size, scale, alpha)
            }
        };
        let mut elements = Vec::new();
        for (n, window) in open.windows.iter().enumerate().skip(first).take(count) {
            if !window.alive() {
                continue;
            }
            let card = Rectangle::<i32, Logical>::new(
                panel.loc + Point::from((PAD + (n - first) as i32 * (CARD + GAP), PAD)),
                (CARD, CARD_H).into(),
            );
            let info = crate::ipc::ipc_window(window);
            let app_id = info.app_id.unwrap_or_default();
            let app = home.find(&app_id).and_then(|i| home.app(i));
            let name = app
                .map(|a| a.name.clone())
                .unwrap_or_else(|| app_id.clone());
            let icon = app
                .and_then(|a| a.icon.clone())
                .or_else(|| (!app_id.is_empty()).then(|| icons.name_of(&app_id)));
            let px = (ICON as f64 * scale).round() as u32;
            let ready = icon.as_deref().and_then(|i| {
                icons
                    .rounded(i, px, (RADIUS_SMALL as f64 * scale).round() as u32)
                    .ready()
            });
            let icon_rect = Rectangle::new(
                card.loc + Point::from(((CARD - ICON) / 2, 12)),
                (ICON, ICON).into(),
            );
            let initial = Initial {
                name: &name,
                font: 26.0,
                tile: Some((app_tile_color(Some(&name)), RADIUS_SMALL)),
            };
            elements.extend(app_mark(
                paint,
                renderer,
                ready,
                Some(initial),
                place(icon_rect),
                scale,
                alpha,
            ));
            let title = info.title.filter(|t| !t.is_empty()).unwrap_or(name);
            let title = paint.fit(&title, FONT_SMALL, CARD - 12);
            let label = paint.label(&title, FONT_SMALL, pal().white, scale);
            let at = Point::from((
                card.loc.x + (CARD - label.size.w) / 2,
                icon_rect.loc.y + ICON + 12,
            ));
            elements.extend(put(label, renderer, at));
        }
        let pick = open
            .pick
            .value(now)
            .clamp(first as f64, (first + count - 1) as f64)
            - first as f64;
        let x = panel.loc.x + PAD + (pick * (CARD + GAP) as f64).round() as i32;
        elements.extend(put(
            paint.rounded(
                Size::from((CARD, CARD_H)),
                RADIUS_SMALL,
                pal().raised,
                scale,
            ),
            renderer,
            Point::from((x, panel.loc.y + PAD)),
        ));
        elements.extend(put(
            paint.rounded(panel.size, RADIUS_LARGE, pal().osd_bg, scale),
            renderer,
            panel.loc,
        ));
        elements
    }
}

impl Subline {
    /// The next window by when it had the keyboard (`back`: the last); with a modifier held the
    /// strip comes up until it is let go, without one it goes at once.
    pub fn cycle_windows(&mut self, back: bool) {
        self.request_redraw();
        let (now, omega) = (Instant::now(), self.recognizer.config.spring_omega);
        if let Some(open) = &mut self.switcher.open {
            open.step(if back { -1 } else { 1 }, now, omega);
            return;
        }
        let all: Vec<Window> = self.grids.windows().cloned().collect();
        let windows = by_recent(&self.switcher.recent, &all);
        if windows.len() < 2 {
            return;
        }
        let at = if back { windows.len() - 1 } else { 1 };
        let held = Held::of(&self.keyboard().modifier_state());
        let mut reveal = self
            .switcher
            .leaving
            .take()
            .map_or_else(|| Reveal::at(0.0), |l| l.reveal);
        if held.any() {
            reveal.aim(true, now, omega);
        }
        self.switcher.open = Some(Open {
            windows,
            at,
            held,
            reveal,
            pick: Slide::at(at as f64),
        });
        if !held.any() {
            self.switcher_pick();
        }
    }

    /// A key while the strip is up that is not the shortcut stepping it; whether it is taken.
    pub fn switcher_key(&mut self, sym: Keysym) -> bool {
        self.request_redraw();
        match key_while_open(sym) {
            SwitcherKey::Step(by) => {
                let omega = self.recognizer.config.spring_omega;
                if let Some(open) = &mut self.switcher.open {
                    open.step(by, Instant::now(), omega);
                }
                true
            }
            SwitcherKey::Pick => {
                self.switcher_pick();
                true
            }
            SwitcherKey::Cancel => {
                self.switcher_cancel();
                true
            }
            SwitcherKey::Swallow => true,
            SwitcherKey::Pass => false,
        }
    }

    /// A key let go: the strip goes to its pick once the modifiers that brought it are up.
    pub fn switcher_released(&mut self, mods: &ModifiersState) {
        if self
            .switcher
            .open
            .as_ref()
            .is_some_and(|o| !o.held.still(mods))
        {
            self.switcher_pick();
        }
    }

    pub fn switcher_cancel(&mut self) {
        if self.switcher.is_open() {
            self.switcher
                .close(Instant::now(), self.recognizer.config.spring_omega);
            self.request_redraw();
        }
    }

    fn switcher_pick(&mut self) {
        if !self.switcher.is_open() {
            return;
        }
        let picked = self
            .switcher
            .close(Instant::now(), self.recognizer.config.spring_omega);
        self.request_redraw();
        if let Some(window) = picked.filter(|w| w.alive()) {
            tracing::debug!(app = ?crate::state::window_app_id(&window), "switch to");
            self.go_to_window(&window);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recent_first_then_the_rest_in_order() {
        assert_eq!(
            by_recent(&[3, 9, 1], &[1, 2, 3, 4]),
            [3, 1, 2, 4],
            "a window gone is left out"
        );
        assert_eq!(by_recent::<u8>(&[], &[1, 2]), [1, 2]);
    }

    #[test]
    fn steps_go_around() {
        assert_eq!(step(1, 3, 1), 2);
        assert_eq!(step(2, 3, 1), 0);
        assert_eq!(step(0, 3, -1), 2);
        assert_eq!(step(0, 0, 1), 0);
    }

    #[test]
    fn the_pick_stays_in_sight() {
        assert_eq!(shown(3, 1, 8), (0, 3));
        assert_eq!(shown(20, 0, 5), (0, 5));
        assert_eq!(shown(20, 10, 5), (8, 5));
        assert_eq!(shown(20, 19, 5), (15, 5));
    }

    #[test]
    fn keys_while_up() {
        assert_eq!(key_while_open(Keysym::Escape), SwitcherKey::Cancel);
        assert_eq!(key_while_open(Keysym::Left), SwitcherKey::Step(-1));
        assert_eq!(key_while_open(Keysym::Alt_L), SwitcherKey::Pass);
        assert_eq!(key_while_open(Keysym::Shift_L), SwitcherKey::Pass);
        assert_eq!(key_while_open(Keysym::a), SwitcherKey::Swallow);
    }
}
