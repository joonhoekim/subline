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

    /// Without the layout, and without the method where it is the language's default.
    fn short(&self) -> String {
        if self.method == self.language.method {
            self.language.code.clone()
        } else {
            self.with_method()
        }
    }

    fn with_method(&self) -> String {
        let method = self.method.map_or(NO_METHOD, MethodId::name);
        format!("{}:{method}", self.language.code)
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

/// An entry before its layout is known.
struct Wanted {
    entry: String,
    language: &'static Language,
    method: Option<MethodId>,
    /// Written, or the region's or the system's.
    layout: Option<Xkb>,
}

impl Wanted {
    fn parse(entry: &str, env: &Env, problems: &mut Vec<Problem>) -> Option<Self> {
        let named = || entry.to_owned();
        let (rest, layout) = match entry.split_once('@') {
            Some((rest, layout)) => (rest, Some(layout.trim().parse::<Xkb>())),
            None => (entry, None),
        };
        let (code, method) = match rest.split_once(':') {
            Some((code, method)) => (code.trim(), Some(method.trim())),
            None => (rest.trim(), None),
        };
        let Ok(layout) = layout.transpose() else {
            problems.push(Problem::Syntax { entry: named() });
            return None;
        };
        if code.is_empty() || method == Some("") {
            problems.push(Problem::Syntax { entry: named() });
            return None;
        }
        let Some(language) = language(code) else {
            problems.push(Problem::Language { entry: named() });
            return None;
        };
        let method = match method {
            None => language.method,
            Some(NO_METHOD) => None,
            Some(name) => match language.method_named(name) {
                Some(method) => Some(method),
                None => {
                    problems.push(Problem::Method { entry: named() });
                    return None;
                }
            },
        };
        let layout = layout.filter(|layout| {
            let exists = (env.exists)(layout);
            if !exists {
                problems.push(Problem::Layout {
                    entry: named(),
                    layout: layout.clone(),
                });
            }
            exists
        });
        Some(Self {
            entry: named(),
            language,
            method,
            layout,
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
    let mut problems = Vec::new();
    let mut wanted: Vec<Wanted> = setting
        .split(',')
        .map(str::trim)
        .filter(|entry| !entry.is_empty())
        .filter_map(|entry| Wanted::parse(entry, env, &mut problems))
        .collect();
    if setting.trim().is_empty() {
        wanted = automatic(env);
    }
    let sources = resolve(&wanted, env, &mut problems);
    (sources, problems)
}

/// For the login screen, which has the system to go by and no methods: the automatic list's
/// layouts, plain `us` last unless it is there already.
pub fn greeter_sources(env: &Env) -> Vec<Source> {
    let mut sources = resolve(&automatic(env), env, &mut Vec::new());
    sources.retain(|s| s.method.is_none());
    if let Some(en) = language("en")
        && sources.iter().all(|s| s.layout != Xkb::us())
    {
        sources.truncate(MOST_LAYOUTS - 1);
        sources.push(Source::new(en, None, Xkb::us()));
    }
    name(&mut sources);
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
fn first_latin(wanted: &[Wanted], env: &Env) -> Xkb {
    wanted
        .iter()
        .map(|w| w.own_layout(env))
        .chain(env.layouts.iter().filter(|x| (env.exists)(x)).cloned())
        .find(Xkb::latin)
        .unwrap_or_else(Xkb::us)
}

fn resolve(wanted: &[Wanted], env: &Env, problems: &mut Vec<Problem>) -> Vec<Source> {
    let latin = first_latin(wanted, env);
    let english = language("en").map(|en| Source::new(en, None, latin.clone()));
    let follow = |w: &Wanted| match w.method.map(MethodId::reads) {
        Some(Reads::Text) if w.layout.is_none() => latin.clone(),
        Some(Reads::Text | Reads::Position) | None => w.own_layout(env),
    };
    let fit = |reserved: Option<&Source>| {
        let mut layouts: Vec<Xkb> = reserved.map(|s| s.layout.clone()).into_iter().collect();
        let (mut fitting, mut refused): (Vec<Source>, _) = (Vec::new(), Vec::new());
        for w in wanted {
            let source = Source::new(w.language, w.method, follow(w));
            if fitting.contains(&source) {
                continue;
            }
            if !layouts.contains(&source.layout) {
                if layouts.len() == MOST_LAYOUTS {
                    refused.push(Problem::TooMany {
                        entry: w.entry.clone(),
                    });
                    continue;
                }
                layouts.push(source.layout.clone());
            }
            fitting.push(source);
        }
        (fitting, refused)
    };
    let (mut sources, mut refused) = fit(None);
    if !sources.iter().any(Source::types_latin) {
        (sources, refused) = fit(english.as_ref());
        if !sources.iter().any(Source::types_latin) {
            sources.extend(english);
        }
    }
    problems.append(&mut refused);
    name(&mut sources);
    sources
}

/// Gives each source its id.
fn name(sources: &mut [Source]) {
    for i in 0..sources.len() {
        let short = sources[i].short();
        let taken = sources[..i].iter().any(|s| s.id == short);
        sources[i].id = if taken {
            format!("{short}@{}", sources[i].layout)
        } else {
            short
        };
    }
}
