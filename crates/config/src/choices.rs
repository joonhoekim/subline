//! Closed sets of words, each an enum: the settings whose words are read in more than one place
//! (the knob lists `NAMES`, the code reads it with `Settings::chosen` and matches the enum), and
//! control center's tiles.

use crate::{Kind, Knob, Settings};

/// A closed set of words a choice knob takes, in the knob's order.
pub trait Choice: Copy + 'static {
    const ALL: &'static [Self];
    const NAMES: &'static [&'static str];

    fn name(self) -> &'static str;
}

/// A closed set of names: the enum, then each variant and the word that names it outside.
macro_rules! named {
    ($(#[doc = $doc:literal])* $set:ident { $($variant:ident = $word:literal),+ $(,)? }) => {
        $(#[doc = $doc])*
        #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
        pub enum $set {
            $($variant,)+
        }

        impl $set {
            pub const ALL: &'static [Self] = &[$(Self::$variant,)+];
            pub const NAMES: &'static [&'static str] = &[$($word,)+];

            pub const fn name(self) -> &'static str {
                match self {
                    $(Self::$variant => $word,)+
                }
            }

            pub fn named(word: &str) -> Option<Self> {
                Self::ALL.iter().copied().find(|c| c.name() == word)
            }
        }
    };
}

/// One row a set of a choice knob's words; after `; from`, the sets another crate owns, with their
/// words there. `CHOICES` names each set's words for the test that holds the knobs' lists and
/// the reads against them.
macro_rules! choices {
    (
        $($(#[doc = $doc:literal])* $set:ident { $($variant:ident = $word:literal),+ $(,)? })*
        ; from $($(#[doc = $their_doc:literal])* $their:path),+ $(,)?
    ) => {
        $(
            named! { $(#[doc = $doc])* $set { $($variant = $word),+ } }

            impl Choice for $set {
                const ALL: &'static [Self] = $set::ALL;
                const NAMES: &'static [&'static str] = $set::NAMES;

                fn name(self) -> &'static str {
                    $set::name(self)
                }
            }
        )*

        $(
            impl Choice for $their {
                const ALL: &'static [Self] = <$their>::ALL;
                const NAMES: &'static [&'static str] = <$their>::NAMES;

                fn name(self) -> &'static str {
                    <$their>::name(self)
                }
            }
        )+

        #[cfg(test)]
        pub(crate) const CHOICES: &[(&str, &[&str])] = &[
            $((stringify!($set), $set::NAMES),)*
            $((stringify!($their), <$their>::NAMES),)+
        ];
    };
}

named! {
    /// A control center tile, by its name in `[control_center]`, in the order the tiles come
    /// where `order` does not put them.
    ControlTile {
        Wifi = "wifi",
        Bluetooth = "bluetooth",
        Airplane = "airplane",
        RotationLock = "rotation_lock",
        Keyboard = "keyboard",
        DoNotDisturb = "do_not_disturb",
        PowerSaver = "power_saver",
        DarkStyle = "dark_style",
        NightLight = "night_light",
        WhitePoint = "white_point",
        ScreenShader = "screen_shader",
        Microphone = "microphone",
        Recording = "recording",
        Lock = "lock",
        InputPad = "input_pad",
        LockHold = "lock_hold",
        KeepAwake = "keep_awake",
        ColorPicker = "color_picker",
        Torch = "torch",
        Hotspot = "hotspot",
        Haptics = "haptics",
        ResourceMonitor = "resource_monitor",
        PowerMode = "power_mode",
        Grayscale = "grayscale",
        InvertColors = "invert_colors",
        Vpn = "vpn",
        ChargeLimit = "charge_limit",
        ReduceMotion = "reduce_motion",
        FocusDim = "focus_dim",
    }
}

choices! {
    /// `keyboard.show`: when the on-screen keyboard comes up by itself.
    KeyboardShow { Auto = "auto", Typing = "typing", Manual = "manual" }
    /// `keyboard.adjust`: how the windows make room for the keyboard.
    KeyboardAdjust { Resize = "resize", Pan = "pan" }
    /// `keyboard.input_method`: who composes text for apps.
    Composer { Auto = "auto", Builtin = "builtin", External = "external" }
    /// `keyboard.right_alt_language`: whether the right Alt switches languages.
    RightAltLanguage { Auto = "auto", On = "on", Off = "off" }
    /// `keys.mod`: the key the shell's bindings hold.
    ModKey { Super = "super", Alt = "alt" }
    /// `night.schedule`.
    NightSchedule { Always = "always", Times = "times" }
    /// `overview.empty_style`: how an empty place is drawn.
    EmptyStyle { Hole = "hole", Translucent = "translucent", Frosted = "frosted" }
    /// `overview.lifted_style`: the place a lifted tile left, as an empty one or its own way.
    LiftedStyle { Follow = "follow", Hole = "hole", Translucent = "translucent", Frosted = "frosted" }
    /// `appearance.motion`.
    MotionLevel { Full = "full", Reduced = "reduced", Off = "off" }
    /// `focus.border_color`.
    BorderColor { Accent = "accent", Custom = "custom" }
    /// `focus.border_side`: the line inside the tile's edge, or around it in the gap.
    BorderSide { Inside = "inside", Outside = "outside" }
    /// `monitor.sensors`: whether temperatures are shown.
    Sensors { Auto = "auto", Never = "none" }
    /// `drawer.drop_effect`: how a tile let go over the dock leaves for its drawer.
    DrawerDrop { None = "none", Shrink = "shrink", Fade = "fade" }
    /// `top_bar.ssh`: the SSH mark with no login from another machine there, or only while one is.
    SshMark { Always = "always", Connected = "connected" }
    /// `background.fit`.
    BackgroundFit { Fill = "fill", Fit = "fit", Center = "center" }
    ; from
    /// `tiles.mode`: how a cell splits its tiles.
    subline_layout::TileMode,
    /// `tiles.main_side`.
    subline_layout::MainSide,
    /// `tiles.main_new`: where a new window goes in a cell with a main tile.
    subline_layout::MainNew,
}

impl LiftedStyle {
    /// As drawn, `empty` being how an empty place is.
    pub fn style(self, empty: EmptyStyle) -> EmptyStyle {
        match self {
            Self::Follow => empty,
            Self::Hole => EmptyStyle::Hole,
            Self::Translucent => EmptyStyle::Translucent,
            Self::Frosted => EmptyStyle::Frosted,
        }
    }
}

impl Settings {
    /// A choice knob's word as its set's variant. The knob lists `T::NAMES`, so the word is one
    /// of them; `every_key_the_code_reads_is_a_knob` holds each read's set against its knob.
    pub fn chosen<T: Choice>(&self, key: &str) -> T {
        debug_assert!(
            Knob::get(key)
                .is_some_and(|k| matches!(k.kind, Kind::Choice(names) if names == T::NAMES)),
            "{key} is not read as its own words"
        );
        let word = self.choice(key);
        T::ALL
            .iter()
            .copied()
            .find(|c| c.name() == word)
            .unwrap_or(T::ALL[0])
    }
}
