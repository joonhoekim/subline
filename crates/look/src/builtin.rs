//! The looks the shell has of its own: each a complete look file in `looks/`.

use std::sync::LazyLock;

use crate::Look;

/// Their names, in the order the settings app lists them. A new one is a file and a line here.
pub const BUILT_IN: [&str; 9] = [
    "default", "dots", "segment", "contrast", "terminal", "braun", "paper", "veil", "glass",
];

const FILES: [&str; 9] = [
    include_str!("../looks/default.toml"),
    include_str!("../looks/dots.toml"),
    include_str!("../looks/segment.toml"),
    include_str!("../looks/contrast.toml"),
    include_str!("../looks/terminal.toml"),
    include_str!("../looks/braun.toml"),
    include_str!("../looks/paper.toml"),
    include_str!("../looks/veil.toml"),
    include_str!("../looks/glass.toml"),
];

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
