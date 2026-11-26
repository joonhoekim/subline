//! Memory and swap from /proc/meminfo, in bytes.

use std::time::Instant;

use crate::{Availability, Root, Sampler};

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Memory {
    pub total: u64,
    /// What can be had without swapping (MemAvailable).
    pub available: u64,
    pub swap_total: u64,
    pub swap_free: u64,
}

impl Memory {
    pub fn used(&self) -> u64 {
        self.total.saturating_sub(self.available)
    }
}

pub fn parse(meminfo: &str) -> Option<Memory> {
    let field = |key: &str| {
        meminfo.lines().find_map(|l| {
            let (name, rest) = l.split_once(':')?;
            (name == key)
                .then(|| {
                    rest.split_whitespace()
                        .next()?
                        .parse::<u64>()
                        .ok()
                        .map(|kib| kib * 1024)
                })
                .flatten()
        })
    };
    let total = field("MemTotal")?;
    let available = field("MemAvailable")
        .or_else(|| {
            Some(field("MemFree")? + field("Buffers").unwrap_or(0) + field("Cached").unwrap_or(0))
        })
        .unwrap_or(0);
    Some(Memory {
        total,
        available,
        swap_total: field("SwapTotal").unwrap_or(0),
        swap_free: field("SwapFree").unwrap_or(0),
    })
}

impl Sampler for Memory {
    fn probe(root: &Root) -> Availability {
        Self::sample(root, None, Instant::now()).is_some().into()
    }

    fn sample(root: &Root, _prev: Option<&Self>, _at: Instant) -> Option<Self> {
        parse(&root.read("/proc/meminfo")?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fixture::Tree;

    #[test]
    fn meminfo() {
        let tree = Tree::new();
        tree.file("/proc/meminfo", "MemTotal:       15498212 kB\nMemFree:  1000 kB\nMemAvailable:    8000000 kB\nSwapTotal: 2048 kB\nSwapFree: 1024 kB\n");
        let m = Memory::sample(&tree.root(), None, Instant::now()).unwrap();
        assert_eq!(m.total, 15498212 * 1024);
        assert_eq!(m.available, 8000000 * 1024);
        assert_eq!(m.used(), (15498212 - 8000000) * 1024);
        assert_eq!((m.swap_total, m.swap_free), (2048 * 1024, 1024 * 1024));
    }

    #[test]
    fn old_kernels_without_available() {
        let m = parse("MemTotal: 100 kB\nMemFree: 10 kB\nBuffers: 5 kB\nCached: 20 kB\n").unwrap();
        assert_eq!(m.available, 35 * 1024);
        assert!(parse("").is_none());
    }
}
