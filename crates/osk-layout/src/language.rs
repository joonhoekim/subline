//! A language's letters as data: a short TOML file says its rows, and `Letters` is what the
//! letters page shows of it over a keymap. Anything a file has that is not known makes it broken
//! as a whole, so a typo is told, not guessed at.

use std::{collections::BTreeMap, fmt, sync::Arc};

use crate::{
    Keymap,
    keymap::{us_char, us_key},
    text::{capital, is_letter, is_native_digit, is_rtl},
};

pub(crate) const MAX_ROWS: usize = 4;
pub(crate) const MAX_COLUMNS: usize = 13;
/// What a long press on one key offers at most in a file.
const MAX_LONG: usize = 12;
const MAX_NAME: usize = 24;
const MAX_ABC: usize = 8;
/// The word a flick board's row has for the key that turns the last kana round.
const CYCLE: &str = "*kana";

/// What a key gives.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Gives {
    /// Text as it is.
    Text(String),
    /// A key's place, as the US character on it: the input method makes a letter of it.
    Us(char),
    /// A dead key, as the accent it shows: it goes on the letter typed next.
    Dead(String),
}

/// One side of a letter key.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Face {
    pub shown: String,
    pub gives: Gives,
    /// Offered on a long press.
    pub long: Vec<String>,
}

impl Face {
    fn text(text: &str) -> Self {
        Self {
            shown: text.to_owned(),
            gives: Gives::Text(text.to_owned()),
            long: Vec::new(),
        }
    }
}

/// The five kana of a flick key: tapped, then left, up, right and down.
pub(crate) type Kana = [String; 5];

#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Slot {
    Letter { plain: Face, shift: Face },
    Flick(Kana),
    CycleKana,
}

/// A language's board, as its file says or as made from a keymap.
#[derive(Debug, Clone, PartialEq)]
pub struct Language {
    /// In the language itself.
    pub name: String,
    pub(crate) rows: Vec<Vec<Slot>>,
    /// The page key's words for the letters.
    pub(crate) abc: Option<String>,
    /// What the comma and full stop keys type, and what a long press on them offers.
    pub(crate) comma: Vec<String>,
    pub(crate) period: Vec<String>,
    /// From one to nine, then nought.
    pub(crate) digits: Vec<String>,
    pub(crate) rtl: bool,
    /// The locale whose shapes its Han characters have.
    pub han: Option<String>,
    /// Someone who writes the language has looked at it.
    pub reviewed: bool,
}

macro_rules! built_in {
    ($($id:literal),* $(,)?) => {
        /// The boards that come with the keyboard, by id.
        pub const BUILT_IN: &[(&str, &str)] =
            &[$(($id, include_str!(concat!("../languages/", $id, ".toml")))),*];
    };
}

built_in![
    "ar",
    "bn",
    "cangjie",
    "cs",
    "de",
    "el",
    "es",
    "fa",
    "fr",
    "he",
    "hi",
    "hy",
    "ja",
    "ja-flick",
    "ka",
    "ko",
    "pl",
    "pt",
    "ru",
    "th",
    "tr",
    "uk",
    "vi",
    "zh-bopomofo",
    "zh-pinyin",
];

#[derive(Default)]
struct Draft {
    name: Option<String>,
    letters: Vec<Vec<String>>,
    shift: Shift,
    types: Vec<Vec<String>>,
    long: Vec<(String, Vec<String>)>,
    flick: bool,
}

#[derive(Default)]
enum Shift {
    /// The capitals.
    #[default]
    Capitals,
    None,
    Rows(Vec<Vec<String>>),
}

fn words(value: &toml::Value, at: &str, most: usize) -> Result<Vec<String>, String> {
    let words: Vec<String> = value
        .as_str()
        .ok_or_else(|| format!("{at}: text, its keys apart by spaces"))?
        .split_whitespace()
        .map(str::to_owned)
        .collect();
    if words.is_empty() || words.len() > most {
        return Err(format!("{at}: from 1 to {most} keys"));
    }
    if words.iter().any(|w| w.contains(char::is_control)) {
        return Err(format!("{at}: no control characters"));
    }
    Ok(words)
}

