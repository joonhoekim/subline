//! Dot matrix: a black card in every look, CPU in big dot numerals over a row of dots for its
//! last two minutes, tiles with ten-dot meters, and lines for the rest.

use smithay::utils::Rectangle;
use subline_i18n::tr;

use super::page::{Page, columns, named, rows_of, space_line, traffic};
use super::{
    Item, Series, Span,
    sheet::{Gauge, Level, Sheet, Value},
};
use crate::parts::figures::numeral_size;
use crate::providers::{HISTORY, Trends};
use crate::theme::{FONT_SMALL, RADIUS, RADIUS_LARGE, SPACE_L, SPACE_M, SPACE_S, SPACE_XS};

const CARD: [u8; 4] = [17, 18, 20, 255];
const UNLIT: [u8; 4] = [42, 43, 46, 255];
const LIT: [u8; 4] = [242, 242, 242, 255];
const QUIET: [u8; 4] = [160, 163, 170, 255];
/// The card is black in a light look too, whose own amber and red are too dark on it.
const NEAR: [u8; 4] = [229, 165, 10, 255];
const AT: [u8; 4] = [237, 51, 59, 255];
const HERO_PITCH: f64 = 8.0;
const HISTORY_DOTS: usize = 40;
const TILE_PITCH: f64 = 4.4;
/// A unit's dots beside its number's.
const UNIT: f64 = 0.5;
/// A line of small text with a little room around it.
const HEAD_H: i32 = 22;
const METER_DOTS: usize = 10;
/// A file system's dots, this far apart.
const SPACE_PITCH: i32 = 10;

fn lit(level: Level) -> [u8; 4] {
    match level {
        Level::Fine => LIT,
        Level::Near => NEAR,
        Level::At => AT,
    }
}

/// Lit from `UNLIT` towards `LIT` by `share` (0..1).
fn mix(share: f64) -> [u8; 4] {
    let s = share.clamp(0.0, 1.0);
    std::array::from_fn(|i| (UNLIT[i] as f64 + (LIT[i] as f64 - UNLIT[i] as f64) * s).round() as u8)
}

fn meter(n: usize, share: f64, level: Level) -> Vec<[u8; 4]> {
    let on = (share.clamp(0.0, 1.0) * n as f64).round() as usize;
    (0..n)
        .map(|k| if k < on { lit(level) } else { UNLIT })
        .collect()
}

/// A dot a stretch of the last two minutes, the newest at the right: as bright as the busiest
/// sample in it, coloured near the limit, dark with none.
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
            let Some(v) = busiest else { return UNLIT };
            match Level::cpu(v as f64 / 100.0) {
                // Full at half load, so that most of the row is dark when the machine is idle.
                Level::Fine => mix(v as f64 / 50.0),
                level => lit(level),
            }
        })
        .collect()
}

/// `value` in dot numerals from `x`, its bottom at `bottom`, dots `pitch` apart or as much
/// closer as fits it in `room`.
fn numeral(
    items: &mut Vec<Item>,
    value: &Value,
    pitch: f64,
    color: [u8; 4],
    (x, room): (i32, i32),
    bottom: i32,
) {
    // The dot font has no dash as long as the shell's.
    let number = if value.number == "—" {
        "--"
    } else {
        &value.number
    };
    let width = |pitch: f64| {
        let number = numeral_size(number, pitch).w + (pitch * 0.75).round() as i32;
        (number, number + numeral_size(value.unit, pitch * UNIT).w)
    };
    let full = width(pitch).1;
    let pitch = pitch * (room as f64 / full.max(1) as f64).min(1.0);
    items.push(Item::Numeral {
        text: number.to_owned(),
        pitch,
        color,
        x,
        bottom,
    });
    if !value.unit.is_empty() {
        items.push(Item::Numeral {
            text: value.unit.to_uppercase(),
            pitch: pitch * UNIT,
            color,
            x: x + width(pitch).0,
            bottom,
        });
    }
}

