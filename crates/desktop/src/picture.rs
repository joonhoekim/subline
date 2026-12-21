//! Pictures the shell shows that apps hand over: raw pixels (notification image-data) and files
//! (album art), as premultiplied pixels, shrunk to what is drawn.

use std::path::{Path, PathBuf};

/// Premultiplied B, G, R, A, `w` by `h`.
pub type Pixels = (Vec<u8>, u32, u32);

/// 8-bit RGB or RGBA rows, `stride` bytes apart.
pub fn image_pixels(
    w: i32,
    h: i32,
    stride: i32,
    alpha: bool,
    bits: i32,
    channels: i32,
    data: &[u8],
) -> Option<Pixels> {
    let (w, h, stride, n) = (
        usize::try_from(w).ok()?,
        usize::try_from(h).ok()?,
        usize::try_from(stride).ok()?,
        usize::try_from(channels).ok()?,
    );
    if bits != 8
        || n != if alpha { 4 } else { 3 }
        || w == 0
        || h == 0
        || stride < w * n
        || data.len() < (h - 1) * stride + w * n
    {
        return None;
    }
    let mut out = Vec::with_capacity(w * h * 4);
    for row in data.chunks(stride).take(h) {
        for p in row[..w * n].chunks_exact(n) {
            let a = if alpha { p[3] as u32 } else { 255 };
            out.extend_from_slice(&[
                (p[2] as u32 * a / 255) as u8,
                (p[1] as u32 * a / 255) as u8,
                (p[0] as u32 * a / 255) as u8,
                a as u8,
            ]);
        }
    }
    Some((out, w as u32, h as u32))
}

/// StatusNotifierItem's pixmap: ARGB32 in network byte order (A, R, G, B), straight alpha.
pub fn argb32_pixels(w: i32, h: i32, data: &[u8]) -> Option<Pixels> {
    let (w, h) = (usize::try_from(w).ok()?, usize::try_from(h).ok()?);
    if w == 0 || h == 0 || data.len() < w * h * 4 {
        return None;
    }
    let out = data[..w * h * 4]
        .as_chunks::<4>()
        .0
        .iter()
        .flat_map(|p| {
            let a = p[0] as u32;
            [
                (p[3] as u32 * a / 255) as u8,
                (p[2] as u32 * a / 255) as u8,
                (p[1] as u32 * a / 255) as u8,
                p[0],
            ]
        })
        .collect();
    Some((out, w as u32, h as u32))
}

/// Down to `px` on the longer side by averaging; smaller pictures stay as they are.
pub fn shrink(pixels: &[u8], w: u32, h: u32, px: u32) -> Pixels {
    if w.max(h) <= px {
        return (pixels.to_vec(), w, h);
    }
    let k = px as f64 / w.max(h) as f64;
    let (nw, nh) = (
        ((w as f64 * k).round() as u32).max(1),
        ((h as f64 * k).round() as u32).max(1),
    );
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

/// A local path from a file:// URL or a plain path; other schemes (http art) are not fetched.
pub fn local_path(url: &str) -> Option<PathBuf> {
    let path = match url.strip_prefix("file://") {
        Some(rest) => rest.strip_prefix("localhost").unwrap_or(rest),
        None if url.starts_with('/') => url,
        None => return None,
    };
    let bytes = path.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        match (
            bytes[i],
            path.get(i + 1..i + 3)
                .and_then(|h| u8::from_str_radix(h, 16).ok()),
        ) {
            (b'%', Some(byte)) => {
                out.push(byte);
                i += 3;
            }
            (b, _) => {
                out.push(b);
                i += 1;
            }
        }
    }
    use std::os::unix::ffi::OsStringExt;
    Some(PathBuf::from(std::ffi::OsString::from_vec(out)))
}

/// A PNG, JPEG or WebP file at `url`, at most `px` on its longer side. Slow: off the frame path.
pub fn open(url: &str, px: u32) -> Option<Pixels> {
    open_file(&local_path(url)?, px)
}

/// What a picture may take to decode: past it, it is not shown.
const MAX_DECODE: u64 = 128 * 1024 * 1024;

