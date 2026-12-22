//! Style A, clock: the background picture, a big clock in the middle with the date and how many
//! notifications (only how many), and the hint to swipe up.

use smithay::utils::{Logical, Rectangle};
use subline_i18n::tr;

use super::{
    draw::{self, Align, FG, Item, Items, MUTED, mid_of, px, unit},
    model::Model,
};

pub fn layout(m: &Model, view: Rectangle<i32, Logical>) -> Items {
    let u = unit(view);
    let reveal = m.panel.reveal.clamp(0.0, 1.0);
    let (away, near) = ((1.0 - reveal) as f32, reveal as f32);
    let cx = view.loc.x + view.size.w / 2;
    let h = view.size.h as f64;
    let mut items = Vec::new();

    if away > 0.0 {
        let lift = px(-8.0 * u * reveal);
        draw::status_row(&mut items, m, view, false, away);
        let mut y = view.loc.y + px(0.15 * h) + lift;
        let clock = 22.0 * u;
        items.push((
            Item::Text {
                text: m.clock.clone(),
                size: clock as f32,
                color: FG,
                x: cx,
                mid: y + px(clock / 2.0),
                align: Align::Centre,
            },
            away,
        ));
        y += px(clock) + px(1.6 * u);
        let date = 3.4 * u;
        items.push((
            Item::Text {
                text: m.date_words.clone(),
                size: date as f32,
                color: [235, 235, 235, 204],
                x: cx,
                mid: mid_of(y, date),
                align: Align::Centre,
            },
            away,
        ));
        y += px(date * 1.25) + px(1.6 * u);
        if m.notes > 0 {
            let small = 2.4 * u;
            items.push((
                Item::Text {
                    text: tr!("lock-note-count", count = m.notes),
                    size: small as f32,
                    color: MUTED,
                    x: cx,
                    mid: mid_of(y, small),
                    align: Align::Centre,
                },
                away,
            ));
        }
        draw::hint(
            &mut items,
            view,
            tr!("lock-swipe-to-unlock"),
            MUTED,
            [235, 235, 235, 153],
            away,
        );
    }

    draw::backdrop(&mut items, view, near);
    items
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lock::model::{Panel, model, tests::facts};

    #[test]
    fn the_clock_in_the_middle_and_only_how_many_notifications() {
        subline_i18n::with_lang(subline_i18n::Lang::Ko, || {
            let view = Rectangle::new((0, 0).into(), (952, 1520).into());
            let items = layout(&model(&facts(), Panel::default()), view);
            let texts = draw::texts(&items);
            assert_eq!(
                texts,
                [
                    "80%",
                    "09:41",
                    "10월 14일 수요일",
                    "알림 3개",
                    "위로 밀어 풀기"
                ]
            );
        });
    }
}
