//! Chinese, by librime, which is loaded when it is first needed.

mod api;
mod schema;

use crate::converter::{Answer, Converter, Fault, told};
use crate::keys::{self, Key};
use crate::profile::Profile;
use api::{Calls, CandidateIterator, Commit, Context, Session, Traits};
use libloading::Library;
use schema::{RUN, SCHEMAS, Schema};
use std::collections::HashSet;
use std::ffi::{CStr, CString, c_char, c_int};
use std::mem::ManuallyDrop;
use std::path::{Path, PathBuf};
use subline_ime::{Candidates, Engine, Item, Kind, Preedit, Segment, State};

const SHIFT: c_int = 1;
/// Only what ends the process: a message could hold what was typed.
const FATAL: c_int = 3;

pub fn schemas() -> impl Iterator<Item = &'static str> {
    SCHEMAS.iter().map(|schema| schema.id)
}

pub struct Rime {
    calls: Calls,
    /// Never unloaded: it leaves threads and exit handlers behind.
    _library: ManuallyDrop<Library>,
    session: Session,
    schema: &'static Schema,
    compiled: PathBuf,
    staged: PathBuf,
    /// The schemas that have converted.
    tried: HashSet<&'static str>,
}

impl Rime {
    pub fn load(data: &Path, profile: &Profile) -> Result<Rime, Fault> {
        let refused = |why: String| Fault::Refused(format!("rime does not start: {why}"));
        let compiled = data.join("rime/build");
        if !compiled.is_dir() {
            return Err(Fault::Refused("rime's data is not installed".into()));
        }
        let own = data.join("librime.so.1");
        let library = if own.exists() {
            own
        } else {
            "librime.so.1".into()
        };
        // Safety: librime's initialisers ask nothing of who loads it.
        let library = unsafe { Library::new(library) }
            .map(ManuallyDrop::new)
            .map_err(|_| Fault::Refused("librime is not installed".into()))?;
        // Safety: the function rime_api.h declares, and the table it returns.
        let calls = unsafe {
            library
                .get::<unsafe extern "C" fn() -> *const c_int>(b"rime_get_api\0")
                .ok()
                .and_then(|get| Calls::read(get()))
        }
        .ok_or_else(|| refused("librime is too old".into()))?;

        let user = profile
            .engine_dir(crate::profile::RIME)
            .map_err(|error| refused(error.to_string()))?;
        let staged = user.join("build");
        std::fs::create_dir_all(&staged)
            .and_then(|()| std::fs::write(staged.join("default.yaml"), schema::DEFAULT))
            .map_err(|error| refused(error.to_string()))?;
        let path = |path: &Path| c_string(&path.to_string_lossy());
        let (shared, user) = (path(&data.join("rime")), path(&user));
        let (name, app, version) = (
            c_string("subline"),
            c_string("rime.subline"),
            c_string(env!("CARGO_PKG_VERSION")),
        );
        let nowhere = c_string("");
        let mut traits = Traits {
            shared_data_dir: shared.as_ptr(),
            user_data_dir: user.as_ptr(),
            distribution_name: name.as_ptr(),
            distribution_code_name: name.as_ptr(),
            distribution_version: version.as_ptr(),
            app_name: app.as_ptr(),
            min_log_level: FATAL,
            // Not to files but to stderr.
            log_dir: nowhere.as_ptr(),
            ..Traits::new()
        };
        // Safety: librime copies the strings, which live to the end of this function.
        let session = unsafe {
            (calls.setup)(&mut traits);
            (calls.initialize)(&mut traits);
            (calls.create_session)()
        };
        if session == 0 {
            return Err(refused("it gives no session".into()));
        }
        Ok(Rime {
            calls,
            _library: library,
            session,
            schema: &SCHEMAS[0],
            compiled,
            staged,
            tried: HashSet::new(),
        })
    }

    /// Copies the compiled schema and its private twin to where librime looks first.
    fn stage(&self, schema: &Schema) -> Result<(), Fault> {
        let refused = |why: &str| Fault::Refused(format!("the schema {}: {why}", schema.id));
        let file = |id: &str| format!("{id}.schema.yaml");
        let compiled = std::fs::read_to_string(self.compiled.join(file(schema.id)))
            .map_err(|_| refused("not installed"))?;
        for (id, learns) in [
            (schema.id.to_string(), true),
            (schema::private(schema.id), false),
        ] {
            let text = schema::adapt(&compiled, schema.id, learns)
                .ok_or_else(|| refused("not one that can be kept from learning"))?;
            std::fs::write(self.staged.join(file(&id)), text)
                .map_err(|error| refused(&error.to_string()))?;
        }
        Ok(())
    }

