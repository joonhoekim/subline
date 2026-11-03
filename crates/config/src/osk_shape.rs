//! An on-screen keyboard shape of one's own: a TOML file of pages of keys that take the place of
//! the board's (`subline_osk_layout::parse` reads it), found in the config directory.

use std::path::{Path, PathBuf};

use subline_osk_layout::Shape;

/// Bigger than this, a shape file is not read.
pub const MAX_BYTES: u64 = 64 * 1024;
const MAX_NAME: usize = 64;

/// Whether `name` can be a shape file's name: no way out of the directory.
pub fn valid_name(name: &str) -> bool {
    !name.is_empty() && name.len() <= MAX_NAME && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
}

/// `$XDG_CONFIG_HOME/subline/osk`.
pub fn dir() -> PathBuf {
    crate::file::config_dir().join("osk")
}

/// The file `name` reads, if it can be one.
pub fn path(name: &str) -> Option<PathBuf> {
    valid_name(name).then(|| dir().join(format!("{name}.toml")))
}

/// The shape files in `dir`, by name.
pub fn found(dir: &Path) -> Vec<String> {
    let mut names: Vec<String> = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .filter_map(|e| {
            let path = e.ok()?.path();
            (path.extension()? == "toml").then_some(())?;
            let name = path.file_stem()?.to_str()?.to_owned();
            valid_name(&name).then_some(name)
        })
        .collect();
    names.sort();
    names
}

/// Reads the shape at `path`: its size checked before it is read.
pub fn load(path: &Path) -> Result<Shape, String> {
    let meta = std::fs::metadata(path).map_err(|e| e.to_string())?;
    if !meta.is_file() {
        return Err("not a file".into());
    }
    if meta.len() > MAX_BYTES {
        return Err(format!("bigger than {MAX_BYTES} bytes"));
    }
    parse(&std::fs::read_to_string(path).map_err(|e| e.to_string())?)
}

pub use subline_osk_layout::parse;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_examples_read() {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tools/osk-layouts");
        let names = found(&dir);
        assert!(!names.is_empty());
        assert!(!valid_name("../x") && valid_name("colemak-dh"));
        for name in names {
            load(&dir.join(format!("{name}.toml"))).unwrap_or_else(|e| panic!("{name}: {e}"));
        }
    }
}
