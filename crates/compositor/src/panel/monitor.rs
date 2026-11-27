//! The system tab: the machine at a glance, from the monitor's samples, in one of four styles:
//! the list, gauge cards, graphs, or dot matrix.

mod cards;
mod dots;
pub(crate) mod figure;
mod graphs;

use smithay::utils::{Logical, Point, Rectangle, Size};
use subline_i18n::tr;
use subline_sysinfo::{Battery, Charge};

use super::PageKit;
use crate::providers::{MonitorSample, Trends};
use crate::theme::SPACE_L;
use crate::{
    look::pal,
    theme::{FONT, FONT_LABEL, FONT_SMALL, SPACE_M, SPACE_S},
};
use crate::{
    render::ShellElement,
    surfaces::{Cx, Draw},
};

const ROW_H: i32 = 22;
const SPARK_H: i32 = 40;
const SPARK_STEP: i32 = 4;
const SPARK_BAR: i32 = 3;
const CORES_H: i32 = 14;
const CORE_GAP: i32 = 2;
const BAR_H: i32 = 6;
const LINE_H: i32 = 18;
/// The lines across a chart, faint on the panel.
const GRID: [u8; 4] = [40, 43, 49, 255];
/// Labelled sensors listed under the hottest.
const SENSORS: usize = 4;

#[derive(Debug, Clone, PartialEq)]
pub(super) enum Gpu {
    Busy(f64),
    /// [Hz], and the most it goes to.
    Clock(u64, Option<u64>),
}

/// What the tab shows, read from the latest sample; the graphs read the trends.
#[derive(Debug, Clone, Default, PartialEq)]
pub(super) struct Readings {
    cpu: Option<f64>,
    cores: Vec<f64>,
    /// Used and total [B].
    memory: Option<(u64, u64)>,
    gpu: Option<Gpu>,
    /// Read and written [B/s], all disks.
    disk: Option<(f64, f64)>,
    /// The root file system's used and total [B].
    root: Option<(u64, u64)>,
    /// The busiest interface that is up, and down and up [B/s] over all.
    network: Option<(String, f64, f64)>,
    hottest: Option<f64>,
    sensors: Vec<(String, f64)>,
    battery: Option<Battery>,
}

pub(super) fn readings(
    latest: Option<&MonitorSample>,
    battery: Option<Battery>,
    sensors: bool,
) -> Readings {
    let mut r = Readings {
        battery,
        ..Readings::default()
    };
    let Some(s) = latest else { return r };
    if let Some(cpu) = &s.cpu {
        r.cpu = cpu.total.percent;
        r.cores = cpu.cores.iter().map(|c| c.percent.unwrap_or(0.0)).collect();
    }
    r.memory = s.memory.as_ref().map(|m| (m.used(), m.total));
    r.gpu = s.gpu_device().and_then(|d| {
        d.busy
            .map(Gpu::Busy)
            .or(d.hz.map(|hz| Gpu::Clock(hz, d.max_hz)))
    });
    r.disk = s.disk_rates();
    r.root = s
        .disks
        .as_ref()
        .and_then(|d| d.mounts.iter().find(|m| m.path == "/"))
        .map(|m| (m.space.used, m.space.total));
    if let (Some(net), Some((down, up))) = (&s.network, s.network_rates()) {
        let rate = |i: &subline_sysinfo::net::Interface| {
            i.receive_rate.unwrap_or(0.0) + i.send_rate.unwrap_or(0.0)
        };
        if let Some(i) = net
            .interfaces
            .iter()
            .filter(|i| i.up)
            .max_by(|a, b| rate(a).total_cmp(&rate(b)))
        {
            r.network = Some((i.name.clone(), down, up));
        }
    }
    if sensors && let Some(t) = &s.sensors {
        r.hottest = t
            .temperatures
            .iter()
            .map(|t| t.celsius)
            .max_by(f64::total_cmp);
        let mut named: Vec<(String, f64)> = Vec::new();
        let mut all: Vec<_> = t.temperatures.iter().collect();
        all.sort_by(|a, b| b.celsius.total_cmp(&a.celsius));
        for t in all {
            let name = if t.label.starts_with("temp") {
                t.source.clone()
            } else {
                t.label.clone()
            };
            if named.len() < SENSORS && !named.iter().any(|(n, _)| *n == name) {
                named.push((name, t.celsius));
            }
        }
        r.sensors = named;
    }
    r
}

