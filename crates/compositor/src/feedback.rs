//! What the shell gives back to a hand besides pixels. A part of the shell says what happened (a
//! `Cue`); the settings say what that is felt and heard as: a pulse of the motors, a sound, and
//! for each an event that tests and hooks read, told whether it was on.

use subline_config::{
    Settings,
    sound_pack::{Class, Pack},
};
use subline_ipc::FeedbackKind;

use crate::{haptics::Pattern, state::Subline};

/// What happened, for a hand to feel or an ear to hear.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Cue {
    /// A boundary passed under a moving finger: a stage of a gesture, a slot, a snap.
    Tick,
    /// A choice tapped.
    Tap,
    /// A finger landed on an on-screen keyboard key of a class.
    Key(Class),
    /// The volume was set.
    VolumeChange,
}

/// The theme sound of a volume change.
pub const VOLUME_CHANGE: &str = "audio-volume-change";

/// One way a cue is given: what it is called on the event, and whether the settings let it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Out {
    Haptic { name: &'static str, pattern: Option<Pattern>, on: bool },
    Sound { name: &'static str, on: bool },
    KeySound { class: Class, gain: f32, on: bool },
}

/// The key sounds' pack, made when first heard, and a little randomness to pick among a class's
/// sounds so a run of one key does not sound like a machine.
#[derive(Default)]
pub struct KeySounds {
    pack: Option<Pack>,
    seed: u32,
}

impl KeySounds {
    fn pick(&mut self, class: Class) -> Option<subline_config::sound_pack::Samples> {
        let pack = self.pack.get_or_insert_with(|| Pack::built_in("soft").expect("the soft pack is built in"));
        let sounds = pack.sounds(class);
        self.seed = self.seed.wrapping_mul(1_103_515_245).wrapping_add(12_345);
        sounds.get((self.seed >> 16) as usize % sounds.len().max(1)).cloned()
    }
}

/// The event's name of a key sound.
fn key_name(class: Class) -> &'static str {
    match class {
        Class::Letter => "key-letter",
        Class::Space => "key-space",
        Class::Enter => "key-enter",
        Class::Backspace => "key-backspace",
        Class::Modifier => "key-modifier",
        Class::Layer => "key-layer",
        Class::Other => "key-other",
    }
}

impl Cue {
    /// How the settings give this cue.
    pub fn outs(self, settings: &Settings) -> Vec<Out> {
        let gestures = settings.flag("haptics.enabled");
        match self {
            Self::Tick => vec![Out::Haptic { name: "tick", pattern: Some(Pattern::Tick), on: gestures }],
            Self::Tap => vec![Out::Haptic { name: "tap", pattern: None, on: gestures }],
            Self::Key(class) => vec![
                Out::Haptic { name: "key", pattern: Some(Pattern::Key), on: settings.flag("haptics.keys") },
                Out::KeySound { class, gain: settings.number("keyboard.sound_volume") as f32, on: settings.flag("keyboard.sound") },
            ],
            Self::VolumeChange => vec![Out::Sound { name: VOLUME_CHANGE, on: settings.flag("sound.volume_feedback") }],
        }
    }
}

impl Subline {
    pub fn cue(&mut self, cue: Cue) {
        for out in cue.outs(&self.settings) {
            match out {
                Out::Haptic { name, pattern, on } => {
                    tracing::debug!(name, on, "haptic");
                    self.emit(subline_ipc::Event::Feedback { kind: FeedbackKind::Haptic, name: name.to_owned(), on });
                    if let Some(pattern) = pattern.filter(|_| on) {
                        self.haptics.play(pattern);
                    }
                }
                Out::KeySound { class, gain, on } => {
                    self.emit(subline_ipc::Event::Feedback { kind: FeedbackKind::Sound, name: key_name(class).to_owned(), on });
                    if on && let Some(samples) = self.key_sounds.pick(class) {
                        self.providers.key_sound(samples, gain);
                    }
                }
                Out::Sound { name, on } => {
                    self.emit(subline_ipc::Event::Feedback { kind: FeedbackKind::Sound, name: name.to_owned(), on });
                    if on && !self.providers.send(crate::providers::SystemCommand::Sound(name)) {
                        crate::providers::sound::play(name);
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_and_gestures_are_turned_apart() {
        let (settings, _) = Settings::parse("[haptics]\nenabled = false\nkeys = true\n");
        assert_eq!(Cue::Tick.outs(&settings), [Out::Haptic { name: "tick", pattern: Some(Pattern::Tick), on: false }]);
        assert_eq!(Cue::Key(Class::Space).outs(&settings)[0], Out::Haptic { name: "key", pattern: Some(Pattern::Key), on: true });
        assert_eq!(Cue::Key(Class::Space).outs(&settings)[1], Out::KeySound { class: Class::Space, gain: 0.6, on: false }, "key sounds are off unless asked for");
        let (settings, _) = Settings::parse("[sound]\nvolume_feedback = false\n");
        assert_eq!(Cue::VolumeChange.outs(&settings), [Out::Sound { name: VOLUME_CHANGE, on: false }]);
    }
}
