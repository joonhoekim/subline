//! A change to the list of input languages, kept as what is to be done and not as the list it
//! makes: it is worked out on the list there is when it is made, and again on the file it is
//! written to.

use subline_config::{Settings, Value};
use subline_languages::{Language, MethodId, Source, Xkb};

use super::model::{List, Lost, Refusal, chosen_layout};
use crate::removed::{Removed, Taken};

pub const KEY: &str = "keyboard.languages";

/// A row by what it is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Which {
    entry: String,
    /// How many of the same are before it.
    nth: usize,
    /// Its language and method, where no other row has the language: still the same row on another
    /// layout.
    alone: Option<(&'static str, Option<MethodId>)>,
}

#[derive(Debug, Clone)]
pub enum Change {
    Add {
        language: &'static Language,
        method: Option<MethodId>,
        layout: Option<Xkb>,
    },
    Method {
        row: Which,
        method: Option<MethodId>,
    },
    /// None: the language's own.
    Layout {
        row: Which,
        layout: Option<Xkb>,
    },
    Move {
        row: Which,
        up: bool,
    },
    Remove(Which),
    PutBack(PutBack),
    /// To the automatic list.
    Automatic,
    /// From the automatic list to the same one written out.
    WriteOut,
    /// From the automatic list to what was written before it.
    Unautomatic(String),
}

/// A removal to be undone.
#[derive(Debug, Clone)]
pub struct PutBack {
    removed: Removed,
    /// The setting before the removal, and what the removal made of it.
    before: String,
    after: String,
    /// What was lost with the entry in the list.
    lost: Lost,
}

impl Change {
    /// What to write for the change on `list`; none when what it is about is gone.
    pub fn on(&self, list: &List) -> Result<Option<String>, Refusal> {
        let text = match self {
            Self::Add {
                language,
                method,
                layout,
            } => list.with(None, language.entry(*method, layout.as_ref()))?,
            Self::Method { row, method } => {
                let Some((i, source)) = source(list, row) else {
                    return Ok(None);
                };
                let layout = chosen_layout(&list.rows[i]);
                list.with(Some(i), source.language.entry(*method, layout.as_ref()))?
            }
            Self::Layout { row, layout } => {
                let Some((i, source)) = source(list, row) else {
                    return Ok(None);
                };
                let entry = source.language.entry(source.method, layout.as_ref());
                list.with(Some(i), entry)?
            }
            Self::Move { row, up } => match find(list, row) {
                Some(i) => list.moved(i, *up),
                None => return Ok(None),
            },
            Self::Remove(row) => match find(list, row).filter(|&i| list.can_go(i)) {
                Some(i) => list.without(i),
                None => return Ok(None),
            },
            Self::PutBack(back) if list.text == back.after => back.before.clone(),
            Self::PutBack(back) => {
                let text = back.removed.back_in(&list.written()).join(", ");
                list.check(text, back.lost)?
            }
            Self::Automatic => String::new(),
            Self::WriteOut if list.automatic => list.whole(),
            Self::Unautomatic(before) if list.automatic => before.clone(),
            Self::WriteOut | Self::Unautomatic(_) => return Ok(None),
        };
        Ok(Some(text))
    }

    /// The settings file `text` with the change made on the list it has.
    pub fn in_file(
        &self,
        text: &str,
        read: impl Fn(&Settings) -> List,
        refused: impl Fn(Refusal) -> String,
    ) -> Result<String, String> {
        match self.on(&read(&Settings::parse(text).0)) {
            Ok(Some(list)) => {
                let value = (!list.is_empty()).then(|| Value::Text(subline_config::intern(&list)));
                subline_config::edit(text, KEY, value)
            }
            Ok(None) => Ok(text.to_owned()),
            Err(why) => Err(refused(why)),
        }
    }
}

pub fn which(list: &List, i: usize) -> Which {
    let entry = list.entry(i);
    Which {
        entry: entry.to_owned(),
        nth: (0..i).filter(|&j| list.entry(j) == entry).count(),
        alone: alone(list, i),
    }
}

fn alone(list: &List, i: usize) -> Option<(&'static str, Option<MethodId>)> {
    let source = list.rows[i].source()?;
    let same = |s: &&Source| s.language.code == source.language.code;
    let rows = list.rows.iter().filter_map(|r| r.source()).filter(same);
    (rows.count() == 1).then_some((source.language.code.as_str(), source.method))
}

fn find(list: &List, row: &Which) -> Option<usize> {
    let all = 0..list.rows.len();
    all.clone()
        .filter(|&i| list.entry(i) == row.entry)
        .nth(row.nth)
        .or_else(|| {
            all.clone()
                .find(|&i| row.alone.is_some() && alone(list, i) == row.alone)
        })
}

fn source<'a>(list: &'a List, row: &Which) -> Option<(usize, &'a Source)> {
    let i = find(list, row)?;
    Some((i, list.rows[i].source()?))
}

