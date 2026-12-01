//! A grid's arrangement kept by name: each cell's apps in order with the shape of its tiles, and
//! for each window what starts it again (its own command, or else its app's desktop entry) and
//! in which directory. A TOML file the person may edit; nothing inside the apps is kept.

use serde::{Deserialize, Serialize};

use crate::TileShape;

pub const VERSION: u32 = 1;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Preset {
    pub version: u32,
    /// The grid's rows and columns when it was saved: a grid of another size takes only the
    /// cells' places, nearest the middle as the session does, and not their shapes.
    pub size: [usize; 2],
    #[serde(default, rename = "cell", skip_serializing_if = "Vec::is_empty")]
    pub cells: Vec<PresetCell>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PresetCell {
    /// Its number in the grid, row by row.
    pub at: usize,
    /// The window focused in it.
    #[serde(default)]
    pub active: usize,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tiles: Option<TileShape>,
    #[serde(default, rename = "window", skip_serializing_if = "Vec::is_empty")]
    pub windows: Vec<PresetWindow>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PresetWindow {
    pub app_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    /// What starts it; none for its app's desktop entry.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub command: Option<String>,
    /// Where it starts; none for the home directory.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cwd: Option<String>,
}

impl Preset {
    pub fn read(text: &str) -> Result<Self, String> {
        let preset: Self = toml::from_str(text).map_err(|e| e.message().to_owned())?;
        if preset.version != VERSION {
            return Err(format!(
                "version {} (this subline reads {VERSION})",
                preset.version
            ));
        }
        Ok(preset)
    }

    pub fn write(&self) -> String {
        toml::to_string(self).unwrap_or_default()
    }

    pub fn windows(&self) -> impl Iterator<Item = &PresetWindow> {
        self.cells.iter().flat_map(|c| &c.windows)
    }
}

/// `word` as one word for `sh -c`.
pub fn quoted(word: &str) -> String {
    format!("'{}'", word.replace('\'', r"'\''"))
}

/// `command` run in `dir`, for `sh -c`.
pub(crate) fn in_dir(command: &str, dir: Option<&str>) -> String {
    match dir {
        Some(dir) => format!("cd {} && {command}", quoted(dir)),
        None => command.to_owned(),
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_main_tile_cell_is_written_and_read_back() {
        let mut preset = sample();
        preset.cells[0].tiles = Some(TileShape::Main(crate::main_tiles::MainShape { main: 0.5 }));
        let text = preset.write();
        assert!(text.contains("[cell.tiles]\nmain = 0.5"), "{text}");
        assert_eq!(Preset::read(&text), Ok(preset));
    }

    #[test]
    fn a_preset_written_before_cells_had_a_main_tile_reads_as_it_did() {
        let text = "version = 1\nsize = [3, 3]\n\n[[cell]]\nat = 7\nactive = 1\n\n\
                    [cell.tiles.split]\nratio = 0.5\nflip = true\nfirst = \"leaf\"\n\n\
                    [cell.tiles.split.second.split]\nratio = 0.25\nfirst = \"leaf\"\n\
                    second = \"leaf\"\n\n[[cell.window]]\napp_id = \"a\"\n";
        let preset = Preset::read(text).unwrap();
        assert_eq!(
            preset.cells[0].tiles,
            Some(TileShape::Bsp(Shape::Split {
                ratio: 0.5,
                flip: true,
                first: Box::new(Shape::Leaf),
                second: Box::new(Shape::Split {
                    ratio: 0.25,
                    flip: false,
                    first: Box::new(Shape::Leaf),
                    second: Box::new(Shape::Leaf),
                }),
            }))
        );
    }

    use super::*;
    use crate::bsp::Shape;

    fn sample() -> Preset {
        Preset {
            version: VERSION,
            size: [3, 3],
            cells: vec![PresetCell {
                at: 7,
                active: 1,
                tiles: Some(TileShape::Bsp(Shape::Split {
                    ratio: 0.5,
                    flip: false,
                    first: Box::new(Shape::Leaf),
                    second: Box::new(Shape::Leaf),
                })),
                windows: vec![
                    PresetWindow {
                        app_id: "code".into(),
                        title: Some("subline — Visual Studio Code".into()),
                        command: Some("code /home/user/git/subline".into()),
                        cwd: Some("/home/user/git/subline".into()),
                    },
                    PresetWindow {
                        app_id: "foot".into(),
                        title: None,
                        command: None,
                        cwd: Some("/tmp/it's".into()),
                    },
                ],
            }],
        }
    }

    #[test]
    fn a_preset_reads_back_as_written() {
        let text = sample().write();
        assert!(text.contains("[[cell.window]]"), "{text}");
        assert_eq!(Preset::read(&text), Ok(sample()));
        assert!(Preset::read("version = 2\nsize = [1, 1]\n").is_err());
    }

    #[test]
    fn a_hand_written_preset_needs_little() {
        let p = Preset::read("version = 1\nsize = [1, 2]\n[[cell]]\nat = 1\n[[cell.window]]\napp_id = \"org.gnome.TextEditor\"\n").unwrap();
        assert_eq!(p.cells[0].windows[0].command, None);
    }

    #[test]
    fn the_directory_is_quoted_for_the_shell() {
        assert_eq!(
            in_dir("foot", Some("/tmp/it's")),
            r"cd '/tmp/it'\''s' && foot"
        );
        assert_eq!(in_dir("foot", None), "foot");
    }
}
