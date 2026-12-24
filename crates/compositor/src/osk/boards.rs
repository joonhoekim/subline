//! The boards of an input language, and which of them was chosen (`keyboard.boards`):
//! `ja=ja, zh-Hant:cangjie=cangjie`, a language of the list and the name of its board.

use std::sync::Arc;

use subline_config::{Value, intern};
use subline_i18n::tr;
use subline_osk_layout::Letters;

use crate::state::Subline;

const KEY: &str = "keyboard.boards";

pub struct Boards {
    /// By name, the one it has by itself first; none for a language without a file.
    pub all: Vec<(String, Arc<Letters>)>,
    /// One of `all`.
    pub chosen: usize,
    /// Where `all` is empty: made from its layout, with what its method makes of the keys.
    pub made: Arc<Letters>,
    /// Its layout's own letters, for where nothing composes.
    pub plain: Arc<Letters>,
}

impl Boards {
    pub fn letters(&self) -> &Arc<Letters> {
        self.all.get(self.chosen).map_or(&self.made, |(_, l)| l)
    }
}

/// The pairs of `text`, and what in it is none.
fn pairs(text: &str) -> (Vec<(&str, &str)>, Vec<&str>) {
    let (mut pairs, mut others) = (Vec::new(), Vec::new());
    for item in text.split(',').map(str::trim).filter(|i| !i.is_empty()) {
        match item.split_once('=').map(|(l, b)| (l.trim(), b.trim())) {
            Some((language, board)) if !language.is_empty() && !board.is_empty() => {
                pairs.push((language, board));
            }
            Some(_) | None => others.push(item),
        }
    }
    (pairs, others)
}

/// `text` with `board` for `language`, or with nothing for it. `is_it`: whether a name is that
/// language's.
fn with(text: &str, language: &str, is_it: impl Fn(&str) -> bool, board: Option<&str>) -> String {
    let (pairs, _) = pairs(text);
    let others = pairs.into_iter().filter(|(l, _)| !is_it(l));
    let items = others.chain(board.map(|b| (language, b)));
    let items: Vec<String> = items.map(|(l, b)| format!("{l}={b}")).collect();
    items.join(", ")
}

impl Subline {
    /// The boards chosen as the settings say, where they changed.
    pub fn osk_boards_follow(&mut self) {
        let text = self.settings.text(KEY);
        if self.osk.boards_text == text {
            return;
        }
        self.osk.boards_text = text;
        for item in pairs(text).1 {
            tracing::warn!("settings: {KEY}: {item:?} is not language=board");
        }
        self.osk_boards_choose();
        self.osk_board_settle();
    }

    /// Finds each language's chosen board among those it has.
    pub fn osk_boards_choose(&mut self) {
        let (pairs, _) = pairs(self.osk.boards_text);
        let sources = self.languages.sources();
        for (source, boards) in sources.iter().zip(&mut self.osk.boards) {
            let wanted = pairs.iter().rev().find(|(l, _)| {
                subline_languages::find(sources, l).is_some_and(|s| s.id == source.id)
            });
            let found = wanted.map(|(_, name)| boards.all.iter().position(|(n, _)| n == name));
            if let (Some((language, name)), Some(None)) = (wanted, found) {
                tracing::warn!("settings: {KEY}: {language} has no board {name:?}");
            }
            boards.chosen = found.flatten().unwrap_or(0);
        }
    }

    /// The other boards of the language now, by their place among all.
    pub fn osk_boards_other(&self) -> Vec<usize> {
        let boards = &self.osk.boards[self.languages.at()];
        (0..boards.all.len())
            .filter(|i| *i != boards.chosen)
            .collect()
    }

    pub fn osk_board_name(&self, i: usize) -> &str {
        &self.osk.boards[self.languages.at()].all[i].0
    }

    /// A board as the menu calls it.
    pub fn osk_board_title(&self, i: usize) -> String {
        let (name, letters) = &self.osk.boards[self.languages.at()].all[i];
        if letters.is_flick() {
            return tr!("osk-menu-flick");
        }
        letters.first_letters().unwrap_or_else(|| name.clone())
    }

    /// Board `i` of the language now from here on; the one it has by itself is not written down.
    pub fn osk_board_go(&mut self, i: usize) {
        let language = self.languages.now().id.clone();
        let name = (i > 0).then(|| self.osk_board_name(i).to_owned());
        let sources = self.languages.sources();
        let is_it =
            |name: &str| subline_languages::find(sources, name).is_some_and(|s| s.id == language);
        let text = with(self.settings.text(KEY), &language, is_it, name.as_deref());
        self.settings_set(&[(KEY, Value::Text(intern(&text)))]);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_board_is_chosen_for_its_language_alone() {
        let ja = |name: &str| name == "ja" || name == "ja@us";
        assert_eq!(with("", "ja", ja, Some("ja")), "ja=ja");
        let two = with("ja@us=ja", "en@us(dvorak)", |_| false, Some("mine"));
        assert_eq!(two, "ja@us=ja, en@us(dvorak)=mine");
        assert_eq!(with(&two, "ja", ja, None), "en@us(dvorak)=mine");
        assert_eq!(
            pairs(" ja = ja,x, =y,"),
            (vec![("ja", "ja")], vec!["x", "=y"])
        );
    }
}
