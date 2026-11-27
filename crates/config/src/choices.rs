//! The settings whose words are a closed set read in more than one place, each set an enum:
//! the knob lists `NAMES`, the code reads it with `Settings::chosen` and matches the enum.

use crate::{Kind, Knob, Settings};

/// A closed set of words a choice knob takes, in the knob's order.
pub trait Choice: Copy + 'static {
    const ALL: &'static [Self];
    const NAMES: &'static [&'static str];

    fn name(self) -> &'static str;
}

/// One row a set: the enum, then each variant and the word the file writes. `CHOICES` names
/// each set's words for the test that holds the knobs' lists and the reads against them.
macro_rules! choices {
    ($($(#[doc = $doc:literal])* $set:ident { $($variant:ident = $word:literal),+ $(,)? })*) => {
        $(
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
            }

            impl Choice for $set {
                const ALL: &'static [Self] = $set::ALL;
                const NAMES: &'static [&'static str] = $set::NAMES;

                fn name(self) -> &'static str {
                    $set::name(self)
                }
            }
        )*

        #[cfg(test)]
        pub(crate) const CHOICES: &[(&str, &[&str])] = &[$((stringify!($set), $set::NAMES),)*];
    };
}

choices! {
    /// `keyboard.show`: when the on-screen keyboard comes up by itself.
    KeyboardShow { Auto = "auto", Typing = "typing", Manual = "manual" }
    /// `keyboard.adjust`: how the windows make room for the keyboard.
    KeyboardAdjust { Resize = "resize", Pan = "pan" }
    /// `keyboard.input_method`: who composes text for apps.
    Composer { Auto = "auto", Builtin = "builtin", External = "external" }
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
    /// `monitor.sensors`: whether temperatures are shown.
    Sensors { Auto = "auto", Never = "none" }
    /// `background.fit`.
    BackgroundFit { Fill = "fill", Fit = "fit", Center = "center" }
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
