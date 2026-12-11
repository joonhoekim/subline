//! The system tab: the machine at a glance, from the monitor's samples. What it tells is one
//! sheet (`sheet`); the styles lay it out: the list, gauge cards, or dot matrix.

mod cards;
mod dots;
pub(crate) mod figure;
mod list;
mod page;
mod scroll;
mod sheet;

use std::path::PathBuf;

use smithay::utils::{Logical, Point, Rectangle, Size};

use super::{PageKit, Panel};
use crate::look::{contrast, pal, straight};
use crate::providers::Trends;
use crate::{
    render::ShellElement,
    surfaces::{Cx, Draw},
    text::Paint,
};
use page::Page;
pub use scroll::MonitorView;
use sheet::Sheet;

const SPARK_STEP: i32 = 4;
const SPARK_BAR: i32 = 3;
const CORE_GAP: i32 = 2;
/// The narrowest a core's bar gets; more cores than fit share bars.
const CORE_MIN: i32 = 2;
/// The least room between the text at a line's left and at its right.
const TEXT_GAP: i32 = 8;
/// The least an accent stands out from the ground to be drawn in lines and bars (WCAG's for
/// graphics); below it the look's lit colour is.
const DISTINCT: f64 = 3.0;

/// A series of the trends, as a chart reads it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(super) enum Series {
    Cpu,
    Memory,
    Gpu,
    Down,
    Up,
    Read,
    Write,
}

/// The least top a rate chart has, so that a quiet line lies low.
const RATE_FLOOR: f32 = 64.0 * 1024.0;

impl Series {
    fn len(self, t: &Trends) -> usize {
        t.cpu.len()
    }

    fn at(self, t: &Trends, i: usize) -> f32 {
        match self {
            Self::Cpu => t.cpu.get(i),
            Self::Memory => t.memory.get(i),
            Self::Gpu => t.gpu.get(i),
            Self::Down => t.down.get(i),
            Self::Up => t.up.get(i),
            Self::Read => t.read.get(i),
            Self::Write => t.write.get(i),
        }
    }

    /// The chart's top: the most there is, or the largest reading kept for rates, the same for
    /// both ways.
    fn max(self, t: &Trends) -> f64 {
        match self {
            Self::Cpu => 100.0,
            Self::Memory => 1.0,
            Self::Gpu if t.gpu_share => 1.0,
            Self::Gpu => t.gpu.max().max(0.1) as f64,
            Self::Down | Self::Up => t.down.max().max(t.up.max()).max(RATE_FLOOR) as f64,
            Self::Read | Self::Write => t.read.max().max(t.write.max()).max(RATE_FLOOR) as f64,
        }
    }
}

/// One line of a chart.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct Trace {
    series: Series,
    color: [u8; 4],
    fill: bool,
}

impl Trace {
    fn main(series: Series, color: [u8; 4]) -> Self {
        Self {
            series,
            color,
            fill: true,
        }
    }

    /// Traffic both ways: the first filled, the second a line alone, in the colour its rate has.
    fn ways([first, second]: [Series; 2], ink: [u8; 4]) -> Vec<Self> {
        vec![
            Self::main(first, ink),
            Self {
                series: second,
                color: pal().dim,
                fill: false,
            },
        ]
    }
}

/// How the tab is drawn: `panel.system_style`, the look's own (`[look.<name>] system`) or, with
/// `follow`, what the look file says.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Style {
    List,
    Cards,
    Dots,
}

impl Style {
    fn of(settings: &subline_config::Settings) -> Self {
        match settings.choice("panel.system_style") {
            "cards" => Self::Cards,
            "dots" => Self::Dots,
            "list" => Self::List,
            _ => match crate::look::current().system {
                crate::look::System::List => Self::List,
                crate::look::System::Cards => Self::Cards,
                crate::look::System::Dots => Self::Dots,
            },
        }
    }
}

/// A piece of text in one size and colour, `gap` after the one before it.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct Span {
    text: String,
    size: f32,
    color: [u8; 4],
    gap: i32,
}

impl Span {
    fn new(text: impl Into<String>, size: f32, color: [u8; 4]) -> Self {
        Self {
            text: text.into(),
            size,
            color,
            gap: 0,
        }
    }

