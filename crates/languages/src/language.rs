//! `data/languages.toml`, read once.

use std::{collections::HashMap, fmt, str::FromStr, sync::LazyLock};

use serde::Deserialize;

use crate::rules;

/// A xkb layout and its variant, written "us(dvorak)".
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord, Deserialize)]
#[serde(try_from = "String")]
pub struct Xkb {
    pub layout: String,
    /// Empty for the layout itself.
    pub variant: String,
}

impl Xkb {
    pub fn new(layout: &str, variant: &str) -> Self {
        Self {
            layout: layout.to_owned(),
            variant: variant.to_owned(),
        }
    }

    pub(crate) fn us() -> Self {
        Self::new("us", "")
    }

    /// Whether it types all of a to z without a modifier, so that addresses, passwords and
    /// shortcuts can be typed with it.
    pub fn latin(&self) -> bool {
        let base = Self::new(&self.layout, "");
        if DATA.latin.contains(&base) {
            !DATA.latin_not.contains(self)
        } else {
            DATA.latin_also.contains(self)
        }
    }
}

impl fmt::Display for Xkb {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.layout)?;
        if !self.variant.is_empty() {
            write!(f, "({})", self.variant)?;
        }
        Ok(())
    }
}

impl FromStr for Xkb {
    type Err = String;

    fn from_str(text: &str) -> Result<Self, String> {
        let name = |s: &str| {
            !s.is_empty()
                && s.chars()
                    .all(|c| c.is_ascii_alphanumeric() || "_-".contains(c))
        };
        let (layout, variant) = match text.split_once('(') {
            Some((layout, rest)) => (layout, rest.strip_suffix(')').filter(|v| name(v))),
            None => (text, Some("")),
        };
        match variant {
            Some(variant) if name(layout) => Ok(Self::new(layout, variant)),
            _ => Err(format!("{text:?} is no xkb layout")),
        }
    }
}

impl TryFrom<String> for Xkb {
    type Error = String;

    fn try_from(text: String) -> Result<Self, String> {
        text.parse()
    }
}

