//! What the system tab tells, read from the latest sample once for every style: names, values,
//! shares and how near each is to its limit. The styles only lay it out.

use std::path::Path;

use subline_i18n::tr;
use subline_sysinfo::{
    Battery, Charge,
    disk::Mount,
    gpu::{GpuDevice, Usage, Vram},
    sensors::{Temperature, is_cpu},
};

use super::Series;
use crate::look::pal;
use crate::providers::MonitorSample;

/// Labelled sensors listed under the hottest.
const SENSORS: usize = 4;

/// Where readings come near their limits and reach them.
const CPU_LIMIT: (f64, f64) = (0.80, 0.95);
const MEMORY_LIMIT: (f64, f64) = (0.85, 0.95);
const TEMPERATURE_LIMIT: (f64, f64) = (70.0, 85.0);
/// A file system this full is at its limit; it nears it as `disk::Space` says.
const FULL: f64 = 0.98;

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

    pub fn cpu(share: f64) -> Self {
        Self::of(share, CPU_LIMIT)
    }

    pub fn color(self, fine: [u8; 4]) -> [u8; 4] {
        match self {
            Self::Fine => fine,
            Self::Near => pal().amber,
            Self::At => pal().red,
        }
    }
}

/// A number and its unit, written apart where the style sets them in two sizes.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct Value {
    pub number: String,
    pub unit: &'static str,
}

impl Value {
    fn new(number: impl Into<String>, unit: &'static str) -> Self {
        Self {
            number: number.into(),
            unit,
        }
    }

    /// Not told yet.
    fn none() -> Self {
        Self::new("—", "")
    }

    /// Between the number and a unit of letters, as in "30 GB" but not in "40%" or "58°C".
    pub fn spaced(&self) -> bool {
        self.unit.starts_with(|c: char| c.is_ascii_alphabetic())
    }

    pub fn text(&self) -> String {
        let space = if self.spaced() { " " } else { "" };
        format!("{}{space}{}", self.number, self.unit)
    }
}

/// A reading with a most: how much of it, and how near that is.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct Gauge {
    pub name: String,
    pub value: Value,
    /// What else there is to say, fainter: the clock, the whole, the state. May be empty.
    pub about: String,
    /// 0..1, where it is known.
    pub share: Option<f64>,
    pub level: Level,
}

/// A load: a gauge with its last two minutes.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct Load {
    pub gauge: Gauge,
    pub series: Series,
}

/// Traffic both ways, with its last two minutes.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct Flow {
    pub name: String,
    pub about: String,
    pub ways: [Series; 2],
    /// Each way's rate now, or what to say with none.
    pub now: Result<[String; 2], String>,
}

/// A file system: what is left of it first.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct Space {
    pub name: String,
    pub free: String,
    pub total: String,
    /// Used, of what an ordinary user can use.
    pub share: f64,
    pub level: Level,
}

/// A small reading of one part: a sensor, or one GPU of several.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct Detail {
    pub name: String,
    pub value: String,
    pub level: Level,
}

/// Everything the tab tells, in order. What the machine does not have is not here.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct Sheet {
    /// CPU first, then memory and the GPU.
    pub loads: Vec<Load>,
    /// Each core's busy share, 0..1.
    pub cores: Vec<f64>,
    pub spaces: Vec<Space>,
    pub flows: [Flow; 2],
    /// Temperature and battery.
    pub vitals: Vec<Gauge>,
    pub details: Vec<Detail>,
}

impl Sheet {
    pub fn of(
        latest: Option<&MonitorSample>,
        battery: Option<Battery>,
        sensors: bool,
        home: Option<&Path>,
    ) -> Self {
        let none = MonitorSample::default();
        let s = latest.unwrap_or(&none);
        let sensors: &[Temperature] = s
            .sensors
            .as_ref()
            .filter(|_| sensors)
            .map_or(&[], |s| &s.temperatures);
        Self {
            loads: [Some(cpu(s)), Some(memory(s)), s.gpu_device().map(gpu)]
                .into_iter()
                .flatten()
                .collect(),
            cores: s.cpu.as_ref().map_or_else(Vec::new, |c| {
                c.cores
                    .iter()
                    .map(|c| c.percent.unwrap_or(0.0) / 100.0)
                    .collect()
            }),
            spaces: s.disks.as_ref().map_or_else(Vec::new, |d| {
                d.mounts.iter().map(|m| space(m, home)).collect()
            }),
            flows: [network(s), disks(s)],
            vitals: temperature(sensors)
                .into_iter()
                .chain(battery.map(battery_gauge))
                .collect(),
            details: gpus(s).into_iter().chain(hottest(sensors)).collect(),
        }
    }
}

