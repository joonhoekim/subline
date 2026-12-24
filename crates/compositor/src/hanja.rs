//! Hanja for the Hangul before the text cursor, the longest word first, and the special
//! characters a lone consonant stands for (ㅁ: ※ ☆ ★): a list by the cursor, chosen from with the
//! keys, a finger or the mouse. The app keeps the keyboard focus all along, and what it was
//! typed is replaced through its text input, or with ⌫ where the app does not say what is there.

use std::time::Duration;

use smithay::{
    backend::input::KeyState,
    input::keyboard::{Keysym, ModifiersState},
    reexports::calloop::timer::{TimeoutAction, Timer},
};
use subline_hanja::Candidate;
use subline_ime::Item;
use subline_ipc::{HanjaRow, HanjaState};
use subline_osk_layout::code;

use crate::{
    candidates::{Look, Provider},
    input::TextOwner,
    state::Subline,
    text::{Face, Han},
};

/// The syllables of a word kept or read: the longest there are Hanja for.
const LONGEST: usize = 12;

/// The numbered: rows of Hanja, or the characters across.
const NUMBERED: usize = 9;
const SYMBOL_ROWS: usize = 6;

/// Hanja conversion: the Hangul typed last. The open list is in `Candidates`.
#[derive(Default)]
pub struct Hanja {
    /// The syllables typed one after another into the app up to its cursor, for one that does not
    /// tell its text. Forgotten at any other key, click or move of the focus.
    word: String,
    /// Chosen, and typed once the app has done the ⌫ sent before it.
    waiting: Option<Waiting>,
}

struct Waiting {
    text: String,
    /// The text input it is for (`TextInputs::epoch`).
    epoch: u64,
}

/// GTK handles text input as it comes and keys after it: text sent right behind ⌫ would be what
/// they delete.
const AFTER_BACKSPACE: Duration = Duration::from_millis(50);

/// What an open list is of, and what choosing from it replaces.
pub struct Found {
    items: Items,
    before: Before,
}

enum Items {
    Words(Vec<Candidate>),
    Symbols(&'static [char]),
}

impl Items {
    fn look(&self) -> Look {
        match self {
            Self::Words(_) => Look {
                cols: 1,
                numbered: true,
                face: Face::Han(Han::Korean),
                notes: Face::Shell,
            },
            Self::Symbols(_) => Look {
                cols: NUMBERED,
                numbered: true,
                face: Face::Shell,
                notes: Face::Shell,
            },
        }
    }

    fn rows(&self) -> usize {
        match self {
            Self::Words(_) => NUMBERED,
            Self::Symbols(_) => SYMBOL_ROWS,
        }
    }

    fn candidates(&self) -> Vec<Item> {
        let item = |(index, (text, note))| Item {
            id: index as i32,
            text,
            note,
            label: String::new(),
        };
        match self {
            Self::Words(words) => {
                let words = words.iter().map(|w| (w.hanja.to_owned(), about(w)));
                words.enumerate().map(item).collect()
            }
            Self::Symbols(symbols) => {
                let symbols = symbols.iter().map(|c| (c.to_string(), String::new()));
                symbols.enumerate().map(item).collect()
            }
        }
    }
}

/// What a row says of a word: the meaning and reading of its character, or of each of them.
fn about(word: &Candidate) -> String {
    let one = word.hanja.chars().count() == 1;
    let each = word.hanja.chars().zip(word.hangul.chars());
    let told = each.map(
        |(hanja, reading)| match subline_hanja::meaning(hanja, reading) {
            None => reading.to_string(),
            Some(meaning) if one => meaning.to_owned(),
            // The first of several is enough to tell it by.
            Some(meaning) => meaning
                .split(',')
                .next()
                .unwrap_or(meaning)
                .trim()
                .to_owned(),
        },
    );
    told.collect::<Vec<_>>().join(" · ")
}

/// The syllables in the app before the one being composed, and how they are taken back.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Before {
    /// The app told them: it deletes them itself (delete_surrounding_text).
    Told(String),
    /// Only typed there, as into a terminal or Chrome, which do not do that: with ⌫.
    Typed(String),
}

impl Before {
    /// `told` is the app's text up to its cursor. It may lag behind what was typed: it counts only
    /// if it ends with that.
    fn of(typed: &str, told: Option<&str>) -> Self {
        let told = told.map(last_word).filter(|told| told.ends_with(typed));
        match told {
            Some(told) => Self::Told(told.to_owned()),
            None => Self::Typed(typed.to_owned()),
        }
    }

