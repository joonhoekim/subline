//! The session's input languages, out of `keyboard.languages` or, where it is empty, the system.

use std::fmt;

use crate::{
    Env, Language, MethodId, Reads, Xkb,
    language::{Place, by_locale, by_zone, language, languages},
};

/// As many groups as a xkb keymap has.
const MOST_LAYOUTS: usize = 4;

/// The method's place in an entry, for a language typed with the layout alone where it has a
/// default method.
const NO_METHOD: &str = "none";

/// One input language: what is typed, how, and on which layout.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Source {
    pub language: &'static Language,
    /// None: the layout's own letters.
    pub method: Option<MethodId>,
    pub layout: Xkb,
    /// `ko`, `vi:vni`; with the layout where another source would have the same. Another source
    /// added after this one does not change it.
    pub id: String,
}

impl Source {
    fn new(language: &'static Language, method: Option<MethodId>, layout: Xkb) -> Self {
        Self {
            language,
            method,
            layout,
            id: String::new(),
        }
    }

    /// Its letters are Latin ones and need no method.
    pub fn types_latin(&self) -> bool {
        self.method.is_none() && self.layout.latin()
    }

    /// The locale whose Compose table its dead keys use.
    pub fn compose(&self) -> &'static str {
        let here = |r: &&crate::Region| r.layout.as_ref() == Some(&self.layout);
        self.language
            .regions
            .iter()
            .filter(here)
            .find_map(|r| r.compose.as_deref())
            .unwrap_or(&self.language.compose)
    }

    fn short(&self) -> String {
        self.language.entry(self.method, None)
    }

    fn with_method(&self) -> String {
        self.language.with_method(self.method)
    }

    fn answers_to(&self, name: &str) -> bool {
        let (code, layout) = (&self.language.code, &self.layout);
        let method = self.with_method();
        name == code
            || name == method
            || name == format!("{code}@{layout}")
            || name == format!("{method}@{layout}")
    }
}

impl Language {
    /// How `keyboard.languages` writes it: without the method where it is the default, and with a
    /// layout only where one is chosen.
    pub fn entry(&self, method: Option<MethodId>, layout: Option<&Xkb>) -> String {
        let mut entry = if method == self.method {
            self.code.clone()
        } else {
            self.with_method(method)
        };
        if let Some(layout) = layout {
            entry += &format!("@{layout}");
        }
        entry
    }

    fn with_method(&self, method: Option<MethodId>) -> String {
        format!("{}:{}", self.code, method.map_or(NO_METHOD, MethodId::name))
    }
}

/// An entry that could not be followed as it is written.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Problem {
    /// Not `code[:method][@layout(variant)]`.
    Syntax { entry: String },
    /// No such language.
    Language { entry: String },
    /// The language has no such method.
    Method { entry: String },
    /// The machine has no such layout; the language's own is used.
    Layout { entry: String, layout: Xkb },
    /// It would need a fifth layout.
    TooMany { entry: String },
}

impl fmt::Display for Problem {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Syntax { entry } => write!(f, "{entry:?} is not code:method@layout"),
            Self::Language { entry } => write!(f, "{entry:?}: no such language"),
            Self::Method { entry } => write!(f, "{entry:?}: the language has no such method"),
            Self::Layout { entry, layout } => write!(f, "{entry:?}: no xkb layout {layout}"),
            Self::TooMany { entry } => {
                write!(
                    f,
                    "{entry:?} left out: xkb has {MOST_LAYOUTS} layouts at most"
                )
            }
        }
    }
}

/// One of the list, as the settings app shows it to be changed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Listed {
    /// As written; none where nothing is: the automatic list, and English that comes by itself.
    pub entry: Option<String>,
    pub came: Came,
}

/// What an entry came to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Came {
    Used {
        source: Source,
        layout: Written,
    },
    /// English after a list that types no Latin letters.
    ByItself(Source),
    /// The same as one before it.
    Twice,
    Refused(Problem),
}

/// What an entry says of its layout.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Written {
    Nothing,
    Chosen,
    /// One the machine does not have.
    Missing(Xkb),
}

impl Listed {
    pub fn source(&self) -> Option<&Source> {
        match &self.came {
            Came::Used { source, .. } | Came::ByItself(source) => Some(source),
            Came::Twice | Came::Refused(_) => None,
        }
    }
}

/// An entry before its layout is known.
struct Wanted {
    entry: String,
    language: &'static Language,
    method: Option<MethodId>,
    /// Written, or the region's or the system's.
    layout: Option<Xkb>,
    /// Written, and not on this machine.
    missing: Option<Xkb>,
}

