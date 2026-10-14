//! The system tab: the machine at a glance, from the monitor's samples.

use smithay::{
    backend::renderer::{ImportAll, ImportMem, Renderer},
    utils::{Logical, Point, Rectangle, Size},
};
use subline_i18n::tr;
use subline_sysinfo::{Battery, Charge};

use crate::providers::{History, MonitorSample};
use crate::theme::{ACCENT, FIELD_BG, FONT, FONT_LABEL, FONT_SMALL, MUTED, TRACK, WHITE};
use super::PageKit;
use crate::{
    render::ShellElement,
    surfaces::{Cx, Draw},
};

const PAD: i32 = 16;
const ROW_H: i32 = 22;
const GAP: i32 = 14;
const SPARK_H: i32 = 40;
const SPARK_STEP: i32 = 4;
const SPARK_BAR: i32 = 3;
const CORES_H: i32 = 14;
const CORE_GAP: i32 = 2;
const BAR_H: i32 = 6;
const LINE_H: i32 = 18;
/// Labelled sensors listed under the hottest.
const SENSORS: usize = 4;

#[derive(Debug, Clone, PartialEq)]
pub(super) enum Gpu {
    Busy(f64),
    /// [Hz], and the most it goes to.
    Clock(u64, Option<u64>),
}

/// What the tab shows, read from the latest sample and the history.
#[derive(Debug, Clone, Default, PartialEq)]
pub(super) struct Readings {
    cpu: Option<f64>,
    /// CPU % of the samples kept, oldest first.
    history: Vec<f64>,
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

pub(super) fn readings(history: &History<MonitorSample>, battery: Option<Battery>, sensors: bool) -> Readings {
    let mut r = Readings { battery, ..Readings::default() };
    r.history = history.iter().filter_map(|s| s.cpu.as_ref()?.total.percent).collect();
    let Some(s) = history.latest() else { return r };
    if let Some(cpu) = &s.cpu {
        r.cpu = cpu.total.percent;
        r.cores = cpu.cores.iter().map(|c| c.percent.unwrap_or(0.0)).collect();
    }
    r.memory = s.memory.as_ref().map(|m| (m.used(), m.total));
    r.gpu = s.gpu.as_ref().and_then(|g| {
        let d = g.devices.iter().find(|d| d.busy.is_some()).or_else(|| g.devices.iter().find(|d| d.hz.is_some()))?;
        d.busy.map(Gpu::Busy).or(d.hz.map(|hz| Gpu::Clock(hz, d.max_hz)))
    });
    if let Some(disks) = &s.disks {
        let sum = |f: fn(&subline_sysinfo::disk::Device) -> Option<f64>| disks.devices.iter().filter_map(f).fold(0.0, |a, b| a + b.max(0.0));
        if disks.devices.iter().any(|d| d.read_rate.is_some()) {
            r.disk = Some((sum(|d| d.read_rate), sum(|d| d.write_rate)));
        }
        r.root = disks.mounts.iter().find(|m| m.path == "/").map(|m| (m.space.used, m.space.total));
    }
    if let Some(net) = &s.network {
        let rate = |i: &subline_sysinfo::net::Interface| i.receive_rate.unwrap_or(0.0) + i.send_rate.unwrap_or(0.0);
        let busiest = net.interfaces.iter().filter(|i| i.up).max_by(|a, b| rate(a).total_cmp(&rate(b)));
        if let Some(i) = busiest {
            let down = net.interfaces.iter().filter_map(|i| i.receive_rate).fold(0.0, |a, b| a + b.max(0.0));
            let up = net.interfaces.iter().filter_map(|i| i.send_rate).fold(0.0, |a, b| a + b.max(0.0));
            r.network = Some((i.name.clone(), down, up));
        }
    }
    if sensors && let Some(t) = &s.sensors {
        r.hottest = t.temperatures.iter().map(|t| t.celsius).max_by(f64::total_cmp);
        let mut named: Vec<(String, f64)> = Vec::new();
        let mut all: Vec<_> = t.temperatures.iter().collect();
        all.sort_by(|a, b| b.celsius.total_cmp(&a.celsius));
        for t in all {
            let name = if t.label.starts_with("temp") { t.source.clone() } else { t.label.clone() };
            if named.len() < SENSORS && !named.iter().any(|(n, _)| *n == name) {
                named.push((name, t.celsius));
            }
        }
        r.sensors = named;
    }
    r
}

/// Bytes in binary units, short: "512 B", "3.1 GB", "118 GB".
pub(super) fn bytes(b: f64) -> String {
    let (v, unit) = scaled(b, unit_of(b));
    if unit == "B" { format!("{v:.0} B") } else if v < 10.0 { format!("{v:.1} {unit}") } else { format!("{v:.0} {unit}") }
}

pub(super) fn rate(b: f64) -> String {
    format!("{}/s", bytes(b))
}

/// "3.1 / 7.5 GB", both in the total's unit.
pub(super) fn of(used: u64, total: u64) -> String {
    let unit = unit_of(total as f64);
    let (u, name) = scaled(used as f64, unit);
    let (t, _) = scaled(total as f64, unit);
    let one = |v: f64| if v < 10.0 { format!("{v:.1}") } else { format!("{v:.0}") };
    format!("{} / {} {name}", one(u), one(t))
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
    Text { text: String, size: f32, color: [u8; 4], x: i32, mid: i32, right: bool },
    Bar { rect: Rectangle<i32, Logical>, fraction: f64 },
    Spark { rect: Rectangle<i32, Logical>, values: Vec<f64> },
    Cores { rect: Rectangle<i32, Logical>, values: Vec<f64> },
}

/// The tab's height and what it draws, top-left at `loc`.
pub(super) fn layout(r: &Readings, loc: Point<i32, Logical>, width: i32) -> (i32, Vec<Item>) {
    let (x, inner) = (loc.x + PAD, width - 2 * PAD);
    let right = x + inner;
    let mut items = Vec::new();
    let mut y = loc.y + PAD / 2;
    let none = || "—".to_owned();
    let row = |items: &mut Vec<Item>, y: &mut i32, title: String, value: String| {
        let mid = *y + ROW_H / 2;
        items.push(Item::Text { text: title, size: FONT_LABEL, color: MUTED, x, mid, right: false });
        items.push(Item::Text { text: value, size: FONT, color: WHITE, x: right, mid, right: true });
        *y += ROW_H + 4;
    };
    let line = |items: &mut Vec<Item>, y: &mut i32, left: String, value: String| {
        let mid = *y + LINE_H / 2;
        items.push(Item::Text { text: left, size: FONT_SMALL, color: MUTED, x, mid, right: false });
        items.push(Item::Text { text: value, size: FONT_SMALL, color: MUTED, x: right, mid, right: true });
        *y += LINE_H;
    };
    let bar = |items: &mut Vec<Item>, y: &mut i32, fraction: f64| {
        items.push(Item::Bar { rect: Rectangle::new((x, *y).into(), (inner, BAR_H).into()), fraction });
        *y += BAR_H;
    };

    row(&mut items, &mut y, "CPU".into(), r.cpu.map_or_else(none, |p| format!("{p:.0}%")));
    items.push(Item::Spark { rect: Rectangle::new((x, y).into(), (inner, SPARK_H).into()), values: r.history.clone() });
    y += SPARK_H + 6;
    if !r.cores.is_empty() {
        items.push(Item::Cores { rect: Rectangle::new((x, y).into(), (inner, CORES_H).into()), values: r.cores.clone() });
        y += CORES_H;
    }
    y += GAP;

    row(&mut items, &mut y, tr!("monitor-memory"), r.memory.map_or_else(none, |(used, total)| of(used, total)));
    bar(&mut items, &mut y, r.memory.map_or(0.0, |(used, total)| used as f64 / total.max(1) as f64));
    y += GAP;

    if let Some(gpu) = &r.gpu {
        let (value, fraction) = match *gpu {
            Gpu::Busy(p) => (format!("{p:.0}%"), Some(p / 100.0)),
            Gpu::Clock(hz, max) => (format!("{} MHz", hz / 1_000_000), max.filter(|m| *m > 0).map(|m| hz as f64 / m as f64)),
        };
        row(&mut items, &mut y, "GPU".into(), value);
        if let Some(fraction) = fraction {
            bar(&mut items, &mut y, fraction);
        }
        y += GAP;
    }

    row(&mut items, &mut y, tr!("monitor-disk"), r.disk.map_or_else(none, |(read, write)| tr!("monitor-disk-rates", read = rate(read), write = rate(write))));
    if let Some((used, total)) = r.root {
        line(&mut items, &mut y, "/".into(), of(used, total));
        y += 2;
        bar(&mut items, &mut y, used as f64 / total.max(1) as f64);
    }
    y += GAP;

    let (title, value) = match &r.network {
        Some((name, down, up)) => (tr!("monitor-network-named", name = name.as_str()), format!("↓ {}  ↑ {}", rate(*down), rate(*up))),
        None => (tr!("monitor-network"), tr!("monitor-no-connection")),
    };
    row(&mut items, &mut y, title, value);
    y += GAP - 4;

    if let Some(hottest) = r.hottest {
        row(&mut items, &mut y, tr!("monitor-temperature"), format!("{hottest:.0}°C"));
        let half = (inner - GAP) / 2;
        for pair in r.sensors.chunks(2) {
            let mid = y + LINE_H / 2;
            for (k, (name, c)) in pair.iter().enumerate() {
                let left = x + k as i32 * (half + GAP);
                items.push(Item::Text { text: name.clone(), size: FONT_SMALL, color: MUTED, x: left, mid, right: false });
                items.push(Item::Text { text: format!("{c:.0}°"), size: FONT_SMALL, color: MUTED, x: left + half, mid, right: true });
            }
            y += LINE_H;
        }
        y += GAP;
    }

    if let Some(b) = &r.battery {
        row(&mut items, &mut y, tr!("monitor-battery"), charge(b));
        bar(&mut items, &mut y, b.percent / 100.0);
        y += GAP;
    }
    (y - GAP + PAD - loc.y, items)
}

fn monitor_readings(cx: &Cx, kit: &PageKit) -> Readings {
    readings(&kit.providers.monitor, kit.providers.battery, cx.settings.choice("monitor.sensors") != "none")
}

pub(super) fn size(cx: &Cx, kit: &PageKit) -> Size<i32, Logical> {
    let width = crate::notify::notes_width(cx.viewport);
    (width, layout(&monitor_readings(cx, kit), Point::from((0, 0)), width).0).into()
}

pub(super) fn elements<R>(cx: &Cx, kit: &PageKit, draw: &mut Draw<R>, rect: Rectangle<i32, Logical>) -> Vec<ShellElement<R>>
where
    R: Renderer + ImportAll + ImportMem,
    R::TextureId: Clone + Send + 'static,
{
    let Draw { renderer, paint, scale, .. } = draw;
    let (renderer, scale) = (&mut **renderer, *scale);
    let (_, items) = layout(&monitor_readings(cx, kit), rect.loc, rect.size.w);
    // Front to back: text, then fills, then the tracks under them.
    let mut front = Vec::new();
    let mut back = Vec::new();
    for item in items {
        match item {
            Item::Text { text, size, color, x, mid, right } => {
                let label = paint.label(&text, size, color, scale);
                let at = Point::from((if right { x - label.size.w } else { x }, mid - label.size.h / 2));
                front.extend(label.shell(renderer, at, scale, 1.0));
            }
            Item::Bar { rect, fraction } => {
                let w = (rect.size.w as f64 * fraction.clamp(0.0, 1.0)).round() as i32;
                if w > 0 {
                    let fill = Size::from((w.max(rect.size.h), rect.size.h));
                    front.extend(paint.rounded(fill, rect.size.h / 2, ACCENT, scale).shell(renderer, rect.loc, scale, 1.0));
                }
                back.extend(paint.rounded(rect.size, rect.size.h / 2, TRACK, scale).shell(renderer, rect.loc, scale, 1.0));
            }
            Item::Spark { rect, values } => {
                let bars = crate::draw::spark_bars(&values, 100.0, rect, SPARK_STEP, SPARK_BAR);
                front.extend(crate::draw::spark(paint, renderer, &bars, ACCENT, scale));
                back.extend(paint.rounded(rect.size, 6, FIELD_BG, scale).shell(renderer, rect.loc, scale, 1.0));
            }
            Item::Cores { rect, values } => {
                let n = values.len() as i32;
                let w = ((rect.size.w - (n - 1) * CORE_GAP) / n).max(1);
                for (i, v) in values.iter().enumerate() {
                    let cell = Rectangle::new((rect.loc.x + i as i32 * (w + CORE_GAP), rect.loc.y).into(), (w, rect.size.h).into());
                    let bars = crate::draw::spark_bars(&[*v], 100.0, cell, w, w);
                    front.extend(crate::draw::spark(paint, renderer, &bars, ACCENT, scale));
                    back.extend(paint.rounded(cell.size, 2.min(w / 2), TRACK, scale).shell(renderer, cell.loc, scale, 1.0));
                }
            }
        }
    }
    front.extend(back);
    front
}

#[cfg(test)]
mod tests {
    use std::time::Instant;

