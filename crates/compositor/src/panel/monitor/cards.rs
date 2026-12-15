//! Gauge cards: the loads as rings on a row of cards over their last two minutes, temperature and
//! battery on the next, then the disks and a row with a small trend for each of the rest.

use smithay::utils::{Logical, Rectangle, Size};
use subline_i18n::tr;

use super::page::{Page, TREND_H, columns, quiet, rows_of};
use super::{
    Item, Span, Trace,
    sheet::{Gauge, Sheet},
};
use crate::look::pal;
use crate::theme::{FONT_LABEL, FONT_SMALL, RADIUS, SPACE_M, SPACE_S};

const GAUGE_H: i32 = 82;
/// A ring beside its text, on a card as wide as half the page and on a narrower one.
const RING: i32 = 58;
const RING_SMALL: i32 = 44;
const WIDE: i32 = 200;
const BIG: f32 = 20.0;
const ROW_H: i32 = 36;
const LABEL_W: i32 = 100;
const CORES_H: i32 = 10;

fn card(page: &mut Page, x: i32, size: Size<i32, Logical>) {
    page.items.push(Item::Card {
        rect: Rectangle::new((x, page.y).into(), size),
        radius: RADIUS,
        color: pal().field_bg,
    });
}

/// `g` across the top of a card at `x`, `w` wide.
fn gauge(page: &mut Page, g: &Gauge, ink: [u8; 4], x: i32, w: i32) {
    let ring = if w >= WIDE { RING } else { RING_SMALL };
    page.items.push(Item::Ring {
        rect: Rectangle::new(
            (x + SPACE_M, page.y + (page.tall(GAUGE_H) - ring) / 2).into(),
            (ring, ring).into(),
        ),
        fraction: g.share.unwrap_or(0.0),
        color: g.level.color(ink),
    });
    let tx = x + SPACE_M + ring + SPACE_M;
    let room = x + w - SPACE_S - tx;
    let mid = page.y + page.tall(GAUGE_H) / 2;
    let apart = page.tall(20);
    for (text, size, color, down) in [
        (g.name.clone(), FONT_SMALL, quiet(), -apart),
        (g.value.text(), BIG, pal().white, 0),
        (g.about.clone(), FONT_SMALL, quiet(), apart),
    ] {
        if !text.is_empty() {
            page.text(
                tx,
                room,
                mid + down,
                vec![Span::new(text, size, color)],
                vec![],
            );
        }
    }
}

pub(super) fn layout(sheet: &Sheet, ink: [u8; 4], mut page: Page) -> (i32, Vec<Item>) {
    for row in rows_of(sheet.loads.len(), page.cards_across()) {
        let gauge_h = page.tall(GAUGE_H);
        let h = gauge_h + TREND_H + SPACE_M;
        let across = columns(page.x, page.inner, row.len(), SPACE_S);
        for (load, (x, w)) in sheet.loads[row].iter().zip(across) {
            card(&mut page, x, (w, h).into());
            gauge(&mut page, &load.gauge, ink, x, w);
            page.items.push(Item::Chart {
                rect: Rectangle::new(
                    (x + SPACE_M, page.y + gauge_h).into(),
                    (w - 2 * SPACE_M, TREND_H).into(),
                ),
                lines: vec![Trace::main(load.series, load.gauge.level.color(ink))],
            });
        }
        page.y += h + SPACE_S;
    }
    // One alone shares its row with the small readings, where they fit on a card.
    let (gauge_h, line) = (page.tall(GAUGE_H), page.line_h());
    let beside = sheet.vitals.len() == 1
        && page.cards_across() > 1
        && (1..=(gauge_h / line) as usize).contains(&sheet.details.len());
    for row in rows_of(sheet.vitals.len(), page.cards_across()) {
        let n = row.len() + beside as usize;
        let mut across = columns(page.x, page.inner, n, SPACE_S);
        for (g, (x, w)) in sheet.vitals[row].iter().zip(across.by_ref()) {
            card(&mut page, x, (w, gauge_h).into());
            gauge(&mut page, g, ink, x, w);
        }
        for (x, w) in across {
            card(&mut page, x, (w, gauge_h).into());
            let top = page.y + (gauge_h - sheet.details.len() as i32 * line) / 2;
            for (i, d) in sheet.details.iter().enumerate() {
                let mid = top + i as i32 * line + line / 2;
                page.detail(d, x + SPACE_M, w - 2 * SPACE_M, mid);
            }
        }
        page.y += gauge_h + SPACE_S;
    }
    page.spaces(sheet, ink);

    let (row_h, label_w) = (page.tall(ROW_H), page.tall(LABEL_W));
    if !sheet.cores.is_empty() {
        let mid = page.y + row_h / 2;
        label(&mut page, mid, &tr!("monitor-each-core"), "");
        page.items.push(Item::Cores {
            rect: Rectangle::new(
                (page.x + label_w, mid - CORES_H / 2).into(),
                (page.inner - label_w, CORES_H).into(),
            ),
            values: sheet.cores.clone(),
            color: ink,
        });
        page.y += row_h;
    }
    for (i, flow) in sheet.flows.iter().enumerate() {
        if i > 0 || !sheet.cores.is_empty() {
            page.divider();
        }
        let mid = page.y + row_h / 2;
        label(&mut page, mid, &flow.name, &flow.about);
        page.flow(flow, ink, mid, label_w, FONT_LABEL);
        page.y += row_h;
    }
    if !beside {
        page.details(&sheet.details);
    }
    page.done()
}

fn label(page: &mut Page, mid: i32, name: &str, under: &str) {
    let lift = if under.is_empty() { 0 } else { page.tall(8) };
    let w = page.tall(LABEL_W) - SPACE_S;
    page.text(
        page.x,
        w,
        mid - lift,
        vec![Span::new(name, FONT_LABEL, quiet())],
        vec![],
    );
    if !under.is_empty() {
        page.text(
            page.x,
            w,
            mid + lift,
            vec![Span::new(under, FONT_SMALL, quiet())],
            vec![],
        );
    }
}
