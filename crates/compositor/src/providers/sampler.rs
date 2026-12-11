//! The sysfs and /proc side, on a thread of its own: battery, backlight, the keyboard's
//! backlight, the system monitor, and the network and Bluetooth where there is no control thread.

use std::{sync::mpsc, time::Instant};

use smithay::reexports::calloop::channel;
use subline_sysinfo::{self as sysinfo, Root, Sampler};

use super::{Bluetooth, Domain, Network, Periods, Schedule, Update};

/// One look at the whole machine for the monitor.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct MonitorSample {
    pub at: Option<Instant>,
    pub cpu: Option<sysinfo::Cpu>,
    pub memory: Option<sysinfo::Memory>,
    pub disks: Option<sysinfo::Disks>,
    pub network: Option<sysinfo::Network>,
    pub sensors: Option<sysinfo::Sensors>,
    pub gpu: Option<sysinfo::Gpu>,
}

impl MonitorSample {
    /// The busiest GPU, else one that is about to tell how busy it is, else one that tells its
    /// clock.
    pub fn gpu_device(&self) -> Option<&sysinfo::gpu::GpuDevice> {
        let devices = &self.gpu.as_ref()?.devices;
        devices
            .iter()
            .rev()
            .filter_map(|d| Some((d, d.usage.percent()?)))
            .max_by(|a, b| a.1.total_cmp(&b.1))
            .map(|(d, _)| d)
            .or_else(|| {
                devices
                    .iter()
                    .find(|d| d.usage == sysinfo::gpu::Usage::Measuring)
            })
            .or_else(|| devices.iter().find(|d| d.hz.is_some()))
    }

    /// The root's file system (the first where the root is on no disk), or one that is nearly full
    /// and fuller.
    pub fn disk_shown(&self) -> Option<&sysinfo::disk::Mount> {
        let mounts = &self.disks.as_ref()?.mounts;
        let first = mounts.first()?;
        mounts
            .iter()
            .rev()
            .filter(|m| m.space.nearly_full() && m.space.share() > first.space.share())
            .max_by(|a, b| a.space.share().total_cmp(&b.space.share()))
            .or(Some(first))
    }

    /// Read and written [B/s], all disks.
    pub fn disk_rates(&self) -> Option<(f64, f64)> {
        let disks = self.disks.as_ref()?;
        let sum = |f: fn(&sysinfo::disk::Device) -> Option<f64>| {
            disks
                .devices
                .iter()
                .filter_map(f)
                .fold(0.0, |a, b| a + b.max(0.0))
        };
        disks
            .devices
            .iter()
            .any(|d| d.read_rate.is_some())
            .then(|| (sum(|d| d.read_rate), sum(|d| d.write_rate)))
    }

    /// Down and up [B/s] over all interfaces, while one is up.
    pub fn network_rates(&self) -> Option<(f64, f64)> {
        let net = self.network.as_ref()?;
        let sum = |f: fn(&sysinfo::net::Interface) -> Option<f64>| {
            net.interfaces
                .iter()
                .filter_map(f)
                .fold(0.0, |a, b| a + b.max(0.0))
        };
        net.interfaces
            .iter()
            .any(|i| i.up)
            .then(|| (sum(|i| i.receive_rate), sum(|i| i.send_rate)))
    }
}

/// The monitor's previous sample, for rates, the GPUs' reader while someone shows one, and the
/// temperature files.
#[derive(Default)]
struct Monitor {
    prev: Option<MonitorSample>,
    gpu: Option<sysinfo::gpu::Reader>,
    sensors: Option<Vec<sysinfo::sensors::Input>>,
    /// Read every temperature, not only the processor's.
    all: bool,
}

impl Monitor {
    fn sample(&mut self, root: &Root) -> MonitorSample {
        let at = Instant::now();
        let prev = self.prev.take().unwrap_or_default();
        let sample = MonitorSample {
            at: Some(at),
            cpu: sysinfo::Cpu::sample(root, prev.cpu.as_ref(), at),
            memory: sysinfo::Memory::sample(root, None, at),
            disks: sysinfo::Disks::sample(root, prev.disks.as_ref(), at),
            network: sysinfo::Network::sample(root, prev.network.as_ref(), at),
            sensors: self.sensors(root),
            gpu: self.gpu.as_mut().and_then(|g| g.read(root, at)),
        };
        self.prev = Some(sample.clone());
        sample
    }

    /// The temperatures, looked for again when one could not be read: every one with `all`,
    /// else the processor's (all of them where none is named for it).
    fn sensors(&mut self, root: &Root) -> Option<sysinfo::Sensors> {
        let inputs = self
            .sensors
            .get_or_insert_with(|| sysinfo::Sensors::inputs(root));
        let cpu: Vec<sysinfo::sensors::Input> = if self.all {
            Vec::new()
        } else {
            inputs.iter().filter(|i| i.is_cpu()).cloned().collect()
        };
        let wanted = if cpu.is_empty() {
            &inputs[..]
        } else {
            &cpu[..]
        };
        let read = sysinfo::Sensors::read(root, wanted);
        if read.as_ref().map_or(0, |s| s.temperatures.len()) < wanted.len() {
            self.sensors = None;
        }
        read
    }
}

