//! Writing a theme out in the forms other programs and systems read. None of them can tell
//! whether the pointer moves, so a shape that is not at work holds its first frame between turns;
//! what is shown while it moves or rests stays subline's own.

mod mousecape;
mod windows;
mod xcursor;

use std::{io, path::Path, time::Duration};

use crate::{
    art::{Colours, Image},
    play::{MIN_FRAME, Part},
    shape::{Icon, Shape},
    theme::Theme,
};

pub use xcursor::write_for_apps;

/// The first frame of a shape that is not at work is held this long between turns.
const HOLD: Duration = Duration::from_secs(4);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Form {
    /// A folder for `~/.local/share/icons`: Linux and the BSDs.
    Xcursor,
    /// A folder of `.cur` and `.ani` with an `install.inf`.
    Windows,
    /// A `.cape` for Mousecape: macOS has no cursor themes of its own.
    Macos,
}

impl Form {
    pub const ALL: [Self; 3] = [Self::Xcursor, Self::Windows, Self::Macos];

    pub fn name(self) -> &'static str {
        match self {
            Self::Xcursor => "xcursor",
            Self::Windows => "windows",
            Self::Macos => "macos",
        }
    }

    pub fn named(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|f| f.name() == name)
    }
}

/// A theme on its way out: `name` for files and folders, its title for people.
#[derive(Clone, Copy)]
pub struct Export<'a> {
    pub name: &'a str,
    pub theme: &'a Theme,
    pub colours: Colours,
}

impl Export<'_> {
    fn title(&self) -> &str {
        if self.theme.title.is_empty() {
            self.name
        } else {
            &self.theme.title
        }
    }

    /// Writes into `dir`, which is made; files of the same names are written over.
    pub fn write(&self, form: Form, dir: &Path) -> io::Result<()> {
        std::fs::create_dir_all(dir)?;
        match form {
            Form::Xcursor => xcursor::write(self, dir),
            Form::Windows => windows::write(self, dir),
            Form::Macos => mousecape::write(self, dir),
        }
    }

    /// `icon`'s frames at `px`, with how long each is shown.
    fn frames(&self, icon: Icon, px: u32) -> Vec<(Image, Duration)> {
        let times = self.theme.timing(icon).frames;
        let moves = times.len() > 1;
        times
            .iter()
            .enumerate()
            .filter_map(|(index, &shown)| {
                let image = self
                    .theme
                    .image(icon, Part::Frames, index, px, &self.colours)?;
                let held = index == 0 && moves && !Shape::is_busy(icon);
                let shown = shown.max(MIN_FRAME);
                Some((image, if held { shown.max(HOLD) } else { shown }))
            })
            .collect()
    }
}

/// `image` in the top left corner of a canvas, cut where it is larger.
fn on_canvas(image: &Image, width: u32, height: u32) -> Image {
    let mut rgba = vec![0; (width * height * 4) as usize];
    let (from, to) = (image.width as usize * 4, width as usize * 4);
    let both = from.min(to);
    for (row, canvas) in image.rgba.chunks_exact(from).zip(rgba.chunks_exact_mut(to)) {
        canvas[..both].copy_from_slice(&row[..both]);
    }
    let [x, y] = image.hotspot;
    Image {
        width,
        height,
        hotspot: [x.min(width - 1), y.min(height - 1)],
        rgba,
    }
}

/// `image` as rows of `[r, g, b, a]` not multiplied by alpha.
fn straight(image: &Image) -> Vec<[u8; 4]> {
    image
        .rgba
        .as_chunks::<4>()
        .0
        .iter()
        .map(|p| {
            let a = p[3] as u32;
            let by = |c: u8| {
                (c as u32 * 255 + a / 2)
                    .checked_div(a)
                    .unwrap_or(0)
                    .min(255) as u8
            };
            [by(p[0]), by(p[1]), by(p[2]), p[3]]
        })
        .collect()
}
