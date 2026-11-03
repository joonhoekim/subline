//! Keyboard skins of one's own, found in the config directory (`subline_look::skin::parse` reads
//! them).

use std::path::Path;

use subline_look::skin::{Skin, parse};

use crate::file::Folder;

/// `$XDG_CONFIG_HOME/subline/osk-skin/<name>.toml`.
pub const FOLDER: Folder = Folder::new("osk-skin", &[]);

/// Reads the skin at `path`.
pub fn load(path: &Path) -> Result<Skin, String> {
    parse(&FOLDER.read(path)?)
}

/// Writes skin `name` whole.
pub fn save(name: &str, skin: &Skin) -> std::io::Result<()> {
    let path = FOLDER.path(name).ok_or_else(|| std::io::Error::other("not a skin's name"))?;
    crate::file::write_atomic(&path, &subline_look::skin::to_text(skin))
}

/// A name for a new skin not taken yet: `skin`, `skin-2`, …
pub fn fresh_name(taken: &[String]) -> String {
    (1..).map(|n| if n == 1 { "skin".to_owned() } else { format!("skin-{n}") }).find(|n| !taken.contains(n)).expect("names enough")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn new_names_are_not_taken() {
        assert_eq!(fresh_name(&[]), "skin");
        assert_eq!(fresh_name(&["skin".into(), "skin-2".into()]), "skin-3");
    }

    #[test]
    fn the_examples_read() {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tools/osk-skins");
        let names = FOLDER.found_in(&dir);
        assert!(!names.is_empty());
        for name in names {
            load(&dir.join(format!("{name}.toml"))).unwrap_or_else(|e| panic!("{name}: {e}"));
        }
    }
}
