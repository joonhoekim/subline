use zbus::zvariant::Value;

use crate::icons::Icon;

/// px; enough for the icon at 3×.
pub(super) const IMAGE_KEPT: u32 = 128;

/// Premultiplied B, G, R, A, `w` by `h`.
pub(super) type Pixels = (Vec<u8>, u32, u32);

pub(super) struct NoteImage {
    pub(super) pixels: Pixels,
    /// Shrunk for the icon at the last size drawn (device px).
    pub(super) shown: Option<(u32, Icon)>,
}

impl NoteImage {
    pub(super) fn at(&mut self, px: u32) -> &Icon {
        if self.shown.as_ref().is_none_or(|(at, _)| *at != px) {
            let (pixels, w, h) = &self.pixels;
            let (bgra, w, h) = shrink(pixels, *w, *h, px);
            self.shown = Some((px, Icon::from_pixels(&bgra, w, h)));
        }
        &self.shown.as_ref().unwrap().1
    }
}

/// The spec's (iiibiiay) image: width, height, rowstride, has_alpha, bits_per_sample, channels, data.
pub(super) fn image_data(value: &Value) -> Option<NoteImage> {
    let (w, h, stride, alpha, bits, channels, data) = <(i32, i32, i32, bool, i32, i32, Vec<u8>)>::try_from(value).ok()?;
    let (pixels, w, h) = image_pixels(w, h, stride, alpha, bits, channels, &data)?;
    Some(NoteImage { pixels: shrink(&pixels, w, h, IMAGE_KEPT), shown: None })
}

pub(super) fn image_pixels(w: i32, h: i32, stride: i32, alpha: bool, bits: i32, channels: i32, data: &[u8]) -> Option<Pixels> {
    let (w, h, stride, n) = (usize::try_from(w).ok()?, usize::try_from(h).ok()?, usize::try_from(stride).ok()?, usize::try_from(channels).ok()?);
    if bits != 8 || n != if alpha { 4 } else { 3 } || w == 0 || h == 0 || stride < w * n || data.len() < (h - 1) * stride + w * n {
        return None;
    }
    let mut out = Vec::with_capacity(w * h * 4);
    for row in data.chunks(stride).take(h) {
        for p in row[..w * n].chunks_exact(n) {
            let a = if alpha { p[3] as u32 } else { 255 };
            out.extend_from_slice(&[(p[2] as u32 * a / 255) as u8, (p[1] as u32 * a / 255) as u8, (p[0] as u32 * a / 255) as u8, a as u8]);
        }
    }
    Some((out, w as u32, h as u32))
}

pub(super) fn shrink(pixels: &[u8], w: u32, h: u32, px: u32) -> Pixels {
    if w.max(h) <= px {
        return (pixels.to_vec(), w, h);
    }
    let k = px as f64 / w.max(h) as f64;
    let (nw, nh) = (((w as f64 * k).round() as u32).max(1), ((h as f64 * k).round() as u32).max(1));
    let mut out = Vec::with_capacity((nw * nh * 4) as usize);
    for y in 0..nh {
        let (y0, y1) = (y * h / nh, ((y + 1) * h / nh).max(y * h / nh + 1));
        for x in 0..nw {
            let (x0, x1) = (x * w / nw, ((x + 1) * w / nw).max(x * w / nw + 1));
            let mut sum = [0u32; 4];
            for sy in y0..y1 {
                for sx in x0..x1 {
                    let i = ((sy * w + sx) * 4) as usize;
                    for c in 0..4 {
                        sum[c] += pixels[i + c] as u32;
                    }
                }
            }
            let count = (y1 - y0) * (x1 - x0);
            out.extend(sum.map(|s| ((s + count / 2) / count) as u8));
        }
    }
    (out, nw, nh)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn image_data_becomes_premultiplied_argb() {
        // RGBA, half-transparent red then opaque blue on a row; green and clear below.
        let rgba = [255, 0, 0, 128, 0, 0, 255, 255, 0, 255, 0, 255, 9, 9, 9, 0];
        let (px, w, h) = image_pixels(2, 2, 8, true, 8, 4, &rgba).unwrap();
        assert_eq!((w, h), (2, 2));
        assert_eq!(px, [0, 0, 128, 128, 255, 0, 0, 255, 0, 255, 0, 255, 0, 0, 0, 0]);
        // RGB rows padded to 8 bytes.
        let rgb = [10, 20, 30, 40, 50, 60, 0, 0, 70, 80, 90, 100, 110, 120, 0, 0];
        let (px, _, _) = image_pixels(2, 2, 8, false, 8, 3, &rgb).unwrap();
        assert_eq!(px[..8], [30, 20, 10, 255, 60, 50, 40, 255]);
        assert_eq!(px[8..], [90, 80, 70, 255, 120, 110, 100, 255]);
        assert!(image_pixels(2, 2, 8, false, 8, 4, &rgb).is_none(), "channels must match alpha");
        assert!(image_pixels(2, 2, 8, true, 8, 4, &rgba[..12]).is_none(), "short data");
        assert!(image_pixels(2, 2, 8, true, 16, 4, &rgba).is_none(), "8 bits a sample only");
    }

    #[test]
    fn large_images_shrink_by_averaging() {
        let px: Vec<u8> = [[0u8, 0, 0, 255], [200, 100, 50, 255], [100, 100, 100, 255], [100, 100, 100, 255]].concat();
        let (out, w, h) = shrink(&px, 4, 1, 2);
        assert_eq!((w, h), (2, 1));
        assert_eq!(out, [100, 50, 25, 255, 100, 100, 100, 255]);
        assert_eq!(shrink(&px, 4, 1, 8), (px.clone(), 4, 1), "small enough stays");
    }
}