impl Readings {
    /// The GPU's value and, where it is known, its share of the most.
    fn gpu_value(&self) -> Option<(String, Option<f64>)> {
        Some(match *self.gpu.as_ref()? {
            Gpu::Busy(p) => (format!("{p:.0}%"), Some(p / 100.0)),
            Gpu::Clock(hz, max) => (
                format!("{} MHz", hz / 1_000_000),
                max.filter(|m| *m > 0).map(|m| hz as f64 / m as f64),
            ),
        })
    }

    fn network_value(&self) -> String {
        self.network.as_ref().map_or_else(
            || tr!("monitor-no-connection"),
            |(_, down, up)| format!("↓ {}  ↑ {}", rate(*down), rate(*up)),
        )
    }

    fn disk_short(&self) -> String {
        self.disk.map_or_else(
            || "—".to_owned(),
            |(read, write)| tr!("monitor-disk-short", read = rate(read), write = rate(write)),
        )
    }

    fn cores_text(&self) -> Option<String> {
        (!self.cores.is_empty()).then(|| tr!("monitor-cores", count = self.cores.len()))
    }
}

/// How close a reading is to its limit.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum Level {
    Fine,
    Near,
    At,
}

impl Level {
    /// Higher is worse.
    fn of(value: f64, (near, at): (f64, f64)) -> Self {
        if value >= at {
            Self::At
        } else if value >= near {
            Self::Near
        } else {
            Self::Fine
        }
    }

    fn color(self, accent: [u8; 4]) -> [u8; 4] {
        match self {
            Self::Fine => accent,
            Self::Near => pal().amber,
            Self::At => pal().red,
        }
    }
}

/// Where readings come near their limits and reach them.
const CPU_LIMIT: (f64, f64) = (80.0, 95.0);
const MEMORY_LIMIT: (f64, f64) = (0.85, 0.95);
const TEMPERATURE_LIMIT: (f64, f64) = (70.0, 85.0);
const STORAGE_LIMIT: (f64, f64) = (0.90, 0.98);

fn battery_level(b: &Battery) -> Level {
    if b.charge == Charge::Charging {
        return Level::Fine;
    }
    // The battery warning's first step, and the top bar's red.
    Level::of(-b.percent, (-25.0, -(crate::status::LOW as f64)))
}

fn charge_word(b: &Battery) -> String {
    match b.charge {
        Charge::Charging => tr!("monitor-charging"),
        Charge::Discharging => tr!("monitor-discharging"),
        Charge::Full => tr!("monitor-full"),
        Charge::NotCharging => tr!("monitor-not-charging"),
    }
}

/// A series of the trends, as a chart reads it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(super) enum Series {
    Cpu,
    Memory,
    Gpu,
    Down,
    Up,
    /// Read and written together.
    Disk,
}

/// The least top a rate chart has, so that a quiet line lies low.
const RATE_FLOOR: f32 = 64.0 * 1024.0;

impl Series {
    pub fn len(self, t: &Trends) -> usize {
        t.cpu.len()
    }

    pub fn at(self, t: &Trends, i: usize) -> f32 {
        match self {
            Self::Cpu => t.cpu.get(i),
            Self::Memory => t.memory.get(i),
            Self::Gpu => t.gpu.get(i),
            Self::Down => t.down.get(i),
            Self::Up => t.up.get(i),
            Self::Disk => t.read.get(i) + t.write.get(i),
        }
    }

    /// The chart's top: the most there is, or the largest reading kept for rates.
    fn max(self, t: &Trends) -> f64 {
        match self {
            Self::Cpu => 100.0,
            Self::Memory => 1.0,
            Self::Gpu if t.gpu_share => 1.0,
            Self::Gpu => t.gpu.max().max(0.1) as f64,
            Self::Down | Self::Up => t.down.max().max(t.up.max()).max(RATE_FLOOR) as f64,
            Self::Disk => (0..self.len(t))
                .map(|i| self.at(t, i))
                .filter(|v| !v.is_nan())
                .fold(RATE_FLOOR, f32::max) as f64,
        }
    }
}

/// One line of a chart.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct Line {
    pub series: Series,
    pub color: [u8; 4],
    pub fill: bool,
}

impl Line {
    pub fn max(&self, t: &Trends) -> f64 {
        self.series.max(t)
    }
}

