//! An on-screen keyboard shape of one's own: a TOML file of pages of keys that take the place of
//! the board's (`subline_osk_layout::parse` reads it), found in the config directory.

use std::path::Path;

use subline_osk_layout::Shape;

use crate::file::Folder;

/// `$XDG_CONFIG_HOME/subline/osk/<name>.toml`.
pub const FOLDER: Folder = Folder::new("osk", &[]);

/// Reads the shape at `path`.
pub fn load(path: &Path) -> Result<Shape, String> {
    parse(&FOLDER.read(path)?)
}

pub use subline_osk_layout::parse;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_examples_read() {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tools/osk-layouts");
        let names = FOLDER.found_in(&dir);
        assert!(!names.is_empty());
        assert!(!Folder::valid_name("../x") && Folder::valid_name("colemak-dh"));
        for name in names {
            load(&dir.join(format!("{name}.toml"))).unwrap_or_else(|e| panic!("{name}: {e}"));
        }
    }
}
