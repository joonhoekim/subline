//! The looks the shell has of its own: each a complete look file in `looks/`.

use std::sync::LazyLock;

use crate::Look;

macro_rules! looks {
    ($($family:ident: $($name:literal)+;)*) => {
        #[derive(Debug, Clone, Copy, PartialEq, Eq)]
        pub enum Family { $($family),* }

        pub fn family(name: &str) -> Option<Family> {
            match name {
                $($($name)|+ => Some(Family::$family),)*
                _ => None,
            }
        }

        /// Their names, in the order the settings app lists them.
        pub const BUILT_IN: [&str; [$($($name,)+)*].len()] = [$($($name,)+)*];

        const FILES: [&str; BUILT_IN.len()] =
            [$($(include_str!(concat!("../looks/", $name, ".toml")),)+)*];
    };
}

looks! {
    Digital: "dots" "segment" "terminal";
    Filled: "default" "braun";
    Outlined: "contrast" "paper";
    Translucent: "veil" "glass";
}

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
