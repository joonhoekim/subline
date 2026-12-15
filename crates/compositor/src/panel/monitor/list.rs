//! The list: the loads with their last two minutes as bars, the disks, then a line for each of
//! the rest, traffic with a small trend.

use super::page::{BAR_H, Page, named, quiet};
use super::{Item, Series, sheet::Sheet};
use crate::look::pal;
use crate::theme::{FONT, SPACE_M, SPACE_S, SPACE_XS};

const ROW_H: i32 = 24;
/// Room for what traffic is named, its trend after it.
const LABEL_W: i32 = 128;
const SPARK_H: i32 = 32;
const CORES_H: i32 = 14;

pub(super) fn layout(sheet: &Sheet, ink: [u8; 4], mut page: Page) -> (i32, Vec<Item>) {
    let value = |text: String| vec![super::Span::new(text, FONT, pal().white)];
    for load in &sheet.loads {
        let g = &load.gauge;
        page.line(
            ROW_H,
            named(&g.name, &g.about, quiet()),
            value(g.value.text()),
        );
        let color = g.level.color(ink);
        match load.series {
            // Hardly moves in two minutes: how full it is says more.
            Series::Memory => {
                page.items.push(Item::Bar {
                    rect: page.strip(BAR_H),
                    fraction: g.share.unwrap_or(0.0),
                    color,
                });
                page.y += BAR_H;
            }
            Series::Cpu
            | Series::Gpu
            | Series::Down
            | Series::Up
            | Series::Read
            | Series::Write => {
                page.items.push(Item::Spark {
                    rect: page.strip(SPARK_H),
                    series: load.series,
                    color,
                });
                page.y += SPARK_H;
            }
        }
        if load.series == Series::Cpu && !sheet.cores.is_empty() {
            page.y += SPACE_XS;
            page.items.push(Item::Cores {
                rect: page.strip(CORES_H),
                values: sheet.cores.clone(),
                color: ink,
            });
            page.y += CORES_H;
        }
        page.y += SPACE_S;
    }
    page.spaces(sheet, ink);
    for flow in &sheet.flows {
        let (row_h, label_w) = (page.tall(ROW_H), page.tall(LABEL_W));
        let mid = page.y + row_h / 2;
        let name = named(&flow.name, &flow.about, quiet());
        page.text(page.x, label_w - SPACE_S, mid, name, vec![]);
        page.flow(flow, ink, mid, label_w, FONT);
        page.y += row_h;
    }
    for g in &sheet.vitals {
        page.line(
            ROW_H,
            named(&g.name, &g.about, quiet()),
            vec![super::Span::new(
                g.value.text(),
                FONT,
                g.level.color(pal().white),
            )],
        );
        page.items.push(Item::Bar {
            rect: page.strip(BAR_H),
            fraction: g.share.unwrap_or(0.0),
            color: g.level.color(ink),
        });
        page.y += BAR_H + SPACE_S;
    }
    page.details(&sheet.details);
    page.y -= SPACE_M - SPACE_S;
    page.done()
}