    use subline_sysinfo::{Cpu, Memory, Network, Sensors, cpu::Core, gpu::GpuDevice, net::Interface, sensors::Temperature};

    use super::*;

    fn sample(percent: f64) -> MonitorSample {
        let core = |p| Core { id: None, busy: 0, all: 0, percent: Some(p), khz: None };
        let at = Instant::now();
        MonitorSample {
            at: Some(at),
            cpu: Some(Cpu { total: core(percent), cores: vec![core(10.0), core(90.0)] }),
            memory: Some(Memory { total: 8 << 30, available: 5 << 30, swap_total: 0, swap_free: 0 }),
            network: Some(Network {
                at,
                interfaces: vec![
                    Interface { name: "eth0".into(), received: 0, sent: 0, receive_rate: Some(0.0), send_rate: Some(0.0), up: true, wireless: false, signal: None },
                    Interface { name: "wlan0".into(), received: 0, sent: 0, receive_rate: Some(1_500_000.0), send_rate: Some(30_000.0), up: true, wireless: true, signal: None },
                ],
            }),
            sensors: Some(Sensors {
                temperatures: ["temp1", "cpu0", "cpu1", "gpu", "battery", "skin"]
                    .iter()
                    .enumerate()
                    .map(|(i, l)| Temperature { source: "soc".into(), label: (*l).into(), celsius: 40.0 + i as f64 })
                    .collect(),
            }),
            ..MonitorSample::default()
        }
    }

