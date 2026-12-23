//! The themes subline has of its own: each a folder in `themes/`, in the form one's own take.

use crate::theme::{Theme, parse};

struct Folder {
    name: &'static str,
    text: &'static str,
    files: &'static [(&'static str, &'static [u8])],
}

macro_rules! themes {
    ($($name:literal [$($file:literal)*];)+) => {
        /// Their names, in the order the settings app lists them.
        pub const BUILT_IN: &[&str] = &[$($name),+];

        const FOLDERS: &[Folder] = &[$(Folder {
            name: $name,
            text: include_str!(concat!("../themes/", $name, "/theme.toml")),
            files: &[$(($file, include_bytes!(concat!("../themes/", $name, "/", $file)))),*],
        }),+];
    };
}

themes! {
    "pixel" [];
    "cat" [];
    "space" [];
    "dungeon" [];
    "pizza" [];
    "sprout" [];
    "reef" [];
    "jelly" [];
}

/// The built-in theme `name`, read anew.
pub fn built_in(name: &str) -> Option<Theme> {
    let folder = FOLDERS.iter().find(|f| f.name == name)?;
    let read = |file: &str| {
        folder
            .files
            .iter()
            .find(|(name, _)| *name == file)
            .map(|(_, data)| data.to_vec())
            .ok_or_else(|| format!("{file}: not in the themes! list"))
    };
    Some(
        parse(folder.text, read, built_in)
            .unwrap_or_else(|e| panic!("built-in cursor theme {name}: {e}")),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Colours, Icon, Part, Shape, WINDOWS};

    #[test]
    fn each_reads_and_draws_every_frame() {
        for name in BUILT_IN {
            let theme = built_in(name).unwrap();
            assert!(!theme.title.is_empty(), "{name} has a name to show");
            for (_, icon) in WINDOWS {
                let timing = theme.timing(icon);
                for (part, count) in [
                    (Part::Frames, timing.frames.len()),
                    (Part::Moving, timing.moving.len()),
                    (Part::Rest, timing.rest.len()),
                ] {
                    for index in 0..count {
                        let image = theme
                            .image(icon, part, index, 48, &Colours::default())
                            .unwrap();
                        assert!(
                            image.rgba.iter().any(|&b| b != 0),
                            "{name} {icon:?} {part:?} {index}"
                        );
                    }
                }
            }
        }
    }

    /// The shapes people tell apart to know what a click will do.
    #[test]
    fn each_tells_its_shapes_apart() {
        for name in BUILT_IN {
            let theme = built_in(name).unwrap();
            for icon in [
                Icon::Default,
                Icon::Pointer,
                Icon::Text,
                Icon::Wait,
                Icon::Progress,
                Icon::NotAllowed,
                Icon::Grab,
                Icon::Grabbing,
                Icon::Crosshair,
                Icon::EwResize,
                Icon::NsResize,
                Icon::NeswResize,
                Icon::NwseResize,
                Icon::AllResize,
                Icon::Help,
            ] {
                assert!(
                    theme.has(icon),
                    "{name} has no {}",
                    Shape::of(icon).icon.name()
                );
            }
        }
    }

    /// What points must be drawn where it points, or clicks land beside the picture.
    #[test]
    fn the_arrow_points_at_something() {
        for name in BUILT_IN {
            let theme = built_in(name).unwrap();
            for icon in [Icon::Default, Icon::Pointer, Icon::Text] {
                let image = theme
                    .image(icon, Part::Frames, 0, 48, &Colours::default())
                    .unwrap();
                let [x, y] = image.hotspot;
                let near = (y.saturating_sub(4)..(y + 5).min(image.height))
                    .flat_map(|y| {
                        (x.saturating_sub(4)..(x + 5).min(image.width)).map(move |x| (x, y))
                    })
                    .any(|(x, y)| image.rgba[((y * image.width + x) * 4 + 3) as usize] > 128);
                assert!(near, "{name} {icon:?}");
            }
        }
    }
}