/// How the tab is drawn: `panel.system_style`, the look's own (`[look.<name>] system`) or, with
/// `follow`, what the look file says.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Style {
    List,
    Cards,
    Graphs,
    Dots,
}

impl Style {
    fn of(settings: &subline_config::Settings) -> Self {
        match settings.choice("panel.system_style") {
            "cards" => Self::Cards,
            "graphs" => Self::Graphs,
            "dots" => Self::Dots,
            "list" => Self::List,
            _ => match crate::look::current().system {
                crate::look::System::List => Self::List,
                crate::look::System::Cards => Self::Cards,
                crate::look::System::Graphs => Self::Graphs,
                crate::look::System::Dots => Self::Dots,
            },
        }
    }
}

/// Bytes in binary units, short: "512 B", "3.1 GB", "118 GB".
pub(super) fn bytes(b: f64) -> String {
    let (v, unit) = scaled(b, unit_of(b));
    if unit == "B" {
        format!("{v:.0} B")
    } else if v < 10.0 {
        format!("{v:.1} {unit}")
    } else {
        format!("{v:.0} {unit}")
    }
}

pub(super) fn rate(b: f64) -> String {
    format!("{}/s", bytes(b))
}

/// "3.1 / 7.5 GB", both in the total's unit.
pub(super) fn of(used: u64, total: u64) -> String {
    let (u, t, name) = of_parts(used, total);
    format!("{u} / {t} {name}")
}

/// The used and total numbers in the total's unit, and the unit.
pub(super) fn of_parts(used: u64, total: u64) -> (String, String, &'static str) {
    let unit = unit_of(total as f64);
    let (u, name) = scaled(used as f64, unit);
    let (t, _) = scaled(total as f64, unit);
    let one = |v: f64| {
        if v < 10.0 {
            format!("{v:.1}")
        } else {
            format!("{v:.0}")
        }
    };
    (one(u), one(t), name)
}

const UNITS: [&str; 5] = ["B", "KB", "MB", "GB", "TB"];

fn unit_of(b: f64) -> usize {
    let mut unit = 0;
    let mut v = b;
    while v >= 1000.0 && unit < UNITS.len() - 1 {
        v /= 1024.0;
        unit += 1;
    }
    unit
}

fn scaled(b: f64, unit: usize) -> (f64, &'static str) {
    (b / 1024f64.powi(unit as i32), UNITS[unit])
}

fn charge(b: &Battery) -> String {
    let percent = format!("{:.0}", b.percent);
    match b.charge {
        Charge::Charging => tr!("monitor-battery-charging", percent = percent),
        Charge::Discharging => tr!("monitor-battery-discharging", percent = percent),
        Charge::Full => tr!("monitor-battery-full", percent = percent),
        Charge::NotCharging => tr!("monitor-battery-not-charging", percent = percent),
    }
}

