//! Processor use from /proc/stat, and each core's clock from cpufreq where the kernel has it.

use std::time::Instant;

use crate::{Availability, Root, Sampler};

#[derive(Debug, Clone, PartialEq)]
pub struct Cpu {
    pub total: Core,
    pub cores: Vec<Core>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Core {
    /// The kernel's number for it; None for the total.
    pub id: Option<usize>,
    /// Jiffies spent working and in all since boot.
    pub busy: u64,
    pub all: u64,
    /// 0..100 since the previous sample.
    pub percent: Option<f64>,
    pub khz: Option<u64>,
}

impl Core {
    fn since(&mut self, prev: &Core) {
        let all = self.all.saturating_sub(prev.all);
        if all > 0 && self.busy >= prev.busy {
            self.percent = Some(((self.busy - prev.busy) as f64 / all as f64 * 100.0).min(100.0));
        }
    }
}

/// One "cpu" or "cpuN" line: user nice system idle iowait irq softirq steal (guest time is
/// already in user and nice).
fn line(line: &str) -> Option<Core> {
    let mut words = line.split_whitespace();
    let name = words.next()?.strip_prefix("cpu")?;
    let id = if name.is_empty() {
        None
    } else {
        Some(name.parse().ok()?)
    };
    let n: Vec<u64> = words.take(8).map(|w| w.parse().unwrap_or(0)).collect();
    if n.len() < 4 {
        return None;
    }
    let all: u64 = n.iter().sum();
    let idle = n[3] + n.get(4).copied().unwrap_or(0);
    Some(Core {
        id,
        busy: all - idle,
        all,
        percent: None,
        khz: None,
    })
}

pub fn parse(stat: &str) -> Option<Cpu> {
    let mut cores = stat
        .lines()
        .filter(|l| l.starts_with("cpu"))
        .filter_map(line);
    let total = cores.next().filter(|c| c.id.is_none())?;
    Some(Cpu {
        total,
        cores: cores.collect(),
    })
}

impl Sampler for Cpu {
    fn probe(root: &Root) -> Availability {
        root.read("/proc/stat")
            .and_then(|s| parse(&s))
            .is_some()
            .into()
    }

    fn sample(root: &Root, prev: Option<&Self>, _at: Instant) -> Option<Self> {
        let mut cpu = parse(&root.read("/proc/stat")?)?;
        for core in &mut cpu.cores {
            let id = core.id.unwrap_or(0);
            core.khz = root.number(format!(
                "/sys/devices/system/cpu/cpu{id}/cpufreq/scaling_cur_freq"
            ));
        }
        if let Some(prev) = prev {
            cpu.total.since(&prev.total);
            for core in &mut cpu.cores {
                if let Some(before) = prev.cores.iter().find(|c| c.id == core.id) {
                    core.since(before);
                }
            }
        }
        Some(cpu)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fixture::Tree;

    const STAT: &str = "cpu  100 0 100 700 100 0 0 0 0 0\ncpu0 50 0 50 350 50 0 0 0 0 0\ncpu1 50 0 50 350 50 0 0 0 0 0\nintr 1 2 3\n";
    const LATER: &str = "cpu  200 0 200 1300 100 0 0 0 0 0\ncpu0 150 0 50 400 50 0 0 0 0 0\ncpu1 50 0 150 900 50 0 0 0 0 0\n";

    #[test]
    fn use_since_the_last_sample() {
        let tree = Tree::new();
        tree.file("/proc/stat", STAT).file(
            "/sys/devices/system/cpu/cpu1/cpufreq/scaling_cur_freq",
            "1804800\n",
        );
        let root = tree.root();
        assert_eq!(Cpu::probe(&root), Availability::Available);
        let at = Instant::now();
        let first = Cpu::sample(&root, None, at).unwrap();
        assert_eq!((first.total.busy, first.total.all), (200, 1000));
        assert_eq!(first.total.percent, None);
        assert_eq!(first.cores.len(), 2);
        assert_eq!(first.cores[0].khz, None);
        assert_eq!(first.cores[1].khz, Some(1804800));

        tree.file("/proc/stat", LATER);
        let next = Cpu::sample(&root, Some(&first), at).unwrap();
        assert_eq!(next.total.percent, Some(200.0 / 800.0 * 100.0));
        assert_eq!(next.cores[0].percent, Some(100.0 / 150.0 * 100.0));
        assert_eq!(next.cores[1].percent, Some(100.0 / 650.0 * 100.0));
    }

    #[test]
    fn missing() {
        let tree = Tree::new();
        assert_eq!(Cpu::probe(&tree.root()), Availability::Unavailable);
        assert!(parse("intr 1\n").is_none());
    }
}
