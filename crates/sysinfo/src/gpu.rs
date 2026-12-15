//! How busy each GPU is and its clock: from sysfs where the kernel tells it (amdgpu's
//! gpu_busy_percent, a devfreq GPU's load), else from what the processes' DRM clients used of its
//! engines (/proc/<pid>/fdinfo, the kernel's drm-usage-stats). Only the processes this user may
//! look into are counted, and debugfs is never read.

use std::{
    collections::{HashMap, HashSet},
    fs,
    time::{Duration, Instant},
};

use crate::Root;

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Gpu {
    pub devices: Vec<GpuDevice>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct GpuDevice {
    pub name: String,
    pub usage: Usage,
    pub hz: Option<u64>,
    pub max_hz: Option<u64>,
    /// Its own memory, where it has some.
    pub memory: Option<Vram>,
}

/// How busy a GPU is, as far as it can be told.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub enum Usage {
    /// Nothing tells it; the clock may be known.
    #[default]
    Unknown,
    /// Told from the next sample on.
    Measuring,
    /// 0..100.
    Percent(f64),
}

impl Usage {
    pub fn percent(self) -> Option<f64> {
        match self {
            Self::Percent(p) => Some(p),
            Self::Unknown | Self::Measuring => None,
        }
    }
}

/// Bytes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Vram {
    pub used: u64,
    pub total: u64,
}

/// New DRM clients are looked for this often in the processes that are new,
const LOOK: Duration = Duration::from_secs(6);
/// and this often in every process: reading the links of all open files is the costly part.
const LOOK_ALL: Duration = Duration::from_secs(60);
/// A process is new for this long: it may open the GPU a while after it starts.
const NEW: Duration = Duration::from_secs(15);
/// Readings closer together than this say the last usage again: the drivers count in steps.
const SETTLE: Duration = Duration::from_millis(250);

/// "45" or "45@600000000Hz".
fn load(text: &str) -> Option<f64> {
    text.split('@').next()?.trim().parse().ok()
}

/// One /sys/class/drm/card*.
#[derive(Debug)]
struct Card {
    name: String,
    /// The device behind it, which its render node shares.
    device: String,
    pci: bool,
    /// The kernel tells how busy it is, so its clients are not asked.
    told: bool,
    clock: Option<Clock>,
}

#[derive(Debug)]
struct Clock {
    now: String,
    max: String,
}

impl Card {
    fn dir(&self) -> String {
        format!("/sys/class/drm/{}/device", self.name)
    }

    /// Most of its files, and its clients' usage, would wake it.
    fn asleep(&self, root: &Root) -> bool {
        root.value(format!("{}/power/runtime_status", self.dir()))
            .is_some_and(|s| s == "suspended")
    }
}

/// i915's clock, or that of xe's first GT.
fn clock(root: &Root, card: &str) -> Option<Clock> {
    let dir = format!("/sys/class/drm/{card}");
    let i915 = format!("{dir}/gt_act_freq_mhz");
    if root.path(&i915).exists() {
        return Some(Clock {
            now: i915,
            max: format!("{dir}/gt_max_freq_mhz"),
        });
    }
    let numbered = |dir: &str, kind: &str| -> Vec<String> {
        root.entries(dir)
            .into_iter()
            .filter(|n| n.starts_with(kind))
            .map(|n| format!("{dir}/{n}"))
            .collect()
    };
    numbered(&format!("{dir}/device"), "tile")
        .iter()
        .flat_map(|tile| numbered(tile, "gt"))
        .map(|gt| Clock {
            now: format!("{gt}/freq0/act_freq"),
            max: format!("{gt}/freq0/max_freq"),
        })
        .find(|c| root.path(&c.now).exists())
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
struct ClientKey {
    device: String,
    id: u64,
}

/// An open DRM file, by one of the descriptors that hold it.
#[derive(Debug)]
struct Client {
    path: String,
    engines: Vec<Engine>,
}

#[derive(Debug, Clone, PartialEq)]
struct Engine {
    name: String,
    /// How many engines of the kind there are.
    capacity: u64,
    work: Work,
}

/// What a client has used of an engine so far.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Work {
    Nanoseconds(u64),
    /// Of the engine's own clock, which went on to `total`.
    Cycles {
        busy: u64,
        total: u64,
    },
}