impl Wanted {
    fn parse(entry: &str, env: &Env) -> Result<Self, Problem> {
        let named = || entry.to_owned();
        let (rest, layout) = match entry.split_once('@') {
            Some((rest, layout)) => (rest, Some(layout.trim().parse::<Xkb>())),
            None => (entry, None),
        };
        let (code, method) = match rest.split_once(':') {
            Some((code, method)) => (code.trim(), Some(method.trim())),
            None => (rest.trim(), None),
        };
        let layout = layout
            .transpose()
            .map_err(|_| Problem::Syntax { entry: named() })?;
        if code.is_empty() || method == Some("") {
            return Err(Problem::Syntax { entry: named() });
        }
        let language = language(code).ok_or_else(|| Problem::Language { entry: named() })?;
        let method = match method {
            None => language.method,
            Some(NO_METHOD) => None,
            Some(name) => Some(
                language
                    .method_named(name)
                    .ok_or_else(|| Problem::Method { entry: named() })?,
            ),
        };
        let (layout, missing) = match layout {
            Some(layout) if (env.exists)(&layout) => (Some(layout), None),
            missing => (None, missing),
        };
        Ok(Self {
            entry: named(),
            language,
            method,
            layout,
            missing,
        })
    }

    /// The layout it has whatever else is in the list.
    fn own_layout(&self, env: &Env) -> Xkb {
        self.layout
            .iter()
            .chain(self.language.known_layouts())
            .find(|x| (env.exists)(x))
            .cloned()
            .unwrap_or_else(Xkb::us)
    }
}

/// The list `keyboard.languages` asks for, with what could not be followed of it. Never empty, and
/// something in it always types Latin letters.
pub fn sources(setting: &str, env: &Env) -> (Vec<Source>, Vec<Problem>) {
    let (mut sources, mut problems) = (Vec::new(), Vec::new());
    for Listed { entry, came } in listed(setting, env) {
        match came {
            Came::Used { source, layout } => {
                if let (Written::Missing(layout), Some(entry)) = (layout, entry) {
                    problems.push(Problem::Layout { entry, layout });
                }
                sources.push(source);
            }
            Came::ByItself(source) => sources.push(source),
            Came::Twice => {}
            Came::Refused(problem) => problems.push(problem),
        }
    }
    (sources, problems)
}

/// The same list entry by entry, those that came to nothing in their places.
pub fn listed(setting: &str, env: &Env) -> Vec<Listed> {
    let automatic = setting.trim().is_empty();
    let read: Vec<Result<Wanted, Problem>> = if automatic {
        self::automatic(env).into_iter().map(Ok).collect()
    } else {
        entries(setting)
            .map(|entry| Wanted::parse(entry, env))
            .collect()
    };
    let wanted: Vec<&Wanted> = read.iter().flatten().collect();
    let (placed, english) = resolve(&wanted, env);
    let mut placed = placed.into_iter();
    let mut list: Vec<Listed> = Vec::new();
    for (read, entry) in read
        .iter()
        .zip(entries(setting).map(Some).chain(std::iter::repeat(None)))
    {
        let came = match read {
            Err(problem) => Came::Refused(problem.clone()),
            Ok(wanted) => match placed.next() {
                Some(Placed::At(source)) => Came::Used {
                    source,
                    layout: match (&wanted.missing, &wanted.layout) {
                        (Some(missing), _) => Written::Missing(missing.clone()),
                        (None, Some(_)) if !automatic => Written::Chosen,
                        (None, Some(_) | None) => Written::Nothing,
                    },
                },
                Some(Placed::Twice) => Came::Twice,
                Some(Placed::TooMany) | None => Came::Refused(Problem::TooMany {
                    entry: wanted.entry.clone(),
                }),
            },
        };
        list.push(Listed {
            entry: entry.map(str::to_owned),
            came,
        });
    }
    list.extend(english.map(|source| Listed {
        entry: None,
        came: Came::ByItself(source),
    }));
    let mut before: Vec<String> = Vec::new();
    for one in &mut list {
        if let Came::Used { source, .. } | Came::ByItself(source) = &mut one.came {
            source.id = id(source, &before);
            before.push(source.id.clone());
        }
    }
    list
}

/// What `keyboard.languages` has between its commas.
pub fn entries(setting: &str) -> impl Iterator<Item = &str> {
    setting.split(',').map(str::trim).filter(|e| !e.is_empty())
}

/// For the login screen, which has the system to go by and no methods: the automatic list's
/// layouts, plain `us` last unless it is there already.
pub fn greeter_sources(env: &Env) -> Vec<Source> {
    let mut sources = sources("", env).0;
    sources.retain(|s| s.method.is_none());
    if let Some(en) = language("en")
        && sources.iter().all(|s| s.layout != Xkb::us())
    {
        sources.truncate(MOST_LAYOUTS - 1);
        sources.push(Source::new(en, None, Xkb::us()));
    }
    for i in 0..sources.len() {
        let before: Vec<String> = sources[..i].iter().map(|s| s.id.clone()).collect();
        sources[i].id = id(&sources[i], &before);
    }
    sources
}

