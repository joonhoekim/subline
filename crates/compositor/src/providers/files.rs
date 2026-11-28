//! Recent files: screenshots, screen recordings and downloads, read on a thread of their own
//! while the files tab is in sight: listed once, then again as inotify tells the directories
//! changed. Thumbnails are found in the freedesktop cache or made from the picture here.

use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    sync::{Arc, mpsc},
    time::{Duration, Instant},
};

use notify::{EventKind, RecursiveMode, Watcher};
use smithay::reexports::calloop::channel;
use subline_desktop::picture;

use super::Update;

/// Changes that come close together are read once.
const SETTLE: Duration = Duration::from_millis(150);
/// How far back a file is recent.
const RECENT_S: i64 = 7 * 24 * 3600;
/// How many are listed.
pub const MOST: usize = 24;
/// What thumbnails are made at, on their longer side: a row's picture at the largest scale.
const THUMB_PX: u32 = 96;
/// Pictures past these are not decoded for a thumbnail: their icon stands for them.
const THUMB_MAX_BYTES: u64 = 20 * 1024 * 1024;
const THUMB_MAX_PX: u32 = 8192;
/// What a file still being written is named with.
const PARTIAL: [&str; 3] = ["part", "crdownload", "download"];

/// Where a recent file came from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Source {
    Screenshot,
    Screencast,
    Download,
}

impl Source {
    pub const ALL: [Source; 3] = [Source::Screenshot, Source::Screencast, Source::Download];

    pub fn name(self) -> &'static str {
        match self {
            Source::Screenshot => "screenshot",
            Source::Screencast => "screencast",
            Source::Download => "download",
        }
    }

    pub fn dir(self) -> PathBuf {
        match self {
            Source::Screenshot => crate::screenshot::screenshot_dir(),
            Source::Screencast => crate::screencast::screencast_dir(),
            Source::Download => crate::desktop::user_dir("DOWNLOAD", "Downloads"),
        }
    }
}

/// Premultiplied B, G, R, A, `w` by `h`.
#[derive(Debug, PartialEq, Eq)]
pub struct Thumb {
    pub pixels: Vec<u8>,
    pub w: u32,
    pub h: u32,
}

#[derive(Debug, Clone, PartialEq)]
pub struct RecentFile {
    pub path: PathBuf,
    pub name: String,
    pub source: Source,
    /// Seconds since the epoch.
    pub mtime: i64,
    pub size: u64,
    pub mime: &'static str,
    pub thumb: Option<Arc<Thumb>>,
}

/// What the files tab shows, newest first.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Recent {
    pub files: Vec<RecentFile>,
}

pub enum Message {
    /// Whether the tab is in sight.
    Want(bool),
    Changed,
    /// Left out of the list from now on, as it was when it was hidden.
    Hide(PathBuf, i64),
}

/// The type a file's name tells, and whether a thumbnail can be made of it here.
#[rustfmt::skip]
const MIMES: [(&str, &str, bool); 38] = [
    ("png", "image/png", true),
    ("jpg", "image/jpeg", true),
    ("jpeg", "image/jpeg", true),
    ("webp", "image/webp", true),
    ("gif", "image/gif", false),
    ("svg", "image/svg+xml", false),
    ("bmp", "image/bmp", false),
    ("tif", "image/tiff", false),
    ("tiff", "image/tiff", false),
    ("heic", "image/heif", false),
    ("avif", "image/avif", false),
    ("mp4", "video/mp4", false),
    ("webm", "video/webm", false),
    ("mkv", "video/x-matroska", false),
    ("mov", "video/quicktime", false),
    ("avi", "video/x-msvideo", false),
    ("mp3", "audio/mpeg", false),
    ("ogg", "audio/ogg", false),
    ("opus", "audio/ogg", false),
    ("flac", "audio/flac", false),
    ("wav", "audio/x-wav", false),
    ("m4a", "audio/mp4", false),
    ("pdf", "application/pdf", false),
    ("zip", "application/zip", false),
    ("gz", "application/gzip", false),
    ("xz", "application/x-xz", false),
    ("zst", "application/zstd", false),
    ("tar", "application/x-tar", false),
    ("7z", "application/x-7z-compressed", false),
    ("deb", "application/vnd.debian.binary-package", false),
    ("iso", "application/x-cd-image", false),
    ("txt", "text/plain", false),
    ("md", "text/markdown", false),
    ("csv", "text/csv", false),
    ("html", "text/html", false),
    ("json", "application/json", false),
    ("odt", "application/vnd.oasis.opendocument.text", false),
    ("docx", "application/vnd.openxmlformats-officedocument.wordprocessingml.document", false),
];

fn extension(name: &str) -> Option<String> {
    let (stem, ext) = name.rsplit_once('.')?;
    (!stem.is_empty()).then(|| ext.to_ascii_lowercase())
}

/// The type of a file named `name`; what is not known is bytes.
pub fn mime_of(name: &str) -> &'static str {
    extension(name)
        .and_then(|e| MIMES.iter().find(|(x, ..)| *x == e))
        .map_or("application/octet-stream", |(_, m, _)| m)
}