    fn after(self, gap: i32) -> Self {
        Self { gap, ..self }
    }
}

/// Something the tab draws. Its colours are as the look gives them, multiplied by their alpha.
#[derive(Debug, Clone, PartialEq)]
enum Item {
    /// A line of text in the `w` from `x`, centred on `mid`: what is at the right whole, then as
    /// much of what is at the left as there is room for.
    Text {
        x: i32,
        w: i32,
        mid: i32,
        left: Vec<Span>,
        right: Vec<Span>,
    },
    Bar {
        rect: Rectangle<i32, Logical>,
        fraction: f64,
        color: [u8; 4],
    },
    Spark {
        rect: Rectangle<i32, Logical>,
        series: Series,
        color: [u8; 4],
    },
    Cores {
        rect: Rectangle<i32, Logical>,
        values: Vec<f64>,
        color: [u8; 4],
    },
    Ring {
        rect: Rectangle<i32, Logical>,
        fraction: f64,
        color: [u8; 4],
    },
    /// Lines over the last two minutes.
    Chart {
        rect: Rectangle<i32, Logical>,
        lines: Vec<Trace>,
    },
    Fill {
        rect: Rectangle<i32, Logical>,
        color: [u8; 4],
    },
    /// A card as the look has them, behind the rest.
    Card {
        rect: Rectangle<i32, Logical>,
        radius: i32,
        color: [u8; 4],
    },
    /// A rounded shape the look does not outline, behind the rest.
    Slab {
        rect: Rectangle<i32, Logical>,
        radius: i32,
        color: [u8; 4],
    },
    /// An outline alone.
    Frame {
        rect: Rectangle<i32, Logical>,
        radius: i32,
        color: [u8; 4],
    },
    /// Dot-matrix text from `x`, its bottom at `bottom`, dots `pitch` apart.
    Numeral {
        text: String,
        pitch: f64,
        color: [u8; 4],
        x: i32,
        bottom: i32,
    },
    Dots {
        rect: Rectangle<i32, Logical>,
        colors: Vec<[u8; 4]>,
    },
}

impl Item {
    /// About where it is; of text the room it has, as tall as its size.
    fn rect(&self) -> Rectangle<i32, Logical> {
        match self {
            Self::Text {
                x,
                w,
                mid,
                left,
                right,
            } => {
                let h = left
                    .iter()
                    .chain(right)
                    .map(|s| s.size.ceil() as i32)
                    .max()
                    .unwrap_or(0);
                Rectangle::new((*x, mid - h / 2).into(), (*w, h).into())
            }
            Self::Numeral {
                text,
                pitch,
                x,
                bottom,
                ..
            } => {
                let size = crate::parts::figures::numeral_size(text, *pitch);
                Rectangle::new((*x, bottom - size.h).into(), size)
            }
            Self::Bar { rect, .. }
            | Self::Spark { rect, .. }
            | Self::Cores { rect, .. }
            | Self::Ring { rect, .. }
            | Self::Chart { rect, .. }
            | Self::Fill { rect, .. }
            | Self::Card { rect, .. }
            | Self::Slab { rect, .. }
            | Self::Frame { rect, .. }
            | Self::Dots { rect, .. } => *rect,
        }
    }
}

/// The tab's height and what it draws, top-left at `loc`.
fn layout(sheet: &Sheet, t: &Trends, style: Style, page: Page) -> (i32, Vec<Item>) {
    let ink = ink();
    match style {
        Style::List => list::layout(sheet, ink, page),
        Style::Cards => cards::layout(sheet, ink, page),
        Style::Dots => dots::layout(sheet, t, page),
    }
}

/// What rings, bars and lines are drawn in: the accent, where it can be told from the ground.
fn ink() -> [u8; 4] {
    let p = pal();
    if contrast(p.accent, p.ground) >= DISTINCT {
        p.accent
    } else {
        p.lit
    }
}

