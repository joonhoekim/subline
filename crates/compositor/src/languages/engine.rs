//! The conversion engines of Japanese and Chinese, asked through `subline-ime`: the helper's life,
//! and what an engine composes. A question is waited for, so that keys, clicks and the focus keep
//! their order.

use std::{
    ops::Range,
    time::{Duration, Instant},
};

use smithay::{
    input::keyboard::Keysym,
    reexports::calloop::{
        Interest, Mode, PostAction, RegistrationToken,
        generic::Generic,
        timer::{TimeoutAction, Timer},
    },
};
use subline_i18n::tr;
use subline_ime::{Engine, Kind, Link, Lost, Preedit, Request, START_LIMIT, Start, State};
use subline_ipc::EngineStage;
use subline_languages::{EngineMode, Key, MethodId, Source};

use super::Press;
use crate::{
    candidates::Asked, field::Place, input::FieldTold, protocols::text_input::Content,
    state::Subline, text::Han,
};

/// For one press, whatever is asked for it. An engine that takes longer is taken for dead.
const ANSWER_WITHIN: Duration = Duration::from_millis(200);
/// So many losses within so long, and it is not started again by itself.
const LOSSES: usize = 3;
const LOSSES_WITHIN: Duration = Duration::from_secs(60);

/// What is called when what was learned is gone, or is not.
pub type Forgot = Box<dyn FnOnce(Result<(), String>)>;

#[derive(Default)]
pub struct Engines {
    stage: Stage,
    /// Counts the helpers: what the loop has to say of one before is nothing.
    run: u64,
    /// The engines it was started with.
    with: Vec<Engine>,
    /// What is open in it, and whether it learns.
    open: Option<(Engine, bool)>,
    /// The one that could not be used when it was last chosen.
    refused: Option<Engine>,
    /// Those the user was told are not there.
    told: Vec<Engine>,
    lost: Vec<Instant>,
    composition: Option<Composition>,
    /// Until when all that one press asks is to be answered.
    until: Option<Instant>,
}

#[derive(Default)]
enum Stage {
    #[default]
    Off,
    Starting(Running),
    Ready(Running),
    /// Lost too often: until an engine's language is chosen again.
    GivenUp,
    Forgetting(Vec<Forgot>),
}

struct Running {
    link: Link,
    source: Option<RegistrationToken>,
}

/// What an engine composes, as it is shown.
struct Composition {
    place: Place,
    text: String,
    cursor: Range<usize>,
    /// Typed if it is interrupted now.
    rest: String,
}

/// The engine `source` is typed with.
fn engine_of(source: &Source) -> Option<Engine> {
    match source.method? {
        MethodId::Engine(EngineMode::Mozc) => Some(Engine::Mozc),
        MethodId::Engine(EngineMode::Rime(schema)) => Some(Engine::Rime(schema.into())),
        MethodId::Hangul | MethodId::Table(_) | MethodId::Telex | MethodId::Vni => None,
    }
}

/// The part being converted, or where the cursor is.
fn cursor_of(preedit: &Preedit) -> Range<usize> {
    let mut at = 0;
    for segment in &preedit.segments {
        let end = at + segment.text.len();
        if segment.kind == Kind::Active {
            return at..end;
        }
        at = end;
    }
    preedit.cursor..preedit.cursor
}

impl Engines {
    pub fn is_open(&self) -> bool {
        self.composition.is_some()
    }

    fn link(&mut self) -> Option<&mut Link> {
        match &mut self.stage {
            Stage::Ready(running) => Some(&mut running.link),
            Stage::Off | Stage::Starting(_) | Stage::GivenUp | Stage::Forgetting(_) => None,
        }
    }
}

impl Subline {
    /// The engine of the language now.
    fn engine_now(&self) -> Option<Engine> {
        engine_of(self.languages.now())
    }

    /// The language now has an engine, and it cannot be used.
    pub fn engine_missing(&self) -> bool {
        let engines = &self.languages.engines;
        self.engine_now().is_some_and(|engine| {
            engines.refused == Some(engine) || matches!(engines.stage, Stage::GivenUp)
        })
    }

    /// Words are converted here, whether or not the engine is ready yet.
    pub fn engine_converts(&self) -> bool {
        self.engine_now().is_some()
            && !self.engine_missing()
            && (self.field.is_some() || !self.input_method_external())
    }

    /// For IPC.
    pub fn engine_stage(&self) -> Option<EngineStage> {
        self.engine_now()?;
        Some(match &self.languages.engines.stage {
            _ if self.engine_missing() => EngineStage::Missing,
            Stage::Off | Stage::GivenUp => EngineStage::Off,
            Stage::Starting(_) => EngineStage::Starting,
            Stage::Ready(_) => EngineStage::Ready,
            Stage::Forgetting(_) => EngineStage::Forgetting,
        })
    }

