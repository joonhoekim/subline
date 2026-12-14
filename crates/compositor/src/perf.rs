//! Frame timing recorded while `subline msg perf on`: what each frame's build spent where, how long
//! rendering and queueing took and how far apart frames reached the screen, the last `RING`
//! frames kept for `status` and `dump`. Off, a frame costs a few clock reads.

use std::{
    collections::VecDeque,
    io::Write,
    path::Path,
    time::{Duration, Instant},
};

use smithay::{
    backend::renderer::{
        element::{
            Element, Id, Kind,
            solid::{SolidColorBuffer, SolidColorRenderElement},
        },
        utils::CommitCounter,
    },
    utils::{Logical, Physical, Point, Rectangle, Scale},
};
use subline_ipc::{PartStat, PerfCommand, PerfStatus, RasterStat, Spread};

use crate::{bake::Bake, geom::inside, render::ShellElement, state::Subline, text::RASTER_KINDS};

pub const RING: usize = 2000;
/// A gap longer than this follows idle time, not a missed frame.
const IDLE: Duration = Duration::from_millis(250);
const BARS: usize = 120;
const BAR_W: i32 = 2;
const GRAPH_H: i32 = 64;
const BAKES: [&str; 4] = ["home", "cover", "wallpaper", "osk"];

/// Splits a build into named parts, each the time since the previous lap.
pub struct Laps {
    mark: Instant,
    pub spent: Vec<(&'static str, Duration)>,
}

impl Laps {
    pub fn new(start: Instant) -> Self {
        Self {
            mark: start,
            spent: Vec::with_capacity(16),
        }
    }

    pub fn lap(&mut self, name: &'static str) {
        let now = Instant::now();
        self.spent.push((name, now - self.mark));
        self.mark = now;
    }

    /// A lap of which `inner`, measured on its own, is shown as a part of its own.
    pub fn lap_without(&mut self, name: &'static str, inner_name: &'static str, inner: Duration) {
        let now = Instant::now();
        self.spent
            .push((name, (now - self.mark).saturating_sub(inner)));
        self.spent.push((inner_name, inner));
        self.mark = now;
    }
}

/// What became of a frame's elements, the cursor aside, on the display's planes.
#[derive(Clone, Copy, Default)]
pub struct Scanout {
    /// Put on a plane as they are, not drawn into the frame.
    pub planes: u16,
    /// Drawn because their buffer's format suits no plane.
    pub unsuited: u16,
    /// Drawn because putting them on a plane failed.
    pub failed: u16,
}

impl Scanout {
    pub fn of<'a>(
        ids: impl Iterator<Item = &'a smithay::backend::renderer::element::Id>,
        states: &smithay::backend::renderer::element::RenderElementStates,
    ) -> Self {
        use smithay::backend::renderer::element::{
            RenderElementPresentationState as P, RenderingReason as R,
        };
        let mut s = Self::default();
        for state in ids.filter_map(|id| states.element_render_state(id.clone())) {
            match state.presentation_state {
                P::ZeroCopy => s.planes += 1,
                P::Rendering {
                    reason: Some(R::FormatUnsupported),
                } => s.unsuited += 1,
                P::Rendering {
                    reason: Some(R::ScanoutFailed),
                } => s.failed += 1,
                _ => {}
            }
        }
        s
    }
}

#[derive(Clone)]
struct Frame {
    at: Duration,
    build: Duration,
    parts: Vec<(&'static str, Duration)>,
    render: Option<Duration>,
    submit: Option<Duration>,
    gap: Option<Duration>,
    elements: usize,
    scanout: Scanout,
    queued: bool,
    baked: [bool; 4],
    /// What the build's caches made anew, by `RASTER_KINDS`.
    rasters: [u32; 5],
}

impl Frame {
    fn work(&self) -> Duration {
        self.build + self.render.unwrap_or_default() + self.submit.unwrap_or_default()
    }

