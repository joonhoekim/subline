//! The list of input languages as it is changed here: what each change writes in
//! `keyboard.languages`, and which cannot be made. An entry not touched stays as it is written.

use subline_ime::{Engine, Probe};
use subline_languages::{
    Came, EngineMode, Env, Language, Listed, MethodId, Problem, Source, Written, Xkb, listed,
    setting,
};

#[derive(Clone)]
pub struct List {
    env: Env,
    /// The setting, as it is written.
    pub text: String,
    pub automatic: bool,
    pub rows: Vec<Listed>,
    /// What would be written of each row.
    entries: Vec<String>,
}

/// Why a change would lose a language of the list.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Refusal {
    /// A fifth layout.
    TooMany,
    /// Another row is the same.
    Twice,
}

impl List {
    pub fn read(text: &str, env: Env) -> Self {
        let rows = listed(text, &env);
        let sources: Vec<Source> = rows.iter().filter_map(|r| r.source().cloned()).collect();
        let whole = setting(&sources, &env);
        let mut whole = subline_languages::entries(&whole);
        let entries = rows
            .iter()
            .map(|row| {
                let whole = row.source().and_then(|_| whole.next()).unwrap_or_default();
                row.entry.clone().unwrap_or_else(|| whole.to_owned())
            })
            .collect();
        Self {
            env,
            text: text.to_owned(),
            automatic: text.trim().is_empty(),
            rows,
            entries,
        }
    }

    /// The list as it is, written.
    pub fn whole(&self) -> String {
        self.entries.join(", ")
    }

    pub fn entries(&self) -> &[String] {
        &self.entries
    }

    /// The entries without English that comes by itself, unless the whole list does.
    pub fn written(&self) -> Vec<String> {
        let rows = self.rows.iter().zip(&self.entries);
        rows.filter(|(row, _)| self.automatic || row.entry.is_some())
            .map(|(_, entry)| entry.clone())
            .collect()
    }

    pub fn entry(&self, i: usize) -> &str {
        &self.entries[i]
    }

    pub fn moved(&self, i: usize, up: bool) -> String {
        crate::pinned::moved(&self.entries, i, up).join(", ")
    }

    pub fn without(&self, i: usize) -> String {
        let mut entries = self.entries.clone();
        entries.remove(i);
        entries.join(", ")
    }

    /// The list with `entry` in the place of row `i`, or after the last row.
    pub fn with(&self, i: Option<usize>, entry: String) -> Result<String, Refusal> {
        let mut entries = self.entries.clone();
        match i {
            Some(i) => entries[i] = entry,
            None => entries.push(entry),
        }
        self.check(entries.join(", "), Lost::default())
    }

    /// `text`, unless more would be lost in it than is in this list or was in `known`.
    pub fn check(&self, text: String, known: Lost) -> Result<String, Refusal> {
        let after = lost(&listed(&text, &self.env));
        let now = self.lost();
        if after.twice > now.twice.max(known.twice) {
            Err(Refusal::Twice)
        } else if after.too_many > now.too_many.max(known.too_many) {
            Err(Refusal::TooMany)
        } else {
            Ok(text)
        }
    }

    pub fn lost(&self) -> Lost {
        lost(&self.rows)
    }

    /// English would come back by itself: nothing else types Latin letters.
    pub fn needs(&self, i: usize) -> bool {
        let latin = |r: &Listed| r.source().is_some_and(Source::types_latin);
        self.rows[i]
            .source()
            .is_some_and(|s| s.language.code == "en")
            && latin(&self.rows[i])
            && self.rows.iter().filter(|r| latin(r)).count() == 1
    }

    /// An empty setting is the automatic list, not an empty one.
    pub fn can_go(&self, i: usize) -> bool {
        self.rows.len() > 1 && !self.needs(i)
    }

    /// How `language` can be added: with its default method, or else the first that works and is
    /// not in the list.
    pub fn offer(&self, language: &'static Language, engines: &Engines) -> Offer {
        let others = language.methods.iter().copied().map(Some);
        let methods = std::iter::once(language.method)
            .chain(others.filter(|method| *method != language.method));
        let (mut engine, mut there) = (None, None);
        for method in methods {
            if let Some(why) = method.and_then(|m| engines.why_not(m)) {
                engine.get_or_insert(why);
                continue;
            }
            match self.with(None, language.entry(method, None)) {
                Ok(_) => return Offer::Add { method },
                Err(Refusal::Twice) => {
                    there.get_or_insert(method);
                }
                Err(Refusal::TooMany) => {}
            }
        }
        match (there, engine) {
            (Some(method), _) => Offer::Layout { method },
            (None, Some(why)) => Offer::NoEngine(why),
            (None, None) => Offer::TooMany,
        }
    }
}

/// How many entries of a list come to nothing, and why.
#[derive(Debug, Clone, Copy, Default)]
pub struct Lost {
    twice: usize,
    too_many: usize,
}