impl Work {
    /// The share (0..1) of the time since `self` that `now` adds, and `now` taken over. A counter
    /// may fall back for a while; the larger value stands until it is passed.
    fn advance(&mut self, now: Work, seconds: f64) -> f64 {
        let (share, next) = match (*self, now) {
            (Self::Nanoseconds(before), Self::Nanoseconds(after)) => (
                after.saturating_sub(before) as f64 / (seconds * 1e9),
                Self::Nanoseconds(before.max(after)),
            ),
            (
                Self::Cycles { busy, total },
                Self::Cycles {
                    busy: busy_now,
                    total: total_now,
                },
            ) => {
                let went = total_now.saturating_sub(total);
                let share = if went > 0 {
                    busy_now.saturating_sub(busy) as f64 / went as f64
                } else {
                    0.0
                };
                (
                    share,
                    Self::Cycles {
                        busy: busy.max(busy_now),
                        total: total.max(total_now),
                    },
                )
            }
            (Self::Nanoseconds(_), Self::Cycles { .. })
            | (Self::Cycles { .. }, Self::Nanoseconds(_)) => (0.0, now),
        };
        *self = next;
        if share.is_finite() { share } else { 0.0 }
    }
}

/// A DRM file's fdinfo: its client's id and the engines it tells of.
fn parse_client(fdinfo: &str) -> Option<(u64, Vec<Engine>)> {
    let mut id = None;
    let mut capacities: Vec<(&str, u64)> = Vec::new();
    let mut nanoseconds: Vec<(&str, u64)> = Vec::new();
    let mut cycles: Vec<(&str, u64)> = Vec::new();
    let mut totals: Vec<(&str, u64)> = Vec::new();
    for line in fdinfo.lines() {
        let Some((key, value)) = line.split_once(':') else {
            continue;
        };
        let Some(key) = key.strip_prefix("drm-") else {
            continue;
        };
        let mut words = value.split_whitespace();
        let Some(n) = words.next().and_then(|n| n.parse::<u64>().ok()) else {
            continue;
        };
        if key == "client-id" {
            id = Some(n);
        } else if let Some(engine) = key.strip_prefix("engine-capacity-") {
            capacities.push((engine, n));
        } else if let Some(engine) = key.strip_prefix("engine-") {
            if words.next() == Some("ns") {
                nanoseconds.push((engine, n));
            }
        } else if let Some(engine) = key.strip_prefix("total-cycles-") {
            totals.push((engine, n));
        } else if let Some(engine) = key.strip_prefix("cycles-") {
            cycles.push((engine, n));
        }
    }
    let of = |list: &[(&str, u64)], engine: &str| {
        list.iter().find(|(name, _)| *name == engine).map(|e| e.1)
    };
    let engine = |name: &str, work| Engine {
        name: name.to_owned(),
        capacity: of(&capacities, name).unwrap_or(1).max(1),
        work,
    };
    let mut engines: Vec<Engine> = nanoseconds
        .iter()
        .map(|(name, n)| engine(name, Work::Nanoseconds(*n)))
        .collect();
    for (name, busy) in cycles {
        if let Some(total) = of(&totals, name)
            && of(&nanoseconds, name).is_none()
        {
            engines.push(engine(name, Work::Cycles { busy, total }));
        }
    }
    Some((id?, engines))
}

/// Reads the GPUs again and again: it keeps where they are and what their clients had used.
#[derive(Debug, Default)]
pub struct Reader {
    cards: Vec<Card>,
    devfreq: Vec<String>,
    /// The device of each node below /dev/dri.
    nodes: HashMap<String, String>,
    clients: HashMap<ClientKey, Client>,
    /// When each process was first seen; None for those there before the first look.
    processes: HashMap<u32, Option<Instant>>,
    looked: Option<Instant>,
    looked_all: Option<Instant>,
    clients_read: Option<Instant>,
    /// The devices whose clients tell of engines, as last read.
    used: HashMap<String, Usage>,
}

