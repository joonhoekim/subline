use std::time::Duration;

pub const WHITE: [u8; 4] = [235, 235, 235, 255];
pub const DIM: [u8; 4] = [180, 180, 180, 255];
pub const MUTED: [u8; 4] = [170, 170, 170, 255];
pub const FAINT: [u8; 4] = [150, 150, 150, 255];
pub const DIM_COOL: [u8; 4] = [160, 163, 170, 255];
pub const FAINT_COOL: [u8; 4] = [128, 131, 138, 255];
/// The default of `appearance.accent`; the focus line follows the setting, these shell parts do not yet.
pub const ACCENT: [u8; 4] = [53, 132, 228, 255];
/// Something near its limit, and at it.
pub const AMBER: [u8; 4] = [229, 165, 10, 255];
pub const RED: [u8; 4] = [237, 51, 59, 255];

pub const PANEL_BG: [u8; 4] = [33, 36, 41, 255];
pub const OSD_BG: [u8; 4] = [33, 36, 41, 245];
pub const CARD_BG: [u8; 4] = [33, 36, 41, 255];
pub const RAISED: [u8; 4] = [56, 59, 66, 255];
pub const FIELD_BG: [u8; 4] = [44, 47, 53, 255];
pub const TRACK: [u8; 4] = [70, 72, 78, 255];
pub const HOLE: [u8; 4] = [40, 42, 48, 255];

pub const FONT_SMALL: f32 = 12.0;
pub const FONT_LABEL: f32 = 13.0;
pub const FONT: f32 = 15.0;
pub const FONT_BODY: f32 = 16.0;
pub const FONT_DATE: f32 = 17.0;
pub const FONT_CLOCK: f32 = 52.0;

pub const RADIUS_SMALL: i32 = 12;
pub const RADIUS: i32 = 16;
pub const RADIUS_LARGE: i32 = 20;

/// The shell's spacing, in logical pixels: margins, paddings and the gaps between things.
pub const SPACE_XS: i32 = 4;
pub const SPACE_S: i32 = 8;
pub const SPACE_M: i32 = 12;
pub const SPACE_L: i32 = 16;
pub const SPACE_XL: i32 = 24;

/// How high a row a finger presses is, and a taller one.
pub const ROW: i32 = 44;
pub const ROW_TALL: i32 = 52;

pub const LONG_PRESS: Duration = Duration::from_millis(500);
/// Shorter on the keyboard, where holding a key is how its alternates are reached.
pub const OSK_LONG_PRESS: Duration = Duration::from_millis(420);

/// How far past its ends a scroll gives, as a share of the scrolled extent.
pub const GIVE: f64 = 0.1;
pub const DOCK_GIVE: f64 = 0.05;
/// How far past fully open a pulled-down panel or banner gives, as a share of its reveal.
pub const PANEL_GIVE: f64 = 0.08;
pub const BANNER_GIVE: f64 = 0.05;
