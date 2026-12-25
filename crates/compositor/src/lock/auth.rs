//! The password screen shared by the greeter and the own lock.

use smithay::utils::{Logical, Rectangle};
use std::time::{Duration, Instant};
use subline_i18n::tr;

use super::draw::{Align, Item, Items, px, unit};
use crate::look::{Role, pal, role};

type Rect = Rectangle<i32, Logical>;

pub struct Layout {
    view: Rect,
    pub u: f64,
    pub row_h: i32,
    pub user: Rect,
    pub session: Rect,
    pub password: Rect,
    pub button: Rect,
    clock_pitch: f64,
    top: i32,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub enum Feedback {
    #[default]
    Ready,
    Busy(String),
    Error(String),
}

pub struct Form {
    pub user: String,
    pub session: Option<String>,
    pub clock: String,
    pub date: String,
    pub battery: Option<(u8, bool)>,
    pub typed: usize,
    pub shake: f64,
    pub feedback: Feedback,
    /// The keyboard layout's short name, where there is a choice.
    pub layout: Option<String>,
}

impl Layout {
    pub fn new(view: Rect, keys: Option<i32>) -> Self {
        let u = unit(view).max(1.0);
        let w = px(if view.size.w > view.size.h {
            64.0
        } else {
            86.0
        } * u)
        .min(view.size.w);
        let x = view.loc.x + (view.size.w - w) / 2;
        let room =
            (keys.unwrap_or(view.loc.y + view.size.h) - view.loc.y).clamp(1, view.size.h.max(1));
        let row_h = px(7.0 * u).max(44).min((room / 6).max(1));
        let pad = px(3.0 * u).min(room / 24);
        let body = 5 * row_h + 2 * pad;
        let header = (room - body - 2 * pad).min(px(29.0 * u)).max(0);
        let top = view.loc.y + ((room - header - body) / 2).min(px(0.10 * view.size.h as f64));
        let clock_pitch = (header as f64 / 12.0).min(2.0 * u);
        let mut y = top + header;
        let mut row = |h| {
            let r = Rect::new((x, y).into(), (w, h).into());
            y += h;
            r
        };
        let user = row(row_h);
        let session = row(row_h);
        let password = row(row_h * 2 + 2 * pad);
        let button = row(row_h);
        Self {
            view,
            u,
            row_h,
            user,
            session,
            password,
            button,
            clock_pitch,
            top,
        }
    }

    pub(super) fn unlocking(mut self, reveal: f64) -> Self {
        let drop = px(6.0 * self.u * (1.0 - reveal));
        self.top += drop;
        for rect in [
            &mut self.user,
            &mut self.session,
            &mut self.password,
            &mut self.button,
        ] {
            rect.loc.y += drop;
        }
        self
    }

    /// The password's two rows: its label's, then the dots'.
    fn password_top(&self) -> i32 {
        self.password.loc.y + (self.password.size.h - 2 * self.row_h) / 2
    }

    /// Where the keyboard layout's name is, and is tapped for the next.
    pub fn layout_mark(&self) -> Rect {
        let w = (2 * self.row_h).min(self.password.size.w / 2);
        let x = self.password.loc.x + self.password.size.w - w;
        Rect::new((x, self.password_top()).into(), (w, self.row_h).into())
    }

    pub fn value_size(&self) -> f32 {
        (2.6 * self.u).max(15.0).min(self.row_h as f64 * 0.55) as f32
    }

