//! A Windows cursor scheme: `.cur` for a still shape, `.ani` for one that moves, and an
//! `install.inf` that adds the scheme from its right-click menu.

use std::{io, path::Path, time::Duration};

use super::{Export, on_canvas, straight};
use crate::{
    art::Image,
    shape::{Icon, WINDOWS},
};

/// The sides of the square canvases a file holds. Windows takes the one its own cursor size asks
/// for and stretches one that is smaller, so each is filled up with clear pixels.
const SIZES: [u32; 4] = [32, 48, 64, 96];
/// `.ani` counts time in sixtieths of a second.
const JIFFY: Duration = Duration::from_nanos(1_000_000_000 / 60);

pub fn write(export: &Export, dir: &Path) -> io::Result<()> {
    let mut files = Vec::new();
    for (role, icon) in WINDOWS {
        let sizes: Vec<Vec<(Image, Duration)>> = SIZES
            .iter()
            .map(|&side| canvases(export, icon, side))
            .collect();
        let count = sizes[0].len();
        let frame = |index: usize| {
            cur(&sizes
                .iter()
                .filter_map(|frames| frames.get(index).map(|(image, _)| image))
                .collect::<Vec<_>>())
        };
        let (name, data) = if count == 1 {
            (format!("{role}.cur"), frame(0))
        } else {
            let times: Vec<Duration> = sizes[0].iter().map(|(_, shown)| *shown).collect();
            let frames: Vec<Vec<u8>> = (0..count).map(frame).collect();
            (format!("{role}.ani"), ani(&frames, &times))
        };
        std::fs::write(dir.join(&name), data)?;
        files.push(name);
    }
    std::fs::write(
        dir.join("install.inf"),
        utf16(&inf(export.title(), export.name, &files)),
    )
}

/// `icon`'s frames on canvases `side` wide and tall: at the size Windows' own have on them (a
/// cursor of 24 on 32), or the largest below it that fits.
fn canvases(export: &Export, icon: Icon, side: u32) -> Vec<(Image, Duration)> {
    let mut frames = Vec::new();
    for px in (1..=side * 3 / 4).rev() {
        frames = export.frames(icon, px);
        if frames.iter().all(|(i, _)| i.width.max(i.height) <= side) {
            break;
        }
    }
    frames
        .into_iter()
        .map(|(image, shown)| (on_canvas(&image, side, side), shown))
        .collect()
}

/// Pictures of one cursor at several sizes, each a 32-bit bitmap with its mask.
fn cur(images: &[&Image]) -> Vec<u8> {
    let mut out = Vec::new();
    out.extend(
        [0u16, 2, images.len() as u16]
            .iter()
            .flat_map(|w| w.to_le_bytes()),
    );
    let bitmaps: Vec<Vec<u8>> = images.iter().map(|i| bitmap(i)).collect();
    let mut at = 6 + 16 * images.len() as u32;
    for (image, bitmap) in images.iter().zip(&bitmaps) {
        // 0 stands for 256.
        let side = |s: u32| if s >= 256 { 0 } else { s as u8 };
        out.extend([side(image.width), side(image.height), 0, 0]);
        out.extend(image.hotspot.iter().flat_map(|&h| (h as u16).to_le_bytes()));
        out.extend((bitmap.len() as u32).to_le_bytes());
        out.extend(at.to_le_bytes());
        at += bitmap.len() as u32;
    }
    out.extend(bitmaps.concat());
    out
}

fn bitmap(image: &Image) -> Vec<u8> {
    let (w, h) = (image.width as usize, image.height as usize);
    let pixels = straight(image);
    let mut out = Vec::new();
    out.extend(40u32.to_le_bytes());
    out.extend((w as i32).to_le_bytes());
    // The picture and its mask, one above the other.
    out.extend((2 * h as i32).to_le_bytes());
    out.extend([1u16, 32].iter().flat_map(|v| v.to_le_bytes()));
    out.extend([0u8; 24]);
    for row in pixels.chunks_exact(w).rev() {
        out.extend(row.iter().flat_map(|&[r, g, b, a]| [b, g, r, a]));
    }
    let mask_row = w.div_ceil(32) * 4;
    for row in pixels.chunks_exact(w).rev() {
        let mut bits = vec![0u8; mask_row];
        for (x, _) in row.iter().enumerate().filter(|(_, p)| p[3] == 0) {
            bits[x / 8] |= 0x80 >> (x % 8);
        }
        out.extend(bits);
    }
    out
}

fn chunk(id: &[u8; 4], data: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(data.len() + 9);
    out.extend(id);
    out.extend((data.len() as u32).to_le_bytes());
    out.extend(data);
    if !data.len().is_multiple_of(2) {
        out.push(0);
    }
    out
}

fn ani(frames: &[Vec<u8>], times: &[Duration]) -> Vec<u8> {
    let jiffies: Vec<u32> = times
        .iter()
        .map(|t| ((t.as_secs_f64() / JIFFY.as_secs_f64()).round() as u32).max(1))
        .collect();
    let count = frames.len() as u32;
    // Size, frames, steps, then 0 for what icons say themselves, the usual time, "icons within".
    let header = [36, count, count, 0, 0, 0, 0, jiffies[0], 1];
    let words = |words: &[u32]| {
        words
            .iter()
            .flat_map(|w| w.to_le_bytes())
            .collect::<Vec<u8>>()
    };
    let mut list = b"fram".to_vec();
    for frame in frames {
        list.extend(chunk(b"icon", frame));
    }
    let mut body = b"ACON".to_vec();
    body.extend(chunk(b"anih", &words(&header)));
    body.extend(chunk(b"rate", &words(&jiffies)));
    body.extend(chunk(b"LIST", &list));
    chunk(b"RIFF", &body)
}