fn cpu(s: &MonitorSample) -> Load {
    let cpu = s.cpu.as_ref();
    let percent = cpu.and_then(|c| c.total.percent);
    let cores = cpu.map_or(0, |c| c.cores.len());
    let fastest = cpu.and_then(|c| c.cores.iter().filter_map(|c| c.khz).max());
    let about = [
        (cores > 0).then(|| tr!("monitor-cores", count = cores)),
        fastest.map(|khz| clock(khz * 1000).text()),
    ]
    .into_iter()
    .flatten()
    .collect::<Vec<_>>()
    .join(" · ");
    Load {
        gauge: Gauge {
            name: "CPU".into(),
            value: percent.map_or_else(Value::none, percents),
            about,
            share: percent.map(|p| p / 100.0),
            level: Level::cpu(percent.unwrap_or(0.0) / 100.0),
        },
        series: Series::Cpu,
    }
}

fn memory(s: &MonitorSample) -> Load {
    let memory = s.memory.as_ref();
    let share = memory.map(|m| m.used() as f64 / m.total.max(1) as f64);
    Load {
        gauge: Gauge {
            name: tr!("monitor-memory"),
            value: memory.map_or_else(Value::none, |m| {
                let (used, _, unit) = of_parts(m.used(), m.total);
                Value::new(used, unit)
            }),
            about: memory.map_or_else(String::new, |m| {
                tr!("monitor-of", total = bytes(m.total as f64))
            }),
            share,
            level: Level::of(share.unwrap_or(0.0), MEMORY_LIMIT),
        },
        series: Series::Memory,
    }
}

fn percents(p: f64) -> Value {
    Value::new(format!("{p:.0}"), "%")
}

fn clock(hz: u64) -> Value {
    let mhz = hz / 1_000_000;
    if mhz < 1000 {
        Value::new(mhz.to_string(), "MHz")
    } else {
        Value::new(format!("{:.1}", hz as f64 / 1e9), "GHz")
    }
}

fn vram(m: Vram) -> String {
    let (used, total, unit) = of_parts(m.used, m.total);
    format!("{used} / {total} {unit}")
}

/// How busy it is; its clock stands for that only where nothing tells.
fn gpu(d: &GpuDevice) -> Load {
    let hz = d.hz.map(clock);
    let (value, share, told) = match d.usage {
        Usage::Percent(p) => (percents(p), Some(p / 100.0), hz),
        Usage::Measuring => (Value::none(), None, hz),
        Usage::Unknown => (
            hz.unwrap_or_else(Value::none),
            d.hz.zip(d.max_hz)
                .filter(|(_, max)| *max > 0)
                .map(|(hz, max)| hz as f64 / max as f64),
            None,
        ),
    };
    let about = told
        .map(|v| v.text())
        .into_iter()
        .chain(d.memory.map(vram))
        .collect::<Vec<_>>()
        .join(" · ");
    Load {
        gauge: Gauge {
            name: "GPU".into(),
            value,
            about,
            share,
            level: Level::Fine,
        },
        series: Series::Gpu,
    }
}

/// Each GPU where there are several: the load tells the busiest alone.
fn gpus(s: &MonitorSample) -> Vec<Detail> {
    let devices = s.gpu.as_ref().map_or(&[][..], |g| &g.devices);
    if devices.len() < 2 {
        return Vec::new();
    }
    devices
        .iter()
        .map(|d| Detail {
            name: format!("GPU {}", d.name),
            value: gpu(d).gauge.value.text(),
            level: Level::Fine,
        })
        .collect()
}

fn space(m: &Mount, home: Option<&Path>) -> Space {
    let share = m.space.share();
    Space {
        name: mount_name(&m.path, home),
        free: tr!("monitor-free", space = bytes(m.space.available as f64)),
        total: bytes(m.space.total as f64),
        share,
        level: match m.space.nearly_full() {
            true if share >= FULL => Level::At,
            true => Level::Near,
            false => Level::Fine,
        },
    }
}

