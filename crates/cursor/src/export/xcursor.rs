//! An Xcursor theme: `index.theme` and `cursors/`, a file for each shape and links from the
//! other names programs ask for.

use std::{io, os::unix::fs::symlink, path::Path};

use super::Export;
use crate::{
    art::{Colours, Image},
    installed,
    pick::exported_name,
    shape::{SHAPES, Shape},
    theme::Theme,
};

/// The sizes programs ask for at the usual scales.
const SIZES: [u32; 6] = [24, 32, 48, 64, 72, 96];

const MAGIC: &[u8; 4] = b"Xcur";
const FILE_HEADER: u32 = 16;
const TOC_ENTRY: u32 = 12;
const IMAGE: u32 = 0xfffd_0002;
const IMAGE_HEADER: u32 = 36;

pub fn write(export: &Export, dir: &Path) -> io::Result<()> {
    let cursors = dir.join("cursors");
    std::fs::create_dir_all(&cursors)?;
    std::fs::write(
        dir.join("index.theme"),
        format!(
            "[Icon Theme]\nName={}\nComment={MADE_FOR}{}\n",
            export.title(),
            export.name
        ),
    )?;
    for shape in SHAPES {
        std::fs::write(cursors.join(shape.icon.name()), file(export, shape))?;
    }
    for (name, target) in links() {
        let link = cursors.join(name);
        match std::fs::remove_file(&link) {
            Err(err) if err.kind() != io::ErrorKind::NotFound => return Err(err),
            _ => symlink(target, link)?,
        }
    }
    Ok(())
}

/// Other names of the shapes, the first shape to claim one having it.
fn links() -> Vec<(&'static str, &'static str)> {
    let mut links: Vec<(&str, &str)> = Vec::new();
    for shape in SHAPES {
        for name in shape.icon.alt_names().iter().chain(shape.x11) {
            let taken =
                Shape::named(name).is_some() || links.iter().any(|(taken, _)| taken == name);
            if !taken {
                links.push((name, shape.icon.name()));
            }
        }
    }
    links
}

fn file(export: &Export, shape: &Shape) -> Vec<u8> {
    let images: Vec<(u32, Image, u32)> = SIZES
        .iter()
        .flat_map(|&size| {
            export
                .frames(shape.icon, size)
                .into_iter()
                .map(move |(image, shown)| (size, image, shown.as_millis() as u32))
        })
        .collect();
    let mut out = Vec::new();
    let put = |out: &mut Vec<u8>, words: &[u32]| {
        out.extend(words.iter().flat_map(|w| w.to_le_bytes()));
    };
    out.extend(MAGIC);
    put(&mut out, &[FILE_HEADER, 0x1_0000, images.len() as u32]);
    let mut at = FILE_HEADER + TOC_ENTRY * images.len() as u32;
    for (size, image, _) in &images {
        put(&mut out, &[IMAGE, *size, at]);
        at += IMAGE_HEADER + image.rgba.len() as u32;
    }
    for (size, image, shown) in &images {
        put(
            &mut out,
            &[
                IMAGE_HEADER,
                IMAGE,
                *size,
                1,
                image.width,
                image.height,
                image.hotspot[0],
                image.hotspot[1],
                *shown,
            ],
        );
        // ARGB words, little-endian.
        out.extend(
            image
                .rgba
                .as_chunks::<4>()
                .0
                .iter()
                .flat_map(|p| [p[2], p[1], p[0], p[3]]),
        );
    }
    out
}

/// In the `index.theme` of what is written here, so that only that is ever replaced.
const MADE_FOR: &str = "Written by subline from its cursor theme ";

/// Writes `theme` where programs look for cursor themes, in place of what was written there
/// before, and gives the name it has to them. A folder of that name subline did not write stays.
pub fn write_for_apps(name: &str, theme: &Theme, colours: Colours) -> io::Result<String> {
    let as_named = exported_name(name);
    let icons = installed::data_home().join("icons");
    let dir = icons.join(&as_named);
    if dir.symlink_metadata().is_ok() && !is_ours(&dir) {
        return Err(io::Error::other(format!(
            "{} is not subline's to replace",
            dir.display()
        )));
    }
    let (fresh, old) = (
        icons.join(format!(".{as_named}.new")),
        icons.join(format!(".{as_named}.old")),
    );
    remove(&fresh)?;
    remove(&old)?;
    let written = Export {
        name,
        theme,
        colours,
    }
    .write(super::Form::Xcursor, &fresh)
    .and_then(|()| swap(&fresh, &dir, &old));
    if written.is_err() {
        let _ = remove(&fresh);
    }
    written.map(|()| as_named)
}

/// Puts `fresh` in `dir`'s place, whole at every moment but the one between two renames, so that
/// being stopped halfway leaves nothing that cannot be replaced again.
fn swap(fresh: &Path, dir: &Path, old: &Path) -> io::Result<()> {
    let had = dir.symlink_metadata().is_ok();
    if had {
        std::fs::rename(dir, old)?;
    }
    if let Err(err) = std::fs::rename(fresh, dir) {
        if had {
            std::fs::rename(old, dir)?;
        }
        return Err(err);
    }
    remove(old)
}

fn remove(dir: &Path) -> io::Result<()> {
    match std::fs::remove_dir_all(dir) {
        Err(err) if err.kind() != io::ErrorKind::NotFound => Err(err),
        _ => Ok(()),
    }
}

fn is_ours(dir: &Path) -> bool {
    std::fs::read_to_string(dir.join("index.theme")).is_ok_and(|t| t.contains(MADE_FOR))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Icon, builtin::built_in};

    #[test]
    fn a_reader_reads_back_what_is_written() {
        let theme = built_in("pixel").unwrap();
        let export = Export {
            name: "pixel",
            theme: &theme,
            colours: Colours::default(),
        };
        let file = file(&export, Shape::of(Icon::Wait));
        let images = xcursor::parser::parse_xcursor(&file).unwrap();
        let frames = theme.timing(Icon::Wait).frames;
        assert_eq!(images.len(), SIZES.len() * frames.len());
        let own = export.frames(Icon::Wait, 48);
        let read: Vec<_> = images.iter().filter(|i| i.size == 48).collect();
        for ((image, shown), read) in own.iter().zip(read) {
            let bgra = image
                .rgba
                .as_chunks::<4>()
                .0
                .iter()
                .flat_map(|p| [p[2], p[1], p[0], p[3]]);
            assert!(read.pixels_rgba.iter().copied().eq(bgra));
            assert_eq!([read.xhot, read.yhot], image.hotspot);
            assert_eq!(read.delay as u128, shown.as_millis());
        }
    }

    #[test]
    fn no_link_hides_a_shape() {
        let links = links();
        for (name, target) in &links {
            assert!(Shape::named(name).is_none(), "{name}");
            assert!(Shape::named(target).is_some(), "{target}");
        }
        assert!(links.contains(&("left_ptr", "default")));
        assert!(links.contains(&("xterm", "text")));
        assert!(links.contains(&("watch", "wait")));
    }
}
