//! An engine made up for tests, the same under every engine's name:
//!
//! - `a` to `z` gives a preedit in capitals and three candidates, which `1` to `3` pick: two for
//!   all of it, `AB1` and `AB2`, and `A*` for the first letter alone, after which the rest stays
//!   open.
//! - Space converts to the first candidate and then goes to the next; Enter inserts what is shown.
//!   A letter after Space inserts it and starts anew, in one reply. Backspace and Escape take back.
//! - What begins with `z` has forty candidates, told a page of nine at a time.
//! - `!` crashes it, `?` hangs it, and the schema `none` is refused.
//! - With `SUBLINE_IME_ASKED`, a file, it writes there that it began and every request.

use crate::converter::{Answer, Converter, Fault, told};
use crate::kana;
use crate::keys::{self, Key};
use subline_ime::{Candidates, Engine, Item, Kind, Preedit, Segment, State};

const CANDIDATES: [&str; 3] = ["1", "2", "3"];
const MANY: (usize, usize) = (40, 9);

#[derive(Debug, Default)]
pub struct Fake {
    /// Chosen already, for good.
    chosen: String,
    typed: String,
    /// The candidate Space went to.
    focus: Option<usize>,
}

impl Fake {
    /// How many candidates there are, and on a page.
    fn count(&self) -> (usize, usize) {
        match self.typed.starts_with('Z') {
            true => MANY,
            false => (CANDIDATES.len(), CANDIDATES.len()),
        }
    }

    fn candidate(&self, at: usize) -> String {
        match (at, self.typed.chars().next()) {
            (2, Some(first)) => format!("{first}*"),
            (at, _) => format!("{}{}", self.typed, at + 1),
        }
    }

    fn pick(&mut self, at: usize) -> State {
        self.chosen += &self.candidate(at);
        let taken = match (at, self.typed.chars().next()) {
            (2, Some(first)) => first.len_utf8(),
            (_, _) => self.typed.len(),
        };
        self.typed.drain(..taken);
        self.focus = None;
        let commit = if self.typed.is_empty() {
            std::mem::take(&mut self.chosen)
        } else {
            String::new()
        };
        self.state(true, commit, None)
    }

    fn state(&self, handled: bool, commit: String, asked: Option<usize>) -> State {
        let mut segments = Vec::new();
        if !self.chosen.is_empty() {
            segments.push(Segment {
                text: self.chosen.clone(),
                kind: Kind::Converted,
            });
        }
        if let Some(at) = self.focus {
            segments.push(Segment {
                text: self.candidate(at),
                kind: Kind::Active,
            });
        } else if !self.typed.is_empty() {
            segments.push(Segment {
                text: self.typed.clone(),
                kind: Kind::Plain,
            });
        }
        let mut preedit = Preedit {
            segments,
            cursor: 0,
        };
        let rest = preedit.text();
        preedit.cursor = rest.len();
        let (count, page) = self.count();
        let told = told(asked, self.focus, page);
        let candidates = (!self.typed.is_empty()).then(|| Candidates {
            items: (0..count)
                .take(told)
                .map(|at| Item {
                    id: at as i32,
                    text: self.candidate(at),
                    note: String::new(),
                    label: CANDIDATES.get(at).copied().unwrap_or_default().into(),
                })
                .collect(),
            focus: self.focus,
            page,
            more: told < count,
        });
        State {
            handled,
            commit,
            preedit,
            candidates,
            rest,
        }
    }

    fn finish(&mut self) -> String {
        let shown = self.state(true, String::new(), None).rest;
        *self = Fake::default();
        shown
    }

    fn add(&mut self, text: &str) -> State {
        let commit = if self.focus.is_some() {
            self.finish()
        } else {
            String::new()
        };
        self.typed += text;
        self.state(true, commit, None)
    }
}

impl Converter for Fake {
    fn open(&mut self, engine: &Engine, _learn: bool) -> Result<(), Fault> {
        *self = Fake::default();
        match engine {
            Engine::Rime(schema) if schema == "none" => {
                Err(Fault::Refused("there is no such schema".into()))
            }
            Engine::Mozc | Engine::Rime(_) => Ok(()),
        }
    }

    fn key(&mut self, key: Key) -> Answer {
        let typed = key.typed();
        match typed {
            Some('!') => std::process::abort(),
            Some('?') => loop {
                std::thread::park();
            },
            Some(c) if c.is_ascii_alphabetic() => {
                return Ok(self.add(&c.to_ascii_uppercase().to_string()));
            }
            Some(_) | None => {}
        }
        if self.typed.is_empty() {
            return Ok(self.state(false, String::new(), None));
        }
        Ok(match (key.sym, typed) {
            (keys::RETURN, _) => {
                let commit = self.finish();
                self.state(true, commit, None)
            }
            (keys::ESCAPE, _) => {
                *self = Fake::default();
                self.state(true, String::new(), None)
            }
            (keys::BACKSPACE, _) => {
                if self.focus.take().is_none() {
                    self.typed.pop();
                }
                if self.typed.is_empty() {
                    self.chosen.clear();
                }
                self.state(true, String::new(), None)
            }
            (_, Some(' ')) => {
                self.focus = Some(self.focus.map_or(0, |at| (at + 1) % self.count().0));
                self.state(true, String::new(), None)
            }
            (_, Some(c @ '1'..='3')) => self.pick(c as usize - '1' as usize),
            (_, Some(_)) => {
                let commit = self.finish();
                self.state(false, commit, None)
            }
            (_, None) => self.state(true, String::new(), None),
        })
    }

    fn text(&mut self, text: &str) -> Answer {
        Ok(self.add(text))
    }

    fn cycle_kana(&mut self) -> Answer {
        let next = self.typed.chars().last().and_then(kana::next);
        if let (Some(next), None) = (next, self.focus) {
            self.typed.pop();
            self.typed.push(next);
        }
        Ok(self.state(!self.typed.is_empty(), String::new(), None))
    }

    fn select(&mut self, id: i32) -> Answer {
        Ok(match usize::try_from(id) {
            Ok(at) if at < self.count().0 && !self.typed.is_empty() => self.pick(at),
            Ok(_) | Err(_) => self.state(false, String::new(), None),
        })
    }

    fn more(&mut self, count: usize) -> Answer {
        Ok(self.state(true, String::new(), Some(count)))
    }

    fn reset(&mut self) -> Result<(), Fault> {
        *self = Fake::default();
        Ok(())
    }
}
