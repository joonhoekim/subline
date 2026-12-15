//! The looks the shell has of its own: each a complete look file in `looks/`.

use std::sync::LazyLock;

use crate::Look;

macro_rules! looks {
    ($($name:literal)*) => {
        /// Their names, in the order the settings app lists them.
        pub const BUILT_IN: [&str; [$($name),*].len()] = [$($name),*];

        const FILES: [&str; BUILT_IN.len()] =
            [$(include_str!(concat!("../looks/", $name, ".toml"))),*];
    };
}

// A new one is a file, a name here and its words in the settings app.
looks! { "default" "dots" "segment" "contrast" "terminal" "braun" "paper" "veil" "glass" }

static LOOKS: LazyLock<Vec<Look>> = LazyLock::new(|| {
    BUILT_IN
        .iter()
        .zip(FILES)
        .map(|(name, text)| {
            crate::file::parse_built_in(name, text)
                .unwrap_or_else(|e| panic!("built-in look {name}: {e}"))
        })
        .collect()
});

pub fn built_in(name: &str) -> Option<Look> {
    BUILT_IN.iter().position(|n| *n == name).map(|i| LOOKS[i])
}
