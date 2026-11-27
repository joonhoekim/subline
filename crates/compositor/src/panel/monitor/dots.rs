//! Dot matrix: a black card, CPU in big dot numerals over a row of dots for its last two minutes,
//! tiles with ten-dot meters, and a footer for the rest; red only for what is near its limit.

use smithay::utils::{Logical, Point, Rectangle};
use subline_i18n::tr;

use super::{
    CPU_LIMIT, Item, Level, MEMORY_LIMIT, Readings, STORAGE_LIMIT, Series, TEMPERATURE_LIMIT,
    battery_level, charge_word, of, of_parts,
};
use crate::parts::figures::numeral_size;
use crate::providers::{HISTORY, Trends};
use crate::theme::{SPACE_L, SPACE_S};
use crate::{
    look::pal,
    theme::{FONT_SMALL, RADIUS, RADIUS_LARGE},
};

const CARD: [u8; 4] = [17, 18, 20, 255];
const UNLIT: [u8; 4] = [42, 43, 46, 255];
const LIT: [u8; 4] = [242, 242, 242, 255];
const INSET: i32 = 6;
const HERO_PITCH: f64 = 8.0;
const UNIT_PITCH: f64 = 3.6;
const HISTORY_DOTS: usize = 40;
const TILE_PAD: i32 = 10;
const TILE_PITCH: f64 = 4.4;
const TILE_UNIT_PITCH: f64 = 2.4;
const LABEL: f32 = 11.0;
const LINE_H: i32 = 18;
const COL_GAP: i32 = 14;

fn lit(level: Level) -> [u8; 4] {
    if level > Level::Fine { pal().red } else { LIT }
}

/// Lit from `UNLIT` towards `LIT` by `share` (0..1).
fn mix(share: f64) -> [u8; 4] {
    let s = share.clamp(0.0, 1.0);
    std::array::from_fn(|i| (UNLIT[i] as f64 + (LIT[i] as f64 - UNLIT[i] as f64) * s).round() as u8)
}

/// A dot a stretch of the last two minutes, the newest at the right: as bright as the busiest
/// sample in it, red near the limit, dark with none.
fn cpu_dots(t: &Trends) -> Vec<[u8; 4]> {
    let per = HISTORY / HISTORY_DOTS;
    let n = Series::Cpu.len(t);
    (0..HISTORY_DOTS)
        .map(|d| {
            let back = (HISTORY_DOTS - 1 - d) * per;
            let busiest = (back..back + per)
                .filter(|k| *k < n)
                .map(|k| Series::Cpu.at(t, n - 1 - k))
                .filter(|v| !v.is_nan())
                .fold(None, |a: Option<f32>, v| Some(a.map_or(v, |a| a.max(v))));
            match busiest {
                None => UNLIT,
                Some(v) if Level::of(v as f64, CPU_LIMIT) > Level::Fine => pal().red,
                // Full at half load, so that most of the row is dark when the machine is idle.
                Some(v) => mix(v as f64 / 50.0),
            }
        })
        .collect()
}

/// `value` then `unit` in dot numerals from `x`, bottoms at `bottom`; where they end.
fn numeral(
    items: &mut Vec<Item>,
    value: &str,
    unit: &str,
    (big, small): (f64, f64),
    color: [u8; 4],
    x: i32,
    bottom: i32,
) -> i32 {
    items.push(Item::Numeral {
        text: value.to_owned(),
        pitch: big,
        color,
        x,
        bottom,
    });
    let mut end = x + numeral_size(value, big).w;
    if !unit.is_empty() {
        let at = end + (big * 0.75).round() as i32;
        items.push(Item::Numeral {
            text: unit.to_owned(),
            pitch: small,
            color,
            x: at,
            bottom,
        });
        end = at + numeral_size(unit, small).w;
    }
    end
}

struct Tile {
    label: String,
    value: String,
    unit: String,
    fraction: f64,
    level: Level,
}

