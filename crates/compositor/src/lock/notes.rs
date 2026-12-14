//! Style B, notifications: the background picture darkened, the clock and date at the top left,
//! a card for each app with notifications (its icon, its name, how many or the last one's title
//! when `lock.notification_summary` asks for it, how long ago), and what plays with its controls,
//! which work without unlocking. Pulled up, the password field.

use smithay::utils::{Logical, Rectangle};
use subline_i18n::tr;

use super::{
    draw::{self, ACCENT, Align, FAINT, FG, Item, Items, MUTED, mid_of, px, svg, unit},
    model::{Model, minutes_seconds},
};
use crate::providers::MediaCommand;

const CARD: [u8; 4] = [35, 38, 45, 217];
const CARDS: usize = 3;

/// The media card and its three controls.
struct MediaCard {
    card: Rectangle<i32, Logical>,
    controls: [(Rectangle<i32, Logical>, MediaCommand); 3],
}

fn media_rects(view: Rectangle<i32, Logical>) -> MediaCard {
    let u = unit(view);
    let x = view.loc.x + px(6.0 * u);
    let card = Rectangle::new(
        (x, view.loc.y + px(0.58 * view.size.h as f64)).into(),
        (view.size.w - px(12.0 * u), px(17.0 * u)).into(),
    );
    let text_x = card.loc.x + px(3.4 * u) + px(11.0 * u) + px(3.0 * u);
    let size = px(5.0 * u);
    let top = card.loc.y + px(3.0 * u) + px(2.7 * u * 1.25) + px(2.4 * u * 1.25) + px(0.6 * u);
    let at = |i: i32| {
        Rectangle::new(
            (text_x + i * (size + px(3.0 * u)), top).into(),
            (size, size).into(),
        )
    };
    MediaCard {
        card,
        controls: [
            (at(0), MediaCommand::Previous),
            (at(1), MediaCommand::PlayPause),
            (at(2), MediaCommand::Next),
        ],
    }
}

/// Where a tap on the locked screen works the player, if one is shown.
pub fn media_hits(
    m: &Model,
    view: Rectangle<i32, Logical>,
) -> Vec<(Rectangle<i32, Logical>, MediaCommand)> {
    if m.media.is_none() || m.panel.reveal > 0.0 {
        return Vec::new();
    }
    media_rects(view).controls.into()
}

fn control(command: &MediaCommand, playing: bool, rect: Rectangle<i32, Logical>) -> Item {
    let fill = draw::rgb(FG);
    let body = match command {
        MediaCommand::Previous => format!(
            r#"<rect x="22" y="25" width="8" height="50" fill="{fill}"/><path d="M78 25 L34 50 L78 75 Z" fill="{fill}"/>"#
        ),
        MediaCommand::Next => format!(
            r#"<rect x="70" y="25" width="8" height="50" fill="{fill}"/><path d="M22 25 L66 50 L22 75 Z" fill="{fill}"/>"#
        ),
        _ if playing => format!(
            r#"<rect x="28" y="22" width="15" height="56" rx="3" fill="{fill}"/><rect x="57" y="22" width="15" height="56" rx="3" fill="{fill}"/>"#
        ),
        _ => format!(r#"<path d="M30 20 L80 50 L30 80 Z" fill="{fill}"/>"#),
    };
    let svg = format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="{w}" height="{h}" viewBox="0 0 100 100">{body}</svg>"#,
        w = rect.size.w,
        h = rect.size.h
    );
    Item::Picture {
        rect,
        svg,
        detail: 1.0,
    }
}

