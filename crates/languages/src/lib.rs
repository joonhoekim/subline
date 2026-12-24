//! The languages subline types: what each one needs (`data/languages.toml`), the session's list of
//! them out of `keyboard.languages` or the system, and the methods that make text of keys without
//! a dictionary.

mod env;
mod hangul;
mod language;
mod rules;
mod sources;
mod vietnamese;

pub use env::Env;
pub use language::{
    EngineMode, Language, MethodId, Reads, Region, Xkb, language, languages, layouts_for,
};
pub use sources::{
    Came, Listed, Problem, Source, Written, entries, find, greeter_sources, listed, setting,
    sources,
};

/// One press, as a method sees it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Key {
    /// What the key at this place types on a US layout.
    pub us: Option<char>,
    /// What the layout in use types with it.
    pub text: Option<char>,
}

/// What one press did: `commit` is final text, `preedit` replaces what was being composed.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Step {
    /// False when the key is not the method's: what was composed is in `commit`, and the caller
    /// lets the key do what it does after that.
    pub taken: bool,
    pub commit: String,
    pub preedit: String,
}

pub trait Method {
    fn key(&mut self, key: Key) -> Step;
    /// Takes the last letter off what is composed; not `taken` when nothing is.
    fn backspace(&mut self) -> Step;
    /// Ends the word and returns what it came to.
    fn flush(&mut self) -> String;
    /// What is being composed, as it is shown.
    fn preedit(&self) -> &str;
}

impl MethodId {
    /// The method, with nothing composed yet; none for the engines, which run elsewhere.
    pub fn start(self) -> Option<Box<dyn Method>> {
        match self {
            Self::Hangul => Some(Box::<hangul::Hangul>::default()),
            Self::Table(id) => rules::table(id).map(|t| Box::new(rules::Word::new(t)) as _),
            Self::Telex => Some(Box::new(vietnamese::Word::new(vietnamese::Style::Telex))),
            Self::Vni => Some(Box::new(vietnamese::Word::new(vietnamese::Style::Vni))),
            Self::Engine(_) => None,
        }
    }

    /// What `key` alone comes to, to be shown on it: none where the layout's own letter says it,
    /// as in Vietnamese.
    pub fn face(self, key: Key) -> Option<String> {
        match self {
            Self::Hangul | Self::Table(_) => {}
            Self::Telex | Self::Vni | Self::Engine(_) => return None,
        }
        let mut method = self.start()?;
        let step = method.key(key);
        let made = step.commit + &step.preedit;
        (step.taken && !made.is_empty() && key.text.is_none_or(|c| !made.chars().eq([c])))
            .then_some(made)
    }
}
