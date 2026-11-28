//! What the shell gives back to a hand besides pixels. A part of the shell says what happened (a
//! `Cue`); the settings say what that is felt and heard as: a pulse of the motors, a sound, and
//! for each an event that tests and hooks read, told whether it was on.

use smithay::reexports::calloop::timer::{TimeoutAction, Timer};
use subline_config::{
    Settings,
    file::Chosen,
    sound_pack::{self, Class, KeyId, Pack},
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
    /// A thing done that cannot be undone: a row closed, the lock gone.
    Done,
    /// What the hand asked for was refused.
    Refused,
    /// A finger landed on an on-screen keyboard key of a class; which key, unless it is not to be
    /// told apart (a password's).
    Key(Class, Option<KeyId>),
    /// The volume was set.
    VolumeChange,
    /// A timer ran out.
    TimeUp,
}

/// The theme sound of a volume change.
pub const VOLUME_CHANGE: &str = "audio-volume-change";

/// The theme sound of a timer run out.
pub const TIME_UP: &str = "alarm-clock-elapsed";

/// One way a cue is given: what it is called on the event, and whether the settings let it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Out {
    Haptic {
        name: &'static str,
        pattern: Option<Pattern>,
        on: bool,
    },
    Sound {
        name: &'static str,
        on: bool,
    },
    /// The key's class as heard (`sound` is the class whose sounds it makes) and how loud.
    KeySound {
        class: Class,
        sound: Class,
        key: Option<KeyId>,
        gain: f32,
        on: bool,
    },
}

/// What a cue is given by: the motors and the keyboard's sounds.
#[derive(Default)]
pub struct Feedback {
    /// Opened where the backend may have motors, so headless tests stay still.
    pub haptics: crate::haptics::Haptics,
    pub key_sounds: KeySounds,
}

/// `keyboard.sound_pack` and the pack it names, read when chosen and again when its file
/// changes, and a little randomness to pick among a class's sounds so a run of one key does not
/// sound like a machine.
#[derive(Default)]
pub struct KeySounds {
    chosen: Chosen,
    pack: Option<Pack>,
    seed: u32,
}

impl KeySounds {
    fn pick(&mut self, class: Class, key: Option<KeyId>) -> Option<sound_pack::Samples> {
        let pack = self
            .pack
            .get_or_insert_with(|| Pack::built_in("soft").expect("the soft pack is built in"));
        let sounds = pack.sounds_for(class, key);
        self.seed = self.seed.wrapping_mul(1_103_515_245).wrapping_add(12_345);
        sounds
            .get((self.seed >> 16) as usize % sounds.len().max(1))
            .cloned()
    }

    /// The pack chosen read; a broken or missing one leaves `soft`, with one warning for it.
    fn load(&mut self) {
        let built_in = Pack::built_in(self.chosen.name());
        self.pack = crate::settings::picked(
            &mut self.chosen,
            "keyboard.sound_pack",
            built_in,
            sound_pack::load,
            "not a pack: soft, click, typewriter or a folder's name of letters, digits, - and _",
            "the soft pack sounds",
        );
    }
}

/// The class whose sounds `class` makes, as `keyboard.sound_<class>` says: `None` for silence.
fn sounds_as(settings: &Settings, class: Class) -> Option<Class> {
    let key = format!("keyboard.sound_{}", class.name());
    match settings.choice(&key) {
        "none" => None,
        "pack" => Some(class),
        other => Some(
            Class::ALL
                .into_iter()
                .find(|c| c.name() == other)
                .unwrap_or(class),
        ),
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
        let haptics = settings.flag("haptics.enabled");
        match self {
            Self::Tick => vec![Out::Haptic {
                name: "tick",
                pattern: Some(Pattern::Tick),
                on: haptics,
            }],
            Self::Tap => vec![Out::Haptic {
                name: "tap",
                pattern: None,
                on: haptics,
            }],
            Self::Done => vec![Out::Haptic {
                name: "double",
                pattern: Some(Pattern::Double),
                on: haptics,
            }],
            Self::Refused => vec![Out::Haptic {
                name: "buzz",
                pattern: Some(Pattern::Buzz),
                on: haptics,
            }],
            Self::Key(class, key) => {
                let sound = sounds_as(settings, class);
                let gain = settings.number("keyboard.sound_volume")
                    * settings.number(&format!("keyboard.sound_{}_volume", class.name()));
                vec![
                    Out::Haptic {
                        name: "key",
                        pattern: Some(Pattern::Key),
                        on: haptics && settings.flag("haptics.keys"),
                    },
                    Out::KeySound {
                        class,
                        sound: sound.unwrap_or(class),
                        key,
                        gain: gain as f32,
                        on: settings.flag("keyboard.sound") && sound.is_some() && gain > 0.0,
                    },
                ]
            }
            Self::VolumeChange => vec![Out::Sound {
                name: VOLUME_CHANGE,
                on: settings.flag("sound.volume_feedback"),
            }],
            // An alarm the owner set: heard whatever the feedback sounds are set to.
            Self::TimeUp => vec![
                Out::Haptic {
                    name: "double",
                    pattern: Some(Pattern::Double),
                    on: haptics,
                },
                Out::Sound {
                    name: TIME_UP,
                    on: true,
                },
            ],
        }
    }
}