    #[test]
    fn readings_at_a_glance() {
        let mut history = History::new(3);
        for p in [10.0, 20.0, 30.0, 40.0] {
            history.push(sample(p));
        }
        let r = readings(&history, None, true);
        assert_eq!(r.cpu, Some(40.0));
        assert_eq!(r.history, [20.0, 30.0, 40.0]);
        assert_eq!(r.cores, [10.0, 90.0]);
        assert_eq!(r.memory, Some((3 << 30, 8 << 30)));
        assert_eq!(r.network, Some(("wlan0".to_owned(), 1_500_000.0, 30_000.0)), "the busiest names it, the rates are all of them");
        assert_eq!(r.hottest, Some(45.0));
        assert_eq!(r.sensors.iter().map(|(n, _)| n.as_str()).collect::<Vec<_>>(), ["skin", "battery", "gpu", "cpu1"], "hottest first, four");
        assert_eq!(r.gpu, None);
        assert!(readings(&history, None, false).sensors.is_empty());

        let mut s = sample(5.0);
        s.gpu = Some(subline_sysinfo::Gpu { devices: vec![GpuDevice { name: "gpu".into(), busy: None, hz: Some(585_000_000), max_hz: Some(900_000_000) }] });
        history.push(s);
        assert_eq!(readings(&history, None, true).gpu, Some(Gpu::Clock(585_000_000, Some(900_000_000))), "the clock when that is all there is");
    }