pub fn layout(m: &Model, view: Rectangle<i32, Logical>) -> Items {
    let u = unit(view);
    let reveal = m.panel.reveal.clamp(0.0, 1.0);
    let (away, near) = ((1.0 - reveal) as f32, reveal as f32);
    let h = view.size.h as f64;
    let x0 = view.loc.x + px(7.0 * u);
    let mut items = Vec::new();

    if near > 0.0 {
        let drop = px(6.0 * u * (1.0 - reveal));
        draw::status_row(&mut items, m, view, true, near);
        let (w, fh) = (px(62.0 * u), px(9.0 * u));
        let y = view.loc.y + px(0.14 * h) + drop;
        draw::field(
            &mut items,
            &m.panel,
            Rectangle::new(
                (view.loc.x + (view.size.w - w) / 2, y).into(),
                (w, fh).into(),
            ),
            u,
            ACCENT,
            near,
        );
    }

    if away > 0.0 {
        let lift = px(-8.0 * u * reveal);
        draw::status_row(&mut items, m, view, false, away);
        let mut y = view.loc.y + px(0.09 * h) + lift;
        let clock = 15.0 * u;
        items.push((
            Item::Text {
                text: m.clock.clone(),
                size: clock as f32,
                color: FG,
                x: x0,
                mid: y + px(clock / 2.0),
                align: Align::Left,
            },
            away,
        ));
        y += px(clock) + px(u);
        let date = 3.2 * u;
        items.push((
            Item::Text {
                text: m.date_words.clone(),
                size: date as f32,
                color: [235, 235, 235, 204],
                x: x0,
                mid: mid_of(y, date),
                align: Align::Left,
            },
            away,
        ));

        let (cx0, cw) = (view.loc.x + px(6.0 * u), view.size.w - px(12.0 * u));
        let (t, s, n) = (2.7 * u, 2.4 * u, 2.2 * u);
        let ch = px(6.0 * u) + px(t * 1.25) + px(s * 1.25);
        let mut y = view.loc.y + px(0.31 * h) + lift;
        for app in m.apps.iter().take(CARDS) {
            let card = Rectangle::new((cx0, y).into(), (cw, ch).into());
            let icon = Rectangle::new(
                (
                    card.loc.x + px(3.4 * u),
                    card.loc.y + (ch - px(6.0 * u)) / 2,
                )
                    .into(),
                (px(6.0 * u), px(6.0 * u)).into(),
            );
            let tx = icon.loc.x + icon.size.w + px(2.4 * u);
            let top = card.loc.y + px(3.0 * u);
            items.push((
                Item::Text {
                    text: app.ago.clone(),
                    size: n as f32,
                    color: FAINT,
                    x: card.loc.x + cw - px(3.4 * u),
                    mid: card.loc.y + ch / 2,
                    align: Align::Right,
                },
                away,
            ));
            items.push((
                Item::Text {
                    text: app.title.clone(),
                    size: t as f32,
                    color: FG,
                    x: tx,
                    mid: mid_of(top, t),
                    align: Align::Left,
                },
                away,
            ));
            let line = app
                .summary
                .clone()
                .unwrap_or_else(|| tr!("lock-note-count", count = app.read + app.new));
            items.push((
                Item::Text {
                    text: line,
                    size: s as f32,
                    color: MUTED,
                    x: tx,
                    mid: mid_of(top + px(t * 1.25), s),
                    align: Align::Left,
                },
                away,
            ));
            items.push((
                Item::Icon {
                    name: app.desktop.clone(),
                    initial: app.title.clone(),
                    rect: icon,
                },
                away,
            ));
            items.push((
                Item::Round {
                    rect: card,
                    radius: px(3.6 * u),
                    color: CARD,
                },
                away,
            ));
            y += ch + px(2.0 * u);
        }

        if let Some(media) = &m.media {
            let MediaCard { card, controls } = media_rects(view);
            let card = Rectangle::new((card.loc.x, card.loc.y + lift).into(), card.size);
            let art = Rectangle::new(
                (
                    card.loc.x + px(3.4 * u),
                    card.loc.y + (card.size.h - px(11.0 * u)) / 2,
                )
                    .into(),
                (px(11.0 * u), px(11.0 * u)).into(),
            );
            let tx = art.loc.x + art.size.w + px(3.0 * u);
            let top = card.loc.y + px(3.0 * u);
            items.push((
                Item::Text {
                    text: match (media.title.is_empty(), media.playing) {
                        (false, _) => media.title.clone(),
                        (true, true) => tr!("media-playing"),
                        (true, false) => tr!("media-paused"),
                    },
                    size: t as f32,
                    color: FG,
                    x: tx,
                    mid: mid_of(top, t),
                    align: Align::Left,
                },
                away,
            ));
            let mut detail = media.artist.clone();
            let at = match media.length {
                Some(len) => format!(
                    "{} / {}",
                    minutes_seconds(media.position),
                    minutes_seconds(len)
                ),
                None => minutes_seconds(media.position),
            };
            if !detail.is_empty() {
                detail.push_str(" · ");
            }
            detail.push_str(&at);
            items.push((
                Item::Text {
                    text: detail,
                    size: s as f32,
                    color: MUTED,
                    x: tx,
                    mid: mid_of(top + px(t * 1.25), s),
                    align: Align::Left,
                },
                away,
            ));
            for (rect, command) in &controls {
                let rect = Rectangle::new((rect.loc.x, rect.loc.y + lift).into(), rect.size);
                items.push((control(command, media.playing, rect), away));
            }
            let body = r##"<defs><linearGradient id="g" x1="0" y1="0" x2="1" y2="1"><stop offset="0" stop-color="#c64600"/><stop offset="1" stop-color="#f6d32d"/></linearGradient></defs><rect width="100%" height="100%" rx="18%" fill="url(#g)"/>"##;
            items.push((
                Item::Picture {
                    rect: art,
                    svg: svg(art.size, body),
                    detail: 0.5,
                },
                away,
            ));
            items.push((
                Item::Round {
                    rect: card,
                    radius: px(3.6 * u),
                    color: CARD,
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

    draw::backdrop(&mut items, view, 1.0);
    items
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lock::model::{Panel, model, tests::facts};

    #[test]
    fn a_card_for_each_app_with_how_many_unless_titles_are_asked_for() {
        subline_i18n::with_lang(subline_i18n::Lang::Ko, || {
            let view = Rectangle::new((0, 0).into(), (952, 1520).into());
            let items = layout(&model(&facts(), Panel::default()), view);
            let texts = draw::texts(&items);
            assert_eq!(
                texts[..9],
                [
                    "80%",
                    "09:41",
                    "10월 14일 수요일",
                    "2분",
                    "Discord",
                    "알림 2개",
                    "2분",
                    "Files",
                    "알림 1개"
                ]
            );
            assert!(
                texts.contains(&"Song Title".to_owned())
                    && texts.contains(&"Artist · 2:14 / 3:40".to_owned())
            );
            let untitled =
                draw::texts(&layout(&model(&facts().untitled(), Panel::default()), view));
            assert!(
                untitled.contains(&"재생 중".to_owned())
                    && untitled.contains(&"2:14 / 3:40".to_owned()),
                "without titles, that it plays and how far: {untitled:?}"
            );
            let mut f = facts();
            f.notes[0].summary = Some("새 메시지 2개".into());
            assert!(
                draw::texts(&layout(&model(&f, Panel::default()), view))
                    .contains(&"새 메시지 2개".to_owned())
            );
            let hits = media_hits(&model(&facts(), Panel::default()), view);
            assert_eq!(hits.len(), 3);
            assert!(hits.iter().all(|(r, _)| view.contains_rect(*r)));
        });
    }
}
