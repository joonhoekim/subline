//! A `.cape` for Mousecape on macOS: a property list with each cursor's frames one below the
//! other as PNG, at one and two pixels a point. A cape has one time for all of a cursor's frames
//! and 24 of them at most, so only shapes at work move.

use std::{fmt::Write, io, path::Path};

use super::{Export, on_canvas};
use crate::{
    art::Image,
    shape::{SHAPES, Shape},
};

/// A cursor of the usual size: at it and at twice it whole pixels of the usual 24 units stay so.
const POINTS: u32 = 24;
const MAX_FRAMES: usize = 24;

pub fn write(export: &Export, dir: &Path) -> io::Result<()> {
    std::fs::write(
        dir.join(format!("subline-{}.cape", export.name)),
        cape(export)?,
    )
}

fn cape(export: &Export) -> io::Result<String> {
    let mut cursors = String::new();
    for shape in SHAPES.iter().filter(|s| !s.mac.is_empty()) {
        let cursor = cursor(export, shape)?;
        for name in shape.mac {
            let _ = write!(cursors, "<key>{name}</key>{cursor}");
        }
    }
    Ok(format!(
        concat!(
            "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n",
            "<!DOCTYPE plist PUBLIC \"-//Apple//DTD PLIST 1.0//EN\" ",
            "\"http://www.apple.com/DTDs/PropertyList-1.0.dtd\">\n",
            "<plist version=\"1.0\"><dict>",
            "<key>Author</key><string>subline</string>",
            "<key>CapeName</key><string>{title}</string>",
            "<key>CapeVersion</key><real>1</real>",
            "<key>Cloud</key><false/>",
            "<key>HiDPI</key><true/>",
            "<key>Identifier</key><string>subline.{name}</string>",
            "<key>MinimumVersion</key><real>2</real>",
            "<key>Version</key><real>2</real>",
            "<key>Cursors</key><dict>{cursors}</dict>",
            "</dict></plist>\n"
        ),
        title = escaped(export.title()),
        name = export.name,
        cursors = cursors,
    ))
}

fn cursor(export: &Export, shape: &Shape) -> io::Result<String> {
    let moves = Shape::is_busy(shape.icon);
    let one = export.frames(shape.icon, POINTS);
    let count = if moves { one.len().min(MAX_FRAMES) } else { 1 };
    let shown: f64 = one[..count]
        .iter()
        .map(|(_, shown)| shown.as_secs_f64())
        .sum::<f64>()
        / count as f64;
    let first = &one[0].0;
    let mut pictures = String::new();
    let small: Vec<Image> = one.iter().take(count).map(|(i, _)| i.clone()).collect();
    let large: Vec<Image> = export
        .frames(shape.icon, 2 * POINTS)
        .iter()
        .zip(&small)
        .map(|((large, _), small)| twice(small, large))
        .collect();
    for frames in [&small, &large] {
        let _ = write!(pictures, "<data>{}</data>", base64(&png(frames)?));
    }
    Ok(format!(
        concat!(
            "<dict><key>FrameCount</key><integer>{count}</integer>",
            "<key>FrameDuration</key><real>{shown}</real>",
            "<key>HotSpotX</key><real>{x}</real><key>HotSpotY</key><real>{y}</real>",
            "<key>PointsWide</key><real>{wide}</real><key>PointsHigh</key><real>{high}</real>",
            "<key>Representations</key><array>{pictures}</array></dict>"
        ),
        count = count,
        shown = if moves { shown } else { 1.0 },
        x = first.hotspot[0],
        y = first.hotspot[1],
        wide = first.width,
        high = first.height,
        pictures = pictures,
    ))
}

/// The picture for two pixels a point: exactly twice as wide and tall as `small`, which `large` is
/// but for a rounded pixel; one whose pixels grew otherwise is `small` with its pixels doubled.
fn twice(small: &Image, large: &Image) -> Image {
    let (width, height) = (2 * small.width, 2 * small.height);
    let near = |to: u32, from: u32| from <= to && to - from <= 1;
    if near(width, large.width) && near(height, large.height) {
        return on_canvas(large, width, height);
    }
    let at = |x: u32, y: u32| ((y * small.width + x) * 4) as usize;
    Image {
        width,
        height,
        hotspot: small.hotspot.map(|h| 2 * h),
        rgba: (0..height)
            .flat_map(|y| (0..width).map(move |x| at(x / 2, y / 2)))
            .flat_map(|at| small.rgba[at..at + 4].iter().copied())
            .collect(),
    }
}

/// The frames one below the other.
fn png(frames: &[Image]) -> io::Result<Vec<u8>> {
    let mut out = Vec::new();
    let mut encoder = png::Encoder::new(
        &mut out,
        frames[0].width,
        frames.iter().map(|f| f.height).sum(),
    );
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    let pixels: Vec<u8> = frames.iter().flat_map(super::straight).flatten().collect();
    let mut writer = encoder.write_header().map_err(io::Error::other)?;
    writer.write_image_data(&pixels).map_err(io::Error::other)?;
    writer.finish().map_err(io::Error::other)?;
    Ok(out)
}

fn escaped(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

fn base64(data: &[u8]) -> String {
    const LETTERS: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(data.len().div_ceil(3) * 4);
    for three in data.chunks(3) {
        let mut bits = [0u8; 4];
        bits[1..=three.len()].copy_from_slice(three);
        let bits = u32::from_be_bytes(bits);
        for i in 0..4 {
            out.push(if i <= three.len() {
                LETTERS[(bits >> (18 - 6 * i)) as usize & 63] as char
            } else {
                '='
            });
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Colours, builtin::built_in};

    #[test]
    fn base64_as_everyone_writes_it() {
        for (text, coded) in [("", ""), ("f", "Zg=="), ("fo", "Zm8="), ("foo", "Zm9v")] {
            assert_eq!(base64(text.as_bytes()), coded);
        }
    }

    #[test]
    fn the_second_picture_is_twice_the_first() {
        for &name in crate::builtin::BUILT_IN {
            let theme = built_in(name).unwrap();
            let export = Export {
                name,
                theme: &theme,
                colours: Colours::default(),
            };
            for shape in SHAPES {
                let sizes = [POINTS, 2 * POINTS].map(|px| export.frames(shape.icon, px));
                let (small, large) = (&sizes[0][0].0, &sizes[1][0].0);
                let two = twice(small, large);
                assert_eq!(
                    (two.width, two.height),
                    (2 * small.width, 2 * small.height),
                    "{name}"
                );
                assert_eq!(two.rgba.len() as u32, two.width * two.height * 4);
                assert!(
                    large.width.abs_diff(two.width) <= 1,
                    "{name} drawn, not doubled"
                );
            }
        }
    }

    #[test]
    fn a_cape_has_the_arrow_and_moves_only_what_is_at_work() {
        let theme = built_in("pixel").unwrap();
        let cape = cape(&Export {
            name: "pixel",
            theme: &theme,
            colours: Colours::default(),
        })
        .unwrap();
        let of = |name: &str| {
            let from = cape.find(&format!("<key>{name}</key>")).unwrap();
            &cape[from..from + 200]
        };
        assert!(of("com.apple.coregraphics.Arrow").contains("<integer>1</integer>"));
        assert!(!of("com.apple.coregraphics.Wait").contains("<integer>1</integer>"));
    }
}
