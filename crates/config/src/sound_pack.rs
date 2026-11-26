//! Key sounds by class: the built-in packs, made here from sine waves and noise so no file is
//! needed (or licensed), and packs of one's own, a folder of WAV files and a `pack.toml` that
//! says which class and which key each is for. All are mono samples at `RATE`. A pack file is read
//! strictly: anything it does not know, a file missing or a WAV that cannot be read makes it
//! broken as a whole, so a typo is told, not guessed at.

use std::{path::Path, sync::Arc};

use crate::file::Folder;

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
    pub const ALL: [Self; 7] = [
        Self::Letter,
        Self::Space,
        Self::Enter,
        Self::Backspace,
        Self::Modifier,
        Self::Layer,
        Self::Other,
    ];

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

/// `$XDG_CONFIG_HOME/subline/osk-sounds/<name>/pack.toml`, beside its sounds.
pub const FOLDER: Folder = Folder::of_folders("osk-sounds", &BUILT_IN, "pack.toml");

/// Bigger or longer than these, a sound is not read.
pub(crate) const MAX_SOUND_BYTES: u64 = 1024 * 1024;
pub(crate) const MAX_SECONDS: f64 = 2.0;
/// Sounds in a pack, counting each file once.
pub(crate) const MAX_SOUNDS: usize = 64;

/// A key as a pack names it: the character it shows, or its action's word (enter, shift, …).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KeyId {
    Char(char),
    Word(&'static str),
}

/// A pack: for each class, sounds to pick from at random, and keys with sounds of their own.
#[derive(Debug, Clone)]
pub struct Pack {
    pub name: String,
    classes: [Vec<Samples>; 7],
    keys: Vec<(String, Vec<Samples>)>,
}

impl Pack {
    pub fn sounds(&self, class: Class) -> &[Samples] {
        &self.classes[class as usize]
    }

    /// The sounds of `key` if the pack gives it its own, else of its class.
    pub fn sounds_for(&self, class: Class, key: Option<KeyId>) -> &[Samples] {
        let own = key.and_then(|key| {
            self.keys.iter().find(|(name, _)| match key {
                KeyId::Char(c) => name.chars().eq(std::iter::once(c)),
                KeyId::Word(w) => name == w,
            })
        });
        own.map_or_else(|| self.sounds(class), |(_, sounds)| sounds)
    }

    /// A built-in pack by name.
    pub fn built_in(name: &str) -> Option<Self> {
        let make = |f: fn(Class, u32) -> Vec<f32>| -> [Vec<Samples>; 7] {
            Class::ALL.map(|class| (0..3).map(|v| Samples::from(f(class, v))).collect())
        };
        let classes = match name {
            "soft" => make(soft),
            "click" => make(click),
            "typewriter" => make(typewriter),
            _ => return None,
        };
        Some(Self {
            name: name.to_owned(),
            classes,
            keys: Vec::new(),
        })
    }
}

/// Reads the pack at `path` (its `pack.toml`) and the sounds beside it.
pub fn load(path: &Path) -> Result<Pack, String> {
    let dir = path.parent().ok_or("no folder")?;
    parse(&FOLDER.read(path)?, |file| {
        let at = dir.join(file);
        let meta = std::fs::metadata(&at).map_err(|e| format!("{file}: {e}"))?;
        if meta.len() > MAX_SOUND_BYTES {
            return Err(format!("{file}: bigger than {MAX_SOUND_BYTES} bytes"));
        }
        wav(&std::fs::read(&at).map_err(|e| format!("{file}: {e}"))?)
            .map_err(|e| format!("{file}: {e}"))
    })
}

/// A sound's file name: a WAV beside the pack, no way out of its folder.
fn file_name(value: &toml::Value, at: &str) -> Result<String, String> {
    let name = value
        .as_str()
        .ok_or_else(|| format!("{at}: a file name in quotes"))?;
    let ok = name.len() <= 64
        && name.ends_with(".wav")
        && !name.starts_with('.')
        && name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || "-_.".contains(c));
    ok.then(|| name.to_owned())
        .ok_or_else(|| format!("{at}: {name:?} is not a .wav file's name beside the pack"))
}

/// One file name or a list of them.
fn file_names(value: &toml::Value, at: &str) -> Result<Vec<String>, String> {
    match value.as_array() {
        Some(list) if !list.is_empty() && list.len() <= 8 => {
            list.iter().map(|v| file_name(v, at)).collect()
        }
        Some(_) => Err(format!("{at}: one to eight files")),
        None => Ok(vec![file_name(value, at)?]),
    }
}

