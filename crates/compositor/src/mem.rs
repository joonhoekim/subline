//! Where the compositor's memory is, as `subline msg mem` tells it: the shell's pictures counted
//! as they are made and dropped, its caches walked and `/proc/self` read when asked.

use std::{collections::BTreeMap, fs, sync::Mutex};

use subline_ipc::{MemRow, MemStatus, ProcessMem};

use crate::state::Subline;

/// By kind and whether the GPU holds it.
static PICTURES: Mutex<BTreeMap<(&'static str, bool), Tally>> = Mutex::new(BTreeMap::new());

/// How many pictures there are, and their bytes.
#[derive(Default)]
struct Tally {
    count: u64,
    bytes: u64,
}

/// One picture of `kind` counted while it is alive.
pub struct Counted {
    kind: &'static str,
    gpu: bool,
    bytes: u64,
}

impl Counted {
    pub fn new(kind: &'static str, gpu: bool, bytes: u64) -> Self {
        let mut pictures = PICTURES.lock().unwrap_or_else(|e| e.into_inner());
        let entry = pictures.entry((kind, gpu)).or_default();
        entry.count += 1;
        entry.bytes += bytes;
        Self { kind, gpu, bytes }
    }
}

impl Drop for Counted {
    fn drop(&mut self) {
        let mut pictures = PICTURES.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(entry) = pictures.get_mut(&(self.kind, self.gpu)) {
            entry.count -= 1;
            entry.bytes -= self.bytes;
        }
    }
}

fn pictures() -> Vec<MemRow> {
    let pictures = PICTURES.lock().unwrap_or_else(|e| e.into_inner());
    pictures
        .iter()
        .filter(|(_, n)| n.count > 0)
        .map(|(&(kind, gpu), n)| MemRow {
            name: kind.to_owned(),
            count: n.count,
            bytes: n.bytes,
            gpu,
        })
        .collect()
}

impl Subline {
    pub fn mem_status(&self) -> MemStatus {
        let mut caches = self.paint.memory();
        caches.push(self.icons.memory());
        MemStatus {
            process: process(),
            pictures: pictures(),
            caches,
        }
    }
}

fn process() -> ProcessMem {
    let mut mem = ProcessMem::default();
    for line in fs::read_to_string("/proc/self/status")
        .unwrap_or_default()
        .lines()
    {
        let Some((name, value)) = line.split_once(':') else {
            continue;
        };
        let kb = || {
            value
                .trim()
                .trim_end_matches("kB")
                .trim()
                .parse()
                .unwrap_or(0)
        };
        match name {
            "VmRSS" => mem.rss_kb = kb(),
            "RssAnon" => mem.anon_kb = kb(),
            "RssFile" => mem.file_kb = kb(),
            "RssShmem" => mem.shmem_kb = kb(),
            "VmHWM" => mem.peak_kb = kb(),
            _ => {}
        }
    }
    smaps(
        &fs::read_to_string("/proc/self/smaps").unwrap_or_default(),
        &mut mem,
    );
    (mem.gpu_total_kb, mem.gpu_resident_kb) = gpu();
    mem
}

fn smaps(smaps: &str, mem: &mut ProcessMem) {
    let mut path = "";
    let mut fonts = std::collections::BTreeSet::new();
    for line in smaps.lines() {
        let mut fields = line.split_whitespace();
        let Some(first) = fields.next() else { continue };
        if first.ends_with(':') {
            if first == "Rss:" {
                let kb: u64 = fields.next().and_then(|v| v.parse().ok()).unwrap_or(0);
                if path == "[heap]" {
                    mem.heap_kb += kb;
                } else if font_file(path) {
                    mem.fonts_kb += kb;
                }
            }
            continue;
        }
        // A mapping's header: range, perms, offset, device, inode, then the path if any.
        path = line
            .splitn(6, char::is_whitespace)
            .nth(5)
            .map(str::trim)
            .unwrap_or("");
        if font_file(path) {
            fonts.insert(path.to_owned());
        }
    }
    mem.font_files = fonts.len() as u64;
}

fn font_file(path: &str) -> bool {
    let lower = path.to_ascii_lowercase();
    [".ttf", ".otf", ".ttc", ".otc"]
        .iter()
        .any(|ext| lower.ends_with(ext))
}

/// Summed over the DRM clients the process has open, each once however many descriptors it has.
fn gpu() -> (Option<u64>, Option<u64>) {
    let mut clients = BTreeMap::new();
    for entry in fs::read_dir("/proc/self/fd")
        .into_iter()
        .flatten()
        .flatten()
    {
        let is_drm = fs::read_link(entry.path()).is_ok_and(|target| target.starts_with("/dev/dri"));
        if !is_drm {
            continue;
        }
        let Ok(info) = fs::read_to_string(format!(
            "/proc/self/fdinfo/{}",
            entry.file_name().to_string_lossy()
        )) else {
            continue;
        };
        let (mut id, mut total, mut resident) = (None, None, None);
        for line in info.lines() {
            let Some((name, value)) = line.split_once(':') else {
                continue;
            };
            let add = |sum: &mut Option<u64>| *sum = Some(sum.unwrap_or(0) + kib(value));
            if name == "drm-client-id" {
                id = Some(value.trim().to_owned());
            } else if name.starts_with("drm-total-") {
                add(&mut total);
            } else if name.starts_with("drm-resident-") {
                add(&mut resident);
            }
        }
        if let Some(id) = id {
            clients.insert(id, DrmSizes { total, resident });
        }
    }
    let sum =
        |each: fn(&DrmSizes) -> Option<u64>| clients.values().filter_map(each).reduce(|a, b| a + b);
    (sum(|c| c.total), sum(|c| c.resident))
}

/// What one DRM client holds, in KiB.
struct DrmSizes {
    total: Option<u64>,
    resident: Option<u64>,
}

/// An fdinfo size: bytes, or with a unit.
fn kib(value: &str) -> u64 {
    let mut parts = value.split_whitespace();
    let n: u64 = parts.next().and_then(|n| n.parse().ok()).unwrap_or(0);
    match parts.next() {
        Some("KiB") => n,
        Some("MiB") => n << 10,
        Some("GiB") => n << 20,
        _ => n >> 10,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn smaps_heap_and_fonts() {
        let smaps = "\
55d0-55e0 rw-p 00000000 00:00 0                          [heap]
Size:               1024 kB
Rss:                 800 kB
7f00-7f10 r--p 00000000 103:02 1234                      /usr/share/fonts/a b.ttc
Rss:                 300 kB
7f10-7f20 r--p 00001000 103:02 1234                      /usr/share/fonts/a b.ttc
Rss:                  20 kB
7f20-7f30 r--p 00000000 103:02 99                        /usr/lib/libc.so.6
Rss:                 500 kB
7f30-7f40 rw-p 00000000 00:00 0
Rss:                 100 kB
";
        let mut mem = ProcessMem::default();
        super::smaps(smaps, &mut mem);
        assert_eq!((mem.heap_kb, mem.fonts_kb, mem.font_files), (800, 320, 1));
    }

    #[test]
    fn fdinfo_sizes() {
        assert_eq!(kib("\t2048 KiB"), 2048);
        assert_eq!(kib(" 3 MiB"), 3072);
        assert_eq!(kib(" 4096"), 4);
    }

    #[test]
    fn counted_pictures_come_and_go() {
        let before = pictures()
            .iter()
            .find(|r| r.name == "test")
            .map_or(0, |r| r.count);
        let a = Counted::new("test", false, 400);
        assert_eq!(
            pictures()
                .iter()
                .find(|r| r.name == "test")
                .map(|r| (r.count, r.bytes)),
            Some((before + 1, 400))
        );
        drop(a);
        assert!(pictures().iter().all(|r| r.name != "test"));
    }
}
