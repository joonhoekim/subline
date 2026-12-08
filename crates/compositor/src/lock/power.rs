//! The own lock's corner. The power menu: a button, and under it sleep, restart and power off,
//! each held to do it; a locked tablet is put to sleep or turned off without its password.
//! Beside it the rotation lock, the session's own: a tablet picked up locked is turned, or kept
//! from turning, before it is unlocked.

use std::time::Instant;

use smithay::utils::{Logical, Point, Rectangle};
use subline_gesture::TouchEvent;
use subline_i18n::tr;

use super::draw::{ACCENT, Align, FG, FIELD, Item, Items, MUTED, px, svg, unit};
use crate::{
    providers::SystemCommand, state::Subline, surfaces::Here, theme::LONG_PRESS, touch::LongPress,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Act {
    Suspend,
    Restart,
    PowerOff,
}

const ACTS: [Act; 3] = [Act::Suspend, Act::Restart, Act::PowerOff];

impl Act {
    /// As the IPC's hit names it.
    fn name(self) -> &'static str {
        match self {
            Act::Suspend => "suspend",
            Act::Restart => "restart",
            Act::PowerOff => "poweroff",
        }
    }

    fn label(self) -> String {
        match self {
            Act::Suspend => tr!("control-suspend"),
            Act::Restart => tr!("control-restart"),
            Act::PowerOff => tr!("control-power-off"),
        }
    }
}

#[derive(Debug, Default)]
pub struct PowerMenu {
    open: bool,
    /// The finger on it: nothing else of the lock follows that finger.
    finger: Option<Finger>,
    /// The finger on the rotation lock's button.
    turn: Option<u32>,
}

#[derive(Debug)]
struct Finger {
    slot: u32,
    /// The row it holds, until its press is long enough or it goes.
    hold: Option<(Act, LongPress)>,
}

impl PowerMenu {
    pub fn holding(&self) -> bool {
        self.hold().is_some()
    }

    fn hold(&self) -> Option<(Act, LongPress)> {
        self.finger.as_ref().and_then(|f| f.hold)
    }

    /// The finger in `slot`, if it is the one on the menu.
    fn finger(&mut self, slot: u32) -> Option<&mut Finger> {
        self.finger.as_mut().filter(|f| f.slot == slot)
    }

    pub fn close(&mut self) {
        *self = Self::default();
    }
}

#[derive(Debug, Clone, PartialEq)]
struct Layout {
    button: Rectangle<i32, Logical>,
    card: Rectangle<i32, Logical>,
    rows: Vec<(Act, Rectangle<i32, Logical>)>,
}

/// The button under the status row's right end, the menu under the button.
fn layout(view: Rectangle<i32, Logical>) -> Layout {
    let u = unit(view);
    let d = px(7.0 * u).max(44);
    let right = view.loc.x + view.size.w - px(4.0 * u);
    let button = Rectangle::new((right - d, view.loc.y + px(8.0 * u)).into(), (d, d).into());
    let (w, row_h, pad) = (
        px(40.0 * u).max(220).min(view.size.w - px(8.0 * u)),
        px(8.0 * u).max(52),
        px(1.2 * u).max(6),
    );
    let top = button.loc.y + d + pad;
    let rows: Vec<_> = ACTS
        .iter()
        .enumerate()
        .map(|(i, act)| {
            (
                *act,
                Rectangle::new(
                    (right - w + pad, top + pad + i as i32 * (row_h + pad)).into(),
                    (w - 2 * pad, row_h).into(),
                ),
            )
        })
        .collect();
    let card = Rectangle::new(
        (right - w, top).into(),
        (w, 2 * pad + ACTS.len() as i32 * (row_h + pad) - pad).into(),
    );
    Layout { button, card, rows }
}

