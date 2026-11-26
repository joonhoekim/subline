//! Look files of one's own, found in the config directory (`subline_look::file::parse` reads
//! them).

use std::path::Path;

use subline_look::{BUILT_IN, Look, file::parse};

use crate::file::Folder;

/// `$XDG_CONFIG_HOME/subline/look/<name>.toml`.
pub const FOLDER: Folder = Folder::new("look", &BUILT_IN);

/// Reads the look at `path`.
pub fn load(path: &Path) -> Result<Look, String> {
    parse(&FOLDER.read(path)?)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn built_in_names_are_no_files() {
        assert!(BUILT_IN.iter().all(|n| FOLDER.path(n).is_none()) && FOLDER.path("../x").is_none());
        assert!(
            FOLDER
                .path("night")
                .is_some_and(|p| p.ends_with("look/night.toml"))
        );
    }
}
