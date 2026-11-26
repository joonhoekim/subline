//! Keyboard skins of one's own, found in the config directory (`subline_look::skin::parse` reads
//! them).

use std::path::Path;

use subline_look::skin::{Skin, parse};

use crate::file::Folder;

/// `$XDG_CONFIG_HOME/subline/osk-skin/<name>.toml`, or `<name>/skin.toml` beside its shaders.
pub const FOLDER: Folder = Folder::of_either("osk-skin", &[], "skin.toml");

/// A shader the skin at `skin_path` names, read from beside it with its knobs set.
pub fn shader_source(
    skin_path: &Path,
    file: &str,
    values: &[(String, f64)],
) -> Result<String, String> {
    let at = skin_path.parent().ok_or("no folder")?.join(file);
    let source = FOLDER.read(&at).map_err(|e| format!("{file}: {e}"))?;
    Ok(crate::shaders::apply(&source, values, false))
}

/// Reads the skin at `path`.
pub fn load(path: &Path) -> Result<Skin, String> {
    parse(&FOLDER.read(path)?)
}

/// Writes skin `name` whole.
pub fn save(name: &str, skin: &Skin) -> std::io::Result<()> {
    let path = FOLDER
        .path(name)
        .ok_or_else(|| std::io::Error::other("not a skin's name"))?;
    crate::file::write_atomic(&path, &subline_look::skin::to_text(skin))
}

/// A name for a new skin not taken yet: `skin`, `skin-2`, …
pub fn fresh_name(taken: &[String]) -> String {
    (1..)
        .map(|n| {
            if n == 1 {
                "skin".to_owned()
            } else {
                format!("skin-{n}")
            }
        })
        .find(|n| !taken.contains(n))
        .expect("names enough")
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
            let folder = dir.join(&name).join("skin.toml");
            let path = if folder.is_file() {
                folder
            } else {
                dir.join(format!("{name}.toml"))
            };
            let skin = load(&path).unwrap_or_else(|e| panic!("{name}: {e}"));
            for file in [&skin.shaders.background, &skin.shaders.keys]
                .into_iter()
                .flatten()
            {
                shader_source(&path, file, &[]).unwrap_or_else(|e| panic!("{name}: {e}"));
            }
        }
    }
}
