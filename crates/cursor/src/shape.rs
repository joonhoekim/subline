//! The cursors there are, by their CSS names, and what each is called elsewhere: which other
//! shape stands in where a theme has none, and its names on X11, Windows and macOS.

pub use cursor_icon::CursorIcon as Icon;

/// A shape in the table: what stands in for it, and its names in other systems' themes.
#[derive(Debug, Clone, Copy)]
pub struct Shape {
    pub icon: Icon,
    /// Drawn where a theme has none of its own; `Default` ends the chain.
    pub like: Icon,
    /// Names X11 programs ask for beyond the CSS one and `Icon::alt_names`.
    pub x11: &'static [&'static str],
    /// Mousecape's names of the macOS cursors it stands for.
    pub mac: &'static [&'static str],
}

macro_rules! shapes {
    ($($icon:ident like $like:ident, x11 $x11:expr, mac $mac:expr;)+) => {
        /// Every shape, `Default` first.
        pub static SHAPES: &[Shape] = &[
            $(Shape { icon: Icon::$icon, like: Icon::$like, x11: &$x11, mac: &$mac },)+
        ];
    };
}

shapes! {
    Default like Default, x11 ["top_left_arrow", "right_ptr"], mac ["com.apple.coregraphics.Arrow"];
    ContextMenu like Default, x11 [], mac ["com.apple.coregraphics.ArrowCtx", "com.apple.cursor.24"];
    Help like Default, x11 ["left_ptr_help", "dnd-help"], mac ["com.apple.cursor.40"];
    Pointer like Default, x11 [], mac ["com.apple.cursor.13"];
    Progress like Default, x11 ["00000000000000020006000e7e9ffc3f"], mac ["com.apple.cursor.4"];
    Wait like Progress, x11 [], mac ["com.apple.coregraphics.Wait"];
    Cell like Crosshair, x11 [], mac ["com.apple.cursor.41", "com.apple.cursor.20"];
    Crosshair like Default, x11 ["tcross", "cross_reverse"], mac ["com.apple.cursor.7", "com.apple.cursor.8"];
    Text like Default, x11 [], mac ["com.apple.coregraphics.IBeam", "com.apple.coregraphics.IBeamXOR"];
    VerticalText like Text, x11 [], mac ["com.apple.cursor.26"];
    Alias like Default, x11 ["dnd-link"], mac ["com.apple.coregraphics.Alias", "com.apple.cursor.2"];
    Copy like Default, x11 ["dnd-copy"], mac ["com.apple.coregraphics.Copy", "com.apple.cursor.5"];
    Move like Grabbing, x11 ["dnd-move"], mac ["com.apple.coregraphics.Move"];
    NoDrop like NotAllowed, x11 ["dnd-none", "dnd-no-drop"], mac [];
    NotAllowed like Default, x11 [], mac ["com.apple.cursor.3"];
    Grab like Pointer, x11 ["hand"], mac ["com.apple.cursor.12"];
    Grabbing like Grab, x11 [], mac ["com.apple.cursor.11"];
    EResize like EwResize, x11 [], mac ["com.apple.cursor.18", "com.apple.cursor.27"];
    NResize like NsResize, x11 [], mac ["com.apple.cursor.21", "com.apple.cursor.31"];
    NeResize like NeswResize, x11 [], mac ["com.apple.cursor.29"];
    NwResize like NwseResize, x11 [], mac ["com.apple.cursor.33"];
    SResize like NsResize, x11 [], mac ["com.apple.cursor.22", "com.apple.cursor.36"];
    SeResize like NwseResize, x11 [], mac ["com.apple.cursor.35"];
    SwResize like NeswResize, x11 [], mac ["com.apple.cursor.37"];
    WResize like EwResize, x11 [], mac ["com.apple.cursor.17", "com.apple.cursor.38"];
    EwResize like Default, x11 [], mac ["com.apple.cursor.28"];
    NsResize like Default, x11 [], mac ["com.apple.cursor.32"];
    NeswResize like Default, x11 [], mac ["com.apple.cursor.30"];
    NwseResize like Default, x11 [], mac ["com.apple.cursor.34"];
    ColResize like EwResize, x11 [], mac ["com.apple.cursor.19"];
    RowResize like NsResize, x11 [], mac ["com.apple.cursor.23"];
    AllScroll like AllResize, x11 [], mac [];
    ZoomIn like Crosshair, x11 [], mac ["com.apple.cursor.42"];
    ZoomOut like Crosshair, x11 [], mac ["com.apple.cursor.43"];
    DndAsk like Copy, x11 ["dnd-ask"], mac [];
    AllResize like Default, x11 ["fleur"], mac ["com.apple.cursor.39"];
}

impl Shape {
    pub fn of(icon: Icon) -> &'static Shape {
        SHAPES.iter().find(|s| s.icon == icon).unwrap_or(&SHAPES[0])
    }

    pub fn named(name: &str) -> Option<&'static Shape> {
        SHAPES.iter().find(|s| s.icon.name() == name)
    }

    /// Whether it says something is at work, for which its motion goes on longer.
    pub fn is_busy(icon: Icon) -> bool {
        matches!(icon, Icon::Wait | Icon::Progress)
    }
}

/// `icon`, what stands in for it, what stands in for that, …, `Default` last.
pub fn stand_ins(icon: Icon) -> impl Iterator<Item = Icon> {
    std::iter::successors(Some(icon), |&i| {
        (i != Icon::Default).then(|| Shape::of(i).like)
    })
}

/// The roles of a Windows cursor scheme, in the order the registry's scheme lists them.
pub const WINDOWS: [(&str, Icon); 17] = [
    ("Arrow", Icon::Default),
    ("Help", Icon::Help),
    ("AppStarting", Icon::Progress),
    ("Wait", Icon::Wait),
    ("Crosshair", Icon::Crosshair),
    ("IBeam", Icon::Text),
    ("NWPen", Icon::Cell),
    ("No", Icon::NotAllowed),
    ("SizeNS", Icon::NsResize),
    ("SizeWE", Icon::EwResize),
    ("SizeNWSE", Icon::NwseResize),
    ("SizeNESW", Icon::NeswResize),
    ("SizeAll", Icon::AllResize),
    ("UpArrow", Icon::NResize),
    ("Hand", Icon::Pointer),
    ("Pin", Icon::Alias),
    ("Person", Icon::Help),
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_chain_ends_at_the_arrow() {
        for shape in SHAPES {
            let chain: Vec<Icon> = stand_ins(shape.icon).take(SHAPES.len()).collect();
            assert_eq!(chain.last(), Some(&Icon::Default), "{:?}", shape.icon);
            assert!(chain.len() < 6, "{chain:?}");
        }
    }

    #[test]
    fn a_mac_cursor_is_one_shape() {
        let mut names: Vec<&str> = SHAPES.iter().flat_map(|s| s.mac).copied().collect();
        let all = names.len();
        names.sort_unstable();
        names.dedup();
        assert_eq!(names.len(), all);
    }
}
