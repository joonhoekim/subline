//! Gauge cards: CPU, memory, temperature and battery as rings on cards two by two, the rest as
//! rows with a small trend line.

use smithay::utils::{Logical, Point, Rectangle};
use subline_i18n::tr;

use super::{
    BAR_H, CPU_LIMIT, Item, Level, Line, MEMORY_LIMIT, Readings, STORAGE_LIMIT, Series,
    TEMPERATURE_LIMIT, battery_level, charge_word, of, of_parts, sensor_lines,
};
use crate::theme::{SPACE_L, SPACE_M, SPACE_S};
use crate::{
    look::pal,
    theme::{FONT_LABEL, FONT_SMALL, RADIUS},
};

const CARD_GAP: i32 = 10;
const CARD_H: i32 = 82;
const RING: i32 = 58;
const BIG: f32 = 20.0;
const ROW_H: i32 = 36;
const LABEL_W: i32 = 100;
/// Room kept at a row's right for its value.
const VALUE_W: i32 = 168;
const TREND_H: i32 = 18;
const CORES_H: i32 = 10;

struct Card {
    name: String,
    value: String,
    sub: String,
    fraction: f64,
    level: Level,
}

pub(super) fn layout(
    r: &Readings,
    accent: [u8; 4],
    loc: Point<i32, Logical>,
    width: i32,
) -> (i32, Vec<Item>) {
    let (x, inner) = (loc.x + SPACE_L, width - 2 * SPACE_L);
    let right = x + inner;
    let mut items = Vec::new();
    let mut y = loc.y + SPACE_S;
    let none = || "—".to_owned();

    let mut cards = vec![
        Card {
            name: "CPU".into(),
            value: r.cpu.map_or_else(none, |p| format!("{p:.0}%")),
            sub: r.cores_text().unwrap_or_default(),
            fraction: r.cpu.unwrap_or(0.0) / 100.0,
            level: Level::of(r.cpu.unwrap_or(0.0), CPU_LIMIT),
        },
        match r.memory {
            Some((used, total)) => {
                let (u, t, unit) = of_parts(used, total);
                let fraction = used as f64 / total.max(1) as f64;
                Card {
                    name: tr!("monitor-memory"),
                    value: format!("{u} {unit}"),
                    sub: tr!("monitor-of", total = format!("{t} {unit}")),
                    fraction,
                    level: Level::of(fraction, MEMORY_LIMIT),
                }
            }
            None => Card {
                name: tr!("monitor-memory"),
                value: none(),
                sub: String::new(),
                fraction: 0.0,
                level: Level::Fine,
            },
        },
    ];
    if let Some(c) = r.hottest {
        let sub = r
            .sensors
            .first()
            .map(|(n, _)| n.clone())
            .unwrap_or_default();
        cards.push(Card {
            name: tr!("monitor-temperature"),
            value: format!("{c:.0}°C"),
            sub,
            fraction: c / 100.0,
            level: Level::of(c, TEMPERATURE_LIMIT),
        });
    }
    if let Some(b) = &r.battery {
        cards.push(Card {
            name: tr!("monitor-battery"),
            value: format!("{:.0}%", b.percent),
            sub: charge_word(b),
            fraction: b.percent / 100.0,
            level: battery_level(b),
        });
    }
    let card_w = (inner - CARD_GAP) / 2;
    let rows = cards.len().div_ceil(2) as i32;
    for (i, card) in cards.into_iter().enumerate() {
        let (col, row) = ((i % 2) as i32, (i / 2) as i32);
        let rect = Rectangle::new(
            (x + col * (card_w + CARD_GAP), y + row * (CARD_H + CARD_GAP)).into(),
            (card_w, CARD_H).into(),
        );
        items.push(Item::Fill {
            rect,
            radius: RADIUS,
            color: pal().field_bg,
        });
        let ring = Rectangle::new(
            (rect.loc.x + SPACE_M, rect.loc.y + (CARD_H - RING) / 2).into(),
            (RING, RING).into(),
        );
        items.push(Item::Ring {
            rect: ring,
            fraction: card.fraction,
            color: card.level.color(accent),
        });
        let tx = ring.loc.x + RING + SPACE_M;
        let mid = rect.loc.y + CARD_H / 2;
        items.push(Item::Text {
            text: card.name,
            size: FONT_SMALL,
            color: pal().muted,
            x: tx,
            mid: mid - 20,
            right: false,
        });
        items.push(Item::Text {
            text: card.value,
            size: BIG,
            color: pal().white,
            x: tx,
            mid,
            right: false,
        });
        if !card.sub.is_empty() {
            items.push(Item::Text {
                text: card.sub,
                size: FONT_SMALL,
                color: pal().muted,
                x: tx,
                mid: mid + 20,
                right: false,
            });
        }
    }
    y += rows * (CARD_H + CARD_GAP) - 4;

    let trend = Rectangle::<i32, Logical>::new(
        (x + LABEL_W, 0).into(),
        (inner - LABEL_W - VALUE_W - 12, TREND_H).into(),
    );
    let mut first = true;
    let mut row =
        |items: &mut Vec<Item>, y: &mut i32, label: String, under: Option<String>| -> i32 {
            if !first {
                items.push(Item::Fill {
                    rect: Rectangle::new((x, *y).into(), (inner, 1).into()),
                    radius: 0,
                    color: pal().raised,
                });
            }
            first = false;
            let mid = *y + ROW_H / 2;
            match under {
                Some(under) => {
                    items.push(Item::Text {
                        text: label,
                        size: FONT_LABEL,
                        color: pal().muted,
                        x,
                        mid: mid - 8,
                        right: false,
                    });
                    items.push(Item::Text {
                        text: under,
                        size: FONT_SMALL,
                        color: pal().faint,
                        x,
                        mid: mid + 8,
                        right: false,
                    });
                }
                None => items.push(Item::Text {
                    text: label,
                    size: FONT_LABEL,
                    color: pal().muted,
                    x,
                    mid,
                    right: false,
                }),
            }
            *y += ROW_H;
            mid
        };
    let at = |mid: i32, h: i32| {
        Rectangle::new((trend.loc.x, mid - h / 2).into(), (trend.size.w, h).into())
    };
    let value = |items: &mut Vec<Item>, text: String, mid: i32| {
        items.push(Item::Text {
            text,
            size: FONT_LABEL,
            color: pal().white,
            x: right,
            mid,
            right: true,
        })
    };
    let line = |series, fill| Line {
        series,
        color: accent,
        fill,
    };

    let mid = row(&mut items, &mut y, "CPU".into(), None);
    items.push(Item::Chart {
        rect: at(mid, TREND_H),
        lines: vec![line(Series::Cpu, true)],
        grid: false,
    });
    if !r.cores.is_empty() {
        items.push(Item::Cores {
            rect: Rectangle::new(
                (right - VALUE_W, mid - CORES_H / 2).into(),
                (VALUE_W, CORES_H).into(),
            ),
            values: r.cores.clone(),
        });
    }
    if let Some((text, _)) = r.gpu_value() {
        let mid = row(&mut items, &mut y, "GPU".into(), None);
        items.push(Item::Chart {
            rect: at(mid, TREND_H),
            lines: vec![line(Series::Gpu, true)],
            grid: false,
        });
        value(&mut items, text, mid);
    }
    let mid = row(
        &mut items,
        &mut y,
        tr!("monitor-network"),
        r.network.as_ref().map(|(name, ..)| name.clone()),
    );
    items.push(Item::Chart {
        rect: at(mid, TREND_H),
        lines: vec![
            line(Series::Down, true),
            Line {
                series: Series::Up,
                color: pal().dim,
                fill: false,
            },
        ],
        grid: false,
    });
    value(&mut items, r.network_value(), mid);
    let mid = row(&mut items, &mut y, tr!("monitor-disk-io"), None);
    items.push(Item::Chart {
        rect: at(mid, TREND_H),
        lines: vec![line(Series::Disk, true)],
        grid: false,
    });
    value(&mut items, r.disk_short(), mid);
    if let Some((used, total)) = r.root {
        let mid = row(&mut items, &mut y, tr!("monitor-storage"), None);
        let fraction = used as f64 / total.max(1) as f64;
        items.push(Item::Bar {
            rect: at(mid, BAR_H),
            fraction,
            color: Level::of(fraction, STORAGE_LIMIT).color(accent),
        });
        value(&mut items, of(used, total), mid);
    }
    if r.sensors.len() > 1 {
        y = sensor_lines(&mut items, r, x, inner, y + 4);
    }
    (y + SPACE_L - loc.y, items)
}
