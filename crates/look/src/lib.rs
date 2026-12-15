//! A look: the shell's colours and which shape its shared parts take, chosen as one. The built-in
//! looks are TOML files of the same form as one's own (`looks/`), read into the binary; a look file
//! of one's own starts from one of them and sets what differs. The look in use is one for the
//! whole process. Nothing here knows how the shell draws.

use std::sync::{
    RwLock,
    atomic::{AtomicU64, Ordering},
};

mod builtin;
pub mod file;
mod roles;
pub mod skin;

pub use builtin::{BUILT_IN, built_in};
pub use roles::{ROLES, Role};

macro_rules! palette {
    ($($(#[$about:meta])* $name:literal $field:ident;)*) => {
        #[derive(Debug, Clone, Copy, PartialEq, Eq)]
        pub struct Palette {
            $($(#[$about])* pub $field: [u8; 4]),*
        }

        /// The shared colours by their names in a look file, in the order one is written in.
        pub const COLORS: &[&str] = &[$($name),*];

        impl Palette {
            pub(crate) const BLANK: Palette = Palette { $($field: [0; 4]),* };

            fn colors_mut(&mut self) -> [&mut [u8; 4]; COLORS.len()] {
                [$(&mut self.$field),*]
            }

            /// The colour of `name` in a look file, to be set.
            pub fn slot(&mut self, name: &str) -> Option<&mut [u8; 4]> {
                match name {
                    $($name => Some(&mut self.$field),)*
                    _ => None,
                }
            }
        }
    };
}

palette! {
    "text" white;
    "dim" dim;
    "muted" muted;
    "faint" faint;
    "dim_cool" dim_cool;
    "faint_cool" faint_cool;
    "accent" accent;
    "amber" amber;
    "red" red;
    "panel" panel_bg;
    "osd" osd_bg;
    "card" card_bg;
    "raised" raised;
    "field" field_bg;
    "track" track;
    "hole" hole;
    /// A card's outline where cards are outlined.
    "edge" edge;
    /// A dot lit, and one not.
    "lit" lit;
    "unlit" unlit;
    /// Behind home and the empty places.
    "ground" ground;
    /// What symbolic icons are drawn in.
    "icon" icon;
    /// What the shell lays over things to set them back: black on a dark look.
    "scrim" scrim;
}

/// An enum a look file names by words.
macro_rules! words {
    ($(#[$about:meta])* $enum:ident { $($(#[$each:meta])* $variant:ident $word:literal),* $(,)? }) => {
        $(#[$about])*
        #[derive(Debug, Clone, Copy, PartialEq, Eq)]
        pub enum $enum {
            $($(#[$each])* $variant),*
        }

        impl $enum {
            pub const WORDS: &[&str] = &[$($word),*];

            pub const fn word(self) -> &'static str {
                match self {
                    $($enum::$variant => $word),*
                }
            }

            pub(crate) fn of(word: &str) -> Option<Self> {
                match word {
                    $($word => Some($enum::$variant),)*
                    _ => None,
                }
            }
        }
    };
}
pub(crate) use words;

words!(Numbers { Shell "shell", Dots "dots", Segment "segment" });
words!(Meter { Bar "bar", Dots "dots" });
words!(Toggle { Fill "fill", Dot "dot" });
words!(Card { Fill "fill", Outline "outline" });
words!(Corners {
    Round "round",
    /// Cards, panels and buttons nearly square; dots stay round.
    Square "square",
});
words!(Font { Shell "shell", Mono "mono" });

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
    /// The corner radius of a card, panel or button whose radius is `radius` where corners are round.
    pub fn radius(self, radius: i32) -> i32 {
        match self.corners {
            Corners::Round => radius,
            Corners::Square => radius.min(SQUARE),
        }
    }
}

/// A square corner's radius.
pub(crate) const SQUARE: i32 = 3;

words!(
    /// Whether a look is dark or light, as apps are told.
    Tone { Dark "dark", Light "light" }
);
words!(System { List "list", Cards "cards", Dots "dots" });
words!(
    /// What a glass panel does with what is under it, before its tint and rim.
    Material {
        /// Blurred under the tint.
        Frosted "frosted",
        /// Bent toward the edge as a lens bends it, lit along the rim.
        Liquid "liquid",
    }
);

/// Panels that show what is under them blurred or bent: drawn only on the GPU, and as
/// `fallback` where there is none.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Glass {
    pub material: Material,
    /// How far what is under it blurs, in logical pixels.
    pub blur: f32,
    /// How far the edge bends what is under it, in logical pixels.
    pub refraction: f32,
    /// How bright the rim's light is, 0..1.
    pub rim: f32,
    /// How much its panels' colours cover what is under them, 0..1: their alpha as glass.
    pub opacity: f32,
    /// The built-in look drawn where there is no GPU.
    pub fallback: &'static str,
}

impl Eq for Glass {}

impl Glass {
    /// Its numbers by name, as a look file and the tunes name them: the most each may be, and
    /// the step the settings app turns it by.
    pub(crate) const NUMBERS: [(&'static str, f32, f32); 4] = [
        ("opacity", 1.0, 0.05),
        ("blur", 40.0, 1.0),
        ("refraction", 40.0, 1.0),
        ("rim", 1.0, 0.05),
    ];

    pub(crate) fn number(&mut self, name: &str) -> Option<&mut f32> {
        Some(match name {
            "opacity" => &mut self.opacity,
            "blur" => &mut self.blur,
            "refraction" => &mut self.refraction,
            "rim" => &mut self.rim,
            _ => return None,
        })
    }
}

/// A number a look lets one turn without a look file of one's own: the settings app shows it under
/// the look, and the config keeps it as `[look.<name>] <tune> = …`. From 0 to `max`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Tune {
    pub name: &'static str,
    pub max: f32,
    pub step: f32,
    /// What the look gives.
    pub value: f32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Look {
    pub palette: Palette,
    pub parts: Parts,
    /// Its panels are glass.
    pub glass: Option<Glass>,
    /// The built-in look it is, or starts from.
    pub base: &'static str,
    /// What `panel.system_style = "follow"` shows.
    pub system: System,
    /// What apps are told: a light look tells them light whatever `appearance.dark` says.
    pub apps: Tone,
    /// Each surface's colours, by `Role`, premultiplied.
    pub roles: [[u8; 4]; roles::COUNT],
    /// The roles its file gave; the others follow its shared colours.
    pub given: u128,
}

const _: () = assert!(roles::COUNT <= 128);

impl Look {
    pub fn role(&self, role: Role) -> [u8; 4] {
        self.roles[role as usize]
    }

    /// The numbers it lets one turn.
    pub fn tunes(&self) -> Vec<Tune> {
        let Some(mut glass) = self.glass else {
            return Vec::new();
        };
        Glass::NUMBERS
            .iter()
            .map(|&(name, max, step)| Tune {
                name,
                max,
                step,
                value: *glass.number(name).expect("glass has its numbers"),
            })
            .collect()
    }

    /// The look with the tunes `values` names turned, held in range; a name it has no tune of
    /// is left.
    pub fn tuned<'a>(mut self, values: impl IntoIterator<Item = (&'a str, f64)>) -> Look {
        for (name, value) in values {
            let Some(&(_, max, _)) = Glass::NUMBERS.iter().find(|(n, ..)| *n == name) else {
                continue;
            };
            if let Some(number) = self.glass.as_mut().and_then(|g| g.number(name)) {
                *number = (value as f32).clamp(0.0, max);
            }
        }
        self
    }

    /// The look with `accent` for its accent, and what follows the accent with it.
    pub fn with_accent(mut self, [r, g, b]: [u8; 3]) -> Look {
        self.palette.accent = [r, g, b, 255];
        self.derive();
        self
    }

    /// `derive` for a look file over `base` that gives the surfaces' colours `own`: one that
    /// only `base` gave follows again what it follows, where that is not as it was in `base`.
    pub(crate) fn derive_over(&mut self, base: &Look, own: u128) {
        let follows = |role: Role| roles::FOLLOWS.iter().any(|(r, _)| *r == role);
        for (i, &role) in roles::ALL.iter().enumerate() {
            if own & (1 << i) == 0
                && !follows(role)
                && roles::derive(role, &self.palette) != roles::derive(role, &base.palette)
            {
                self.given &= !(1 << i);
            }
        }
        self.derive();
        for &(role, of) in roles::FOLLOWS {
            let i = role as usize;
            if own & (1 << i) == 0 && self.roles[of as usize] != base.roles[of as usize] {
                self.given &= !(1 << i);
                self.roles[i] = self.roles[of as usize];
            }
        }
    }

    pub(crate) fn derive(&mut self) {
        for (i, role) in roles::ALL.iter().enumerate() {
            if self.given & (1 << i) == 0 {
                self.roles[i] = premultiply(roles::derive(*role, &self.palette));
            }
        }
        for &(role, of) in roles::FOLLOWS {
            if self.given & (1 << role as usize) == 0 {
                self.roles[role as usize] = self.roles[of as usize];
            }
        }
    }
}

/// `c` premultiplied by its alpha, rounded.
pub(crate) fn premultiply(c: [u8; 4]) -> [u8; 4] {
    let a = c[3] as f64 / 255.0;
    [
        (c[0] as f64 * a).round() as u8,
        (c[1] as f64 * a).round() as u8,
        (c[2] as f64 * a).round() as u8,
        c[3],
    ]
}

/// `c` as it is before its alpha is multiplied in, as files and colour pickers have it.
pub fn straight(c: [u8; 4]) -> [u8; 4] {
    let a = u32::from(c[3]);
    let up = |v: u8| {
        (u32::from(v) * 255)
            .checked_div(a)
            .map_or(0, |v| v.min(255) as u8)
    };
    [up(c[0]), up(c[1]), up(c[2]), c[3]]
}

/// The shell as it was drawn before looks.
pub fn default() -> Look {
    built_in("default").expect("the default look is built in")
}

static CURRENT: RwLock<Option<Look>> = RwLock::new(None);
static GENERATION: AtomicU64 = AtomicU64::new(0);

/// The look in use.
pub fn current() -> Look {
    CURRENT
        .read()
        .unwrap_or_else(|e| e.into_inner())
        .unwrap_or_else(default)
}

/// The look's shared colours, premultiplied by their alpha as the shell's shapes take them (the
/// same as they are where a colour is opaque).
pub fn pal() -> Palette {
    current().palette.premultiplied()
}

pub fn parts() -> Parts {
    current().parts
}

/// A surface's colour in the look in use.
pub fn role(role: Role) -> [u8; 4] {
    current().role(role)
}

/// The same as a renderer's solid colour takes it, 0..1.
pub fn role_f32(role: Role) -> [f32; 4] {
    self::role(role).map(|c| c as f32 / 255.0)
}

/// Whether it changed.
pub fn set(look: Look) -> bool {
    let mut now = CURRENT.write().unwrap_or_else(|e| e.into_inner());
    let changed = now.unwrap_or_else(default) != look;
    *now = Some(look);
    if changed {
        GENERATION.fetch_add(1, Ordering::Relaxed);
    }
    changed
}

/// Moves on whenever the look changes: for what is kept drawn.
pub fn generation() -> u64 {
    GENERATION.load(Ordering::Relaxed)
}

/// The least contrast a label keeps the look's text at: WCAG's for large text.
const READS: f64 = 3.0;

/// WCAG's contrast ratio of two colours.
pub fn contrast(a: [u8; 4], b: [u8; 4]) -> f64 {
    let lum = |c: [u8; 4]| {
        let lin = |v: u8| {
            let v = v as f64 / 255.0;
            if v <= 0.04045 {
                v / 12.92
            } else {
                ((v + 0.055) / 1.055).powf(2.4)
            }
        };
        0.2126 * lin(c[0]) + 0.7152 * lin(c[1]) + 0.0722 * lin(c[2])
    };
    let (x, y) = (lum(a) + 0.05, lum(b) + 0.05);
    x.max(y) / x.min(y)
}

impl Palette {
    pub fn premultiplied(mut self) -> Palette {
        for c in self.colors_mut() {
            *c = premultiply(*c);
        }
        self
    }

    /// What a label over `fill` is written in: the look's text where it reads there, else
    /// whichever of the text and the ground stands out more.
    pub fn on(&self, fill: [u8; 4]) -> [u8; 4] {
        let (text, ground) = (contrast(self.white, fill), contrast(self.ground, fill));
        if text >= READS || text >= ground {
            self.white
        } else {
            self.ground
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use subline_desktop::theme;

    fn look(name: &str) -> Look {
        built_in(name).unwrap()
    }

    #[test]
    fn the_default_look_is_the_theme_the_shell_had() {
        let p = default().palette.premultiplied();
        assert_eq!(
            [p.white, p.dim, p.muted, p.faint, p.dim_cool, p.faint_cool],
            [
                theme::WHITE,
                theme::DIM,
                theme::MUTED,
                theme::FAINT,
                theme::DIM_COOL,
                theme::FAINT_COOL
            ]
        );
        assert_eq!(
            [
                p.accent, p.amber, p.red, p.panel_bg, p.osd_bg, p.card_bg, p.raised, p.field_bg,
                p.track, p.hole
            ],
            [
                theme::ACCENT,
                theme::AMBER,
                theme::RED,
                theme::PANEL_BG,
                theme::OSD_BG,
                theme::CARD_BG,
                theme::RAISED,
                theme::FIELD_BG,
                theme::TRACK,
                theme::HOLE
            ]
        );
        assert_eq!(
            (p.edge, p.lit, p.unlit, p.ground, p.icon),
            (
                theme::RAISED,
                theme::WHITE,
                theme::TRACK,
                [28, 31, 36, 255],
                [255; 4]
            )
        );
        assert_eq!(
            default().parts,
            Parts {
                numbers: Numbers::Shell,
                meter: Meter::Bar,
                toggle: Toggle::Fill,
                card: Card::Fill,
                edge: 1,
                corners: Corners::Round,
                font: Font::Shell
            }
        );
        assert_eq!(current(), default(), "the default until one is set");
        assert_eq!(
            pal().osd_bg,
            theme::OSD_BG,
            "premultiplied, the same as the shell drew it"
        );
    }

    #[test]
    fn every_built_in_look_reads_and_is_itself() {
        for name in BUILT_IN {
            assert_eq!(look(name).base, name);
        }
        assert_eq!(
            BUILT_IN.map(|n| look(n).system),
            [
                System::List,
                System::Dots,
                System::Dots,
                System::Dots,
                System::Dots,
                System::List,
                System::List,
                System::List,
                System::List
            ]
        );
        assert_eq!(
            BUILT_IN.map(|n| look(n).apps == Tone::Light),
            [false, false, false, false, false, false, true, false, false]
        );
        assert_eq!(
            (
                look("segment").parts.numbers,
                look("terminal").parts.font,
                look("contrast").parts.edge
            ),
            (Numbers::Segment, Font::Mono, 2)
        );
        assert_eq!(
            BUILT_IN.map(|n| look(n).glass.is_some()),
            [false, false, false, false, false, false, false, false, true]
        );
        assert!(
            BUILT_IN
                .iter()
                .filter_map(|n| look(n).glass)
                .all(|g| look(g.fallback).glass.is_none()),
            "a glass look falls back to one that is not"
        );
        let mut p = default().palette;
        *p.slot("lit").unwrap() = [1, 2, 3, 255];
        assert_eq!(p.lit, [1, 2, 3, 255]);
        assert!(p.slot("nope").is_none());
    }

    /// A label over a fill reads in every look: the look's text where it can, the ground over the
    /// warm accents and over the lit colour.
    #[test]
    fn a_label_over_a_fill_reads() {
        for name in BUILT_IN {
            let p = look(name).palette;
            for (what, fill) in [("the accent", p.accent), ("lit", p.lit)] {
                assert!(
                    contrast(p.on(fill), fill) >= READS,
                    "{name}: a label over {what}: {:.1}",
                    contrast(p.on(fill), fill)
                );
            }
            assert_eq!(p.on(p.lit), p.ground, "{name}: the login button's label");
        }
        let dark_on_accent: Vec<_> = BUILT_IN
            .iter()
            .copied()
            .filter(|n| {
                let p = look(n).palette;
                p.on(p.accent) == p.ground
            })
            .collect();
        assert_eq!(dark_on_accent, ["segment", "braun"]);
    }

    #[test]
    fn square_corners_are_small_and_round_ones_as_asked() {
        assert_eq!(default().parts.radius(20), 20);
        assert_eq!(
            (
                look("terminal").parts.radius(20),
                look("terminal").parts.radius(2)
            ),
            (SQUARE, 2)
        );
    }

    #[test]
    fn the_high_contrast_look_reads() {
        let p = look("contrast").palette;
        for (what, text) in [
            ("text", p.white),
            ("dim", p.dim),
            ("muted", p.muted),
            ("faint", p.faint),
            ("amber", p.amber),
            ("red", p.red),
        ] {
            assert!(
                contrast(text, p.panel_bg) >= 7.0,
                "{what} on the panel: {:.1}",
                contrast(text, p.panel_bg)
            );
        }
        assert!(
            contrast(p.unlit, p.panel_bg) >= 3.0 && contrast(p.lit, p.unlit) >= 3.0,
            "a dot off still shows, and differs from one on"
        );
        assert!(
            contrast(p.accent, p.ground) >= 4.5 && contrast(p.white, p.accent) >= 4.5,
            "the accent on black, and text on the accent"
        );
        assert_eq!(p.edge, [255, 255, 255, 255]);
    }

    #[test]
    fn a_look_file_starts_from_its_base_and_sets_what_it_says() {
        assert_eq!(file::parse(""), Ok(default()));
        let mine =
            file::parse("base = \"dots\"\n[colors]\nlit = \"#ffb000\"\n[parts]\nmeter = \"bar\"\n")
                .unwrap();
        assert_eq!(
            (
                mine.base,
                mine.palette.lit,
                mine.palette.unlit,
                mine.parts.meter,
                mine.parts.toggle,
                mine.system
            ),
            (
                "dots",
                [255, 176, 0, 255],
                look("dots").palette.unlit,
                Meter::Bar,
                Toggle::Dot,
                System::Dots
            )
        );
        assert_eq!(
            file::parse("[follow]\nsystem = \"cards\"\n").map(|l| l.system),
            Ok(System::Cards)
        );
        assert_eq!(
            file::parse("[parts]\nnumbers = \"segment\"\n[follow]\nsystem = \"dots\"\n").map(|l| (
                l.base,
                l.parts.numbers,
                l.system
            )),
            Ok(("default", Numbers::Segment, System::Dots))
        );
        assert_eq!(file::parse("base = \"segment\"\n"), Ok(look("segment")));
        assert!(
            file::parse("[parts]\nnumbers = \"segments\"\n")
                .is_err_and(|e| e.contains("shell, dots, segment"))
        );
        let mono = file::parse("[parts]\ncorners = \"square\"\nfont = \"mono\"\nedge = 2\n[colors]\nicon = \"#33ff66\"\n").unwrap();
        assert_eq!(
            (
                mono.parts.edge,
                mono.parts.corners,
                mono.parts.font,
                mono.palette.icon
            ),
            (2, Corners::Square, Font::Mono, [0x33, 0xff, 0x66, 255])
        );
        for broken in [
            "base = \"crystal\"",
            "[colors]\nlitt = \"#fff000\"",
            "[colors]\nlit = \"red\"",
            "[parts]\nmeter = \"ring\"",
            "[parts]\nicons = \"mono\"",
            "layout = 1",
            "[[colors]]",
            "[parts]\nedge = 3",
            "[parts]\nedge = \"2\"",
            "[parts]\ncorners = \"bevel\"",
            "[parts]\nfont = 1",
            "[follow]\nsystem = \"graphs\"",
            "[follow]\nlock = \"e\"",
            "[glass]\nblur = 41",
            "[glass]\nmaterial = \"water\"",
            "[glass]\nfallback = \"glass\"",
            "[glass]\nshine = 1",
            "name = 3",
        ] {
            assert!(file::parse(broken).is_err(), "{broken}");
        }
    }

    #[test]
    fn a_glass_look_file_sets_what_differs_from_its_base() {
        let frosted =
            file::parse("base = \"glass\"\n[glass]\nmaterial = \"frosted\"\nblur = 20\n").unwrap();
        let glass = look("glass").glass.unwrap();
        assert_eq!(
            frosted.glass,
            Some(Glass {
                material: Material::Frosted,
                blur: 20.0,
                ..glass
            })
        );
        let mine = file::parse("base = \"dots\"\n[glass]\nrim = 0.5\nfallback = \"dots\"\n")
            .unwrap()
            .glass
            .unwrap();
        assert_eq!(
            (mine.material, mine.rim, mine.fallback),
            (Material::Frosted, 0.5, "dots"),
            "glass over a look that had none"
        );
    }

    #[test]
    fn a_glass_look_turns_its_numbers_and_writes_them_down() {
        let glass = look("glass");
        assert_eq!(
            glass
                .tunes()
                .iter()
                .map(|t| (t.name, t.value))
                .collect::<Vec<_>>(),
            [
                ("opacity", 0.45),
                ("blur", 6.0),
                ("refraction", 18.0),
                ("rim", 0.7)
            ]
        );
        assert!(look("dots").tunes().is_empty());
        let tuned = glass.tuned([("opacity", 0.2), ("blur", 90.0), ("shine", 1.0)]);
        assert_eq!(
            tuned.glass.map(|g| (g.opacity, g.blur, g.refraction)),
            Some((0.2, 40.0, 18.0)),
            "held in range, an unknown one left"
        );
        assert_eq!(look("dots").tuned([("opacity", 0.2)]), look("dots"));
        assert_eq!(
            file::with_tunes("base = \"glass\"\n", &tuned).and_then(|t| file::parse(&t)),
            Ok(tuned)
        );
        let mine = "base = \"dots\"\n[glass]\nrim = 0.5\n";
        let turned = file::parse(mine).unwrap().tuned([("rim", 0.25)]);
        assert_eq!(
            file::with_tunes(mine, &turned).and_then(|t| file::parse(&t)),
            Ok(turned),
            "over the file's own glass"
        );
        assert_eq!(
            file::with_tunes("base = \"dots\"\n", &look("dots")).as_deref(),
            Ok("base = \"dots\"\n")
        );
    }

    #[test]
    fn surfaces_take_their_own_colours_or_follow_the_shared_ones() {
        let all = (1u128 << roles::COUNT) - 1;
        assert_eq!(
            default().given,
            all,
            "the default gives every surface's colours"
        );
        assert_eq!(
            (
                default().role(Role::TopBarBg),
                default().role(Role::OskPanel)
            ),
            ([0, 0, 0, 255], [20, 23, 26, 255])
        );
        let seen_through = [
            Role::DockBackdrop,
            Role::DockOutline,
            Role::OverviewButton,
            Role::OverviewRaised,
            Role::OverviewCurrent,
            Role::MovesBg,
            Role::CcKeyCap,
            Role::WindowsPipHandle,
            Role::DockHandle,
        ];
        assert_eq!(
            seen_through.map(|r| default().role(r)),
            [
                [30, 33, 38, 235],
                [80, 80, 80, 80],
                [24, 24, 26, 220],
                [66, 67, 72, 240],
                [52, 92, 150, 235],
                [11, 11, 14, 158],
                [40, 40, 40, 40],
                [210, 210, 210, 230],
                [84, 84, 84, 153]
            ],
            "written straight, kept premultiplied as the shell drew them"
        );
        let dots = look("dots");
        assert_eq!(dots.given, 0);
        assert_eq!(
            (
                dots.role(Role::TopBarBoxCurrent),
                dots.role(Role::OskLocked)
            ),
            (dots.palette.lit, dots.palette.accent)
        );
        let mine = file::parse(
            "base = \"dots\"\n[colors]\nlit = \"#ffb000\"\n[colors.top_bar]\nbg = \"#102030\"\n",
        )
        .unwrap();
        assert_eq!(
            (mine.role(Role::TopBarBg), mine.role(Role::TopBarBoxCurrent)),
            ([16, 32, 48, 255], [255, 176, 0, 255]),
            "what it gives, and what follows its lit"
        );
        assert!(
            file::parse("[colors.top_bar]\nbgg = \"#000000\"\n")
                .is_err_and(|e| e.contains("colors.top_bar.bgg"))
        );
        assert!(file::parse("[colors.dock]\nbg = \"#000000\"\n").is_err());
        assert_eq!(
            (
                default().apps,
                file::parse("[follow]\napps = \"light\"\n").map(|l| l.apps)
            ),
            (Tone::Dark, Ok(Tone::Light))
        );
        assert!(file::parse("[follow]\napps = \"grey\"\n").is_err());
        assert_eq!(ROLES.len(), roles::COUNT);
    }

    #[test]
    fn a_built_in_look_gives_everything() {
        assert!(
            file::parse_built_in("x", "[colors]\ntext = \"#ffffff\"\n")
                .is_err_and(|e| e.contains("colors.dim"))
        );
        assert!(file::parse_built_in("x", "base = \"dots\"\n").is_err());
    }

    #[test]
    fn a_changed_colour_reaches_the_surfaces_its_base_coloured() {
        let base = default();
        assert_ne!(base.role(Role::DockBackdrop)[..3], [0x10, 0x20, 0x30]);
        let mine = file::parse(
            "[colors]\npanel = \"#102030\"\ntext = \"#ffd27a\"\n[colors.keyboard]\nspecial = \"#402000\"\n[colors.notes]\naction = \"#010203\"\n",
        )
        .unwrap();
        assert_eq!(
            mine.role(Role::DockBackdrop),
            premultiply([0x10, 0x20, 0x30, 235]),
            "follows the panel"
        );
        assert_eq!(mine.role(Role::OskEnterText), [0xff, 0xd2, 0x7a, 255]);
        assert_eq!(
            mine.role(Role::OskEnter),
            [0x40, 0x20, 0, 255],
            "the special keys' own"
        );
        assert_eq!(mine.role(Role::NotesAction), [1, 2, 3, 255]);
        assert_eq!(
            mine.role(Role::TopBarBg),
            base.role(Role::TopBarBg),
            "what it did not touch stays as the base gave it"
        );
        assert_eq!(
            file::parse("[colors]\npanel = \"#212429\"\n"),
            Ok(base),
            "the same colour again changes nothing"
        );
    }

    #[test]
    fn a_look_written_down_reads_back_as_it_is() {
        let about = |key: &str| format!("about {key}");
        for name in BUILT_IN {
            let look = look(name).tuned([("opacity", 0.35)]);
            let text = file::to_text(&look, "My \"look\"", &about);
            assert_eq!(file::parse(&text), Ok(look), "{name}:\n{text}");
            assert_eq!(file::name(&text).as_deref(), Some("My \"look\""));
            let uncommented: String = text
                .split_once("# about surfaces\n")
                .unwrap()
                .1
                .lines()
                .map(|l| format!("{}\n", l.trim_start_matches('#').trim_start()))
                .collect();
            assert!(
                file::parse(&uncommented).is_ok(),
                "{name}'s surfaces, uncommented: {:?}",
                file::parse(&uncommented)
            );
        }
    }

    #[test]
    fn glass_can_be_taken_off_and_keeps_its_numbers() {
        let off =
            file::parse("base = \"glass\"\n[glass]\nmaterial = \"none\"\nblur = 20\n").unwrap();
        assert_eq!(off.glass, None);
        assert!(
            file::parse("[glass]\nmaterial = \"none\"\nblur = 99\n").is_err(),
            "read as strictly"
        );
    }

    #[test]
    fn a_broken_file_says_where() {
        assert!(file::parse("base = \"dots\"\n[colors\n").is_err_and(|e| e.starts_with("line 2:")));
        assert!(file::parse("[glass]\nfallback = \"glass\"\n").is_err_and(|e| e.contains("veil")));
    }

    #[test]
    fn the_examples_are_good_looks() {
        for text in [
            include_str!("../../../tools/looks/amber.toml"),
            include_str!("../../../tools/looks/soft.toml"),
        ] {
            assert!(file::parse(text).is_ok(), "{text}");
        }
    }
}
