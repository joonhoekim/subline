//! Hangul to Hanja: the words and characters a text ends with, their meanings, and the symbols
//! that go with a lone consonant.

use std::sync::LazyLock;

mod table;

use table::{CHARACTERS, SYMBOLS, WORDS, find, lines};

/// The longest Hangul looked up, in syllables.
const LONGEST: usize = 12;

/// What the Hangul before the cursor can become.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Candidate {
    /// The Hangul it replaces, the last of the text looked up.
    pub hangul: &'static str,
    pub hanja: &'static str,
}

/// The candidates for what `text` ends with, the longest Hangul first, then the commonest.
pub fn before(text: &str) -> Vec<Candidate> {
    let mut starts = [0; LONGEST];
    let mut count = 0;
    for (at, c) in text.char_indices().rev().take(LONGEST) {
        if !is_syllable(c) {
            break;
        }
        starts[count] = at;
        count += 1;
    }
    let mut out = Vec::new();
    for (nth, &start) in starts[..count].iter().enumerate().rev() {
        let hangul = &text[start..];
        if nth > 0 {
            if let Some(line) = find(WORDS, hangul) {
                out.extend(line.entries().map(|hanja| Candidate {
                    hangul: line.key,
                    hanja,
                }));
            }
        } else if let Some(line) = find(CHARACTERS, hangul) {
            out.extend(line.characters().map(|(hanja, _)| Candidate {
                hangul: line.key,
                hanja,
            }));
        }
    }
    out
}

/// The meaning and reading of one character ("나라 한"), as it is read `reading` where it has
/// several; none if it is not known. A character with no meaning under that reading gives the one
/// of another, first the reading that differs only by the initial sound rule (력 for 역).
pub fn meaning(hanja: char, reading: char) -> Option<&'static str> {
    let from = MEANINGS.partition_point(|m| m.hanja < hanja);
    let of = MEANINGS[from..].iter().take_while(|m| m.hanja == hanja);
    of.min_by_key(|m| {
        if m.reading == reading {
            0
        } else if initial_sound_rule(m.reading, reading) {
            1
        } else {
            2
        }
    })
    .map(|m| m.text)
}

/// The special characters a lone consonant stands for (ㅁ: ※ ☆ ★ ...); none for others.
pub fn symbols(jamo: char) -> &'static [char] {
    MARKS
        .iter()
        .find(|marks| marks.jamo == jamo)
        .map_or(&[], |marks| &marks.symbols)
}

struct Meaning {
    hanja: char,
    reading: char,
    text: &'static str,
}

static MEANINGS: LazyLock<Box<[Meaning]>> = LazyLock::new(|| {
    let mut out = Vec::new();
    for line in lines(CHARACTERS) {
        for (hanja, text) in line.characters().filter(|(_, text)| !text.is_empty()) {
            if let (Some(hanja), Some(reading)) = (hanja.chars().next(), line.key.chars().next()) {
                out.push(Meaning {
                    hanja,
                    reading,
                    text,
                });
            }
        }
    }
    out.sort_by_key(|m| (m.hanja, m.reading));
    out.into_boxed_slice()
});

struct Marks {
    jamo: char,
    symbols: Box<[char]>,
}

static MARKS: LazyLock<Box<[Marks]>> = LazyLock::new(|| {
    lines(SYMBOLS)
        .filter_map(|line| {
            Some(Marks {
                jamo: line.key.chars().next()?,
                symbols: line.entries().flat_map(str::chars).collect(),
            })
        })
        .collect()
});

fn is_syllable(c: char) -> bool {
    ('가'..='힣').contains(&c)
}

/// Whether two readings are one that changes at the start of a word: 력 역, 녀 여, 락 낙.
fn initial_sound_rule(a: char, b: char) -> bool {
    const PER_INITIAL: u32 = 588;
    const CHANGING: [u32; 3] = [2, 5, 11];
    if !is_syllable(a) || !is_syllable(b) {
        return false;
    }
    let (a, b) = (a as u32 - '가' as u32, b as u32 - '가' as u32);
    a % PER_INITIAL == b % PER_INITIAL
        && CHANGING.contains(&(a / PER_INITIAL))
        && CHANGING.contains(&(b / PER_INITIAL))
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;

    use super::*;

    #[test]
    fn tables_are_sorted_and_hold_no_duplicate() {
        for table in [CHARACTERS, WORDS, SYMBOLS] {
            let keys: Vec<_> = lines(table).map(|line| line.key).collect();
            assert!(keys.len() > 10);
            assert!(keys.is_sorted_by(|a, b| a < b));
            for line in lines(table) {
                let found = find(table, line.key).expect("every key is found");
                assert_eq!(found.key, line.key);
                assert!(line.entries().count() > 0, "{}", line.key);
            }
        }
        for line in lines(CHARACTERS) {
            let mut seen = HashSet::new();
            assert!(line.characters().all(|(c, _)| seen.insert(c)));
            assert!(line.key.chars().count() == 1 && line.key.chars().all(is_syllable));
        }
        for line in lines(WORDS) {
            let mut seen = HashSet::new();
            assert!(line.entries().all(|word| seen.insert(word)));
        }
        for marks in MARKS.iter() {
            let mut seen = HashSet::new();
            assert!(marks.symbols.iter().all(|c| seen.insert(c)));
        }
    }

    #[test]
    fn a_word_has_as_many_characters_as_syllables() {
        for line in lines(WORDS) {
            let syllables = line.key.chars().count();
            assert!((2..=LONGEST).contains(&syllables), "{}", line.key);
            assert!(line.key.chars().all(is_syllable), "{}", line.key);
            for word in line.entries() {
                assert_eq!(word.chars().count(), syllables, "{word}");
                assert!(!word.chars().any(is_syllable), "{word}");
            }
        }
    }

    #[test]
    fn a_missing_key_is_not_found() {
        for key in ["", "#", "a", "갂", "힣", "힣힣", "가가가가가", "漢"] {
            assert!(find(WORDS, key).is_none(), "{key}");
        }
    }

    #[test]
    fn the_initial_sound_rule_joins_its_readings() {
        assert!(initial_sound_rule('력', '역'));
        assert!(initial_sound_rule('여', '녀'));
        assert!(initial_sound_rule('락', '낙'));
        assert!(!initial_sound_rule('력', '격'));
        assert!(!initial_sound_rule('력', '영'));
        assert!(!initial_sound_rule('a', '역'));
    }
}
