//! Style D, glance: today at a look on dark grey: the clock with the date beside it, then tiles
//! for what is left of today, the battery and the notifications (how many, by app). Pulled up,
//! the person's initial and the password field.

use smithay::utils::{Logical, Rectangle};
use subline_i18n::tr;

use super::{
    draw::{self, ACCENT, Align, FG, Item, Items, MUTED, mid_of, px, unit},
    model::Model,
};

const TILE: [u8; 4] = [31, 34, 40, 255];
const TRACK: [u8; 4] = [56, 59, 66, 255];
const GREEN: [u8; 4] = [51, 209, 122, 255];
const RED: [u8; 4] = [224, 27, 36, 255];
const EVENTS: usize = 3;

pub fn layout(m: &Model, view: Rectangle<i32, Logical>) -> Items {
    let u = unit(view);
    let reveal = m.panel.reveal.clamp(0.0, 1.0);
    let (away, near) = ((1.0 - reveal) as f32, reveal as f32);
    let h = view.size.h as f64;
    let cx = view.loc.x + view.size.w / 2;
    let mut items = Vec::new();

    if near > 0.0 {
        let drop = px(6.0 * u * (1.0 - reveal));
        draw::status_row(&mut items, m, view, true, near);
        let mut y = view.loc.y + px(0.22 * h) + drop;
        let d = px(15.0 * u);
        draw::avatar(&mut items, m, cx, y, d, near);
        y += d + px(2.4 * u);
        let (w, fh) = (px(62.0 * u), px(9.0 * u));
        draw::field(
            &mut items,
            &m.panel,
            Rectangle::new((cx - w / 2, y).into(), (w, fh).into()),
            u,
            ACCENT,
            near,
        );
    }

    if away > 0.0 {
        let lift = px(-8.0 * u * reveal);
        draw::status_row(&mut items, m, view, false, away);
        let (x0, x1) = (
            view.loc.x + px(7.0 * u),
            view.loc.x + view.size.w - px(7.0 * u),
        );
        let top = view.loc.y + px(0.08 * h) + lift;
        let clock = 16.0 * u;
        items.push((
            Item::Text {
                text: m.clock.clone(),
                size: clock as f32,
                color: FG,
                x: x0,
                mid: top + px(clock / 2.0),
                align: Align::Left,
            },
            away,
        ));
        let date = 3.0 * u;
        let line = px(date * 1.4);
        let base = top + px(clock * 0.92);
        items.push((
            Item::Text {
                text: m.month_day.clone(),
                size: date as f32,
                color: [235, 235, 235, 204],
                x: x1,
                mid: base - line / 2,
                align: Align::Right,
            },
            away,
        ));
        items.push((
            Item::Text {
                text: m.weekday.clone(),
                size: date as f32,
                color: [235, 235, 235, 204],
                x: x1,
                mid: base - line - line / 2,
                align: Align::Right,
            },
            away,
        ));

        let (tx0, tw) = (view.loc.x + px(6.0 * u), view.size.w - px(12.0 * u));
        let (pad, gap) = (px(3.0 * u), px(2.4 * u));
        let (k, v, ev) = (2.2 * u, 4.6 * u, 2.6 * u);
        let row = px(4.0 * u);
        let mut y = view.loc.y + px(0.26 * h) + lift;

        let shown: Vec<_> = m.agenda.iter().take(EVENTS).collect();
        let lines = shown.len().max(1) as i32;
        let wide = Rectangle::new(
            (tx0, y).into(),
            (tw, 2 * pad + px(k * 1.25) + lines * (row + px(u))).into(),
        );
        let mut ty = wide.loc.y + pad;
        items.push((
            Item::Text {
                text: tr!("lock-today"),
                size: k as f32,
                color: MUTED,
                x: wide.loc.x + pad,
                mid: mid_of(ty, k),
                align: Align::Left,
            },
            away,
        ));
        ty += px(k * 1.25) + px(u);
        if shown.is_empty() {
            items.push((
                Item::Text {
                    text: tr!("lock-no-events"),
                    size: ev as f32,
                    color: MUTED,
                    x: wide.loc.x + pad,
                    mid: ty + row / 2,
                    align: Align::Left,
                },
                away,
            ));
        }
        for e in shown {
            let bar = Rectangle::new((wide.loc.x + pad, ty).into(), (px(u).max(2), row).into());
            items.push((
                Item::Bar {
                    rect: bar,
                    color: e.color,
                },
                away,
            ));
            let tx = bar.loc.x + bar.size.w + px(2.0 * u);
            items.push((
                Item::Text {
                    text: e.time.clone(),
                    size: (2.3 * u) as f32,
                    color: MUTED,
                    x: tx,
                    mid: ty + row / 2,
                    align: Align::Left,
                },
                away,
            ));
            if !e.title.is_empty() {
                items.push((
                    Item::Text {
                        text: e.title.clone(),
                        size: ev as f32,
                        color: FG,
                        x: tx + px(9.0 * u) + px(2.0 * u),
                        mid: ty + row / 2,
                        align: Align::Left,
                    },
                    away,
                ));
            }
            ty += row + px(u);
        }
        items.push((
            Item::Round {
                rect: wide,
                radius: px(3.4 * u),
                color: TILE,
            },
            away,
        ));
        y += wide.size.h + gap;

        let half = (tw - gap) / 2;
        let small_h = 2 * pad + px(k * 1.25) + px(u) + px(v * 1.25) + px(u) + px(k * 1.25);
        let tile = |x: i32| Rectangle::new((x, y).into(), (half, small_h).into());
        let value_mid =
            |t: Rectangle<i32, Logical>| t.loc.y + pad + px(k * 1.25) + px(u) + px(v * 1.25) / 2;
        let last_top = |t: Rectangle<i32, Logical>| {
            t.loc.y + pad + px(k * 1.25) + px(u) + px(v * 1.25) + px(u)
        };

        let battery = tile(tx0);
        items.push((
            Item::Text {
                text: tr!("lock-battery"),
                size: k as f32,
                color: MUTED,
                x: battery.loc.x + pad,
                mid: mid_of(battery.loc.y + pad, k),
                align: Align::Left,
            },
            away,
        ));
        let percent = m
            .battery
            .map_or_else(|| "--".to_owned(), |b| format!("{b}%"));
        items.push((
            Item::Text {
                text: percent,
                size: v as f32,
                color: FG,
                x: battery.loc.x + pad,
                mid: value_mid(battery),
                align: Align::Left,
            },
            away,
        ));
        let track = Rectangle::new(
            (battery.loc.x + pad, last_top(battery) + px(0.6 * u)).into(),
            (half - 2 * pad, px(1.2 * u).max(2)).into(),
        );
        if let Some(b) = m.battery.filter(|b| *b > 0) {
            let fill = Rectangle::new(
                track.loc,
                (
                    (track.size.w * b as i32 / 100).max(track.size.h),
                    track.size.h,
                )
                    .into(),
            );
            items.push((
                Item::Bar {
                    rect: fill,
                    color: if m.battery_low() { RED } else { GREEN },
                },
                away,
            ));
        }
        items.push((
            Item::Bar {
                rect: track,
                color: TRACK,
            },
            away,
        ));
        items.push((
            Item::Round {
                rect: battery,
                radius: px(3.4 * u),
                color: TILE,
            },
            away,
        ));

        let notes = tile(tx0 + half + gap);
        items.push((
            Item::Text {
                text: tr!("lock-notifications"),
                size: k as f32,
                color: MUTED,
                x: notes.loc.x + pad,
                mid: mid_of(notes.loc.y + pad, k),
                align: Align::Left,
            },
            away,
        ));
        items.push((
            Item::Text {
                text: m.notes.to_string(),
                size: v as f32,
                color: FG,
                x: notes.loc.x + pad,
                mid: value_mid(notes),
                align: Align::Left,
            },
            away,
        ));
        if !m.apps.is_empty() {
            items.push((
                Item::Text {
                    text: m.apps_line(),
                    size: k as f32,
                    color: MUTED,
                    x: notes.loc.x + pad,
                    mid: mid_of(last_top(notes), k),
                    align: Align::Left,
                },
                away,
            ));
        }
        items.push((
            Item::Round {
                rect: notes,
                radius: px(3.4 * u),
                color: TILE,
            },
            away,
        ));

        draw::hint(
            &mut items,
            view,
            tr!("lock-swipe-to-unlock"),
            MUTED,
            [235, 235, 235, 153],
            away,
        );
    }

    items.push((
        draw::gradient(view, [27, 30, 36, 255], [18, 20, 24, 255]),
        1.0,
    ));
    items
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lock::model::{Panel, model, tests::facts};

    #[test]
    fn today_the_battery_and_the_notifications_in_tiles() {
        subline_i18n::with_lang(subline_i18n::Lang::Ko, || {
            let view = Rectangle::new((0, 0).into(), (952, 1520).into());
            let texts = draw::texts(&layout(&model(&facts(), Panel::default()), view));
            assert_eq!(
                texts,
                [
                    "80%",
                    "09:41",
                    "10월 14일",
                    "수요일",
                    "오늘",
                    "10:30",
                    "디자인 리뷰",
                    "12:00",
                    "New York call",
                    "18:30",
                    "저녁 약속",
                    "배터리",
                    "80%",
                    "알림",
                    "3",
                    "Discord 2 · Files 1",
                    "위로 밀어 풀기"
                ]
            );
            let untitled =
                draw::texts(&layout(&model(&facts().untitled(), Panel::default()), view));
            assert_eq!(
                untitled[4..8],
                ["오늘", "10:30", "12:00", "18:30"],
                "without titles, when the events are"
            );
        });
    }
}
