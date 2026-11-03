//! Key sounds by class: the built-in packs, made here from sine waves and noise so no file is
//! needed (or licensed), as mono samples at `RATE`.

use std::sync::Arc;

pub type Samples = Arc<[f32]>;

pub const RATE: u32 = 48_000;

/// What kind of key a sound is for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Class {
    /// A character: letters, digits, symbols.
    Letter,
    Space,
    Enter,
    Backspace,
    /// ⇧, Ctrl, Alt, Super.
    Modifier,
    /// 123, ABC, #+=, Fn, 한/영.
    Layer,
    /// Arrows, Esc, Tab, F keys and the like.
    Other,
}

impl Class {
    pub const ALL: [Self; 7] = [Self::Letter, Self::Space, Self::Enter, Self::Backspace, Self::Modifier, Self::Layer, Self::Other];

    pub fn name(self) -> &'static str {
        match self {
            Self::Letter => "letter",
            Self::Space => "space",
            Self::Enter => "enter",
            Self::Backspace => "backspace",
            Self::Modifier => "modifier",
            Self::Layer => "layer",
            Self::Other => "other",
        }
    }
}

/// The built-in packs.
pub const BUILT_IN: [&str; 3] = ["soft", "click", "typewriter"];

/// A pack: for each class, sounds to pick from at random.
#[derive(Debug, Clone)]
pub struct Pack {
    pub name: String,
    classes: [Vec<Samples>; 7],
}

impl Pack {
    pub fn sounds(&self, class: Class) -> &[Samples] {
        &self.classes[class as usize]
    }

    /// A built-in pack by name.
    pub fn built_in(name: &str) -> Option<Self> {
        let make = |f: fn(Class, u32) -> Vec<f32>| -> [Vec<Samples>; 7] { Class::ALL.map(|class| (0..3).map(|v| Samples::from(f(class, v))).collect()) };
        let classes = match name {
            "soft" => make(soft),
            "click" => make(click),
            "typewriter" => make(typewriter),
            _ => return None,
        };
        Some(Self { name: name.to_owned(), classes })
    }
}

fn len(ms: f64) -> usize {
    (ms / 1000.0 * RATE as f64) as usize
}

/// Noise that is the same every time for the same seed.
fn noise(seed: u32) -> impl FnMut() -> f32 {
    let mut state = 0x9e37_79b9u32 ^ seed.wrapping_mul(0x85eb_ca6b);
    move || {
        state ^= state << 13;
        state ^= state >> 17;
        state ^= state << 5;
        (state as f32 / u32::MAX as f32) * 2.0 - 1.0
    }
}

/// A sine at `hz` falling away over `decay_ms`.
fn ping(t: f64, hz: f64, decay_ms: f64) -> f64 {
    (2.0 * std::f64::consts::PI * hz * t).sin() * (-t * 1000.0 / decay_ms).exp()
}

/// `ms` long, from `f(t, noise)`, its peak at `peak`.
fn shape(ms: f64, peak: f32, seed: u32, mut f: impl FnMut(f64, f32) -> f64) -> Vec<f32> {
    let mut n = noise(seed);
    let mut out: Vec<f32> = (0..len(ms)).map(|i| f(i as f64 / RATE as f64, n()) as f32).collect();
    let top = out.iter().fold(0f32, |m, s| m.max(s.abs())).max(1e-6);
    let fade = len(2.0).min(out.len());
    let end = out.len();
    for (i, s) in out.iter_mut().enumerate() {
        *s *= peak / top;
        if i + fade >= end {
            *s *= (end - i) as f32 / fade as f32;
        }
    }
    out
}

/// A muted tap: a low thump with a little tick on top.
fn soft(class: Class, variant: u32) -> Vec<f32> {
    let (hz, ms) = match class {
        Class::Letter => (240.0, 28.0),
        Class::Space => (150.0, 40.0),
        Class::Enter => (180.0, 45.0),
        Class::Backspace => (300.0, 26.0),
        Class::Modifier | Class::Layer => (360.0, 22.0),
        Class::Other => (280.0, 24.0),
    };
    let hz = hz * (1.0 + 0.04 * variant as f64);
    shape(ms, 0.5, variant, |t, n| ping(t, hz, 9.0) * 0.8 + ping(t, hz * 9.0, 1.2) * 0.25 + f64::from(n) * (-t * 1000.0 / 0.8).exp() * 0.2)
}

/// A crisp click: a short burst of noise and a high tick.
fn click(class: Class, variant: u32) -> Vec<f32> {
    let (hz, ms) = match class {
        Class::Space | Class::Enter => (2400.0, 16.0),
        _ => (3800.0, 10.0),
    };
    let hz = hz * (1.0 + 0.05 * variant as f64);
    shape(ms, 0.45, 7 + variant, |t, n| ping(t, hz, 1.5) * 0.6 + f64::from(n) * (-t * 1000.0 / 1.0).exp())
}

/// A typebar striking, and a bell for Enter.
fn typewriter(class: Class, variant: u32) -> Vec<f32> {
    match class {
        Class::Enter => shape(420.0, 0.45, 31, |t, n| ping(t, 1760.0, 140.0) + ping(t, 2640.0, 90.0) * 0.5 + f64::from(n) * (-t * 1000.0 / 2.0).exp() * 0.6),
        Class::Space => shape(45.0, 0.6, 17 + variant, |t, n| ping(t, 95.0, 14.0) + f64::from(n) * (-t * 1000.0 / 3.0).exp() * 0.5),
        _ => {
            let hz = 130.0 * (1.0 + 0.06 * variant as f64);
            shape(38.0, 0.6, 23 + variant, |t, n| ping(t, hz, 10.0) * 0.7 + f64::from(n) * (-t * 1000.0 / 2.5).exp())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_built_in_pack_sounds_every_class_short_and_in_range() {
        for name in BUILT_IN {
            let pack = Pack::built_in(name).unwrap();
            for class in Class::ALL {
                let sounds = pack.sounds(class);
                assert!(!sounds.is_empty(), "{name} {class:?}");
                for s in sounds {
                    assert!(s.len() > len(5.0) && s.len() <= len(500.0), "{name} {class:?}: {} samples", s.len());
                    assert!(s.iter().all(|x| x.abs() <= 0.61), "{name} {class:?} clips");
                    assert!(s.last().unwrap().abs() < 0.05, "{name} {class:?} ends in a click");
                }
            }
        }
        assert!(Pack::built_in("nope").is_none());
    }
}