/// Reads a pack from its text, reading each sound it names with `read` (once each).
pub fn parse(
    text: &str,
    mut read: impl FnMut(&str) -> Result<Vec<f32>, String>,
) -> Result<Pack, String> {
    let table: toml::Table = text
        .parse()
        .map_err(|e: toml::de::Error| format!("TOML: {}", e.message()))?;
    let mut name = String::new();
    let mut classes: [Vec<String>; 7] = Default::default();
    let mut keys: Vec<(String, Vec<String>)> = Vec::new();
    for (key, value) in &table {
        match key.as_str() {
            "version" => {
                if value.as_integer() != Some(1) {
                    return Err("version: 1".into());
                }
            }
            "name" => name = value.as_str().ok_or("name: text")?.to_owned(),
            "class" => {
                for (class, files) in value.as_table().ok_or("class: written [class]")? {
                    let c = Class::ALL
                        .into_iter()
                        .find(|c| c.name() == class)
                        .ok_or_else(|| {
                            format!(
                                "class.{class}: not a class; {}",
                                Class::ALL.map(Class::name).join(", ")
                            )
                        })?;
                    classes[c as usize] = file_names(files, &format!("class.{class}"))?;
                }
            }
            "key" => {
                let words = subline_osk_layout::action_words();
                for (key, files) in value.as_table().ok_or("key: written [key]")? {
                    let one_char = key.chars().count() == 1 && !key.chars().any(char::is_control);
                    if !one_char && !words.contains(&key.as_str()) {
                        return Err(format!(
                            "key.{key}: not one character nor one of {}",
                            words.join(", ")
                        ));
                    }
                    keys.push((key.clone(), file_names(files, &format!("key.{key}"))?));
                }
            }
            other => {
                return Err(format!(
                    "{other}: not a key of a sound pack; version, name, [class] or [key]"
                ));
            }
        }
    }
    if classes[Class::Letter as usize].is_empty() {
        return Err("class.letter: a pack needs its letters' sound".into());
    }
    let mut read_files: Vec<(String, Samples)> = Vec::new();
    let mut sounds = |files: &[String]| -> Result<Vec<Samples>, String> {
        files
            .iter()
            .map(|file| {
                if let Some((_, s)) = read_files.iter().find(|(f, _)| f == file) {
                    return Ok(s.clone());
                }
                if read_files.len() == MAX_SOUNDS {
                    return Err(format!("more than {MAX_SOUNDS} sounds"));
                }
                let samples = Samples::from(read(file)?);
                read_files.push((file.clone(), samples.clone()));
                Ok(samples)
            })
            .collect()
    };
    let letter = sounds(&classes[Class::Letter as usize])?;
    let mut out: [Vec<Samples>; 7] = Default::default();
    for class in Class::ALL {
        out[class as usize] = match classes[class as usize].is_empty() {
            true => letter.clone(),
            false => sounds(&classes[class as usize])?,
        };
    }
    let keys = keys
        .into_iter()
        .map(|(k, files)| Ok((k, sounds(&files)?)))
        .collect::<Result<_, String>>()?;
    Ok(Pack {
        name,
        classes: out,
        keys,
    })
}