fn rows(value: &toml::Value, at: &str) -> Result<Vec<Vec<String>>, String> {
    let rows = value
        .as_array()
        .filter(|r| (1..=MAX_ROWS).contains(&r.len()))
        .ok_or_else(|| format!("{at}: [ … ] of 1 to {MAX_ROWS} rows"))?;
    rows.iter()
        .enumerate()
        .map(|(n, row)| words(row, &format!("{at} {}", n + 1), MAX_COLUMNS))
        .collect()
}

fn text(value: &toml::Value, at: &str, most: usize) -> Result<String, String> {
    value
        .as_str()
        .filter(|t| !t.is_empty() && t.chars().count() <= most && !t.contains(char::is_control))
        .map(str::to_owned)
        .ok_or_else(|| format!("{at}: text of at most {most} characters"))
}

fn same_shape(a: &[Vec<String>], b: &[Vec<String>], at: &str) -> Result<(), String> {
    let lengths = |rows: &[Vec<String>]| rows.iter().map(Vec::len).collect::<Vec<_>>();
    if lengths(a) != lengths(b) {
        return Err(format!("{at}: as many rows and keys as letters"));
    }
    Ok(())
}

impl Language {
    /// Reads a language file (`version = 1`).
    pub fn parse(source: &str) -> Result<Self, String> {
        let table: toml::Table = source
            .parse()
            .map_err(|e: toml::de::Error| format!("TOML: {}", e.message()))?;
        if table.get("version").and_then(|v| v.as_integer()) != Some(1) {
            return Err("version: 1".into());
        }
        let mut draft = Draft::default();
        let mut language = Self {
            name: String::new(),
            rows: Vec::new(),
            abc: None,
            comma: Vec::new(),
            period: Vec::new(),
            digits: Vec::new(),
            rtl: false,
            han: None,
            reviewed: false,
        };
        for (key, value) in &table {
            match key.as_str() {
                "version" => {}
                "name" => draft.name = Some(text(value, key, MAX_NAME)?),
                "letters" => draft.letters = rows(value, key)?,
                "shift" if value.as_str() == Some("none") => draft.shift = Shift::None,
                "shift" => draft.shift = Shift::Rows(rows(value, key)?),
                "types" => draft.types = rows(value, key)?,
                "long" => {
                    let table = value.as_table().ok_or("long: written [long]")?;
                    for (key, value) in table {
                        let offered = words(value, &format!("long.{key}"), MAX_LONG)?;
                        draft.long.push((key.clone(), offered));
                    }
                }
                "abc" => language.abc = Some(text(value, key, MAX_ABC)?),
                "comma" => language.comma = words(value, key, MAX_LONG + 1)?,
                "period" => language.period = words(value, key, MAX_LONG + 1)?,
                "digits" => {
                    language.digits = words(value, key, 10)?;
                    if language.digits.len() != 10 {
                        return Err("digits: ten, from one to nine and then nought".into());
                    }
                }
                "direction" => {
                    language.rtl = match value.as_str() {
                        Some("rtl") => true,
                        Some("ltr") => false,
                        _ => return Err("direction: ltr or rtl".into()),
                    }
                }
                "han" => language.han = Some(text(value, key, MAX_NAME)?),
                "kind" => {
                    draft.flick = match value.as_str() {
                        Some("rows") => false,
                        Some("flick") => true,
                        _ => return Err("kind: rows or flick".into()),
                    }
                }
                "reviewed" => {
                    language.reviewed = value.as_bool().ok_or("reviewed: true or false")?;
                }
                other => {
                    return Err(format!(
                        "{other}: not a key of a language's board; version, name, letters, shift, types, [long], abc, comma, period, digits, direction, han, kind or reviewed"
                    ));
                }
            }
        }
        language.name = draft.name.take().ok_or("name: the language's own")?;
        if draft.letters.is_empty() {
            return Err("letters: [ … ]".into());
        }
        language.rows = if draft.flick {
            draft.kana()?
        } else {
            draft.keys()?
        };
        Ok(language)
    }