    fn text(&self) -> &str {
        match self {
            Self::Told(text) | Self::Typed(text) => text,
        }
    }
}

fn is_syllable(c: char) -> bool {
    ('가'..='힣').contains(&c)
}

/// The syllables `text` ends with, `LONGEST` at most.
fn last_word(text: &str) -> &str {
    let start = text
        .char_indices()
        .rev()
        .take(LONGEST)
        .take_while(|(_, c)| is_syllable(*c))
        .last();
    start.map_or("", |(at, _)| &text[at..])
}

/// What a key does to the open list.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HanjaKey {
    /// Nothing: it goes on as if there were no list, which is closed unless it is a modifier.
    Pass,
    Taken,
    /// Types this one, once the key has been handled.
    Pick(usize),
}

impl Subline {
    /// Text went into the app by the built-in composition.
    pub fn hanja_typed(&mut self, commit: &str) {
        self.hanja_finish();
        self.hanja_close();
        if commit.is_empty() {
            return;
        }
        if self.text_input_secret() {
            self.hanja.word.clear();
            return;
        }
        let word = &mut self.hanja.word;
        word.push_str(commit);
        *word = last_word(word).to_owned();
    }

    /// The cursor may be elsewhere: what was typed is no longer before it.
    pub fn hanja_forget(&mut self) {
        self.hanja_finish();
        self.hanja.word.clear();
        self.hanja_close();
    }

    /// The Hanja waiting for ⌫ to be done goes to the app now, unless its place is gone.
    fn hanja_finish(&mut self) {
        let waiting = self.hanja.waiting.take();
        if let Some(waiting) = waiting.filter(|w| w.epoch == self.text_inputs.epoch()) {
            self.text_inputs.send(&waiting.text, "");
        }
    }

    fn hanja_close(&mut self) {
        if self.candidates.hanja_close().is_some() {
            self.request_redraw();
        }
    }

    /// The Hanja key: opens the list for what is before the cursor, or closes it. Whether the key
    /// is the shell's: where nothing is typed into it is the app's.
    pub fn hanja_toggle(&mut self) -> bool {
        if self.candidates.hanja().is_some() {
            self.hanja_close();
            return true;
        }
        if self.lock.locked() || self.field.is_some() {
            return true;
        }
        if self.text_owner() != TextOwner::Builtin || !self.typing() {
            return false;
        }
        self.hanja_finish();
        if let Some(found) = self.hanja_found() {
            let Found { items, .. } = &found;
            let (look, rows, list) = (items.look(), items.rows(), items.candidates());
            self.candidates
                .open(Provider::Hanja(found), look, list, rows);
            self.request_redraw();
        }
        true
    }

    /// Whether the list would have something in it.
    pub fn hanja_ready(&self) -> bool {
        self.text_owner() == TextOwner::Builtin && self.typing() && self.hanja_found().is_some()
    }

    fn hanja_found(&self) -> Option<Found> {
        if self.text_input_secret() {
            return None;
        }
        let composing = self.languages.composed();
        if let Some(jamo) = composing.chars().next().filter(|c| !is_syllable(*c)) {
            let symbols = subline_hanja::symbols(jamo);
            let before = Before::Typed(String::new());
            return (!symbols.is_empty()).then_some(Found {
                items: Items::Symbols(symbols),
                before,
            });
        }
        let before = Before::of(&self.hanja.word, self.text_inputs.text_before());
        let words = subline_hanja::before(&format!("{}{composing}", before.text()));
        (!words.is_empty()).then_some(Found {
            items: Items::Words(words),
            before,
        })
    }

