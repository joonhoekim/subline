use std::{
    borrow::Cow,
    collections::{BTreeMap, BTreeSet},
    sync::{Mutex, PoisonError},
};

use cosmic_text::{Fallback, PlatformFallback};
use unicode_script::{Script, UnicodeScript};
use unicode_segmentation::UnicodeSegmentation;

use super::faces::system_family;

static PLATFORM: PlatformFallback = PlatformFallback;

/// Whose shapes Chinese characters have: one code is drawn differently in each.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Han {
    Japanese,
    Simplified,
    Traditional,
    HongKong,
    Korean,
}

impl Han {
    pub(super) const COUNT: usize = Self::Korean as usize + 1;

    /// Those `language` is written in: a locale (`ja_JP.UTF-8`) or a language tag (`zh-Hant-TW`).
    pub fn of(language: &str) -> Option<Self> {
        let tag = language.split(['.', '@']).next()?.to_ascii_lowercase();
        let mut parts = tag.split(['-', '_']);
        let language = parts.next()?;
        let parts: Vec<&str> = parts.collect();
        let has = |part: &str| parts.contains(&part);
        match language {
            "ja" => Some(Self::Japanese),
            "ko" => Some(Self::Korean),
            "yue" if !has("hans") => Some(Self::HongKong),
            "zh" | "yue" => Some(if has("hans") {
                Self::Simplified
            } else if has("hk") || has("mo") {
                Self::HongKong
            } else if has("hant") || has("tw") {
                Self::Traditional
            } else {
                Self::Simplified
            }),
            _ => None,
        }
    }

    /// The language, as fontconfig and cosmic-text's table of Noto families spell it.
    fn tag(self) -> &'static str {
        match self {
            Self::Japanese => "ja",
            Self::Simplified => "zh-CN",
            Self::Traditional => "zh-TW",
            Self::HongKong => "zh-HK",
            Self::Korean => "ko",
        }
    }

    /// Those the signs in `text` go with: its script's, or else the session's.
    pub(super) fn beside(text: &str, session: Self) -> Self {
        text.chars()
            .find_map(|c| match c.script() {
                script @ (Script::Hiragana
                | Script::Katakana
                | Script::Hangul
                | Script::Bopomofo) => Some(variant(script, session)),
                _ => None,
            })
            .unwrap_or(session)
    }

    /// The families that have these shapes, the best first.
    pub(super) fn families(self, installed: impl Fn(&str) -> bool) -> &'static [&'static str] {
        script_families(Script::Han, self, installed)
    }
}

/// Whose shapes `script` is drawn with in a session of `session`'s.
fn variant(script: Script, session: Han) -> Han {
    match (script, session) {
        (Script::Hiragana | Script::Katakana, _) => Han::Japanese,
        (Script::Hangul, _) => Han::Korean,
        (Script::Bopomofo, Han::Japanese | Han::Korean) => Han::Traditional,
        _ => session,
    }
}

/// The families `script` is drawn in, in a session of `session`'s.
pub(super) fn script_families(
    script: Script,
    session: Han,
    installed: impl Fn(&str) -> bool,
) -> &'static [&'static str] {
    families(script, session, installed, system_family)
}

/// The families `script` is drawn in after the text's own: Noto's where installed, or else the one
/// fontconfig, which `ask` asks, gives for the script.
fn families(
    script: Script,
    session: Han,
    installed: impl Fn(&str) -> bool,
    ask: impl Fn(&str) -> Option<String>,
) -> &'static [&'static str] {
    let noto = PLATFORM.script_fallback(script, variant(script, session).tag());
    if noto.iter().any(|name| installed(name)) {
        return noto;
    }
    pattern(script, session)
        .and_then(|pattern| ask(&pattern))
        .map_or(&[], leaked)
}

