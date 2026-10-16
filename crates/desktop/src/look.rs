//! A look: the shell's colours and which shape its shared parts take, chosen as one. `DEFAULT`
//! is the shell as it was drawn before looks; `DOTS` is the lock screen's and system tab's dots
//! carried across the shell; `SEGMENT`, `CONTRAST`, `TERMINAL` and `BRAUN` are more to choose from.
//! All are dark. The look in use is one for the whole process.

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
    /// What symbolic icons are drawn in.
    pub icon: [u8; 4],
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
pub enum Corners {
    Round,
    /// Cards, panels and buttons nearly square; dots stay round.
    Square,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Font {
    Shell,
    Mono,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Parts {
    pub numbers: Numbers,
    pub meter: Meter,
    pub toggle: Toggle,
    pub card: Card,
    /// How wide outlines are, in logical pixels: 1 or 2.
    pub edge: i32,
    pub corners: Corners,
    pub font: Font,
}

impl Parts {
    pub const DEFAULT: Parts = Parts { numbers: Numbers::Shell, meter: Meter::Bar, toggle: Toggle::Fill, card: Card::Fill, edge: 1, corners: Corners::Round, font: Font::Shell };

    /// The corner radius of a card, panel or button whose radius is `radius` where corners are round.
    pub fn radius(self, radius: i32) -> i32 {
        match self.corners {
            Corners::Round => radius,
            Corners::Square => radius.min(SQUARE),
        }
    }
}

/// A square corner's radius.
pub const SQUARE: i32 = 3;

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
    Contrast,
    Terminal,
    Braun,
}

impl Base {
    pub const NAMES: [&'static str; 6] = ["default", "dots", "segment", "contrast", "terminal", "braun"];

    pub fn parse(name: &str) -> Option<Base> {
        match name {
            "default" => Some(Base::Default),
            "dots" => Some(Base::Dots),
            "segment" => Some(Base::Segment),
            "contrast" => Some(Base::Contrast),
            "terminal" => Some(Base::Terminal),
            "braun" => Some(Base::Braun),
            _ => None,
        }
    }

    pub fn look(self) -> Look {
        match self {
            Base::Default => DEFAULT,
            Base::Dots => DOTS,
            Base::Segment => SEGMENT,
            Base::Contrast => CONTRAST,
            Base::Terminal => TERMINAL,
            Base::Braun => BRAUN,
        }
    }

    /// What `panel.system_style = "follow"` shows: `list` or `dots`.
    pub fn system_style(self) -> &'static str {
        match self {
            Base::Dots | Base::Segment | Base::Contrast | Base::Terminal => "dots",
            Base::Default | Base::Braun => "list",
        }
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
        icon: [255, 255, 255, 255],
    },
    parts: Parts::DEFAULT,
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
        icon: [255, 255, 255, 255],
    },
    parts: Parts { numbers: Numbers::Dots, meter: Meter::Dots, toggle: Toggle::Dot, card: Card::Outline, ..Parts::DEFAULT },
    base: Base::Dots,
};

/// For seeing it well: white on black, a 2 px white edge. The accent is a blue that keeps 4.5:1
/// against both the black ground and the white text the shell sets on it (counts, chosen rows),
/// which a yellow would not.
pub const CONTRAST: Look = Look {
    palette: Palette {
        white: [255, 255, 255, 255],
        dim: [235, 235, 235, 255],
        muted: [205, 205, 205, 255],
        faint: [170, 170, 170, 255],
        dim_cool: [235, 235, 235, 255],
        faint_cool: [170, 170, 170, 255],
        accent: [0, 108, 255, 255],
        amber: [255, 196, 0, 255],
        red: [255, 105, 105, 255],
        panel_bg: [0, 0, 0, 255],
        osd_bg: [0, 0, 0, 255],
        card_bg: [0, 0, 0, 255],
        raised: [48, 48, 48, 255],
        field_bg: [0, 0, 0, 255],
        track: [118, 118, 118, 255],
        hole: [0, 0, 0, 255],
        edge: [255, 255, 255, 255],
        lit: [255, 255, 255, 255],
        unlit: [118, 118, 118, 255],
        ground: [0, 0, 0, 255],
        icon: [255, 255, 255, 255],
    },
    parts: Parts { meter: Meter::Dots, toggle: Toggle::Dot, card: Card::Outline, edge: 2, ..Parts::DEFAULT },
    base: Base::Contrast,
};

