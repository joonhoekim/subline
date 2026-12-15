//! The monitor's readings over the last two minutes, one fixed ring of numbers per series, kept
//! while the system tab is in sight.

use subline_sysinfo::gpu::Usage;

use super::MonitorSample;

/// Samples kept for the monitor's graphs: two minutes at 1 Hz.
pub const HISTORY: usize = 120;

/// The last [`HISTORY`] readings of one series; NaN where a sample had none.
#[derive(Debug, Clone, PartialEq)]
pub struct Trend {
    values: [f32; HISTORY],
    len: usize,
    /// Where the next reading goes.
    next: usize,
}

impl Default for Trend {
    fn default() -> Self {
        Self {
            values: [f32::NAN; HISTORY],
            len: 0,
            next: 0,
        }
    }
}

impl Trend {
    pub fn push(&mut self, value: Option<f64>) {
        self.values[self.next] = value.map_or(f32::NAN, |v| v as f32);
        self.next = (self.next + 1) % HISTORY;
        self.len = (self.len + 1).min(HISTORY);
    }

    pub fn clear(&mut self) {
        self.len = 0;
        self.next = 0;
    }

    pub fn len(&self) -> usize {
        self.len
    }

    /// The `i`th oldest.
    pub fn get(&self, i: usize) -> f32 {
        if i >= self.len {
            return f32::NAN;
        }
        self.values[(self.next + HISTORY - self.len + i) % HISTORY]
    }

    /// Oldest first.
    pub fn iter(&self) -> impl DoubleEndedIterator<Item = f32> + ExactSizeIterator + Clone + '_ {
        (0..self.len).map(move |i| self.get(i))
    }

    /// The largest reading kept, 0 with none.
    pub fn max(&self) -> f32 {
        self.iter().filter(|v| !v.is_nan()).fold(0.0, f32::max)
    }
}

/// What the graphs show: CPU %, memory used (0..1), the GPU (0..1 where its share is known, else
/// its clock in GHz), and rates in B/s.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Trends {
    pub cpu: Trend,
    pub memory: Trend,
    pub gpu: Trend,
    pub down: Trend,
    pub up: Trend,
    pub read: Trend,
    pub write: Trend,
    /// Whether the GPU's last reading was its share rather than its clock.
    pub gpu_share: bool,
}

impl Trends {
    pub fn push(&mut self, s: &MonitorSample) {
        self.cpu.push(s.cpu.as_ref().and_then(|c| c.total.percent));
        self.memory.push(
            s.memory
                .as_ref()
                .map(|m| m.used() as f64 / m.total.max(1) as f64),
        );
        let gpu = s
            .gpu_device()
            .and_then(|d| match (d.usage, d.hz, d.max_hz) {
                (Usage::Percent(busy), ..) => Some((busy / 100.0, true)),
                (Usage::Unknown, Some(hz), Some(max)) if max > 0 => {
                    Some((hz as f64 / max as f64, true))
                }
                (Usage::Unknown, Some(hz), _) => Some((hz as f64 / 1e9, false)),
                (Usage::Unknown, None, _) | (Usage::Measuring, ..) => None,
            });
        self.gpu_share = gpu.is_none_or(|g| g.1);
        self.gpu.push(gpu.map(|g| g.0));
        let (down, up) = s.network_rates().unzip();
        self.down.push(down);
        self.up.push(up);
        let (read, write) = s.disk_rates().unzip();
        self.read.push(read);
        self.write.push(write);
    }

    pub fn clear(&mut self) {
        for t in [
            &mut self.cpu,
            &mut self.memory,
            &mut self.gpu,
            &mut self.down,
            &mut self.up,
            &mut self.read,
            &mut self.write,
        ] {
            t.clear();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_trend_keeps_the_last_oldest_first() {
        let mut t = Trend::default();
        assert_eq!((t.len(), t.max()), (0, 0.0));
        for i in 0..HISTORY + 5 {
            t.push(Some(i as f64));
        }
        assert_eq!(t.len(), HISTORY);
        assert_eq!(t.iter().next(), Some(5.0));
        assert_eq!(t.get(1), 6.0);
        assert!(t.get(HISTORY).is_nan());
        assert_eq!(t.iter().next_back(), Some((HISTORY + 4) as f32));
        t.push(None);
        assert!(
            t.iter().next_back().unwrap().is_nan(),
            "a gap where there was no reading"
        );
        assert_eq!(t.max(), (HISTORY + 4) as f32);
        t.clear();
        assert_eq!(t.iter().count(), 0);
    }

    #[test]
    fn a_gpu_being_measured_leaves_a_gap_not_its_clock() {
        let sample = |usage| MonitorSample {
            gpu: Some(subline_sysinfo::Gpu {
                devices: vec![subline_sysinfo::gpu::GpuDevice {
                    name: "card0".into(),
                    usage,
                    hz: Some(500),
                    max_hz: Some(1000),
                    memory: None,
                }],
            }),
            ..MonitorSample::default()
        };
        let mut t = Trends::default();
        t.push(&sample(Usage::Measuring));
        assert!(t.gpu.get(0).is_nan() && t.gpu_share);
        t.push(&sample(Usage::Percent(25.0)));
        t.push(&sample(Usage::Unknown));
        assert_eq!((t.gpu.get(1), t.gpu.get(2)), (0.25, 0.5));
    }
}