fn decodable(name: &str) -> bool {
    extension(name).is_some_and(|e| MIMES.iter().any(|(x, _, d)| *x == e && *d))
}

/// Hidden, still being written or empty: not listed.
fn listed(name: &str, size: u64) -> bool {
    !name.starts_with('.')
        && size > 0
        && extension(name).is_none_or(|e| !PARTIAL.contains(&e.as_str()))
}

pub fn start(out: channel::Sender<Update>) -> mpsc::Sender<Message> {
    let (tx, rx) = mpsc::channel();
    let me = tx.clone();
    std::thread::Builder::new()
        .name("files".into())
        .spawn(move || run(&rx, &me, &out))
        .expect("files thread");
    tx
}

/// Each source's directory there is, watched without what is below it.
fn watch(dirs: &[PathBuf], me: &mpsc::Sender<Message>) -> Option<notify::RecommendedWatcher> {
    let me = me.clone();
    let mut watcher = notify::recommended_watcher(move |event: notify::Result<notify::Event>| {
        if event.is_ok_and(|e| !matches!(e.kind, EventKind::Access(_))) {
            let _ = me.send(Message::Changed);
        }
    })
    .inspect_err(|err| tracing::debug!(%err, "files watch"))
    .ok()?;
    for dir in dirs {
        if let Err(err) = watcher.watch(dir, RecursiveMode::NonRecursive) {
            tracing::debug!(%err, dir = %dir.display(), "files watch");
        }
    }
    Some(watcher)
}

/// A file found in a source's directory, before its thumbnail.
struct Found {
    path: PathBuf,
    name: String,
    source: Source,
    mtime: i64,
    size: u64,
}

/// The files of the last week in `dirs` (each with its source), newest first, `MOST` at most;
/// those in `hidden` left out.
fn scan(dirs: &[(Source, PathBuf)], now: i64, hidden: &[(PathBuf, i64)]) -> Vec<Found> {
    let mut found: Vec<Found> = Vec::new();
    for (source, dir) in dirs {
        let Ok(entries) = std::fs::read_dir(dir) else {
            continue;
        };
        for entry in entries.flatten() {
            let Ok(meta) = entry.metadata() else { continue };
            let name = entry.file_name().to_string_lossy().into_owned();
            if !meta.is_file() || !listed(&name, meta.len()) {
                continue;
            }
            let mtime = meta
                .modified()
                .ok()
                .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                .map_or(0, |d| d.as_secs() as i64);
            let path = entry.path();
            if now - mtime > RECENT_S || hidden.iter().any(|(p, t)| *p == path && *t == mtime) {
                continue;
            }
            // The same directory twice (Downloads as the pictures' too) lists a file once.
            if found.iter().any(|f| f.path == path) {
                continue;
            }
            found.push(Found {
                path,
                name,
                source: *source,
                mtime,
                size: meta.len(),
            });
        }
    }
    found.sort_by(|a, b| b.mtime.cmp(&a.mtime).then_with(|| a.name.cmp(&b.name)));
    found.truncate(MOST);
    found
}

fn cache_home() -> PathBuf {
    std::env::var_os("XDG_CACHE_HOME")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .unwrap_or_else(|| {
            std::env::var_os("HOME")
                .map(PathBuf::from)
                .unwrap_or_default()
                .join(".cache")
        })
}

/// The cache's thumbnail, else one made from a picture small enough to read.
fn thumbnail(cache: &Path, f: &Found) -> Option<Thumb> {
    let made = picture::cached_thumbnail(cache, &f.path, f.mtime, THUMB_PX).or_else(|| {
        let small = decodable(&f.name)
            && f.size <= THUMB_MAX_BYTES
            && picture::dimensions(&f.path).is_some_and(|(w, h)| w.max(h) <= THUMB_MAX_PX);
        small
            .then(|| picture::open_file(&f.path, THUMB_PX))
            .flatten()
    });
    made.map(|(pixels, w, h)| Thumb { pixels, w, h })
}

/// What the thread keeps between looks.
#[derive(Default)]
struct Reader {
    watcher: Option<notify::RecommendedWatcher>,
    watched: Vec<PathBuf>,
    hidden: Vec<(PathBuf, i64)>,
    thumbs: HashMap<(PathBuf, i64), Option<Arc<Thumb>>>,
    sent: Recent,
}