fn lost(rows: &[Listed]) -> Lost {
    let count = |is: fn(&Came) -> bool| rows.iter().filter(|r| is(&r.came)).count();
    Lost {
        twice: count(|came| *came == Came::Twice),
        too_many: count(|came| matches!(came, Came::Refused(Problem::TooMany { .. }))),
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Offer {
    Add {
        method: Option<MethodId>,
    },
    /// It is in the list with each of its methods: once more only on another layout.
    Layout {
        method: Option<MethodId>,
    },
    TooMany,
    /// None of its methods works, and why the first does not.
    NoEngine(String),
}

/// What `subline-ime --probe` says of the conversion engines.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Engines {
    Asking,
    Known(Vec<Probe>),
    /// It could not be asked.
    Silent(String),
}

impl Engines {
    /// Why `method` cannot be used, as far as is known.
    pub fn why_not(&self, method: MethodId) -> Option<String> {
        let engine = match method {
            MethodId::Hangul | MethodId::Table(_) | MethodId::Telex | MethodId::Vni => return None,
            MethodId::Engine(EngineMode::Mozc) => Engine::Mozc,
            MethodId::Engine(EngineMode::Rime(schema)) => Engine::Rime(schema.to_owned()),
        };
        match self {
            Self::Asking => None,
            Self::Silent(why) => Some(why.clone()),
            Self::Known(probes) => match probes.iter().find(|p| p.engine == engine) {
                Some(probe) => probe.why_not.clone(),
                None => Some(engine.to_string()),
            },
        }
    }
}

/// The layout the row's entry names, if the machine has it.
pub fn chosen_layout(row: &Listed) -> Option<Xkb> {
    match &row.came {
        Came::Used {
            source,
            layout: Written::Chosen,
        } => Some(source.layout.clone()),
        Came::Used { .. } | Came::ByItself(_) | Came::Twice | Came::Refused(_) => None,
    }
}

/// Whether the row says which layout it has: one chosen, or not the language's own.
pub fn names_layout(row: &Listed) -> bool {
    match &row.came {
        Came::Used { source, layout } => match layout {
            Written::Chosen => true,
            Written::Nothing | Written::Missing(_) => {
                source.method.is_none() && source.layout != source.language.layout
            }
        },
        Came::ByItself(source) => source.layout != source.language.layout,
        Came::Twice | Came::Refused(_) => false,
    }
}

/// Noto's font for a language, which the shell looks for first. By the data's ISO 15924 names.
pub fn font(language: &Language) -> &'static str {
    match language.script.as_str() {
        "Arab" => "Noto Sans Arabic",
        "Armn" => "Noto Sans Armenian",
        "Beng" => "Noto Sans Bengali",
        "Deva" => "Noto Sans Devanagari",
        "Ethi" => "Noto Sans Ethiopic",
        "Geor" => "Noto Sans Georgian",
        "Gujr" => "Noto Sans Gujarati",
        "Guru" => "Noto Sans Gurmukhi",
        "Hans" => "Noto Sans CJK SC",
        "Hant" if language.code == "yue" => "Noto Sans CJK HK",
        "Hant" => "Noto Sans CJK TC",
        "Hebr" => "Noto Sans Hebrew",
        "Jpan" => "Noto Sans CJK JP",
        "Khmr" => "Noto Sans Khmer",
        "Knda" => "Noto Sans Kannada",
        "Kore" => "Noto Sans CJK KR",
        "Laoo" => "Noto Sans Lao",
        "Mlym" => "Noto Sans Malayalam",
        "Mymr" => "Noto Sans Myanmar",
        "Orya" => "Noto Sans Oriya",
        "Sinh" => "Noto Sans Sinhala",
        "Taml" => "Noto Sans Tamil",
        "Telu" => "Noto Sans Telugu",
        "Thai" => "Noto Sans Thai",
        "Tibt" => "Noto Serif Tibetan",
        _ => "Noto Sans",
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use subline_languages::{language, languages};

    fn env(locale: &str, zone: &str) -> Env {
        Env {
            language: None,
            locale: Some(locale.to_owned()),
            zone: Some(zone.to_owned()),
            layouts: Vec::new(),
            exists: |xkb| xkb.layout != "nowhere",
        }
    }

    fn list(text: &str) -> List {
        List::read(text, env("ko_KR.UTF-8", "Asia/Seoul"))
    }

    fn known(broken: &[&str]) -> Engines {
        let engines = ["mozc", "rime:luna_pinyin_simp", "rime:luna_pinyin_tw"]
            .into_iter()
            .chain(["rime:bopomofo_tw", "rime:cangjie5", "rime:jyut6ping3"]);
        Engines::Known(
            engines
                .map(|name| Probe {
                    engine: name.parse().unwrap(),
                    why_not: broken.contains(&name).then(|| "no data".to_owned()),
                })
                .collect(),
        )
    }

    fn offer(text: &str, code: &str, engines: &Engines) -> Offer {
        list(text).offer(language(code).unwrap(), engines)
    }

    #[test]
    fn the_first_change_writes_the_automatic_list_out() {
        let auto = list("");
        assert!(auto.automatic);
        assert_eq!(auto.whole(), "ko, en");
        assert_eq!(auto.moved(1, true), "en, ko");
        assert_eq!(auto.with(None, "de".into()).unwrap(), "ko, en, de");
        assert!(!list("ko").automatic);
    }

    #[test]
    fn what_is_not_touched_stays_as_written() {
        let mixed = list("vi:telex, xx,de@nowhere , ko");
        assert_eq!(mixed.moved(3, true), "vi:telex, xx, ko, de@nowhere");
        assert_eq!(mixed.without(1), "vi:telex, de@nowhere, ko");
        assert_eq!(
            mixed.with(Some(0), "vi:vni".into()).unwrap(),
            "vi:vni, xx, de@nowhere, ko"
        );
    }

    #[test]
    fn english_goes_only_when_something_else_types_latin() {
        let by_itself = list("ko");
        assert_eq!(by_itself.rows.len(), 2);
        assert!(by_itself.needs(1) && !by_itself.can_go(1) && by_itself.can_go(0));
        assert!(!list("en, ko").can_go(0));
        assert!(list("en, de").can_go(0));
        assert_eq!(by_itself.without(0), "en", "it is written once shown");
        assert!(!list("de").can_go(0), "nothing left is not a list");
    }

    #[test]
    fn a_fifth_layout_is_refused() {
        let full = list("en, ru, el, he");
        assert_eq!(full.with(None, "ar".into()), Err(Refusal::TooMany));
        assert!(full.with(None, "ko".into()).is_ok(), "on the first's");
        assert!(full.with(Some(3), "ar".into()).is_ok(), "in place of one");
        assert_eq!(offer("en, ru, el, he", "ar", &known(&[])), Offer::TooMany);
        let over = list("en, ru, el, he, ar");
        assert!(
            over.with(None, "ko".into()).is_ok(),
            "one refused before does not count"
        );
    }

    #[test]
    fn the_same_twice_is_refused() {
        assert_eq!(
            list("ko, vi").with(Some(1), "ko:hangul".into()),
            Err(Refusal::Twice)
        );
        assert_eq!(
            list("ko:none, ko").with(Some(0), "ko".into()),
            Err(Refusal::Twice),
            "nor may a row after it become the second"
        );
    }

    #[test]
    fn a_language_is_offered_in_a_way_that_is_new() {
        let all = known(&[]);
        let adds = |text: &str, code: &str| match offer(text, code, &all) {
            Offer::Add { method } => {
                let entry = language(code).unwrap().entry(method, None);
                list(text).with(None, entry).unwrap()
            }
            other => panic!("{other:?}"),
        };
        assert_eq!(adds("en", "vi"), "en, vi");
        assert_eq!(adds("en, vi", "vi"), "en, vi, vi:vni");
        assert_eq!(adds("en, hi", "hi"), "en, hi, hi:phonetic");
        assert_eq!(
            offer("ko", "en", &all),
            Offer::Layout { method: None },
            "English is there, though not written"
        );
    }

    #[test]
    fn a_method_without_its_engine_is_passed_over() {
        let pinyin_only = known(&["mozc", "rime:bopomofo_tw"]);
        assert_eq!(
            offer("en", "ja", &pinyin_only),
            Offer::NoEngine("no data".into())
        );
        let traditional = language("zh-Hant").unwrap();
        assert_eq!(
            offer("en", "zh-Hant", &pinyin_only),
            Offer::Add {
                method: traditional.method_named("pinyin")
            }
        );
        let silent = Engines::Silent("not found".into());
        assert_eq!(
            offer("en", "yue", &silent),
            Offer::NoEngine("not found".into())
        );
        assert!(matches!(offer("en", "ko", &silent), Offer::Add { .. }));
        assert!(matches!(
            offer("en", "ja", &Engines::Asking),
            Offer::Add { .. }
        ));
    }

    #[test]
    fn a_layout_is_named_where_it_is_not_the_languages() {
        let named =
            |text: &str| -> Vec<bool> { list(text).rows.iter().map(names_layout).collect() };
        assert_eq!(named("en, ja, ja@de"), [false, false, true]);
        assert_eq!(named("ko@de"), [true, true], "English on it as well");
    }

    #[test]
    fn a_script_of_its_own_has_a_font() {
        for l in languages() {
            let own = !matches!(l.script.as_str(), "Latn" | "Cyrl" | "Grek");
            assert_eq!(font(l) != "Noto Sans", own, "{}: {}", l.code, l.script);
        }
    }
}