/// What fontconfig is asked for `script` where Noto's is missing, or none: any font that has it.
fn pattern(script: Script, session: Han) -> Option<String> {
    let han = variant(script, session);
    let (language, sample) = match script {
        Script::Han if han == Han::Simplified => (han.tag(), '\u{6c49}'),
        Script::Han => (han.tag(), '\u{6f22}'),
        Script::Hiragana | Script::Katakana => (han.tag(), '\u{30a2}'),
        Script::Hangul => (han.tag(), '\u{d55c}'),
        Script::Bopomofo => (han.tag(), '\u{3105}'),
        Script::Arabic => ("ar", '\u{628}'),
        Script::Armenian => ("hy", '\u{561}'),
        Script::Bengali => ("bn", '\u{995}'),
        Script::Devanagari => ("hi", '\u{915}'),
        Script::Ethiopic => ("am", '\u{1200}'),
        Script::Georgian => ("ka", '\u{10d0}'),
        Script::Gujarati => ("gu", '\u{a95}'),
        Script::Gurmukhi => ("pa", '\u{a15}'),
        Script::Hebrew => ("he", '\u{5d0}'),
        Script::Kannada => ("kn", '\u{c95}'),
        Script::Khmer => ("km", '\u{1780}'),
        Script::Lao => ("lo", '\u{e81}'),
        Script::Malayalam => ("ml", '\u{d15}'),
        Script::Myanmar => ("my", '\u{1000}'),
        Script::Oriya => ("or", '\u{b15}'),
        Script::Sinhala => ("si", '\u{d9a}'),
        Script::Tamil => ("ta", '\u{b95}'),
        Script::Telugu => ("te", '\u{c15}'),
        Script::Thai => ("th", '\u{e01}'),
        Script::Tibetan => ("bo", '\u{f40}'),
        _ => return None,
    };
    Some(format!(
        "sans-serif:lang={language}:charset={:x}",
        sample as u32
    ))
}

/// `family` as the static list cosmic-text wants, one per name however often the fonts change.
fn leaked(family: String) -> &'static [&'static str] {
    static NAMES: Mutex<BTreeMap<String, &'static [&'static str]>> = Mutex::new(BTreeMap::new());
    let mut names = NAMES.lock().unwrap_or_else(PoisonError::into_inner);
    names.entry(family).or_insert_with_key(|family| {
        let name: &'static str = Box::leak(family.clone().into_boxed_str());
        Box::leak(Box::new([name]))
    })
}

/// cosmic-text's order of families, with the session's Chinese characters and with fontconfig's
/// answer for a script that no Noto family here has. cosmic-text asks once per script, when text
/// of it is first shaped.
pub(super) struct Scripts {
    session: Han,
    /// The Noto families there are.
    noto: BTreeSet<String>,
}

impl Scripts {
    pub(super) fn new(session: Han, db: &cosmic_text::fontdb::Database) -> Self {
        let noto = db
            .faces()
            .flat_map(|face| &face.families)
            .filter(|(name, _)| name.starts_with("Noto "))
            .map(|(name, _)| name.clone())
            .collect();
        Self { session, noto }
    }
}

impl Fallback for Scripts {
    fn common_fallback(&self) -> &[&'static str] {
        PLATFORM.common_fallback()
    }

    fn forbidden_fallback(&self) -> &[&'static str] {
        PLATFORM.forbidden_fallback()
    }

    fn script_fallback(&self, script: Script, _locale: &str) -> &[&'static str] {
        script_families(script, self.session, |name| self.noto.contains(name))
    }
}

/// A sign written with Chinese characters, kana or Bopomofo that belongs to no script, so that
/// cosmic-text takes any font that has it.
pub(super) fn is_sign(c: char) -> bool {
    matches!(c,
        '\u{3000}'..='\u{301f}' | '\u{309b}' | '\u{309c}' | '\u{30a0}' | '\u{30fb}' | '\u{30fc}'
        | '\u{fe30}'..='\u{fe4f}' | '\u{ff01}'..='\u{ff65}' | '\u{ffe0}'..='\u{ffe6}')
        && c.script() == Script::Common
}

/// Bopomofo's tones, which a Latin font has too, small and high.
pub(super) fn is_tone(c: char) -> bool {
    matches!(c, '\u{2c7}' | '\u{2c9}'..='\u{2cb}' | '\u{2d9}')
}

pub(super) fn is_bopomofo(c: char) -> bool {
    c.script() == Script::Bopomofo
}