impl Subline {
    pub fn cue(&mut self, cue: Cue) {
        self.cue_felt(cue, true);
    }

    /// `felt`: given to a finger; a mouse's press is heard and seen, not felt.
    pub fn cue_felt(&mut self, cue: Cue, felt: bool) {
        for out in cue.outs(&self.settings) {
            match out {
                Out::Haptic { name, pattern, on } => {
                    let on = on && felt;
                    tracing::debug!(name, on, "haptic");
                    self.emit(subline_ipc::Event::Feedback {
                        kind: FeedbackKind::Haptic,
                        name: name.to_owned(),
                        on,
                    });
                    if let Some(pattern) = pattern.filter(|_| on) {
                        self.feedback.haptics.play(pattern);
                        if pattern == Pattern::Double && self.feedback.haptics.has_motors() {
                            let _ = self.loop_handle.insert_source(
                                Timer::from_duration(crate::haptics::DOUBLE_GAP),
                                |_, _, state| {
                                    state.feedback.haptics.play(Pattern::Tick);
                                    TimeoutAction::Drop
                                },
                            );
                        }
                    }
                }
                Out::KeySound {
                    class,
                    sound,
                    key,
                    gain,
                    on,
                } => {
                    self.emit(subline_ipc::Event::Feedback {
                        kind: FeedbackKind::Sound,
                        name: key_name(class).to_owned(),
                        on,
                    });
                    if on && let Some(samples) = self.feedback.key_sounds.pick(sound, key) {
                        self.providers.key_sound(samples, gain);
                    }
                }
                Out::Sound { name, on } => {
                    self.emit(subline_ipc::Event::Feedback {
                        kind: FeedbackKind::Sound,
                        name: name.to_owned(),
                        on,
                    });
                    if on
                        && !self
                            .providers
                            .send(crate::providers::SystemCommand::Sound(name))
                    {
                        crate::providers::sound::play(name);
                    }
                }
            }
        }
    }
}

impl Subline {
    /// `keyboard.sound_pack` names the key sounds' pack.
    pub fn key_sounds_choose(&mut self) {
        let name = self.settings.text("keyboard.sound_pack").to_owned();
        if self
            .feedback
            .key_sounds
            .chosen
            .choose(&name, &sound_pack::FOLDER)
        {
            self.feedback.key_sounds.load();
        }
    }

    /// The pack's file changed on disk: read again.
    pub fn key_sounds_poll(&mut self) {
        if self.feedback.key_sounds.chosen.changed() {
            self.feedback.key_sounds.load();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_switch_turns_every_haptic_off_and_keys_have_their_own() {
        let (settings, _) = Settings::parse("[haptics]\nenabled = false\nkeys = true\n");
        for cue in [
            Cue::Tick,
            Cue::Tap,
            Cue::Done,
            Cue::Refused,
            Cue::Key(Class::Space, None),
        ] {
            assert!(
                cue.outs(&settings)
                    .iter()
                    .all(|o| !matches!(o, Out::Haptic { on: true, .. })),
                "{cue:?}"
            );
        }
        let (settings, _) = Settings::parse("[haptics]\nkeys = false\n");
        assert_eq!(
            Cue::Tick.outs(&settings),
            [Out::Haptic {
                name: "tick",
                pattern: Some(Pattern::Tick),
                on: true
            }]
        );
        assert_eq!(
            Cue::Done.outs(&settings),
            [Out::Haptic {
                name: "double",
                pattern: Some(Pattern::Double),
                on: true
            }]
        );
        assert_eq!(
            Cue::Refused.outs(&settings),
            [Out::Haptic {
                name: "buzz",
                pattern: Some(Pattern::Buzz),
                on: true
            }]
        );
        assert_eq!(
            Cue::Key(Class::Space, None).outs(&settings)[0],
            Out::Haptic {
                name: "key",
                pattern: Some(Pattern::Key),
                on: false
            }
        );
        let space = Out::KeySound {
            class: Class::Space,
            sound: Class::Space,
            key: None,
            gain: 0.6,
            on: false,
        };
        assert_eq!(
            Cue::Key(Class::Space, None).outs(&settings)[1],
            space,
            "key sounds are off unless asked for"
        );
        let (settings, _) = Settings::parse("[sound]\nvolume_feedback = false\n");
        assert_eq!(
            Cue::VolumeChange.outs(&settings),
            [Out::Sound {
                name: VOLUME_CHANGE,
                on: false
            }]
        );
    }

    #[test]
    fn a_class_sounds_as_set() {
        let (settings, _) = Settings::parse(
            "[keyboard]\nsound = true\nsound_volume = 0.5\nsound_space = \"enter\"\nsound_modifier = \"none\"\nsound_enter_volume = 0.5\n",
        );
        let sound = |class| match Cue::Key(class, None).outs(&settings)[1] {
            Out::KeySound {
                sound, gain, on, ..
            } => (sound, gain, on),
            _ => unreachable!(),
        };
        assert_eq!(sound(Class::Letter), (Class::Letter, 0.5, true));
        assert_eq!(
            sound(Class::Space),
            (Class::Enter, 0.5, true),
            "space sounds as Enter"
        );
        assert_eq!(sound(Class::Enter), (Class::Enter, 0.25, true));
        assert!(!sound(Class::Modifier).2, "modifiers are silent");
    }
}
