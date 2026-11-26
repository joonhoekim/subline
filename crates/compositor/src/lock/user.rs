//! A style of one's own: the items its file lists, each where its anchor and offsets put it,
//! drawn from the same model as the built-in styles, and one of their unlock panels.

use smithay::utils::{Logical, Rectangle};
use subline_config::lock_style::{Background, Font, Kind, Panel, Style};

use super::{
    dots,
    draw::{self, Align, Item, Items, px, unit},
    model::{Hour, Model},
};
use crate::parts::figures::numeral_size;

const UNLIT: [u8; 4] = [38, 38, 38, 255];
const RED: [u8; 4] = [215, 25, 33, 255];
const APP_DOTS: usize = 9;

/// Text in the dot font is what it has: capitals, digits and a few signs.
fn dotted(text: &str) -> String {
    text.to_uppercase()
}

pub fn layout(style: &Style, m: &Model, view: Rectangle<i32, Logical>) -> Items {
    let u = unit(view);
    let side = u * 100.0;
    let reveal = m.panel.reveal.clamp(0.0, 1.0);
    let (away, near) = ((1.0 - reveal) as f32, reveal as f32);
    let mut items = Vec::new();

    if near > 0.0 {
        match style.panel {
            Panel::Dots => dots::panel(
                &mut items,
                m,
                view,
                view.loc.x + px(7.0 * u),
                view.size.w - px(14.0 * u),
            ),
            Panel::Field => {
                let drop = px(6.0 * u * (1.0 - reveal));
                draw::status_row(&mut items, m, view, true, near);
                let (w, fh) = (px(62.0 * u), px(9.0 * u));
                let y = view.loc.y + px(0.24 * view.size.h as f64) + drop;
                draw::field(
                    &mut items,
                    &m.panel,
                    Rectangle::new(
                        (view.loc.x + (view.size.w - w) / 2, y).into(),
                        (w, fh).into(),
                    ),
                    u,
                    style.accent,
                    near,
                );
            }
        }
    }

    if away > 0.0 {
        let lift = px(-8.0 * u * reveal);
        for item in &style.items {
            let ax = match item.anchor.h {
                -1 => view.loc.x + px(item.x * side),
                0 => view.loc.x + view.size.w / 2 + px(item.x * side),
                _ => view.loc.x + view.size.w - px(item.x * side),
            };
            let ay = lift
                + match item.anchor.v {
                    -1 => view.loc.y + px(item.y * side),
                    0 => view.loc.y + view.size.h / 2 + px(item.y * side),
                    _ => view.loc.y + view.size.h - px(item.y * side),
                };
            let align = match item.anchor.h {
                -1 => Align::Left,
                0 => Align::Centre,
                _ => Align::Right,
            };
            let height = item.size * side;
            // Where something `h` high starts, for its anchor.
            let top_of = |h: i32| match item.anchor.v {
                -1 => ay,
                0 => ay - h / 2,
                _ => ay - h,
            };
            let left_of = |w: i32| match item.anchor.h {
                -1 => ax,
                0 => ax - w / 2,
                _ => ax - w,
            };
            let text = |items: &mut Items, shell: String, dot: String| match item.font {
                Font::Shell => {
                    let mid = top_of(px(height * 1.25)) + px(height * 1.25) / 2;
                    items.push((
                        Item::Text {
                            text: shell,
                            size: height as f32,
                            color: item.color,
                            x: ax,
                            mid,
                            align,
                        },
                        away,
                    ));
                }
                Font::Dots => {
                    let pitch = height / 7.0;
                    let top = top_of(numeral_size(&dot, pitch).h);
                    items.push((
                        Item::Numeral {
                            text: dot,
                            pitch,
                            color: item.color,
                            x: ax,
                            top,
                            align,
                        },
                        away,
                    ));
                }
            };
            let row = |items: &mut Items, colors: Vec<[u8; 4]>| {
                let w = px(item.width * side);
                let h = px(height).max(1);
                let rect = Rectangle::new((left_of(w), top_of(h)).into(), (w, h).into());
                items.push((Item::Dots { rect, colors }, away));
            };
            match &item.kind {
                Kind::Clock => text(&mut items, m.clock.clone(), m.clock.clone()),
                Kind::Date => text(&mut items, m.date_words.clone(), m.date.clone()),
                Kind::Battery { row: false } => {
                    if let Some(b) = m.battery {
                        text(&mut items, format!("{b}%"), format!("{b}%"));
                    }
                }
                Kind::Battery { row: true } => {
                    if let Some(b) = m.battery {
                        let lit = ((b as f64 * 24.0 / 100.0).round() as usize).min(24);
                        let color = if m.battery_low() { RED } else { item.color };
                        row(
                            &mut items,
                            (0..24)
                                .map(|i| if i < lit { color } else { UNLIT })
                                .collect(),
                        );
                    }
                }
                Kind::Today => row(
                    &mut items,
                    m.hours
                        .iter()
                        .map(|h| match h {
                            Hour::Free => UNLIT,
                            Hour::Busy => item.color,
                            Hour::Now => RED,
                        })
                        .collect(),
                ),
                Kind::Next { title } => {
                    let time = m.next.clone().unwrap_or_else(|| "--".into());
                    let named = title
                        .then(|| m.agenda.iter().find(|a| Some(&a.time) == m.next.as_ref()))
                        .flatten();
                    let shell =
                        named.map_or_else(|| time.clone(), |a| format!("{} {}", a.time, a.title));
                    text(&mut items, shell.clone(), dotted(&shell));
                }
                Kind::Notifications { apps: false } => text(
                    &mut items,
                    subline_i18n::tr!("lock-notes-short", count = m.notes),
                    m.notes.to_string(),
                ),
                Kind::Notifications { apps: true } => {
                    let (dot, gap) = (px(height).max(2), px(height * 0.4));
                    let name_w = |n: &str| px(height * 0.55 * n.chars().count() as f64);
                    let width: i32 = m
                        .apps
                        .iter()
                        .map(|a| {
                            (a.read + a.new).min(APP_DOTS) as i32 * (dot + gap)
                                + px(u)
                                + name_w(&a.name)
                                + px(3.0 * u)
                        })
                        .sum();
                    let mut x = left_of(width);
                    let top = top_of(dot);
                    for app in &m.apps {
                        let n = (app.read + app.new).min(APP_DOTS);
                        let new = app.new.min(n);
                        let w = n as i32 * (dot + gap);
                        let colors = (0..n)
                            .map(|i| if i < new { RED } else { item.color })
                            .collect();
                        items.push((
                            Item::Dots {
                                rect: Rectangle::new((x, top).into(), (w, dot).into()),
                                colors,
                            },
                            away,
                        ));
                        x += w + px(u);
                        items.push((
                            Item::Text {
                                text: app.name.clone(),
                                size: height as f32,
                                color: item.color,
                                x,
                                mid: top + dot / 2,
                                align: Align::Left,
                            },
                            away,
                        ));
                        x += name_w(&app.name) + px(3.0 * u);
                    }
                }
                Kind::Text(t) => text(&mut items, t.clone(), dotted(t)),
            }
        }
    }

    match style.background {
        Background::Black => {}
        Background::Color => items.push((
            Item::Solid {
                rect: view,
                color: style.color,
            },
            1.0,
        )),
        Background::Wallpaper | Background::Dim => {
            if style.background == Background::Dim {
                items.push((
                    Item::Solid {
                        rect: view,
                        color: [0, 0, 0, 255],
                    },
                    0.45,
                ));
            }
            items.push((
                Item::Wallpaper {
                    rect: view,
                    instead: vec![Item::Solid {
                        rect: view,
                        color: [28, 31, 36, 255],
                    }],
                },
                1.0,
            ));
        }
    }
    items
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lock::model::{Panel, model, tests::facts};

    #[test]
    fn items_go_where_their_anchors_say() {
        subline_i18n::with_lang(subline_i18n::Lang::Ko, || {
            let style = subline_config::lock_style::parse(
                "font = \"dots\"\n[[item]]\nkind = \"clock\"\nanchor = \"bottom-left\"\nx = 0.1\ny = 0.1\nsize = 0.07\n[[item]]\nkind = \"date\"\nfont = \"shell\"\nanchor = \"top-right\"\n[[item]]\nkind = \"today\"\nanchor = \"center\"\n[[item]]\nkind = \"notifications\"\nform = \"apps\"\n[[item]]\nkind = \"text\"\ntext = \"hi\"\n",
            )
            .unwrap();
            let view = Rectangle::new((0, 0).into(), (1000, 1600).into());
            let items = layout(&style, &model(&facts(), Panel::default()), view);
            let Item::Numeral { x, top, pitch, .. } = &items[0].0 else {
                panic!("{:?}", items[0])
            };
            assert_eq!(
                (*x, *top + (7.0 * pitch).ceil() as i32),
                (100, 1500),
                "its bottom left 0.1 in from the corner"
            );
            let Item::Text { x, align, text, .. } = &items[1].0 else {
                panic!()
            };
            assert_eq!(
                (*x, *align, text.as_str()),
                (1000, Align::Right, "10월 14일 수요일")
            );
            let Item::Dots { rect, colors } = &items[2].0 else {
                panic!()
            };
            assert_eq!(
                (rect.loc.x + rect.size.w / 2, colors.len(), colors[9]),
                (500, 24, RED)
            );
            assert!(
                draw::texts(&items).contains(&"HI".to_owned()),
                "the dot font in capitals"
            );
            assert!(draw::texts(&items).contains(&"discord".to_owned()));
        });
    }
}
