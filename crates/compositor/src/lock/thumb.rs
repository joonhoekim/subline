//! Style C, thumb: nearly black, the clock, the date and one line (how many notifications, the
//! battery, what is next today) low on the left where a thumb holding the tablet reaches.

use smithay::utils::{Logical, Rectangle};
use subline_i18n::tr;

use super::{
    draw::{ACCENT, Align, Item, Items, mid_of, px, unit},
    model::Model,
};

const NIGHT: [u8; 4] = [7, 8, 10, 255];
const CLOCK: [u8; 4] = [201, 204, 210, 255];
const SOFT: [u8; 4] = [139, 143, 151, 255];

/// "알림 3 · 80% · 10:30 디자인 리뷰".
fn line(m: &Model) -> String {
    let mut parts = vec![tr!("lock-notes-short", count = m.notes)];
    if let Some(b) = m.battery {
        parts.push(format!("{b}%"));
    }
    if let Some(next) = m.agenda.first() {
        parts.push(next.line());
    }
    parts.join("  ·  ")
}

pub fn layout(m: &Model, view: Rectangle<i32, Logical>) -> Items {
    let u = unit(view);
    let reveal = m.panel.reveal.clamp(0.0, 1.0);
    let away = (1.0 - reveal) as f32;
    let x0 = view.loc.x + px(7.0 * u);
    let bottom = view.loc.y + view.size.h;
    let mut items = Vec::new();

    if away > 0.0 {
        let sink = px(8.0 * u * reveal);
        let (clock, date, small) = (13.0 * u, 3.0 * u, 2.4 * u);
        let mut y = bottom - px(0.09 * view.size.h as f64) + sink;
        y -= px(small * 1.25);
        let dot = px(1.6 * u).max(2);
        let mid = mid_of(y, small);
        items.push((
            Item::Text {
                text: line(m),
                size: small as f32,
                color: SOFT,
                x: x0 + dot + px(2.2 * u),
                mid,
                align: Align::Left,
            },
            away,
        ));
        items.push((
            Item::Dots {
                rect: Rectangle::new((x0, mid - dot / 2).into(), (dot, dot).into()),
                colors: vec![ACCENT],
            },
            away,
        ));
        y -= px(3.0 * u) + px(date * 1.25);
        items.push((
            Item::Text {
                text: format!("{} · {}", m.weekday_short, m.month_day),
                size: date as f32,
                color: SOFT,
                x: x0,
                mid: mid_of(y, date),
                align: Align::Left,
            },
            away,
        ));
        y -= px(u) + px(clock);
        items.push((
            Item::Text {
                text: m.clock.clone(),
                size: clock as f32,
                color: CLOCK,
                x: x0,
                mid: y + px(clock / 2.0),
                align: Align::Left,
            },
            away,
        ));
    }

    items.push((
        Item::Solid {
            rect: view,
            color: NIGHT,
        },
        1.0,
    ));
    items
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lock::draw;
    use crate::lock::model::{Panel, model, tests::facts};

    #[test]
    fn low_on_the_left() {
        subline_i18n::with_lang(subline_i18n::Lang::Ko, || {
            let view = Rectangle::new((0, 0).into(), (952, 1520).into());
            let items = layout(&model(&facts(), Panel::default()), view);
            assert_eq!(
                draw::texts(&items),
                [
                    "알림 3  ·  80%  ·  10:30 디자인 리뷰",
                    "수 · 10월 14일",
                    "09:41"
                ]
            );
            assert_eq!(
                draw::texts(&layout(&model(&facts().untitled(), Panel::default()), view))[0],
                "알림 3  ·  80%  ·  10:30",
                "without titles, when the next event is"
            );
            for (item, _) in &items {
                if let Item::Text { mid, x, .. } = item {
                    assert!(*mid > 1000 && *x < 200, "low on the left: {item:?}");
                }
            }
        });
    }
}