    /// The board that comes with the keyboard under `id`.
    pub fn built_in(id: &str) -> Option<Self> {
        let (_, text) = BUILT_IN.iter().find(|(name, _)| *name == id)?;
        Some(Self::parse(text).unwrap_or_else(|e| panic!("the built-in board {id}: {e}")))
    }

    pub(crate) fn is_flick(&self) -> bool {
        self.rows
            .iter()
            .flatten()
            .any(|s| matches!(s, Slot::Flick(_)))
    }

    /// Its keys go to an input method, by place or as kana; the letters shown are not on any
    /// keymap.
    fn composed(&self) -> bool {
        self.rows.iter().flatten().any(|slot| match slot {
            Slot::Letter { plain, .. } => matches!(plain.gives, Gives::Us(_)),
            Slot::Flick(_) | Slot::CycleKana => true,
        })
    }

    fn has_shift(&self) -> bool {
        self.rows.iter().flatten().any(|slot| match slot {
            Slot::Letter { plain, shift } => plain.shown != shift.shown,
            Slot::Flick(_) | Slot::CycleKana => false,
        })
    }
}

impl Draft {
    /// What is offered on a long press on `shown`, a letter of its own or the capital of `plain`.
    fn long_of(&self, shown: &str, plain: &str) -> Vec<String> {
        let list = |key: &str| self.long.iter().find(|(k, _)| k == key).map(|(_, l)| l);
        match (list(shown), list(plain)) {
            (Some(own), _) => own.clone(),
            (None, Some(plain)) => {
                let mut out: Vec<String> = Vec::new();
                for text in plain {
                    let text = capital(text).unwrap_or_else(|| text.clone());
                    if text != shown && !out.contains(&text) {
                        out.push(text);
                    }
                }
                out
            }
            (None, None) => Vec::new(),
        }
    }

    fn keys(self) -> Result<Vec<Vec<Slot>>, String> {
        let shift: Vec<Vec<String>> = match &self.shift {
            Shift::Rows(rows) => {
                same_shape(rows, &self.letters, "shift")?;
                rows.clone()
            }
            Shift::None => self.letters.clone(),
            Shift::Capitals => self
                .letters
                .iter()
                .map(|row| {
                    row.iter()
                        .map(|t| capital(t).unwrap_or_else(|| t.clone()))
                        .collect()
                })
                .collect(),
        };
        if !self.types.is_empty() {
            same_shape(&self.types, &self.letters, "types")?;
        }
        if let Some((key, _)) = self.long.iter().find(|(key, _)| {
            !self
                .letters
                .iter()
                .chain(&shift)
                .flatten()
                .any(|t| t == key)
        }) {
            return Err(format!("long.{key}: not a key of letters or shift"));
        }
        let mut out = Vec::new();
        for (r, (letters, shifted)) in self.letters.iter().zip(&shift).enumerate() {
            let mut row = Vec::new();
            for (i, (plain, shift)) in letters.iter().zip(shifted).enumerate() {
                let mut faces = [plain, shift].map(|shown| Face {
                    long: self.long_of(shown, plain),
                    ..Face::text(shown)
                });
                if let Some(types) = self.types.get(r) {
                    let at = format!("types {}, key {}", r + 1, i + 1);
                    let mut chars = types[i].chars();
                    let us = chars
                        .next()
                        .filter(|&c| chars.next().is_none() && us_key(c).is_some_and(|k| !k.1))
                        .ok_or_else(|| format!("{at}: a key of the US layout, without Shift"))?;
                    faces[0].gives = Gives::Us(us);
                    faces[1].gives = Gives::Us(if plain == shift {
                        us
                    } else {
                        us_key(us)
                            .and_then(|(code, _)| us_char(code, true))
                            .unwrap_or(us)
                    });
                }
                let [plain, shift] = faces;
                row.push(Slot::Letter { plain, shift });
            }
            out.push(row);
        }
        Ok(out)
    }

