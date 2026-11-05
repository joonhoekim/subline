//! Colours that belong to one surface (the strip's boxes, the keyboard's keys): each a role in a
//! section of a look file's `[colors]`, as `[colors.strip] bg = "#000000"`. A look that does not
//! give one derives it from its shared colours, so a look of a few colours still reaches every
//! surface; the default look gives them all, as they were. Colours here are straight; the look
//! keeps them premultiplied.

use crate::Palette;

/// `c` seen through by `a`: its alpha times `a`.
fn alpha(c: [u8; 4], a: u8) -> [u8; 4] {
    [c[0], c[1], c[2], (c[3] as u32 * a as u32 / 255) as u8]
}

/// `a` towards `b` by `t`.
fn mix(a: [u8; 4], b: [u8; 4], t: f64) -> [u8; 4] {
    std::array::from_fn(|i| (a[i] as f64 + (b[i] as f64 - a[i] as f64) * t).round() as u8)
}

fn darken(c: [u8; 4], by: f64) -> [u8; 4] {
    mix(c, [0, 0, 0, c[3]], by)
}

macro_rules! roles {
    ($($section:literal $name:literal $role:ident: $derive:expr;)*) => {
        /// A surface's colour.
        #[derive(Debug, Clone, Copy, PartialEq, Eq)]
        #[repr(usize)]
        pub enum Role {
            $($role),*
        }

        /// Each role's section and name in a look file, in `Role`'s order.
        pub const ROLES: &[(&str, &str)] = &[$(($section, $name)),*];

        /// Every role, in order.
        pub const ALL: &[Role] = &[$(Role::$role),*];

        /// What a look that does not give `role` draws it in.
        pub(crate) fn derive(role: Role, p: &Palette) -> [u8; 4] {
            match role {
                $(Role::$role => {
                    let f: fn(&Palette) -> [u8; 4] = $derive;
                    f(p)
                })*
            }
        }
    };
}

