//! Haptic patterns on the device's force-feedback motors; nothing without them.

use std::{
    fs::{self, File, OpenOptions},
    io::Write,
    os::fd::AsRawFd,
};

/// `struct ff_effect` on 64-bit Linux: 48 bytes, the union at offset 16.
const FF_EFFECT_SIZE: usize = 48;
/// `_IOW('E', 0x80, struct ff_effect)`.
const EVIOCSFF: libc::c_ulong =
    0x4000_0000 | ((FF_EFFECT_SIZE as libc::c_ulong) << 16) | (0x45 << 8) | 0x80;
const EV_FF: u16 = 0x15;
const FF_RUMBLE: u16 = 0x50;

struct Motor {
    file: File,
    tick: i16,
    key: i16,
    buzz: i16,
}

/// A pulse the motors know.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Pattern {
    Tick,
    Key,
    /// Weak and long: a refusal.
    Buzz,
    /// A tick, and another `DOUBLE_GAP` later: a thing done that cannot be undone.
    Double,
}

/// From one tick of a double to the next.
pub const DOUBLE_GAP: std::time::Duration = std::time::Duration::from_millis(40);

#[derive(Default)]
pub struct Haptics {
    motors: Vec<Motor>,
    /// The strong magnitudes of the tick and the key pulse, as last uploaded.
    magnitudes: (u16, u16),
}

/// One short pulse, as strong as `haptics.strength`: a stage boundary passing under the finger.
const TICK_MS: u16 = 18;
/// Lighter and shorter: a finger landing on an OSK key, as strong as `haptics.key_strength`.
const KEY_MS: u16 = 10;
/// A refusal: longer than a tick and this much of its strength.
const BUZZ_MS: u16 = 60;
const BUZZ_OF_TICK: f64 = 0.4;

/// A strength (0..1) as a rumble's strong magnitude.
pub fn magnitude(strength: f64) -> u16 {
    (strength.clamp(0.0, 1.0) * f64::from(u16::MAX)).round() as u16
}

/// The (length in ms, strong magnitude) of each pulse a motor holds, from the tick's and the
/// key's magnitudes.
fn pulses((tick, key): (u16, u16)) -> [(u16, u16); 3] {
    [
        (TICK_MS, tick),
        (KEY_MS, key),
        (BUZZ_MS, (f64::from(tick) * BUZZ_OF_TICK).round() as u16),
    ]
}

impl Haptics {
    /// Opens the force-feedback devices named like haptics motors (Y705: two aw86927) on `seat`.
    pub fn open(seat: &str, strength: f64, key_strength: f64) -> Self {
        let magnitudes = (magnitude(strength), magnitude(key_strength));
        let [tick, key, buzz] = pulses(magnitudes);
        let mut motors = Vec::new();
        for entry in fs::read_dir("/sys/class/input")
            .into_iter()
            .flatten()
            .flatten()
        {
            let name = entry.file_name();
            let name = name.to_string_lossy();
            if !name.starts_with("event") {
                continue;
            }
            let device = fs::read_to_string(entry.path().join("device/name")).unwrap_or_default();
            if !device.contains("haptic") || seat_of(&name) != seat {
                continue;
            }
            let path = format!("/dev/input/{name}");
            let motor = OpenOptions::new()
                .read(true)
                .write(true)
                .open(&path)
                .and_then(|file| {
                    let (tick, key, buzz) = (
                        upload(&file, tick, None)?,
                        upload(&file, key, None)?,
                        upload(&file, buzz, None)?,
                    );
                    Ok(Motor {
                        file,
                        tick,
                        key,
                        buzz,
                    })
                });
            match motor {
                Ok(motor) => motors.push(motor),
                Err(err) => tracing::warn!(path, %err, "haptics motor"),
            }
        }
        tracing::info!(motors = motors.len(), "haptics");
        Self { motors, magnitudes }
    }

    /// Whether there is a motor to play on.
    pub fn has_motors(&self) -> bool {
        !self.motors.is_empty()
    }