/// A green phosphor screen: square, monospaced.
pub const TERMINAL: Look = Look {
    palette: Palette {
        white: [51, 255, 102, 255],
        dim: [42, 214, 86, 255],
        muted: [34, 176, 72, 255],
        faint: [27, 136, 57, 255],
        dim_cool: [42, 214, 86, 255],
        faint_cool: [27, 136, 57, 255],
        accent: [24, 120, 52, 255],
        amber: [255, 176, 0, 255],
        red: [255, 72, 60, 255],
        panel_bg: [0, 0, 0, 255],
        osd_bg: [0, 0, 0, 245],
        card_bg: [0, 0, 0, 255],
        raised: [8, 40, 18, 255],
        field_bg: [4, 22, 10, 255],
        track: [14, 62, 28, 255],
        hole: [0, 0, 0, 255],
        edge: [34, 176, 72, 255],
        lit: [51, 255, 102, 255],
        unlit: [16, 72, 34, 255],
        ground: [0, 0, 0, 255],
        icon: [51, 255, 102, 255],
    },
    parts: Parts { meter: Meter::Dots, toggle: Toggle::Dot, card: Card::Outline, corners: Corners::Square, font: Font::Mono, ..Parts::DEFAULT },
    base: Base::Terminal,
};

/// Warm dark grey with one orange for what is on, as Dieter Rams' Braun did.
pub const BRAUN: Look = Look {
    palette: Palette {
        white: [240, 236, 228, 255],
        dim: [204, 200, 192, 255],
        muted: [170, 166, 158, 255],
        faint: [140, 136, 129, 255],
        dim_cool: [204, 200, 192, 255],
        faint_cool: [140, 136, 129, 255],
        accent: [255, 106, 19, 255],
        amber: [240, 172, 30, 255],
        red: [226, 58, 42, 255],
        panel_bg: [43, 42, 40, 255],
        osd_bg: [43, 42, 40, 245],
        card_bg: [43, 42, 40, 255],
        raised: [62, 60, 57, 255],
        field_bg: [53, 51, 48, 255],
        track: [76, 74, 70, 255],
        hole: [36, 35, 33, 255],
        edge: [76, 74, 70, 255],
        lit: [255, 106, 19, 255],
        unlit: [76, 74, 70, 255],
        ground: [31, 30, 28, 255],
        icon: [240, 236, 228, 255],
    },
    parts: Parts::DEFAULT,
    base: Base::Braun,
};

/// An amber seven-segment display's.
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
        icon: [255, 226, 184, 255],
    },
    parts: Parts { numbers: Numbers::Segment, meter: Meter::Dots, toggle: Toggle::Dot, card: Card::Outline, ..Parts::DEFAULT },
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
            "icon" => &mut self.icon,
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
        assert_eq!(Base::NAMES.map(|n| Base::parse(n).unwrap().system_style()), ["list", "dots", "dots", "dots", "dots", "list"]);
        let mut p = DEFAULT.palette;
        *p.slot("lit").unwrap() = [1, 2, 3, 255];
        assert_eq!(p.lit, [1, 2, 3, 255]);
        assert!(p.slot("nope").is_none());
    }

    #[test]
    fn every_built_in_look_is_named_and_starts_from_itself() {
        for name in Base::NAMES {
            let base = Base::parse(name).unwrap();
            assert_eq!(base.look().base, base, "{name}");
            assert!(matches!(base.system_style(), "list" | "dots"));
        }
        assert_eq!((Base::Contrast.system_style(), Base::Braun.system_style()), ("dots", "list"));
    }

    #[test]
    fn square_corners_are_small_and_round_ones_as_asked() {
        assert_eq!(Parts::DEFAULT.radius(20), 20);
        assert_eq!((TERMINAL.parts.radius(20), TERMINAL.parts.radius(2)), (SQUARE, 2));
    }

    /// WCAG's contrast ratio of two colours.
    fn contrast(a: [u8; 4], b: [u8; 4]) -> f64 {
        let lum = |c: [u8; 4]| {
            let lin = |v: u8| {
                let v = v as f64 / 255.0;
                if v <= 0.04045 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) }
            };
            0.2126 * lin(c[0]) + 0.7152 * lin(c[1]) + 0.0722 * lin(c[2])
        };
        let (x, y) = (lum(a) + 0.05, lum(b) + 0.05);
        x.max(y) / x.min(y)
    }

    #[test]
    fn the_high_contrast_look_reads() {
        let p = CONTRAST.palette;
        for (what, text) in [("text", p.white), ("dim", p.dim), ("muted", p.muted), ("faint", p.faint), ("amber", p.amber), ("red", p.red)] {
            assert!(contrast(text, p.panel_bg) >= 7.0, "{what} on the panel: {:.1}", contrast(text, p.panel_bg));
        }
        assert!(contrast(p.unlit, p.panel_bg) >= 3.0 && contrast(p.lit, p.unlit) >= 3.0, "a dot off still shows, and differs from one on");
        assert!(contrast(p.accent, p.ground) >= 4.5 && contrast(p.white, p.accent) >= 4.5, "the accent on black, and text on the accent");
        assert_eq!((CONTRAST.parts.edge, p.edge), (2, [255, 255, 255, 255]));
    }
}