    /// The part, render or submit that took longest.
    fn culprit(&self) -> &'static str {
        let mut worst = ("build", Duration::ZERO);
        for (name, d) in self.parts.iter().copied().chain([
            ("render", self.render.unwrap_or_default()),
            ("submit", self.submit.unwrap_or_default()),
        ]) {
            if d > worst.1 {
                worst = (name, d);
            }
        }
        worst.0
    }

    fn json(&self) -> serde_json::Value {
        let us = |d: Duration| d.as_micros() as u64;
        let parts: serde_json::Map<String, serde_json::Value> = self
            .parts
            .iter()
            .map(|(n, d)| (n.to_string(), us(*d).into()))
            .collect();
        let baked: Vec<&str> = BAKES
            .iter()
            .zip(self.baked)
            .filter(|(_, b)| *b)
            .map(|(n, _)| *n)
            .collect();
        let rasters: serde_json::Map<String, serde_json::Value> = RASTER_KINDS
            .iter()
            .zip(self.rasters)
            .map(|(n, c)| (n.to_string(), c.into()))
            .collect();
        serde_json::json!({
            "t_ms": self.at.as_micros() as f64 / 1000.0,
            "build_us": us(self.build),
            "render_us": self.render.map(us),
            "submit_us": self.submit.map(us),
            "gap_us": self.gap.map(us),
            "elements": self.elements,
            "scanout": { "planes": self.scanout.planes, "unsuited": self.scanout.unsuited, "failed": self.scanout.failed },
            "queued": self.queued,
            "baked": baked,
            "rasters": rasters,
            "parts": parts,
        })
    }
}

/// What the backend measured around the build.
pub struct Presented {
    pub render: Option<Duration>,
    pub submit: Option<Duration>,
    pub elements: usize,
    pub scanout: Scanout,
    pub queued: bool,
}