/// Wi-Fi from sysfs: whether a wireless interface is there and up, and its signal.
pub fn network(root: &Root) -> Network {
    let airplane = sysinfo::rfkill::airplane(root);
    let Some(n) = sysinfo::Network::sample(root, None, Instant::now()) else {
        return Network {
            airplane,
            ..Network::default()
        };
    };
    Network {
        wifi_up: n.wifi_up(),
        wireless: n.wireless(),
        signal: n.wifi_signal(),
        airplane,
        ..Network::default()
    }
}

/// The plain reads; the monitor keeps state and is read on the thread.
pub fn read(root: &Root, domain: Domain) -> Option<Update> {
    let now = Instant::now();
    Some(match domain {
        Domain::Battery => Update::Battery(sysinfo::Battery::sample(root, None, now)),
        Domain::Backlight => {
            Update::Backlight(sysinfo::Backlight::sample(root, None, now).map(|b| b.fraction()))
        }
        Domain::KeyboardBacklight => {
            Update::KeyboardBacklight(sysinfo::leds::keyboard_backlight(root))
        }
        Domain::Network => Update::Network(network(root)),
        Domain::Bluetooth => Update::Bluetooth(sysinfo::Bluetooth::sample(root, None, now).map_or(
            Bluetooth::default(),
            |b| Bluetooth {
                on: Some(b.on),
                connected: b.connected,
                ..Bluetooth::default()
            },
        )),
        _ => return None,
    })
}

pub enum Message {
    Periods(Box<Periods>),
    /// Read once, now, whoever shows it.
    Read(Domain),
}

pub fn start(root: Root, out: channel::Sender<Update>) -> mpsc::Sender<Message> {
    let (tx, rx) = mpsc::channel::<Message>();
    std::thread::Builder::new()
        .name("sampler".into())
        .spawn(move || {
            let mut schedule = Schedule::default();
            let mut monitor = Monitor::default();
            loop {
                let mut asked = None;
                match rx.recv_timeout(schedule.wait(Instant::now())) {
                    Ok(Message::Read(domain)) => asked = Some(domain),
                    Ok(Message::Periods(periods)) => {
                        schedule.set(*periods, Instant::now());
                        if schedule.period(Domain::Monitor).is_none() {
                            monitor = Monitor::default();
                        }
                        monitor.all = schedule.period(Domain::Sensors).is_some();
                        if schedule.period(Domain::Gpu).is_none() {
                            monitor.gpu = None;
                        } else {
                            monitor.gpu.get_or_insert_default();
                        }
                    }
                    Err(mpsc::RecvTimeoutError::Timeout) => {}
                    Err(mpsc::RecvTimeoutError::Disconnected) => return,
                }
                for domain in asked.into_iter().chain(schedule.take_due(Instant::now())) {
                    let update = match domain {
                        Domain::Monitor => Update::Monitor(Box::new(monitor.sample(&root))),
                        _ => match read(&root, domain) {
                            Some(update) => update,
                            None => continue,
                        },
                    };
                    if out.send(update).is_err() {
                        return;
                    }
                }
            }
        })
        .expect("sampler thread");
    tx
}

#[cfg(test)]
mod tests {
    use sysinfo::{
        disk::{Mount, Space},
        gpu::{GpuDevice, Usage},
    };

    use super::*;

    #[test]
    fn the_gpu_shown_is_the_busiest() {
        let shown = |usages: &[Usage]| {
            let sample = MonitorSample {
                gpu: Some(sysinfo::Gpu {
                    devices: usages
                        .iter()
                        .enumerate()
                        .map(|(i, &usage)| GpuDevice {
                            name: format!("card{i}"),
                            usage,
                            hz: Some(1),
                            max_hz: None,
                            memory: None,
                        })
                        .collect(),
                }),
                ..MonitorSample::default()
            };
            sample.gpu_device().map(|d| d.name.clone())
        };
        use Usage::*;
        assert_eq!(shown(&[Percent(3.0), Percent(80.0)]).unwrap(), "card1");
        assert_eq!(shown(&[Percent(0.0), Percent(0.0)]).unwrap(), "card0");
        assert_eq!(shown(&[Unknown, Measuring, Percent(0.0)]).unwrap(), "card2");
        assert_eq!(shown(&[Unknown, Measuring]).unwrap(), "card1");
        assert_eq!(shown(&[Unknown, Unknown]).unwrap(), "card0");
        assert_eq!(shown(&[]), None);
    }

    #[test]
    fn the_disk_shown_is_the_first_until_another_is_nearly_full() {
        let shown = |used: &[u64]| {
            let sample = MonitorSample {
                disks: Some(sysinfo::Disks {
                    at: Instant::now(),
                    devices: Vec::new(),
                    mounts: used
                        .iter()
                        .map(|&used| Mount {
                            device: String::new(),
                            path: String::new(),
                            fstype: String::new(),
                            space: Space {
                                total: 100,
                                used,
                                available: 100 - used,
                            },
                        })
                        .collect(),
                }),
                ..MonitorSample::default()
            };
            sample.disk_shown().map(|m| m.space.used)
        };
        assert_eq!(shown(&[40, 89]), Some(40));
        assert_eq!(shown(&[40, 91, 95]), Some(95));
        assert_eq!(shown(&[97, 91]), Some(97));
        assert_eq!(shown(&[]), None);
    }
}
