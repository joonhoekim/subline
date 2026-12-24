//! Methods that are a table (`data/methods`): the longest key that a row has becomes its text. A
//! word is made again from all its keys at each key, so taking a letter back is dropping keys.
//!
//! - `reads`: "text", what the layout types, or "position", what a US layout would there.
//! - `base`: a table whose rows this one adds to.
//! - `[rules]`: key = text.
//! - `[after."x"]`: rows for where the text so far ends in x, which their text replaces.
//! - `ending`: text dropped at a word's end and before a row of `[closing]`.
//! - `[last]`: rows for the word's last key, unless it follows an `[after]` text.

use std::{
    collections::{BTreeMap, HashMap, HashSet},
    sync::OnceLock,
};

use serde::Deserialize;

use crate::{Key, Method, Step, language::Reads};

struct BuiltIn {
    id: &'static str,
    text: &'static str,
    /// Read when it is first asked for.
    table: OnceLock<Table>,
}

macro_rules! tables {
    ($($id:literal),* $(,)?) => {
        static FILES: [BuiltIn; [$($id),*].len()] = [$(BuiltIn {
            id: $id,
            text: include_str!(concat!("../data/methods/", $id, ".toml")),
            table: OnceLock::new(),
        }),*];
    };
}

tables![
    "am-sera",
    "as-phonetic",
    "bn-phonetic",
    "gu-phonetic",
    "hi-phonetic",
    "kn-phonetic",
    "ml-mozhi",
    "mr-phonetic",
    "or-phonetic",
    "pa-phonetic",
    "ta-phonetic",
    "ta-tamil99",
    "te-phonetic",
    "ti-sera",
];

/// Past so many keys the part of the word that no further key can change is committed.
const LONG: usize = 48;

type Rows = HashMap<String, String>;

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct File {
    base: Option<String>,
    reads: Option<Reads>,
    #[serde(default)]
    ending: String,
    #[serde(default)]
    rules: Rows,
    #[serde(default)]
    closing: Rows,
    #[serde(default)]
    last: Rows,
    #[serde(default)]
    after: BTreeMap<String, Rows>,
}

pub(crate) struct Table {
    pub(crate) reads: Reads,
    ending: String,
    rules: Rows,
    closing: Rows,
    last: Rows,
    after: BTreeMap<String, Rows>,
    /// Characters in the longest key.
    longest: usize,
    /// Every key and every beginning of one.
    begun: HashSet<String>,
}

fn built_in(id: &str) -> Option<&'static BuiltIn> {
    FILES.iter().find(|f| f.id == id)
}

/// The id as it is in the list, which outlives any text it was read from.
pub(crate) fn id(id: &str) -> Option<&'static str> {
    built_in(id).map(|f| f.id)
}

pub(crate) fn table(id: &str) -> Option<&'static Table> {
    let file = built_in(id)?;
    Some(file.table.get_or_init(|| Table::new(read(file.text))))
}

/// A file with its base's rows. The files are built in, and a test reads each one.
fn read(text: &str) -> File {
    let mut file: File = toml::from_str(text).expect("a built-in table");
    let Some(base) = file.base.take() else {
        return file;
    };
    let mut whole = read(built_in(&base).expect("a built-in base").text);
    whole.rules.extend(file.rules);
    whole.closing.extend(file.closing);
    whole.last.extend(file.last);
    for (context, rows) in file.after {
        whole.after.entry(context).or_default().extend(rows);
    }
    whole
}

/// What a run over a word's keys made, and how much of it no further key can change.
struct Made {
    text: String,
    settled: Option<Settled>,
}

#[derive(Clone, Copy)]
struct Settled {
    keys: usize,
    /// Bytes of the text.
    text: usize,
}

impl Table {
    fn new(file: File) -> Self {
        let mut begun = HashSet::new();
        let mut longest = 0;
        let sections = [&file.rules, &file.closing, &file.last];
        for key in sections
            .into_iter()
            .chain(file.after.values())
            .flat_map(|rows| rows.keys())
        {
            longest = longest.max(key.chars().count());
            begun.extend(
                key.char_indices()
                    .map(|(i, c)| key[..i + c.len_utf8()].to_owned()),
            );
        }
        Self {
            reads: file.reads.unwrap_or(Reads::Text),
            ending: file.ending,
            rules: file.rules,
            closing: file.closing,
            last: file.last,
            after: file.after,
            longest,
            begun,
        }
    }

    /// Whether `c` goes on with the word: some row's key begins so.
    fn takes(&self, keys: &[char], c: char) -> bool {
        let from = keys.len().saturating_sub(self.longest);
        (from..=keys.len()).any(|i| {
            let tail: String = keys[i..].iter().chain([&c]).collect();
            self.begun.contains(&tail)
        })
    }

    fn follows(&self, text: &str) -> bool {
        self.after.keys().any(|context| text.ends_with(context))
    }

    /// Whether what comes after `text` could still change its end.
    fn open(&self, text: &str) -> bool {
        self.after
            .keys()
            .chain((!self.ending.is_empty()).then_some(&self.ending))
            .any(|context| {
                context
                    .char_indices()
                    .any(|(i, c)| text.ends_with(&context[..i + c.len_utf8()]))
            })
    }

    fn close(&self, text: &mut String) {
        if !self.ending.is_empty() && text.ends_with(&self.ending) {
            text.truncate(text.len() - self.ending.len());
        }
    }