/// A frame's build, waiting for the backend to tell its render and submit; as in `Frame`.
struct Built {
    build: Duration,
    parts: Vec<(&'static str, Duration)>,
    baked: [bool; 4],
    rasters: [u32; 5],
}

#[derive(Default)]
pub struct Perf {
    pub on: bool,
    pub overlay: bool,
    since: Option<Instant>,
    frames: VecDeque<Frame>,
    total: u64,
    built: Option<Built>,
    last_shown: Option<Duration>,
    graph: Graph,
    /// Displays other than the main one, which only count their frames and gaps.
    others: Vec<OtherFrames>,
    /// Frames shown later than the vblank they were drawn for, on any display.
    missed: u64,
    pub input: crate::latency::Latency<smithay::reexports::wayland_server::backend::ClientId>,
    pub content: crate::latency::Content<smithay::reexports::wayland_server::backend::ObjectId>,
}

#[derive(Default)]
struct OtherFrames {
    name: String,
    /// Render time, gap to the frame shown before, queued.
    frames: VecDeque<(Option<Duration>, Option<Duration>, bool)>,
    total: u64,
    last_shown: Option<Duration>,
}

fn gap_buckets(gaps: impl Iterator<Item = Duration>) -> [u64; 4] {
    let mut buckets = [0; 4];
    for gap in gaps {
        let ms = gap.as_secs_f64() * 1000.0;
        buckets[[8.4, 16.7, 33.4]
            .iter()
            .position(|&limit| ms <= limit)
            .unwrap_or(3)] += 1;
    }
    buckets
}

pub fn spread(mut v: Vec<Duration>) -> Option<Spread> {
    let us = |d: Duration| d.as_micros() as u64;
    v.sort();
    let at = |q: f64| us(v[((v.len() - 1) as f64 * q).round() as usize]);
    (!v.is_empty()).then(|| Spread {
        p50_us: at(0.5),
        p90_us: at(0.9),
        p99_us: at(0.99),
        max_us: at(1.0),
    })
}

impl Perf {
    /// The build `render_elements` just finished; the backend's `frame` completes it.
    pub fn built(
        &mut self,
        build: Duration,
        parts: Vec<(&'static str, Duration)>,
        baked: [bool; 4],
        rasters: [u32; 5],
    ) {
        self.built = Some(Built {
            build,
            parts,
            baked,
            rasters,
        });
    }

    /// A frame reached the screen at `at` on the monotonic clock (a vblank's own time, or where
    /// there is none the time it would be); the gap is told to the frame that was shown. The
    /// vblank's time, not when its event was handled: a loop busy past one vblank would make the
    /// next look early.
    pub fn shown(&mut self, at: Duration) {
        if !self.on {
            return;
        }
        let gap = self
            .last_shown
            .replace(at)
            .map(|t| at.saturating_sub(t))
            .filter(|g| *g < IDLE);
        if let Some(frame) = self.frames.iter_mut().rev().find(|f| f.queued) {
            frame.gap = frame.gap.or(gap);
        }
    }

    pub fn frame(&mut self, presented: Presented) {
        let Some(Built {
            build,
            parts,
            baked,
            rasters,
        }) = self.built.take()
        else {
            return;
        };
        if !self.on {
            return;
        }
        let since = *self.since.get_or_insert_with(Instant::now);
        if self.frames.len() == RING {
            self.frames.pop_front();
        }
        self.frames.push_back(Frame {
            at: since.elapsed(),
            build,
            parts,
            render: presented.render,
            submit: presented.submit,
            gap: None,
            elements: presented.elements,
            scanout: presented.scanout,
            queued: presented.queued,
            baked,
            rasters,
        });
        self.total += 1;
    }

    fn other(&mut self, name: &str) -> &mut OtherFrames {
        match self.others.iter().position(|o| o.name == name) {
            Some(i) => &mut self.others[i],
            None => {
                self.others.push(OtherFrames {
                    name: name.to_owned(),
                    ..Default::default()
                });
                self.others.last_mut().unwrap()
            }
        }
    }

    /// As `shown`, for a display other than the main one.
    pub fn other_shown(&mut self, name: &str, at: Duration) {
        if !self.on {
            return;
        }
        let other = self.other(name);
        let gap = other
            .last_shown
            .replace(at)
            .map(|t| at.saturating_sub(t))
            .filter(|g| *g < IDLE);
        if let Some(frame) = other.frames.iter_mut().rev().find(|f| f.2) {
            frame.1 = frame.1.or(gap);
        }
    }

    /// As `frame`, for a display other than the main one.
    pub fn other_frame(&mut self, name: &str, render: Option<Duration>, queued: bool) {
        if !self.on {
            return;
        }
        let other = self.other(name);
        if other.frames.len() == RING {
            other.frames.pop_front();
        }
        other.frames.push_back((render, None, queued));
        other.total += 1;
    }

    /// A frame was shown a vblank or more after the one it was drawn for.
    pub fn missed(&mut self) {
        if self.on {
            self.missed += 1;
        }
    }

    pub fn reset(&mut self) {
        self.missed = 0;
        self.input.reset();
        self.content.reset();
        self.others.clear();
        self.frames.clear();
        self.total = 0;
        self.since = None;
        self.last_shown = None;
        self.graph = Graph::default();
    }

    /// `main` names the main display, whose frames the summary is about.
    pub fn status(&self, refresh: Duration, main: &str) -> PerfStatus {
        let us = |d: Duration| d.as_micros() as u64;
        let gaps = gap_buckets(self.frames.iter().filter_map(|f| f.gap));
        let mut parts: Vec<PartStat> = Vec::new();
        for (name, d) in self.frames.iter().flat_map(|f| f.parts.iter()) {
            match parts.iter_mut().find(|p| p.name == *name) {
                Some(p) => {
                    p.total_us += us(*d);
                    p.worst_us = p.worst_us.max(us(*d));
                }
                None => parts.push(PartStat {
                    name: name.to_string(),
                    total_us: us(*d),
                    worst_us: us(*d),
                }),
            }
        }
        parts.sort_by_key(|p| std::cmp::Reverse(p.total_us));
        let mut culprits: Vec<(String, u64)> = Vec::new();
        let slow: Vec<&Frame> = self.frames.iter().filter(|f| f.work() > refresh).collect();
        for frame in &slow {
            let name = frame.culprit();
            match culprits.iter_mut().find(|(n, _)| n == name) {
                Some(c) => c.1 += 1,
                None => culprits.push((name.to_owned(), 1)),
            }
        }
        culprits.sort_by_key(|c| std::cmp::Reverse(c.1));
        PerfStatus {
            on: self.on,
            overlay: self.overlay,
            frames: self.total,
            kept: self.frames.len(),
            refresh_us: us(refresh),
            gaps,
            build: spread(self.frames.iter().map(|f| f.build).collect()).unwrap_or_default(),
            render: spread(self.frames.iter().filter_map(|f| f.render).collect()),
            parts,
            slow: slow.len() as u64,
            culprits,
            scanout: [
                |s: &Scanout| s.planes > 0,
                |s: &Scanout| s.unsuited > 0,
                |s: &Scanout| s.failed > 0,
            ]
            .map(|f| self.frames.iter().filter(|fr| f(&fr.scanout)).count() as u64),
            bakes: BAKES
                .iter()
                .enumerate()
                .map(|(i, name)| {
                    (
                        name.to_string(),
                        self.frames.iter().filter(|f| f.baked[i]).count() as u64,
                    )
                })
                .collect(),
            rasters: RASTER_KINDS
                .iter()
                .enumerate()
                .map(|(i, kind)| {
                    let mut made: Vec<u32> = self.frames.iter().map(|f| f.rasters[i]).collect();
                    made.sort_unstable();
                    let at = |q: f64| {
                        made.get(((made.len().max(1) - 1) as f64 * q).round() as usize)
                            .copied()
                            .unwrap_or(0)
                    };
                    RasterStat {
                        kind: kind.to_string(),
                        p50: at(0.5),
                        p90: at(0.9),
                        max: at(1.0),
                        frames: made.iter().filter(|&&n| n > 0).count() as u64,
                        total: made.iter().map(|&n| n as u64).sum(),
                        slow: slow.iter().map(|f| f.rasters[i] as u64).sum(),
                    }
                })
                .collect(),
            outputs: std::iter::once(subline_ipc::OutputPerf {
                name: main.to_owned(),
                frames: self.total,
                gaps,
                render: spread(self.frames.iter().filter_map(|f| f.render).collect()),
            })
            .chain(self.others.iter().map(|o| subline_ipc::OutputPerf {
                name: o.name.clone(),
                frames: o.total,
                gaps: gap_buckets(o.frames.iter().filter_map(|f| f.1)),
                render: spread(o.frames.iter().filter_map(|f| f.0).collect()),
            }))
            .collect(),
            missed: self.missed,
            lead_us: None,
            input: self.input.status(),
            content: self.content.status(),
        }
    }

    pub fn dump(&self, path: &Path) -> std::io::Result<()> {
        let mut out = std::io::BufWriter::new(std::fs::File::create(path)?);
        for frame in &self.frames {
            writeln!(out, "{}", frame.json())?;
        }

        out.flush()
    }
}

/// A sweeping bar per frame (height the work, red when the frame came late), changed only when
/// something else on screen changed, so it never keeps frames coming by itself.
struct Graph {
    back: SolidColorBuffer,
    limit: SolidColorBuffer,
    bars: Vec<(SolidColorBuffer, i32)>,
    next: usize,
    drawn: u64,
    scene: Vec<(Id, CommitCounter, Rectangle<i32, Physical>, u32)>,
    worst: (Duration, Option<Instant>),
}

impl Default for Graph {
    fn default() -> Self {
        let w = BARS as i32 * BAR_W;
        Self {
            back: SolidColorBuffer::new((w, GRAPH_H), [0.0, 0.0, 0.0, 0.6]),
            limit: SolidColorBuffer::new((w, 1), [1.0, 1.0, 1.0, 0.5]),
            bars: (0..BARS)
                .map(|_| (SolidColorBuffer::new((BAR_W, 1), [0.0; 4]), 0))
                .collect(),
            next: 0,
            drawn: 0,
            scene: Vec::new(),
            worst: (Duration::ZERO, None),
        }
    }
}

impl Subline {
    /// One refresh of the first output.
    pub fn refresh_interval(&self) -> Duration {
        self.main_output()
            .map_or(Duration::from_nanos(16_666_666), |o| self.refresh_of(o))
    }

