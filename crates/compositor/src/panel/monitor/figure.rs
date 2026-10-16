//! The system tab's pictures, drawn as SVG and rasterized once for what they show: ring gauges,
//! area charts, rows of dots, dot-matrix numerals and seven-segment ones; the lock screen's dots
//! draw with them too.

use std::{
    fmt::Write,
    hash::{DefaultHasher, Hash, Hasher},
};

use smithay::utils::{Logical, Size};

use crate::providers::{HISTORY, Trends};
use crate::text::Label;

use super::Line;

fn rgb(c: [u8; 4]) -> String {
    format!("rgb({},{},{})", c[0], c[1], c[2])
}

fn hash(what: impl Hash) -> u64 {
    let mut h = DefaultHasher::new();
    what.hash(&mut h);
    h.finish()
}

fn svg(size: Size<i32, Logical>, body: &str) -> String {
    format!(r#"<svg xmlns="http://www.w3.org/2000/svg" width="{w}" height="{h}" viewBox="0 0 {w} {h}">{body}</svg>"#, w = size.w, h = size.h)
}

pub const RING_STROKE: f64 = 6.0;

/// A ring filled clockwise from the top to `fraction` over its track.
pub fn ring_key(size: Size<i32, Logical>, fraction: f64, color: [u8; 4], track: [u8; 4]) -> u64 {
    hash(("ring", size.w, size.h, (fraction.clamp(0.0, 1.0) * 400.0).round() as i32, color, track))
}

pub fn ring(size: Size<i32, Logical>, fraction: f64, color: [u8; 4], track: [u8; 4], scale: f64) -> Label {
    let c = size.w.min(size.h) as f64 / 2.0;
    let r = c - RING_STROKE / 2.0;
    let length = std::f64::consts::TAU * r;
    let fraction = fraction.clamp(0.0, 1.0);
    let mut body = format!(r#"<circle cx="{c}" cy="{c}" r="{r}" fill="none" stroke="{}" stroke-width="{RING_STROKE}"/>"#, rgb(track));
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
fn points<'a>(trends: &'a Trends, line: &'a Line, size: Size<i32, Logical>, pad: f64) -> impl Iterator<Item = Option<(f64, f64)>> + 'a {
    let n = line.series.len(trends);
    let max = line.max(trends);
    let step = size.w as f64 / (HISTORY - 1) as f64;
    let (w, h) = (size.w as f64, size.h as f64);
    (0..n).map(move |i| {
        let v = line.series.at(trends, i) as f64;
        (!v.is_nan()).then(|| (w - (n - 1 - i) as f64 * step, h - pad - (v / max).clamp(0.0, 1.0) * (h - 2.0 * pad)))
    })
}

/// What tells one chart from another, to the quarter pixel.
pub(super) fn chart_key(trends: &Trends, lines: &[Line], size: Size<i32, Logical>, grid: Option<[u8; 4]>, dot: bool) -> u64 {
    let mut h = DefaultHasher::new();
    ("chart", size.w, size.h, grid, dot).hash(&mut h);
    for line in lines {
        (line.color, line.fill).hash(&mut h);
        for p in points(trends, line, size, PAD) {
            p.map(|(x, y)| ((x * 4.0) as i32, (y * 4.0) as i32)).hash(&mut h);
        }
    }
    h.finish()
}

const PAD: f64 = 2.5;

/// Area charts: faint lines across at the top, middle and bottom, then each line over its
/// fill, ending in a dot.
pub(super) fn chart(trends: &Trends, lines: &[Line], size: Size<i32, Logical>, grid: Option<[u8; 4]>, dot: bool, scale: f64) -> Label {
    let (w, h) = (size.w as f64, size.h as f64);
    let mut body = String::new();
    if let Some(grid) = grid {
        for y in [0.5, h / 2.0, h - 0.5] {
            let _ = write!(body, r#"<line x1="0" y1="{y}" x2="{w}" y2="{y}" stroke="{}" stroke-width="1"/>"#, rgb(grid));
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
            let path: String = run.iter().enumerate().map(|(i, (x, y))| format!("{}{x:.2},{y:.2}", if i == 0 { 'M' } else { 'L' })).collect();
            if line.fill {
                let (first, last) = (run[0].0, run[run.len() - 1].0);
                let _ = write!(body, r#"<path d="{path}L{last:.2},{h}L{first:.2},{h}Z" fill="{color}" fill-opacity="0.2"/>"#);
            }
            let _ = write!(body, r#"<path d="{path}" fill="none" stroke="{color}" stroke-width="1.5" stroke-linejoin="round"/>"#);
        }
        if dot && let Some((x, y)) = runs.iter().rev().find_map(|r| r.last()) {
            let _ = write!(body, r#"<circle cx="{:.2}" cy="{y:.2}" r="2.5" fill="{color}"/>"#, x.min(w - 2.5));
        }
    }
    Label::from_svg(&svg(size, &body), size, scale)
}

/// A row of round dots, one colour each, spread across the width.
pub fn dots_key(size: Size<i32, Logical>, colors: &[[u8; 4]]) -> u64 {
    hash(("dots", size.w, size.h, colors))
}

pub fn dots(size: Size<i32, Logical>, colors: &[[u8; 4]], scale: f64) -> Label {
    let n = colors.len().max(1) as f64;
    let pitch = size.w as f64 / n;
    let r = (pitch * 0.4).min(size.h as f64 / 2.0);
    let cy = size.h as f64 / 2.0;
    let mut body = String::new();
    for (i, c) in colors.iter().enumerate() {
        let _ = write!(body, r#"<circle cx="{:.2}" cy="{cy}" r="{r:.2}" fill="{}" fill-opacity="{:.3}"/>"#, pitch * (i as f64 + 0.5), rgb(*c), c[3] as f64 / 255.0);
    }
    Label::from_svg(&svg(size, &body), size, scale)
}

/// A 5×7 dot font: each row of a glyph, `#` lit; glyphs may be narrower than five.
fn glyph(c: char) -> Option<[&'static str; 7]> {
    Some(match c {
        '0' => [".###.", "#...#", "#..##", "#.#.#", "##..#", "#...#", ".###."],
        '1' => ["..#..", ".##..", "..#..", "..#..", "..#..", "..#..", ".###."],
        '2' => [".###.", "#...#", "....#", "...#.", "..#..", ".#...", "#####"],
        '3' => ["#####", "...#.", "..#..", "...#.", "....#", "#...#", ".###."],
        '4' => ["...#.", "..##.", ".#.#.", "#..#.", "#####", "...#.", "...#."],
        '5' => ["#####", "#....", "####.", "....#", "....#", "#...#", ".###."],
        '6' => ["..##.", ".#...", "#....", "####.", "#...#", "#...#", ".###."],
        '7' => ["#####", "....#", "...#.", "..#..", ".#...", ".#...", ".#..."],
        '8' => [".###.", "#...#", "#...#", ".###.", "#...#", "#...#", ".###."],
        '9' => [".###.", "#...#", "#...#", ".####", "....#", "...#.", ".##.."],
        '%' => ["##...", "##..#", "...#.", "..#..", ".#...", "#..##", "...##"],
        '.' => ["..", "..", "..", "..", "..", "##", "##"],
        '-' => ["....", "....", "....", "####", "....", "....", "...."],
        '°' => [".##.", "#..#", "#..#", ".##.", "....", "....", "...."],
        ' ' => ["..", "..", "..", "..", "..", "..", ".."],
        'B' => ["####.", "#...#", "#...#", "####.", "#...#", "#...#", "####."],
        'C' => [".###.", "#...#", "#....", "#....", "#....", "#...#", ".###."],
        'G' => [".###.", "#...#", "#....", "#.###", "#...#", "#...#", ".####"],
        'K' => ["#...#", "#..#.", "#.#..", "##...", "#.#..", "#..#.", "#...#"],
        'M' => ["#...#", "##.##", "#.#.#", "#.#.#", "#...#", "#...#", "#...#"],
        'T' => ["#####", "..#..", "..#..", "..#..", "..#..", "..#..", "..#.."],
        ':' => [".", ".", "#", ".", "#", ".", "."],
        'A' => [".###.", "#...#", "#...#", "#####", "#...#", "#...#", "#...#"],
        'D' => ["####.", "#...#", "#...#", "#...#", "#...#", "#...#", "####."],
        'E' => ["#####", "#....", "#....", "####.", "#....", "#....", "#####"],
        'F' => ["#####", "#....", "#....", "####.", "#....", "#....", "#...."],
        'H' => ["#...#", "#...#", "#...#", "#####", "#...#", "#...#", "#...#"],
        'I' => ["###", ".#.", ".#.", ".#.", ".#.", ".#.", "###"],
        'J' => ["..###", "...#.", "...#.", "...#.", "...#.", "#..#.", ".##.."],
        'L' => ["#....", "#....", "#....", "#....", "#....", "#....", "#####"],
        'N' => ["#...#", "#...#", "##..#", "#.#.#", "#..##", "#...#", "#...#"],
        'O' => [".###.", "#...#", "#...#", "#...#", "#...#", "#...#", ".###."],
        'P' => ["####.", "#...#", "#...#", "####.", "#....", "#....", "#...."],
        'R' => ["####.", "#...#", "#...#", "####.", "#.#..", "#..#.", "#...#"],
        'S' => [".####", "#....", "#....", ".###.", "....#", "....#", "####."],
        'U' => ["#...#", "#...#", "#...#", "#...#", "#...#", "#...#", ".###."],
        'V' => ["#...#", "#...#", "#...#", "#...#", "#...#", ".#.#.", "..#.."],
        'W' => ["#...#", "#...#", "#...#", "#.#.#", "#.#.#", "#.#.#", ".#.#."],
        'Y' => ["#...#", "#...#", ".#.#.", "..#..", "..#..", "..#..", "..#.."],
        'Q' => [".###.", "#...#", "#...#", "#...#", "#.#.#", "#..#.", ".##.#"],
        'X' => ["#...#", "#...#", ".#.#.", "..#..", ".#.#.", "#...#", "#...#"],
        'Z' => ["#####", "....#", "...#.", "..#..", ".#...", "#....", "#####"],
        _ => return None,
    })
}

/// How many dots wide `text` is, a dot apart between glyphs.
fn columns(text: &str) -> usize {
    let widths: Vec<usize> = text.chars().filter_map(glyph).map(|g| g[0].len()).collect();
    widths.iter().sum::<usize>() + widths.len().saturating_sub(1)
}

/// The size of `text` in dots `pitch` apart.
pub fn numeral_size(text: &str, pitch: f64) -> Size<i32, Logical> {
    Size::from(((columns(text) as f64 * pitch).ceil() as i32, (7.0 * pitch).ceil() as i32))
}

pub fn numeral_key(text: &str, pitch: f64, color: [u8; 4]) -> u64 {
    hash(("numeral", text, (pitch * 100.0) as i32, color))
}

pub fn numeral(text: &str, pitch: f64, color: [u8; 4], scale: f64) -> Label {
    let size = numeral_size(text, pitch);
    let r = pitch * 0.45;
    let mut body = String::new();
    let mut left = 0usize;
    for g in text.chars().filter_map(glyph) {
        for (y, row) in g.iter().enumerate() {
            for (x, _) in row.char_indices().filter(|(_, c)| *c == '#') {
                let _ = write!(body, r#"<circle cx="{:.2}" cy="{:.2}" r="{r:.2}" fill="{}"/>"#, (left + x) as f64 * pitch + pitch / 2.0, y as f64 * pitch + pitch / 2.0, rgb(color));
            }
        }
        left += g[0].len() + 1;
    }
    Label::from_svg(&svg(size, &body), size, scale)
}

/// Which of a seven-segment digit's bars are lit: bit 0 the top, then clockwise (top right,
/// bottom right, bottom, bottom left, top left), bit 6 the middle.
fn segments(c: char) -> Option<u8> {
    Some(match c {
        '0' => 0b0111111,
        '1' => 0b0000110,
        '2' => 0b1011011,
        '3' => 0b1001111,
        '4' => 0b1100110,
        '5' => 0b1101101,
        '6' => 0b1111101,
        '7' => 0b0000111,
        '8' => 0b1111111,
        '9' => 0b1101111,
        _ => return None,
    })
}

/// How many pitches wide a character is in segments, as wide as in dots; none for what
/// segments cannot write.
fn segment_width(c: char) -> Option<usize> {
    match c {
        _ if segments(c).is_some() => Some(5),
        '%' => Some(5),
        '-' | '°' => Some(4),
        '.' | ' ' => Some(2),
        ':' => Some(1),
        _ => None,
    }
}

/// The size of `text` in seven-segment numerals: that of the dot numerals at `pitch`, but for
/// letters, which take no room.
pub fn segment_size(text: &str, pitch: f64) -> Size<i32, Logical> {
    let widths: Vec<usize> = text.chars().filter_map(segment_width).collect();
    let columns = widths.iter().sum::<usize>() + widths.len().saturating_sub(1);
    Size::from(((columns as f64 * pitch).ceil() as i32, (7.0 * pitch).ceil() as i32))
}

pub fn segment_key(text: &str, pitch: f64, color: [u8; 4], ghost: Option<[u8; 4]>) -> u64 {
    hash(("segment", text, (pitch * 100.0) as i32, color, ghost))
}

/// `text` in rounded seven-segment bars; a digit's dark bars are drawn in `ghost`, as a display
/// shows them.
pub fn segment(text: &str, pitch: f64, color: [u8; 4], ghost: Option<[u8; 4]>, scale: f64) -> Label {
    let size = segment_size(text, pitch);
    let t = pitch * 0.7;
    // Far enough from a corner that two round ends meeting there leave a gap.
    let s = t * 0.9;
    let (top, mid, bottom) = (t / 2.0, 7.0 * pitch / 2.0, 7.0 * pitch - t / 2.0);
    let mut body = String::new();
    let bar = |body: &mut String, (x1, y1): (f64, f64), (x2, y2): (f64, f64), c: [u8; 4]| {
        let _ = write!(body, r#"<line x1="{x1:.2}" y1="{y1:.2}" x2="{x2:.2}" y2="{y2:.2}" stroke="{}" stroke-opacity="{:.3}" stroke-width="{t:.2}" stroke-linecap="round"/>"#, rgb(c), c[3] as f64 / 255.0);
    };
    let ring = |body: &mut String, cx: f64, cy: f64, r: f64| {
        let _ = write!(body, r#"<circle cx="{cx:.2}" cy="{cy:.2}" r="{r:.2}" fill="none" stroke="{}" stroke-opacity="{:.3}" stroke-width="{:.2}"/>"#, rgb(color), color[3] as f64 / 255.0, t * 0.75);
    };
    let dot = |body: &mut String, cx: f64, cy: f64| {
        let _ = write!(body, r#"<circle cx="{cx:.2}" cy="{cy:.2}" r="{:.2}" fill="{}" fill-opacity="{:.3}"/>"#, t / 2.0, rgb(color), color[3] as f64 / 255.0);
    };
    let mut left = 0.0;
    for c in text.chars() {
        let Some(w) = segment_width(c) else { continue };
        let (l, r) = (left + t / 2.0, left + w as f64 * pitch - t / 2.0);
        match c {
            ':' => {
                dot(&mut body, left + pitch / 2.0, mid - 1.4 * pitch);
                dot(&mut body, left + pitch / 2.0, mid + 1.4 * pitch);
            }
            '.' => dot(&mut body, left + pitch, bottom),
            '-' => bar(&mut body, (l + pitch * 0.4, mid), (r - pitch * 0.4, mid), color),
            '°' => ring(&mut body, left + 2.0 * pitch, top + 1.1 * pitch, 1.1 * pitch),
            '%' => {
                ring(&mut body, left + 1.2 * pitch, 1.4 * pitch, 0.9 * pitch);
                ring(&mut body, r + t / 2.0 - 1.2 * pitch, 7.0 * pitch - 1.4 * pitch, 0.9 * pitch);
                bar(&mut body, (r, top), (l, bottom), color);
            }
            _ if let Some(lit) = segments(c) => {
                let ends = [
                    ((l + s, top), (r - s, top)),
                    ((r, top + s), (r, mid - s)),
                    ((r, mid + s), (r, bottom - s)),
                    ((l + s, bottom), (r - s, bottom)),
                    ((l, mid + s), (l, bottom - s)),
                    ((l, top + s), (l, mid - s)),
                    ((l + s, mid), (r - s, mid)),
                ];
                for (i, (a, b)) in ends.into_iter().enumerate() {
                    match (lit & (1 << i) != 0, ghost) {
                        (true, _) => bar(&mut body, a, b, color),
                        (false, Some(g)) => bar(&mut body, a, b, g),
                        (false, None) => {}
                    }
                }
            }
            _ => {}
        }
        left += (w + 1) as f64 * pitch;
    }
    Label::from_svg(&svg(size, &body), size, scale)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_dot_font_has_what_the_tab_writes() {
        for c in "0123456789%.-° :ABCDEFGHIJKLMNOPQRSTUVWXYZ".chars() {
            let g = glyph(c).unwrap_or_else(|| panic!("{c:?}"));
            assert!(g.iter().all(|row| row.len() == g[0].len()), "{c:?} rows alike");
        }
        assert_eq!(columns("07"), 11);
        assert_eq!(columns("3.0"), 14);
        assert_eq!(numeral_size("07", 8.0), Size::from((88, 56)));
    }

    #[test]
    fn segment_numerals_stand_where_dot_numerals_do() {
        for text in ["12:34", "80%", "3.0", "-5", "07", "21°"] {
            assert_eq!(segment_size(text, 2.2), numeral_size(text, 2.2), "{text}");
        }
        assert_eq!(segment_size("12 PM", 2.0), segment_size("12 ", 2.0), "letters take no room");
        assert_eq!(segments('1'), Some(0b0000110), "the two on the right");
        assert_eq!(segments('7'), Some(0b0000111));
        assert_eq!(segments('8').map(u8::count_ones), Some(7));
        assert!(segments('A').is_none());
    }
}