impl Reader {
    /// The directories listed anew, those made since watched, and the list sent if it changed;
    /// false once nobody hears it.
    fn look(
        &mut self,
        cache: &Path,
        me: &mpsc::Sender<Message>,
        out: &channel::Sender<Update>,
    ) -> bool {
        let dirs: Vec<(Source, PathBuf)> = Source::ALL.iter().map(|s| (*s, s.dir())).collect();
        let there: Vec<PathBuf> = dirs
            .iter()
            .map(|(_, d)| d.clone())
            .filter(|d| d.is_dir())
            .collect();
        if self.watcher.is_none() || there != self.watched {
            self.watcher = watch(&there, me);
            self.watched = there;
        }
        let found = scan(&dirs, crate::time::epoch(), &self.hidden);
        self.thumbs
            .retain(|(p, t), _| found.iter().any(|f| f.path == *p && f.mtime == *t));
        let files = found
            .into_iter()
            .map(|f| {
                let thumb = self
                    .thumbs
                    .entry((f.path.clone(), f.mtime))
                    .or_insert_with(|| thumbnail(cache, &f).map(Arc::new))
                    .clone();
                RecentFile {
                    mime: mime_of(&f.name),
                    path: f.path,
                    name: f.name,
                    source: f.source,
                    mtime: f.mtime,
                    size: f.size,
                    thumb,
                }
            })
            .collect();
        let recent = Recent { files };
        if recent == self.sent {
            return true;
        }
        self.sent = recent.clone();
        out.send(Update::Files(Arc::new(recent))).is_ok()
    }
}

/// Changes are read `SETTLE` after the first of them, however many follow (a file being
/// written changes all the time); the tab coming into sight is read at once, and going out of
/// sight lets go of the watch at once.
fn run(rx: &mpsc::Receiver<Message>, me: &mpsc::Sender<Message>, out: &channel::Sender<Update>) {
    let cache = cache_home();
    let mut reader = Reader::default();
    let mut want = false;
    let mut due: Option<Instant> = None;
    loop {
        let now = Instant::now();
        if let Some(at) = due
            && at <= now
        {
            due = None;
            if !reader.look(&cache, me, out) {
                break;
            }
            continue;
        }
        let message = match due {
            Some(at) => match rx.recv_timeout(at - now) {
                Ok(m) => m,
                Err(mpsc::RecvTimeoutError::Timeout) => continue,
                Err(mpsc::RecvTimeoutError::Disconnected) => break,
            },
            None => match rx.recv() {
                Ok(m) => m,
                Err(_) => break,
            },
        };
        match message {
            Message::Want(true) if !want => {
                want = true;
                due = Some(now);
            }
            Message::Want(true) => {}
            Message::Want(false) => {
                want = false;
                due = None;
                (reader.watcher, reader.watched) = (None, Vec::new());
            }
            Message::Changed if want => {
                due.get_or_insert(now + SETTLE);
            }
            Message::Changed => {}
            Message::Hide(path, mtime) => {
                reader.hidden.push((path, mtime));
                if want {
                    due.get_or_insert(now + SETTLE);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_tell_the_type_and_what_is_left_out() {
        assert_eq!(mime_of("Shot.PNG"), "image/png");
        assert_eq!(mime_of("clip.webm"), "video/webm");
        assert_eq!(mime_of("README"), "application/octet-stream");
        assert_eq!(mime_of(".png"), "application/octet-stream", "a hidden name");
        assert!(decodable("a.jpeg") && !decodable("a.gif"));
        assert!(listed("report.pdf", 10));
        assert!(!listed(".hidden", 10));
        assert!(!listed("big.iso.part", 10));
        assert!(!listed("x.crdownload", 10));
        assert!(!listed("Unconfirmed.download", 10));
        assert!(!listed("Empty.zip", 0), "Firefox's placeholder");
        assert!(MIMES.iter().all(|(e, ..)| *e == e.to_ascii_lowercase()));
    }

    #[test]
    fn the_last_week_newest_first() {
        let dir = std::env::temp_dir().join(format!("subline-files-{}", std::process::id()));
        let (shots, downloads) = (dir.join("Screenshots"), dir.join("Downloads"));
        std::fs::create_dir_all(&shots).unwrap();
        std::fs::create_dir_all(&downloads).unwrap();
        let now = 1_800_000_000;
        let put = |path: &Path, age: i64| {
            std::fs::write(path, b"x").unwrap();
            let at = std::time::UNIX_EPOCH + Duration::from_secs((now - age) as u64);
            std::fs::File::options()
                .write(true)
                .open(path)
                .unwrap()
                .set_modified(at)
                .unwrap();
        };
        put(&shots.join("a.png"), 60);
        put(&downloads.join("b.pdf"), 30);
        put(&downloads.join("old.zip"), RECENT_S + 1);
        put(&downloads.join("c.part"), 10);
        let dirs = [
            (Source::Screenshot, shots.clone()),
            (Source::Download, downloads.clone()),
            (Source::Screencast, dir.join("none")),
        ];
        let names = |found: Vec<Found>| {
            found
                .into_iter()
                .map(|f| (f.name, f.source))
                .collect::<Vec<_>>()
        };
        assert_eq!(
            names(scan(&dirs, now, &[])),
            [
                ("b.pdf".into(), Source::Download),
                ("a.png".into(), Source::Screenshot)
            ]
        );
        let hidden = [(downloads.join("b.pdf"), now - 30)];
        assert_eq!(names(scan(&dirs, now, &hidden)).len(), 1);
        let _ = std::fs::remove_dir_all(dir);
    }
}