fn laid_out(cx: &Cx, kit: &PageKit, loc: Point<i32, Logical>, width: i32) -> (i32, Vec<Item>) {
    let sensors = cx
        .settings
        .chosen::<subline_config::Sensors>("monitor.sensors")
        == subline_config::Sensors::Auto;
    let home = std::env::var_os("HOME").map(PathBuf::from);
    let sheet = Sheet::of(
        kit.providers.monitor.as_ref(),
        kit.providers.battery,
        sensors,
        home.as_deref(),
    );
    let style = Style::of(cx.settings);
    let text = cx.settings.number("appearance.text_scale");
    let page = Page::new(loc, width, text);
    layout(&sheet, &kit.providers.trends, style, page)
}

/// All of the page's height, though less of it may show.
fn full_h(cx: &Cx, kit: &PageKit) -> i32 {
    let width = crate::notify::notes_width(cx.viewport);
    laid_out(cx, kit, Point::default(), width).0
}

pub(super) fn size(cx: &Cx, kit: &PageKit, max_h: i32) -> Size<i32, Logical> {
    let width = crate::notify::notes_width(cx.viewport);
    (width, full_h(cx, kit).min(max_h)).into()
}

/// A span where it is drawn: what of its text there is room for, from `x`.
#[derive(Debug, Clone, PartialEq)]
struct Placed {
    text: String,
    size: f32,
    color: [u8; 4],
    x: i32,
    extent: Size<i32, Logical>,
}

/// A line's text in the `w` from `x`, never one piece over another.
fn placed(paint: &mut Paint, (x, w): (i32, i32), left: &[Span], right: &[Span]) -> Vec<Placed> {
    fn fitted(paint: &mut Paint, spans: &[Span], room: i32) -> (Vec<Placed>, i32) {
        let (mut out, mut used) = (Vec::new(), 0);
        for s in spans {
            let at = if out.is_empty() { 0 } else { used + s.gap };
            let text = paint.fit(&s.text, s.size, room - at);
            let extent = paint.measure(&text, s.size, crate::text::LINE);
            if at + extent.w > room || text == "…" {
                break;
            }
            used = at + extent.w;
            out.push(Placed {
                text,
                size: s.size,
                color: s.color,
                x: at,
                extent,
            });
        }
        (out, used)
    }
    let (mut ends, used) = fitted(paint, right, w);
    for p in &mut ends {
        p.x += x + w - used;
    }
    let room = if used > 0 { w - used - TEXT_GAP } else { w };
    let (mut starts, _) = fitted(paint, left, room);
    for p in &mut starts {
        p.x += x;
    }
    starts.extend(ends);
    starts
}

impl Panel {
    pub(super) fn monitor_elements<R>(
        &mut self,
        cx: &mut Cx,
        kit: &mut PageKit,
        draw: &mut Draw<R>,
        rect: Rectangle<i32, Logical>,
    ) -> Vec<ShellElement<R>>
    where
        R: crate::bake::Bake,
    {
        let scroll = self.monitor_scrolled(cx, kit, rect);
        let loc = rect.loc - Point::from((0, scroll));
        let (full, mut items) = laid_out(cx, kit, loc, rect.size.w);
        if full <= rect.size.h && scroll == 0 {
            return elements(draw, &kit.providers.trends, items);
        }
        // Text stands a little over and under its size.
        let margin = crate::theme::SPACE_M;
        items.retain(|i| {
            let r = i.rect();
            r.loc.y + r.size.h + margin > rect.loc.y && r.loc.y - margin < rect.loc.y + rect.size.h
        });
        let clip = self.clip.unwrap_or(rect).intersection(rect).unwrap_or(rect);
        crate::draw::cropped(
            elements(draw, &kit.providers.trends, items),
            clip.to_physical_precise_round(draw.scale),
            draw.scale,
        )
    }
}