    fn kana(self) -> Result<Vec<Vec<Slot>>, String> {
        if !matches!(self.shift, Shift::Capitals) || !self.types.is_empty() || !self.long.is_empty()
        {
            return Err("kind: a flick board has no shift, types or long".into());
        }
        if self.letters.len() != 4 || self.letters.iter().any(|r| r.len() != 3) {
            return Err("letters: a flick board has 4 rows of 3 keys".into());
        }
        self.letters
            .iter()
            .enumerate()
            .map(|(r, row)| {
                row.iter()
                    .enumerate()
                    .map(|(i, key)| {
                        if key == CYCLE {
                            return Ok(Slot::CycleKana);
                        }
                        let kana: Vec<String> = key.chars().map(String::from).collect();
                        kana.try_into().map(Slot::Flick).map_err(|_| {
                            format!(
                                "letters {}, key {}: five characters (tap, left, up, right, down) or {CYCLE}",
                                r + 1,
                                i + 1
                            )
                        })
                    })
                    .collect()
            })
            .collect()
    }
}

/// The typing keys by row: digits, then the three rows of letters, each in the order its keys
/// are across the board.
const KEYS: [&[u32]; 4] = [
    &[41, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13],
    &[16, 17, 18, 19, 20, 21, 22, 23, 24, 25, 26, 27],
    &[30, 31, 32, 33, 34, 35, 36, 37, 38, 39, 40, 43],
    &[86, 44, 45, 46, 47, 48, 49, 50, 51, 52, 53],
];
/// So many letters on the digit keys make a row of their own.
const ROW_OF_DIGITS: usize = 6;
/// So many signs that are not letters go on each of the comma and full stop keys.
const SIGNS: usize = 8;