/// The scheme's name for people, and `name` for its folder under `Windows\Cursors`.
fn inf(title: &str, name: &str, files: &[String]) -> String {
    let title: String = title.chars().filter(|c| !"\"%,;".contains(*c)).collect();
    let paths: Vec<String> = files
        .iter()
        .map(|f| format!("%10%\\Cursors\\subline-{name}\\{f}"))
        .collect();
    let values: Vec<String> = WINDOWS
        .iter()
        .zip(&paths)
        .map(|((role, _), path)| {
            format!("HKCU,\"Control Panel\\Cursors\",{role},0x00020000,\"{path}\"")
        })
        .collect();
    [
        "[Version]",
        "signature=\"$CHICAGO$\"",
        "",
        "[DefaultInstall]",
        "CopyFiles=Files",
        "AddReg=Scheme",
        "",
        "[DestinationDirs]",
        &format!("Files=10,\"Cursors\\subline-{name}\""),
        "",
        "[Scheme]",
        &format!(
            "HKCU,\"Control Panel\\Cursors\\Schemes\",\"{title}\",0x00020000,\"{}\"",
            paths.join(",")
        ),
        &format!("HKCU,\"Control Panel\\Cursors\",,0x00020000,\"{title}\""),
        &values.join("\r\n"),
        "",
        "[Files]",
        &files.join("\r\n"),
        "",
        "[SourceDisksNames]",
        "1=\"Cursors\"",
        "",
        "[SourceDisksFiles]",
        &files
            .iter()
            .map(|f| format!("{f}=1"))
            .collect::<Vec<_>>()
            .join("\r\n"),
        "",
    ]
    .join("\r\n")
}

/// Setup files in other scripts than the system's own are read as UTF-16 with its mark.
fn utf16(text: &str) -> Vec<u8> {
    std::iter::once(0xfeff)
        .chain(text.encode_utf16())
        .flat_map(u16::to_le_bytes)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn word(data: &[u8], at: usize) -> u32 {
        u32::from_le_bytes(data[at..at + 4].try_into().unwrap())
    }

    fn image(side: u32) -> Image {
        Image {
            width: side,
            height: side,
            hotspot: [1, 2],
            rgba: [64, 0, 0, 128].repeat((side * side) as usize),
        }
    }

    #[test]
    fn a_cur_says_where_each_size_is() {
        let (a, b) = (image(3), image(5));
        let data = cur(&[&a, &b]);
        assert_eq!(data[..6], [0, 0, 2, 0, 2, 0]);
        assert_eq!(data[6..14], [3, 3, 0, 0, 1, 0, 2, 0]);
        let (len, at) = (word(&data, 30) as usize, word(&data, 34) as usize);
        assert_eq!(at + len, data.len());
        assert_eq!(len, 40 + 5 * 5 * 4 + 5 * 4);
        assert_eq!(word(&data, at + 8), 10, "the picture and its mask");
        assert_eq!(data[at + 40..at + 44], [0, 0, 128, 128], "straight alpha");
    }

    #[test]
    fn a_picture_keeps_its_size_on_a_canvas() {
        let on = on_canvas(&image(2), 4, 4);
        assert_eq!((on.width, on.height, on.hotspot), (4, 4, [1, 2]));
        let clear: Vec<bool> = on
            .rgba
            .as_chunks::<4>()
            .0
            .iter()
            .map(|p| p[3] == 0)
            .collect();
        assert_eq!(clear[..8], [false, false, true, true].repeat(2));
        assert!(clear[8..].iter().all(|c| *c));
    }

    #[test]
    fn every_theme_fits_its_canvas() {
        for &name in crate::builtin::BUILT_IN {
            let theme = crate::builtin::built_in(name).unwrap();
            let export = Export {
                name,
                theme: &theme,
                colours: crate::Colours::default(),
            };
            for (role, icon) in WINDOWS {
                let whole = export.frames(icon, 24);
                assert!(
                    whole.iter().all(|(i, _)| i.width.max(i.height) <= SIZES[0]),
                    "{name}: {role}"
                );
            }
        }
    }

    #[test]
    fn an_ani_is_a_whole_riff() {
        let frame = cur(&[&image(3)]);
        let data = ani(
            &[frame.clone(), frame],
            &[Duration::from_secs(4), Duration::from_millis(100)],
        );
        assert_eq!(&data[..4], b"RIFF");
        assert_eq!(word(&data, 4) as usize, data.len() - 8);
        assert_eq!(&data[8..16], b"ACONanih");
        assert_eq!((word(&data, 24), word(&data, 28)), (2, 2));
        assert_eq!(&data[56..60], b"rate");
        assert_eq!((word(&data, 64), word(&data, 68)), (240, 6));
    }

    #[test]
    fn the_inf_names_each_role_once() {
        let files: Vec<String> = WINDOWS.iter().map(|(r, _)| format!("{r}.cur")).collect();
        let text = inf("도트 \"고양이\"", "cat", &files);
        assert!(text.contains(
            "Schemes\",\"도트 고양이\",0x00020000,\"%10%\\Cursors\\subline-cat\\Arrow.cur,"
        ));
        assert_eq!(text.matches("Hand.cur=1").count(), 1);
        assert_eq!(utf16(&text)[..4], [0xff, 0xfe, b'[', 0]);
    }
}