    /// `haptics.strength` or `haptics.key_strength` changed: the pulses are uploaded again under
    /// their ids.
    pub fn set_strengths(&mut self, strength: f64, key_strength: f64) {
        let magnitudes = (magnitude(strength), magnitude(key_strength));
        if magnitudes == self.magnitudes {
            return;
        }
        self.magnitudes = magnitudes;
        let pulses = pulses(magnitudes);
        for motor in &mut self.motors {
            for (pulse, id) in
                pulses
                    .into_iter()
                    .zip([&mut motor.tick, &mut motor.key, &mut motor.buzz])
            {
                match upload(&motor.file, pulse, Some(*id)) {
                    Ok(new) => *id = new,
                    Err(err) => tracing::warn!(%err, "haptics: a pulse not changed"),
                }
            }
        }
    }

    pub fn play(&mut self, pattern: Pattern) {
        for motor in &mut self.motors {
            let id = match pattern {
                Pattern::Tick | Pattern::Double => motor.tick,
                Pattern::Key => motor.key,
                Pattern::Buzz => motor.buzz,
            };
            // struct input_event: timeval (16 bytes), type, code, value.
            let mut event = [0u8; 24];
            event[16..18].copy_from_slice(&EV_FF.to_ne_bytes());
            event[18..20].copy_from_slice(&(id as u16).to_ne_bytes());
            event[20..24].copy_from_slice(&1i32.to_ne_bytes());
            if let Err(err) = motor.file.write_all(&event) {
                tracing::debug!(%err, "haptics play");
            }
        }
    }
}

/// The seat udev puts an input node on, as libinput reads it.
fn seat_of(event_node: &str) -> String {
    smithay::reexports::udev::Device::from_subsystem_sysname("input".into(), event_node.into())
        .ok()
        .and_then(|d| {
            d.property_value("ID_SEAT")
                .map(|s| s.to_string_lossy().into_owned())
        })
        .unwrap_or_else(|| "seat0".into())
}

/// Uploads a rumble of (length in ms, strong magnitude), anew or in place of the effect `id`, and
/// returns its effect id.
fn upload(file: &File, (length_ms, strength): (u16, u16), id: Option<i16>) -> std::io::Result<i16> {
    let mut effect = [0u8; FF_EFFECT_SIZE];
    effect[0..2].copy_from_slice(&FF_RUMBLE.to_ne_bytes());
    effect[2..4].copy_from_slice(&id.unwrap_or(-1).to_ne_bytes());
    effect[10..12].copy_from_slice(&length_ms.to_ne_bytes());
    // rumble.strong_magnitude, rumble.weak_magnitude
    effect[16..18].copy_from_slice(&strength.to_ne_bytes());
    effect[18..20].copy_from_slice(&(strength / 2).to_ne_bytes());
    // Safety: EVIOCSFF reads and writes back one struct ff_effect, which `effect` holds.
    if unsafe { libc::ioctl(file.as_raw_fd(), EVIOCSFF, effect.as_mut_ptr()) } < 0 {
        return Err(std::io::Error::last_os_error());
    }
    Ok(i16::from_ne_bytes([effect[2], effect[3]]))
}

#[cfg(test)]
mod tests {
    #[test]
    fn strength_to_magnitude() {
        assert_eq!(super::magnitude(0.0), 0);
        assert_eq!(super::magnitude(1.0), u16::MAX);
        assert_eq!(super::magnitude(0.5625), 0x9000 - 1, "the old key pulse");
        assert_eq!(super::magnitude(2.0), u16::MAX);
    }

    #[test]
    fn the_buzz_follows_the_tick() {
        assert_eq!(
            super::pulses((0xffff, 0x9000)),
            [(18, 0xffff), (10, 0x9000), (60, 0x6666)]
        );
        assert_eq!(super::pulses((0x8000, 0x9000))[2], (60, 0x3333));
    }
}
