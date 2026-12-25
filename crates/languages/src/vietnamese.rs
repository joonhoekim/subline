//! Vietnamese by Telex or VNI. The key of a mark or a tone may come anywhere after its vowel; a
//! second time it takes itself back and is typed. The tone goes on the vowel the spelling wants,
//! found again at each key, as Unikey does.

use std::ops::Range;

use crate::{Key, Method, Step};

/// Past so many keys it is no word: what is shown is committed and the rest typed as it is.
const LONG: usize = 32;

/// How far back ⌫ looks for the keys of the last letter: the letter's own, and those of marks and
/// tones typed after it.
const REACH: usize = 8;
/// A letter's own key, two marks' and the tone's.
const KEYS_OF_A_LETTER: u32 = 4;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Style {
    Telex,
    Vni,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Mark {
    Circumflex,
    Horn,
    Breve,
    Stroke,
}

use Mark::{Breve, Circumflex, Horn, Stroke};

/// What a key may do in a word.
enum Role {
    /// Index into a row of `VOWELS`; 0 takes the tone off.
    Tone(usize),
    /// The marks it may put, on which letters.
    Mark(&'static [(char, Mark)]),
    Letter,
}

const TELEX_W: &[(char, Mark)] = &[('u', Horn), ('o', Horn), ('a', Breve)];
const STROKE: &[(char, Mark)] = &[('d', Stroke)];

/// Each vowel without a tone, then with á, à, ả, ã, ạ.
const VOWELS: [&str; 12] = [
    "aáàảãạ",
    "âấầẩẫậ",
    "ăắằẳẵặ",
    "eéèẻẽẹ",
    "êếềểễệ",
    "iíìỉĩị",
    "oóòỏõọ",
    "ôốồổỗộ",
    "ơớờởỡợ",
    "uúùủũụ",
    "ưứừửữự",
    "yýỳỷỹỵ",
];

#[rustfmt::skip]
const INITIALS: &[&str] = &[
    "", "b", "c", "ch", "d", "g", "gh", "gi", "h", "k", "kh", "l", "m", "n", "ng", "ngh", "nh",
    "p", "ph", "q", "qu", "r", "s", "t", "th", "tr", "v", "x",
];
/// Every nucleus a syllable can have, its marks taken off.
#[rustfmt::skip]
const NUCLEI: &[&str] = &[
    "a", "e", "i", "o", "u", "y",
    "ai", "ao", "au", "ay", "eo", "eu", "ia", "ie", "iu", "oa", "oe", "oi", "oo", "ua", "ue",
    "ui", "uo", "uu", "uy", "ya", "ye",
    "iai", "ieu", "oai", "oao", "oay", "oeo", "uay", "uoi", "uou", "uya", "uye", "uyu", "yeu",
];
/// Those of several letters with a mark in them, as far as they are typed.
#[rustfmt::skip]
const MARKED: &[&str] = &[
    "âu", "ây", "êu", "iê", "iêu", "oă", "ôi", "ơi", "ôô", "uâ", "uây", "uê", "uô", "uôi", "uơ",
    "ưa", "ưi", "ươ", "ươi", "ươu", "ưu", "uyê", "yê", "yêu", "ưo", "ưoi", "ưou",
];
const FINALS: &[&str] = &["", "c", "ch", "m", "n", "ng", "nh", "p", "t", "k"];

impl Style {
    /// Whether `c` goes on with a word, or begins one.
    fn takes(self, c: char, begun: bool) -> bool {
        match self {
            Self::Telex => c.is_ascii_alphabetic(),
            Self::Vni => c.is_ascii_alphabetic() || (begun && c.is_ascii_digit()),
        }
    }

    fn role(self, c: char) -> Role {
        match (self, c.to_ascii_lowercase()) {
            (Self::Telex, 'z') | (Self::Vni, '0') => Role::Tone(0),
            (Self::Telex, 's') | (Self::Vni, '1') => Role::Tone(1),
            (Self::Telex, 'f') | (Self::Vni, '2') => Role::Tone(2),
            (Self::Telex, 'r') | (Self::Vni, '3') => Role::Tone(3),
            (Self::Telex, 'x') | (Self::Vni, '4') => Role::Tone(4),
            (Self::Telex, 'j') | (Self::Vni, '5') => Role::Tone(5),
            (Self::Telex, 'a') => Role::Mark(&[('a', Circumflex)]),
            (Self::Telex, 'e') => Role::Mark(&[('e', Circumflex)]),
            (Self::Telex, 'o') => Role::Mark(&[('o', Circumflex)]),
            (Self::Telex, 'w') => Role::Mark(TELEX_W),
            (Self::Telex, 'd') | (Self::Vni, '9') => Role::Mark(STROKE),
            (Self::Vni, '6') => {
                Role::Mark(&[('a', Circumflex), ('e', Circumflex), ('o', Circumflex)])
            }
            (Self::Vni, '7') => Role::Mark(&[('u', Horn), ('o', Horn)]),
            (Self::Vni, '8') => Role::Mark(&[('a', Breve)]),
            (Self::Telex | Self::Vni, _) => Role::Letter,
        }
    }
}

/// One letter of the word.
struct Letter {
    base: char,
    mark: Option<Mark>,
    upper: bool,
    /// ư typed as w alone.
    from_w: bool,
}

impl Letter {
    fn typed(c: char) -> Self {
        Self {
            base: c.to_ascii_lowercase(),
            mark: None,
            upper: c.is_ascii_uppercase(),
            from_w: false,
        }
    }

    /// In lower case and without a tone.
    fn marked(&self) -> char {
        match (self.base, self.mark) {
            ('d', Some(_)) => 'đ',
            ('a', Some(Circumflex)) => 'â',
            ('a', Some(_)) => 'ă',
            ('e', Some(_)) => 'ê',
            ('o', Some(Circumflex)) => 'ô',
            ('o', Some(_)) => 'ơ',
            ('u', Some(_)) => 'ư',
            (base, _) => base,
        }
    }

    fn with_tone(&self, tone: usize) -> char {
        let marked = self.marked();
        let toned = VOWELS
            .iter()
            .find(|v| v.starts_with(marked))
            .and_then(|v| v.chars().nth(tone))
            .unwrap_or(marked);
        if self.upper { upper(toned) } else { toned }
    }
}

fn upper(c: char) -> char {
    c.to_uppercase().next().unwrap_or(c)
}

fn untoned(c: char) -> char {
    let low = c.to_lowercase().next().unwrap_or(c);
    let plain = VOWELS
        .iter()
        .find(|v| v.contains(low))
        .and_then(|v| v.chars().next())
        .unwrap_or(low);
    if low == c { plain } else { upper(plain) }
}

fn vowel(c: char) -> bool {
    "aeiouy".contains(c)
}

/// Where the nucleus is, if the letters can be a syllable: the u of `qu` and the i of `gi` before
/// a vowel belong to the initial.
fn nucleus(letters: &[Letter]) -> Option<Range<usize>> {
    let word: String = letters.iter().map(|l| l.base).collect();
    let mut from = word.find(vowel)?;
    let vowel_after = word[from + 1..].starts_with(vowel);
    if vowel_after && (word.starts_with("qu") || word.starts_with("gi")) {
        from += 1;
    }
    let to = word[from..]
        .find(|c| !vowel(c))
        .map_or(word.len(), |n| from + n);
    let syllable = INITIALS.contains(&&word[..from])
        && NUCLEI.contains(&&word[from..to])
        && FINALS.contains(&&word[to..]);
    syllable.then_some(from..to)
}

/// What a mark's key did to the word.
enum Marked {
    Put,
    /// The mark was there and is taken back, so the key is typed.
    TakenBack,
    Nowhere,
}

fn stroke(letters: &mut [Letter]) -> Marked {
    let whole = letters.len() == 1 || nucleus(letters).is_some();
    match letters.first_mut() {
        Some(d) if d.base == 'd' && whole => match d.mark.take() {
            Some(_) => Marked::TakenBack,
            None => {
                d.mark = Some(Stroke);
                Marked::Put
            }
        },
        Some(_) | None => Marked::Nowhere,
    }
}

/// ươ is one sound: the key marks both, but uơ stays while nothing follows (thuở, huơ).
fn horn_uo(letters: &mut [Letter], u: usize) -> Marked {
    let horned = |l: &Letter| l.mark == Some(Horn);
    if horned(&letters[u]) && horned(&letters[u + 1]) {
        (letters[u].mark, letters[u + 1].mark) = (None, None);
        return Marked::TakenBack;
    }
    let bare = letters[u].mark.is_none() && letters[u + 1].mark.is_none();
    letters[u + 1].mark = Some(Horn);
    if !bare || u + 2 < letters.len() {
        letters[u].mark = Some(Horn);
    }
    Marked::Put
}

fn mark(letters: &mut Vec<Letter>, marks: &[(char, Mark)]) -> Marked {
    if marks == STROKE {
        return stroke(letters);
    }
    let Some(at) = nucleus(letters) else {
        return Marked::Nowhere;
    };
    if letters.len() == 2 && letters[0].base == 'q' {
        return Marked::Nowhere;
    }
    let bases: String = letters[at.clone()].iter().map(|l| l.base).collect();
    let horn = marks.contains(&('o', Horn));
    if let (true, Some(uo)) = (horn, bases.find("uo")) {
        return horn_uo(letters, at.start + uo);
    }
    let fits = |l: &Letter| marks.iter().find(|m| m.0 == l.base).map(|m| m.1);
    // ưa, ưu, ưi: the horn is the first vowel's. Elsewhere the last that can take the mark does.
    let on = match (horn, bases.as_str()) {
        (true, "ua" | "uu" | "ui") => Some(at.start),
        _ => at.clone().rev().find(|&i| fits(&letters[i]).is_some()),
    };
    let Some((on, new)) = on.and_then(|i| Some((i, fits(&letters[i])?))) else {
        return Marked::Nowhere;
    };
    if letters[on].mark == Some(new) {
        if letters[on].from_w {
            letters.remove(on);
        } else {
            letters[on].mark = None;
        }
        return Marked::TakenBack;
    }
    let before = letters[on].mark.replace(new);
    // khoeo, ngoao: there is no ôe and no ôa, so the second o is a letter.
    let made: String = letters[at].iter().map(Letter::marked).collect();
    if made.chars().count() > 1 && !MARKED.contains(&made.as_str()) {
        letters[on].mark = before;
        return Marked::Nowhere;
    }
    Marked::Put
}

/// Which letter the tone goes on.
fn tone_at(letters: &[Letter]) -> Option<usize> {
    let at = nucleus(letters)?;
    if let Some(marked) = at.clone().rev().find(|&i| letters[i].mark.is_some()) {
        return Some(marked);
    }
    let open = at.end == letters.len();
    let first = at.len() == 1 || (at.len() == 2 && open);
    Some(if first { at.start } else { at.start + 1 })
}

/// uơ with more after it is ươ.
fn join_uo(letters: &mut [Letter]) {
    let Some(at) = nucleus(letters) else { return };
    for o in at.skip(1) {
        let horned = |i: usize| letters[i].mark == Some(Horn);
        if (letters[o - 1].base, letters[o].base) == ('u', 'o')
            && o + 1 < letters.len()
            && horned(o) != horned(o - 1)
        {
            (letters[o - 1].mark, letters[o].mark) = (Some(Horn), Some(Horn));
        }
    }
}

/// How the rest of a word is read once a key has been taken back.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Reading {
    Whole,
    /// A mark was: letters and a tone (oóc is ooocs).
    NoMarks,
    /// A tone was: letters.
    Letters,
}

fn text(style: Style, keys: &[char]) -> String {
    let mut letters: Vec<Letter> = Vec::new();
    let mut tone = 0;
    let mut reading = Reading::Whole;
    // While the letters are no syllable, the tone stays where it was in the last one.
    let mut tone_on = None;
    for &c in keys {
        let role = match (style.role(c), reading) {
            (role, Reading::Whole) => role,
            (Role::Tone(t), Reading::NoMarks) => Role::Tone(t),
            (Role::Mark(_) | Role::Letter, Reading::NoMarks) | (_, Reading::Letters) => {
                Role::Letter
            }
        };
        match role {
            Role::Tone(t) if nucleus(&letters).is_some() && (t != 0 || tone != 0) => {
                if t == tone {
                    tone = 0;
                    reading = Reading::Letters;
                    letters.push(Letter::typed(c));
                } else {
                    tone = t;
                }
            }
            Role::Mark(marks) => match mark(&mut letters, marks) {
                Marked::Put => {}
                Marked::TakenBack => {
                    reading = Reading::NoMarks;
                    letters.push(Letter::typed(c));
                }
                // w with no vowel to mark is ư.
                Marked::Nowhere
                    if marks == TELEX_W
                        && !letters.iter().any(|l| vowel(l.base) || l.base == 'q') =>
                {
                    letters.push(Letter {
                        base: 'u',
                        mark: Some(Horn),
                        upper: c.is_ascii_uppercase(),
                        from_w: true,
                    });
                }
                Marked::Nowhere => letters.push(Letter::typed(c)),
            },
            Role::Tone(_) | Role::Letter => letters.push(Letter::typed(c)),
        }
        if reading == Reading::Whole {
            join_uo(&mut letters);
        }
        tone_on = tone_at(&letters).or(tone_on);
    }
    letters
        .iter()
        .enumerate()
        .map(|(i, l)| l.with_tone(if tone_on == Some(i) { tone } else { 0 }))
        .collect()
}

/// A word to compare: without its tone, and with one spelling of a horned uo at its end, whose u
/// has its horn only while a letter follows.
fn compared(text: &str) -> Vec<char> {
    let mut letters: Vec<char> = text.chars().map(untoned).collect();
    if let [.., u, o] = letters.as_mut_slice()
        && matches!((*u, *o), ('ư' | 'Ư', 'o' | 'O' | 'ơ' | 'Ơ'))
    {
        *u = if *u == 'ư' { 'u' } else { 'U' };
        *o = if o.is_lowercase() { 'ơ' } else { 'Ơ' };
    }
    letters
}

/// The keys that make the word without its last letter, its tone kept: the fewest taken out that
/// do. None if no few keys of the last do.
fn without_last(style: Style, keys: &[char], shown: &str) -> Option<Vec<char>> {
    let last = shown.char_indices().next_back()?.0;
    let want = compared(&shown[..last]);
    let far = keys.len().saturating_sub(REACH);
    let reach = keys.len() - far;
    (1..=KEYS_OF_A_LETTER).find_map(|count| {
        (1u32..1 << reach)
            .filter(|out| out.count_ones() == count)
            .find_map(|out| {
                let left: Vec<char> = keys
                    .iter()
                    .enumerate()
                    .filter(|(i, _)| *i < far || out >> (keys.len() - 1 - i) & 1 == 0)
                    .map(|(_, c)| *c)
                    .collect();
                (compared(&text(style, &left)) == want).then_some(left)
            })
    })
}

pub(crate) struct Word {
    style: Style,
    keys: Vec<char>,
    preedit: String,
    /// The word was too long, so the keys go by until it ends.
    given_up: bool,
}

impl Word {
    pub(crate) fn new(style: Style) -> Self {
        Self {
            style,
            keys: Vec::new(),
            preedit: String::new(),
            given_up: false,
        }
    }
}

impl Method for Word {
    fn key(&mut self, key: Key) -> Step {
        let begun = self.given_up || !self.keys.is_empty();
        let Some(c) = key.text.filter(|c| self.style.takes(*c, begun)) else {
            return Step {
                commit: self.flush(),
                ..Step::default()
            };
        };
        if self.keys.len() == LONG {
            let commit = self.flush();
            self.given_up = true;
            return Step {
                commit,
                ..Step::default()
            };
        }
        if self.given_up {
            return Step::default();
        }
        self.keys.push(c);
        self.preedit = text(self.style, &self.keys);
        Step {
            taken: true,
            commit: String::new(),
            preedit: self.preedit.clone(),
        }
    }

    fn backspace(&mut self) -> Step {
        if self.keys.is_empty() {
            return Step::default();
        }
        match without_last(self.style, &self.keys, &self.preedit) {
            Some(left) => self.keys = left,
            None => {
                self.keys.pop();
            }
        }
        self.preedit = text(self.style, &self.keys);
        Step {
            taken: true,
            commit: String::new(),
            preedit: self.preedit.clone(),
        }
    }

    fn flush(&mut self) -> String {
        self.keys.clear();
        self.given_up = false;
        std::mem::take(&mut self.preedit)
    }

    fn preedit(&self) -> &str {
        &self.preedit
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// ⌫ finds the keys of the last letter at every point of every vector.
    #[test]
    fn the_last_letter_always_has_its_keys() {
        let vectors = include_str!("../tests/words/vi-telex.tsv");
        let words = vectors.lines().filter(|l| !l.starts_with('#'));
        let mut without = Vec::new();
        for keys in words.filter_map(|l| l.split('\t').next()) {
            let keys: Vec<char> = keys.chars().collect();
            for end in 1..=keys.len() {
                let shown = text(Style::Telex, &keys[..end]);
                if without_last(Style::Telex, &keys[..end], &shown).is_none() {
                    without.push(format!(
                        "{}: {shown}",
                        keys[..end].iter().collect::<String>()
                    ));
                }
            }
        }
        assert!(
            without.is_empty(),
            "{}: {:?}",
            without.len(),
            &without[..without.len().min(40)]
        );
    }
}