    pub fn items(&self, form: Form) -> Items {
        let p = pal();
        let mut items = Items::with_capacity(13);
        let x = self.user.loc.x;
        let w = self.user.size.w;
        let right = x + w;
        let label = self.value_size() * 0.88;
        let text = |text, size, color, x, mid, align| {
            (
                Item::Text {
                    text,
                    size,
                    color,
                    x,
                    mid,
                    align,
                },
                1.0,
            )
        };
        let pitch = self.clock_pitch;
        if pitch >= 1.0 {
            if crate::parts::figured() {
                items.push((
                    Item::Figures {
                        text: form.clock,
                        pitch,
                        color: p.lit,
                        x,
                        top: self.top,
                        align: Align::Left,
                    },
                    1.0,
                ));
            } else {
                items.push(text(
                    form.clock,
                    (5.6 * pitch) as f32,
                    p.white,
                    x,
                    self.top + px(3.5 * pitch),
                    Align::Left,
                ));
            }
            let mid = self.top + px(9.2 * pitch);
            if pitch * 3.0 >= f64::from(label) {
                items.push(text(form.date, label, p.dim, x, mid, Align::Left));
                if let Some((value, charging)) = form.battery {
                    let ink = if value <= 15 && !charging {
                        p.red
                    } else {
                        p.dim
                    };
                    items.push(text(
                        format!("{value}%"),
                        label,
                        ink,
                        right,
                        mid,
                        Align::Right,
                    ));
                }
            }
        }

        let login = form.session.is_some();
        let mut row = |rect: Rect, title: String, value| {
            let mid = rect.loc.y + self.row_h / 2;
            items.push(text(
                title.to_uppercase(),
                label,
                p.dim,
                x,
                mid,
                Align::Left,
            ));
            items.push(text(
                value,
                self.value_size(),
                p.white,
                right,
                mid,
                Align::EndWithin(2 * w / 3),
            ));
        };
        row(self.user, tr!("greeter-user"), form.user);
        if let Some(session) = form.session {
            row(self.session, tr!("greeter-session-label"), session);
        }

        let busy = matches!(form.feedback, Feedback::Busy(_));
        let y = self.password_top();
        items.push(text(
            tr!("lock-password").to_uppercase(),
            label,
            p.dim,
            x,
            y + self.row_h / 2,
            Align::Left,
        ));
        if let Some(layout) = form.layout {
            items.push(text(
                layout,
                self.value_size(),
                p.white,
                right,
                y + self.row_h / 2,
                Align::Right,
            ));
        }
        let dot = px(3.2 * self.u).clamp(1, (self.row_h / 2).max(1));
        let step = dot + px(2.6 * self.u);
        let count = form.typed.max(6).min((w / step).max(1) as usize);
        let colors = (0..count)
            .map(|i| {
                if i < form.typed {
                    p.lit
                } else if i == form.typed && !busy {
                    p.accent
                } else {
                    p.unlit
                }
            })
            .collect();
        let shake = px(form.shake * 1.5 * f64::from(dot));
        items.push((
            Item::Dots {
                rect: Rect::new(
                    (x + shake, y + self.row_h).into(),
                    (count as i32 * step, dot).into(),
                ),
                colors,
            },
            1.0,
        ));
        let note = match form.feedback {
            Feedback::Ready => None,
            Feedback::Busy(message) => Some((message, p.dim)),
            Feedback::Error(message) => Some((message, role(Role::GreeterWarn))),
        };
        if let Some((message, ink)) = note {
            items.push(text(
                message,
                label,
                ink,
                x,
                y + self.row_h + (self.row_h + dot) / 2,
                Align::StartWithin(w),
            ));
        }
        let action = if login {
            tr!("greeter-log-in")
        } else {
            tr!("lock-unlock")
        };
        items.push(text(
            action.to_uppercase(),
            self.value_size(),
            if busy { p.dim } else { p.on(p.lit) },
            x + w / 2,
            self.button.loc.y + self.row_h / 2,
            Align::Centre,
        ));
        items.push((
            Item::Bar {
                rect: self.button,
                color: if busy { role(Role::GreeterBusy) } else { p.lit },
            },
            1.0,
        ));
        items.push((
            Item::Solid {
                rect: self.view,
                color: role(Role::GreeterBg),
            },
            1.0,
        ));
        items
    }
}

pub const SHAKE: Duration = Duration::from_millis(450);

pub fn shake(at: Instant, now: Instant) -> f64 {
    let t =
        crate::motion::timed(now.saturating_duration_since(at).as_secs_f64()) / SHAKE.as_secs_f64();
    if t >= 1.0 {
        return 0.0;
    }
    (t * std::f64::consts::TAU * 3.0).sin() * (1.0 - t)
}
