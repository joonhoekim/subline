//! The system tab's pictures, drawn as SVG and rasterized once for what they show: ring gauges
//! and area charts. Rows of dots and numerals are shared parts (`parts::figures`).

use std::{
    fmt::Write,
    hash::{DefaultHasher, Hash, Hasher},
};

use smithay::utils::{Logical, Size};

use crate::providers::{HISTORY, Trends};
use crate::text::Label;

use super::Line;

use crate::parts::figures::{hash, rgb, svg};

pub const RING_STROKE: f64 = 6.0;

/// A ring filled clockwise from the top to `fraction` over its track.
pub fn ring_key(size: Size<i32, Logical>, fraction: f64, color: [u8; 4], track: [u8; 4]) -> u64 {
    hash((
        "ring",
        size.w,
        size.h,
        (fraction.clamp(0.0, 1.0) * 400.0).round() as i32,
        color,
        track,
    ))
}

pub fn ring(
    size: Size<i32, Logical>,
    fraction: f64,
    color: [u8; 4],
    track: [u8; 4],
    scale: f64,
) -> Label {
    let c = size.w.min(size.h) as f64 / 2.0;
    let r = c - RING_STROKE / 2.0;
    let length = std::f64::consts::TAU * r;
    let fraction = fraction.clamp(0.0, 1.0);
    let mut body = format!(
        r#"<circle cx="{c}" cy="{c}" r="{r}" fill="none" stroke="{}" stroke-width="{RING_STROKE}"/>"#,
        rgb(track)
    );
    if fraction > 0.0 {
        let _ = write!(
            body,
            r#"<circle cx="{c}" cy="{c}" r="{r}" fill="none" stroke="{}" stroke-width="{RING_STROKE}" stroke-linecap="round" stroke-dasharray="{} {length}" transform="rotate(-90 {c} {c})"/>"#,
            rgb(color),
            (length * fraction).max(0.01),
        );
    }
    Label::from_svg(&svg(size, &body), size, scale)
}

/// Each line's points, the newest at the right edge and a sample `w / (HISTORY - 1)` apart, so
/// that every chart shares one time axis; a gap where a sample had no reading.
fn points<'a>(
    trends: &'a Trends,
    line: &'a Line,
    size: Size<i32, Logical>,
    pad: f64,
) -> impl Iterator<Item = Option<(f64, f64)>> + 'a {
    let n = line.series.len(trends);
    let max = line.max(trends);
    let step = size.w as f64 / (HISTORY - 1) as f64;
    let (w, h) = (size.w as f64, size.h as f64);
    (0..n).map(move |i| {
        let v = line.series.at(trends, i) as f64;
        (!v.is_nan()).then(|| {
            (
                w - (n - 1 - i) as f64 * step,
                h - pad - (v / max).clamp(0.0, 1.0) * (h - 2.0 * pad),
            )
        })
    })
}

/// What tells one chart from another, to the quarter pixel.
pub(super) fn chart_key(
    trends: &Trends,
    lines: &[Line],
    size: Size<i32, Logical>,
    grid: Option<[u8; 4]>,
    dot: bool,
) -> u64 {
    let mut h = DefaultHasher::new();
    ("chart", size.w, size.h, grid, dot).hash(&mut h);
    for line in lines {
        (line.color, line.fill).hash(&mut h);
        for p in points(trends, line, size, PAD) {
            p.map(|(x, y)| ((x * 4.0) as i32, (y * 4.0) as i32))
                .hash(&mut h);
        }
    }
    h.finish()
}

const PAD: f64 = 2.5;

/// Area charts: faint lines across at the top, middle and bottom, then each line over its
/// fill, ending in a dot.
pub(super) fn chart(
    trends: &Trends,
    lines: &[Line],
    size: Size<i32, Logical>,
    grid: Option<[u8; 4]>,
    dot: bool,
    scale: f64,
) -> Label {
    let (w, h) = (size.w as f64, size.h as f64);
    let mut body = String::new();
    if let Some(grid) = grid {
        for y in [0.5, h / 2.0, h - 0.5] {
            let _ = write!(
                body,
                r#"<line x1="0" y1="{y}" x2="{w}" y2="{y}" stroke="{}" stroke-width="1"/>"#,
                rgb(grid)
            );
        }
    }
    for line in lines {
        let color = rgb(line.color);
        let mut runs: Vec<Vec<(f64, f64)>> = vec![Vec::new()];
        for p in points(trends, line, size, PAD) {
            match p {
                Some(p) => runs.last_mut().expect("a run").push(p),
                None if !runs.last().expect("a run").is_empty() => runs.push(Vec::new()),
                None => {}
            }
        }
        for run in runs.iter().filter(|r| !r.is_empty()) {
            let path: String = run
                .iter()
                .enumerate()
                .map(|(i, (x, y))| format!("{}{x:.2},{y:.2}", if i == 0 { 'M' } else { 'L' }))
                .collect();
            if line.fill {
                let (first, last) = (run[0].0, run[run.len() - 1].0);
                let _ = write!(
                    body,
                    r#"<path d="{path}L{last:.2},{h}L{first:.2},{h}Z" fill="{color}" fill-opacity="0.2"/>"#
                );
            }
            let _ = write!(
                body,
                r#"<path d="{path}" fill="none" stroke="{color}" stroke-width="1.5" stroke-linejoin="round"/>"#
            );
        }
        if dot && let Some((x, y)) = runs.iter().rev().find_map(|r| r.last()) {
            let _ = write!(
                body,
                r#"<circle cx="{:.2}" cy="{y:.2}" r="2.5" fill="{color}"/>"#,
                x.min(w - 2.5)
            );
        }
    }
    Label::from_svg(&svg(size, &body), size, scale)
}