    fn choose(&mut self, schema: &'static Schema, learn: bool) -> Result<(), Fault> {
        let id = if learn {
            schema.id.to_string()
        } else {
            schema::private(schema.id)
        };
        let name = c_string(&id);
        let mut now = [0 as c_char; 64];
        // Safety: the session is alive, `name` ends in a zero and `now` is as long as it says.
        let now = unsafe {
            (self.calls.select_schema)(self.session, name.as_ptr());
            (self.calls.get_current_schema)(self.session, now.as_mut_ptr(), now.len());
            text(now.as_ptr())
        };
        if now != id {
            return Err(Fault::Refused(format!(
                "the schema {} does not open",
                schema.id
            )));
        }
        for option in [c"ascii_mode", c"full_shape", c"ascii_punct", c"soft_cursor"] {
            // Safety: as above.
            unsafe { (self.calls.set_option)(self.session, option.as_ptr(), 0) };
        }
        self.schema = schema;
        Ok(())
    }

    fn press(&mut self, sym: u32, shift: bool) -> bool {
        let mask = if shift { SHIFT } else { 0 };
        // Safety: the session is alive.
        unsafe { (self.calls.process_key)(self.session, sym as c_int, mask) != 0 }
    }

    /// What there is to insert since it was last asked.
    fn commit(&mut self) -> String {
        let mut commit = Commit::new();
        // Safety: the structure says its size, and is freed by the library that filled it.
        unsafe {
            if (self.calls.get_commit)(self.session, &mut commit) == 0 {
                return String::new();
            }
            let said = text(commit.text);
            (self.calls.free_commit)(&mut commit);
            said
        }
    }

    fn state(&mut self, handled: bool, asked: Option<usize>) -> State {
        let commit = self.commit();
        let mut context = Context::new();
        // Safety: as in `commit`; nothing of the context is kept past `free_context`.
        unsafe {
            if (self.calls.get_context)(self.session, &mut context) == 0 {
                return State {
                    handled,
                    commit,
                    ..State::default()
                };
            }
            let state = if context.composition.length > 0 {
                let at_the_end = (self.calls.get_caret_pos)(self.session)
                    == text((self.calls.get_input)(self.session)).len();
                let (preedit, rest) = shown(&Composed {
                    text: text(context.composition.preedit),
                    chosen: context.composition.sel_start,
                    active: context.composition.sel_end,
                    cursor: context.composition.cursor_pos,
                    at_the_end,
                });
                State {
                    handled: true,
                    commit,
                    preedit,
                    candidates: self.candidates(&context, asked),
                    rest,
                }
            } else {
                State {
                    handled,
                    commit,
                    ..State::default()
                }
            };
            (self.calls.free_context)(&mut context);
            state
        }
    }

    /// # Safety
    /// `context` was filled by librime and is not freed yet.
    unsafe fn candidates(&self, context: &Context, asked: Option<usize>) -> Option<Candidates> {
        let menu = &context.menu;
        if menu.num_candidates == 0 {
            return None;
        }
        let page = usize::try_from(menu.page_size).ok()?.max(1);
        let first = usize::try_from(menu.page_no).ok()? * page;
        let focus = first + usize::try_from(menu.highlighted_candidate_index).ok()?;
        let label = |at: usize| -> String {
            let Some(row) = at.checked_sub(first).filter(|row| *row < page) else {
                return String::new();
            };
            // Safety: librime gives as many labels as there are rows on a page.
            unsafe {
                if !context.select_labels.is_null() {
                    text(*context.select_labels.add(row))
                } else if !menu.select_keys.is_null() {
                    let keys = text(menu.select_keys);
                    keys.chars().nth(row).map(String::from).unwrap_or_default()
                } else if row < 10 {
                    ((row + 1) % 10).to_string()
                } else {
                    String::new()
                }
            }
        };
        let count = told(asked, Some(focus), page);
        let mut items = Vec::new();
        let mut more = false;
        // Safety: the iterator is one of zeroes, which the library fills, moves and frees.
        unsafe {
            let mut row: CandidateIterator = std::mem::zeroed();
            if (self.calls.candidate_list_begin)(self.session, &mut row) == 0 {
                return None;
            }
            while (self.calls.candidate_list_next)(&mut row) != 0 {
                if items.len() == count {
                    more = true;
                    break;
                }
                items.push(Item {
                    id: items.len() as i32,
                    text: text(row.candidate.text),
                    note: text(row.candidate.comment).trim().to_string(),
                    label: label(items.len()),
                });
            }
            (self.calls.candidate_list_end)(&mut row);
        }
        Some(Candidates {
            focus: Some(focus).filter(|at| *at < items.len()),
            items,
            page,
            more,
        })
    }

