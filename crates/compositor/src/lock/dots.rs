//! Style E, dots: black, the clock and numbers in the system tab's dot font, the battery as lit
//! dots in a row of 24, today as 24 hours lit where there are events and red at the hour now,
//! each app's notifications as dots (red for those that came while locked). Pulled up, a small
//! clock, PASSWORD and a dot for each character typed.

use smithay::utils::{Logical, Rectangle, Size};
use subline_i18n::tr;

use super::{
    draw::{Align, Item, Items},
    model::{Hour, Model},
};
use crate::parts::figures::numeral_size;

const LIT: [u8; 4] = [242, 242, 242, 255];
const UNLIT: [u8; 4] = [38, 38, 38, 255];
const RED: [u8; 4] = [215, 25, 33, 255];
const LABEL: [u8; 4] = [108, 108, 108, 255];
const SOFT: [u8; 4] = [140, 140, 140, 255];
/// The battery is red at or under this, discharging.
const LOW: u8 = 15;
const HOURS: usize = 24;
/// The most dots an app shows.
const APP_DOTS: usize = 9;

/// What it draws on `view`, each with its opacity.
pub fn layout(m: &Model, view: Rectangle<i32, Logical>) -> Items {
    // The study's units: a hundredth of the shorter side.
    let u = view.size.w.min(view.size.h) as f64 / 100.0;
    let px = |v: f64| v.round() as i32;
    let x0 = view.loc.x + px(7.0 * u);
    let inner = view.size.w - px(14.0 * u);
    let right = x0 + inner;
    let reveal = m.panel.reveal.clamp(0.0, 1.0);
    let mut items = Vec::new();

    let away = (1.0 - reveal) as f32;
    if away > 0.0 {
        let lift = px(-8.0 * u * reveal);
        let mut y = view.loc.y + px(0.10 * view.size.h as f64) + lift;
        let clock = 2.7 * u;
        items.push((
            Item::Numeral {
                text: m.clock.clone(),
                pitch: clock,
                color: LIT,
                x: x0,
                top: y,
                align: Align::Left,
            },
            away,
        ));
        y += numeral_size(&m.clock, clock).h + px(2.4 * u);
        items.push((
            Item::Numeral {
                text: m.date.clone(),
                pitch: 0.5 * u,
                color: SOFT,
                x: x0,
                top: y,
                align: Align::Left,
            },
            away,
        ));

        let mut y = view.loc.y + px(0.40 * view.size.h as f64) + lift;
        let value = 0.5 * u;
        let label_h = px(3.0 * u);
        let row = |items: &mut Vec<(Item, f32)>, y: &mut i32, label: String, value_text: String| {
            let mid = *y + label_h / 2;
            items.push((
                Item::Text {
                    text: label.to_uppercase(),
                    size: (2.2 * u) as f32,
                    color: LABEL,
                    x: x0,
                    mid,
                    align: Align::Left,
                },
                away,
            ));
            let top = mid - numeral_size(&value_text, value).h / 2;
            items.push((
                Item::Numeral {
                    text: value_text,
                    pitch: value,
                    color: LIT,
                    x: right,
                    top,
                    align: Align::Right,
                },
                away,
            ));
            *y += label_h + px(1.6 * u);
        };
        let pitch = inner / HOURS as i32;
        let dots_rect = |y: i32| {
            Rectangle::new(
                (x0 + (inner - pitch * HOURS as i32) / 2, y).into(),
                (pitch * HOURS as i32, pitch).into(),
            )
        };

        if let Some(percent) = m.battery {
            row(&mut items, &mut y, tr!("lock-battery"), percent.to_string());
            let lit = ((percent as f64 * HOURS as f64 / 100.0).round() as usize).min(HOURS);
            let color = if percent <= LOW && !m.charging {
                RED
            } else {
                LIT
            };
            items.push((
                Item::Dots {
                    rect: dots_rect(y),
                    colors: (0..HOURS)
                        .map(|i| if i < lit { color } else { UNLIT })
                        .collect(),
                },
                away,
            ));
            y += pitch + px(4.4 * u);
        }

        row(
            &mut items,
            &mut y,
            tr!("lock-today"),
            m.next.clone().unwrap_or_else(|| "--".into()),
        );
        let colors = m.hours.iter().map(|h| match h {
            Hour::Free => UNLIT,
            Hour::Busy => LIT,
            Hour::Now => RED,
        });
        items.push((
            Item::Dots {
                rect: dots_rect(y),
                colors: colors.collect(),
            },
            away,
        ));
        y += pitch + px(4.4 * u);

        row(
            &mut items,
            &mut y,
            tr!("lock-notifications"),
            m.notes.to_string(),
        );
        let (dot, gap) = (px(2.2 * u), px(0.9 * u));
        let mid = y + dot / 2;
        let mut x = x0;
        for app in &m.apps {
            let n = (app.new + app.read).min(APP_DOTS);
            let new = app.new.min(n);
            let w = n as i32 * (dot + gap);
            // Room for the dots and a few letters of the name, or it stops.
            if x + w + px(8.0 * u) > right {
                break;
            }
            let colors = (0..n).map(|i| if i < new { RED } else { LIT }).collect();
            items.push((
                Item::Dots {
                    rect: Rectangle::new((x, y).into(), (w, dot).into()),
                    colors,
                },
                away,
            ));
            x += w + px(u);
            items.push((
                Item::Text {
                    text: app.name.clone(),
                    size: (2.2 * u) as f32,
                    color: SOFT,
                    x,
                    mid,
                    align: Align::Left,
                },
                away,
            ));
            x += px(3.0 * u) + px(1.2 * u * app.name.chars().count() as f64);
        }
        if m.apps.is_empty() {
            items.push((
                Item::Dots {
                    rect: Rectangle::new((x0, y).into(), (dot + gap, dot).into()),
                    colors: vec![UNLIT],
                },
                away,
            ));
        }

        let bar = Size::from((px(14.0 * u), px(1.1 * u).max(2)));
        let bottom = view.loc.y + view.size.h - px(4.0 * u);
        let handle = Rectangle::new(
            (view.loc.x + (view.size.w - bar.w) / 2, bottom - bar.h).into(),
            bar,
        );
        items.push((
            Item::Bar {
                rect: handle,
                color: LIT,
            },
            0.35 * away,
        ));
        let mid = handle.loc.y - px(1.6 * u) - px(1.2 * u);
        items.push((
            Item::Text {
                text: tr!("lock-swipe-up").to_uppercase(),
                size: (2.1 * u) as f32,
                color: LABEL,
                x: view.loc.x + view.size.w / 2,
                mid,
                align: Align::Centre,
            },
            away,
        ));
    }

    panel(&mut items, m, view, x0, inner);
    items
}

