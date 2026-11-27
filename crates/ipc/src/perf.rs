use std::path::PathBuf;

use serde::{Deserialize, Serialize};

/// Frame timing: recording costs nothing until `on`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum PerfCommand {
    On,
    Off,
    Status,
    Reset,
    /// Writes the kept frames as JSON lines.
    Dump {
        path: PathBuf,
    },
    Overlay(bool),
}

/// The record of scrolls going on at a touchpad's edge (`touchpad.edge_continue`): keeping costs
/// nothing until `on`, which starts anew.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum PadLogCommand {
    On,
    Off,
    Status,
    /// Writes the kept events as JSON lines: the fingers' every frame, the fingers' own scroll,
    /// each rest judged, each scroll sent on, what ended it and how the app heard the stop.
    Dump {
        path: PathBuf,
    },
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PadLogStatus {
    pub on: bool,
    /// Events kept for `dump` (at most the last 60000).
    pub kept: usize,
    /// The scrolls that went on since `on` (at most the last 50).
    pub trials: Vec<PadTrial>,
}

/// One scroll that went on at a touchpad's edge. Speeds are logical pixels a second.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PadTrial {
    /// When it began, on the clock input events carry.
    pub at_ms: u64,
    /// From the finger nearest the edge to it as they rested.
    pub to_edge_mm: f64,
    /// The speed it went on at.
    pub speed: f64,
    pub ran_ms: u64,
    pub sent_px: f64,
    /// What ended it (lifted, moved, more-fingers, libinput-stop, taken); none while it goes.
    pub end: Option<String>,
    /// How far a finger was from where it rested when it ended.
    pub moved_mm: f64,
    /// How long after its last scroll the app heard the stop, and how far the app was scrolled
    /// in the 200 ms before the stop: what an app would throw the content on by.
    pub stop_after_ms: Option<u64>,
    pub late_px: f64,
}

/// A summary of the frames kept since the last reset (at most the last 2000).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PerfStatus {
    pub on: bool,
    pub overlay: bool,
    /// Frames recorded since the reset; `kept` of them are summarised.
    pub frames: u64,
    pub kept: usize,
    pub refresh_us: u64,
    /// Presentation gaps up to 8.4 ms, 16.7 ms, 33.4 ms and longer; gaps after idle are left out.
    pub gaps: [u64; 4],
    pub build: Spread,
    pub render: Option<Spread>,
    pub parts: Vec<PartStat>,
    /// Frames whose work (build, render, submit) took longer than one refresh interval.
    pub slow: u64,
    /// The largest part of each slow frame, with how many slow frames it was the largest in.
    pub culprits: Vec<(String, u64)>,
    /// Frames that drew home, a cell cover or the background picture anew.
    pub bakes: Vec<(String, u64)>,
    /// What the shell's caches made anew while building the main display's frames, by kind.
    #[serde(default)]
    pub rasters: Vec<RasterStat>,
    /// Frames (on the device) with an element other than the cursor put on a plane as it is, with
    /// one drawn because its format suits no plane, and with one whose plane failed.
    #[serde(default)]
    pub scanout: [u64; 3],
    /// Each display's frames on their own; the summary above is the main display's.
    #[serde(default)]
    pub outputs: Vec<OutputPerf>,
    /// Frames, on any display, shown a vblank or more later than the one they were drawn for.
    #[serde(default)]
    pub missed: u64,
    /// How long before its vblank the main display begins a resting frame, and the margin in
    /// that, once it has drawn enough to say.
    #[serde(default)]
    pub lead_us: Option<(u64, u64)>,
    /// Input to the screen, once a sample was followed there.
    #[serde(default)]
    pub input: Option<InputPerf>,
    /// Windows' commits to the screen, once one was followed there.
    #[serde(default)]
    pub content: Option<ContentPerf>,
}

/// How old windows' content is when it is seen, over the commits kept since the reset (at most
/// the last 2000): a window's commit to the vblank that showed the frame holding it. A window
/// that draws at its frame callbacks commits early in a refresh and waits for the rest of it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ContentPerf {
    /// Commits followed to the screen, and those replaced by the window's next before any frame
    /// held them.
    pub shown: u64,
    pub replaced: u64,
    pub age: Spread,
}

/// How long input took to be seen, over the samples kept since the reset (at most the last
/// 2000): a pen's sample given to a client, followed until the first frame that
/// client committed afterwards reached the screen. That frame need not hold the sample (the
/// client may have begun it before): the times are what the compositor adds at the least.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct InputPerf {
    /// Samples followed to the screen, and those whose client committed nothing within a second.
    pub samples: u64,
    pub unanswered: u64,
    /// The event's own time (the kernel's) to the compositor reading it.
    pub read: Spread,
    /// Read to its client's socket flushed.
    pub flush: Spread,
    /// Flushed to the client's next commit.
    pub commit: Spread,
    /// That commit to the vblank that showed it.
    pub shown: Spread,
    /// The event's time to that vblank.
    pub total: Spread,
}

/// A kind of picture (labels, shapes, glyphs, figures) or measured text the shell's caches made
/// anew, a miss, over the frames kept.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RasterStat {
    pub kind: String,
    /// Made in one frame.
    pub p50: u32,
    pub p90: u32,
    pub max: u32,
    /// Frames that made any, all made, and those made in slow frames.
    pub frames: u64,
    pub total: u64,
    pub slow: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OutputPerf {
    pub name: String,
    pub frames: u64,
    /// As `PerfStatus::gaps`, between this display's own frames.
    pub gaps: [u64; 4],
    pub render: Option<Spread>,
}

/// Where the compositor's memory is: the process as the kernel sees it, and what the shell
/// keeps of its own.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct MemStatus {
    pub process: ProcessMem,
    /// Pictures the shell drew into textures of its own (home, covers, the keyboard, the
    /// background), by kind.
    pub pictures: Vec<MemRow>,
    /// What the shell rasterized and keeps on the CPU (labels, shapes, icons), by cache; each is
    /// also a texture once a GPU renderer has drawn it.
    pub caches: Vec<MemRow>,
}

/// From `/proc/self`, in KiB.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct ProcessMem {
    pub rss_kb: u64,
    pub anon_kb: u64,
    pub file_kb: u64,
    pub shmem_kb: u64,
    /// The most resident at once.
    pub peak_kb: u64,
    /// `[heap]`'s resident part.
    pub heap_kb: u64,
    /// Font files mapped, and how much of them is resident.
    pub font_files: u64,
    pub fonts_kb: u64,
    /// The DRM objects the process holds a handle to (fdinfo `drm-total-*`, `drm-resident-*`),
    /// client buffers it imported among them; none where the driver does not tell.
    pub gpu_total_kb: Option<u64>,
    pub gpu_resident_kb: Option<u64>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MemRow {
    pub name: String,
    pub count: u64,
    pub bytes: u64,
    /// Held by the GPU rather than on the heap.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub gpu: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct Spread {
    pub p50_us: u64,
    pub p90_us: u64,
    pub p99_us: u64,
    pub max_us: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PartStat {
    pub name: String,
    pub total_us: u64,
    pub worst_us: u64,
}
