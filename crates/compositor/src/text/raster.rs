use smithay::{
    backend::{allocator::Fourcc, renderer::element::memory::MemoryRenderBuffer},
    utils::{Logical, Size, Transform},
};

use super::label::Label;

/// The glyphs `pixels` (`w` by `h`, Argb8888 premultiplied) over their own shadow: their
/// coverage, spread a little and blurred over `pad` px, in `halo` (RGBA premultiplied).
pub(super) fn haloed(
    pixels: &[u8],
    (w, h): (i32, i32),
    pad: i32,
    halo: [u8; 4],
) -> (Vec<u8>, (i32, i32)) {
    let (pw, ph) = (w + 2 * pad, h + 2 * pad);
    let mut mask = vec![0f32; (pw * ph) as usize];
    for y in 0..h {
        for x in 0..w {
            mask[((y + pad) * pw + x + pad) as usize] =
                pixels[((y * w + x) * 4 + 3) as usize] as f32 / 255.0;
        }
    }
    let r = (pad / 2).max(1);
    for _ in 0..2 {
        blur(&mut mask, pw, ph, r, true);
        blur(&mut mask, pw, ph, r, false);
    }
    let mut out = vec![0u8; (pw * ph * 4) as usize];
    for y in 0..ph {
        for x in 0..pw {
            let i = (y * pw + x) as usize;
            let cover = (mask[i] * 5.0).min(1.0);
            let mut px = [halo[2], halo[1], halo[0], halo[3]].map(|c| c as f32 * cover);
            let (gx, gy) = (x - pad, y - pad);
            if gx >= 0 && gy >= 0 && gx < w && gy < h {
                let j = ((gy * w + gx) * 4) as usize;
                let a = pixels[j + 3] as f32 / 255.0;
                for (k, c) in px.iter_mut().enumerate() {
                    *c = pixels[j + k] as f32 + *c * (1.0 - a);
                }
            }
            out[i * 4..i * 4 + 4].copy_from_slice(&px.map(|c| c.round().min(255.0) as u8));
        }
    }
    (out, (pw, ph))
}

/// A box blur `r` px each way along rows (`across`) or columns, in place.
fn blur(mask: &mut [f32], w: i32, h: i32, r: i32, across: bool) {
    let (len, lines) = if across { (w, h) } else { (h, w) };
    let at = |line: i32, i: i32| {
        if across {
            (line * w + i) as usize
        } else {
            (i * w + line) as usize
        }
    };
    let mut row = vec![0f32; len as usize];
    let n = (2 * r + 1) as f32;
    for line in 0..lines {
        for i in 0..len {
            row[i as usize] = mask[at(line, i)];
        }
        let mut sum: f32 = (0..=r.min(len - 1)).map(|i| row[i as usize]).sum();
        for i in 0..len {
            mask[at(line, i)] = sum / n;
            if i + r + 1 < len {
                sum += row[(i + r + 1) as usize];
            }
            if i - r >= 0 {
                sum -= row[(i - r) as usize];
            }
        }
    }
}

/// A filled rounded rectangle (`radius` and `size` logical, `color` premultiplied RGBA).
pub(super) fn rounded(size: Size<i32, Logical>, radius: i32, color: [u8; 4], scale: f64) -> Label {
    let (w, h) = (
        ((size.w as f64 * scale).round() as i32).max(1),
        ((size.h as f64 * scale).round() as i32).max(1),
    );
    let pixels = rounded_pixels(w, h, radius as f64 * scale, color);
    let buffer = MemoryRenderBuffer::from_slice(
        &pixels,
        Fourcc::Argb8888,
        (w, h),
        1,
        Transform::Normal,
        None,
    );
    Label {
        buffer,
        pixels: (w, h),
        size,
        pad: 0,
    }
}

/// The outline of a rounded rectangle, `width` px wide, nothing inside it.
pub(super) fn ring(
    size: Size<i32, Logical>,
    radius: i32,
    width: i32,
    color: [u8; 4],
    scale: f64,
) -> Label {
    let (w, h) = (
        ((size.w as f64 * scale).round() as i32).max(1),
        ((size.h as f64 * scale).round() as i32).max(1),
    );
    let pixels = ring_pixels(w, h, radius, width, color, scale);
    let buffer = MemoryRenderBuffer::from_slice(
        &pixels,
        Fourcc::Argb8888,
        (w, h),
        1,
        Transform::Normal,
        None,
    );
    Label {
        buffer,
        pixels: (w, h),
        size,
        pad: 0,
    }
}