impl Reader {
    /// Every GPU there is something to tell of; None without one.
    pub fn read(&mut self, root: &Root, at: Instant) -> Option<Gpu> {
        let since = |then: Option<Instant>| then.map(|t| at.saturating_duration_since(t));
        let all = since(self.looked_all).is_none_or(|d| d >= LOOK_ALL);
        let look =
            all || (!self.clients.is_empty() && since(self.looked).is_none_or(|d| d >= LOOK));
        if look {
            self.find_devices(root);
        }
        let asleep: HashSet<String> = self
            .cards
            .iter()
            .filter(|c| c.asleep(root))
            .map(|c| c.device.clone())
            .collect();
        if look {
            self.looked = Some(at);
            if all {
                self.looked_all = Some(at);
            }
            self.find_clients(root, at, all, &asleep);
        }
        self.read_clients(root, at, &asleep);
        let devices = self.devices(root, &asleep);
        (!devices.is_empty()).then_some(Gpu { devices })
    }

    fn find_devices(&mut self, root: &Root) {
        self.cards.clear();
        self.nodes.clear();
        for name in root.entries("/sys/class/drm") {
            let card = name.starts_with("card");
            if name.contains('-') || !(card || name.starts_with("renderD")) {
                continue;
            }
            let dir = format!("/sys/class/drm/{name}/device");
            let device = fs::read_link(root.path(&dir))
                .ok()
                .and_then(|l| Some(l.file_name()?.to_string_lossy().into_owned()))
                .unwrap_or_else(|| name.clone());
            self.nodes.insert(name.clone(), device.clone());
            if card {
                self.cards.push(Card {
                    pci: root.path(format!("{dir}/vendor")).exists(),
                    told: root.path(format!("{dir}/gpu_busy_percent")).exists(),
                    clock: clock(root, &name),
                    device,
                    name,
                });
            }
        }
        self.devfreq = root
            .entries("/sys/class/devfreq")
            .into_iter()
            .filter(|d| ["gpu", "mali", "kgsl"].iter().any(|k| d.contains(k)))
            .collect();
    }

    /// The clients of the cards whose kernel driver does not tell how busy they are: in every
    /// process with `all`, else in the new ones.
    fn find_clients(&mut self, root: &Root, at: Instant, all: bool, asleep: &HashSet<String>) {
        let asked: HashSet<&str> = self
            .cards
            .iter()
            .filter(|c| !c.told && !asleep.contains(&c.device))
            .map(|c| c.device.as_str())
            .collect();
        if asked.is_empty() {
            return;
        }
        let Ok(proc) = fs::read_dir(root.path("/proc")) else {
            return;
        };
        let running: HashSet<u32> = proc
            .flatten()
            .filter_map(|e| e.file_name().to_str()?.parse().ok())
            .collect();
        self.processes.retain(|pid, _| running.contains(pid));
        let seen = (!self.processes.is_empty()).then_some(at);
        for pid in running {
            let first = *self.processes.entry(pid).or_insert(seen);
            let new = first.is_some_and(|t| at.saturating_duration_since(t) < NEW);
            if !(all || new) {
                continue;
            }
            let Ok(files) = fs::read_dir(root.path(format!("/proc/{pid}/fd"))) else {
                continue;
            };
            for file in files.flatten() {
                let Some(device) = fs::read_link(file.path())
                    .ok()
                    .and_then(|l| self.nodes.get(l.to_str()?.strip_prefix("/dev/dri/")?))
                    .filter(|d| asked.contains(d.as_str()))
                else {
                    continue;
                };
                let path = format!("/proc/{pid}/fdinfo/{}", file.file_name().to_string_lossy());
                if let Some((id, engines)) = root.read(&path).and_then(|t| parse_client(&t))
                    && !engines.is_empty()
                {
                    self.clients
                        .entry(ClientKey {
                            device: device.clone(),
                            id,
                        })
                        .or_insert(Client { path, engines });
                }
            }
        }
    }