/// A PNG, JPEG or WebP file, at most `px` on its longer side. Slow: off the frame path.
pub fn open_file(path: &Path, px: u32) -> Option<Pixels> {
    let decoded = image::ImageReader::open(path)
        .and_then(|r| r.with_guessed_format())
        .map_err(image::ImageError::IoError)
        .and_then(|mut reader| {
            let mut limits = image::Limits::default();
            limits.max_alloc = Some(MAX_DECODE);
            reader.limits(limits);
            reader.decode()
        });
    let image = decoded
        .inspect_err(|err| tracing::debug!(%err, path = %path.display(), "picture"))
        .ok()?;
    shrunk(image, px)
}

/// Made small first, then turned into the shell's pixels: no copy at the full size.
fn shrunk(image: image::DynamicImage, px: u32) -> Option<Pixels> {
    let image = if image.width().max(image.height()) > px {
        image.thumbnail(px, px)
    } else {
        image
    };
    let image = image.into_rgba8();
    let (w, h) = image.dimensions();
    let (pixels, w, h) =
        image_pixels(w as i32, h as i32, w as i32 * 4, true, 8, 4, image.as_raw())?;
    Some(shrink(&pixels, w, h, px))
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
        assert_eq!(
            px,
            [0, 0, 128, 128, 255, 0, 0, 255, 0, 255, 0, 255, 0, 0, 0, 0]
        );
        // RGB rows padded to 8 bytes.
        let rgb = [
            10, 20, 30, 40, 50, 60, 0, 0, 70, 80, 90, 100, 110, 120, 0, 0,
        ];
        let (px, _, _) = image_pixels(2, 2, 8, false, 8, 3, &rgb).unwrap();
        assert_eq!(px[..8], [30, 20, 10, 255, 60, 50, 40, 255]);
        assert_eq!(px[8..], [90, 80, 70, 255, 120, 110, 100, 255]);
        assert!(
            image_pixels(2, 2, 8, false, 8, 4, &rgb).is_none(),
            "channels must match alpha"
        );
        assert!(
            image_pixels(2, 2, 8, true, 8, 4, &rgba[..12]).is_none(),
            "short data"
        );
        assert!(
            image_pixels(2, 2, 8, true, 16, 4, &rgba).is_none(),
            "8 bits a sample only"
        );
    }

    #[test]
    fn network_order_argb_becomes_premultiplied_bgra() {
        let argb = [255, 255, 0, 0, 128, 0, 0, 255, 0, 9, 9, 9, 255, 10, 20, 30];
        let (px, w, h) = argb32_pixels(2, 2, &argb).unwrap();
        assert_eq!((w, h), (2, 2));
        assert_eq!(
            px,
            [0, 0, 255, 255, 128, 0, 0, 128, 0, 0, 0, 0, 30, 20, 10, 255]
        );
        assert!(argb32_pixels(2, 2, &argb[..12]).is_none(), "short data");
        assert!(argb32_pixels(0, 2, &argb).is_none());
    }

    #[test]
    fn large_images_shrink_by_averaging() {
        let px: Vec<u8> = [
            [0u8, 0, 0, 255],
            [200, 100, 50, 255],
            [100, 100, 100, 255],
            [100, 100, 100, 255],
        ]
        .concat();
        let (out, w, h) = shrink(&px, 4, 1, 2);
        assert_eq!((w, h), (2, 1));
        assert_eq!(out, [100, 50, 25, 255, 100, 100, 100, 255]);
        assert_eq!(
            shrink(&px, 4, 1, 8),
            (px.clone(), 4, 1),
            "small enough stays"
        );
    }

    #[test]
    fn file_urls() {
        assert_eq!(
            local_path("file:///home/a/My%20Art.png"),
            Some(PathBuf::from("/home/a/My Art.png"))
        );
        assert_eq!(
            local_path("file://localhost/tmp/x.jpg"),
            Some(PathBuf::from("/tmp/x.jpg"))
        );
        assert_eq!(
            local_path("/tmp/100%.png"),
            Some(PathBuf::from("/tmp/100%.png"))
        );
        assert_eq!(local_path("https://example.com/a.png"), None);
    }

    #[test]
    fn files_decode_shrunk() {
        let dir = std::env::temp_dir().join(format!("subline-picture-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("art.png");
        image::RgbaImage::from_pixel(8, 4, image::Rgba([255, 0, 0, 255]))
            .save(&path)
            .unwrap();
        let (px, w, h) = open(&format!("file://{}", path.display()), 4).unwrap();
        assert_eq!((w, h), (4, 2));
        assert_eq!(px[..4], [0, 0, 255, 255]);
        assert!(open("file:///no/such.png", 4).is_none());
        let _ = std::fs::remove_dir_all(dir);
    }
}