/// The rotation lock's button: left of the power menu's, or in its place when that is off.
fn turn_button(view: Rectangle<i32, Logical>, beside_power: bool) -> Rectangle<i32, Logical> {
    let power = layout(view).button;
    let gap = px(2.0 * unit(view)).max(8);
    let x = power.loc.x - i32::from(beside_power) * (power.size.w + gap);
    Rectangle::new((x, power.loc.y).into(), power.size)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Turn {
    /// Nothing here turns: the button is shown, dimmed, and does nothing.
    Off,
    Free,
    Locked,
}

/// The rotation lock's button: a screen with a padlock when locked, with the arrows of its
/// turning when not.
pub fn turn_items(rect: Rectangle<i32, Logical>, turn: Turn, alpha: f32) -> Items {
    let locked = turn == Turn::Locked;
    let alpha = if turn == Turn::Off {
        alpha * 0.4
    } else {
        alpha
    };
    let s = rect.size.w as f64;
    let at = |x: f64, y: f64| format!("{:.2} {:.2}", x * s, y * s);
    let mut glyph = format!(
        r#"<rect x="{x:.2}" y="{y:.2}" width="{w:.2}" height="{h:.2}" rx="{r:.2}"/>"#,
        x = 0.37 * s,
        y = 0.3 * s,
        w = 0.26 * s,
        h = 0.4 * s,
        r = 0.045 * s,
    );
    if locked {
        glyph += &format!(
            r#"<path d="M{a}V{top:.2}A{r:.2} {r:.2} 0 0 1 {b}V{base:.2}"/><path d="M{c}H{right:.2}V{bottom:.2}H{left:.2}Z" fill="rgb(235,235,235)"/>"#,
            a = at(0.46, 0.5),
            top = 0.46 * s,
            r = 0.04 * s,
            b = at(0.54, 0.46),
            base = 0.5 * s,
            c = at(0.43, 0.5),
            right = 0.57 * s,
            bottom = 0.6 * s,
            left = 0.43 * s,
        );
    } else {
        // An arc on each side of the screen, each ending in an arrowhead, clockwise.
        for from in [195.0_f64, 15.0] {
            let on = |degrees: f64| {
                let a = degrees.to_radians();
                (0.5 + 0.31 * a.cos(), 0.5 + 0.31 * a.sin())
            };
            let (start, end) = (on(from), on(from + 60.0));
            let along = (from + 60.0 + 90.0).to_radians();
            let barb = |turn: f64| {
                let a = along + std::f64::consts::PI + turn.to_radians();
                at(end.0 + 0.09 * a.cos(), end.1 + 0.09 * a.sin())
            };
            glyph += &format!(
                r#"<path d="M{start}A{r:.2} {r:.2} 0 0 1 {end}M{a}L{end}L{b}"/>"#,
                start = at(start.0, start.1),
                r = 0.31 * s,
                end = at(end.0, end.1),
                a = barb(35.0),
                b = barb(-35.0),
            );
        }
    }
    let glyph = format!(
        r#"<g fill="none" stroke="rgb(235,235,235)" stroke-width="{w:.2}" stroke-linecap="round" stroke-linejoin="round">{glyph}</g>"#,
        w = s * 0.06,
    );
    vec![
        (
            Item::Picture {
                rect,
                svg: svg(rect.size, &glyph),
                detail: 1.0,
            },
            alpha,
        ),
        (
            Item::Round {
                rect,
                radius: rect.size.w / 2,
                color: if locked { ACCENT } else { FIELD },
            },
            alpha * 0.85,
        ),
    ]
}

/// The button and, open, the menu, in front of what the style drew.
pub fn items(menu: &PowerMenu, view: Rectangle<i32, Logical>, now: Instant, alpha: f32) -> Items {
    let l = layout(view);
    let u = unit(view);
    let mut items = Items::new();
    let s = l.button.size.w;
    let glyph = format!(
        r#"<g fill="none" stroke="rgb(235,235,235)" stroke-width="{w}" stroke-linecap="round"><path d="M{a} {b}A{r} {r} 0 1 0 {c} {b}"/><path d="M{m} {t}V{h}"/></g>"#,
        w = s as f64 * 0.07,
        a = s as f64 * 0.36,
        b = s as f64 * 0.34,
        c = s as f64 * 0.64,
        r = s as f64 * 0.2,
        m = s as f64 * 0.5,
        t = s as f64 * 0.26,
        h = s as f64 * 0.5,
    );
    items.push((
        Item::Picture {
            rect: l.button,
            svg: svg(l.button.size, &glyph),
            detail: 1.0,
        },
        alpha,
    ));
    items.push((
        Item::Round {
            rect: l.button,
            radius: s / 2,
            color: if menu.open { ACCENT } else { FIELD },
        },
        alpha * 0.85,
    ));
    if !menu.open {
        return items;
    }
    for (act, rect) in &l.rows {
        let mid = rect.loc.y + rect.size.h / 2;
        items.push((
            Item::Text {
                text: act.label(),
                size: (2.8 * u).max(15.0) as f32,
                color: FG,
                x: rect.loc.x + px(2.5 * u),
                mid,
                align: Align::Left,
            },
            alpha,
        ));
        items.push((
            Item::Text {
                text: tr!("control-hold"),
                size: (2.2 * u).max(12.0) as f32,
                color: MUTED,
                x: rect.loc.x + rect.size.w - px(2.5 * u),
                mid,
                align: Align::Right,
            },
            alpha,
        ));
        if let Some((_, press)) = menu.hold().filter(|(held, _)| held == act) {
            let w = (rect.size.w as f64 * press.fraction(now)).round() as i32;
            let color = if *act == Act::PowerOff {
                [192, 57, 43, 255]
            } else {
                ACCENT
            };
            items.push((
                Item::Round {
                    rect: Rectangle::new(rect.loc, (w.max(rect.size.h), rect.size.h).into()),
                    radius: rect.size.h / 2,
                    color,
                },
                alpha,
            ));
        }
        items.push((
            Item::Round {
                rect: *rect,
                radius: rect.size.h / 2,
                color: FIELD,
            },
            alpha,
        ));
    }
    items.push((
        Item::Round {
            rect: l.card,
            radius: px(3.0 * u).max(16),
            color: [24, 26, 30, 255],
        },
        alpha * 0.96,
    ));
    items
}

impl Subline {
    /// The power menu is there on the lock that still holds, not on one fading away.
    pub(super) fn lock_power_menu_on(&self) -> bool {
        self.settings.flag("lock.power_menu") && self.lock.own()
    }

    /// Where the rotation lock's button is on `view`: on the own lock.
    pub(super) fn lock_turn_button(
        &self,
        view: Rectangle<i32, Logical>,
    ) -> Option<Rectangle<i32, Logical>> {
        self.lock
            .own()
            .then(|| turn_button(view, self.lock_power_menu_on()))
    }

    pub(super) fn lock_turn(&self) -> Turn {
        match (self.rotation_can_turn(), self.rotation.lock) {
            (false, _) => Turn::Off,
            (true, false) => Turn::Free,
            (true, true) => Turn::Locked,
        }
    }

    /// The rotation lock's button is pressed as it is touched; whether the event was its finger's.
    fn lock_turn_touch(&mut self, here: &Here, event: TouchEvent) -> bool {
        let held = self.lock.power.turn;
        match event {
            TouchEvent::Down { slot, x, y } => {
                let on = self
                    .lock_turn_button(here.viewport)
                    .is_some_and(|button| button.to_f64().contains(here.at(x, y)));
                if !on || held.is_some() {
                    return false;
                }
                self.lock.power.turn = Some(slot);
                if self.rotation_can_turn() {
                    self.toggle_rotation_lock();
                    self.cue(crate::feedback::Cue::Tick);
                    tracing::info!(lock = self.rotation.lock, "the lock's rotation lock");
                }
            }
            TouchEvent::Motion { slot, .. } if held == Some(slot) => return true,
            TouchEvent::Up { slot } if held == Some(slot) => self.lock.power.turn = None,
            TouchEvent::Cancel => {
                self.lock.power.turn = None;
                return false;
            }
            TouchEvent::Motion { .. } | TouchEvent::Up { .. } | TouchEvent::Frame => return false,
        }
        self.request_redraw();
        true
    }

    /// The corner's fingers: the rotation lock's button, the power menu and its button; whether
    /// the event was theirs.
    pub(super) fn lock_corner_touch(&mut self, here: &Here, event: TouchEvent) -> bool {
        self.lock_turn_touch(here, event) || self.lock_power_touch(here, event)
    }

    fn lock_power_touch(&mut self, here: &Here, event: TouchEvent) -> bool {
        if !self.lock_power_menu_on() {
            return false;
        }
        let l = layout(here.viewport);
        match event {
            TouchEvent::Down { slot, x, y } => {
                let at: Point<f64, Logical> = here.at(x, y);
                let on = |r: &Rectangle<i32, Logical>| r.to_f64().contains(at);
                if self.lock.power.finger.is_some() {
                    return self.lock.power.open;
                }
                let mut hold = None;
                if on(&l.button) {
                    self.lock.power.open = !self.lock.power.open;
                } else if !self.lock.power.open {
                    return false;
                } else if let Some((act, _)) = l.rows.iter().find(|(_, r)| on(r)) {
                    let press =
                        LongPress::arm(&self.loop_handle, LONG_PRESS, *act, |state, press, act| {
                            state.lock_power_held(press, act)
                        });
                    hold = Some((*act, press));
                } else if !on(&l.card) {
                    self.lock.power.open = false;
                }
                self.lock.power.finger = Some(Finger { slot, hold });
            }
            TouchEvent::Motion { slot, x, y } => {
                let Some(finger) = self.lock.power.finger(slot) else {
                    return false;
                };
                // Off its row, it lets go.
                let at = here.at(x, y);
                if let Some((act, _)) = finger.hold
                    && !l
                        .rows
                        .iter()
                        .any(|(a, r)| *a == act && r.to_f64().contains(at))
                {
                    finger.hold = None;
                }
            }
            TouchEvent::Up { slot } => {
                if self.lock.power.finger(slot).is_none() {
                    return false;
                }
                self.lock.power.finger = None;
            }
            TouchEvent::Cancel => {
                if self.lock.power.finger.take().is_none() {
                    return false;
                }
                self.request_redraw();
                return false;
            }
            TouchEvent::Frame => return false,
        }
        self.request_redraw();
        true
    }

    fn lock_power_held(&mut self, press: LongPress, act: Act) {
        if self.lock.power.hold() != Some((act, press)) || !self.lock.locked() {
            return;
        }
        self.lock.power.close();
        self.cue(crate::feedback::Cue::Tick);
        tracing::info!(?act, "the lock's power menu");
        match act {
            Act::Suspend => self.power_event(subline_power::Event::Suspend),
            Act::Restart => self.cc_system(SystemCommand::Reboot),
            Act::PowerOff => self.cc_system(SystemCommand::PowerOff),
        }
        self.request_redraw();
    }

    /// The button and its menu on `view`, for IPC: tests press what they find here.
    pub fn lock_power_state(&self) -> Option<Vec<subline_ipc::ControlHit>> {
        if !self.lock.locked() || !self.lock_power_menu_on() {
            return None;
        }
        let view = self.viewport()?;
        let l = layout(view);
        let at = |r: Rectangle<i32, Logical>| {
            [
                r.loc.x - view.loc.x,
                r.loc.y - view.loc.y,
                r.size.w,
                r.size.h,
            ]
        };
        let mut hits = vec![subline_ipc::ControlHit {
            name: "button".into(),
            rect: at(l.button),
        }];
        if self.lock.power.open {
            hits.extend(l.rows.iter().map(|(act, r)| subline_ipc::ControlHit {
                name: act.name().to_owned(),
                rect: at(*r),
            }));
        }
        Some(hits)
    }

    /// The rotation lock's button on the display at hand, for IPC.
    pub fn lock_rotation_state(&self) -> Option<[i32; 4]> {
        let view = self.viewport().filter(|_| self.lock.locked())?;
        let button = self.lock_turn_button(view)?;
        Some([
            button.loc.x - view.loc.x,
            button.loc.y - view.loc.y,
            button.size.w,
            button.size.h,
        ])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_menu_hangs_under_its_button_inside_the_display() {
        for (w, h) in [(952, 1520), (1520, 952), (800, 480), (360, 640)] {
            let view = Rectangle::new((0, 0).into(), (w, h).into());
            let l = layout(view);
            assert!(
                view.contains_rect(l.button) && view.contains_rect(l.card),
                "{w}x{h}: {l:?}"
            );
            assert!(
                l.button.size.w >= 44
                    && l.rows
                        .iter()
                        .all(|(_, r)| r.size.h >= 52 && l.card.contains_rect(*r)),
                "{w}x{h}"
            );
            assert!(
                l.card.loc.y >= l.button.loc.y + l.button.size.h,
                "under the button"
            );
            assert_eq!(l.rows.iter().map(|(a, _)| *a).collect::<Vec<_>>(), ACTS);
        }
    }

    #[test]
    fn the_rotation_lock_is_beside_the_power_button_or_in_its_place() {
        for (w, h) in [(952, 1520), (1520, 952), (800, 480), (360, 640)] {
            let view = Rectangle::new((0, 0).into(), (w, h).into());
            let power = layout(view).button;
            let beside = turn_button(view, true);
            assert!(
                view.contains_rect(beside) && beside.size == power.size,
                "{w}x{h}"
            );
            assert!(
                beside.loc.y == power.loc.y && beside.loc.x + beside.size.w < power.loc.x,
                "{w}x{h}: {beside:?} left of {power:?}"
            );
            assert_eq!(turn_button(view, false), power, "{w}x{h}");
        }
    }
}
