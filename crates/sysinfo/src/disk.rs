//! Disk traffic from /proc/diskstats and the space of mounted file systems.

use std::{ffi::CString, os::unix::ffi::OsStrExt, path::Path, time::Instant};

use crate::{Availability, Root, Sampler, rate};

/// diskstats counts 512-byte sectors whatever the device's own sector size.
const SECTOR: u64 = 512;

#[derive(Debug, Clone, PartialEq)]
pub struct Disks {
    pub at: Instant,
    pub devices: Vec<Device>,
    pub mounts: Vec<Mount>,
}

/// A whole disk; partitions, loop and RAM disks are left out.
#[derive(Debug, Clone, PartialEq)]
pub struct Device {
    pub name: String,
    pub read: u64,
    pub written: u64,
    /// Bytes a second since the previous sample.
    pub read_rate: Option<f64>,
    pub write_rate: Option<f64>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Mount {
    pub device: String,
    pub path: String,
    pub fstype: String,
    pub space: Space,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Space {
    pub total: u64,
    pub used: u64,
    /// What an ordinary user can still write.
    pub available: u64,
}

/// The file system holding `path`.
pub fn space(path: impl AsRef<Path>) -> Option<Space> {
    let path = CString::new(path.as_ref().as_os_str().as_bytes()).ok()?;
    let mut st: libc::statvfs = unsafe { std::mem::zeroed() };
    if unsafe { libc::statvfs(path.as_ptr(), &mut st) } != 0 {
        return None;
    }
    let size = st.f_frsize as u64;
    Some(Space {
        total: st.f_blocks as u64 * size,
        used: (st.f_blocks as u64).saturating_sub(st.f_bfree as u64) * size,
        available: st.f_bavail as u64 * size,
    })
}

fn skipped(name: &str) -> bool {
    ["loop", "ram", "zram"].iter().any(|p| name.starts_with(p))
}

pub(crate) fn parse_stats(diskstats: &str) -> Vec<(String, u64, u64)> {
    diskstats
        .lines()
        .filter_map(|l| {
            let w: Vec<&str> = l.split_whitespace().collect();
            let n = |i: usize| w.get(i)?.parse::<u64>().ok();
            Some((w.get(2)?.to_string(), n(5)? * SECTOR, n(9)? * SECTOR))
        })
        .collect()
}

/// mounts escapes space, tab, newline and backslash as octal.
fn unescape(field: &str) -> String {
    let bytes = field.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'\\'
            && i + 3 < bytes.len()
            && bytes[i + 1..i + 4]
                .iter()
                .all(|b| (b'0'..=b'7').contains(b))
        {
            out.push(u8::from_str_radix(&field[i + 1..i + 4], 8).unwrap_or(b'?'));
            i += 4;
        } else {
            out.push(bytes[i]);
            i += 1;
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// File systems on block devices, once each: pseudo and network file systems (whose statvfs can
/// hang) have no /dev path, and read-only images (snaps) are left out.
pub(crate) fn parse_mounts(mounts: &str) -> Vec<(String, String, String)> {
    let mut seen: Vec<(String, String, String)> = Vec::new();
    for l in mounts.lines() {
        let mut w = l.split_whitespace();
        let (Some(device), Some(path), Some(fstype)) = (w.next(), w.next(), w.next()) else {
            continue;
        };
        if !device.starts_with("/dev/")
            || fstype == "squashfs"
            || seen.iter().any(|(d, _, _)| d == device)
        {
            continue;
        }
        seen.push((device.to_owned(), unescape(path), fstype.to_owned()));
    }
    seen
}

impl Sampler for Disks {
    fn probe(root: &Root) -> Availability {
        root.read("/proc/diskstats").is_some().into()
    }

    fn sample(root: &Root, prev: Option<&Self>, at: Instant) -> Option<Self> {
        let seconds = prev.map_or(0.0, |p| at.saturating_duration_since(p.at).as_secs_f64());
        let devices = parse_stats(&root.read("/proc/diskstats")?)
            .into_iter()
            .filter(|(name, _, _)| {
                !skipped(name)
                    && !root
                        .path(format!("/sys/class/block/{name}/partition"))
                        .exists()
            })
            .map(|(name, read, written)| {
                let before = prev.and_then(|p| p.devices.iter().find(|d| d.name == name));
                Device {
                    read_rate: rate(read, before.map(|d| d.read), seconds),
                    write_rate: rate(written, before.map(|d| d.written), seconds),
                    name,
                    read,
                    written,
                }
            })
            .collect();
        let mounts = parse_mounts(&root.read("/proc/self/mounts").unwrap_or_default())
            .into_iter()
            .filter_map(|(device, path, fstype)| {
                Some(Mount {
                    space: space(root.path(&path))?,
                    device,
                    path,
                    fstype,
                })
            })
            .collect();
        Some(Disks {
            at,
            devices,
            mounts,
        })
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;
    use crate::fixture::Tree;

    const STATS: &str = "   1       0 ram0 0 0 0 0 0 0 0 0 0 0 0 0 0 0 0 0 0
   7       0 loop0 10 0 20 0 0 0 0 0 0 0 0 0 0 0 0 0 0
 259       0 nvme0n1 100 0 2000 10 50 0 4000 5 0 0 0 0 0 0 0 0 0
 259       1 nvme0n1p1 100 0 2000 10 50 0 4000 5 0 0 0 0 0 0 0 0 0
   8       0 sda 1 0 8 1 1 0 8 1 0 0 0
";

    #[test]
    fn whole_disks_with_rates() {
        let tree = Tree::new();
        tree.file("/proc/diskstats", STATS)
            .file("/sys/class/block/nvme0n1p1/partition", "1\n");
        tree.dir("/mnt");
        tree.file(
            "/proc/self/mounts",
            "proc /proc proc rw 0 0\n/dev/nvme0n1p1 /mnt ext4 rw 0 0\n",
        );
        let root = tree.root();
        let at = Instant::now();
        let first = Disks::sample(&root, None, at).unwrap();
        let names: Vec<&str> = first.devices.iter().map(|d| d.name.as_str()).collect();
        assert_eq!(names, ["nvme0n1", "sda"]);
        assert_eq!(
            (first.devices[0].read, first.devices[0].written),
            (2000 * 512, 4000 * 512)
        );
        assert_eq!(first.devices[0].read_rate, None);
        assert_eq!(first.mounts.len(), 1);
        assert_eq!(first.mounts[0].path, "/mnt");
        assert!(
            first.mounts[0].space.total > 0,
            "statvfs of the fixture's own file system"
        );

        tree.file(
            "/proc/diskstats",
            &STATS.replace(
                "nvme0n1 100 0 2000 10 50 0 4000",
                "nvme0n1 100 0 2400 10 50 0 4000",
            ),
        );
        let next = Disks::sample(&root, Some(&first), at + Duration::from_secs(2)).unwrap();
        assert_eq!(next.devices[0].read_rate, Some(400.0 * 512.0 / 2.0));
        assert_eq!(next.devices[0].write_rate, Some(0.0));
    }

    #[test]
    fn mounts_once_each_without_pseudo_file_systems() {
        let mounts = "sysfs /sys sysfs rw 0 0
tmpfs /run tmpfs rw 0 0
/dev/sda2 / ext4 rw 0 0
/dev/sda2 /var/bind ext4 rw 0 0
/dev/loop3 /snap/core/1 squashfs ro 0 0
server:/export /net nfs4 rw 0 0
/dev/sdb1 /media/My\\040Disk vfat rw 0 0
";
        let found = parse_mounts(mounts);
        let paths: Vec<&str> = found.iter().map(|(_, p, _)| p.as_str()).collect();
        assert_eq!(paths, ["/", "/media/My Disk"]);
    }

    #[test]
    fn statvfs() {
        let space = space("/").unwrap();
        assert!(space.total >= space.used && space.total > 0);
        assert!(super::space("/no/such/place").is_none());
    }
}