    /// Inserts what is composed, with the candidates that have the focus, before something the
    /// engine does not take.
    fn finish(&mut self) -> Answer {
        // Safety: the session is alive.
        unsafe { (self.calls.commit_composition)(self.session) };
        Ok(self.state(false, None))
    }

    /// How often `c` stands in a row before the cursor.
    fn run(&self, c: char) -> usize {
        // Safety: the session is alive, and the string is read before anything else is called.
        let (caret, input) = unsafe {
            let caret = (self.calls.get_caret_pos)(self.session);
            (caret, text((self.calls.get_input)(self.session)))
        };
        let before = input.get(..caret).unwrap_or(&input);
        before.chars().rev().take_while(|typed| *typed == c).count()
    }

    fn most(&self, c: char) -> usize {
        match "aeiou".contains(c) {
            true => RUN,
            false => self.schema.initials,
        }
    }

    fn composing(&mut self) -> bool {
        // Safety: the session is alive, and the string is read before anything else is called.
        unsafe { !text((self.calls.get_input)(self.session)).is_empty() }
    }
}

impl Converter for Rime {
    fn open(&mut self, engine: &Engine, learn: bool) -> Result<(), Fault> {
        let schema = match engine {
            Engine::Rime(id) => SCHEMAS.iter().find(|schema| schema.id == id),
            Engine::Mozc => None,
        }
        .ok_or_else(|| Fault::Refused("there is no such schema".into()))?;
        self.reset()?;
        if !self.tried.contains(schema.id) {
            self.stage(schema)?;
            self.choose(schema, false)?;
            for key in schema.keys.bytes() {
                self.press(key.into(), false);
            }
            let given = self
                .state(true, None)
                .candidates
                .is_some_and(|given| given.items.iter().any(|item| item.text == schema.gives));
            self.reset()?;
            if !given {
                return Err(Fault::Refused(format!(
                    "the schema {} does not give the characters it should",
                    schema.id
                )));
            }
            self.tried.insert(schema.id);
        }
        self.choose(schema, learn)
    }

    fn key(&mut self, key: Key) -> Answer {
        let composing = self.composing();
        let character = if self.schema.by_position && key.typed().is_some() {
            key.at_us_position()
        } else {
            key.typed()
        };
        let handled = match character {
            // Caps Lock is for typing capitals, which are no spelling.
            Some(_) if key.is_caps() && !composing => return Ok(State::default()),
            Some(' ') => self.press(' ' as u32, false),
            // Held down: no word goes on like this, and each more takes the engine longer.
            Some(c) if self.run(c) >= self.most(c) => true,
            Some(c) if c.is_ascii_graphic() => self.press(c as u32, key.shift),
            Some(_) => return self.finish(),
            None if composing && is_editing(key.sym) => self.press(key.sym, key.shift),
            // A key that is no business of a composition does not get past one either.
            None => composing,
        };
        Ok(self.state(handled, None))
    }

    fn text(&mut self, _text: &str) -> Answer {
        self.finish()
    }

    fn cycle_kana(&mut self) -> Answer {
        Ok(self.state(false, None))
    }

    fn select(&mut self, id: i32) -> Answer {
        let done = match usize::try_from(id) {
            // Safety: the session is alive.
            Ok(at) => unsafe { (self.calls.select_candidate)(self.session, at) != 0 },
            Err(_) => false,
        };
        Ok(self.state(done, None))
    }

    fn more(&mut self, count: usize) -> Answer {
        Ok(self.state(true, Some(count)))
    }

    fn reset(&mut self) -> Result<(), Fault> {
        // Safety: the session is alive.
        unsafe { (self.calls.clear_composition)(self.session) };
        self.commit();
        Ok(())
    }

    /// librime holds back the last choice until it sees that no Backspace takes it back: any other
    /// key that is not for it says so.
    fn idle(&mut self) {
        if !self.composing() {
            self.press(keys::ESCAPE, false);
        }
    }
}

impl Drop for Rime {
    /// Closes the databases of what was learned.
    fn drop(&mut self) {
        // Safety: the last calls, in the order rime_api.h asks for.
        unsafe {
            (self.calls.destroy_session)(self.session);
            (self.calls.finalize)();
        }
    }
}

