//! Xcursor themes installed on the system: their pictures at the size nearest the one wanted,
//! with the times they are shown.

use std::{path::PathBuf, time::Duration};

use xcursor::{CursorTheme, parser::parse_xcursor};

use crate::{
    art::Image,
    play::Timing,
    shape::{Icon, Shape},
};

pub struct Installed {
    theme: CursorTheme,
    /// The files read so far; none where the theme has no such cursor.
    read: Vec<(Icon, Vec<xcursor::parser::Image>)>,
}

/// Bigger than this, a file is not a cursor.
const MAX_BYTES: u64 = 32 * 1024 * 1024;

impl Installed {
    pub fn new(name: &str) -> Self {
        Self {
            theme: CursorTheme::load(name),
            read: Vec::new(),
        }
    }

    fn images(&mut self, icon: Icon) -> &[xcursor::parser::Image] {
        let at = match self.read.iter().position(|(i, _)| *i == icon) {
            Some(at) => at,
            None => {
                self.read.push((icon, self.load(icon).unwrap_or_default()));
                self.read.len() - 1
            }
        };
        &self.read[at].1
    }

    fn load(&self, icon: Icon) -> Option<Vec<xcursor::parser::Image>> {
        let path = [icon.name()]
            .into_iter()
            .chain(icon.alt_names().iter().copied())
            .chain(["default", "left_ptr"])
            .find_map(|n| self.theme.load_icon(n))?;
        if std::fs::metadata(&path).ok()?.len() > MAX_BYTES {
            return None;
        }
        parse_xcursor(&std::fs::read(path).ok()?)
    }

    /// The frames at the size nearest `px`.
    fn frames(&mut self, icon: Icon, px: u32) -> impl Iterator<Item = &xcursor::parser::Image> {
        let images = self.images(icon);
        let size = images
            .iter()
            .map(|i| i.size)
            .min_by_key(|s| s.abs_diff(px))
            .unwrap_or_default();
        images.iter().filter(move |i| i.size == size)
    }

    pub fn timing(&mut self, icon: Icon, px: u32) -> Timing {
        Timing {
            frames: self
                .frames(icon, px)
                .map(|i| Duration::from_millis(i.delay as u64))
                .collect(),
            busy: Shape::is_busy(icon),
            ..Timing::default()
        }
    }

    pub fn image(&mut self, icon: Icon, index: usize, px: u32) -> Option<Image> {
        let image = self.frames(icon, px).nth(index)?;
        (image.width > 0 && image.height > 0).then(|| Image {
            width: image.width,
            height: image.height,
            hotspot: [image.xhot, image.yhot],
            // The parser gives the file's own order: ARGB words, little-endian.
            rgba: image
                .pixels_rgba
                .as_chunks::<4>()
                .0
                .iter()
                .flat_map(|p| [p[2], p[1], p[0], p[3]])
                .collect(),
        })
    }
}

/// Folders icon and cursor themes are in, the person's own first.
fn icon_dirs() -> Vec<PathBuf> {
    if let Some(path) = std::env::var_os("XCURSOR_PATH") {
        return std::env::split_paths(&path).collect();
    }
    let mut dirs = vec![data_home().join("icons")];
    dirs.extend(std::env::home_dir().map(|h| h.join(".icons")));
    dirs.extend(
        subline_desktop::system_data_dirs()
            .into_iter()
            .map(|d| d.join("icons")),
    );
    dirs
}

/// `$XDG_DATA_HOME`.
pub fn data_home() -> PathBuf {
    let mut dir = subline_config::file::data_dir();
    dir.pop();
    dir
}

/// Whether `name` is a folder with cursors in it, in one of the folders of themes.
pub fn is_installed(name: &str) -> bool {
    is_theme_name(name) && icon_dirs().iter().any(|d| has_cursors(&d.join(name)))
}

/// A folder's own name, not a way elsewhere.
fn is_theme_name(name: &str) -> bool {
    !name.is_empty() && !name.starts_with('.') && !name.contains(['/', '\0'])
}

fn has_cursors(theme: &std::path::Path) -> bool {
    theme.join("cursors").is_dir()
}

/// Those installed, by folder name.
pub fn names() -> Vec<String> {
    let mut names: Vec<String> = icon_dirs()
        .iter()
        .filter_map(|d| std::fs::read_dir(d).ok())
        .flatten()
        .filter_map(|e| {
            let e = e.ok()?;
            let name = e.file_name().into_string().ok()?;
            (is_theme_name(&name) && has_cursors(&e.path())).then_some(name)
        })
        .collect();
    names.sort_by_key(|n| n.to_lowercase());
    names.dedup();
    names
}