/// A WAV file's samples, mixed down to mono and brought to `RATE`: PCM of 8, 16, 24 or 32 bits
/// or 32-bit float, at most `MAX_SECONDS` long.
pub fn wav(bytes: &[u8]) -> Result<Vec<f32>, String> {
    if bytes.len() < 12 || &bytes[0..4] != b"RIFF" || &bytes[8..12] != b"WAVE" {
        return Err("not a WAV file".into());
    }
    let (mut format, mut data) = (None, None);
    let mut at = 12;
    while at + 8 <= bytes.len() {
        let id = &bytes[at..at + 4];
        let size = u32::from_le_bytes(bytes[at + 4..at + 8].try_into().unwrap()) as usize;
        let body = bytes
            .get(at + 8..at + 8 + size)
            .ok_or("a chunk runs past the end")?;
        match id {
            b"fmt " if size >= 16 => format = Some(body),
            b"data" => data = Some(body),
            _ => {}
        }
        at += 8 + size + size % 2;
    }
    let (format, data) = (format.ok_or("no fmt chunk")?, data.ok_or("no data chunk")?);
    let u16_at = |i: usize| u16::from_le_bytes([format[i], format[i + 1]]);
    let mut tag = u16_at(0);
    let channels = u16_at(2) as usize;
    let rate = u32::from_le_bytes(format[4..8].try_into().unwrap());
    let bits = u16_at(14);
    if tag == 0xfffe && format.len() >= 26 {
        tag = u16_at(24);
    }
    if channels == 0 || channels > 8 || !(8_000..=192_000).contains(&rate) {
        return Err(format!("{channels} channels at {rate} Hz"));
    }
    let width = (bits as usize).div_ceil(8);
    let sample = |b: &[u8]| -> Option<f32> {
        Some(match (tag, bits) {
            (1, 8) => (f32::from(b[0]) - 128.0) / 128.0,
            (1, 16) => f32::from(i16::from_le_bytes([b[0], b[1]])) / 32768.0,
            (1, 24) => (i32::from_le_bytes([0, b[0], b[1], b[2]]) >> 8) as f32 / 8_388_608.0,
            (1, 32) => i32::from_le_bytes([b[0], b[1], b[2], b[3]]) as f32 / 2_147_483_648.0,
            (3, 32) => f32::from_le_bytes([b[0], b[1], b[2], b[3]]),
            _ => return None,
        })
    };
    let frame = width * channels;
    if sample(&[0; 4]).is_none() {
        return Err(format!(
            "format {tag} of {bits} bits; PCM of 8, 16, 24 or 32 bits or 32-bit float"
        ));
    }
    let frames = data.len() / frame;
    if frames as f64 / rate as f64 > MAX_SECONDS {
        return Err(format!("longer than {MAX_SECONDS} s"));
    }
    let mono: Vec<f32> = (0..frames)
        .map(|i| {
            (0..channels)
                .filter_map(|c| sample(&data[i * frame + c * width..]))
                .sum::<f32>()
                / channels as f32
        })
        .collect();
    if rate == RATE {
        return Ok(mono);
    }
    let step = rate as f64 / RATE as f64;
    let len = (mono.len() as f64 / step) as usize;
    Ok((0..len)
        .map(|i| {
            let x = i as f64 * step;
            let (j, f) = (x as usize, (x - x.floor()) as f32);
            let a = mono[j];
            let b = mono.get(j + 1).copied().unwrap_or(a);
            a + (b - a) * f
        })
        .collect())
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
    let mut out: Vec<f32> = (0..len(ms))
        .map(|i| f(i as f64 / RATE as f64, n()) as f32)
        .collect();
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
    shape(ms, 0.5, variant, |t, n| {
        ping(t, hz, 9.0) * 0.8
            + ping(t, hz * 9.0, 1.2) * 0.25
            + f64::from(n) * (-t * 1000.0 / 0.8).exp() * 0.2
    })
}

/// A crisp click: a short burst of noise and a high tick.
fn click(class: Class, variant: u32) -> Vec<f32> {
    let (hz, ms) = match class {
        Class::Space | Class::Enter => (2400.0, 16.0),
        _ => (3800.0, 10.0),
    };
    let hz = hz * (1.0 + 0.05 * variant as f64);
    shape(ms, 0.45, 7 + variant, |t, n| {
        ping(t, hz, 1.5) * 0.6 + f64::from(n) * (-t * 1000.0 / 1.0).exp()
    })
}