    #[test]
    fn units_are_short() {
        assert_eq!(bytes(512.0), "512 B");
        assert_eq!(bytes(1_500_000.0), "1.4 MB");
        assert_eq!(rate(30_000.0), "29 KB/s");
        assert_eq!(of(3 << 30, 8 << 30), "3.0 / 8.0 GB");
        assert_eq!(of(41 << 30, 118 << 30), "41 / 118 GB");
        assert_eq!(of(600 << 20, 2 << 30), "0.6 / 2.0 GB", "in the total's unit");
    }

    #[test]
    fn what_is_missing_takes_no_room() {
        let loc = Point::from((0, 0));
        let empty = Readings::default();
        let texts = |lang| {
            let (_, items) = subline_i18n::with_lang(lang, || layout(&empty, loc, 400));
            items.into_iter().filter_map(|i| if let Item::Text { text, .. } = i { Some(text) } else { None }).collect::<Vec<_>>()
        };
        assert_eq!(texts(subline_i18n::Lang::Ko), ["CPU", "—", "메모리", "—", "디스크", "—", "네트워크", "연결 없음"], "no GPU, temperature or battery");
        assert_eq!(texts(subline_i18n::Lang::En), ["CPU", "—", "Memory", "—", "Disk", "—", "Network", "No connection"]);
        let (h, _) = layout(&empty, loc, 400);
        let full = Readings {
            gpu: Some(Gpu::Busy(37.0)),
            hottest: Some(52.0),
            sensors: vec![("cpu".into(), 52.0), ("gpu".into(), 48.0), ("skin".into(), 35.0)],
            battery: Some(Battery { percent: 78.0, charge: Charge::Charging }),
            ..Readings::default()
        };
        let (taller, items) = subline_i18n::with_lang(subline_i18n::Lang::Ko, || layout(&full, loc, 400));
        assert!(taller > h);
        assert!(items.contains(&Item::Text { text: "78% · 충전 중".into(), size: FONT, color: WHITE, x: 384, mid: items.iter().find_map(|i| match i {
            Item::Text { text, mid, .. } if text == "배터리" => Some(*mid),
            _ => None,
        }).unwrap(), right: true }));
        assert!(items.iter().all(|i| match i {
            Item::Text { x, .. } => (16..=384).contains(x),
            Item::Bar { rect, .. } | Item::Spark { rect, .. } | Item::Cores { rect, .. } => rect.loc.x == 16 && rect.size.w == 368,
        }), "within the pad");
    }
}
