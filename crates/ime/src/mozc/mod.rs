//! Japanese, by mozc's own server.

mod server;

/// Written by proto/generate.sh.
#[allow(clippy::all, dead_code)]
mod proto {
    include!("proto/mozc.rs");
    pub mod commands {
        include!("proto/mozc.commands.rs");
    }
    pub mod config {
        include!("proto/mozc.config.rs");
    }
    pub mod ipc {
        include!("proto/mozc.ipc.rs");
    }
}

use crate::converter::{Answer, Converter, Fault, told};
use crate::kana;
use crate::keys::{self, Key};
use crate::profile::Profile;
use proto::commands::key_event::{InputStyle, ModifierKey, SpecialKey};
use proto::commands::session_command::CommandType as Command;
use proto::commands::{
    Capability, CompositionMode, Input, KeyEvent, Output, Request, SessionCommand,
    capability::TextDeletionCapabilityType, input::CommandType, output::ErrorCode,
    preedit::segment::Annotation,
};
use proto::config::{
    Config,
    config::{SelectionShortcut, SessionKeymap, ShiftKeyModeSwitch},
};
use server::Server;
use std::path::Path;
use subline_ime::{Candidates, Engine, Item, Kind, Preedit, Segment, State};

const PAGE: usize = 9;

pub struct Mozc {
    server: Server,
    session: u64,
    learn: bool,
    /// It has converted.
    tried: bool,
    /// There is something learned that may not be on the disk.
    unsaved: bool,
    /// What it said last.
    shown: Output,
}

impl Mozc {
    pub fn start(data: &Path, profile: &Profile) -> Result<Mozc, Fault> {
        let mut mozc = Mozc {
            server: Server::start(&data.join("mozc_server"), profile)?,
            session: 0,
            learn: false,
            tried: false,
            unsaved: false,
            shown: Output::default(),
        };
        mozc.learns(false)?;
        mozc.new_session()?;
        Ok(mozc)
    }

    fn ask(&mut self, input: Input) -> Result<Output, Fault> {
        self.server.ask(&input)
    }

    /// For the whole server, so for every session it has. Servers before 3.x know the
    /// configuration's word for it alone.
    fn learns(&mut self, learn: bool) -> Result<(), Fault> {
        self.ask(Input {
            r#type: CommandType::SetConfig as i32,
            config: Some(config(learn)),
            ..Input::default()
        })?;
        self.ask(Input {
            r#type: CommandType::SetRequest as i32,
            request: Some(Request {
                is_incognito_mode: Some(!learn),
                ..Request::default()
            }),
            ..Input::default()
        })?;
        self.learn = learn;
        Ok(())
    }

    fn new_session(&mut self) -> Result<(), Fault> {
        let made = self.ask(Input {
            r#type: CommandType::CreateSession as i32,
            // Replies have no way to say that text before the cursor goes.
            capability: Some(Capability {
                text_deletion: Some(TextDeletionCapabilityType::NoTextDeletionCapability as i32),
            }),
            ..Input::default()
        })?;
        self.session = made
            .id
            .ok_or_else(|| Fault::Dead("mozc gives no session".into()))?;
        self.shown = Output::default();
        self.ask(Input {
            r#type: CommandType::SendKey as i32,
            id: Some(self.session),
            key: Some(special(SpecialKey::On, false)),
            ..Input::default()
        })?;
        Ok(())
    }

    /// A key or a command of the session. A session mozc dropped, as it does after an hour
    /// without a key, is replaced: what was shown is inserted and the input goes to the new one.
    fn send(&mut self, input: Input) -> Answer {
        let mut input = Input {
            id: Some(self.session),
            ..input
        };
        let mut output = self.ask(input.clone())?;
        let mut commit = String::new();
        if output.error_code() == ErrorCode::SessionFailure {
            commit = self.state(true, None).rest;
            self.new_session()?;
            input.id = Some(self.session);
            output = self.ask(input)?;
        }
        if let Some(result) = &output.result {
            commit += &result.value;
            self.unsaved = true;
        }
        let consumed = output.consumed();
        self.shown = output;
        if !self.composing() && self.shown.mode() != CompositionMode::Hiragana {
            self.ask(Input {
                id: Some(self.session),
                ..command(SessionCommand {
                    composition_mode: Some(CompositionMode::Hiragana as i32),
                    ..to(Command::SwitchCompositionMode)
                })
            })?;
        }
        Ok(State {
            commit,
            ..self.state(consumed || self.composing(), None)
        })
    }

    fn composing(&self) -> bool {
        self.shown.preedit.is_some()
    }

    /// There is a part that candidates are for.
    fn converting(&self) -> bool {
        self.shown.preedit.as_ref().is_some_and(|preedit| {
            preedit
                .segment
                .iter()
                .any(|s| s.annotation() == Annotation::Highlight)
        })
    }