    /// A pressed key while the list is open.
    pub fn hanja_key(&mut self, evdev: u32, mods: &ModifiersState, sym: Keysym) -> HanjaKey {
        let Some((at, count)) = self.candidates.hanja() else {
            return HanjaKey::Pass;
        };
        if crate::osk::is_modifier(evdev, sym) {
            return HanjaKey::Pass;
        }
        if mods.ctrl || mods.alt || mods.logo || mods.shift {
            self.hanja_close();
            return HanjaKey::Pass;
        }
        let Some(shape) = self.candidates_shape() else {
            self.hanja_close();
            return HanjaKey::Pass;
        };
        let last = count - 1;
        // By where the key is, as the letters are: a layout may have other characters there.
        let digit = match evdev {
            2..=10 => Some(evdev as usize - 2),
            _ => sym
                .raw()
                .checked_sub(Keysym::KP_1.raw())
                .map(|n| n as usize),
        };
        if let Some(nth) = digit.filter(|n| *n < 9) {
            return match shape.nth(at, nth).filter(|i| *i <= last) {
                Some(i) => HanjaKey::Pick(i),
                None => HanjaKey::Taken,
            };
        }
        let chosen = match sym {
            Keysym::Return | Keysym::KP_Enter => return HanjaKey::Pick(at),
            Keysym::Escape => {
                self.hanja_close();
                return HanjaKey::Taken;
            }
            Keysym::Up => at.checked_sub(shape.cols).unwrap_or(at),
            Keysym::Down if at + shape.cols <= last => at + shape.cols,
            Keysym::Down => at,
            Keysym::Left if shape.cols > 1 => at.saturating_sub(1),
            Keysym::Right if shape.cols > 1 => (at + 1).min(last),
            Keysym::Left | Keysym::Page_Up => shape.page_by(at, -1, last),
            Keysym::Right | Keysym::Page_Down => shape.page_by(at, 1, last),
            Keysym::Hangul_Hanja => {
                self.hanja_close();
                return HanjaKey::Taken;
            }
            _ => {
                self.hanja_close();
                return HanjaKey::Pass;
            }
        };
        self.candidates.choose(chosen);
        self.request_redraw();
        HanjaKey::Taken
    }

    /// Types candidate `index` in the place of its Hangul.
    pub fn hanja_pick(&mut self, index: usize) {
        let Some(Found { items, before }) = self.candidates.hanja_close() else {
            return;
        };
        self.request_redraw();
        let composing = !self.languages.composed().is_empty();
        let (text, taken) = match items {
            Items::Words(words) => match words.get(index) {
                Some(c) => (c.hanja.to_owned(), c.hangul.chars().count()),
                None => return,
            },
            Items::Symbols(symbols) => match symbols.get(index) {
                Some(c) => (c.to_string(), 1),
                None => return,
            },
        };
        // The syllable composed is in no text yet: it goes with its preedit.
        self.languages.drop_composed();
        let taken = taken - usize::from(composing);
        self.hanja.word.clear();
        match before {
            _ if taken == 0 => self.text_inputs.send(&text, ""),
            Before::Told(told) => {
                let bytes: usize = told.chars().rev().take(taken).map(char::len_utf8).sum();
                let delete = Some((bytes as u32, 0));
                self.text_inputs.deliver(delete, &text, "", (0, 0));
            }
            Before::Typed(_) => {
                if composing {
                    self.text_inputs.send("", "");
                }
                for _ in 0..taken {
                    self.osk_send(code::BACKSPACE, KeyState::Pressed);
                    self.osk_send(code::BACKSPACE, KeyState::Released);
                }
                let epoch = self.text_inputs.epoch();
                self.hanja.waiting = Some(Waiting { text, epoch });
                let timer = Timer::from_duration(AFTER_BACKSPACE);
                let _ = self.loop_handle.insert_source(timer, |_, _, state| {
                    state.hanja_finish();
                    state.flush_clients();
                    TimeoutAction::Drop
                });
            }
        }
    }

    /// The open list, for IPC.
    pub fn hanja_state(&self) -> Option<HanjaState> {
        self.candidates.hanja()?;
        let shown = self.candidates_shown()?;
        let rows = shown.rows.into_iter().map(|row| HanjaRow {
            text: row.text,
            about: row.note,
            chosen: row.focused,
            rect: row.rect,
        });
        Some(HanjaState {
            page: shown.page,
            pages: shown.pages,
            rows: rows.collect(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_word_is_the_syllables_at_the_end() {
        assert_eq!(last_word("나는 대한"), "대한");
        assert_eq!(last_word("abc대한민국"), "대한민국");
        assert_eq!(last_word("대한 "), "");
        assert_eq!(last_word("대ㅎ"), "");
        assert_eq!(last_word(&"가".repeat(20)).chars().count(), LONGEST);
    }

    #[test]
    fn the_apps_text_counts_only_if_it_has_what_was_typed() {
        let told = |s: &str| Before::Told(s.to_owned());
        let typed = |s: &str| Before::Typed(s.to_owned());
        assert_eq!(Before::of("민국", Some("나는 대한민국")), told("대한민국"));
        assert_eq!(Before::of("", Some("대한")), told("대한"));
        assert_eq!(Before::of("대한", Some("")), typed("대한"));
        assert_eq!(Before::of("대한", Some("대")), typed("대한"), "it lags");
        assert_eq!(Before::of("대한", None), typed("대한"));
    }
}