fn tile(page: &mut Page, g: &Gauge, x: i32, w: i32) -> i32 {
    let line = page.line_h();
    let value_h = numeral_size("0", TILE_PITCH).h;
    let (ix, room) = (x + SPACE_M, w - 2 * SPACE_M);
    let pitch = (room / METER_DOTS as i32).min(SPACE_L);
    let h = SPACE_M + 2 * line + SPACE_S + value_h + SPACE_M + pitch + SPACE_M;
    page.items.push(Item::Frame {
        rect: Rectangle::new((x, page.y).into(), (w, h).into()),
        radius: RADIUS,
        color: UNLIT,
    });
    let mut y = page.y + SPACE_M;
    for (text, color) in [(g.name.to_uppercase(), LIT), (g.about.clone(), QUIET)] {
        if !text.is_empty() {
            page.text(
                ix,
                room,
                y + line / 2,
                vec![Span::new(text, FONT_SMALL, color)],
                vec![],
            );
        }
        y += line;
    }
    y += SPACE_S + value_h;
    numeral(
        &mut page.items,
        &g.value,
        TILE_PITCH,
        lit(g.level),
        (ix, room),
        y,
    );
    page.items.push(Item::Dots {
        rect: Rectangle::new(
            (ix, y + SPACE_M).into(),
            (pitch * METER_DOTS as i32, pitch).into(),
        ),
        colors: meter(METER_DOTS, g.share.unwrap_or(0.0), g.level),
    });
    h
}

pub(super) fn layout(sheet: &Sheet, t: &Trends, page: Page) -> (i32, Vec<Item>) {
    let top = page.y - SPACE_XS;
    let mut page = page.inset(SPACE_S);
    page.y += SPACE_XS;
    let line = page.line_h();
    let (cpu, rest) = sheet.loads.split_first().expect("the CPU comes first");

    let hero_h = numeral_size("0", HERO_PITCH).h;
    page.y += hero_h;
    let half = page.inner / 2;
    numeral(
        &mut page.items,
        &cpu.gauge.value,
        HERO_PITCH,
        lit(cpu.gauge.level),
        (page.x, half),
        page.y,
    );
    page.text(
        page.x + half,
        page.inner - half,
        page.y - SPACE_S,
        vec![],
        named(&cpu.gauge.name, &cpu.gauge.about, QUIET),
    );
    page.y += SPACE_M;
    let pitch = page.inner / HISTORY_DOTS as i32;
    let w = pitch * HISTORY_DOTS as i32;
    page.items.push(Item::Dots {
        rect: Rectangle::new(
            (page.x + (page.inner - w) / 2, page.y).into(),
            (w, pitch).into(),
        ),
        colors: cpu_dots(t),
    });
    page.y += pitch + SPACE_L;

    let tiles: Vec<&Gauge> = rest.iter().map(|l| &l.gauge).chain(&sheet.vitals).collect();
    for row in rows_of(tiles.len(), page.cards_across()) {
        let across = columns(page.x, page.inner, row.len(), SPACE_S);
        let mut h = 0;
        for (g, (x, w)) in tiles[row].iter().zip(across) {
            h = tile(&mut page, g, x, w).max(h);
        }
        page.y += h + SPACE_S;
    }
    page.y += SPACE_XS;

    if !sheet.spaces.is_empty() {
        page.line(
            HEAD_H,
            vec![Span::new(
                tr!("monitor-storage").to_uppercase(),
                FONT_SMALL,
                QUIET,
            )],
            vec![],
        );
        let across = page.spaces_across(sheet.spaces.len());
        let columns: Vec<_> = columns(page.x, page.inner, across, SPACE_L).collect();
        for row in sheet.spaces.chunks(across) {
            for (s, &(x, w)) in row.iter().zip(&columns) {
                let (left, right) = space_line(s, LIT, QUIET);
                page.text(x, w, page.y + line / 2, left, right);
                let n = (w / SPACE_PITCH).max(1);
                page.items.push(Item::Dots {
                    rect: Rectangle::new(
                        (x, page.y + line + 2).into(),
                        (n * SPACE_PITCH, SPACE_PITCH).into(),
                    ),
                    colors: meter(n as usize, s.share, s.level),
                });
            }
            page.y += line + 2 + SPACE_PITCH + SPACE_S;
        }
        page.y += SPACE_XS;
    }
    for flow in &sheet.flows {
        page.line(
            HEAD_H,
            named(&flow.name, &flow.about, QUIET),
            traffic(&flow.now, FONT_SMALL, [LIT, QUIET]),
        );
    }
    let half: Vec<_> = columns(page.x, page.inner, 2, SPACE_L).collect();
    for pair in sheet.details.chunks(2) {
        for (d, &(x, w)) in pair.iter().zip(&half) {
            page.text(
                x,
                w,
                page.y + line / 2,
                vec![Span::new(&d.name, FONT_SMALL, QUIET)],
                vec![Span::new(&d.value, FONT_SMALL, lit(d.level))],
            );
        }
        page.y += line;
    }
    page.y += SPACE_M;
    let card = Item::Slab {
        rect: Rectangle::new(
            (page.x - SPACE_L, top).into(),
            (page.inner + 2 * SPACE_L, page.y - top).into(),
        ),
        radius: RADIUS_LARGE,
        color: CARD,
    };
    page.items.insert(0, card);
    page.y -= SPACE_S;
    page.done()
}