impl Language {
    /// A board for a language without a file: the letters `keymap` types, where it has them. The
    /// letters AltGr gives are a long press on their key, and those of keys the board leaves out
    /// on the letter below them. `names` go before what the keymap types.
    pub(crate) fn derived(keymap: &Keymap, names: &Names) -> Self {
        let name = |code: u32, level: usize| {
            let name = names.get(&(code, level == 1)).filter(|_| level < 2);
            name.map(String::as_str)
        };
        let text = |code: u32, level: usize| name(code, level).or(keymap.text(code, level));
        let lettered = |code: u32| (0..2).any(|l| text(code, l).is_some_and(is_letter));
        let mut rows: Vec<Vec<u32>> = KEYS
            .iter()
            .map(|row| row.iter().copied().filter(|&c| lettered(c)).collect())
            .collect();
        if rows[0].len() < ROW_OF_DIGITS {
            rows[0].clear();
        } else {
            let typed = |&code: &u32| lettered(code) || code != 41 && text(code, 0).is_some();
            rows[0] = KEYS[0].iter().copied().filter(typed).collect();
        }
        rows.retain(|r| !r.is_empty());
        let on_board = |code: u32| rows.iter().flatten().any(|&c| c == code);
        // A key left out, and the one its letters go to: the nearest before it, a digit's on the
        // row below.
        let mut spilt: Vec<(u32, u32)> = Vec::new();
        for (r, row) in KEYS.iter().enumerate() {
            let below = if r == 0 && !row.iter().any(|&c| on_board(c)) {
                KEYS[1]
            } else {
                row
            };
            for (at, &code) in row.iter().enumerate() {
                let letters = (0..crate::keymap::LEVELS)
                    .any(|level| text(code, level).is_some_and(is_letter));
                if on_board(code) || !letters {
                    continue;
                }
                let before = below[..at.clamp(1, below.len())].iter().rev();
                let onto = before.copied().find(|&c| on_board(c));
                if let Some(onto) = onto.or(rows.iter().flatten().next().copied()) {
                    spilt.push((code, onto));
                }
            }
        }

        let mut signs: Vec<String> = Vec::new();
        let mut digits: Vec<char> = Vec::new();
        for &code in KEYS.iter().copied().flatten() {
            for level in 0..crate::keymap::LEVELS {
                let Some(t) = text(code, level) else { continue };
                let shown = level < 2 && on_board(code);
                if let Some(c) = t.chars().next().filter(|c| is_native_digit(*c)) {
                    digits.push(c);
                }
                if level < 2
                    && !shown
                    && !t.is_ascii()
                    && !is_letter(t)
                    && !t.starts_with(is_native_digit)
                    && !signs.iter().any(|s| s == t)
                {
                    signs.push(t.to_owned());
                }
            }
        }
        digits.sort_unstable();
        digits.dedup();
        let whole = digits.len() == 10 && digits[9] as u32 - digits[0] as u32 == 9;
        let digits = if whole {
            digits[1..]
                .iter()
                .chain(&digits[..1])
                .map(char::to_string)
                .collect()
        } else {
            Vec::new()
        };

        let slot = |code: u32| {
            let plain = text(code, 0).or(text(code, 1)).unwrap_or_default();
            let shift = text(code, 1).unwrap_or(plain);
            let faces = [plain, shift];
            let spilt: Vec<u32> = spilt
                .iter()
                .filter(|(_, onto)| *onto == code)
                .map(|(from, _)| *from)
                .collect();
            let long = |face: usize| {
                let mut out: Vec<String> = Vec::new();
                let own = [2 + face, 3 - face].map(|level| (code, level));
                let others = spilt
                    .iter()
                    .flat_map(|&c| [face, 1 - face, 2 + face, 3 - face].map(|level| (c, level)));
                for (code, level) in own.into_iter().chain(others) {
                    let Some(t) = text(code, level).filter(|t| is_letter(t)) else {
                        continue;
                    };
                    // The other case of a letter already there is a Shift away.
                    let other_case = level % 2 != face
                        && text(code, level ^ 1).is_some_and(|o| {
                            let (lower, upper) = if face == 0 { (o, t) } else { (t, o) };
                            capital(lower).as_deref() == Some(upper)
                        });
                    if !other_case && !faces.contains(&t) && !out.iter().any(|o| o == t) {
                        out.push(t.to_owned());
                    }
                }
                out
            };
            let face = |level: usize, shown: &str| {
                let us = us_char(code, level == 1).filter(|_| name(code, level).is_some());
                Face {
                    long: long(level),
                    gives: us.map_or_else(|| Gives::Text(shown.to_owned()), Gives::Us),
                    shown: shown.to_owned(),
                }
            };
            Slot::Letter {
                plain: face(0, plain),
                shift: face(1, shift),
            }
        };
        let rows: Vec<Vec<Slot>> = rows
            .iter()
            .map(|r| r.iter().map(|&c| slot(c)).collect())
            .collect();

        let mut alphabet: Vec<char> = rows
            .iter()
            .flatten()
            .filter_map(|s| match s {
                Slot::Letter { plain, .. } => plain.shown.chars().next(),
                Slot::Flick(_) | Slot::CycleKana => None,
            })
            .filter(|c| c.is_alphabetic())
            .collect();
        alphabet.sort_unstable();
        alphabet.dedup();
        let latin = alphabet.iter().any(char::is_ascii);
        let abc = (!latin && alphabet.len() >= 3).then(|| {
            let first: String = alphabet[..3].iter().collect();
            capital(&first[..alphabet[0].len_utf8()])
                .map_or(first.clone(), |_| first.to_uppercase())
        });
        let on_key = |stop: &str, signs: &[String]| {
            if signs.is_empty() {
                Vec::new()
            } else {
                std::iter::once(stop.to_owned())
                    .chain(signs.iter().cloned())
                    .collect()
            }
        };
        let (period, comma) = signs.split_at(signs.len().min(SIGNS));
        Self {
            name: keymap.name().to_owned(),
            rtl: alphabet.iter().any(|&c| is_rtl(c)),
            rows,
            abc,
            comma: on_key(",", &comma[..comma.len().min(SIGNS)]),
            period: on_key(".", period),
            digits,
            han: None,
            reviewed: false,
        }
    }
}

/// Which letters a board shows.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum BoardId {
    /// A language file's, by its name.
    Language(String),
    /// Made from the active keymap.
    Keymap,
}

/// The letters of a board: a language's keys over the keymap it is typed with.
#[derive(Clone, PartialEq)]
pub struct Letters {
    id: BoardId,
    language: Language,
    keymap: Arc<Keymap>,
    /// What an input method makes of a key, by the US character on it, for boards of key places.
    labels: BTreeMap<char, Slot>,
    /// The keymap's own letters, where only keys go and these are not on them.
    keys: Option<Arc<Letters>>,
    /// What an input method makes of a key (its code and Shift) that types the keymap's text.
    names: Names,
}

