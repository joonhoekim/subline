//! The one way from a key to text, of a keyboard or the on-screen one, for apps and the shell's
//! fields: an accent, then the language's method, then whoever is typed into.

use smithay::input::keyboard::{Keysym, ModifiersState};
use subline_languages::Key;
use subline_osk_layout::{Stroke, code, us_char};

use super::{Languages, accent::Fed, is_language_key, keymap};
use crate::{field::Field, input::TextOwner, osk::is_modifier, state::Subline};

/// 한자.
const KEY_HANJA: u32 = 123;

/// One press, as the composition sees it.
pub struct Press {
    /// evdev's; 0 for text that no key types.
    pub code: u32,
    /// What a US layout types with it.
    pub us: Option<char>,
    /// What it types, if that is one character.
    pub text: Option<char>,
    pub sym: Keysym,
    pub shift: bool,
    /// With Ctrl, Alt or Super: not for text. AltGr only chooses the layout's letter.
    pub shortcut: bool,
}

impl Press {
    pub fn of_key(evdev: u32, mods: &ModifiersState, sym: Keysym) -> Self {
        Self {
            code: evdev,
            us: us_char(evdev, mods.shift).filter(|_| !mods.iso_level3_shift),
            text: sym.key_char().filter(|c| !c.is_control()),
            sym,
            shift: mods.shift,
            shortcut: mods.ctrl || mods.alt || mods.logo,
        }
    }
}

impl Languages {
    /// Key `code` of the layout now, pressed on the on-screen keyboard.
    pub fn press_at(&self, code: u32, shift: bool) -> Press {
        let sym = self.map.as_ref().map_or(Keysym::NoSymbol, |map| {
            keymap::sym_of(map, self.group_of(self.now()) as u32, code, shift)
        });
        Press {
            code,
            us: us_char(code, shift),
            text: sym.key_char().filter(|c| !c.is_control()),
            sym,
            shift,
            shortcut: false,
        }
    }

    /// `text` as the on-screen keyboard has it, on the key `at` where that stands for its place.
    pub fn press_of(text: &str, at: Option<Stroke>) -> Press {
        let mut chars = text.chars();
        let one = chars.next().filter(|_| chars.next().is_none());
        Press {
            code: at.map_or(0, |s| s.code),
            us: at
                .filter(|s| !s.level3)
                .and_then(|s| us_char(s.code, s.shift)),
            text: one,
            sym: one.map_or(Keysym::NoSymbol, Keysym::from_char),
            shift: one.is_some_and(|c| c.is_ascii_uppercase()),
            shortcut: false,
        }
    }
}

impl Subline {
    /// Whether the composition took the key. If not, what was composed is typed, and the key is
    /// the receiver's.
    pub fn compose(&mut self, press: &Press) -> bool {
        self.engine_budget(|state| state.compose_press(press))
    }

    fn compose_press(&mut self, press: &Press) -> bool {
        match self.text_owner() {
            TextOwner::Field | TextOwner::Builtin => {}
            TextOwner::External | TextOwner::App => return false,
        }
        if is_language_key(press.code, press.sym) {
            self.languages_key();
            return true;
        }
        // Some layouts have no keysym for the key's own code. Either may be right Ctrl's, a modifier
        // by its place.
        if press.sym == Keysym::Hangul_Hanja
            || (press.code == KEY_HANJA && press.sym == Keysym::NoSymbol)
        {
            return self.hanja_toggle();
        }
        if is_modifier(press.code, press.sym) || !self.typing() {
            return false;
        }
        if press.shortcut {
            self.compose_flush();
            return false;
        }
        let secret = self.languages_secret();
        let mut key = Key {
            us: press.us,
            text: press.text,
        };
        let mut made = None;
        match self.languages.accent.feed(press.sym) {
            Fed::Passed => {}
            Fed::Modifier => return false,
            Fed::Waiting => {
                let word = self.compose_word();
                if !secret {
                    let shown = self.languages.accent.shown().to_owned();
                    self.type_text(&word, &shown);
                }
                return true;
            }
            Fed::Dropped => {
                if !secret {
                    self.type_text("", "");
                }
                return true;
            }
            Fed::Made { text, alone } => {
                let mut chars = text.chars();
                key.text = chars.next().filter(|_| chars.next().is_none());
                key.us = key.us.filter(|_| alone);
                made = Some(text);
            }
        }
        if made.is_some() && key.text.is_none() {
            self.compose_flush();
        } else if !secret && self.engine_press(press, key) {
            return true;
        }
        if press.code == code::BACKSPACE && !self.languages.composed().is_empty() {
            let preedit = self.languages.backspace();
            self.type_text("", &preedit);
            return true;
        }
        let step = if self.composing() {
            self.languages.key(key)
        } else {
            Default::default()
        };
        if step.taken {
            self.type_text(&step.commit, &step.preedit);
            return true;
        }
        let commit = step.commit + made.as_deref().unwrap_or_default();
        if !commit.is_empty() {
            self.type_text(&commit, "");
        }
        if made.is_none() {
            self.compose_flush();
        }
        made.is_some()
    }

    /// What is being composed is typed as it shows, where it was composed: before the place typed
    /// into, or the cursor there, may be another. A place typed into in secret showed nothing.
    pub fn compose_flush(&mut self) {
        if self.languages.is_open() {
            let secret = self.languages_secret();
            let mut rest = self.compose_word();
            let accent = self.languages.accent.finish();
            if !secret {
                rest += &accent;
                self.type_text(&rest, "");
            }
        }
        self.input_method_finish();
        self.hanja_forget();
    }

    /// Ends the word being composed, a method's or an engine's, and gives it.
    fn compose_word(&mut self) -> String {
        match self.engine_finish() {
            Some(rest) => rest,
            None => self.languages.flush(),
        }
    }

    /// Home or the overview came over the app typed into, or went.
    pub fn compose_view(&mut self) {
        let view = self.desk().shell.view;
        if std::mem::replace(&mut self.languages.view, view) != view {
            self.compose_flush();
        }
    }

    /// What is being composed goes, and all that was to be typed later: the place it was for is
    /// no more.
    pub fn compose_drop(&mut self) {
        self.languages.drop_composed();
        self.engine_finish();
        self.hanja_forget();
        self.candidates_drop();
        self.input.keys.repeat = None;
    }

    /// What was typed into is over, or begins anew: nothing begun for it goes on. The one place
    /// that says so, of an app's field, the shell's and the lock's.
    pub fn typed_into_over(&mut self) {
        self.compose_drop();
        self.osk_touches_drop();
    }

    /// The shell's field, or none. Whoever was typed into gets what was composed for it first.
    pub fn field_to(&mut self, field: Option<Field>) {
        self.compose_flush();
        if self.typing() {
            self.typed_into_over();
        }
        self.input.keys.repeat = None;
        self.field = field;
    }
}
