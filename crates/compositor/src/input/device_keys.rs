use std::time::Duration;

use smithay::reexports::calloop::timer::{TimeoutAction, Timer};

use crate::{providers::MediaCommand, state::Subline};

/// How often a held volume or brightness key steps once it repeats: slower than typing's
/// repeat, as each step is 5 % \[잠정\].
const STEP_EVERY: Duration = Duration::from_millis(100);

/// A key that is the system's wherever it comes from: the device's own buttons and a keyboard's
/// function keys.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DeviceKey {
    Power,
    VolumeUp,
    VolumeDown,
    Mute,
    BrightnessUp,
    BrightnessDown,
    BrightnessCycle,
    MicMute,
    Media(MediaCommand),
}

impl DeviceKey {
    /// By its evdev code.
    pub fn of(code: u32) -> Option<Self> {
        Some(match code {
            116 => Self::Power,
            115 => Self::VolumeUp,
            114 => Self::VolumeDown,
            113 => Self::Mute,
            225 => Self::BrightnessUp,
            224 => Self::BrightnessDown,
            243 => Self::BrightnessCycle,
            248 => Self::MicMute,
            164 => Self::Media(MediaCommand::PlayPause),
            163 => Self::Media(MediaCommand::Next),
            165 => Self::Media(MediaCommand::Previous),
            166 => Self::Media(MediaCommand::Stop),
            200 => Self::Media(MediaCommand::Play),
            201 => Self::Media(MediaCommand::Pause),
            _ => return None,
        })
    }
}

impl Subline {
    /// The system's keys are never an app's: whether `code` (evdev) is one. With the screen off
    /// the volume and the player still hear theirs (music plays on behind it) and nothing wakes;
    /// with it on they say the person is there, as any key.
    pub fn device_key(&mut self, code: u32, pressed: bool) -> bool {
        let Some(key) = DeviceKey::of(code) else {
            return false;
        };
        if !pressed {
            if self.input.keys.device_repeat.is_some_and(|(k, _)| k == key) {
                self.input.keys.device_repeat = None;
            }
            return true;
        }
        self.input.keys.device_repeat = None;
        if key == DeviceKey::Power {
            self.power_event(subline_power::Event::PowerKey);
            return true;
        }
        if matches!(
            key,
            DeviceKey::VolumeUp
                | DeviceKey::VolumeDown
                | DeviceKey::BrightnessUp
                | DeviceKey::BrightnessDown
        ) {
            self.device_repeat_start(key);
        }
        if self.power.display_off {
            match key {
                DeviceKey::VolumeUp | DeviceKey::VolumeDown | DeviceKey::Mute => {
                    self.volume_key(key)
                }
                DeviceKey::Media(command) => self.providers.media_command(command),
                _ => {}
            }
            return true;
        }
        // Before the key acts: a dimmed screen's brightness is the one dimmed from.
        self.power_input();
        match key {
            DeviceKey::Power => {}
            DeviceKey::VolumeUp | DeviceKey::VolumeDown | DeviceKey::Mute => self.volume_key(key),
            DeviceKey::BrightnessUp | DeviceKey::BrightnessDown | DeviceKey::BrightnessCycle => {
                self.brightness_key(key)
            }
            DeviceKey::MicMute => self.mic_key(),
            DeviceKey::Media(command) => self.providers.media_command(command),
        }
        true
    }

    /// Held past the keyboard's repeat delay, the key steps again and again until let go.
    fn device_repeat_start(&mut self, key: DeviceKey) {
        let started = self.start_time.elapsed().as_micros() as u64;
        self.input.keys.device_repeat = Some((key, started));
        let delay = Duration::from_millis(self.settings.number("keyboard.repeat_delay_ms") as u64);
        let _ = self
            .loop_handle
            .insert_source(Timer::from_duration(delay), move |_, _, state| {
                if state.input.keys.device_repeat != Some((key, started)) {
                    return TimeoutAction::Drop;
                }
                match key {
                    DeviceKey::BrightnessUp | DeviceKey::BrightnessDown
                        if !state.power.display_off =>
                    {
                        state.brightness_key(key)
                    }
                    DeviceKey::VolumeUp | DeviceKey::VolumeDown => state.volume_key(key),
                    _ => {}
                }
                state.request_redraw();
                TimeoutAction::ToDuration(STEP_EVERY)
            });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn function_keys_by_code() {
        assert_eq!(DeviceKey::of(116), Some(DeviceKey::Power));
        assert_eq!(DeviceKey::of(225), Some(DeviceKey::BrightnessUp));
        assert_eq!(DeviceKey::of(248), Some(DeviceKey::MicMute));
        assert_eq!(
            DeviceKey::of(164),
            Some(DeviceKey::Media(MediaCommand::PlayPause))
        );
        assert_eq!(DeviceKey::of(30), None, "a letter is no system key");
    }
}