    /// The list or the language is another: a helper runs from the first time an engine's language
    /// is typed in until no language of the list has an engine.
    pub fn engines_follow(&mut self) {
        let mut with: Vec<Engine> = Vec::new();
        for engine in self.languages.sources().iter().filter_map(engine_of) {
            if !with.contains(&engine) {
                with.push(engine);
            }
        }
        if self.languages.engines.with != with {
            self.compose_flush();
            self.engine_end();
            self.languages.engines.with = with;
        }
        if self.engine_now().is_none() || self.engine_missing() {
            return;
        }
        match &self.languages.engines.stage {
            Stage::Off => self.engine_start(),
            Stage::Ready(_) => {
                self.engine_opened(self.engine_deadline());
            }
            Stage::Starting(_) | Stage::GivenUp | Stage::Forgetting(_) => {}
        }
    }

    /// An engine's language was chosen: what did not work is tried anew.
    pub fn engine_chosen(&mut self) {
        let engines = &mut self.languages.engines;
        engines.refused = None;
        if matches!(engines.stage, Stage::GivenUp) {
            engines.stage = Stage::Off;
            engines.lost.clear();
        }
    }

    fn engine_start(&mut self) {
        let mut start = Start {
            program: subline_ime::program(),
            engines: self.languages.engines.with.clone(),
            ..Start::default()
        };
        // Tests have the engine made up for them, and what it is asked in a file.
        if self.caps.simulated
            && let Some(asked) = std::env::var_os("SUBLINE_IME_FAKE")
        {
            start.fake = true;
            start.env = vec![("SUBLINE_IME_ASKED".into(), asked)];
        }
        let link = match Link::start(&start) {
            Ok(link) => link,
            Err(err) => {
                tracing::warn!(%err, "input engines: subline-ime does not start");
                self.engine_refuse(err.to_string());
                return;
            }
        };
        self.languages.engines.run += 1;
        let run = self.languages.engines.run;
        let source = link.fd().and_then(|fd| {
            let fd = fd.try_clone_to_owned().ok()?;
            self.loop_handle
                .insert_source(
                    Generic::new(fd, Interest::READ, Mode::Level),
                    move |_, _, state| {
                        state.engine_look(run);
                        Ok(PostAction::Continue)
                    },
                )
                .ok()
        });
        let late = Timer::from_duration(START_LIMIT);
        let _ = self.loop_handle.insert_source(late, move |_, _, state| {
            state.engine_look(run);
            TimeoutAction::Drop
        });
        self.languages.engines.stage = Stage::Starting(Running { link, source });
    }

    /// The helper `run` is ready, or is gone.
    fn engine_look(&mut self, run: u64) {
        let engines = &mut self.languages.engines;
        if engines.run != run {
            return;
        }
        let was_ready = matches!(engines.stage, Stage::Ready(_));
        let (Stage::Starting(running) | Stage::Ready(running)) = &mut engines.stage else {
            return;
        };
        match running.link.ready() {
            Ok(true) if !was_ready => {
                engines.stage = match std::mem::take(&mut engines.stage) {
                    Stage::Starting(running) => Stage::Ready(running),
                    other => other,
                };
                self.engine_opened(self.engine_deadline());
            }
            Ok(_) => {}
            Err(lost) => self.engine_lost(lost),
        }
    }

    /// Lets go of the helper, which writes down what it learned and ends by itself.
    fn engine_end(&mut self) {
        let engines = &mut self.languages.engines;
        engines.open = None;
        match std::mem::take(&mut engines.stage) {
            Stage::Starting(running) | Stage::Ready(running) => {
                if let Some(source) = running.source {
                    self.loop_handle.remove(source);
                }
            }
            Stage::Off => {}
            stage @ (Stage::GivenUp | Stage::Forgetting(_)) => engines.stage = stage,
        }
    }

    /// The helper is gone: what was shown is typed, and another is started, unless it goes on so.
    fn engine_lost(&mut self, lost: Lost) {
        tracing::warn!(%lost, "input engines: subline-ime");
        self.engine_end();
        self.engine_leave();
        let now = Instant::now();
        let engines = &mut self.languages.engines;
        engines
            .lost
            .retain(|at| now.duration_since(*at) < LOSSES_WITHIN);
        engines.lost.push(now);
        if engines.lost.len() < LOSSES {
            self.engines_follow();
            return;
        }
        engines.lost.clear();
        engines.stage = Stage::GivenUp;
        self.notes_warn(
            &tr!("engine-title"),
            &tr!("engine-given-up"),
            &tr!("engine-given-up-about"),
        );
        self.osk_board_settle();
    }

