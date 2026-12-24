//! Names one after another in one string, so that a search reads through them once.

/// How a needle stands in a name, the better first.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Place {
    Name,
    NameStart,
    /// A keyword that is a word of the name as well: the star of 빈 별, before those of the zodiac.
    KeywordInName,
    Keyword,
    WordStart,
    Inside,
}

struct Term {
    start: usize,
    symbol: usize,
    /// The symbol's name rather than a keyword.
    name: bool,
}

struct Word {
    start: usize,
    term: usize,
}

/// The terms are kept without their spaces, each with a line break after it.
pub(crate) struct Haystack {
    text: String,
    terms: Vec<Term>,
    words: Vec<Word>,
}

impl Haystack {
    pub fn with_capacity(bytes: usize) -> Self {
        Self {
            text: String::with_capacity(bytes),
            terms: Vec::with_capacity(bytes / 12),
            words: Vec::with_capacity(bytes / 8),
        }
    }

    /// A symbol's name has to come before its keywords.
    pub fn add(
        &mut self,
        symbol: usize,
        name: bool,
        term: &str,
        mut spell: impl FnMut(char, &mut String),
    ) {
        let term_at = self.terms.len();
        self.terms.push(Term {
            start: self.text.len(),
            symbol,
            name,
        });
        let mut starts = true;
        for c in term.chars() {
            if c == ' ' {
                starts = true;
                continue;
            }
            if starts {
                self.words.push(Word {
                    start: self.text.len(),
                    term: term_at,
                });
            }
            starts = !is_hangul(c) && !c.is_alphanumeric();
            spell(c, &mut self.text);
        }
        self.text.push('\n');
    }

    /// Calls `found` with each symbol that has `needle` anywhere, once for each time.
    pub fn each(&self, needle: &str, mut found: impl FnMut(usize, Place)) {
        let (mut term, mut word) = (0, 0);
        let mut named = None;
        for (at, _) in self.text.match_indices(needle) {
            while self.terms.get(term + 1).is_some_and(|t| t.start <= at) {
                term += 1;
            }
            while self.words.get(word).is_some_and(|w| w.start < at) {
                word += 1;
            }
            let place = if self.words.get(word).is_some_and(|w| w.start == at) {
                self.place(needle, at, &self.terms[term], &mut named)
            } else {
                Place::Inside
            };
            found(self.terms[term].symbol, place);
        }
    }

    /// The same for the words that start with `needle` alone, which takes less reading.
    pub fn each_word(&self, needle: &str, mut found: impl FnMut(usize, Place)) {
        let mut named = None;
        for word in &self.words {
            if self.text.as_bytes()[word.start..].starts_with(needle.as_bytes()) {
                let term = &self.terms[word.term];
                found(
                    term.symbol,
                    self.place(needle, word.start, term, &mut named),
                );
            }
        }
    }

    /// `named` is the last symbol that had the needle in its name.
    fn place(&self, needle: &str, at: usize, term: &Term, named: &mut Option<usize>) -> Place {
        let first = at == term.start;
        let whole = first && self.text.as_bytes()[at + needle.len()] == b'\n';
        if term.name {
            *named = Some(term.symbol);
        }
        match (whole, term.name) {
            (true, true) => Place::Name,
            (true, false) if *named == Some(term.symbol) => Place::KeywordInName,
            (true, false) => Place::Keyword,
            (false, true) if first => Place::NameStart,
            (false, _) => Place::WordStart,
        }
    }
}

/// `subline_hangul::keys`, a syllable at a time from tables.
pub(crate) struct Script {
    cho: Vec<String>,
    jung: Vec<String>,
    jong: Vec<String>,
}

const GA: u32 = 0xac00;

fn syllable(c: char) -> Option<usize> {
    ('가'..='힣').contains(&c).then(|| (c as u32 - GA) as usize)
}

impl Script {
    pub fn new() -> Self {
        let part = |count: u32, step: u32, before: &str, after: &str| {
            (0..count)
                .filter_map(|i| char::from_u32(GA + i * step))
                .map(|c| {
                    let keys = subline_hangul::keys(c.encode_utf8(&mut [0; 4]));
                    keys[before.len()..keys.len() - after.len()].to_owned()
                })
                .collect()
        };
        Self {
            cho: part(19, 588, "", "k"),
            jung: part(21, 28, "r", ""),
            jong: part(28, 1, "rk", ""),
        }
    }

    pub fn keys(&self, c: char, out: &mut String) {
        match syllable(c) {
            Some(s) => {
                out.push_str(&self.cho[s / 588]);
                out.push_str(&self.jung[s % 588 / 28]);
                out.push_str(&self.jong[s % 28]);
            }
            None if is_jamo(c) => {
                out.push_str(&subline_hangul::keys(c.encode_utf8(&mut [0; 4])));
            }
            None => out.push(c),
        }
    }

    /// The key of the syllable's first consonant. A digit stays, and what no consonant is
    /// looked for by becomes a dot.
    pub fn initial(&self, c: char, out: &mut String) {
        match syllable(c) {
            Some(s) => out.push_str(&self.cho[s / 588]),
            None if is_consonant(c) => self.keys(c, out),
            None if c.is_ascii_digit() => out.push(c),
            None => out.push('.'),
        }
    }
}

pub(crate) fn lower(c: char, out: &mut String) {
    if c.is_ascii() || is_hangul(c) {
        out.push(c.to_ascii_lowercase());
    } else {
        out.extend(c.to_lowercase());
    }
}

pub(crate) fn is_consonant(c: char) -> bool {
    ('ㄱ'..='ㅎ').contains(&c)
}

pub(crate) fn is_jamo(c: char) -> bool {
    ('ㄱ'..='ㅣ').contains(&c)
}

pub(crate) fn is_hangul(c: char) -> bool {
    is_jamo(c) || syllable(c).is_some()
}