/// Takes row `i` out: the change that does, and the one that undoes it.
pub fn remove(list: &List, i: usize, taken: &mut Taken) -> (Change, Change) {
    let back = PutBack {
        removed: taken.take(list.entries(), i),
        before: list.text.clone(),
        after: list.without(i),
        lost: list.lost(),
    };
    (Change::Remove(which(list, i)), Change::PutBack(back))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::languages::model::{Engines, Offer};
    use subline_languages::{Env, language};

    fn list(text: &str) -> List {
        let env = Env {
            language: None,
            locale: Some("ko_KR.UTF-8".to_owned()),
            zone: Some("Asia/Seoul".to_owned()),
            layouts: Vec::new(),
            exists: |_| true,
        };
        List::read(text, env)
    }

    fn row(text: &str, entry: &str) -> Which {
        let list = list(text);
        let i = list.entries().iter().position(|e| e == entry).unwrap();
        which(&list, i)
    }

    fn add(code: &str) -> Change {
        Change::Add {
            language: language(code).unwrap(),
            method: language(code).unwrap().method,
            layout: None,
        }
    }

    fn on_de(row: Which) -> Change {
        Change::Layout {
            row,
            layout: Some(Xkb::new("de", "")),
        }
    }

    fn made(change: &Change, text: &str) -> String {
        change.on(&list(text)).unwrap().unwrap()
    }

    /// The list without `entry`, and what undoes that.
    fn removed(text: &str, entry: &str, taken: &mut Taken) -> (String, Change) {
        let list = list(text);
        let i = list.entries().iter().position(|e| e == entry).unwrap();
        let (remove, undo) = remove(&list, i, taken);
        (remove.on(&list).unwrap().unwrap(), undo)
    }

    #[test]
    fn a_language_is_added_to_the_list_there_is_when_it_is_picked() {
        let german = language("de").unwrap();
        let offer = list("en, ko").offer(german, &Engines::Asking);
        assert_eq!(offer, Offer::Add { method: None });
        assert_eq!(made(&add("de"), "en, ko, ru"), "en, ko, ru, de");
        assert_eq!(add("de").on(&list("en, de")), Err(Refusal::Twice));
        assert_eq!(
            add("ar").on(&list("en, ru, el, he")),
            Err(Refusal::TooMany),
            "though there was room when the dialog opened"
        );
    }

    #[test]
    fn a_layout_goes_to_the_row_it_was_picked_for() {
        let change = on_de(row("en, ko", "ko"));
        assert_eq!(made(&change, "en, ko, ru"), "en, ko@de, ru");
        assert_eq!(made(&change, "ru, ja, ko, en"), "ru, ja, ko@de, en");
        assert_eq!(change.on(&list("en, ru")), Ok(None), "the row is gone");
        assert_eq!(change.on(&list("en, ko:none")), Ok(None), "another method");
        assert_eq!(
            change.on(&list("en, ko, ko@de")),
            Err(Refusal::Twice),
            "refused since"
        );
        assert_eq!(made(&change, "en, ko@fr"), "en, ko@de", "still the one");
        let one_of_two = on_de(row("en, vi, vi:vni", "vi"));
        assert_eq!(one_of_two.on(&list("en, vi:vni")), Ok(None));
    }

    #[test]
    fn two_removals_are_undone_in_any_order() {
        let whole = "en, ja, ru, ko";
        for [first, second] in [["ja", "ru"], ["ru", "ja"]] {
            let mut taken = Taken::default();
            let (text, undo_first) = removed(whole, first, &mut taken);
            let (text, undo_second) = removed(&text, second, &mut taken);
            assert_eq!(text, "en, ko");
            let one_back = made(&undo_first, &text);
            assert_eq!(one_back, format!("en, {first}, ko"));
            assert_eq!(made(&undo_second, &one_back), whole);
            let other_back = made(&undo_second, &text);
            assert_eq!(other_back, format!("en, {second}, ko"));
            assert_eq!(made(&undo_first, &other_back), whole);
        }
    }

    #[test]
    fn an_undo_keeps_what_changed_since() {
        let (_, undo) = removed("en, ja, ko", "ja", &mut Taken::default());
        assert_eq!(made(&undo, "en, ko, ru"), "en, ja, ko, ru");
        assert_eq!(undo.on(&list("en, ko, ja")), Err(Refusal::Twice));
        let (_, undo) = removed("en, ru, el, he", "ru", &mut Taken::default());
        assert_eq!(undo.on(&list("en, el, he, ar")), Err(Refusal::TooMany));
        let (_, undo) = removed("de, ko", "de", &mut Taken::default());
        assert_eq!(made(&undo, "ko, ja"), "de, ko, ja", "no English written");
    }

    #[test]
    fn an_undo_at_once_brings_back_what_was_written() {
        for (text, entry) in [("", "ko"), ("ko, ko, en", "ko"), ("en,ru,el,he,ar", "ru")] {
            let (after, undo) = removed(text, entry, &mut Taken::default());
            assert_eq!(made(&undo, &after), text);
        }
    }

    #[test]
    fn the_list_before_the_automatic_one_comes_back_only_over_it() {
        let undo = Change::Unautomatic("en, ru".to_owned());
        assert_eq!(made(&undo, ""), "en, ru");
        assert_eq!(undo.on(&list("ko, en, de")), Ok(None));
        assert_eq!(made(&Change::WriteOut, ""), "ko, en");
        assert_eq!(Change::WriteOut.on(&list("de")), Ok(None));
    }

    #[test]
    fn a_change_is_made_again_on_the_file_as_it_is() {
        let written = |change: &Change, text: &str| {
            let read = |settings: &Settings| list(settings.text(KEY));
            change.in_file(text, read, |why| format!("{why:?}"))
        };
        let file = |languages: &str| {
            format!("version = 1\n# mine\n[keyboard]\nlanguages = \"{languages}\"\n")
        };
        assert_eq!(
            written(&add("de"), &file("en, ko, ru")),
            Ok(file("en, ko, ru, de"))
        );
        let gone = Change::Remove(row("en, ko", "ko"));
        assert_eq!(written(&gone, &file("en, ru")), Ok(file("en, ru")));
        assert_eq!(
            written(&add("de"), &file("en, de")),
            Err("Twice".to_owned())
        );
    }
}