/// The source of that id, or the only one a shorter or longer way to write it means: `vi` for
/// `vi:vni`, if no other Vietnamese is in the list.
pub fn find<'a>(sources: &'a [Source], name: &str) -> Option<&'a Source> {
    sources.iter().find(|s| s.id == name).or_else(|| {
        let mut named = sources.iter().filter(|s| s.answers_to(name));
        named.next().filter(|_| named.next().is_none())
    })
}

/// What to write in `keyboard.languages` for this list: a layout only where the list would
/// otherwise come out with another.
pub fn setting(list: &[Source], env: &Env) -> String {
    let whole = |s: &Source| format!("{}@{}", s.short(), s.layout);
    let mut entries: Vec<String> = list.iter().map(whole).collect();
    for (i, source) in list.iter().enumerate() {
        let written = std::mem::replace(&mut entries[i], source.short());
        if sources(&entries.join(", "), env).0 != list {
            entries[i] = written;
        }
    }
    entries.join(", ")
}

/// From the user's or the system's language, then the time zone's, on the system's layouts.
fn automatic(env: &Env) -> Vec<Wanted> {
    let locale = env.language.as_deref().or(env.locale.as_deref());
    let first = locale.and_then(by_locale).or_else(|| by_locale("en"));
    let zone = env.zone.as_deref().and_then(by_zone);
    let zone = zone.filter(|z| first.is_none_or(|f| f.language.code != z.language.code));
    let system: Vec<&Xkb> = env.layouts.iter().filter(|x| (env.exists)(x)).collect();
    first
        .into_iter()
        .chain(zone)
        .map(|place| wanted_there(place, &system))
        .collect()
}

fn wanted_there(place: Place, system: &[&Xkb]) -> Wanted {
    let Place { language, region } = place;
    let method = region.and_then(|r| r.method).or(language.method);
    let latin = system.iter().find(|x| x.latin());
    let theirs = system.iter().find(|x| is_for(x, language));
    let system = match method {
        Some(_) => latin,
        None if language.code == "en" => latin,
        None if language.script == "Latn" => theirs.or(latin),
        None => theirs,
    };
    Wanted {
        entry: language.code.clone(),
        language,
        method,
        layout: system
            .map(|x| (*x).clone())
            .or_else(|| region.and_then(|r| r.layout.clone())),
        missing: None,
    }
}

/// Whether a layout is one for `language`: the data has it, or it is a variant of the language's
/// layout and no other language has one of those.
fn is_for(xkb: &Xkb, language: &Language) -> bool {
    let shares = |l: &&Language| l.layout.layout == xkb.layout;
    language.known_layouts().any(|known| known == xkb)
        || (shares(&language) && languages().iter().filter(shares).count() == 1)
}

/// The layout for what follows the list: the first in it that types Latin letters.
fn first_latin(wanted: &[&Wanted], env: &Env) -> Xkb {
    wanted
        .iter()
        .map(|w| w.own_layout(env))
        .chain(env.layouts.iter().filter(|x| (env.exists)(x)).cloned())
        .find(Xkb::latin)
        .unwrap_or_else(Xkb::us)
}

/// Where a wanted language ended up.
enum Placed {
    At(Source),
    Twice,
    TooMany,
}

/// Each of `wanted` in its place, and the English that follows where none of them types Latin
/// letters.
fn resolve(wanted: &[&Wanted], env: &Env) -> (Vec<Placed>, Option<Source>) {
    let latin = first_latin(wanted, env);
    let follow = |w: &Wanted| match w.method.map(MethodId::reads) {
        Some(Reads::Text) if w.layout.is_none() => latin.clone(),
        Some(Reads::Text | Reads::Position) | None => w.own_layout(env),
    };
    let fit = |reserved: Option<&Source>| {
        let mut layouts: Vec<Xkb> = reserved.map(|s| s.layout.clone()).into_iter().collect();
        let mut used: Vec<Source> = Vec::new();
        let placed: Vec<Placed> = wanted
            .iter()
            .map(|w| {
                let source = Source::new(w.language, w.method, follow(w));
                if used.contains(&source) {
                    return Placed::Twice;
                }
                if !layouts.contains(&source.layout) {
                    if layouts.len() == MOST_LAYOUTS {
                        return Placed::TooMany;
                    }
                    layouts.push(source.layout.clone());
                }
                used.push(source.clone());
                Placed::At(source)
            })
            .collect();
        (placed, used.iter().any(Source::types_latin))
    };
    let (placed, latin_typed) = fit(None);
    if latin_typed {
        return (placed, None);
    }
    let english = language("en").map(|en| Source::new(en, None, latin.clone()));
    let (placed, latin_typed) = fit(english.as_ref());
    (placed, english.filter(|_| !latin_typed))
}

/// A source's id after those of the sources before it.
fn id(source: &Source, before: &[String]) -> String {
    let short = source.short();
    if before.contains(&short) {
        format!("{short}@{}", source.layout)
    } else {
        short
    }
}
