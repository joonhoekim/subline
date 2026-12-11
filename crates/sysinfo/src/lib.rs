//! What the kernel tells about the machine through /proc and /sys: processor, memory, disks,
//! network, Bluetooth, temperatures, battery, backlight, GPU, the torch LED and the keyboard's
//! backlight; and the past logins of /var/log/wtmp. Read-only, and never debugfs.
//!
//! Every sampler reads below a [`Root`], "/" on a machine and a fixture tree in tests. Rates come
//! from the difference to the previous sample.

use std::{
    fs,
    path::{Path, PathBuf},
    time::Instant,
};

pub mod bluetooth;
pub mod cpu;
pub mod disk;
pub mod gpu;
pub mod leds;
pub mod logins;
pub mod memory;
pub mod net;
pub mod power;
pub mod rfkill;
pub mod sensors;

pub use bluetooth::Bluetooth;
pub use cpu::Cpu;
pub use disk::Disks;
pub use gpu::Gpu;
pub use memory::Memory;
pub use net::Network;
pub use power::{Backlight, Battery, Charge};
pub use sensors::Sensors;

/// Where / is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Root(PathBuf);

impl Default for Root {
    fn default() -> Self {
        Self(PathBuf::from("/"))
    }
}

impl Root {
    pub fn new(path: impl Into<PathBuf>) -> Self {
        Self(path.into())
    }

    /// An absolute path ("/proc/stat") below the root.
    pub fn path(&self, path: impl AsRef<Path>) -> PathBuf {
        let path = path.as_ref();
        self.0.join(path.strip_prefix("/").unwrap_or(path))
    }

    fn read(&self, path: impl AsRef<Path>) -> Option<String> {
        fs::read_to_string(self.path(path)).ok()
    }

    /// A one-value sysfs file, trimmed.
    fn value(&self, path: impl AsRef<Path>) -> Option<String> {
        Some(self.read(path)?.trim().to_owned())
    }

    fn number<T: std::str::FromStr>(&self, path: impl AsRef<Path>) -> Option<T> {
        self.value(path)?.parse().ok()
    }

    /// Entry names of a directory, sorted so the first of a kind is always the same one.
    fn entries(&self, path: impl AsRef<Path>) -> Vec<String> {
        let mut names: Vec<String> = fs::read_dir(self.path(path))
            .map(|dir| {
                dir.filter_map(Result::ok)
                    .map(|e| e.file_name().to_string_lossy().into_owned())
                    .collect()
            })
            .unwrap_or_default();
        names.sort_by(|a, b| natural(a, b));
        names
    }
}

/// "cpu2" before "cpu10".
fn natural(a: &str, b: &str) -> std::cmp::Ordering {
    let split = |s: &str| {
        let digits = s.len() - s.bytes().rev().take_while(u8::is_ascii_digit).count();
        (s[..digits].to_owned(), s[digits..].parse::<u64>().ok())
    };
    split(a).cmp(&split(b)).then_with(|| a.cmp(b))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Availability {
    Available,
    Unavailable,
}

impl From<bool> for Availability {
    fn from(available: bool) -> Self {
        if available {
            Self::Available
        } else {
            Self::Unavailable
        }
    }
}

/// One kind of fact read from the kernel.
pub trait Sampler: Sized {
    /// Whether this machine has it at all, worth asking once.
    fn probe(root: &Root) -> Availability;

    /// Now, with rates against `prev` where there is one.
    fn sample(root: &Root, prev: Option<&Self>, at: Instant) -> Option<Self>;
}

/// Per second from two counter readings; None without an earlier one or across a reset.
fn rate(now: u64, prev: Option<u64>, seconds: f64) -> Option<f64> {
    let prev = prev?;
    (now >= prev && seconds > 0.0).then(|| (now - prev) as f64 / seconds)
}

#[cfg(test)]
pub(crate) mod fixture {
    use std::{
        fs,
        path::PathBuf,
        sync::atomic::{AtomicUsize, Ordering},
    };

    use super::Root;

    /// A tree of files under the temporary directory, removed when dropped.
    pub struct Tree(PathBuf);

    impl Tree {
        pub fn new() -> Self {
            static NEXT: AtomicUsize = AtomicUsize::new(0);
            let dir = std::env::temp_dir().join(format!(
                "subline-sysinfo-{}-{}",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            ));
            let _ = fs::remove_dir_all(&dir);
            fs::create_dir_all(&dir).unwrap();
            Self(dir)
        }

        pub fn file(&self, path: &str, text: &str) -> &Self {
            self.bytes(path, text.as_bytes())
        }

        pub fn bytes(&self, path: &str, bytes: &[u8]) -> &Self {
            let path = self.0.join(path.trim_start_matches('/'));
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, bytes).unwrap();
            self
        }

        pub fn dir(&self, path: &str) -> &Self {
            fs::create_dir_all(self.0.join(path.trim_start_matches('/'))).unwrap();
            self
        }

        /// A symbolic link, which need not lead anywhere.
        pub fn link(&self, path: &str, target: &str) -> &Self {
            let path = self.0.join(path.trim_start_matches('/'));
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            let _ = fs::remove_file(&path);
            std::os::unix::fs::symlink(target, path).unwrap();
            self
        }

        pub fn remove(&self, path: &str) -> &Self {
            fs::remove_dir_all(self.0.join(path.trim_start_matches('/'))).unwrap();
            self
        }

        pub fn root(&self) -> Root {
            Root::new(&self.0)
        }
    }

    impl Drop for Tree {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn paths_stay_below_the_root() {
        let root = Root::new("/tmp/x");
        assert_eq!(root.path("/proc/stat"), PathBuf::from("/tmp/x/proc/stat"));
        assert_eq!(
            Root::default().path("/proc/stat"),
            PathBuf::from("/proc/stat")
        );
    }

    #[test]
    fn entries_in_natural_order() {
        let tree = fixture::Tree::new();
        tree.dir("d/cpu10")
            .dir("d/cpu2")
            .dir("d/cpu1")
            .dir("d/cpufreq");
        assert_eq!(
            tree.root().entries("/d"),
            ["cpu1", "cpu2", "cpu10", "cpufreq"]
        );
        assert!(tree.root().entries("/missing").is_empty());
    }

    #[test]
    fn rates() {
        assert_eq!(rate(300, Some(100), 2.0), Some(100.0));
        assert_eq!(rate(300, None, 2.0), None);
        assert_eq!(rate(5, Some(100), 2.0), None, "a counter that went back");
    }
}
