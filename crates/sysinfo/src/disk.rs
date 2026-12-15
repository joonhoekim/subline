//! Disk traffic from /proc/diskstats and the space of mounted file systems.

use std::{ffi::CString, os::unix::ffi::OsStrExt, path::Path, time::Instant};

use crate::{Availability, Root, Sampler, rate};

/// diskstats counts 512-byte sectors whatever the device's own sector size.
const SECTOR: u64 = 512;

#[derive(Debug, Clone, PartialEq)]
pub struct Disks {
    pub at: Instant,
    pub devices: Vec<Device>,
    /// The file systems on this machine's disks, one for each, the root first and then by path.
    /// A boot partition is there only while it is nearly full.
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
    /// The source as /proc/self/mounts names it; a ZFS pool's name.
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

/// From this share on a file system is nearly full.
const NEARLY_FULL: f64 = 0.9;

impl Space {
    /// Used, 0..1, of what an ordinary user can fill: 1 with nothing left to write, though blocks
    /// are kept for the system.
    pub fn share(&self) -> f64 {
        self.used as f64 / (self.used + self.available).max(1) as f64
    }

    pub fn nearly_full(&self) -> bool {
        self.share() >= NEARLY_FULL
    }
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

/// Where a boot loader's partitions are mounted.
const BOOT: [&str; 4] = ["/boot", "/boot/efi", "/boot/firmware", "/efi"];

/// File systems that are read-only images by nature.
const IMAGES: [&str; 5] = ["squashfs", "erofs", "iso9660", "cramfs", "romfs"];

/// A file system to show, before its space is asked for.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Source {
    device: String,
    /// The shortest of the paths it is mounted at.
    path: String,
    fstype: String,
    /// Every path whose space adds up to its own: a ZFS pool's datasets, else `path` alone.
    parts: Vec<String>,
}

/// What /proc/self/mounts shows of one path.
struct Line<'a> {
    source: &'a str,
    path: String,
    fstype: &'a str,
    read_only: bool,
    /// Mounted on demand, and let go when nobody asks.
    automount: bool,
}

/// The file systems on disks, once each, the root first and then by path. Pseudo and network file
/// systems (whose statvfs can hang) have no /dev path and are left out, as are read-only images.
pub(crate) fn parse_mounts(mounts: &str) -> Vec<Source> {
    let mut lines: Vec<Line> = Vec::new();
    for l in mounts.lines() {
        let mut w = l.split_whitespace();
        let (Some(source), Some(path), Some(fstype)) = (w.next(), w.next(), w.next()) else {
            continue;
        };
        let path = unescape(path);
        let mut automount = fstype == "autofs";
        // The last mounted at a path hides the others.
        lines.retain(|l| {
            automount |= l.path == path && l.automount;
            l.path != path
        });
        lines.push(Line {
            source,
            path,
            fstype,
            read_only: w.next().is_some_and(|o| o.split(',').any(|o| o == "ro")),
            automount,
        });
    }
    let mut found: Vec<Source> = Vec::new();
    let mut datasets: Vec<&str> = Vec::new();
    for l in &lines {
        let zfs = l.fstype == "zfs";
        let image = IMAGES.contains(&l.fstype) || l.read_only && l.source.starts_with("/dev/loop");
        // Asking a boot partition for its space would keep its automount from ever letting go.
        let held = l.automount && BOOT.contains(&l.path.as_str());
        if !(zfs || l.source.starts_with("/dev/")) || image || held {
            continue;
        }
        let device = if zfs {
            if l.source.contains('@') || datasets.contains(&l.source) {
                continue;
            }
            datasets.push(l.source);
            l.source.split('/').next().unwrap_or(l.source)
        } else {
            l.source
        };
        match found.iter_mut().find(|f| f.device == device) {
            Some(f) => {
                if l.path.len() < f.path.len() {
                    f.path.clone_from(&l.path);
                }
                if zfs {
                    f.parts.push(l.path.clone());
                } else {
                    f.parts = vec![f.path.clone()];
                }
            }
            None => found.push(Source {
                device: unescape(device),
                path: l.path.clone(),
                fstype: l.fstype.to_owned(),
                parts: vec![l.path.clone()],
            }),
        }
    }
    found.sort_by(|a, b| (a.path != "/", &a.path).cmp(&(b.path != "/", &b.path)));
    found
}

impl Source {
    /// Its space with `ask` for one path's; a pool's datasets each tell their own use and the same
    /// room left.
    fn space(&self, ask: impl Fn(&str) -> Option<Space>) -> Option<Space> {
        let parts: Vec<Space> = self.parts.iter().filter_map(|p| ask(p)).collect();
        let used = parts.iter().map(|s| s.used).sum();
        let free = parts.iter().map(|s| s.total.saturating_sub(s.used)).max()?;
        Some(Space {
            total: used + free,
            used,
            available: parts.iter().map(|s| s.available).max()?,
        })
        .filter(|s| s.total > 0)
    }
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
            .filter_map(|source| {
                Some(Mount {
                    space: source.space(|path| space(root.path(path)))?,
                    device: source.device,
                    path: source.path,
                    fstype: source.fstype,
                })
            })
            .filter(|m| !BOOT.contains(&m.path.as_str()) || m.space.nearly_full())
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