/// What an input method makes of keys, by code and Shift.
pub type Names = BTreeMap<(u32, bool), String>;

/// The id alone: a board is told apart by it often.
impl fmt::Debug for Letters {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.debug_tuple("Letters").field(&self.id).finish()
    }
}

impl Letters {
    pub fn new(id: BoardId, language: Language, keymap: Arc<Keymap>) -> Self {
        let labels = language
            .rows
            .iter()
            .flatten()
            .filter_map(|slot| match slot {
                Slot::Letter { plain, .. } => match plain.gives {
                    Gives::Us(c) => Some((c, slot.clone())),
                    Gives::Text(_) | Gives::Dead(_) => None,
                },
                Slot::Flick(_) | Slot::CycleKana => None,
            })
            .collect();
        let keys = language
            .composed()
            .then(|| Arc::new(Self::of_keymap(keymap.clone())));
        Self {
            id,
            language,
            keymap,
            labels,
            keys,
            names: Names::new(),
        }
    }

    /// The board of a language without a file.
    pub fn of_keymap(keymap: Arc<Keymap>) -> Self {
        let language = Language::derived(&keymap, &Names::new());
        Self::new(BoardId::Keymap, language, keymap)
    }

    /// As `of_keymap`, for a method that goes by a key's place: the letters are those it makes
    /// of the keys, by code and Shift.
    pub fn of_method(keymap: Arc<Keymap>, names: Names) -> Self {
        let language = Language::derived(&keymap, &names);
        Self::new(BoardId::Keymap, language, keymap)
    }

    /// The board that comes with the keyboard under `id`.
    pub fn built_in(id: &str, keymap: Arc<Keymap>) -> Option<Self> {
        let language = Language::built_in(id)?;
        Some(Self::new(
            BoardId::Language(id.to_owned()),
            language,
            keymap,
        ))
    }

    /// With the language's name in place of the file's or the keymap's.
    pub fn named(mut self, name: &str) -> Self {
        name.clone_into(&mut self.language.name);
        self
    }

    /// With what an input method makes of the keys, by code and Shift, shown on a board that
    /// follows the keymap.
    pub fn with_names(mut self, names: Names) -> Self {
        self.names = names;
        self
    }

    pub(crate) fn name_of(&self, code: u32, shift: bool) -> Option<&str> {
        self.names.get(&(code, shift)).map(String::as_str)
    }

    pub fn id(&self) -> &BoardId {
        &self.id
    }

    pub fn language(&self) -> &Language {
        &self.language
    }

    pub fn keymap(&self) -> &Arc<Keymap> {
        &self.keymap
    }

    /// Whether Shift changes a letter.
    pub fn has_shift(&self) -> bool {
        self.language.has_shift()
    }

    /// Its letters go through an input method, and are not on the keymap.
    pub fn composed(&self) -> bool {
        self.keys.is_some()
    }

    /// It shows what an input method makes of the keys.
    pub fn shows_method(&self) -> bool {
        self.composed() || !self.names.is_empty()
    }

    /// The letters that show: where only keys go, the keymap's for a composed language.
    pub fn shown(&self, keys_only: bool) -> &Self {
        match &self.keys {
            Some(keys) if keys_only => keys,
            _ => self,
        }
    }

    pub(crate) fn label(&self, us: char) -> Option<&Slot> {
        self.labels.get(&us)
    }

    /// Its kana are flicked from twelve keys.
    pub fn is_flick(&self) -> bool {
        self.language.is_flick()
    }

    /// What its first row begins with, as keyboards are called: QWERTY.
    pub fn first_letters(&self) -> Option<String> {
        let row = self.language.rows.first()?;
        let shown = row.iter().take(6).filter_map(|slot| match slot {
            Slot::Letter { plain, .. } => Some(plain.shown.to_uppercase()),
            Slot::Flick(_) | Slot::CycleKana => None,
        });
        Some(shown.collect()).filter(|s: &String| !s.is_empty())
    }
}