    /// The busiest kind of engine of each device, over its clients. One that is new counts from
    /// now on, and one that is gone no more.
    fn read_clients(&mut self, root: &Root, at: Instant, asleep: &HashSet<String>) {
        let since = self
            .clients_read
            .map_or(Duration::ZERO, |t| at.saturating_duration_since(t));
        if self.clients_read.is_some() && since < SETTLE {
            return;
        }
        self.clients_read = Some(at);
        let mut shares: HashMap<String, HashMap<String, f64>> = HashMap::new();
        self.clients.retain(|key, client| {
            let kinds = shares.entry(key.device.clone()).or_default();
            if asleep.contains(&key.device) {
                return true;
            }
            let Some((_, engines)) = root
                .read(&client.path)
                .and_then(|t| parse_client(&t))
                .filter(|(id, _)| *id == key.id)
            else {
                return false;
            };
            for now in engines {
                match client.engines.iter_mut().find(|e| e.name == now.name) {
                    Some(before) => {
                        let share = before.work.advance(now.work, since.as_secs_f64());
                        *kinds.entry(now.name).or_default() += share / now.capacity as f64;
                    }
                    None => client.engines.push(now),
                }
            }
            true
        });
        for usage in self.used.values_mut() {
            *usage = Usage::Percent(0.0);
        }
        for (device, kinds) in shares {
            let busiest = kinds.into_values().fold(0.0, f64::max).min(1.0);
            self.used
                .entry(device)
                .and_modify(|u| *u = Usage::Percent(busiest * 100.0))
                .or_insert(Usage::Measuring);
        }
    }