    /// What is shown, with nothing to insert.
    fn state(&self, handled: bool, asked: Option<usize>) -> State {
        let Some(preedit) = &self.shown.preedit else {
            return State {
                handled,
                ..State::default()
            };
        };
        let converting = self.converting();
        let segments: Vec<Segment> = preedit
            .segment
            .iter()
            .map(|segment| Segment {
                text: segment.value.clone(),
                kind: match segment.annotation() {
                    Annotation::Highlight => Kind::Active,
                    Annotation::None | Annotation::Underline if converting => Kind::Converted,
                    Annotation::None | Annotation::Underline => Kind::Plain,
                },
            })
            .collect();
        let mut preedit = Preedit {
            segments,
            cursor: preedit.cursor as usize,
        };
        let rest = preedit.text();
        // mozc counts characters.
        preedit.cursor = rest
            .char_indices()
            .nth(preedit.cursor)
            .map_or(rest.len(), |(at, _)| at);
        State {
            handled,
            commit: String::new(),
            preedit,
            candidates: self.candidates(asked),
            rest,
        }
    }

    fn candidates(&self, asked: Option<usize>) -> Option<Candidates> {
        let words = self.shown.all_candidate_words.as_ref()?;
        if words.candidates.is_empty() {
            return None;
        }
        let window = self.shown.candidate_window.as_ref();
        // Digits pick from the window alone, and only while something in it has the focus.
        let picks = window.filter(|window| window.focused_index.is_some());
        let label = |id: i32| {
            let row = picks?.candidate.iter().find(|row| row.id == Some(id))?;
            Some(row.annotation.as_ref()?.shortcut().to_string())
        };
        let page = window.map_or(PAGE, |window| window.page_size() as usize);
        let focus = words
            .focused_index
            .map(|at| at as usize)
            .filter(|at| *at < words.candidates.len());
        let count = told(asked, focus, page).max(focus.map_or(0, |at| at + 1));
        Some(Candidates {
            items: words
                .candidates
                .iter()
                .take(count)
                .map(|word| Item {
                    id: word.id(),
                    text: word.value().to_string(),
                    note: word
                        .annotation
                        .as_ref()
                        .map_or("", |annotation| annotation.description())
                        .to_string(),
                    label: label(word.id()).unwrap_or_default(),
                })
                .collect(),
            focus,
            page,
            more: words.candidates.len() > count,
        })
    }

    fn type_as_is(&mut self, c: char) -> Answer {
        self.send(key(KeyEvent {
            key_string: Some(c.into()),
            input_style: Some(InputStyle::AsIs as i32),
            ..KeyEvent::default()
        }))
    }
}

impl Converter for Mozc {
    fn open(&mut self, _engine: &Engine, learn: bool) -> Result<(), Fault> {
        self.reset()?;
        if !self.tried {
            for c in "nihongo".chars() {
                self.send(key(character(c)))?;
            }
            let shown = self.send(key(special(SpecialKey::Space, false)))?.rest;
            self.reset()?;
            self.unsaved = false;
            if shown != "日本語" {
                return Err(Fault::Refused("mozc does not convert to Japanese".into()));
            }
            self.tried = true;
        }
        if learn != self.learn {
            self.learns(learn)?;
        }
        Ok(())
    }

    fn key(&mut self, pressed: Key) -> Answer {
        let composing = self.composing();
        if let Some(event) = event(pressed, composing) {
            return self.send(key(event));
        }
        match pressed.typed() {
            Some(c) if composing => self.type_as_is(c),
            // A key that is no business of a composition does not get past one either.
            Some(_) | None => Ok(self.state(composing, None)),
        }
    }

    fn text(&mut self, text: &str) -> Answer {
        let mut commit = String::new();
        for c in text.chars().filter(|c| !c.is_control()) {
            commit += &self.type_as_is(c)?.commit;
        }
        Ok(State {
            commit,
            ..self.state(true, None)
        })
    }

    fn cycle_kana(&mut self) -> Answer {
        let state = self.state(self.composing(), None);
        let before = state
            .rest
            .get(..state.preedit.cursor)
            .and_then(|text| text.chars().last());
        match before.and_then(kana::next) {
            Some(next) if !self.converting() => {
                self.send(key(special(SpecialKey::Backspace, false)))?;
                self.type_as_is(next)
            }
            Some(_) | None => Ok(state),
        }
    }