/// Which character of a key a method goes by.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Reads {
    /// What the layout in use types.
    Text,
    /// What a US layout types at that place.
    Position,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum MethodId {
    Hangul,
    /// A file of `data/methods`.
    Table(&'static str),
    Telex,
    Vni,
    Engine(EngineMode),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum EngineMode {
    Mozc,
    /// Its schema.
    Rime(&'static str),
}

struct Schema {
    id: &'static str,
    name: &'static str,
    reads: Reads,
}

#[rustfmt::skip]
const SCHEMAS: &[Schema] = &[
    Schema { id: "luna_pinyin_simp", name: "pinyin", reads: Reads::Text },
    Schema { id: "luna_pinyin_tw", name: "pinyin", reads: Reads::Text },
    Schema { id: "bopomofo_tw", name: "bopomofo", reads: Reads::Position },
    Schema { id: "cangjie5", name: "cangjie", reads: Reads::Position },
    Schema { id: "jyut6ping3", name: "jyutping", reads: Reads::Text },
];

impl MethodId {
    /// As the data writes it.
    fn parse(id: &str) -> Option<Self> {
        Some(match id {
            "hangul" => Self::Hangul,
            "telex" => Self::Telex,
            "vni" => Self::Vni,
            "mozc" => Self::Engine(EngineMode::Mozc),
            _ => match SCHEMAS.iter().find(|s| s.id == id) {
                Some(schema) => Self::Engine(EngineMode::Rime(schema.id)),
                None => Self::Table(rules::id(id)?),
            },
        })
    }

    /// As `keyboard.languages` writes it after the language: "vni", "pinyin", "phonetic".
    pub fn name(self) -> &'static str {
        match self {
            Self::Hangul => "hangul",
            Self::Table(id) => id.split_once('-').map_or(id, |(_, name)| name),
            Self::Telex => "telex",
            Self::Vni => "vni",
            Self::Engine(EngineMode::Mozc) => "mozc",
            Self::Engine(EngineMode::Rime(id)) => {
                SCHEMAS.iter().find(|s| s.id == id).map_or(id, |s| s.name)
            }
        }
    }

    pub fn reads(self) -> Reads {
        match self {
            Self::Hangul => Reads::Position,
            Self::Telex | Self::Vni | Self::Engine(EngineMode::Mozc) => Reads::Text,
            Self::Table(id) => rules::table(id).map_or(Reads::Text, |t| t.reads),
            Self::Engine(EngineMode::Rime(id)) => SCHEMAS
                .iter()
                .find(|s| s.id == id)
                .map_or(Reads::Text, |s| s.reads),
        }
    }
}

/// What a language has otherwise in some regions.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Region {
    /// As in a locale: "BR", or a modifier: "latin".
    pub names: Vec<String>,
    pub layout: Option<Xkb>,
    pub method: Option<MethodId>,
    pub compose: Option<String>,
    pub zones: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Language {
    /// As `keyboard.languages` writes it: "ko", "zh-Hans".
    pub code: String,
    /// ISO 639-2, as xkeyboard-config has it.
    pub iso639: String,
    /// In the language itself.
    pub name: String,
    pub english: String,
    pub korean: String,
    /// For the bar: "한", "A".
    pub short: String,
    /// Letters a font for the language has.
    pub sample: String,
    /// ISO 15924.
    pub script: String,
    pub rtl: bool,
    /// Where none is written.
    pub layout: Xkb,
    /// Others it is typed with.
    pub layouts: Vec<Xkb>,
    /// Where none is written; none: the layout is enough.
    pub method: Option<MethodId>,
    /// Every one, the default first.
    pub methods: Vec<MethodId>,
    /// On-screen boards for them besides those named after it, the default first.
    pub boards: Vec<String>,
    pub regions: Vec<Region>,
    /// Locales that mean this language and do not begin with its code.
    pub locales: Vec<String>,
    /// Time zones of countries that write it.
    pub zones: Vec<String>,
    /// The locale whose Compose table it uses.
    pub compose: String,
    /// Someone who writes it has tried it.
    pub reviewed: bool,
}

impl Language {
    /// By the name `keyboard.languages` has for it.
    pub fn method_named(&self, name: &str) -> Option<MethodId> {
        self.methods.iter().copied().find(|m| m.name() == name)
    }

    /// The layouts the data has for it: the default first.
    pub(crate) fn known_layouts(&self) -> impl Iterator<Item = &Xkb> {
        [&self.layout]
            .into_iter()
            .chain(&self.layouts)
            .chain(self.regions.iter().filter_map(|r| r.layout.as_ref()))
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct File {
    version: u32,
    latin: Vec<Xkb>,
    latin_not: Vec<Xkb>,
    latin_also: Vec<Xkb>,
    zone_aliases: HashMap<String, String>,
    language: Vec<Row>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Row {
    code: String,
    iso639: String,
    name: String,
    english: String,
    korean: String,
    short: String,
    sample: String,
    script: String,
    layout: Xkb,
    #[serde(default)]
    layouts: Vec<Xkb>,
    #[serde(default)]
    methods: Vec<String>,
    #[serde(default)]
    boards: Vec<String>,
    #[serde(default)]
    optional: Vec<String>,
    #[serde(default)]
    region: Vec<RegionRow>,
    #[serde(default)]
    locales: Vec<String>,
    #[serde(default)]
    zones: Vec<String>,
    #[serde(default = "most_compose")]
    compose: String,
    #[serde(default)]
    reviewed: bool,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RegionRow {
    names: Vec<String>,
    layout: Option<Xkb>,
    method: Option<String>,
    compose: Option<String>,
    #[serde(default)]
    zones: Vec<String>,
}

fn most_compose() -> String {
    "en_US.UTF-8".to_owned()
}

struct Data {
    latin: Vec<Xkb>,
    latin_not: Vec<Xkb>,
    latin_also: Vec<Xkb>,
    zone_aliases: HashMap<String, String>,
    languages: Vec<Language>,
}

// Built in: a method the data names and nobody has fails every test that reads it.
static DATA: LazyLock<Data> = LazyLock::new(|| {
    let file: File =
        toml::from_str(include_str!("../data/languages.toml")).expect("the built-in languages");
    assert_eq!(file.version, 1);
    Data {
        latin: file.latin,
        latin_not: file.latin_not,
        latin_also: file.latin_also,
        zone_aliases: file.zone_aliases,
        languages: file.language.into_iter().map(Language::from).collect(),
    }
});

fn method(id: &str) -> MethodId {
    MethodId::parse(id).unwrap_or_else(|| panic!("no method {id:?}"))
}

impl From<Row> for Language {
    fn from(row: Row) -> Self {
        let regions = row.region.into_iter().map(|r| Region {
            names: r.names,
            layout: r.layout,
            method: r.method.as_deref().map(method),
            compose: r.compose,
            zones: r.zones,
        });
        Self {
            rtl: matches!(row.script.as_str(), "Arab" | "Hebr"),
            method: row.methods.first().map(|m| method(m)),
            methods: row
                .methods
                .iter()
                .chain(&row.optional)
                .map(|m| method(m))
                .collect(),
            boards: row.boards,
            regions: regions.collect(),
            code: row.code,
            iso639: row.iso639,
            name: row.name,
            english: row.english,
            korean: row.korean,
            short: row.short,
            sample: row.sample,
            script: row.script,
            layout: row.layout,
            layouts: row.layouts,
            locales: row.locales,
            zones: row.zones,
            compose: row.compose,
            reviewed: row.reviewed,
        }
    }
}

pub fn languages() -> &'static [Language] {
    &DATA.languages
}

pub fn language(code: &str) -> Option<&'static Language> {
    languages().iter().find(|l| l.code == code)
}

/// Every layout this machine has for a language: the default, the data's others, then those
/// xkeyboard-config lists for it.
pub fn layouts_for(code: &str) -> Vec<Xkb> {
    let Some(language) = language(code) else {
        return Vec::new();
    };
    let listed = subline_desktop::xkb::listed();
    let mut out: Vec<Xkb> = Vec::new();
    let known = language
        .known_layouts()
        .filter(|x| subline_desktop::xkb::exists(&x.layout, &x.variant))
        .cloned();
    let theirs = listed
        .iter()
        .filter(|l| l.languages.contains(&language.iso639))
        .map(|l| Xkb::new(&l.layout.name, &l.layout.variant));
    for xkb in known.chain(theirs) {
        if !out.contains(&xkb) {
            out.push(xkb);
        }
    }
    out
}

/// A language and, where the locale or zone says one, the region of it.
#[derive(Clone, Copy)]
pub(crate) struct Place {
    pub(crate) language: &'static Language,
    pub(crate) region: Option<&'static Region>,
}

/// `ko_KR.UTF-8`, `sr_RS@latin`, `zh-Hant-HK`: the longest beginning that a language goes by.
pub(crate) fn by_locale(locale: &str) -> Option<Place> {
    let (locale, modifier) = locale.split_once('@').unwrap_or((locale, ""));
    let name = locale.split('.').next()?.replace('-', "_");
    let parts: Vec<&str> = name.split('_').collect();
    let language = (1..=parts.len()).rev().find_map(|n| {
        let name = parts[..n].join("_");
        let is = |other: &str| other.replace('-', "_").eq_ignore_ascii_case(&name);
        languages()
            .iter()
            .find(|l| is(&l.code) || l.locales.iter().any(|o| is(o)))
    })?;
    let region = language.regions.iter().find(|r| {
        r.names
            .iter()
            .any(|n| n == modifier || parts[1..].contains(&n.as_str()))
    });
    Some(Place { language, region })
}

/// `Asia/Seoul`, or an old name of it (`ROK`).
pub(crate) fn by_zone(zone: &str) -> Option<Place> {
    let zone = DATA.zone_aliases.get(zone).map_or(zone, String::as_str);
    let has = |zones: &[String]| zones.iter().any(|z| z == zone);
    languages().iter().find_map(|language| {
        let region = language.regions.iter().find(|r| has(&r.zones));
        (region.is_some() || has(&language.zones)).then_some(Place { language, region })
    })
}
