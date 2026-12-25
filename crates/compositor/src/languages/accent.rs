//! Dead keys and the Compose key, put together by the Compose table of the language typed in.

use std::collections::BTreeMap;

use smithay::input::keyboard::{Keysym, xkb};
use xkb::compose::{FeedResult, State, Status, Table};

use super::keymap::accent_shown;

/// Shown after the Compose key alone.
const COMPOSE_MARK: &str = "·";

/// Whether the key begins an accent: a dead key, or Compose.
pub fn begins(sym: Keysym) -> bool {
    sym == Keysym::Multi_key || xkb::keysym_get_name(sym).starts_with("dead_")
}

/// The tables read so far, by locale: none where libX11 has none.
#[derive(Default)]
pub struct Tables(BTreeMap<&'static str, Option<Table>>);

impl Tables {
    pub fn accent(&mut self, locale: &'static str) -> Accent {
        let table = self.0.entry(locale).or_insert_with(|| {
            let context = xkb::Context::new(xkb::CONTEXT_NO_FLAGS);
            let flags = xkb::compose::COMPILE_NO_FLAGS;
            let table = Table::new_from_locale(&context, locale.as_ref(), flags);
            if table.is_err() {
                tracing::warn!(locale, "no Compose table: apps get dead keys as they are");
            }
            table.ok()
        });
        Accent {
            state: table
                .as_ref()
                .map(|t| State::new(t, xkb::compose::STATE_NO_FLAGS)),
            letters: String::new(),
        }
    }
}

/// The accent waiting for its letter, if any.
#[derive(Default)]
pub struct Accent {
    state: Option<State>,
    /// What its keys show, the Compose key aside.
    letters: String,
}

pub enum Fed {
    /// No accent's: on to the method.
    Passed,
    /// Only changes what other keys do.
    Modifier,
    Waiting,
    /// It does not go with the accent: neither is typed.
    Dropped,
    Made {
        text: String,
        /// Of one key, not after an accent.
        alone: bool,
    },
}

impl Accent {
    pub fn is_open(&self) -> bool {
        self.state
            .as_ref()
            .is_some_and(|s| s.status() == Status::Composing)
    }

    /// For a preedit.
    pub fn shown(&self) -> &str {
        match self.is_open() {
            true if self.letters.is_empty() => COMPOSE_MARK,
            true => &self.letters,
            false => "",
        }
    }

    /// Ends it, and gives what it showed but the Compose key's mark.
    pub fn finish(&mut self) -> String {
        if let Some(state) = &mut self.state {
            state.reset();
        }
        std::mem::take(&mut self.letters)
    }

    pub fn feed(&mut self, sym: Keysym) -> Fed {
        let open = self.is_open();
        let Some(state) = &mut self.state else {
            return Fed::Passed;
        };
        if state.feed(sym) == FeedResult::Ignored {
            return Fed::Modifier;
        }
        let status = state.status();
        match status {
            Status::Nothing => return Fed::Passed,
            Status::Composing => {
                self.letters.extend(accent_shown(sym));
                return Fed::Waiting;
            }
            Status::Composed | Status::Cancelled => {}
        }
        let made = state.utf8().filter(|_| status == Status::Composed);
        self.finish();
        match made {
            Some(text) => Fed::Made { text, alone: !open },
            None => Fed::Dropped,
        }
    }
}