pub(super) fn layout(
    r: &Readings,
    t: &Trends,
    loc: Point<i32, Logical>,
    width: i32,
) -> (i32, Vec<Item>) {
    let card_x = loc.x + INSET;
    let (x, inner) = (card_x + SPACE_L, width - 2 * (INSET + SPACE_L));
    let right = x + inner;
    let mut items = vec![Item::Fill {
        rect: Rectangle::default(),
        radius: RADIUS_LARGE,
        color: CARD,
    }];
    let top = loc.y + INSET / 2;
    let mut y = top + SPACE_L;

    let cpu = r.cpu.map(|p| p.round().min(999.0));
    let level = Level::of(cpu.unwrap_or(0.0), CPU_LIMIT);
    let hero_h = numeral_size("0", HERO_PITCH).h;
    let bottom = y + hero_h;
    numeral(
        &mut items,
        &cpu.map_or_else(|| "--".to_owned(), |p| format!("{p:02.0}")),
        "%",
        (HERO_PITCH, UNIT_PITCH),
        lit(level),
        x,
        bottom,
    );
    let label = std::iter::once("CPU".to_owned())
        .chain(r.cores_text())
        .collect::<Vec<_>>()
        .join(" · ")
        .to_uppercase();
    items.push(Item::Text {
        text: label,
        size: LABEL,
        color: pal().muted,
        x: right,
        mid: bottom - 6,
        right: true,
    });
    y = bottom + 14;

    let pitch = inner / HISTORY_DOTS as i32;
    let row = Rectangle::new(
        (x + (inner - pitch * HISTORY_DOTS as i32) / 2, y).into(),
        (pitch * HISTORY_DOTS as i32, pitch).into(),
    );
    items.push(Item::Dots {
        rect: row,
        colors: cpu_dots(t),
    });
    y += pitch + 16;

    let mut tiles = vec![match r.memory {
        Some((used, total)) => {
            let (u, _, unit) = of_parts(used, total);
            let fraction = used as f64 / total.max(1) as f64;
            Tile {
                label: tr!("monitor-memory"),
                value: u,
                unit: unit.to_owned(),
                fraction,
                level: Level::of(fraction, MEMORY_LIMIT),
            }
        }
        None => Tile {
            label: tr!("monitor-memory"),
            value: "--".into(),
            unit: String::new(),
            fraction: 0.0,
            level: Level::Fine,
        },
    }];
    if let Some(c) = r.hottest {
        tiles.push(Tile {
            label: tr!("monitor-temp-short"),
            value: format!("{c:.0}"),
            unit: "°C".into(),
            fraction: c / 100.0,
            level: Level::of(c, TEMPERATURE_LIMIT),
        });
    }
    if let Some(b) = &r.battery {
        tiles.push(Tile {
            label: tr!("monitor-battery"),
            value: format!("{:.0}", b.percent),
            unit: "%".into(),
            fraction: b.percent / 100.0,
            level: battery_level(b),
        });
    }
    let n = tiles.len() as i32;
    let tile_w = (inner - (n - 1) * SPACE_S) / n;
    let value_h = numeral_size("0", TILE_PITCH).h;
    let meter = (tile_w - 2 * TILE_PAD) / 10;
    let tile_h = TILE_PAD + 14 + 8 + value_h + 10 + meter + TILE_PAD;
    for (i, tile) in tiles.into_iter().enumerate() {
        let tx = x + i as i32 * (tile_w + SPACE_S);
        let rect = Rectangle::new((tx, y).into(), (tile_w, tile_h).into());
        items.push(Item::Fill {
            rect,
            radius: RADIUS - 2,
            color: UNLIT,
        });
        items.push(Item::Fill {
            rect: Rectangle::new((tx + 1, y + 1).into(), (tile_w - 2, tile_h - 2).into()),
            radius: RADIUS - 3,
            color: CARD,
        });
        let (ix, mut ty) = (tx + TILE_PAD, y + TILE_PAD);
        items.push(Item::Text {
            text: tile.label.to_uppercase(),
            size: LABEL,
            color: pal().muted,
            x: ix,
            mid: ty + 7,
            right: false,
        });
        ty += 14 + 8 + value_h;
        numeral(
            &mut items,
            &tile.value,
            &tile.unit,
            (TILE_PITCH, TILE_UNIT_PITCH),
            lit(tile.level),
            ix,
            ty,
        );
        ty += 10;
        let on = (tile.fraction.clamp(0.0, 1.0) * 10.0).round() as usize;
        let colors = (0..10)
            .map(|k| if k < on { lit(tile.level) } else { UNLIT })
            .collect();
        items.push(Item::Dots {
            rect: Rectangle::new((ix, ty).into(), (meter * 10, meter).into()),
            colors,
        });
    }
    y += tile_h + 12;

    let mut foot: Vec<(String, String, bool)> = Vec::new();
    if let Some((value, _)) = r.gpu_value() {
        foot.push(("GPU".into(), value, false));
    }
    let net = r
        .network
        .as_ref()
        .map_or_else(|| tr!("monitor-network"), |(name, ..)| name.clone());
    foot.push((net, r.network_value(), false));
    foot.push((tr!("monitor-disk"), r.disk_short(), false));
    if let Some((used, total)) = r.root {
        foot.push((
            "/".into(),
            of(used, total),
            Level::of(used as f64 / total.max(1) as f64, STORAGE_LIMIT) > Level::Fine,
        ));
    }
    if let Some(b) = &r.battery {
        foot.push((
            tr!("monitor-battery"),
            charge_word(b),
            battery_level(b) > Level::Fine,
        ));
    }
    for (name, c) in &r.sensors {
        foot.push((
            name.clone(),
            format!("{c:.0}°"),
            Level::of(*c, TEMPERATURE_LIMIT) > Level::Fine,
        ));
    }
    let half = (inner - COL_GAP) / 2;
    for pair in foot.chunks(2) {
        let mid = y + LINE_H / 2;
        for (k, (label, value, red)) in pair.iter().enumerate() {
            let left = x + k as i32 * (half + COL_GAP);
            items.push(Item::Text {
                text: label.to_uppercase(),
                size: LABEL,
                color: pal().muted,
                x: left,
                mid,
                right: false,
            });
            items.push(Item::Text {
                text: value.clone(),
                size: FONT_SMALL,
                color: if *red { pal().red } else { LIT },
                x: left + half,
                mid,
                right: true,
            });
        }
        y += LINE_H;
    }
    y += SPACE_L - 4;
    items[0] = Item::Fill {
        rect: Rectangle::new((card_x, top).into(), (width - 2 * INSET, y - top).into()),
        radius: RADIUS_LARGE,
        color: CARD,
    };
    (y + INSET - loc.y, items)
}