/// A mount as one calls it: the system, a place in one's home, a drive by its label.
fn mount_name(path: &str, home: Option<&Path>) -> String {
    let path = Path::new(path);
    if path == Path::new("/") {
        return tr!("monitor-system");
    }
    if let Some(rest) = home
        .filter(|h| *h != Path::new("/"))
        .and_then(|h| path.strip_prefix(h).ok())
    {
        return match rest.as_os_str().is_empty() {
            true => "~".into(),
            false => format!("~/{}", rest.display()),
        };
    }
    let drive = ["/run/media", "/media"]
        .iter()
        .any(|d| path != Path::new(d) && path.starts_with(d));
    match path.file_name().filter(|_| drive) {
        Some(label) => label.to_string_lossy().into_owned(),
        None => path.display().to_string(),
    }
}

/// The busiest interface that is up names it; the rates are all of them.
fn network(s: &MonitorSample) -> Flow {
    let rate_of = |i: &subline_sysinfo::net::Interface| {
        i.receive_rate.unwrap_or(0.0) + i.send_rate.unwrap_or(0.0)
    };
    let busiest = s.network.as_ref().and_then(|n| {
        n.interfaces
            .iter()
            .filter(|i| i.up)
            .max_by(|a, b| rate_of(a).total_cmp(&rate_of(b)))
    });
    let now = busiest.and(s.network_rates());
    Flow {
        name: tr!("monitor-network"),
        about: busiest.map_or_else(String::new, |i| i.name.clone()),
        ways: [Series::Down, Series::Up],
        now: now
            .map(|(down, up)| [format!("↓ {}", rate(down)), format!("↑ {}", rate(up))])
            .ok_or_else(|| tr!("monitor-no-connection")),
    }
}

fn disks(s: &MonitorSample) -> Flow {
    Flow {
        name: tr!("monitor-disk-io"),
        about: String::new(),
        ways: [Series::Read, Series::Write],
        now: s
            .disk_rates()
            .map(|(read, write)| {
                [
                    tr!("monitor-read", rate = rate(read)),
                    tr!("monitor-write", rate = rate(write)),
                ]
            })
            .ok_or_else(|| "—".to_owned()),
    }
}

/// The part a chip's name tells of.
fn chip_part(source: &str) -> Option<String> {
    let is = |chips: &[&str]| chips.iter().any(|c| source.starts_with(c));
    if is_cpu(source) {
        Some("CPU".into())
    } else if is(&["nvme"]) {
        Some("NVMe".into())
    } else if is(&["spd5118", "jc42"]) {
        Some(tr!("monitor-memory"))
    } else if is(&["iwlwifi", "ath", "mt79"]) {
        Some("Wi-Fi".into())
    } else {
        None
    }
}

/// The part it is of: a processor's cores are one, as are a drive's own sensors.
fn sensor_name(t: &Temperature) -> String {
    chip_part(&t.source).unwrap_or_else(|| {
        if t.label.starts_with("temp") {
            t.source.clone()
        } else {
            t.label.clone()
        }
    })
}

fn temperature(sensors: &[Temperature]) -> Option<Gauge> {
    let t = sensors
        .iter()
        .max_by(|a, b| a.celsius.total_cmp(&b.celsius))?;
    Some(Gauge {
        name: tr!("monitor-temperature"),
        value: Value::new(format!("{:.0}", t.celsius), "°C"),
        about: sensor_name(t),
        share: Some(t.celsius / 100.0),
        level: Level::of(t.celsius, TEMPERATURE_LIMIT),
    })
}

/// The hottest few parts, in the machine's own order so that they keep their places as they warm
/// and cool. The hottest alone is the temperature itself.
fn hottest(sensors: &[Temperature]) -> Vec<Detail> {
    let mut named: Vec<(usize, &Temperature)> = Vec::new();
    for (i, t) in sensors.iter().enumerate() {
        match named
            .iter_mut()
            .find(|(_, n)| sensor_name(n) == sensor_name(t))
        {
            Some((_, kept)) if kept.celsius < t.celsius => *kept = t,
            Some(_) => {}
            None => named.push((i, t)),
        }
    }
    named.sort_by(|a, b| b.1.celsius.total_cmp(&a.1.celsius));
    named.truncate(SENSORS);
    named.sort_by_key(|(i, _)| *i);
    if named.len() < 2 {
        return Vec::new();
    }
    named
        .iter()
        .map(|(_, t)| Detail {
            name: sensor_name(t),
            value: format!("{:.0}°", t.celsius),
            level: Level::of(t.celsius, TEMPERATURE_LIMIT),
        })
        .collect()
}