    /// The engine of the language now cannot be used, as `why` says: the language types its
    /// layout's letters. Told once.
    fn engine_refuse(&mut self, why: String) {
        let Some(engine) = self.engine_now() else {
            return;
        };
        let language = self.languages.now().language.name.clone();
        let engines = &mut self.languages.engines;
        engines.refused = Some(engine.clone());
        if !engines.told.contains(&engine) {
            let about = match engine.packages() {
                Some(packages) => tr!("engine-missing-packages", why = why, packages = packages),
                None => tr!("engine-missing-about", why = why),
            };
            engines.told.push(engine);
            self.notes_warn(
                &tr!("engine-title"),
                &tr!("engine-missing", language = language),
                &about,
            );
        }
        self.osk_board_settle();
    }

    /// Has the engine of the language now open, learning or not as the place typed into says.
    /// What it composes is not to be broken off for that.
    fn engine_opened(&mut self, deadline: Instant) -> bool {
        let Some(engine) = self.engine_now().filter(|_| !self.engine_missing()) else {
            return false;
        };
        if self.languages_secret() {
            return false;
        }
        let terminal =
            self.field.is_none() && self.text_inputs.content() == Some(Content::Terminal);
        let wanted = (engine, self.settings.flag("keyboard.learn") && !terminal);
        let engines = &mut self.languages.engines;
        let is_open = |(engine, learn): &(Engine, bool)| {
            *engine == wanted.0 && (*learn == wanted.1 || engines.composition.is_some())
        };
        if engines.open.as_ref().is_some_and(is_open) {
            return engines.link().is_some();
        }
        let Some(link) = engines.link() else {
            return false;
        };
        let (engine, learn) = wanted.clone();
        let answer = link.ask(&Request::Open { engine, learn }, deadline);
        let refused = link.trouble().map(str::to_owned);
        match (answer, refused) {
            (Err(lost), _) => {
                self.engine_lost(lost);
                false
            }
            (Ok(_), Some(why)) => {
                tracing::warn!(why, "input engines: {} cannot be used", wanted.0);
                self.languages.engines.open = None;
                self.engine_refuse(why);
                false
            }
            (Ok(_), None) => {
                self.languages.engines.open = Some(wanted);
                true
            }
        }
    }

    /// Nothing when there is no answer: what was composed is typed then as it was shown.
    fn engine_ask(&mut self, request: &Request, deadline: Instant) -> Option<State> {
        let link = self.languages.engines.link()?;
        let answer = link.ask(request, deadline);
        let refused = link.trouble().is_some();
        match answer {
            Ok(_) if refused => {
                self.engine_leave();
                None
            }
            Ok(state) => Some(state),
            Err(lost) => {
                self.engine_lost(lost);
                None
            }
        }
    }

    /// What `ask` asks of an engine shares one deadline: a press is not to wait twice.
    pub fn engine_budget<T>(&mut self, ask: impl FnOnce(&mut Self) -> T) -> T {
        let until = self.engine_deadline();
        let outer = self.languages.engines.until.replace(until);
        let done = ask(self);
        self.languages.engines.until = outer;
        done
    }

    fn engine_deadline(&self) -> Instant {
        let until = self.languages.engines.until;
        until.unwrap_or_else(|| Instant::now() + ANSWER_WITHIN)
    }

    /// `keyboard.learn` went off: a word begun while it was on is typed as it is shown, for the
    /// engine would learn from the rest of it.
    pub fn engine_learn_follow(&mut self) {
        let engines = &self.languages.engines;
        let learning = engines.open.as_ref().is_some_and(|(_, learn)| *learn);
        if engines.is_open() && learning && !self.settings.flag("keyboard.learn") {
            self.compose_flush();
        }
    }

    /// Whether an engine composes what is typed now: never what is or may be a secret.
    fn engine_at_hand(&self) -> bool {
        let told = self.field.is_some() || self.input.keys.field_told == FieldTold::Known;
        told && !self.languages_secret() && self.engine_converts()
    }

    /// Whether the engine took the press, which comes to `key`.
    pub fn engine_press(&mut self, press: &Press, key: Key) -> bool {
        let composing = self.languages.engines.is_open();
        if !self.engine_at_hand() || key.text.is_none() && !composing {
            return false;
        }
        let deadline = self.engine_deadline();
        if !self.engine_opened(deadline) {
            return false;
        }
        let request = match key.text {
            // Of a board's own letters: kana, or its punctuation.
            Some(c) if press.code == 0 && !c.is_ascii() => Request::Text { text: c.into() },
            text => {
                let sym = match text {
                    Some(c) if press.sym.key_char() != text => Keysym::from_char(c),
                    _ => press.sym,
                };
                Request::Key {
                    sym: sym.raw(),
                    shift: press.shift,
                    us: key.us,
                }
            }
        };
        match self.engine_ask(&request, deadline) {
            Some(state) => {
                let handled = state.handled;
                self.engine_show(state);
                handled
            }
            // A letter goes in as it is. Space or Enter was to convert or to insert: sent on, it
            // might send the text off.
            None => key.text.is_none_or(|c| c == ' '),
        }
    }

