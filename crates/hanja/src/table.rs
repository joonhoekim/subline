//! Sorted text tables, searched in place: a line is a key, then its entries, tab separated. The
//! `#` lines of the header sort before every key.

use std::cmp::Ordering;

pub const CHARACTERS: &str = include_str!("../data/characters.txt");
pub const WORDS: &str = include_str!("../data/words.txt");
pub const SYMBOLS: &str = include_str!("../data/symbols.txt");

#[derive(Debug, Clone, Copy)]
pub struct Line {
    pub key: &'static str,
    entries: &'static str,
}

impl Line {
    fn new(text: &'static str) -> Self {
        let (key, entries) = text.split_once('\t').unwrap_or((text, ""));
        Self { key, entries }
    }

    pub fn entries(self) -> impl Iterator<Item = &'static str> {
        self.entries.split('\t').filter(|entry| !entry.is_empty())
    }

    /// The entries of a character table: each character and its meaning, empty if it has none.
    pub fn characters(self) -> impl Iterator<Item = (&'static str, &'static str)> {
        self.entries().map(|entry| {
            let end = entry.chars().next().map_or(0, char::len_utf8);
            entry.split_at(end)
        })
    }
}

pub fn lines(table: &'static str) -> impl Iterator<Item = Line> {
    table
        .lines()
        .filter(|line| !line.starts_with('#'))
        .map(Line::new)
}

pub fn find(table: &'static str, key: &str) -> Option<Line> {
    let bytes = table.as_bytes();
    let (mut low, mut high) = (0, bytes.len());
    while low < high {
        let middle = low + (high - low) / 2;
        let start = bytes[low..middle]
            .iter()
            .rposition(|&b| b == b'\n')
            .map_or(low, |at| low + at + 1);
        let end = bytes[middle..high]
            .iter()
            .position(|&b| b == b'\n')
            .map_or(high, |at| middle + at);
        let line = Line::new(&table[start..end]);
        match line.key.cmp(key) {
            Ordering::Less => low = end + 1,
            Ordering::Greater => high = start,
            Ordering::Equal => return Some(line),
        }
    }
    None
}