/// The script of the marks in `text` that no letter there tells: Arabic's vowels are shared with
/// Syriac, and so of no script to cosmic-text.
pub(super) fn marks_script(text: &str) -> Option<Script> {
    let unscripted = |c: char| matches!(c.script(), Script::Common | Script::Inherited);
    if !text.chars().all(unscripted) {
        return None;
    }
    text.chars()
        .filter(|c| c.script() == Script::Inherited)
        .map(|c| c.script_extension())
        .find(|of| !of.is_common() && !of.is_inherited() && !of.contains_script(Script::Latin))
        .and_then(|of| of.iter().next())
}

/// Whether `text` has a script whose letters stack past a line of the shell's.
pub(super) fn is_tall(text: &str) -> bool {
    marks_script(text).is_some()
        || text.chars().any(|c| {
            !matches!(
                c.script(),
                Script::Common
                    | Script::Inherited
                    | Script::Unknown
                    | Script::Latin
                    | Script::Greek
                    | Script::Cyrillic
                    | Script::Han
                    | Script::Hiragana
                    | Script::Katakana
                    | Script::Hangul
                    | Script::Bopomofo
            )
        })
}

#[cfg_attr(
    not(test),
    expect(dead_code, reason = "for the keys and candidates of input languages")
)]
const CIRCLE: char = '\u{25cc}';

/// `text` as a label of its own: a dotted circle goes under a mark that has no letter before it,
/// which would be drawn left of the label, out of sight.
#[cfg_attr(
    not(test),
    expect(dead_code, reason = "for the keys and candidates of input languages")
)]
pub fn over_circle(text: &str) -> Cow<'_, str> {
    match text.chars().next() {
        Some(first) if is_mark(first) => Cow::Owned(format!("{CIRCLE}{text}")),
        Some(_) | None => Cow::Borrowed(text),
    }
}