/// Pulled up: a small clock, PASSWORD and a dot for each character, from `x0` across `inner`.
pub fn panel(items: &mut Items, m: &Model, view: Rectangle<i32, Logical>, x0: i32, inner: i32) {
    let u = view.size.w.min(view.size.h) as f64 / 100.0;
    let px = |v: f64| v.round() as i32;
    let reveal = m.panel.reveal.clamp(0.0, 1.0);
    let near = reveal as f32;
    if near > 0.0 {
        let drop = px(6.0 * u * (1.0 - reveal));
        let mut y = view.loc.y + px(0.14 * view.size.h as f64) + drop;
        let clock = 1.3 * u;
        items.push((
            Item::Numeral {
                text: m.clock.clone(),
                pitch: clock,
                color: LIT,
                x: x0,
                top: y,
                align: Align::Left,
            },
            near,
        ));
        y += numeral_size(&m.clock, clock).h + px(3.0 * u);
        let label_h = px(3.0 * u);
        items.push((
            Item::Text {
                text: tr!("lock-password").to_uppercase(),
                size: (2.2 * u) as f32,
                color: LABEL,
                x: x0,
                mid: y + label_h / 2,
                align: Align::Left,
            },
            near,
        ));
        y += label_h + px(3.0 * u);
        let (dot, gap) = (px(3.2 * u), px(2.6 * u));
        let fits = ((inner + gap) / (dot + gap)).max(1) as usize;
        let shown = m.panel.typed.max(6).min(fits);
        let lit = m.panel.typed.min(shown);
        let shake = px(m.panel.shake * 1.5 * dot as f64);
        let w = shown as i32 * (dot + gap);
        let colors = (0..shown)
            .map(|i| if i < lit { LIT } else { UNLIT })
            .collect();
        items.push((
            Item::Dots {
                rect: Rectangle::new((x0 + shake, y).into(), (w, dot).into()),
                colors,
            },
            near,
        ));
        y += dot + px(3.0 * u);
        if let Some(note) = &m.panel.note {
            items.push((
                Item::Text {
                    text: note.to_uppercase(),
                    size: (2.2 * u) as f32,
                    color: SOFT,
                    x: x0,
                    mid: y + label_h / 2,
                    align: Align::Left,
                },
                near,
            ));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lock::model::{Facts, Panel, model, tests::facts};

    fn rows(items: &Items) -> Vec<Vec<[u8; 4]>> {
        items
            .iter()
            .filter_map(|(i, _)| {
                if let Item::Dots { colors, .. } = i {
                    Some(colors.clone())
                } else {
                    None
                }
            })
            .collect()
    }

    #[test]
    fn the_locked_screen_is_dots_within_the_display() {
        subline_i18n::with_lang(subline_i18n::Lang::En, || {
            let view = Rectangle::new((0, 0).into(), (952, 1520).into());
            let items = layout(&model(&facts(), Panel::default()), view);
            let dots = rows(&items);
            assert_eq!(
                dots[0].iter().filter(|c| **c == LIT).count(),
                19,
                "80% of 24"
            );
            assert_eq!(dots[1].len(), 24);
            assert_eq!(dots[1][9], RED, "the hour now");
            assert_eq!(
                (0..24).filter(|&h| dots[1][h] == LIT).collect::<Vec<_>>(),
                [10, 12, 18]
            );
            assert_eq!(dots[2], [RED, RED], "discord's two, new");
            assert_eq!(dots[3], [LIT], "files' one, read");
            let texts: Vec<&str> = items
                .iter()
                .filter_map(|(i, _)| {
                    if let Item::Text { text, .. } = i {
                        Some(text.as_str())
                    } else {
                        None
                    }
                })
                .collect();
            assert_eq!(
                texts,
                [
                    "BATTERY",
                    "TODAY",
                    "NOTIFICATIONS",
                    "discord",
                    "files",
                    "SWIPE UP"
                ]
            );
            for (item, alpha) in &items {
                assert!(*alpha > 0.0);
                let inside = |r: Rectangle<i32, Logical>| view.contains_rect(r);
                match item {
                    Item::Dots { rect, .. } | Item::Bar { rect, .. } => {
                        assert!(inside(*rect), "{item:?}")
                    }
                    Item::Numeral { x, top, .. } | Item::Text { x, mid: top, .. } => assert!(
                        view.contains(smithay::utils::Point::from((*x, *top))),
                        "{item:?}"
                    ),
                    _ => {}
                }
            }
        });
    }

    #[test]
    fn pulled_up_it_shows_a_dot_for_each_character_and_low_battery_is_red() {
        subline_i18n::with_lang(subline_i18n::Lang::En, || {
            let view = Rectangle::new((0, 0).into(), (952, 1520).into());
            let low = Facts {
                battery: Some((10.0, false)),
                notes: vec![],
                ..facts()
            };
            let m = model(
                &low,
                Panel {
                    reveal: 1.0,
                    typed: 4,
                    ..Panel::default()
                },
            );
            let items = layout(&m, view);
            assert_eq!(
                rows(&items),
                [vec![LIT, LIT, LIT, LIT, UNLIT, UNLIT]],
                "only the panel when fully up"
            );
            let half = layout(
                &model(
                    &low,
                    Panel {
                        reveal: 0.5,
                        typed: 9,
                        ..Panel::default()
                    },
                ),
                view,
            );
            let dots = rows(&half);
            assert!(
                dots[0].iter().take(2).all(|c| *c == RED),
                "low and discharging"
            );
            assert_eq!(
                dots.last().unwrap().iter().filter(|c| **c == LIT).count(),
                9
            );
        });
    }
}