    /// A frame of `output` reached the screen.
    pub fn perf_shown(&mut self, output: &smithay::output::Output, at: Duration) {
        if self.is_main(output) {
            self.perf.shown(at);
        } else {
            self.perf.other_shown(&output.name(), at);
        }
    }

    /// What the backend measured of a frame of `output`.
    pub fn perf_frame(&mut self, output: &smithay::output::Output, presented: Presented) {
        if self.is_main(output) {
            self.perf.frame(presented);
        } else {
            self.perf
                .other_frame(&output.name(), presented.render, presented.queued);
        }
    }

    /// How many times home, display `i`'s covers and its background have been drawn anew.
    pub fn bake_counts(&self, i: usize) -> [u64; 4] {
        let desk = &self.displays.list[i].desk;
        [
            self.home.bakes,
            desk.empty.bakes,
            desk.wallpaper.bakes,
            self.osk.baked.bakes,
        ]
    }

    pub fn perf_request(&mut self, command: PerfCommand) -> Result<PerfStatus, String> {
        match command {
            PerfCommand::On | PerfCommand::Overlay(true) if !self.perf.on => {
                self.perf.reset();
                self.perf.on = true;
                self.perf.overlay |= command == PerfCommand::Overlay(true);
            }
            PerfCommand::On => {}
            PerfCommand::Off => self.perf.on = false,
            PerfCommand::Status => {}
            PerfCommand::Reset => self.perf.reset(),
            PerfCommand::Dump { path } => self
                .perf
                .dump(&path)
                .map_err(|e| format!("{}: {e}", path.display()))?,
            PerfCommand::Overlay(on) => self.perf.overlay = on,
        }
        let main = self.main_output().cloned();
        let mut status = self.perf.status(
            self.refresh_interval(),
            &main.as_ref().map(|o| o.name()).unwrap_or_default(),
        );
        status.lead_us = main
            .and_then(|o| self.frame_lead(&o))
            .map(|(lead, margin)| (lead.as_micros() as u64, margin.as_micros() as u64));
        Ok(status)
    }

