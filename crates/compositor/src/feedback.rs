//! What the shell gives back to a hand besides pixels. A part of the shell says what happened (a
//! `Cue`); the settings say what that is felt and heard as: a pulse of the motors, a sound, and
//! for each an event that tests and hooks read, told whether it was on.

use subline_config::Settings;
use subline_ipc::FeedbackKind;

use crate::{haptics::Pattern, state::Subline};

/// What happened, for a hand to feel or an ear to hear.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Cue {
    /// A boundary passed under a moving finger: a stage of a gesture, a slot, a snap.
    Tick,
    /// A choice tapped.
    Tap,
    /// A finger landed on an on-screen keyboard key.
    Key,
    /// The volume was set.
    VolumeChange,
}

/// The theme sound of a volume change.
pub const VOLUME_CHANGE: &str = "audio-volume-change";

/// One way a cue is given: what it is called on the event, and whether the settings let it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Out {
    Haptic { name: &'static str, pattern: Option<Pattern>, on: bool },
    Sound { name: &'static str, on: bool },
}

impl Cue {
    /// How the settings give this cue.
    pub fn outs(self, settings: &Settings) -> Vec<Out> {
        let gestures = settings.flag("haptics.enabled");
        match self {
            Self::Tick => vec![Out::Haptic { name: "tick", pattern: Some(Pattern::Tick), on: gestures }],
            Self::Tap => vec![Out::Haptic { name: "tap", pattern: None, on: gestures }],
            Self::Key => vec![Out::Haptic { name: "key", pattern: Some(Pattern::Key), on: settings.flag("haptics.keys") }],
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
        assert_eq!(Cue::Key.outs(&settings), [Out::Haptic { name: "key", pattern: Some(Pattern::Key), on: true }]);
        let (settings, _) = Settings::parse("[sound]\nvolume_feedback = false\n");
        assert_eq!(Cue::VolumeChange.outs(&settings), [Out::Sound { name: VOLUME_CHANGE, on: false }]);
    }
}
