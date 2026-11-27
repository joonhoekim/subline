//! Graphs first: per metric two minutes as an area chart with the live value at the right, the
//! cores as a heat strip, and a closing line for what has no history.

use smithay::utils::{Logical, Point, Rectangle};
use subline_i18n::tr;

use super::{Item, Line, Readings, Series, of, of_parts, rate, sensor_lines};
use crate::theme::{SPACE_L, SPACE_M, SPACE_S};
use crate::{
    look::pal,
    theme::{FONT_BODY, FONT_LABEL, FONT_SMALL},
};

const HEAD_H: i32 = 24;
const CHART_H: i32 = 44;
const HEAT_H: i32 = 6;
const SECTION_GAP: i32 = 10;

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
    let mut first = true;
    let mut head = |items: &mut Vec<Item>,
                    y: &mut i32,
                    label: String,
                    parts: Vec<(String, f32, [u8; 4])>,
                    gap: i32| {
        if !first {
            items.push(Item::Fill {
                rect: Rectangle::new((x, *y).into(), (inner, 1).into()),
                radius: 0,
                color: pal().raised,
            });
            *y += SECTION_GAP;
        }
        first = false;
        let mid = *y + HEAD_H / 2;
        items.push(Item::Text {
            text: label,
            size: FONT_LABEL,
            color: pal().muted,
            x,
            mid,
            right: false,
        });
        if !parts.is_empty() {
            items.push(Item::Run {
                parts,
                gap,
                x: right,
                mid,
            });
        }
        *y += HEAD_H;
    };
    let chart = |items: &mut Vec<Item>, y: &mut i32, lines: Vec<Line>| {
        items.push(Item::Chart {
            rect: Rectangle::new((x, *y).into(), (inner, CHART_H).into()),
            lines,
            grid: true,
        });
        *y += CHART_H + SECTION_GAP;
    };
    let big = |text: String| (text, FONT_BODY + 2.0, pal().white);
    let small = |text: String| (text, FONT_SMALL, pal().muted);
    let legend = |text: String, color| (text, FONT_SMALL, color);

    head(
        &mut items,
        &mut y,
        "CPU".into(),
        vec![
            big(r.cpu.map_or_else(none, |p| format!("{p:.0}"))),
            small("%".into()),
        ],
        1,
    );
    chart(
        &mut items,
        &mut y,
        vec![Line {
            series: Series::Cpu,
            color: accent,
            fill: true,
        }],
    );
    if !r.cores.is_empty() {
        items.push(Item::Heat {
            rect: Rectangle::new((x, y - SECTION_GAP + 4).into(), (inner, HEAT_H).into()),
            values: r.cores.clone(),
            color: accent,
        });
        y += HEAT_H + 4;
    }

    let memory = match r.memory {
        Some((used, total)) => {
            let (u, t, unit) = of_parts(used, total);
            vec![big(u), small(format!(" / {t} {unit}"))]
        }
        None => vec![big(none())],
    };
    head(&mut items, &mut y, tr!("monitor-memory"), memory, 0);
    chart(
        &mut items,
        &mut y,
        vec![Line {
            series: Series::Memory,
            color: accent,
            fill: true,
        }],
    );

    let (title, parts) = match &r.network {
        Some((name, down, up)) => (
            tr!("monitor-network-named", name = name.as_str()),
            vec![
                legend(format!("↓ {}", rate(*down)), accent),
                legend(format!("↑ {}", rate(*up)), pal().amber),
            ],
        ),
        None => (
            tr!("monitor-network"),
            vec![legend(tr!("monitor-no-connection"), pal().muted)],
        ),
    };
    head(&mut items, &mut y, title, parts, SPACE_M);
    chart(
        &mut items,
        &mut y,
        vec![
            Line {
                series: Series::Down,
                color: accent,
                fill: true,
            },
            Line {
                series: Series::Up,
                color: pal().amber,
                fill: false,
            },
        ],
    );

    let disk = legend(r.disk_short(), pal().dim);
    match r.gpu_value() {
        Some((gpu, _)) => {
            head(
                &mut items,
                &mut y,
                tr!("monitor-gpu-disk"),
                vec![legend(gpu, accent), disk],
                SPACE_M,
            );
            chart(
                &mut items,
                &mut y,
                vec![
                    Line {
                        series: Series::Gpu,
                        color: accent,
                        fill: true,
                    },
                    Line {
                        series: Series::Disk,
                        color: pal().dim,
                        fill: false,
                    },
                ],
            );
        }
        None => {
            head(
                &mut items,
                &mut y,
                tr!("monitor-disk-io"),
                vec![disk],
                SPACE_M,
            );
            chart(
                &mut items,
                &mut y,
                vec![Line {
                    series: Series::Disk,
                    color: accent,
                    fill: true,
                }],
            );
        }
    }

    let mut closing = Vec::new();
    if let Some(c) = r.hottest {
        closing.push(format!("{c:.0}°C"));
    }
    if let Some(b) = &r.battery {
        closing.push(tr!("monitor-battery-state", state = super::charge(b)));
    }
    let storage = r
        .root
        .map(|(used, total)| tr!("monitor-storage-of", space = of(used, total)));
    if !closing.is_empty() || storage.is_some() {
        head(
            &mut items,
            &mut y,
            closing.join(" · "),
            storage.into_iter().map(small).collect(),
            0,
        );
    }
    if r.sensors.len() > 1 {
        y = sensor_lines(&mut items, r, x, inner, y + 2);
    }
    (y + SPACE_L - loc.y, items)
}