    /// Puts the text of `key` at the end of `text`, if a row has it here.
    fn put(&self, text: &mut String, key: &str) -> bool {
        for (context, rows) in &self.after {
            if let (true, Some(made)) = (text.ends_with(context.as_str()), rows.get(key)) {
                text.truncate(text.len() - context.len());
                text.push_str(made);
                return true;
            }
        }
        if let Some(made) = self.rules.get(key) {
            text.push_str(made);
        } else if let Some(made) = self.closing.get(key) {
            self.close(text);
            text.push_str(made);
        } else {
            return false;
        }
        true
    }

    fn make(&self, keys: &[char], ended: bool) -> Made {
        let mut text = String::new();
        let mut settled = None;
        let mut i = 0;
        while i < keys.len() {
            if i > 0 && i + self.longest <= keys.len() && !self.open(&text) {
                settled = Some(Settled {
                    keys: i,
                    text: text.len(),
                });
            }
            let rest = &keys[i..];
            if let (true, Some(made)) = (ended, self.last.get(&rest.iter().collect::<String>()))
                && !self.follows(&text)
            {
                text.push_str(made);
                break;
            }
            let row = (1..=self.longest.min(rest.len())).rev().find(|&n| {
                let key: String = rest[..n].iter().collect();
                self.put(&mut text, &key)
            });
            if row.is_none() {
                self.close(&mut text);
                text.push(rest[0]);
            }
            i += row.unwrap_or(1);
        }
        if ended {
            self.close(&mut text);
        }
        Made { text, settled }
    }
}

pub(crate) struct Word {
    table: &'static Table,
    keys: Vec<char>,
    preedit: String,
}

impl Word {
    pub(crate) fn new(table: &'static Table) -> Self {
        Self {
            table,
            keys: Vec::new(),
            preedit: String::new(),
        }
    }

    fn taken(&self, commit: String) -> Step {
        Step {
            taken: true,
            commit,
            preedit: self.preedit.clone(),
        }
    }
}

impl Method for Word {
    fn key(&mut self, key: Key) -> Step {
        let c = match self.table.reads {
            Reads::Text => key.text,
            Reads::Position => key.us,
        };
        let Some(c) = c.filter(|c| self.table.takes(&self.keys, *c)) else {
            return Step {
                commit: self.flush(),
                ..Step::default()
            };
        };
        self.keys.push(c);
        let mut made = self.table.make(&self.keys, false);
        let mut commit = String::new();
        if self.keys.len() > LONG {
            match made.settled {
                Some(settled) => {
                    commit = made.text.drain(..settled.text).collect();
                    self.keys.drain(..settled.keys);
                }
                None if self.keys.len() > 2 * LONG => {
                    commit = self.flush();
                    made.text.clear();
                }
                None => {}
            }
        }
        self.preedit = made.text;
        self.taken(commit)
    }

    fn backspace(&mut self) -> Step {
        if self.keys.is_empty() {
            return Step::default();
        }
        let before = self.preedit.chars().count();
        while self.keys.pop().is_some() {
            self.preedit = self.table.make(&self.keys, false).text;
            if self.preedit.chars().count() < before {
                break;
            }
        }
        self.taken(String::new())
    }

    fn flush(&mut self) -> String {
        let text = self.table.make(&self.keys, true).text;
        self.keys.clear();
        self.preedit.clear();
        text
    }

    fn preedit(&self) -> &str {
        &self.preedit
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{MethodId, languages};

    #[test]
    fn every_file_is_built_in_says_its_licence_and_is_some_languages() {
        let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/data/methods");
        let mut on_disk: Vec<String> = std::fs::read_dir(dir)
            .unwrap()
            .map(|f| {
                f.unwrap()
                    .path()
                    .file_stem()
                    .unwrap()
                    .to_str()
                    .unwrap()
                    .to_owned()
            })
            .collect();
        on_disk.sort();
        let ids: Vec<&str> = FILES.iter().map(|f| f.id).collect();
        assert_eq!(on_disk, ids);
        for file in &FILES {
            let head: String = file
                .text
                .lines()
                .take_while(|l| l.starts_with('#'))
                .collect();
            assert!(
                head.contains("LGPL-2.1-or-later"),
                "{}: no licence",
                file.id
            );
            assert!(!Table::new(read(file.text)).rules.is_empty(), "{}", file.id);
            assert!(
                languages()
                    .iter()
                    .any(|l| l.methods.contains(&MethodId::Table(file.id))),
                "{}: no language has it",
                file.id
            );
        }
    }

    /// Typing past the limit gives what the whole word would.
    #[test]
    fn a_long_word_comes_out_the_same() {
        for (id, word) in [
            ("hi-phonetic", "bhaaratIya"),
            ("am-sera", "selam"),
            ("ta-tamil99", "jkh"),
        ] {
            let keys = word.repeat(40);
            let table = table(id).unwrap();
            let whole = table.make(&keys.chars().collect::<Vec<_>>(), true).text;
            let mut word = Word::new(table);
            let mut typed = String::new();
            for c in keys.chars() {
                let step = word.key(Key {
                    us: Some(c),
                    text: Some(c),
                });
                assert!(
                    step.taken && word.keys.len() <= LONG + table.longest,
                    "{id}"
                );
                typed += &step.commit;
            }
            typed += &word.flush();
            assert_eq!(typed, whole, "{id}");
        }
    }
}