/// A typebar striking, and a bell for Enter.
fn typewriter(class: Class, variant: u32) -> Vec<f32> {
    match class {
        Class::Enter => shape(420.0, 0.45, 31, |t, n| {
            ping(t, 1760.0, 140.0)
                + ping(t, 2640.0, 90.0) * 0.5
                + f64::from(n) * (-t * 1000.0 / 2.0).exp() * 0.6
        }),
        Class::Space => shape(45.0, 0.6, 17 + variant, |t, n| {
            ping(t, 95.0, 14.0) + f64::from(n) * (-t * 1000.0 / 3.0).exp() * 0.5
        }),
        _ => {
            let hz = 130.0 * (1.0 + 0.06 * variant as f64);
            shape(38.0, 0.6, 23 + variant, |t, n| {
                ping(t, hz, 10.0) * 0.7 + f64::from(n) * (-t * 1000.0 / 2.5).exp()
            })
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
                    assert!(
                        s.len() > len(5.0) && s.len() <= len(500.0),
                        "{name} {class:?}: {} samples",
                        s.len()
                    );
                    assert!(s.iter().all(|x| x.abs() <= 0.61), "{name} {class:?} clips");
                    assert!(
                        s.last().unwrap().abs() < 0.05,
                        "{name} {class:?} ends in a click"
                    );
                }
            }
        }
        assert!(Pack::built_in("nope").is_none());
    }

    /// A WAV of `samples` (16-bit) at `rate` with `channels`, each frame the same in all.
    fn wav_of(samples: &[i16], rate: u32, channels: u16) -> Vec<u8> {
        let data: Vec<u8> = samples
            .iter()
            .flat_map(|s| std::iter::repeat_n(s.to_le_bytes(), channels as usize).flatten())
            .collect();
        let mut out = b"RIFF".to_vec();
        out.extend((36 + data.len() as u32).to_le_bytes());
        out.extend(b"WAVEfmt ");
        out.extend(16u32.to_le_bytes());
        out.extend(1u16.to_le_bytes());
        out.extend(channels.to_le_bytes());
        out.extend(rate.to_le_bytes());
        out.extend((rate * 2 * channels as u32).to_le_bytes());
        out.extend((2 * channels).to_le_bytes());
        out.extend(16u16.to_le_bytes());
        out.extend(b"data");
        out.extend((data.len() as u32).to_le_bytes());
        out.extend(data);
        out
    }

    #[test]
    fn wav_files_come_mono_at_the_rate() {
        let s = wav(&wav_of(&[16384, -16384, 0], RATE, 2)).unwrap();
        assert_eq!(s, [0.5, -0.5, 0.0], "stereo mixed down");
        let s = wav(&wav_of(&[0; 24_000], 24_000, 1)).unwrap();
        assert_eq!(s.len(), 48_000, "brought up to 48 kHz");
        assert!(
            wav(&wav_of(&[0; 3 * 48_000], RATE, 1))
                .unwrap_err()
                .contains("longer")
        );
        assert!(wav(b"RIFF....WAVEjunk").is_err());
        assert!(wav(b"OggS").unwrap_err().contains("not a WAV"));
    }

    #[test]
    fn a_pack_reads_its_classes_and_keys() {
        let mut read = Vec::new();
        let pack = parse(
            r#"version = 1
name = "Mine"
[class]
letter = ["a.wav", "b.wav"]
enter = "bell.wav"
[key]
"ㅂ" = "b.wav"
space = "bell.wav"
"#,
            |file| {
                read.push(file.to_owned());
                Ok(vec![read.len() as f32])
            },
        )
        .unwrap();
        assert_eq!(read, ["a.wav", "b.wav", "bell.wav"], "each file once");
        assert_eq!(pack.sounds(Class::Letter).len(), 2);
        assert_eq!(
            pack.sounds(Class::Modifier).len(),
            2,
            "a class not given has the letters'"
        );
        assert_eq!(
            pack.sounds_for(Class::Letter, Some(KeyId::Char('ㅂ')))[0][0],
            2.0
        );
        assert_eq!(
            pack.sounds_for(Class::Space, Some(KeyId::Word("space")))[0][0],
            3.0
        );
        assert_eq!(
            pack.sounds_for(Class::Letter, Some(KeyId::Char('q'))).len(),
            2,
            "no sound of its own: the class's"
        );
    }

    #[test]
    fn anything_unknown_breaks_a_pack_with_where() {
        let broken = |text: &str| parse(text, |_| Ok(vec![0.0])).unwrap_err();
        assert!(
            broken(
                "[class]
space = \"a.wav\"
"
            )
            .contains("letter")
        );
        assert!(
            broken(
                "[class]
letter = \"a.wav\"
sparkle = \"b.wav\"
"
            )
            .contains("sparkle")
        );
        assert!(
            broken(
                "[class]
letter = \"../a.wav\"
"
            )
            .contains("beside the pack")
        );
        assert!(
            broken(
                "[class]
letter = \"a.mp3\"
"
            )
            .contains("a.mp3")
        );
        assert!(
            broken(
                "[class]
letter = \"a.wav\"
[key]
jump = \"a.wav\"
"
            )
            .contains("jump")
        );
        assert!(
            broken(
                "[class]
letter = \"a.wav\"
colour = 1
"
            )
            .contains("colour")
        );
        assert!(
            broken(
                "version = 2
[class]
letter = \"a.wav\"
"
            )
            .contains("version")
        );
        let missing = parse(
            "[class]
letter = \"a.wav\"
",
            |f| Err(format!("{f}: no such file")),
        )
        .unwrap_err();
        assert!(missing.contains("a.wav"));
    }

    #[test]
    fn the_example_pack_reads() {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tools/osk-sounds");
        let names = FOLDER.found_in(&dir);
        assert!(!names.is_empty());
        for name in names {
            load(&dir.join(&name).join("pack.toml")).unwrap_or_else(|e| panic!("{name}: {e}"));
        }
    }
}