/// The keys that move in a composition or among its candidates.
fn is_editing(sym: u32) -> bool {
    matches!(
        sym,
        keys::BACKSPACE
            | keys::TAB
            | keys::ISO_LEFT_TAB
            | keys::RETURN
            | keys::KP_ENTER
            | keys::ESCAPE
            | keys::HOME..=keys::END
            | keys::DELETE
            | keys::KP_0..=keys::KP_9
    )
}

/// librime's preedit: `text`, of which what is before `chosen` is settled, and from there to
/// `active` is what the candidates are for. All in bytes.
struct Composed {
    text: String,
    chosen: c_int,
    active: c_int,
    cursor: c_int,
    at_the_end: bool,
}

/// The preedit, and what to insert if the composition ends here.
fn shown(composed: &Composed) -> (Preedit, String) {
    let at = |n: c_int| {
        let mut at = usize::try_from(n).unwrap_or(0).min(composed.text.len());
        while !composed.text.is_char_boundary(at) {
            at -= 1;
        }
        at
    };
    let cursor = at(composed.cursor);
    // What follows a cursor at the end is a remark, such as the letters of a cangjie code.
    let text = if composed.at_the_end {
        &composed.text[..cursor]
    } else {
        composed.text.as_str()
    };
    let chosen = at(composed.chosen).min(text.len());
    let active = at(composed.active).clamp(chosen, text.len());
    let (chosen, active, rest) = (&text[..chosen], &text[chosen..active], &text[active..]);
    let kind = if chosen.is_empty() && rest.is_empty() {
        Kind::Plain
    } else {
        Kind::Active
    };
    let segments = [
        (chosen, Kind::Converted),
        (active, kind),
        (rest, Kind::Plain),
    ]
    .into_iter()
    .filter(|(text, _)| !text.is_empty())
    .map(|(text, kind)| Segment {
        text: text.into(),
        kind,
    })
    .collect();
    // No key types a space into a spelling: those there part the syllables.
    let unspaced = |text: &str| text.replace(' ', "");
    let interrupted = format!("{chosen}{}{}", unspaced(active), unspaced(rest));
    (Preedit { segments, cursor }, interrupted)
}

/// Text without a zero in it, as the C interface takes it.
fn c_string(text: &str) -> CString {
    CString::new(text.replace('\0', "")).unwrap_or_default()
}

/// # Safety
/// `text` is null or a C string.
unsafe fn text(text: *const c_char) -> String {
    if text.is_null() {
        return String::new();
    }
    // Safety: the caller's.
    unsafe { CStr::from_ptr(text) }
        .to_string_lossy()
        .into_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn composed(text: &str, chosen: usize, active: usize) -> Composed {
        Composed {
            text: text.into(),
            chosen: chosen as c_int,
            active: active as c_int,
            cursor: text.len() as c_int,
            at_the_end: true,
        }
    }

    fn kinds(preedit: &Preedit) -> Vec<(&str, Kind)> {
        preedit
            .segments
            .iter()
            .map(|s| (s.text.as_str(), s.kind))
            .collect()
    }

    #[test]
    fn the_spaces_between_syllables_are_not_the_users() {
        let (preedit, rest) = shown(&composed("ni hao", 0, 6));
        assert_eq!(kinds(&preedit), [("ni hao", Kind::Plain)]);
        assert_eq!(rest, "nihao");
    }

    #[test]
    fn what_was_chosen_stays_as_chosen() {
        let (preedit, rest) = shown(&composed("种过ren", 6, 9));
        assert_eq!(
            kinds(&preedit),
            [("种过", Kind::Converted), ("ren", Kind::Active)]
        );
        assert_eq!(rest, "种过ren");
        assert_eq!(shown(&composed("A B ni hao", 4, 10)).1, "A B nihao");
    }

    #[test]
    fn a_remark_after_the_cursor_is_not_text() {
        let (preedit, rest) = shown(&Composed {
            cursor: 9,
            ..composed("人弓火（ONF）", 0, 9)
        });
        assert_eq!(preedit.text(), "人弓火");
        assert_eq!((preedit.cursor, rest.as_str()), (9, "人弓火"));
    }

    #[test]
    fn offsets_that_make_no_sense_do_not_panic() {
        let (preedit, _) = shown(&Composed {
            text: "中國".into(),
            chosen: 4,
            active: -1,
            cursor: 99,
            at_the_end: false,
        });
        assert_eq!(preedit.text(), "中國");
    }
}