fn battery_level(b: &Battery) -> Level {
    if b.charge == Charge::Charging {
        return Level::Fine;
    }
    // The battery warning's first step, and the top bar's red.
    Level::of(-b.percent, (-25.0, -(crate::status::LOW as f64)))
}

fn battery_gauge(b: Battery) -> Gauge {
    Gauge {
        name: tr!("monitor-battery"),
        value: percents(b.percent),
        about: match b.charge {
            Charge::Charging => tr!("monitor-charging"),
            Charge::Discharging => tr!("monitor-discharging"),
            Charge::Full => tr!("monitor-full"),
            Charge::NotCharging => tr!("monitor-not-charging"),
        },
        share: Some(b.percent / 100.0),
        level: battery_level(&b),
    }
}

/// Bytes in binary units, short: "512 B", "3.1 GB", "118 GB".
fn bytes(b: f64) -> String {
    let (v, unit) = scaled(b, unit_of(b));
    if unit == "B" {
        format!("{v:.0} B")
    } else {
        format!("{} {unit}", short(v))
    }
}

fn rate(b: f64) -> String {
    format!("{}/s", bytes(b))
}

/// The used and total numbers in the total's unit, and the unit.
fn of_parts(used: u64, total: u64) -> (String, String, &'static str) {
    let unit = unit_of(total as f64);
    let (u, name) = scaled(used as f64, unit);
    let (t, _) = scaled(total as f64, unit);
    (short(u), short(t), name)
}

