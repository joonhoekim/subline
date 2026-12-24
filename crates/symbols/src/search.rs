use crate::Symbol;
use crate::haystack::{Place, is_consonant, is_hangul};
use crate::table::{TABLE, Table};

/// By what a query finds a symbol, the better first.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum How {
    /// The query is the symbol or its code point.
    Itself,
    Written,
    /// By the keys typed: a syllable not finished yet, or the other layout on.
    Keys,
    Initials,
    /// As written, in the middle of a word.
    Inside,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
struct Rank {
    how: How,
    place: Place,
}

/// Fewer keys than this are the start of too many words of the other language.
const OTHER_LAYOUT_KEYS: usize = 3;

type Ranks = Vec<Option<Rank>>;

pub(crate) fn search(query: &str, recent: &[String]) -> Vec<&'static Symbol> {
    let table = &*TABLE;
    let query = query.trim();
    if query.is_empty() {
        return Vec::new();
    }
    let joined: String = query.split_whitespace().collect();
    let mut ranks = ranks_of(table, &joined);
    if joined.len() < query.len() {
        let mut words: Vec<&str> = query.split_whitespace().collect();
        words.sort_unstable();
        words.dedup();
        let every = words
            .into_iter()
            .map(|word| ranks_of(table, word))
            .reduce(|mut all, word| {
                for (a, b) in all.iter_mut().zip(word) {
                    *a = a.zip(b).map(|(a, b)| a.max(b));
                }
                all
            });
        for (rank, every) in ranks.iter_mut().zip(every.into_iter().flatten()) {
            better(rank, every);
        }
    }
    let itself = Some(Rank {
        how: How::Itself,
        place: Place::Name,
    });
    let point = code_point(query);
    for (rank, symbol) in ranks.iter_mut().zip(&table.symbols) {
        if bare(symbol.text).eq(bare(query)) || point.is_some_and(|c| bare(symbol.text).eq([c])) {
            better(rank, itself);
        }
    }

    // An emoji has its group to be found in; a character of the same name comes before it.
    let mut hits: Vec<(Rank, usize, bool, usize)> = ranks
        .iter()
        .enumerate()
        .filter_map(|(at, rank)| {
            let Symbol { text, group, .. } = &table.symbols[at];
            let used = |rank| {
                let lately = recent.iter().position(|r| r == text);
                (rank, lately.unwrap_or(usize::MAX), group.emoji(), at)
            };
            rank.map(used)
        })
        .collect();
    hits.sort_unstable();
    // One letter is inside too many words to say anything, unless it is nowhere else.
    if joined.chars().nth(1).is_none() && hits.first().is_some_and(|h| h.0.how != How::Inside) {
        hits.truncate(hits.partition_point(|h| h.0.how != How::Inside));
    }
    hits.iter()
        .map(|&(_, _, _, at)| &table.symbols[at])
        .collect()
}

fn better(rank: &mut Option<Rank>, other: Option<Rank>) {
    if let Some(other) = other
        && rank.is_none_or(|rank| other < rank)
    {
        *rank = Some(other);
    }
}

/// How well each symbol has `needle`, which has no spaces.
fn ranks_of(table: &Table, needle: &str) -> Ranks {
    let mut ranks: Ranks = vec![None; table.symbols.len()];
    let mut found = |how: How, at: usize, place: Place| {
        let how = if place == Place::Inside {
            How::Inside
        } else {
            how
        };
        better(&mut ranks[at], Some(Rank { how, place }));
    };
    let written = needle.to_lowercase();
    if !needle.chars().any(is_hangul) {
        let written_in = |at, place| found(How::Written, at, place);
        // Every letter starts some word, so inside of words is not looked at.
        if needle.len() == 1 {
            table.latin.each_word(&written, written_in);
        } else {
            table.latin.each(&written, written_in);
        }
        if needle.len() >= OTHER_LAYOUT_KEYS && needle.is_ascii() {
            table
                .keys
                .each_word(needle, |at, place| found(How::Keys, at, place));
        }
        return ranks;
    }
    table
        .korean
        .each(&written, |at, place| found(How::Written, at, place));
    let keys = subline_hangul::keys(needle);
    if keys.len() > 1 {
        table
            .keys
            .each_word(&keys, |at, place| found(How::Keys, at, place));
        if needle.chars().all(is_consonant) {
            table
                .initials
                .each_word(&keys, |at, place| found(How::Initials, at, place));
        }
    }
    if keys.len() >= OTHER_LAYOUT_KEYS && keys.is_ascii() {
        table.latin.each_word(&keys.to_lowercase(), |at, place| {
            found(How::Keys, at, place);
        });
    }
    ranks
}

/// A symbol's characters without what only says how it is drawn: the variation selector and the
/// skin tones.
fn bare(text: &str) -> impl Iterator<Item = char> {
    text.chars()
        .filter(|c| !matches!(c, '\u{fe0f}' | '\u{1f3fb}'..='\u{1f3ff}'))
}

/// `U+203B`, or four hex digits and more alone.
fn code_point(query: &str) -> Option<char> {
    let digits = match query.get(..2) {
        Some("U+" | "u+") => &query[2..],
        _ if query.len() >= 4 => query,
        _ => return None,
    };
    if !digits.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    char::from_u32(u32::from_str_radix(digits, 16).ok()?)
}