/// Something the tab draws. Text is centred on `mid`, from `x` or, `right`, ending there.
#[derive(Debug, Clone, PartialEq)]
pub(super) enum Item {
    Text {
        text: String,
        size: f32,
        color: [u8; 4],
        x: i32,
        mid: i32,
        right: bool,
    },
    /// Pieces of text side by side ending at `x`, their bottoms on one line, `gap` apart.
    Run {
        parts: Vec<(String, f32, [u8; 4])>,
        gap: i32,
        x: i32,
        mid: i32,
    },
    Bar {
        rect: Rectangle<i32, Logical>,
        fraction: f64,
        color: [u8; 4],
    },
    Spark {
        rect: Rectangle<i32, Logical>,
        series: Series,
    },
    Cores {
        rect: Rectangle<i32, Logical>,
        values: Vec<f64>,
    },
    /// The cores as cells of the accent, as strong as they are busy.
    Heat {
        rect: Rectangle<i32, Logical>,
        values: Vec<f64>,
        color: [u8; 4],
    },
    Ring {
        rect: Rectangle<i32, Logical>,
        fraction: f64,
        color: [u8; 4],
    },
    /// Lines over the last two minutes, over a faint grid if there is one, ending in dots.
    Chart {
        rect: Rectangle<i32, Logical>,
        lines: Vec<Line>,
        grid: bool,
    },
    /// A shape behind the rest, in the order listed.
    Fill {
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

/// The tab's height and what it draws, top-left at `loc`.
pub(super) fn layout(
    r: &Readings,
    t: &Trends,
    style: Style,
    accent: [u8; 4],
    loc: Point<i32, Logical>,
    width: i32,
) -> (i32, Vec<Item>) {
    match style {
        Style::List => list(r, loc, width),
        Style::Cards => cards::layout(r, accent, loc, width),
        Style::Graphs => graphs::layout(r, accent, loc, width),
        Style::Dots => dots::layout(r, t, loc, width),
    }
}

/// The sensors under the hottest, two to a line, from `y`; where the next thing goes.
fn sensor_lines(items: &mut Vec<Item>, r: &Readings, x: i32, inner: i32, mut y: i32) -> i32 {
    let half = (inner - SPACE_M) / 2;
    for pair in r.sensors.chunks(2) {
        let mid = y + LINE_H / 2;
        for (k, (name, c)) in pair.iter().enumerate() {
            let left = x + k as i32 * (half + SPACE_M);
            items.push(Item::Text {
                text: name.clone(),
                size: FONT_SMALL,
                color: pal().muted,
                x: left,
                mid,
                right: false,
            });
            items.push(Item::Text {
                text: format!("{c:.0}°"),
                size: FONT_SMALL,
                color: pal().muted,
                x: left + half,
                mid,
                right: true,
            });
        }
        y += LINE_H;
    }
    y
}

fn list(r: &Readings, loc: Point<i32, Logical>, width: i32) -> (i32, Vec<Item>) {
    let (x, inner) = (loc.x + SPACE_L, width - 2 * SPACE_L);
    let right = x + inner;
    let mut items = Vec::new();
    let mut y = loc.y + SPACE_S;
    let none = || "—".to_owned();
    let row = |items: &mut Vec<Item>, y: &mut i32, title: String, value: String| {
        let mid = *y + ROW_H / 2;
        items.push(Item::Text {
            text: title,
            size: FONT_LABEL,
            color: pal().muted,
            x,
            mid,
            right: false,
        });
        items.push(Item::Text {
            text: value,
            size: FONT,
            color: pal().white,
            x: right,
            mid,
            right: true,
        });
        *y += ROW_H + 4;
    };
    let line = |items: &mut Vec<Item>, y: &mut i32, left: String, value: String| {
        let mid = *y + LINE_H / 2;
        items.push(Item::Text {
            text: left,
            size: FONT_SMALL,
            color: pal().muted,
            x,
            mid,
            right: false,
        });
        items.push(Item::Text {
            text: value,
            size: FONT_SMALL,
            color: pal().muted,
            x: right,
            mid,
            right: true,
        });
        *y += LINE_H;
    };
    let bar = |items: &mut Vec<Item>, y: &mut i32, fraction: f64| {
        items.push(Item::Bar {
            rect: Rectangle::new((x, *y).into(), (inner, BAR_H).into()),
            fraction,
            color: pal().accent,
        });
        *y += BAR_H;
    };

    row(
        &mut items,
        &mut y,
        "CPU".into(),
        r.cpu.map_or_else(none, |p| format!("{p:.0}%")),
    );
    items.push(Item::Spark {
        rect: Rectangle::new((x, y).into(), (inner, SPARK_H).into()),
        series: Series::Cpu,
    });
    y += SPARK_H + 6;
    if !r.cores.is_empty() {
        items.push(Item::Cores {
            rect: Rectangle::new((x, y).into(), (inner, CORES_H).into()),
            values: r.cores.clone(),
        });
        y += CORES_H;
    }
    y += SPACE_M;

    row(
        &mut items,
        &mut y,
        tr!("monitor-memory"),
        r.memory.map_or_else(none, |(used, total)| of(used, total)),
    );
    bar(
        &mut items,
        &mut y,
        r.memory
            .map_or(0.0, |(used, total)| used as f64 / total.max(1) as f64),
    );
    y += SPACE_M;

    if let Some((value, fraction)) = r.gpu_value() {
        row(&mut items, &mut y, "GPU".into(), value);
        if let Some(fraction) = fraction {
            bar(&mut items, &mut y, fraction);
        }
        y += SPACE_M;
    }

    row(
        &mut items,
        &mut y,
        tr!("monitor-disk"),
        r.disk.map_or_else(none, |(read, write)| {
            tr!("monitor-disk-rates", read = rate(read), write = rate(write))
        }),
    );
    if let Some((used, total)) = r.root {
        line(&mut items, &mut y, "/".into(), of(used, total));
        y += 2;
        bar(&mut items, &mut y, used as f64 / total.max(1) as f64);
    }
    y += SPACE_M;

    let title = match &r.network {
        Some((name, ..)) => tr!("monitor-network-named", name = name.as_str()),
        None => tr!("monitor-network"),
    };
    row(&mut items, &mut y, title, r.network_value());
    y += SPACE_S;

    if let Some(hottest) = r.hottest {
        row(
            &mut items,
            &mut y,
            tr!("monitor-temperature"),
            format!("{hottest:.0}°C"),
        );
        y = sensor_lines(&mut items, r, x, inner, y);
        y += SPACE_M;
    }

    if let Some(b) = &r.battery {
        row(&mut items, &mut y, tr!("monitor-battery"), charge(b));
        bar(&mut items, &mut y, b.percent / 100.0);
        y += SPACE_M;
    }
    (y - SPACE_M + SPACE_L - loc.y, items)
}

fn monitor_readings(cx: &Cx, kit: &PageKit) -> Readings {
    readings(
        kit.providers.monitor.as_ref(),
        kit.providers.battery,
        cx.settings
            .chosen::<subline_config::Sensors>("monitor.sensors")
            == subline_config::Sensors::Auto,
    )
}

pub(super) fn accent(cx: &Cx) -> [u8; 4] {
    let [r, g, b] = cx.settings.accent();
    [r, g, b, 255]
}

pub(super) fn size(cx: &Cx, kit: &PageKit) -> Size<i32, Logical> {
    let width = crate::notify::notes_width(cx.viewport);
    let style = Style::of(cx.settings);
    (
        width,
        layout(
            &monitor_readings(cx, kit),
            &kit.providers.trends,
            style,
            accent(cx),
            Point::from((0, 0)),
            width,
        )
        .0,
    )
        .into()
}

/// `color` at `alpha`, premultiplied.
fn faded(color: [u8; 4], alpha: f64) -> [u8; 4] {
    let a = alpha.clamp(0.0, 1.0);
    color.map(|c| (c as f64 * a).round() as u8)
}

pub(super) fn elements<R>(
    cx: &Cx,
    kit: &PageKit,
    draw: &mut Draw<R>,
    rect: Rectangle<i32, Logical>,
) -> Vec<ShellElement<R>>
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
    let trends = &kit.providers.trends;
    let (_, items) = layout(
        &monitor_readings(cx, kit),
        trends,
        Style::of(cx.settings),
        accent(cx),
        rect.loc,
        rect.size.w,
    );
    // Front to back: text and pictures, then the tracks under fills, then the shapes behind.
    let mut front = Vec::new();
    let mut middle = Vec::new();
    let mut back = Vec::new();
    for item in items {
        match item {
            Item::Text {
                text,
                size,
                color,
                x,
                mid,
                right,
            } => {
                let label = paint.label(&text, size, color, scale);
                let at = Point::from((
                    if right { x - label.size.w } else { x },
                    mid - label.size.h / 2,
                ));
                front.extend(label.shell(renderer, at, scale, 1.0));
            }
            Item::Run { parts, gap, x, mid } => {
                let sizes: Vec<Size<i32, Logical>> = parts
                    .iter()
                    .map(|(text, size, color)| paint.label(text, *size, *color, scale).size)
                    .collect();
                let tallest = sizes.iter().map(|s| s.h).max().unwrap_or(0);
                let bottom = mid + tallest / 2;
                let mut at = x
                    - sizes.iter().map(|s| s.w).sum::<i32>()
                    - gap * (parts.len() as i32 - 1).max(0);
                for ((text, size, color), s) in parts.iter().zip(&sizes) {
                    // Smaller text sits a little up from the line, as on its own baseline.
                    let lift = (tallest - s.h) / 5;
                    front.extend(paint.label(text, *size, *color, scale).shell(
                        renderer,
                        Point::from((at, bottom - s.h - lift)),
                        scale,
                        1.0,
                    ));
                    at += s.w + gap;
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
            Item::Spark { rect, series } => {
                let values = (0..series.len(trends))
                    .map(|i| series.at(trends, i) as f64)
                    .filter(|v| !v.is_nan());
                let bars = crate::draw::spark_bars(values, 100.0, rect, SPARK_STEP, SPARK_BAR);
                front.extend(crate::draw::spark(
                    paint,
                    renderer,
                    &bars,
                    pal().accent,
                    scale,
                ));
                middle.extend(
                    paint
                        .rounded(rect.size, 6, pal().field_bg, scale)
                        .shell(renderer, rect.loc, scale, 1.0),
                );
            }
            Item::Cores { rect, values } => {
                for (cell, v) in core_cells(rect, values.len()).zip(&values) {
                    let bars = crate::draw::spark_bars(
                        [*v].into_iter(),
                        100.0,
                        cell,
                        cell.size.w,
                        cell.size.w,
                    );
                    front.extend(crate::draw::spark(
                        paint,
                        renderer,
                        &bars,
                        pal().accent,
                        scale,
                    ));
                    middle.extend(
                        paint
                            .rounded(cell.size, 2.min(cell.size.w / 2), pal().track, scale)
                            .shell(renderer, cell.loc, scale, 1.0),
                    );
                }
            }
            Item::Heat {
                rect,
                values,
                color,
            } => {
                for (cell, v) in core_cells(rect, values.len()).zip(&values) {
                    // In twentieths, so that a few shapes serve every load.
                    let alpha = ((0.25 + v / 100.0 * 3.0).min(1.0) * 20.0).round() / 20.0;
                    front.extend(
                        paint
                            .rounded(
                                cell.size,
                                2.min(cell.size.h / 2),
                                faded(color, alpha),
                                scale,
                            )
                            .shell(renderer, cell.loc, scale, 1.0),
                    );
                }
            }
            Item::Ring {
                rect,
                fraction,
                color,
            } => {
                let key = figure::ring_key(rect.size, fraction, color, pal().track);
                let label = paint.figure(key, scale, || {
                    figure::ring(rect.size, fraction, color, pal().track, scale)
                });
                front.extend(label.shell(renderer, rect.loc, scale, 1.0));
            }
            Item::Chart { rect, lines, grid } => {
                let grid = grid.then_some(GRID);
                let key = figure::chart_key(trends, &lines, rect.size, grid, grid.is_some());
                let label = paint.figure(key, scale, || {
                    figure::chart(trends, &lines, rect.size, grid, grid.is_some(), scale)
                });
                front.extend(label.shell(renderer, rect.loc, scale, 1.0));
            }
            Item::Fill {
                rect,
                radius,
                color,
            } => {
                back.extend(
                    paint
                        .rounded(rect.size, radius, color, scale)
                        .shell(renderer, rect.loc, scale, 1.0),
                );
            }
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
    back.reverse();
    front.extend(middle);
    front.extend(back);
    front
}

/// `n` cells side by side across `rect`, `CORE_GAP` apart.
fn core_cells(
    rect: Rectangle<i32, Logical>,
    n: usize,
) -> impl Iterator<Item = Rectangle<i32, Logical>> {
    let count = n.max(1) as i32;
    let w = ((rect.size.w - (count - 1) * CORE_GAP) / count).max(1);
    (0..n as i32).map(move |i| {
        Rectangle::new(
            (rect.loc.x + i * (w + CORE_GAP), rect.loc.y).into(),
            (w, rect.size.h).into(),
        )
    })
}

#[cfg(test)]
mod tests {
    use std::time::Instant;

    use subline_sysinfo::{
        Cpu, Memory, Network, Sensors, cpu::Core, gpu::GpuDevice, net::Interface,
        sensors::Temperature,
    };

    use super::*;

    fn sample(percent: f64) -> MonitorSample {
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

    #[test]
    fn readings_at_a_glance() {
        let r = readings(Some(&sample(40.0)), None, true);
        assert_eq!(r.cpu, Some(40.0));
        assert_eq!(r.cores, [10.0, 90.0]);
        assert_eq!(r.memory, Some((3 << 30, 8 << 30)));
        assert_eq!(
            r.network,
            Some(("wlan0".to_owned(), 1_500_000.0, 30_000.0)),
            "the busiest names it, the rates are all of them"
        );
        assert_eq!(r.hottest, Some(45.0));
        assert_eq!(
            r.sensors
                .iter()
                .map(|(n, _)| n.as_str())
                .collect::<Vec<_>>(),
            ["skin", "battery", "gpu", "cpu1"],
            "hottest first, four"
        );
        assert_eq!(r.gpu, None);
        assert!(
            readings(Some(&sample(40.0)), None, false)
                .sensors
                .is_empty()
        );
        assert_eq!(readings(None, None, true), Readings::default());

        let mut s = sample(5.0);
        s.gpu = Some(subline_sysinfo::Gpu {
            devices: vec![GpuDevice {
                name: "gpu".into(),
                busy: None,
                hz: Some(585_000_000),
                max_hz: Some(900_000_000),
            }],
        });
        assert_eq!(
            readings(Some(&s), None, true).gpu,
            Some(Gpu::Clock(585_000_000, Some(900_000_000))),
            "the clock when that is all there is"
        );
    }

    #[test]
    fn trends_follow_the_samples() {
        let mut t = Trends::default();
        for p in [10.0, 20.0, 30.0] {
            t.push(&sample(p));
        }
        let mut s = sample(5.0);
        s.gpu = Some(subline_sysinfo::Gpu {
            devices: vec![GpuDevice {
                name: "gpu".into(),
                busy: None,
                hz: Some(450_000_000),
                max_hz: Some(900_000_000),
            }],
        });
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
            (0.5, 1.0),
            "its share of the most"
        );
        assert!(Series::Disk.at(&t, 0).is_nan());
        assert_eq!(Series::Down.max(&t), 1_500_000.0, "up and down share a top");
        assert_eq!(Series::Disk.max(&t), RATE_FLOOR as f64);
    }

    #[test]
    fn levels_mark_the_limits() {
        assert_eq!(
            [50.0, 85.0, 99.0].map(|c| Level::of(c, CPU_LIMIT)),
            [Level::Fine, Level::Near, Level::At]
        );
        let battery = |percent, charge| battery_level(&Battery { percent, charge });
        assert_eq!(
            [
                battery(80.0, Charge::Discharging),
                battery(20.0, Charge::Discharging),
                battery(10.0, Charge::Discharging)
            ],
            [Level::Fine, Level::Near, Level::At]
        );
        assert_eq!(
            battery(10.0, Charge::Charging),
            Level::Fine,
            "charging is not near anything"
        );
        assert_eq!(Level::Near.color(pal().accent), pal().amber);
    }

    #[test]
    fn units_are_short() {
        assert_eq!(bytes(512.0), "512 B");
        assert_eq!(bytes(1_500_000.0), "1.4 MB");
        assert_eq!(rate(30_000.0), "29 KB/s");
        assert_eq!(of(3 << 30, 8 << 30), "3.0 / 8.0 GB");
        assert_eq!(of(41 << 30, 118 << 30), "41 / 118 GB");
        assert_eq!(
            of(600 << 20, 2 << 30),
            "0.6 / 2.0 GB",
            "in the total's unit"
        );
    }

    #[test]
    fn what_is_missing_takes_no_room() {
        let loc = Point::from((0, 0));
        let empty = Readings::default();
        let t = Trends::default();
        let texts = |lang| {
            let (_, items) = subline_i18n::with_lang(lang, || {
                layout(&empty, &t, Style::List, pal().accent, loc, 400)
            });
            items
                .into_iter()
                .filter_map(|i| {
                    if let Item::Text { text, .. } = i {
                        Some(text)
                    } else {
                        None
                    }
                })
                .collect::<Vec<_>>()
        };
        assert_eq!(
            texts(subline_i18n::Lang::Ko),
            [
                "CPU",
                "—",
                "메모리",
                "—",
                "디스크",
                "—",
                "네트워크",
                "연결 없음"
            ],
            "no GPU, temperature or battery"
        );
        assert_eq!(
            texts(subline_i18n::Lang::En),
            [
                "CPU",
                "—",
                "Memory",
                "—",
                "Disk",
                "—",
                "Network",
                "No connection"
            ]
        );
        let (h, _) = layout(&empty, &t, Style::List, pal().accent, loc, 400);
        let full = Readings {
            gpu: Some(Gpu::Busy(37.0)),
            hottest: Some(52.0),
            sensors: vec![
                ("cpu".into(), 52.0),
                ("gpu".into(), 48.0),
                ("skin".into(), 35.0),
            ],
            battery: Some(Battery {
                percent: 78.0,
                charge: Charge::Charging,
            }),
            ..Readings::default()
        };
        let (taller, items) = subline_i18n::with_lang(subline_i18n::Lang::Ko, || {
            layout(&full, &t, Style::List, pal().accent, loc, 400)
        });
        assert!(taller > h);
        assert!(
            items.contains(&Item::Text {
                text: "78% · 충전 중".into(),
                size: FONT,
                color: pal().white,
                x: 384,
                mid: items
                    .iter()
                    .find_map(|i| match i {
                        Item::Text { text, mid, .. } if text == "배터리" => Some(*mid),
                        _ => None,
                    })
                    .unwrap(),
                right: true
            })
        );
        assert!(
            items.iter().all(|i| match i {
                Item::Text { x, .. } => (16..=384).contains(x),
                Item::Bar { rect, .. } | Item::Spark { rect, .. } | Item::Cores { rect, .. } =>
                    rect.loc.x == 16 && rect.size.w == 368,
                _ => false,
            }),
            "within the pad"
        );
    }

    /// Every style keeps what the list shows, within the panel's width.
    #[test]
    fn every_style_shows_it_all() {
        let mut s = sample(40.0);
        s.gpu = Some(subline_sysinfo::Gpu {
            devices: vec![GpuDevice {
                name: "gpu".into(),
                busy: Some(37.0),
                hz: None,
                max_hz: None,
            }],
        });
        let mut r = readings(
            Some(&s),
            Some(Battery {
                percent: 12.0,
                charge: Charge::Discharging,
            }),
            true,
        );
        r.root = Some((95 << 30, 100 << 30));
        r.disk = Some((0.0, 20_480.0));
        let mut t = Trends::default();
        t.push(&s);
        let loc = Point::from((0, 50));
        let texts = |items: &[Item]| -> String {
            items
                .iter()
                .flat_map(|i| match i {
                    Item::Text { text, .. } | Item::Numeral { text, .. } => vec![text.clone()],
                    Item::Run { parts, .. } => parts.iter().map(|p| p.0.clone()).collect(),
                    _ => vec![],
                })
                .collect::<Vec<_>>()
                .join("|")
        };
        for style in [Style::List, Style::Cards, Style::Graphs, Style::Dots] {
            let (h, items) = subline_i18n::with_lang(subline_i18n::Lang::En, || {
                layout(&r, &t, style, pal().accent, loc, 504)
            });
            let all = texts(&items).to_lowercase();
            for want in [
                "cpu",
                "gpu",
                "37%",
                "wlan0",
                "20 kb/s",
                "95 / 100 gb",
                "skin",
                "cpu1",
            ] {
                assert!(all.contains(want), "{style:?} shows {want}: {all}");
            }
            assert!(all.contains("40"), "{style:?}: {all}");
            assert!(all.contains("12"), "{style:?}: {all}");
            assert!(all.contains("on battery"), "{style:?}: {all}");
            assert!((200..1200).contains(&h), "{style:?} is {h} tall");
            for i in &items {
                let rect = match i {
                    Item::Bar { rect, .. }
                    | Item::Spark { rect, .. }
                    | Item::Cores { rect, .. }
                    | Item::Heat { rect, .. }
                    | Item::Ring { rect, .. }
                    | Item::Chart { rect, .. }
                    | Item::Fill { rect, .. }
                    | Item::Dots { rect, .. } => *rect,
                    Item::Text { x, mid, .. } | Item::Run { x, mid, .. } => {
                        Rectangle::new((*x, *mid).into(), (0, 0).into())
                    }
                    Item::Numeral { x, bottom, .. } => {
                        Rectangle::new((*x, *bottom).into(), (0, 0).into())
                    }
                };
                assert!(
                    rect.loc.x >= 0
                        && rect.loc.x + rect.size.w <= 504
                        && rect.loc.y >= 50
                        && rect.loc.y + rect.size.h <= 50 + h,
                    "{style:?}: {i:?} within the tab"
                );
            }
        }
        let red = |style| {
            layout(&r, &t, style, pal().accent, loc, 504).1.iter().any(|i| matches!(i, Item::Ring { color, .. } | Item::Bar { color, .. } | Item::Numeral { color, .. } if *color == pal().red))
        };
        assert!(
            red(Style::Cards) && red(Style::Dots),
            "a battery at 12 % is at its limit"
        );
        assert!(!red(Style::List), "the list stays as it was");
    }
}