    /// The key that turns the last kana round.
    pub fn engine_cycle_kana(&mut self) {
        if self.languages.engines.is_open() && self.engine_at_hand() {
            self.engine_tell(&Request::CycleKana);
        }
    }

    /// What the user did with the engine's candidates, if they are still for the place typed into.
    pub fn engine_asked(&mut self, asked: Asked) {
        let here = self.place();
        let composition = self.languages.engines.composition.as_ref();
        if composition.is_some_and(|c| c.place == here) && self.engine_at_hand() {
            self.engine_tell(&match asked {
                Asked::Pick(id) => Request::Select { id },
                Asked::More(count) => Request::More {
                    count: count as u32,
                },
            });
        }
    }

    fn engine_tell(&mut self, request: &Request) {
        if let Some(state) = self.engine_ask(request, self.engine_deadline()) {
            self.engine_show(state);
        }
    }

    fn engine_show(&mut self, state: State) {
        let (text, cursor) = (state.preedit.text(), cursor_of(&state.preedit));
        let place = self.place();
        let composition = &mut self.languages.engines.composition;
        let same = match composition {
            Some(c) => c.text == text && c.cursor == cursor,
            None => text.is_empty(),
        };
        *composition = (!text.is_empty()).then(|| Composition {
            place,
            text: text.clone(),
            cursor: cursor.clone(),
            rest: state.rest,
        });
        if !same || !state.commit.is_empty() {
            self.type_composed(&state.commit, &text, cursor);
        }
        let han = Han::of(&self.languages.now().language.code).unwrap_or(Han::Japanese);
        self.candidates_show(state.candidates, han);
    }

    /// The composition is over, here and in the engine: what to type of it.
    pub fn engine_finish(&mut self) -> Option<String> {
        let composition = self.languages.engines.composition.take()?;
        self.candidates_drop();
        self.engine_ask(&Request::Reset, self.engine_deadline());
        (composition.place == self.place()).then_some(composition.rest)
    }

    /// The composition is typed as it is shown; the engine has nothing of it any more.
    fn engine_leave(&mut self) {
        let Some(composition) = self.languages.engines.composition.take() else {
            return;
        };
        self.candidates_drop();
        if composition.place == self.place() {
            self.type_text(&composition.rest, "");
        }
    }

    /// Forgets what the engines learned, and tells `done`. The helper, which holds it, ends first;
    /// it comes back where an engine is typed with.
    pub fn engines_forget(&mut self, done: Forgot) {
        if let Stage::Forgetting(waiting) = &mut self.languages.engines.stage {
            waiting.push(done);
            return;
        }
        self.compose_flush();
        self.engine_end();
        self.languages.engines.stage = Stage::Forgetting(vec![done]);
        let told = crate::state::to_loop(&self.loop_handle, |state, result| {
            state.engines_forgot(result);
        });
        let program = subline_ime::program();
        let forget = move || {
            let _ = told.send(forget(&program));
        };
        let thread = std::thread::Builder::new().name("ime-forget".into());
        if let Err(err) = thread.spawn(forget) {
            self.engines_forgot(Err(err.to_string()));
        }
    }

    fn engines_forgot(&mut self, result: Result<(), String>) {
        let engines = &mut self.languages.engines;
        if let Stage::Forgetting(waiting) = std::mem::take(&mut engines.stage) {
            for done in waiting {
                done(result.clone());
            }
        }
        self.engines_follow();
    }
}

/// Has the helper delete what was learned, or tells why it did not.
fn forget(program: &std::path::Path) -> Result<(), String> {
    let out = std::process::Command::new(program)
        .arg("--forget")
        .stdin(std::process::Stdio::null())
        .output()
        .map_err(|err| format!("{}: {err}", program.display()))?;
    if out.status.success() {
        return Ok(());
    }
    let said = String::from_utf8_lossy(&out.stderr);
    let last = said.trim().lines().last().unwrap_or_default();
    Err(last
        .strip_prefix("subline-ime: ")
        .unwrap_or(last)
        .to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;
    use subline_ime::Segment;

    #[test]
    fn the_cursor_is_the_part_being_converted() {
        let segment = |text: &str, kind| Segment {
            text: text.into(),
            kind,
        };
        let mut preedit = Preedit {
            segments: vec![
                segment("日本", Kind::Converted),
                segment("語", Kind::Active),
                segment("を", Kind::Converted),
            ],
            cursor: 9,
        };
        assert_eq!(cursor_of(&preedit), 6..9);
        preedit.segments[1].kind = Kind::Converted;
        assert_eq!(cursor_of(&preedit), 9..9);
    }
}