    /// The graph over `scene` (front first), updated only if `scene` differs from the last frame's.
    pub fn perf_overlay<R>(
        &mut self,
        view: Rectangle<i32, Logical>,
        renderer: &mut R,
        scene: &[ShellElement<R>],
        scale: f64,
    ) -> Vec<ShellElement<R>>
    where
        R: Bake,
    {
        let refresh = self.refresh_interval();
        let s = Scale::from(scale);
        let now = Instant::now();
        let signature: Vec<_> = scene
            .iter()
            .map(|e| {
                (
                    e.id().clone(),
                    e.current_commit(),
                    e.geometry(s),
                    e.alpha().to_bits(),
                )
            })
            .collect();
        let graph = &mut self.perf.graph;
        if signature != graph.scene {
            graph.scene = signature;
            let new = (self.perf.total - graph.drawn).min(self.perf.frames.len() as u64) as usize;
            graph.drawn = self.perf.total;
            for frame in self
                .perf
                .frames
                .iter()
                .skip(self.perf.frames.len() - new)
                .filter(|f| f.queued)
            {
                let work = frame.work();
                let h = ((work.as_secs_f64() / (3.0 * refresh.as_secs_f64())) * GRAPH_H as f64)
                    .clamp(1.0, GRAPH_H as f64) as i32;
                let color = if frame
                    .gap
                    .is_some_and(|g| g.as_secs_f64() > 1.5 * refresh.as_secs_f64())
                {
                    [0.95, 0.25, 0.2, 1.0]
                } else if work > refresh {
                    [0.95, 0.7, 0.15, 1.0]
                } else {
                    [0.3, 0.85, 0.4, 1.0]
                };
                graph.bars[graph.next].0.update((BAR_W, h), color);
                graph.bars[graph.next].1 = h;
                graph.next = (graph.next + 1) % BARS;
            }
            let stale = graph
                .worst
                .1
                .is_none_or(|t| now - t > Duration::from_millis(500));
            if stale {
                let recent = self
                    .perf
                    .frames
                    .iter()
                    .rev()
                    .take(BARS)
                    .filter(|f| f.queued);
                graph.worst = (recent.map(Frame::work).max().unwrap_or_default(), Some(now));
            }
        }

        let w = BARS as i32 * BAR_W;
        let area = inside(self.insets(), view);
        let origin: Point<i32, Logical> = area.loc + Point::from((area.size.w - w - 12, 12));
        let at = |p: Point<i32, Logical>| p.to_physical_precise_round(s);
        let graph = &self.perf.graph;
        let mut elements = Vec::with_capacity(BARS + 4);
        let label = format!("{:.1} ms", graph.worst.0.as_secs_f64() * 1000.0);
        let label = self.paint.label(&label, 11.0, [255, 255, 255, 220], scale);
        elements.extend(label.shell(renderer, origin + Point::from((4, 2)), scale, 1.0));
        let limit_y = GRAPH_H - GRAPH_H / 3;
        elements.push(ShellElement::Solid(SolidColorRenderElement::from_buffer(
            &graph.limit,
            at(origin + Point::from((0, limit_y))),
            s,
            1.0,
            Kind::Unspecified,
        )));
        for (i, (bar, h)) in graph.bars.iter().enumerate() {
            let h = *h;
            if h > 0 {
                let loc = origin + Point::from((i as i32 * BAR_W, GRAPH_H - h));
                elements.push(ShellElement::Solid(SolidColorRenderElement::from_buffer(
                    bar,
                    at(loc),
                    s,
                    1.0,
                    Kind::Unspecified,
                )));
            }
        }
        elements.push(ShellElement::Solid(SolidColorRenderElement::from_buffer(
            &graph.back,
            at(origin),
            s,
            1.0,
            Kind::Unspecified,
        )));
        elements
    }
}

#[cfg(test)]
mod tests {
    use smithay::backend::renderer::element::{
        Id, RenderElementPresentationState as P, RenderElementState, RenderElementStates,
        RenderingReason as R,
    };

    use super::Scanout;

    #[test]
    fn scanout_counts_planes_and_why_elements_were_drawn() {
        let ids: Vec<Id> = (0..5).map(|_| Id::new()).collect();
        let states = [
            P::ZeroCopy,
            P::ZeroCopy,
            P::Rendering {
                reason: Some(R::FormatUnsupported),
            },
            P::Rendering {
                reason: Some(R::ScanoutFailed),
            },
            P::Rendering { reason: None },
        ];
        let states = RenderElementStates {
            states: ids
                .iter()
                .cloned()
                .zip(states)
                .map(|(id, presentation_state)| {
                    (
                        id,
                        RenderElementState {
                            visible_area: 1,
                            presentation_state,
                            needs_capture: false,
                        },
                    )
                })
                .collect(),
        };
        let s = Scanout::of(ids.iter(), &states);
        assert_eq!((s.planes, s.unsuited, s.failed), (2, 1, 1));
        let s = Scanout::of(ids[2..].iter(), &states);
        assert_eq!(s.planes, 0, "only the elements asked about");
    }
}
