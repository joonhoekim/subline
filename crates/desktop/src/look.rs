//! A look: the shell's colours and which shape its shared parts take, chosen as one. `DEFAULT`
//! is the shell as it was drawn before looks; `DOTS` is the lock screen's and system tab's dots
//! carried across the shell, dark only; `SEGMENT` is an amber seven-segment display's, dark only.
//! The look in use is one for the whole process.

use std::sync::{
    RwLock,
    atomic::{AtomicU64, Ordering},
};

use crate::theme;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Palette {
    pub white: [u8; 4],
    pub dim: [u8; 4],
    pub muted: [u8; 4],
    pub faint: [u8; 4],
    pub dim_cool: [u8; 4],
    pub faint_cool: [u8; 4],
    pub accent: [u8; 4],
    pub amber: [u8; 4],
    pub red: [u8; 4],
    pub panel_bg: [u8; 4],
    pub osd_bg: [u8; 4],
    pub card_bg: [u8; 4],
    pub raised: [u8; 4],
    pub field_bg: [u8; 4],
    pub track: [u8; 4],
    pub hole: [u8; 4],
    /// A card's outline where cards are outlined.
    pub edge: [u8; 4],
    /// A dot lit, and one not.
    pub lit: [u8; 4],
    pub unlit: [u8; 4],
    /// Behind home and the empty places.
    pub ground: [u8; 4],
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Numbers {
    Shell,
    Dots,
    Segment,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Meter {
    Bar,
    Dots,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Toggle {
    Fill,
    Dot,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Card {
    Fill,
    Outline,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Parts {
    pub numbers: Numbers,
    pub meter: Meter,
    pub toggle: Toggle,
    pub card: Card,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Look {
    pub palette: Palette,
    pub parts: Parts,
    /// Which built-in look it starts from, and what `follow` means for the lock and system tab.
    pub base: Base,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Base {
    Default,
    Dots,
    Segment,
}

impl Base {
    pub const NAMES: [&'static str; 3] = ["default", "dots", "segment"];

    pub fn parse(name: &str) -> Option<Base> {
        match name {
            "default" => Some(Base::Default),
            "dots" => Some(Base::Dots),
            "segment" => Some(Base::Segment),
            _ => None,
        }
    }

    pub fn look(self) -> Look {
        match self {
            Base::Default => DEFAULT,
            Base::Dots => DOTS,
            Base::Segment => SEGMENT,
        }
    }

    /// Whether what follows the look takes the dots' side: every look but the shell's own.
    pub fn figured(self) -> bool {
        self != Base::Default
    }
}

pub const DEFAULT: Look = Look {
    palette: Palette {
        white: theme::WHITE,
        dim: theme::DIM,
        muted: theme::MUTED,
        faint: theme::FAINT,
        dim_cool: theme::DIM_COOL,
        faint_cool: theme::FAINT_COOL,
        accent: theme::ACCENT,
        amber: theme::AMBER,
        red: theme::RED,
        panel_bg: theme::PANEL_BG,
        osd_bg: theme::OSD_BG,
        card_bg: theme::CARD_BG,
        raised: theme::RAISED,
        field_bg: theme::FIELD_BG,
        track: theme::TRACK,
        hole: theme::HOLE,
        edge: theme::RAISED,
        lit: theme::WHITE,
        unlit: theme::TRACK,
        ground: [28, 31, 36, 255],
    },
    parts: Parts { numbers: Numbers::Shell, meter: Meter::Bar, toggle: Toggle::Fill, card: Card::Fill },
    base: Base::Default,
};

pub const DOTS: Look = Look {
    palette: Palette {
        white: [242, 242, 242, 255],
        dim: [180, 182, 186, 255],
        muted: [140, 142, 146, 255],
        faint: [108, 108, 108, 255],
        dim_cool: [160, 163, 170, 255],
        faint_cool: [118, 121, 128, 255],
        accent: theme::ACCENT,
        amber: theme::AMBER,
        red: [215, 25, 33, 255],
        panel_bg: [17, 18, 20, 255],
        osd_bg: [17, 18, 20, 245],
        card_bg: [17, 18, 20, 255],
        raised: [30, 31, 34, 255],
        field_bg: [24, 25, 28, 255],
        track: [42, 43, 46, 255],
        hole: [12, 12, 14, 255],
        edge: [42, 43, 46, 255],
        lit: [242, 242, 242, 255],
        unlit: [42, 43, 46, 255],
        ground: [0, 0, 0, 255],
    },
    parts: Parts { numbers: Numbers::Dots, meter: Meter::Dots, toggle: Toggle::Dot, card: Card::Outline },
    base: Base::Dots,
};

pub const SEGMENT: Look = Look {
    palette: Palette {
        white: [255, 226, 184, 255],
        dim: [214, 180, 128, 255],
        muted: [166, 134, 88, 255],
        faint: [120, 96, 60, 255],
        dim_cool: [196, 170, 132, 255],
        faint_cool: [132, 112, 82, 255],
        accent: [255, 176, 0, 255],
        amber: [255, 140, 0, 255],
        red: [235, 52, 32, 255],
        panel_bg: [10, 8, 4, 255],
        osd_bg: [10, 8, 4, 245],
        card_bg: [10, 8, 4, 255],
        raised: [34, 26, 12, 255],
        field_bg: [22, 17, 8, 255],
        track: [46, 34, 12, 255],
        hole: [6, 5, 2, 255],
        edge: [72, 50, 12, 255],
        lit: [255, 176, 0, 255],
        unlit: [40, 28, 6, 255],
        ground: [0, 0, 0, 255],
    },
    parts: Parts { numbers: Numbers::Segment, meter: Meter::Dots, toggle: Toggle::Dot, card: Card::Outline },
    base: Base::Segment,
};

static CURRENT: RwLock<Look> = RwLock::new(DEFAULT);
static GENERATION: AtomicU64 = AtomicU64::new(0);

/// The look in use.
pub fn current() -> Look {
    *CURRENT.read().unwrap_or_else(|e| e.into_inner())
}

pub fn pal() -> Palette {
    current().palette
}

pub fn parts() -> Parts {
    current().parts
}

/// Whether it changed.
pub fn set(look: Look) -> bool {
    let mut now = CURRENT.write().unwrap_or_else(|e| e.into_inner());
    let changed = *now != look;
    *now = look;
    if changed {
        GENERATION.fetch_add(1, Ordering::Relaxed);
    }
    changed
}

/// Moves on whenever the look changes: for what is kept drawn.
pub fn generation() -> u64 {
    GENERATION.load(Ordering::Relaxed)
}

impl Palette {
    /// The colour of `name` in a look file, to be set.
    pub fn slot(&mut self, name: &str) -> Option<&mut [u8; 4]> {
        Some(match name {
            "text" => &mut self.white,
            "dim" => &mut self.dim,
            "muted" => &mut self.muted,
            "faint" => &mut self.faint,
            "dim_cool" => &mut self.dim_cool,
            "faint_cool" => &mut self.faint_cool,
            "accent" => &mut self.accent,
            "amber" => &mut self.amber,
            "red" => &mut self.red,
            "panel" => &mut self.panel_bg,
            "osd" => &mut self.osd_bg,
            "card" => &mut self.card_bg,
            "raised" => &mut self.raised,
            "field" => &mut self.field_bg,
            "track" => &mut self.track,
            "hole" => &mut self.hole,
            "edge" => &mut self.edge,
            "lit" => &mut self.lit,
            "unlit" => &mut self.unlit,
            "ground" => &mut self.ground,
            _ => return None,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_default_look_is_the_theme() {
        assert_eq!((DEFAULT.palette.white, DEFAULT.palette.raised, DEFAULT.palette.accent), (theme::WHITE, theme::RAISED, theme::ACCENT));
        assert_eq!(Base::parse("dots").map(Base::look), Some(DOTS));
        assert_eq!(Base::parse("segment").map(Base::look), Some(SEGMENT));
        assert!(Base::NAMES.iter().all(|n| Base::parse(n).is_some_and(|b| b.look().base == b)));
        assert_eq!(Base::NAMES.map(|n| Base::parse(n).unwrap().figured()), [false, true, true]);
        let mut p = DEFAULT.palette;
        *p.slot("lit").unwrap() = [1, 2, 3, 255];
        assert_eq!(p.lit, [1, 2, 3, 255]);
        assert!(p.slot("nope").is_none());
    }
}