roles! {
    "strip" "bg" StripBg: |p| darken(p.ground, 0.5);
    "strip" "shown" StripShown: |p| p.raised;
    "strip" "focus_bar" StripFocusBar: |p| p.lit;
    "strip" "dot" StripDot: |p| p.muted;
    "strip" "home_ring" StripHomeRing: |p| p.muted;
    "strip" "home_hole" StripHomeHole: |p| darken(p.ground, 0.5);
    "strip" "box_current" StripBoxCurrent: |p| p.lit;
    "strip" "box_idle" StripBoxIdle: |p| p.raised;
    "strip" "box_text_current" StripBoxTextCurrent: |p| p.ground;
    "strip" "cell_used" StripCellUsed: |p| p.faint;
    "strip" "grid_bg" StripGridBg: |p| p.track;
    "dock" "backdrop" DockBackdrop: |p| alpha(p.panel_bg, 235);
    "dock" "backdrop_light" DockBackdropLight: |p| alpha(p.raised, 235);
    "dock" "outline" DockOutline: |p| alpha(p.faint, 80);
    "dock" "separator" DockSeparator: |p| alpha(p.faint, 64);
    "dock" "dot" DockDot: |p| p.muted;
    "dock" "handle" DockHandle: |p| alpha(p.faint, 153);
    "notes" "card" NotesCard: |p| p.raised;
    "notes" "banner" NotesBanner: |p| p.field_bg;
    "notes" "action" NotesAction: |p| p.track;
    "notes" "icon" NotesIcon: |p| p.track;
    "notes" "peek" NotesPeek: |p| p.track;
    "notes" "peek_under" NotesPeekUnder: |p| p.raised;
    "control_center" "detail_on" CcDetailOn: |p| p.white;
    "control_center" "card" CcCard: |p| p.raised;
    "control_center" "danger" CcDanger: |p| darken(p.red, 0.5);
    "control_center" "hold_danger" CcHoldDanger: |p| p.red;
    "control_center" "key_cap" CcKeyCap: |p| alpha(p.white, 40);
    "overview" "button" OverviewButton: |p| alpha(p.panel_bg, 220);
    "overview" "raised" OverviewRaised: |p| alpha(p.raised, 240);
    "overview" "closing" OverviewClosing: |p| p.red;
    "overview" "current" OverviewCurrent: |p| alpha(darken(p.accent, 0.25), 235);
    "overview" "label_over" OverviewLabelOver: |p| alpha(p.scrim, 150);
    "keyboard" "panel" OskPanel: |p| darken(p.panel_bg, 0.3);
    "keyboard" "special" OskSpecial: |p| p.field_bg;
    "keyboard" "edge" OskEdge: |p| darken(p.ground, 0.7);
    "keyboard" "pressed" OskPressed: |p| mix(p.track, p.white, 0.1);
    "keyboard" "latched" OskLatched: |p| mix(p.raised, p.accent, 0.4);
    "keyboard" "locked" OskLocked: |p| p.accent;
    "keyboard" "lock_mark" OskLockMark: |p| p.white;
    "keyboard" "preview" OskPreview: |p| mix(p.raised, p.white, 0.25);
    "keyboard" "preview_picked" OskPreviewPicked: |p| p.accent;
    "keyboard" "preview_text" OskPreviewText: |p| p.white;
    "keyboard" "shadow" OskShadow: |p| p.scrim;
    "keyboard" "key" OskKey: |p| p.raised;
    "keyboard" "key_text" OskKeyText: |p| p.white;
    "keyboard" "special_text" OskSpecialText: |p| p.white;
    "keyboard" "enter" OskEnter: |p| p.field_bg;
    "keyboard" "enter_text" OskEnterText: |p| p.white;
    "keyboard" "hint" OskHint: |p| p.faint_cool;
    "keyboard" "language_dim" OskLanguageDim: |p| p.faint_cool;
    "home" "selection" HomeSelection: |p| darken(p.accent, 0.2);
    "home" "map_other" HomeMapOther: |p| p.faint;
    "home" "scrim" HomeScrim: |p| p.scrim;
    "home" "label_shadow" HomeLabelShadow: |p| p.scrim;
    "moves" "bg" MovesBg: |p| alpha(darken(p.ground, 0.6), 158);
    "moves" "used" MovesUsed: |p| alpha(p.lit, 150);
    "moves" "idle" MovesIdle: |p| alpha(p.lit, 31);
    "windows" "shadow" WindowsShadow: |p| alpha(p.scrim, 90);
    "windows" "pip_handle" WindowsPipHandle: |p| alpha(p.dim, 230);
    "windows" "launch" WindowsLaunch: |p| p.raised;
    "windows" "clear" WindowsClear: |p| darken(p.ground, 0.55);
    "indicator" "active" IndicatorActive: |p| alpha(p.white, 242);
    "indicator" "idle" IndicatorIdle: |p| alpha(p.white, 89);
    "indicator" "backdrop" IndicatorBackdrop: |p| alpha(p.scrim, 115);
    "status" "charging" StatusCharging: |_| [51, 209, 122, 255];
    "greeter" "bg" GreeterBg: |p| p.ground;
    "greeter" "field" GreeterField: |p| p.field_bg;
    "greeter" "picker" GreeterPicker: |p| p.raised;
    "greeter" "busy" GreeterBusy: |p| mix(p.raised, p.accent, 0.5);
    "greeter" "warn" GreeterWarn: |p| p.red;
}

pub const COUNT: usize = ROLES.len();

/// Roles that, not given, are another role as it came out rather than a shared colour: a look
/// that sets the keyboard's special keys has its Enter key so too. Each comes after what it is.
pub(crate) const FOLLOWS: &[(Role, Role)] = &[
    (Role::OskSpecialText, Role::OskKeyText),
    (Role::OskEnter, Role::OskSpecial),
    (Role::OskEnterText, Role::OskSpecialText),
    (Role::OskLanguageDim, Role::OskHint),
];

impl Role {
    pub fn by_name(section: &str, name: &str) -> Option<Role> {
        ROLES.iter().position(|r| *r == (section, name)).map(|i| ALL[i])
    }
}
