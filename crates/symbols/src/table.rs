//! `data/symbols.txt` (made by `tools/symbols/gen.py`), read when it is first asked for.

use std::ops::Range;
use std::sync::LazyLock;

use crate::haystack::{Haystack, Script, lower};
use crate::{Group, Symbol};

pub(crate) const DATA: &str = include_str!("../data/symbols.txt");

pub(crate) static TABLE: LazyLock<Table> = LazyLock::new(Table::read);

pub(crate) struct Table {
    pub symbols: Vec<Symbol>,
    /// Where each group of `Group::ALL` is in `symbols`.
    groups: Vec<Range<usize>>,
    /// The names and keywords as written, in lower case.
    pub korean: Haystack,
    /// The English ones, and the Korean ones with a Latin letter or a digit in them.
    pub latin: Haystack,
    /// The Korean ones as the keys that type them.
    pub keys: Haystack,
    /// The Korean ones as the keys of each syllable's first consonant.
    pub initials: Haystack,
}

pub(crate) struct Line {
    pub symbol: Symbol,
    pub ko_more: &'static str,
    pub en_more: &'static str,
}

impl Line {
    pub fn read(line: &'static str) -> Option<Self> {
        let mut fields = line.split('\t');
        let text = fields.next()?;
        let group = fields.next()?;
        let group = Group::ALL.iter().copied().find(|g| g.name() == group)?;
        let (ko, ko_more) = (fields.next()?, fields.next()?);
        let (en, en_more) = (fields.next()?, fields.next()?);
        if fields.next().is_some() {
            return None;
        }
        Some(Self {
            symbol: Symbol {
                text,
                ko,
                en,
                group,
            },
            ko_more,
            en_more,
        })
    }
}

/// The lines that are symbols. The keycap # starts with a # too, but no space follows it.
pub(crate) fn lines() -> impl Iterator<Item = &'static str> {
    DATA.lines().filter(|line| !line.starts_with("# "))
}

impl Table {
    fn read() -> Self {
        let mut symbols = Vec::new();
        let mut korean = Haystack::with_capacity(DATA.len() / 2);
        let mut latin = Haystack::with_capacity(DATA.len() / 2);
        let mut keys = Haystack::with_capacity(DATA.len() / 2);
        let mut initials = Haystack::with_capacity(DATA.len() / 4);
        let scripts = Script::new();
        for line in lines().filter_map(Line::read) {
            let at = symbols.len();
            let mut add_korean = |term: &str, name: bool| {
                korean.add(at, name, term, lower);
                if term.bytes().any(|b| b.is_ascii_alphanumeric()) {
                    latin.add(at, name, term, lower);
                }
                keys.add(at, name, term, |c, out| scripts.keys(c, out));
                initials.add(at, name, term, |c, out| scripts.initial(c, out));
            };
            add_korean(line.symbol.ko, true);
            for term in line.ko_more.split('|').filter(|t| !t.is_empty()) {
                add_korean(term, false);
            }
            latin.add(at, true, line.symbol.en, lower);
            for term in line.en_more.split('|').filter(|t| !t.is_empty()) {
                latin.add(at, false, term, lower);
            }
            symbols.push(line.symbol);
        }
        let mut start = 0;
        let groups = Group::ALL
            .iter()
            .map(|&group| {
                let count = symbols[start..].partition_point(|s: &Symbol| s.group == group);
                let range = start..start + count;
                start = range.end;
                range
            })
            .collect();
        Self {
            symbols,
            groups,
            korean,
            latin,
            keys,
            initials,
        }
    }

    pub fn of(&self, group: Group) -> &[Symbol] {
        &self.symbols[self.groups[group as usize].clone()]
    }
}