    fn devices(&self, root: &Root, asleep: &HashSet<String>) -> Vec<GpuDevice> {
        let used = |c: &Card| self.used.get(&c.device).copied().unwrap_or_default();
        // A SoC's GPU has its clock in devfreq and its clients on the display's card.
        let mut soc: Vec<&Card> = self
            .cards
            .iter()
            .filter(|c| !c.pci && !c.told && used(c) != Usage::Unknown)
            .collect();
        let mut merged: Vec<&str> = Vec::new();
        let mut devfreq = Vec::new();
        for name in &self.devfreq {
            let dir = format!("/sys/class/devfreq/{name}");
            let hz = root.number(format!("{dir}/cur_freq"));
            let mut usage = root
                .value(format!("{dir}/load"))
                .and_then(|l| load(&l))
                .map_or(Usage::Unknown, Usage::Percent);
            if !soc.is_empty() {
                let card = soc.remove(0);
                merged.push(&card.name);
                if usage == Usage::Unknown {
                    usage = used(card);
                }
            }
            if hz.is_some() || usage != Usage::Unknown {
                devfreq.push(GpuDevice {
                    name: name.clone(),
                    usage,
                    hz,
                    max_hz: root.number(format!("{dir}/max_freq")),
                    memory: None,
                });
            }
        }
        self.cards
            .iter()
            .filter(|c| !merged.contains(&c.name.as_str()))
            .filter_map(|c| {
                let dir = c.dir();
                if asleep.contains(&c.device) {
                    let known = c.told || c.clock.is_some() || used(c) != Usage::Unknown;
                    return known.then(|| GpuDevice {
                        name: c.name.clone(),
                        usage: Usage::Percent(0.0),
                        hz: None,
                        max_hz: None,
                        memory: None,
                    });
                }
                let usage = if c.told {
                    root.number(format!("{dir}/gpu_busy_percent"))
                        .map_or(Usage::Unknown, Usage::Percent)
                } else {
                    used(c)
                };
                let mhz = |path: &str| root.number::<u64>(path).map(|m| m * 1_000_000);
                let hz = c.clock.as_ref().and_then(|k| mhz(&k.now));
                let vram = |what| root.number::<u64>(format!("{dir}/mem_info_vram_{what}"));
                (usage != Usage::Unknown || hz.is_some()).then(|| GpuDevice {
                    name: c.name.clone(),
                    usage,
                    hz,
                    max_hz: c.clock.as_ref().and_then(|k| mhz(&k.max)),
                    memory: vram("used")
                        .zip(vram("total"))
                        .filter(|(_, total)| *total > 0)
                        .map(|(used, total)| Vram { used, total }),
                })
            })
            .chain(devfreq)
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fixture::Tree;

    const INTEL: &str = "0000:00:02.0";

    fn card(tree: &Tree, n: usize, device: &str) {
        let dir = format!("/sys/devices/{device}");
        tree.file(&format!("{dir}/vendor"), "0x8086\n")
            .file(&format!("{dir}/power/runtime_status"), "active\n");
        for node in [format!("card{n}"), format!("renderD{}", 128 + n)] {
            tree.link(
                &format!("/sys/class/drm/{node}/device"),
                &format!("../../../devices/{device}"),
            );
        }
    }

    fn client(tree: &Tree, pid: u32, fd: u32, id: u64, engines: &str) {
        tree.link(&format!("/proc/{pid}/fd/{fd}"), "/dev/dri/renderD128");
        tree.file(
            &format!("/proc/{pid}/fdinfo/{fd}"),
            &format!(
                "pos:\t0\ndrm-driver:\ti915\ndrm-client-id:\t{id}\ndrm-pdev:\t{INTEL}\n{engines}"
            ),
        );
    }

    fn render(ms: u64) -> String {
        format!("drm-engine-render:\t{} ns\n", ms * 1_000_000)
    }

    fn usage(reader: &mut Reader, tree: &Tree, at: Instant) -> Usage {
        reader.read(&tree.root(), at).unwrap().devices[0].usage
    }

    fn percent(reader: &mut Reader, tree: &Tree, at: Instant) -> f64 {
        usage(reader, tree, at).percent().unwrap().round()
    }

    fn seconds(s: u64) -> Duration {
        Duration::from_secs(s)
    }

    #[test]
    fn amdgpu() {
        let tree = Tree::new();
        card(&tree, 0, "0000:03:00.0");
        let dir = "/sys/devices/0000:03:00.0";
        tree.file(&format!("{dir}/gpu_busy_percent"), "37\n")
            .file(&format!("{dir}/mem_info_vram_used"), "1000\n")
            .file(&format!("{dir}/mem_info_vram_total"), "8000\n")
            .dir("/sys/class/drm/card0-eDP-1");
        client(&tree, 10, 3, 1, &render(0));
        let mut reader = Reader::default();
        let at = Instant::now();
        let g = reader.read(&tree.root(), at).unwrap();
        assert_eq!(
            g.devices,
            [GpuDevice {
                name: "card0".into(),
                usage: Usage::Percent(37.0),
                hz: None,
                max_hz: None,
                memory: Some(Vram {
                    used: 1000,
                    total: 8000
                }),
            }]
        );
        assert!(
            reader.clients.is_empty(),
            "the kernel tells, so no process is asked"
        );

        tree.file(&format!("{dir}/power/runtime_status"), "suspended\n");
        let g = reader.read(&tree.root(), at + seconds(1)).unwrap();
        assert_eq!(
            (g.devices[0].usage, g.devices[0].memory),
            (Usage::Percent(0.0), None),
            "asleep, its files are left alone"
        );
    }

    #[test]
    fn devfreq_clock_and_load() {
        let tree = Tree::new();
        tree.file("/sys/class/devfreq/3d00000.gpu/cur_freq", "160000000\n")
            .file("/sys/class/devfreq/3d00000.gpu/max_freq", "726000000\n")
            .file("/sys/class/devfreq/ddr/cur_freq", "1\n")
            .file("/sys/class/devfreq/fb000000.gpu/cur_freq", "200000000\n")
            .file("/sys/class/devfreq/fb000000.gpu/load", "45@200000000Hz\n");
        let g = Reader::default()
            .read(&tree.root(), Instant::now())
            .unwrap();
        assert_eq!(g.devices.len(), 2);
        assert_eq!(
            (g.devices[0].usage, g.devices[0].hz, g.devices[0].max_hz),
            (Usage::Unknown, Some(160000000), Some(726000000))
        );
        assert_eq!(g.devices[1].usage, Usage::Percent(45.0));
    }

    #[test]
    fn a_soc_gpu_is_one_device_with_its_clients_and_its_clock() {
        let tree = Tree::new();
        tree.link(
            "/sys/class/drm/card0/device",
            "../../../devices/ae01000.display",
        )
        .link(
            "/sys/class/drm/renderD128/device",
            "../../../devices/ae01000.display",
        )
        .file("/sys/class/devfreq/3d00000.gpu/cur_freq", "160000000\n");
        let gpu = |ms: u64| {
            format!(
                "drm-engine-gpu:\t{} ns\ndrm-cycles-gpu:\t5\n",
                ms * 1_000_000
            )
        };
        client(&tree, 10, 3, 1, &gpu(0));
        let mut reader = Reader::default();
        let at = Instant::now();
        assert_eq!(usage(&mut reader, &tree, at), Usage::Measuring);
        client(&tree, 10, 3, 1, &gpu(500));
        let g = reader.read(&tree.root(), at + seconds(1)).unwrap();
        assert_eq!(g.devices.len(), 1);
        assert_eq!(
            (g.devices[0].usage, g.devices[0].hz),
            (Usage::Percent(50.0), Some(160_000_000))
        );
    }

    #[test]
    fn intel_clock() {
        let tree = Tree::new();
        tree.file("/sys/class/drm/card1/gt_act_freq_mhz", "300\n")
            .file("/sys/class/drm/card1/gt_max_freq_mhz", "1300\n");
        let g = Reader::default()
            .read(&tree.root(), Instant::now())
            .unwrap();
        assert_eq!(
            (g.devices[0].usage, g.devices[0].hz, g.devices[0].max_hz),
            (Usage::Unknown, Some(300_000_000), Some(1_300_000_000))
        );
    }

    #[test]
    fn the_busiest_engine_over_the_clients_each_once() {
        let tree = Tree::new();
        card(&tree, 0, INTEL);
        let video = |ms: u64| {
            format!(
                "drm-engine-video:\t{} ns\ndrm-engine-capacity-video:\t2\n",
                ms * 1_000_000
            )
        };
        client(&tree, 10, 3, 1, &(render(5000) + &video(0)));
        client(&tree, 10, 4, 1, &(render(5000) + &video(0)));
        client(&tree, 11, 3, 1, &(render(5000) + &video(0)));
        client(&tree, 12, 3, 2, &(render(100) + &video(0)));
        tree.link("/proc/12/fd/9", "/dev/null");
        let mut reader = Reader::default();
        let at = Instant::now();
        assert_eq!(usage(&mut reader, &tree, at), Usage::Measuring);
        assert_eq!(reader.clients.len(), 2);

        for (pid, fd) in [(10, 3), (10, 4), (11, 3)] {
            client(&tree, pid, fd, 1, &(render(5400) + &video(1000)));
        }
        client(&tree, 12, 3, 2, &(render(300) + &video(0)));
        assert_eq!(
            percent(&mut reader, &tree, at + seconds(2)),
            30.0,
            "render 400 + 200 of 2000 ms; the two video engines 1000 of 4000"
        );
        assert_eq!(
            percent(&mut reader, &tree, at + seconds(2) + SETTLE / 2),
            30.0,
            "too soon to tell anew"
        );
    }

    #[test]
    fn clients_that_come_and_go_make_no_jump() {
        let tree = Tree::new();
        card(&tree, 0, INTEL);
        client(&tree, 10, 3, 1, &render(90_000));
        client(&tree, 11, 3, 2, &render(50_000));
        let mut reader = Reader::default();
        let at = Instant::now();
        reader.read(&tree.root(), at);

        tree.remove("/proc/10");
        client(&tree, 11, 3, 2, &render(50_250));
        assert_eq!(percent(&mut reader, &tree, at + seconds(1)), 25.0);

        client(&tree, 12, 3, 3, &render(70_000));
        assert_eq!(
            percent(&mut reader, &tree, at + seconds(1) + LOOK),
            0.0,
            "a client found later starts from what it had used"
        );
        client(&tree, 12, 3, 3, &render(70_500));
        assert_eq!(percent(&mut reader, &tree, at + seconds(2) + LOOK), 50.0);

        client(&tree, 12, 3, 3, &render(70_400));
        assert_eq!(percent(&mut reader, &tree, at + seconds(3) + LOOK), 0.0);
        client(&tree, 12, 3, 3, &render(70_600));
        assert_eq!(
            percent(&mut reader, &tree, at + seconds(4) + LOOK),
            10.0,
            "a counter that fell back counts again past its largest"
        );

        client(&tree, 11, 3, 9, &render(1));
        tree.remove("/proc/12");
        assert_eq!(
            usage(&mut reader, &tree, at + seconds(5) + LOOK),
            Usage::Percent(0.0),
            "another client behind the descriptor, and nobody left"
        );
    }

    #[test]
    fn a_process_that_opens_the_gpu_late_is_found_by_the_next_full_look() {
        let tree = Tree::new();
        card(&tree, 0, INTEL);
        client(&tree, 10, 3, 1, &render(0));
        tree.link("/proc/11/fd/0", "/dev/null");
        let mut reader = Reader::default();
        let at = Instant::now();
        reader.read(&tree.root(), at);
        client(&tree, 11, 3, 2, &render(0));
        client(&tree, 12, 3, 3, &render(0));
        reader.read(&tree.root(), at + LOOK);
        assert_eq!(reader.clients.len(), 2, "the new process at once");
        reader.read(&tree.root(), at + LOOK_ALL);
        assert_eq!(reader.clients.len(), 3);
    }

    #[test]
    fn xe_counts_cycles_and_has_its_clock_by_gt() {
        let tree = Tree::new();
        card(&tree, 0, INTEL);
        tree.file(
            "/sys/devices/0000:00:02.0/tile0/gt0/freq0/act_freq",
            "900\n",
        )
        .file(
            "/sys/devices/0000:00:02.0/tile0/gt0/freq0/max_freq",
            "2000\n",
        )
        .file(
            "/sys/devices/0000:00:02.0/tile0/gt1/freq0/act_freq",
            "100\n",
        );
        let rcs = |busy: u64, total: u64| {
            format!("drm-cycles-rcs:\t{busy}\ndrm-total-cycles-rcs:\t{total}\n")
        };
        client(&tree, 10, 3, 1, &rcs(100, 10_000));
        let mut reader = Reader::default();
        let at = Instant::now();
        let g = reader.read(&tree.root(), at).unwrap();
        assert_eq!(
            (g.devices[0].usage, g.devices[0].hz, g.devices[0].max_hz),
            (Usage::Measuring, Some(900_000_000), Some(2_000_000_000))
        );
        client(&tree, 10, 3, 1, &rcs(850, 11_000));
        assert_eq!(percent(&mut reader, &tree, at + seconds(1)), 75.0);

        tree.file(
            "/sys/devices/0000:00:02.0/power/runtime_status",
            "suspended\n",
        );
        client(&tree, 10, 3, 1, &rcs(9999, 12_000));
        let g = reader.read(&tree.root(), at + seconds(2)).unwrap();
        assert_eq!(
            (g.devices[0].usage, g.devices[0].hz),
            (Usage::Percent(0.0), None)
        );
        assert_eq!(
            reader.clients.values().next().unwrap().engines[0].work,
            Work::Cycles {
                busy: 850,
                total: 11_000
            },
            "asleep, its clients are not read"
        );
    }

    #[test]
    fn unavailable() {
        let tree = Tree::new();
        tree.dir("/sys/class/drm/card0/device");
        assert_eq!(Reader::default().read(&tree.root(), Instant::now()), None);
    }
}