fn elements<R>(draw: &mut Draw<R>, trends: &Trends, items: Vec<Item>) -> Vec<ShellElement<R>>
where
    R: crate::bake::Bake,
{
    let Draw {
        renderer,
        paint,
        scale,
        ..
    } = draw;
    let (renderer, scale) = (&mut **renderer, *scale);
    // Front to back: text and pictures, then the tracks under fills, then the shapes behind.
    let mut front = Vec::new();
    let mut middle = Vec::new();
    let mut back: Vec<Vec<ShellElement<R>>> = Vec::new();
    for item in items {
        match item {
            Item::Text {
                x,
                w,
                mid,
                left,
                right,
            } => {
                let line = placed(paint, (x, w), &left, &right);
                let tallest = line.iter().map(|p| p.extent.h).max().unwrap_or(0);
                let bottom = mid + tallest / 2;
                for p in line {
                    // Smaller text sits a little up from the line, as on its own baseline.
                    let lift = (tallest - p.extent.h) / 5;
                    let at = Point::from((p.x, bottom - p.extent.h - lift));
                    front.extend(
                        paint
                            .label(&p.text, p.size, p.color, scale)
                            .shell(renderer, at, scale, 1.0),
                    );
                }
            }
            Item::Bar {
                rect,
                fraction,
                color,
            } => {
                let w = (rect.size.w as f64 * fraction.clamp(0.0, 1.0)).round() as i32;
                if w > 0 {
                    let fill = Size::from((w.max(rect.size.h), rect.size.h));
                    front.extend(
                        paint
                            .rounded(fill, rect.size.h / 2, color, scale)
                            .shell(renderer, rect.loc, scale, 1.0),
                    );
                }
                middle.extend(
                    paint
                        .rounded(rect.size, rect.size.h / 2, pal().track, scale)
                        .shell(renderer, rect.loc, scale, 1.0),
                );
            }
            Item::Spark {
                rect,
                series,
                color,
            } => {
                let values = (0..series.len(trends))
                    .map(|i| series.at(trends, i) as f64)
                    .filter(|v| !v.is_nan());
                let max = series.max(trends);
                let bars = crate::draw::spark_bars(values, max, rect, SPARK_STEP, SPARK_BAR);
                front.extend(crate::draw::spark(paint, renderer, &bars, color, scale));
                middle.extend(
                    paint
                        .rounded(rect.size, crate::parts::radius(6), pal().field_bg, scale)
                        .shell(renderer, rect.loc, scale, 1.0),
                );
            }
            Item::Cores {
                rect,
                values,
                color,
            } => {
                for (cell, v) in core_cells(rect, &values) {
                    let w = cell.size.w;
                    let bars = crate::draw::spark_bars([v].into_iter(), 1.0, cell, w, w);
                    front.extend(crate::draw::spark(paint, renderer, &bars, color, scale));
                    middle.extend(
                        paint
                            .rounded(cell.size, 2.min(w / 2), pal().track, scale)
                            .shell(renderer, cell.loc, scale, 1.0),
                    );
                }
            }
            Item::Ring {
                rect,
                fraction,
                color,
            } => {
                let track = straight(pal().track);
                let key = figure::ring_key(rect.size, fraction, color, track);
                let label = paint.figure(key, scale, || {
                    figure::ring(rect.size, fraction, color, track, scale)
                });
                front.extend(label.shell(renderer, rect.loc, scale, 1.0));
            }
            Item::Chart { rect, lines } => {
                let key = figure::chart_key(trends, &lines, rect.size);
                let label = paint.figure(key, scale, || {
                    figure::chart(trends, &lines, rect.size, scale)
                });
                front.extend(label.shell(renderer, rect.loc, scale, 1.0));
            }
            Item::Fill { rect, color } => middle.extend(
                paint
                    .rounded(rect.size, 0, color, scale)
                    .shell(renderer, rect.loc, scale, 1.0),
            ),
            Item::Card {
                rect,
                radius,
                color,
            } => back.push(crate::parts::card(
                paint, renderer, rect, radius, color, scale, 1.0,
            )),
            Item::Slab {
                rect,
                radius,
                color,
            } => back.push(
                paint
                    .rounded(rect.size, crate::parts::radius(radius), color, scale)
                    .shell(renderer, rect.loc, scale, 1.0)
                    .into_iter()
                    .collect(),
            ),
            Item::Frame {
                rect,
                radius,
                color,
            } => middle.extend(
                paint
                    .ring(
                        rect.size,
                        crate::parts::radius(radius),
                        crate::parts::edge(),
                        color,
                        scale,
                    )
                    .shell(renderer, rect.loc, scale, 1.0),
            ),
            Item::Numeral {
                text,
                pitch,
                color,
                x,
                bottom,
            } => {
                let label = paint.figure(
                    crate::parts::figures::numeral_key(&text, pitch, color),
                    scale,
                    || crate::parts::figures::numeral(&text, pitch, color, scale),
                );
                let at = Point::from((x, bottom - label.size.h));
                front.extend(label.shell(renderer, at, scale, 1.0));
            }
            Item::Dots { rect, colors } => {
                let label = paint.figure(
                    crate::parts::figures::dots_key(rect.size, &colors),
                    scale,
                    || crate::parts::figures::dots(rect.size, &colors, scale),
                );
                front.extend(label.shell(renderer, rect.loc, scale, 1.0));
            }
        }
    }
    front.extend(middle);
    front.extend(back.into_iter().rev().flatten());
    front
}