    fn paths(mounts: &str) -> Vec<String> {
        parse_mounts(mounts).into_iter().map(|f| f.path).collect()
    }

    #[test]
    fn mounts_once_each_without_pseudo_file_systems() {
        let mounts = "sysfs /sys sysfs rw 0 0
tmpfs /run tmpfs rw 0 0
/dev/sdb1 /run/media/jh/My\\040Disk vfat rw 0 0
/dev/sda2 /nix/store ext4 ro 0 0
/dev/sda2 / ext4 rw 0 0
/dev/sda2 /var/bind ext4 rw 0 0
/dev/loop3 /snap/core/1 squashfs ro 0 0
/dev/loop4 /var/lib/waydroid/rootfs ext4 ro,relatime 0 0
/dev/loop5 /data/image ext4 rw 0 0
/dev/sr0 /media/cd iso9660 ro 0 0
server:/export /net nfs4 rw 0 0
jh@host: /home/jh/far fuse.sshfs rw 0 0
/dev/sdc1:/dev/sdd1 /data bcachefs rw 0 0
/dev/sde1 /home ext4 rw 0 0
";
        assert_eq!(
            paths(mounts),
            [
                "/",
                "/data",
                "/data/image",
                "/home",
                "/run/media/jh/My Disk"
            ]
        );
    }

    #[test]
    fn btrfs_subvolumes_are_one_by_the_shortest_path() {
        let mounts = "/dev/sda2 /home btrfs rw,subvol=/home 0 0
/dev/sda2 /var/log btrfs rw,subvol=/log 0 0
/dev/sda2 / btrfs rw,subvol=/root 0 0
";
        let found = parse_mounts(mounts);
        assert_eq!(found.len(), 1);
        assert_eq!((found[0].path.as_str(), found[0].parts.len()), ("/", 1));
    }

    #[test]
    fn a_zfs_pool_is_one_with_its_datasets_added_up() {
        let mounts = "rpool/root / zfs rw 0 0
rpool/home /home zfs rw 0 0
rpool/home /srv/bind zfs rw 0 0
rpool/home@monday /home/.zfs/snapshot/monday zfs ro 0 0
tank /tank zfs rw 0 0
";
        let found = parse_mounts(mounts);
        assert_eq!(paths(mounts), ["/", "/tank"]);
        assert_eq!(
            (found[0].device.as_str(), found[0].parts.len()),
            ("rpool", 2)
        );
        let space = found[0]
            .space(|path| {
                let used = if path == "/" { 20 } else { 400 };
                Some(Space {
                    total: used + 80,
                    used,
                    available: 80,
                })
            })
            .unwrap();
        assert_eq!((space.total, space.used, space.available), (500, 420, 80));
    }

    #[test]
    fn the_last_mounted_at_a_path_is_the_one_in_sight() {
        assert_eq!(
            paths("/dev/sda1 /mnt ext4 rw 0 0\n/dev/sdb1 /mnt ext4 rw 0 0\n").len(),
            1
        );
        assert!(paths("/dev/sda1 /mnt ext4 rw 0 0\ntmpfs /mnt tmpfs rw 0 0\n").is_empty());
        let auto = |path| {
            paths(&format!(
                "systemd-1 {path} autofs rw 0 0\n/dev/sda1 {path} vfat rw 0 0\n"
            ))
        };
        assert_eq!(auto("/data"), ["/data"]);
        assert!(auto("/efi").is_empty(), "its automount may let go");
    }

    #[test]
    fn a_boot_partition_waits_until_it_is_nearly_full() {
        let tree = Tree::new();
        tree.file("/proc/diskstats", "")
            .file("/proc/self/mounts", "/dev/sda1 /boot vfat rw 0 0\n")
            .dir("/boot");
        let shown = Disks::sample(&tree.root(), None, Instant::now())
            .unwrap()
            .mounts;
        let full = space(tree.root().path("/boot")).unwrap().nearly_full();
        assert_eq!(shown.len(), full as usize);
        let space = |used| Space {
            total: 100,
            used,
            available: 100 - used,
        };
        assert!(!space(89).nearly_full() && space(90).nearly_full());
        let reserved = Space {
            total: 100,
            used: 95,
            available: 0,
        };
        assert_eq!(reserved.share(), 1.0);
    }

    #[test]
    fn statvfs() {
        let space = space("/").unwrap();
        assert!(space.total >= space.used && space.total > 0);
        assert!(super::space("/no/such/place").is_none());
    }
}