    /// Inserts the text up to the part the candidate is for, and goes on with what follows it.
    fn select(&mut self, id: i32) -> Answer {
        let there = self
            .shown
            .all_candidate_words
            .iter()
            .flat_map(|words| &words.candidates)
            .any(|word| word.id == Some(id));
        if !there {
            return Ok(self.state(false, None));
        }
        self.send(command(SessionCommand {
            id: Some(id),
            ..to(Command::SubmitCandidate)
        }))
    }

    fn more(&mut self, count: usize) -> Answer {
        Ok(self.state(true, Some(count)))
    }

    fn reset(&mut self) -> Result<(), Fault> {
        if self.composing() {
            self.shown.preedit = None;
            self.send(command(to(Command::ResetContext)))?;
        }
        self.shown = Output::default();
        Ok(())
    }

    fn idle(&mut self) {
        if std::mem::take(&mut self.unsaved) && self.learn {
            // A server that is gone is found out at the next key.
            let _ = self.ask(Input {
                r#type: CommandType::SyncData as i32,
                ..Input::default()
            });
        }
    }
}

/// All of it is said, whatever a profile holds from before.
fn config(learn: bool) -> Config {
    Config {
        incognito_mode: Some(!learn),
        session_keymap: Some(SessionKeymap::Msime as i32),
        selection_shortcut: Some(SelectionShortcut::Shortcut123456789 as i32),
        // Shift for a capital in the middle of kana; back to kana with the next word.
        shift_key_mode_switch: Some(ShiftKeyModeSwitch::AsciiInputMode as i32),
        use_cascading_window: Some(false),
        use_mode_indicator: Some(false),
        check_default: Some(false),
        suggestions_size: Some(5),
        ..Config::default()
    }
}

fn key(key: KeyEvent) -> Input {
    Input {
        r#type: CommandType::SendKey as i32,
        key: Some(key),
        ..Input::default()
    }
}

fn command(command: SessionCommand) -> Input {
    Input {
        r#type: CommandType::SendCommand as i32,
        command: Some(command),
        ..Input::default()
    }
}

fn to(command: Command) -> SessionCommand {
    SessionCommand {
        r#type: command as i32,
        ..SessionCommand::default()
    }
}

fn special(key: SpecialKey, shift: bool) -> KeyEvent {
    KeyEvent {
        special_key: Some(key as i32),
        modifier_keys: if shift {
            vec![ModifierKey::Shift as i32]
        } else {
            Vec::new()
        },
        ..KeyEvent::default()
    }
}

fn character(c: char) -> KeyEvent {
    KeyEvent {
        key_code: Some(c as u32),
        ..KeyEvent::default()
    }
}

/// The key as mozc takes it. None for the keys that change mozc's own modes, for those it has no
/// use for, and for those that belong to the application while nothing is composed.
fn event(key: Key, composing: bool) -> Option<KeyEvent> {
    match key.typed() {
        Some(' ') => return Some(special(SpecialKey::Space, key.shift)),
        Some(c) if c.is_ascii_graphic() => return Some(character(c)),
        Some(_) | None => {}
    }
    if !composing {
        return None;
    }
    let found = match key.sym {
        keys::RETURN | keys::KP_ENTER => SpecialKey::Enter,
        keys::ESCAPE => SpecialKey::Escape,
        keys::BACKSPACE => SpecialKey::Backspace,
        keys::DELETE => SpecialKey::Del,
        keys::LEFT => SpecialKey::Left,
        keys::RIGHT => SpecialKey::Right,
        keys::UP => SpecialKey::Up,
        keys::DOWN => SpecialKey::Down,
        keys::HOME => SpecialKey::Home,
        keys::END => SpecialKey::End,
        keys::PAGE_UP => SpecialKey::PageUp,
        keys::PAGE_DOWN => SpecialKey::PageDown,
        keys::TAB | keys::ISO_LEFT_TAB => SpecialKey::Tab,
        keys::HENKAN => SpecialKey::Henkan,
        keys::MUHENKAN => SpecialKey::Muhenkan,
        keys::F6 => SpecialKey::F6,
        keys::F7 => SpecialKey::F7,
        keys::F8 => SpecialKey::F8,
        keys::F9 => SpecialKey::F9,
        keys::F10 => SpecialKey::F10,
        keys::KP_0..=keys::KP_9 => {
            SpecialKey::try_from(SpecialKey::Numpad0 as i32 + (key.sym - keys::KP_0) as i32).ok()?
        }
        keys::KP_MULTIPLY => SpecialKey::Multiply,
        keys::KP_ADD => SpecialKey::Add,
        keys::KP_SUBTRACT => SpecialKey::Subtract,
        keys::KP_DECIMAL => SpecialKey::Decimal,
        keys::KP_DIVIDE => SpecialKey::Divide,
        keys::KP_EQUAL => SpecialKey::Equals,
        _ => return None,
    };
    Some(special(found, key.shift))
}