/// Each core's cell side by side across `rect` with how busy it is; more cores than cells fit
/// share them, each cell its busiest.
fn core_cells(
    rect: Rectangle<i32, Logical>,
    values: &[f64],
) -> Vec<(Rectangle<i32, Logical>, f64)> {
    let fit = ((rect.size.w + CORE_GAP) / (CORE_MIN + CORE_GAP)).max(1) as usize;
    let shared = values.chunks(values.len().div_ceil(fit).max(1));
    page::columns(rect.loc.x, rect.size.w, shared.len(), CORE_GAP)
        .zip(shared)
        .map(|((x, w), v)| {
            (
                Rectangle::new((x, rect.loc.y).into(), (w, rect.size.h).into()),
                v.iter().copied().fold(0.0, f64::max),
            )
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use std::time::Instant;

    use subline_i18n::{Lang, with_lang};
    use subline_sysinfo::{
        Battery, Charge, Cpu, Disks, Memory, Network, Sensors,
        cpu::Core,
        disk::{Device, Mount, Space},
        gpu::{GpuDevice, Usage, Vram},
        net::Interface,
        sensors::Temperature,
    };

    use super::*;
    use crate::providers::MonitorSample;

    pub fn sample(percent: f64) -> MonitorSample {
        let core = |p| Core {
            id: None,
            busy: 0,
            all: 0,
            percent: Some(p),
            khz: None,
        };
        let at = Instant::now();
        MonitorSample {
            at: Some(at),
            cpu: Some(Cpu {
                total: core(percent),
                cores: vec![core(10.0), core(90.0)],
            }),
            memory: Some(Memory {
                total: 8 << 30,
                available: 5 << 30,
                swap_total: 0,
                swap_free: 0,
            }),
            network: Some(Network {
                at,
                interfaces: vec![
                    Interface {
                        name: "eth0".into(),
                        received: 0,
                        sent: 0,
                        receive_rate: Some(0.0),
                        send_rate: Some(0.0),
                        up: true,
                        wireless: false,
                        signal: None,
                    },
                    Interface {
                        name: "wlan0".into(),
                        received: 0,
                        sent: 0,
                        receive_rate: Some(1_500_000.0),
                        send_rate: Some(30_000.0),
                        up: true,
                        wireless: true,
                        signal: None,
                    },
                ],
            }),
            sensors: Some(Sensors {
                temperatures: ["temp1", "cpu0", "cpu1", "gpu", "battery", "skin"]
                    .iter()
                    .enumerate()
                    .map(|(i, l)| Temperature {
                        source: "soc".into(),
                        label: (*l).into(),
                        celsius: 40.0 + i as f64,
                    })
                    .collect(),
            }),
            ..MonitorSample::default()
        }
    }

    pub fn gpu_of(usage: Usage, memory: Option<Vram>) -> subline_sysinfo::Gpu {
        subline_sysinfo::Gpu {
            devices: vec![GpuDevice {
                name: "card0".into(),
                usage,
                hz: Some(1_200_000_000),
                max_hz: Some(1_600_000_000),
                memory,
            }],
        }
    }

    /// Everything the tab can tell, with a file system at each of `paths`, the first nearly full.
    fn full(usage: Usage, paths: &[&str]) -> MonitorSample {
        let mut s = sample(40.0);
        s.gpu = Some(gpu_of(
            usage,
            Some(Vram {
                used: 2 << 30,
                total: 8 << 30,
            }),
        ));
        s.disks = Some(Disks {
            at: Instant::now(),
            devices: vec![Device {
                name: "sda".into(),
                read: 0,
                written: 0,
                read_rate: Some(0.0),
                write_rate: Some(20_480.0),
            }],
            mounts: paths
                .iter()
                .enumerate()
                .map(|(i, path)| Mount {
                    device: format!("/dev/sda{i}"),
                    path: (*path).into(),
                    fstype: "ext4".into(),
                    space: Space {
                        total: 100 << 30,
                        used: if i == 0 { 93 << 30 } else { 40 << 30 },
                        available: if i == 0 { 7 << 30 } else { 60 << 30 },
                    },
                })
                .collect(),
        });
        s
    }

    const STYLES: [Style; 3] = [Style::List, Style::Cards, Style::Dots];
    const LOW: Battery = Battery {
        percent: 12.0,
        charge: Charge::Discharging,
        plugged: None,
    };

    fn drawn(
        s: &MonitorSample,
        battery: Option<Battery>,
        style: Style,
        (w, text): (i32, f64),
    ) -> (i32, Vec<Item>) {
        with_lang(Lang::En, || {
            let mut t = Trends::default();
            t.push(s);
            let sheet = Sheet::of(Some(s), battery, true, None);
            layout(&sheet, &t, style, Page::new((0, 50).into(), w, text))
        })
    }

    fn texts(items: &[Item]) -> String {
        items
            .iter()
            .flat_map(|i| match i {
                Item::Text { left, right, .. } => {
                    left.iter().chain(right).map(|s| s.text.as_str()).collect()
                }
                Item::Numeral { text, .. } => vec![text.as_str()],
                _ => vec![],
            })
            .collect::<Vec<_>>()
            .join("|")
            .to_lowercase()
    }

    #[test]
    fn trends_follow_the_samples() {
        let mut t = Trends::default();
        for p in [10.0, 20.0, 30.0] {
            t.push(&sample(p));
        }
        let mut s = sample(5.0);
        s.gpu = Some(gpu_of(Usage::Unknown, None));
        t.push(&s);
        assert_eq!(
            (0..4).map(|i| Series::Cpu.at(&t, i)).collect::<Vec<_>>(),
            [10.0, 20.0, 30.0, 5.0]
        );
        assert_eq!(Series::Memory.at(&t, 0), 0.375);
        assert_eq!(
            (Series::Down.at(&t, 0), Series::Up.at(&t, 0)),
            (1_500_000.0, 30_000.0)
        );
        assert!(Series::Gpu.at(&t, 0).is_nan(), "no GPU then");
        assert_eq!(
            (Series::Gpu.at(&t, 3), Series::Gpu.max(&t)),
            (0.75, 1.0),
            "its share of the most"
        );
        assert!(Series::Read.at(&t, 0).is_nan());
        assert_eq!(Series::Down.max(&t), 1_500_000.0, "up and down share a top");
        assert_eq!(Series::Write.max(&t), RATE_FLOOR as f64);
    }

    /// Every style tells all of the sheet, within the panel.
    #[test]
    fn every_style_shows_it_all() {
        let s = full(Usage::Percent(37.0), &["/", "/data", "/run/media/a/Photos"]);
        for style in STYLES {
            for (width, text) in [(320, 1.0), (504, 1.0), (504, 1.6), (720, 1.0)] {
                let (h, items) = drawn(&s, Some(LOW), style, (width, text));
                let all = texts(&items);
                for want in [
                    "cpu",
                    "40",
                    "2 cores",
                    "memory",
                    "of 8.0 gb",
                    "gpu",
                    "37",
                    "1.2 ghz",
                    "2.0 / 8.0 gb",
                    "wlan0",
                    "write 20 kb/s",
                    "system",
                    "7.0 gb free",
                    "/ 100 gb",
                    "/data",
                    "photos",
                    "60 gb free",
                    "temperature",
                    "battery",
                    "12",
                    "on battery",
                    "skin",
                    "cpu1",
                ] {
                    assert!(all.contains(want), "{style:?} shows {want}: {all}");
                }
                for i in &items {
                    let r = i.rect();
                    assert!(
                        r.loc.x >= 0
                            && r.loc.x + r.size.w <= width
                            && r.loc.y >= 50
                            && r.loc.y + r.size.h <= 50 + h,
                        "{style:?} {width}: {i:?} within the tab"
                    );
                }
                let colored = |near: [u8; 4], at: [u8; 4]| {
                    let has = |c| {
                        items.iter().any(|i| match i {
                            Item::Ring { color, .. }
                            | Item::Bar { color, .. }
                            | Item::Numeral { color, .. } => *color == c,
                            Item::Dots { colors, .. } => colors.contains(&c),
                            Item::Text { right, .. } => right.iter().any(|s| s.color == c),
                            _ => false,
                        })
                    };
                    has(near) && has(at)
                };
                assert!(
                    colored(pal().amber, pal().red),
                    "{style:?}: a disk 93 % full is near its limit, a battery at 12 % at its own"
                );
            }
        }
    }

    /// Two lines of text never have the same room, and in a line no piece is over another,
    /// however narrow the panel and long the names.
    #[test]
    fn text_never_overlaps() {
        let mut s = full(
            Usage::Percent(100.0),
            &["/", "/srv/a-long-name-for-a-file-system", "/b"],
        );
        if let Some(t) = &mut s.sensors {
            t.temperatures[5].label = "a sensor with a long name of its own".into();
        }
        let mut paint = Paint::default();
        for style in STYLES {
            for (width, text) in [(320, 1.0), (504, 1.0), (504, 1.6)] {
                paint.set_text_scale(text);
                let (_, items) = drawn(&s, Some(LOW), style, (width, text));
                let rooms: Vec<_> = items
                    .iter()
                    .filter(|i| matches!(i, Item::Text { .. } | Item::Numeral { .. }))
                    .collect();
                for (k, a) in rooms.iter().enumerate() {
                    for b in &rooms[k + 1..] {
                        assert!(
                            !a.rect().overlaps(b.rect()),
                            "{style:?} {width}: {a:?} over {b:?}"
                        );
                    }
                }
                for i in &items {
                    let Item::Text {
                        x, w, left, right, ..
                    } = i
                    else {
                        continue;
                    };
                    let mut end = *x;
                    for p in placed(&mut paint, (*x, *w), left, right) {
                        assert!(p.x >= end, "{style:?} {width}: {p:?} in {i:?}");
                        end = p.x + p.extent.w;
                    }
                    assert!(end <= x + w, "{style:?} {width}: {i:?}");
                }
            }
        }
    }

    /// What comes with a later sample has its room from the first: nothing jumps.
    #[test]
    fn the_height_stays_as_readings_come() {
        for style in STYLES {
            let first = full(Usage::Measuring, &["/"]);
            let (h, items) = drawn(&first, None, style, (504, 1.0));
            let all = texts(&items);
            assert!(
                all.contains('—') || all.contains("--"),
                "{style:?}: not told yet: {all}"
            );
            for usage in [Usage::Percent(0.0), Usage::Unknown] {
                assert_eq!(drawn(&full(usage, &["/"]), None, style, (504, 1.0)).0, h);
            }
            let mut quiet = full(Usage::Measuring, &["/"]);
            quiet.cpu.as_mut().unwrap().total.percent = None;
            quiet.disks.as_mut().unwrap().devices[0].read_rate = None;
            for i in &mut quiet.network.as_mut().unwrap().interfaces {
                (i.receive_rate, i.send_rate) = (None, None);
            }
            assert_eq!(drawn(&quiet, None, style, (504, 1.0)).0, h, "{style:?}");
        }
    }

    #[test]
    fn many_cores_share_bars() {
        let rect = Rectangle::new((10, 0).into(), (100, 10).into());
        let mut values = vec![0.0; 128];
        values[127] = 1.0;
        let cells = core_cells(rect, &values);
        assert!(
            cells
                .iter()
                .all(|(c, _)| c.size.w >= CORE_MIN && c.loc.x >= 10 && c.loc.x + c.size.w <= 110)
        );
        assert_eq!(cells.last().unwrap().1, 1.0, "the busiest of them");
        assert_eq!(core_cells(rect, &[0.5, 0.2]).len(), 2);
    }
}