/// A ring's pixels, `w` by `h`, in BGRA.
fn ring_pixels(w: i32, h: i32, radius: i32, width: i32, color: [u8; 4], scale: f64) -> Vec<u8> {
    let (r, e) = (radius as f64 * scale, (width as f64 * scale).max(1.0));
    let outer = rounded_pixels(w, h, r, [255; 4]);
    let mut pixels = vec![0u8; (w * h * 4) as usize];
    for y in 0..h {
        for x in 0..w {
            let i = ((y * w + x) * 4) as usize;
            let inner = coverage(
                x as f64 - e,
                y as f64 - e,
                w as f64 - 2.0 * e,
                h as f64 - 2.0 * e,
                (r - e).max(0.0),
            );
            let c = (outer[i + 3] as f64 / 255.0 - inner).max(0.0);
            let [cr, cg, cb, ca] = color.map(|v| (v as f64 * c).round() as u8);
            pixels[i..i + 4].copy_from_slice(&[cb, cg, cr, ca]);
        }
    }
    pixels
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Corner {
    TopLeft,
    TopRight,
    BottomLeft,
    BottomRight,
}

/// A ring twice `radius` square, cut to `corner`'s quarter.
pub(super) fn ring_corner(
    corner: Corner,
    radius: i32,
    width: i32,
    color: [u8; 4],
    scale: f64,
) -> Label {
    let w = ((2 * radius) as f64 * scale).round().max(2.0) as i32;
    let h = w;
    let source = ring_pixels(w, h, radius, width, color, scale);
    let (qw, qh) = (w / 2, h / 2);
    let (x0, y0) = match corner {
        Corner::TopLeft => (0, 0),
        Corner::TopRight => (w - qw, 0),
        Corner::BottomLeft => (0, h - qh),
        Corner::BottomRight => (w - qw, h - qh),
    };
    let mut pixels = vec![0u8; (qw * qh * 4) as usize];
    for y in 0..qh {
        let from = (((y0 + y) * w + x0) * 4) as usize;
        pixels[(y * qw * 4) as usize..((y + 1) * qw * 4) as usize]
            .copy_from_slice(&source[from..from + (qw * 4) as usize]);
    }
    let buffer = MemoryRenderBuffer::from_slice(
        &pixels,
        Fourcc::Argb8888,
        (qw, qh),
        1,
        Transform::Normal,
        None,
    );
    Label {
        buffer,
        pixels: (qw, qh),
        size: (radius, radius).into(),
        pad: 0,
    }
}

/// How much of the pixel at (`x`, `y`) a rounded rectangle `w` by `h` from the origin covers.
fn coverage(x: f64, y: f64, w: f64, h: f64, r: f64) -> f64 {
    if w <= 0.0 || h <= 0.0 {
        return 0.0;
    }
    let (px, py) = (x + 0.5, y + 0.5);
    if px < 0.0 || py < 0.0 || px > w || py > h {
        return 0.0;
    }
    let r = r.min(w.min(h) / 2.0);
    let dx = (r - px).max(px - (w - r)).max(0.0);
    let dy = (r - py).max(py - (h - r)).max(0.0);
    (r + 0.5 - corner(dx, dy)).clamp(0.0, 1.0)
}

/// How far from the corner circle's middle: only the corners need the root, the edges and
/// the middle (most of a big shape) are a straight distance.
fn corner(dx: f64, dy: f64) -> f64 {
    if dx == 0.0 {
        dy
    } else if dy == 0.0 {
        dx
    } else {
        dx.hypot(dy)
    }
}

/// `w` by `h` Argb8888 pixels of a rounded rectangle with corners `radius` px.
fn rounded_pixels(w: i32, h: i32, radius: f64, color: [u8; 4]) -> Vec<u8> {
    let r = radius.min(w.min(h) as f64 / 2.0);
    let (wu, hu) = (w.max(0) as usize, h.max(0) as usize);
    let mut pixels = vec![0u8; wu * hu * 4];
    let outside = |p: f64, side: f64| (r - p).max(p - (side - r)).max(0.0);
    let tint = |coverage: f64| {
        let [cr, cg, cb, ca] = color.map(|c| (c as f64 * coverage).round() as u8);
        [cb, cg, cr, ca]
    };
    // Between the corners a row is one colour, and the rows between them are all the same.
    let dxs: Vec<f64> = (0..w).map(|x| outside(x as f64 + 0.5, w as f64)).collect();
    let middle = dxs
        .iter()
        .position(|&d| d == 0.0)
        .map(|a| (a, dxs.iter().rposition(|&d| d == 0.0).unwrap_or(a)));
    let mut straight: Option<usize> = None;
    for y in 0..hu {
        let dy = outside(y as f64 + 0.5, h as f64);
        let row = y * wu * 4;
        if dy == 0.0
            && let Some(first) = straight
        {
            pixels.copy_within(first..first + wu * 4, row);
            continue;
        }
        let mut last = (f64::NAN, [0u8; 4]);
        let mut x = 0;
        while x < wu {
            if let Some((a, b)) = middle.filter(|&(a, _)| x == a) {
                let coverage = (r + 0.5 - dy).clamp(0.0, 1.0);
                if coverage > 0.0 {
                    let px = tint(coverage);
                    pixels[row + a * 4..row + (b + 1) * 4]
                        .as_chunks_mut::<4>()
                        .0
                        .iter_mut()
                        .for_each(|p| p.copy_from_slice(&px));
                }
                x = b + 1;
                continue;
            }
            let coverage = (r + 0.5 - corner(dxs[x], dy)).clamp(0.0, 1.0);
            if coverage > 0.0 {
                if coverage != last.0 {
                    last = (coverage, tint(coverage));
                }
                pixels[row + x * 4..row + x * 4 + 4].copy_from_slice(&last.1);
            }
            x += 1;
        }
        if dy == 0.0 {
            straight = Some(row);
        }
    }
    pixels
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every pixel on its own, as the shape is defined.
    fn rounded_pixel_by_pixel(w: i32, h: i32, radius: f64, color: [u8; 4]) -> Vec<u8> {
        let r = radius.min(w.min(h) as f64 / 2.0);
        let mut pixels = vec![0u8; (w * h * 4) as usize];
        for y in 0..h {
            for x in 0..w {
                let (px, py) = (x as f64 + 0.5, y as f64 + 0.5);
                let dx = (r - px).max(px - (w as f64 - r)).max(0.0);
                let dy = (r - py).max(py - (h as f64 - r)).max(0.0);
                let coverage = (r + 0.5 - corner(dx, dy)).clamp(0.0, 1.0);
                let [cr, cg, cb, ca] = color.map(|c| (c as f64 * coverage).round() as u8);
                let i = ((y * w + x) * 4) as usize;
                pixels[i..i + 4].copy_from_slice(&[cb, cg, cr, ca]);
            }
        }
        pixels
    }

    #[test]
    fn a_rounded_shape_is_the_same_as_drawn_pixel_by_pixel() {
        let color = [200, 120, 40, 230];
        for (w, h, r) in [
            (1, 1, 0.0),
            (6, 6, 3.0),
            (40, 12, 6.0),
            (961, 36, 9.0),
            (37, 80, 12.5),
            (20, 20, 0.0),
            (5, 30, 40.0),
            (100, 3, 1.5),
        ] {
            assert_eq!(
                rounded_pixels(w, h, r, color),
                rounded_pixel_by_pixel(w, h, r, color),
                "{w}x{h} r{r}"
            );
        }
    }

    /// What `draw::rounded_slab` puts together: the ends of short shapes and a solid middle.
    #[test]
    fn a_rounded_shapes_ends_are_the_same_at_any_height() {
        let (w, r, color) = (40, 12.0, [33, 36, 41, 247]);
        let row = |p: &[u8], y: i32| p[(y * w * 4) as usize..((y + 1) * w * 4) as usize].to_vec();
        let top = rounded_pixels(w, 24, r, color);
        let bottom = rounded_pixels(w, 25, r, color);
        for h in [25, 26, 100] {
            let whole = rounded_pixels(w, h, r, color);
            for y in 0..12 {
                assert_eq!(row(&whole, y), row(&top, y), "top row {y} at {h}");
                assert_eq!(
                    row(&whole, h - 1 - y),
                    row(&bottom, 24 - y),
                    "bottom row {y} at {h}"
                );
            }
            for y in 12..h - 12 {
                assert!(
                    row(&whole, y).chunks(4).all(|p| p == [41, 36, 33, 247]),
                    "middle row {y} at {h} is solid"
                );
            }
        }
    }
}
