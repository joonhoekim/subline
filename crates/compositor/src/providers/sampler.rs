//! The sysfs and /proc side, on a thread of its own: battery, backlight, the system monitor, and
//! the network and Bluetooth where there is no control thread.

use std::{sync::mpsc, time::Instant};

use smithay::reexports::calloop::channel;
use subline_sysinfo::{self as sysinfo, Availability, Root, Sampler};

use super::{Bluetooth, Domain, Network, Periods, Schedule, Update};

/// One look at the whole machine for the monitor.
#[derive(Debug, Clone, Default, PartialEq)]
#[allow(dead_code)]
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
    /// The GPU that tells how busy it is, else the one that tells its clock.
    pub fn gpu_device(&self) -> Option<&sysinfo::gpu::GpuDevice> {
        let g = self.gpu.as_ref()?;
        g.devices
            .iter()
            .find(|d| d.busy.is_some())
            .or_else(|| g.devices.iter().find(|d| d.hz.is_some()))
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

/// The monitor's previous sample, for rates, whether there is a GPU to ask, and the temperature
/// files.
#[derive(Default)]
struct Monitor {
    prev: Option<MonitorSample>,
    gpu: Option<Availability>,
    sensors: Option<Vec<sysinfo::sensors::Input>>,
    /// Read every temperature, not only the processor's.
    pub all: bool,
}

impl Monitor {
    fn sample(&mut self, root: &Root) -> MonitorSample {
        let at = Instant::now();
        let prev = self.prev.take().unwrap_or_default();
        let gpu = *self.gpu.get_or_insert_with(|| sysinfo::Gpu::probe(root));
        let sample = MonitorSample {
            at: Some(at),
            cpu: sysinfo::Cpu::sample(root, prev.cpu.as_ref(), at),
            memory: sysinfo::Memory::sample(root, None, at),
            disks: sysinfo::Disks::sample(root, prev.disks.as_ref(), at),
            network: sysinfo::Network::sample(root, prev.network.as_ref(), at),
            sensors: self.sensors(root),
            gpu: (gpu == Availability::Available)
                .then(|| sysinfo::Gpu::sample(root, None, at))
                .flatten(),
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

pub fn start(root: Root, out: channel::Sender<Update>) -> mpsc::Sender<Periods> {
    let (tx, rx) = mpsc::channel::<Periods>();
    std::thread::Builder::new()
        .name("sampler".into())
        .spawn(move || {
            let mut schedule = Schedule::default();
            let mut monitor = Monitor::default();
            loop {
                match rx.recv_timeout(schedule.wait(Instant::now())) {
                    Ok(periods) => {
                        schedule.set(periods, Instant::now());
                        if schedule.period(Domain::Monitor).is_none() {
                            monitor = Monitor::default();
                        }
                        monitor.all = schedule.period(Domain::Sensors).is_some();
                    }
                    Err(mpsc::RecvTimeoutError::Timeout) => {}
                    Err(mpsc::RecvTimeoutError::Disconnected) => return,
                }
                for domain in schedule.take_due(Instant::now()) {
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