fn short(v: f64) -> String {
    if v < 9.95 {
        format!("{v:.1}")
    } else {
        format!("{v:.0}")
    }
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

#[cfg(test)]
mod tests {
    use subline_i18n::{Lang, with_lang};
    use subline_sysinfo::disk;

    use super::super::tests::{gpu_of, sample};
    use super::*;

    fn sheet(s: &MonitorSample) -> Sheet {
        with_lang(Lang::En, || Sheet::of(Some(s), None, true, None))
    }

    #[test]
    fn a_sample_at_a_glance() {
        let r = sheet(&sample(40.0));
        let loads: Vec<_> = r
            .loads
            .iter()
            .map(|l| {
                (
                    l.gauge.name.as_str(),
                    l.gauge.value.text(),
                    l.gauge.about.as_str(),
                )
            })
            .collect();
        assert_eq!(
            loads,
            [
                ("CPU", "40%".to_owned(), "2 cores"),
                ("Memory", "3.0 GB".to_owned(), "of 8.0 GB")
            ],
            "no GPU"
        );
        assert_eq!(r.cores, [0.1, 0.9]);
        assert_eq!(
            (r.flows[0].about.as_str(), &r.flows[0].now),
            (
                "wlan0",
                &Ok(["↓ 1.4 MB/s".to_owned(), "↑ 29 KB/s".to_owned()])
            ),
            "the busiest names it, the rates are all of them"
        );
        assert_eq!(
            (r.vitals[0].value.text(), r.vitals[0].about.as_str()),
            ("45°C".to_owned(), "skin")
        );
        assert_eq!(
            r.details
                .iter()
                .map(|d| d.name.as_str())
                .collect::<Vec<_>>(),
            ["cpu1", "gpu", "battery", "skin"],
            "the four hottest, where the machine lists them"
        );
        let quiet = Sheet::of(Some(&sample(40.0)), None, false, None);
        assert!(quiet.vitals.is_empty() && quiet.details.is_empty());
    }

    #[test]
    fn before_a_sample_only_what_every_machine_has() {
        let r = with_lang(Lang::Ko, || Sheet::of(None, None, true, None));
        assert!(r.loads.iter().all(|l| l.gauge.value.text() == "—"));
        assert_eq!(r.loads.len(), 2);
        assert_eq!(r.flows[0].now, Err("연결 없음".into()));
        assert!(r.spaces.is_empty() && r.vitals.is_empty());
    }

    #[test]
    fn the_cpu_tells_its_fastest_cores_clock() {
        let mut s = sample(40.0);
        let cpu = s.cpu.as_mut().unwrap();
        cpu.cores[0].khz = Some(1_651_026);
        cpu.cores[1].khz = Some(4_485_185);
        assert_eq!(sheet(&s).loads[0].gauge.about, "2 cores · 4.5 GHz");
        s.cpu.as_mut().unwrap().cores[1].khz = None;
        assert_eq!(sheet(&s).loads[0].gauge.about, "2 cores · 1.7 GHz");
    }

    #[test]
    fn a_gpu_tells_its_use_before_its_clock() {
        let told = |usage, memory| {
            let mut s = sample(5.0);
            s.gpu = Some(gpu_of(usage, memory));
            let g = sheet(&s).loads.pop().unwrap().gauge;
            (g.value.text(), g.about, g.share)
        };
        let vram = Some(Vram {
            used: 2 << 30,
            total: 8 << 30,
        });
        assert_eq!(
            told(Usage::Percent(37.0), vram),
            ("37%".into(), "1.2 GHz · 2.0 / 8.0 GB".into(), Some(0.37))
        );
        assert_eq!(
            told(Usage::Measuring, None),
            ("—".into(), "1.2 GHz".into(), None),
            "the clock does not stand in for what comes with the next sample"
        );
        assert_eq!(
            told(Usage::Unknown, None),
            ("1.2 GHz".into(), String::new(), Some(0.75))
        );
        assert_eq!(clock(585_000_000).text(), "585 MHz");
    }

    #[test]
    fn several_gpus_are_each_told() {
        let mut s = sample(5.0);
        let mut g = gpu_of(Usage::Percent(3.0), None);
        g.devices.push(GpuDevice {
            name: "card1".into(),
            usage: Usage::Percent(64.0),
            ..g.devices[0].clone()
        });
        s.gpu = Some(g);
        let r = sheet(&s);
        assert_eq!(r.loads.len(), 3, "one load, the busiest's");
        assert_eq!(
            r.details[..2]
                .iter()
                .map(|d| format!("{} {}", d.name, d.value))
                .collect::<Vec<_>>(),
            ["GPU card0 3%", "GPU card1 64%"]
        );
    }

    #[test]
    fn a_disk_tells_what_is_left() {
        let m = Mount {
            device: "/dev/sda1".into(),
            path: "/".into(),
            fstype: "ext4".into(),
            space: disk::Space {
                total: 100 << 30,
                used: 85 << 30,
                available: 5 << 30,
            },
        };
        let s = with_lang(Lang::En, || space(&m, None));
        assert_eq!(
            (s.name.as_str(), s.free.as_str(), s.total.as_str()),
            ("System", "5.0 GB free", "100 GB")
        );
        assert_eq!(
            (s.share, s.level),
            (85.0 / 90.0, Level::Near),
            "as df counts: what is kept for root is not free"
        );
    }

    #[test]
    fn a_part_is_listed_once_by_its_hottest() {
        let t = |source: &str, label: &str, celsius| Temperature {
            source: source.into(),
            label: label.into(),
            celsius,
        };
        let listed = hottest(&[
            t("coretemp", "Package id 0", 60.0),
            t("coretemp", "Core 1", 71.0),
            t("nvme", "Composite", 40.0),
            t("nvme", "Sensor 1", 44.0),
            t("iwlwifi_1", "temp1", 50.0),
        ]);
        assert_eq!(
            listed
                .iter()
                .map(|d| format!("{} {}", d.name, d.value))
                .collect::<Vec<_>>(),
            ["CPU 71°", "NVMe 44°", "Wi-Fi 50°"]
        );
        assert_eq!(listed[0].level, Level::Near);
    }

    #[test]
    fn mounts_are_named_as_one_calls_them() {
        let home = Path::new("/home/a");
        let name = |p| with_lang(Lang::Ko, || mount_name(p, Some(home)));
        assert_eq!(
            [
                "/",
                "/home",
                "/home/a",
                "/home/a/work",
                "/run/media/a/USB",
                "/media/Photos",
                "/boot"
            ]
            .map(name),
            ["시스템", "/home", "~", "~/work", "USB", "Photos", "/boot"]
        );
    }

    #[test]
    fn levels_mark_the_limits() {
        assert_eq!(
            [0.5, 0.85, 0.99].map(Level::cpu),
            [Level::Fine, Level::Near, Level::At]
        );
        let battery = |percent, charge| {
            battery_level(&Battery {
                percent,
                charge,
                plugged: None,
            })
        };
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
        assert_eq!(
            of_parts(600 << 20, 2 << 30),
            ("0.6".into(), "2.0".into(), "GB"),
            "in the total's unit"
        );
    }
}