/// Whether `c` is written on the letter before it.
#[cfg_attr(
    not(test),
    expect(dead_code, reason = "for the keys and candidates of input languages")
)]
fn is_mark(c: char) -> bool {
    let alone = matches!(c, '\u{200c}' | '\u{200d}' | '\u{ff9e}' | '\u{ff9f}'
        | '\u{1f3fb}'..='\u{1f3ff}' | '\u{fe00}'..='\u{fe0f}' | '\u{e0020}'..='\u{e007f}');
    !alone && format!("a{c}").graphemes(true).count() == 1
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_language_has_its_characters_shapes() {
        for (language, han) in [
            ("ja", Some(Han::Japanese)),
            ("ja-JP", Some(Han::Japanese)),
            ("ja_JP.UTF-8", Some(Han::Japanese)),
            ("ko-KR", Some(Han::Korean)),
            ("zh", Some(Han::Simplified)),
            ("zh-CN", Some(Han::Simplified)),
            ("zh_SG.UTF-8", Some(Han::Simplified)),
            ("zh-Hans-HK", Some(Han::Simplified)),
            ("zh-TW", Some(Han::Traditional)),
            ("zh_TW.UTF-8@radical", Some(Han::Traditional)),
            ("zh-Hant", Some(Han::Traditional)),
            ("zh-Hant-TW", Some(Han::Traditional)),
            ("zh-HK", Some(Han::HongKong)),
            ("zh-Hant-HK", Some(Han::HongKong)),
            ("zh-MO", Some(Han::HongKong)),
            ("yue", Some(Han::HongKong)),
            ("en-US", None),
            ("C", None),
            ("", None),
        ] {
            assert_eq!(Han::of(language), han, "{language}");
        }
    }

    #[test]
    fn a_script_is_in_notos_font_and_then_in_fontconfigs() {
        let nothing = |_: &str| panic!("not asked where Noto is installed");
        let noto = |script, session| families(script, session, |_| true, nothing);
        assert_eq!(noto(Script::Han, Han::Japanese), ["Noto Sans CJK JP"]);
        assert_eq!(noto(Script::Han, Han::Simplified), ["Noto Sans CJK SC"]);
        assert_eq!(noto(Script::Han, Han::Traditional), ["Noto Sans CJK TC"]);
        assert_eq!(noto(Script::Han, Han::HongKong), ["Noto Sans CJK HK"]);
        assert_eq!(noto(Script::Han, Han::Korean), ["Noto Sans CJK KR"]);
        assert_eq!(noto(Script::Hangul, Han::Japanese), ["Noto Sans CJK KR"]);
        assert_eq!(noto(Script::Hiragana, Han::Korean), ["Noto Sans CJK JP"]);
        assert_eq!(noto(Script::Bopomofo, Han::Korean), ["Noto Sans CJK TC"]);
        assert_eq!(noto(Script::Bopomofo, Han::HongKong), ["Noto Sans CJK HK"]);
        assert_eq!(noto(Script::Thai, Han::Korean), ["Noto Sans Thai"]);

        let asked = |script, session| {
            families(
                script,
                session,
                |_| false,
                |pattern| Some(pattern.to_owned()),
            )
        };
        assert_eq!(
            asked(Script::Han, Han::Korean),
            ["sans-serif:lang=ko:charset=6f22"]
        );
        assert_eq!(
            asked(Script::Han, Han::Simplified),
            ["sans-serif:lang=zh-CN:charset=6c49"]
        );
        assert_eq!(
            asked(Script::Thai, Han::Korean),
            ["sans-serif:lang=th:charset=e01"]
        );
        assert!(asked(Script::Runic, Han::Korean).is_empty());
        assert!(families(Script::Thai, Han::Korean, |_| false, |_| None).is_empty());
    }

    #[test]
    fn every_sample_is_of_its_script() {
        for script in [
            Script::Han,
            Script::Katakana,
            Script::Hangul,
            Script::Bopomofo,
        ]
        .into_iter()
        .chain(
            (0x530..0x1800)
                .filter_map(char::from_u32)
                .map(|c| c.script()),
        ) {
            for session in [Han::Simplified, Han::Traditional] {
                let Some(pattern) = pattern(script, session) else {
                    continue;
                };
                let code = pattern.rsplit('=').next().unwrap();
                let sample = char::from_u32(u32::from_str_radix(code, 16).unwrap()).unwrap();
                assert_eq!(sample.script(), script, "{pattern}");
            }
        }
    }

    #[test]
    fn signs_go_with_the_script_beside_them() {
        assert_eq!(
            Han::beside("\u{3067}\u{3059}\u{3002}", Han::Korean),
            Han::Japanese
        );
        assert_eq!(
            Han::beside("\u{300c}\u{d55c}\u{300d}", Han::Simplified),
            Han::Korean
        );
        assert_eq!(
            Han::beside("\u{3109}\u{2c7}", Han::Korean),
            Han::Traditional
        );
        assert_eq!(Han::beside("\u{3001}", Han::HongKong), Han::HongKong);
        for c in "\u{3001}\u{3002}\u{300c}\u{300d}\u{30fb}\u{30fc}\u{ff0c}\u{ff1f}\u{ff01}".chars()
        {
            assert!(is_sign(c), "{c}");
        }
        for c in "a.,\u{b7}\u{2026}\u{ac00}\u{30a2}\u{6f22}\u{ff71}\u{3297}\u{2c7}".chars() {
            assert!(!is_sign(c), "{c}");
        }
    }

    #[test]
    fn a_mark_alone_is_of_the_script_it_is_shared_from() {
        assert_eq!(marks_script("\u{25cc}\u{64e}"), Some(Script::Arabic));
        for text in [
            "\u{628}\u{64e}",
            "\u{e48}",
            "\u{25cc}\u{301}",
            "a",
            "\u{2764}\u{fe0f}",
            "",
        ] {
            assert_eq!(marks_script(text), None, "{text}");
        }
    }

    #[test]
    fn a_mark_alone_is_over_a_circle() {
        for mark in [
            "\u{e48}", "\u{e31}", "\u{ec8}", "\u{64e}", "\u{5b0}", "\u{94d}", "\u{301}", "\u{102d}",
        ] {
            assert_eq!(over_circle(mark), format!("\u{25cc}{mark}"));
        }
        for text in [
            "",
            "a",
            "\u{e01}\u{e48}",
            "\u{e32}",
            "\u{628}",
            "\u{ac00}",
            "\u{200c}",
            "\u{1f600}",
            "\u{2c7}",
        ] {
            assert_eq!(over_circle(text), text);
        }
    }
}
