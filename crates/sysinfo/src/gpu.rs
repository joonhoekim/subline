//! GPU load where the kernel shows it in sysfs: amdgpu's gpu_busy_percent, a devfreq GPU's load
//! (some SoCs; mainline msm shows only its clock), Intel's clock. NVIDIA and the rest show nothing
//! portable, and debugfs is never read.

use std::time::Instant;

use crate::{Availability, Root, Sampler};

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Gpu {
    pub devices: Vec<GpuDevice>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct GpuDevice {
    pub name: String,
    /// 0..100; None where only the clock is known.
    pub busy: Option<f64>,
    pub hz: Option<u64>,
    pub max_hz: Option<u64>,
}

fn drm(root: &Root) -> Vec<GpuDevice> {
    let mut out = Vec::new();
    for card in root
        .entries("/sys/class/drm")
        .into_iter()
        .filter(|c| c.starts_with("card") && !c.contains('-'))
    {
        let dir = format!("/sys/class/drm/{card}");
        if let Some(busy) = root.number::<f64>(format!("{dir}/device/gpu_busy_percent")) {
            out.push(GpuDevice {
                name: card,
                busy: Some(busy),
                hz: None,
                max_hz: None,
            });
        } else if let Some(mhz) = root.number::<u64>(format!("{dir}/gt_act_freq_mhz")) {
            let max = root.number::<u64>(format!("{dir}/gt_max_freq_mhz"));
            out.push(GpuDevice {
                name: card,
                busy: None,
                hz: Some(mhz * 1_000_000),
                max_hz: max.map(|m| m * 1_000_000),
            });
        }
    }
    out
}

/// "45" or "45@600000000Hz".
fn load(text: &str) -> Option<f64> {
    text.split('@').next()?.trim().parse().ok()
}

fn devfreq(root: &Root) -> Vec<GpuDevice> {
    root.entries("/sys/class/devfreq")
        .into_iter()
        .filter(|d| ["gpu", "mali", "kgsl"].iter().any(|k| d.contains(k)))
        .filter_map(|name| {
            let dir = format!("/sys/class/devfreq/{name}");
            let hz = root.number(format!("{dir}/cur_freq"));
            let busy = root.value(format!("{dir}/load")).and_then(|l| load(&l));
            (hz.is_some() || busy.is_some()).then(|| GpuDevice {
                busy,
                hz,
                max_hz: root.number(format!("{dir}/max_freq")),
                name,
            })
        })
        .collect()
}

impl Sampler for Gpu {
    fn probe(root: &Root) -> Availability {
        Self::sample(root, None, Instant::now()).is_some().into()
    }

    fn sample(root: &Root, _prev: Option<&Self>, _at: Instant) -> Option<Self> {
        let mut devices = drm(root);
        devices.extend(devfreq(root));
        (!devices.is_empty()).then_some(Gpu { devices })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fixture::Tree;

    #[test]
    fn amdgpu() {
        let tree = Tree::new();
        tree.file("/sys/class/drm/card0/device/gpu_busy_percent", "37\n")
            .dir("/sys/class/drm/card0-eDP-1")
            .dir("/sys/class/drm/renderD128");
        let g = Gpu::sample(&tree.root(), None, Instant::now()).unwrap();
        assert_eq!(
            g.devices,
            [GpuDevice {
                name: "card0".into(),
                busy: Some(37.0),
                hz: None,
                max_hz: None
            }]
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
        let g = Gpu::sample(&tree.root(), None, Instant::now()).unwrap();
        assert_eq!(g.devices.len(), 2);
        assert_eq!(
            (g.devices[0].busy, g.devices[0].hz, g.devices[0].max_hz),
            (None, Some(160000000), Some(726000000))
        );
        assert_eq!(g.devices[1].busy, Some(45.0));
    }

    #[test]
    fn intel_clock() {
        let tree = Tree::new();
        tree.file("/sys/class/drm/card1/gt_act_freq_mhz", "300\n")
            .file("/sys/class/drm/card1/gt_max_freq_mhz", "1300\n");
        let g = Gpu::sample(&tree.root(), None, Instant::now()).unwrap();
        assert_eq!(
            (g.devices[0].busy, g.devices[0].hz),
            (None, Some(300_000_000))
        );
    }

    #[test]
    fn unavailable() {
        let tree = Tree::new();
        tree.dir("/sys/class/drm/card0/device");
        assert_eq!(Gpu::probe(&tree.root()), Availability::Unavailable);
    }
}
