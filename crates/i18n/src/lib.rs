//! The words the shell and the settings app show, in the session's language. Each crate keeps
//! its own catalog (`i18n/en.ftl`, `i18n/ko.ftl`, Fluent) and names messages with `tr!`.

use std::{
    cell::Cell,
    collections::BTreeSet,
    path::Path,
    sync::{
        OnceLock,
        atomic::{AtomicU8, Ordering},
    },
};

pub use fluent_bundle::{FluentArgs, FluentValue};
use fluent_bundle::{FluentResource, concurrent::FluentBundle};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Lang {
    En,
    Ko,
}

impl Lang {
    pub const ALL: [Lang; 2] = [Lang::En, Lang::Ko];

    /// `ko_KR.UTF-8`, `ko`, `en_US`: the language part; `C` and the unknown are not one.
    pub fn parse(locale: &str) -> Option<Lang> {
        let code = locale.split(['_', '.', '@', '-']).next()?;
        match code {
            "en" => Some(Lang::En),
            "ko" => Some(Lang::Ko),
            _ => None,
        }
    }

    /// As gettext looks: the first of `LANGUAGE`'s list we have, then `LC_ALL`, `LC_MESSAGES`,
    /// `LANG`, the first of those set; English when none is ours.
    pub fn from_env() -> Lang {
        let var = |name| std::env::var(name).ok().filter(|v| !v.is_empty());
        if let Some(lang) = var("LANGUAGE").and_then(|list| list.split(':').find_map(Lang::parse)) {
            return lang;
        }
        ["LC_ALL", "LC_MESSAGES", "LANG"]
            .into_iter()
            .find_map(var)
            .and_then(|l| Lang::parse(&l))
            .unwrap_or(Lang::En)
    }

    /// What `parse` reads back: "en", "ko".
    pub fn code(self) -> &'static str {
        match self {
            Lang::En => "en",
            Lang::Ko => "ko",
        }
    }

    fn index(self) -> usize {
        self as usize
    }
}

thread_local! {
    static OVERRIDE: Cell<Option<Lang>> = const { Cell::new(None) };
}

static CHOSEN: AtomicU8 = AtomicU8::new(0);

/// The language words come in: the one `with_lang` holds on this thread, else the one the
/// person chose in the settings, else the session's.
pub fn lang() -> Lang {
    static SESSION: OnceLock<Lang> = OnceLock::new();
    OVERRIDE
        .get()
        .or_else(chosen)
        .unwrap_or_else(|| *SESSION.get_or_init(Lang::from_env))
}

/// The language the person chose over the session's, or `None` to follow the session.
pub fn choose(lang: Option<Lang>) {
    CHOSEN.store(lang.map_or(0, |l| l.index() as u8 + 1), Ordering::Relaxed);
}

pub fn chosen() -> Option<Lang> {
    Lang::ALL
        .get((CHOSEN.load(Ordering::Relaxed) as usize).checked_sub(1)?)
        .copied()
}

/// Runs `f` with words in `lang` on this thread; for tests that look at words.
pub fn with_lang<R>(lang: Lang, f: impl FnOnce() -> R) -> R {
    let was = OVERRIDE.replace(Some(lang));
    let result = f();
    OVERRIDE.set(was);
    result
}

pub struct Catalog {
    sources: [&'static str; 2],
    bundles: OnceLock<Vec<FluentBundle<FluentResource>>>,
}

impl Catalog {
    pub const fn new(en: &'static str, ko: &'static str) -> Self {
        Self {
            sources: [en, ko],
            bundles: OnceLock::new(),
        }
    }

    fn bundles(&self) -> &[FluentBundle<FluentResource>] {
        self.bundles.get_or_init(|| {
            Lang::ALL
                .iter()
                .map(|&lang| {
                    let id: unic_langid::LanguageIdentifier = match lang {
                        Lang::En => "en",
                        Lang::Ko => "ko",
                    }
                    .parse()
                    .expect("language id");
                    let mut bundle = FluentBundle::new_concurrent(vec![id]);
                    // The isolation marks around arguments would be drawn as boxes.
                    bundle.set_use_isolating(false);
                    let resource = FluentResource::try_new(self.sources[lang.index()].to_owned())
                        .unwrap_or_else(|(res, _)| res);
                    let _ = bundle.add_resource(resource);
                    bundle
                })
                .collect()
        })
    }

    /// `key` in the current language, or in English when that language lacks it, or the key.
    pub fn get(&self, key: &str, args: Option<&FluentArgs>) -> String {
        self.get_in(lang(), key, args)
    }

    pub fn get_in(&self, lang: Lang, key: &str, args: Option<&FluentArgs>) -> String {
        let bundles = self.bundles();
        for bundle in [&bundles[lang.index()], &bundles[Lang::En.index()]] {
            if let Some(pattern) = bundle.get_message(key).and_then(|m| m.value()) {
                let mut errors = Vec::new();
                return bundle
                    .format_pattern(pattern, args, &mut errors)
                    .into_owned();
            }
        }
        key.to_owned()
    }

    /// What is wrong with the catalog against the code under `src`: files that don't parse,
    /// messages one language has and another lacks, keys `tr!` names that no file has, and
    /// messages nothing names. For each crate's test.
    pub fn verify(&self, src: &Path) -> Result<(), Vec<String>> {
        let mut problems = Vec::new();
        let mut keys = Vec::new();
        for lang in Lang::ALL {
            match FluentResource::try_new(self.sources[lang.index()].to_owned()) {
                Ok(resource) => keys.push(message_ids(&resource)),
                Err((resource, errors)) => {
                    problems.push(format!("{lang:?}: {errors:?}"));
                    keys.push(message_ids(&resource));
                }
            }
        }
        for lang in &Lang::ALL[1..] {
            for key in keys[0].difference(&keys[lang.index()]) {
                problems.push(format!("{lang:?} lacks {key}"));
            }
            for key in keys[lang.index()].difference(&keys[0]) {
                problems.push(format!("{lang:?} has {key}, English does not"));
            }
        }
        let mut used = BTreeSet::new();
        names_in(src, &mut used);
        for key in used.difference(&keys[0]) {
            problems.push(format!("no message {key}"));
        }
        for key in keys[0].difference(&used) {
            problems.push(format!("{key} is not used"));
        }
        if problems.is_empty() {
            Ok(())
        } else {
            Err(problems)
        }
    }
}

fn message_ids(resource: &FluentResource) -> BTreeSet<String> {
    resource
        .entries()
        .filter_map(|entry| match entry {
            fluent_syntax::ast::Entry::Message(m) => Some(m.id.name.to_owned()),
            _ => None,
        })
        .collect()
}

/// The keys `tr!("…"` names in the `.rs` files under `dir`.
fn names_in(dir: &Path, keys: &mut BTreeSet<String>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            names_in(&path, keys);
        } else if path.extension().is_some_and(|e| e == "rs") {
            let text = std::fs::read_to_string(&path).unwrap_or_default();
            for (at, _) in text.match_indices("tr!(") {
                if text[..at].ends_with(|c: char| c.is_alphanumeric() || c == '_') {
                    continue;
                }
                let rest = text[at + 4..].trim_start();
                if let Some(rest) = rest.strip_prefix('"')
                    && let Some(end) = rest.find('"')
                {
                    keys.insert(rest[..end].to_owned());
                }
            }
        }
    }
}

/// `tr!("key")`, `tr!("key", n = 3, name = "…")`: the message in the calling crate's catalog,
/// `crate::i18n::CATALOG`, which `catalog!()` makes.
#[macro_export]
#[allow(clippy::crate_in_macro_def)]
macro_rules! tr {
    ($key:literal) => {
        crate::i18n::CATALOG.get($key, None)
    };
    ($key:literal, $($name:ident = $value:expr),+ $(,)?) => {{
        let mut args = $crate::FluentArgs::new();
        $(args.set(stringify!($name), $crate::FluentValue::from($value));)+
        crate::i18n::CATALOG.get($key, Some(&args))
    }};
}

/// The crate's catalog from its `i18n/en.ftl` and `i18n/ko.ftl`, and a test that checks it
/// against the crate's code. Goes in the crate's `i18n` module.
#[macro_export]
macro_rules! catalog {
    () => {
        pub static CATALOG: $crate::Catalog = $crate::Catalog::new(
            include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/i18n/en.ftl")),
            include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/i18n/ko.ftl")),
        );

        #[cfg(test)]
        #[test]
        fn catalog_matches_the_code() {
            let src = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
            if let Err(problems) = CATALOG.verify(&src) {
                panic!("{}", problems.join("\n"));
            }
        }
    };
}

#[cfg(test)]
mod tests {
    use super::*;

    const EN: &str = "hello = Hello, { $name }\nwindows = { $n ->\n    [one] one window\n   *[other] { $n } windows\n}\nonly-en = English\n";
    const KO: &str = "hello = { $name }님, 안녕\nwindows = 창 { $n }개\n";

    #[test]
    fn locales_name_their_language() {
        assert_eq!(Lang::parse("ko_KR.UTF-8"), Some(Lang::Ko));
        assert_eq!(Lang::parse("en_US.UTF-8"), Some(Lang::En));
        assert_eq!(Lang::parse("en"), Some(Lang::En));
        assert_eq!(Lang::parse("C.UTF-8"), None);
        assert_eq!(Lang::parse("de_DE"), None);
    }

    #[test]
    fn words_come_in_the_language_asked_with_english_behind() {
        let catalog = Catalog::new(EN, KO);
        let mut args = FluentArgs::new();
        args.set("name", "준회");
        assert_eq!(
            catalog.get_in(Lang::Ko, "hello", Some(&args)),
            "준회님, 안녕"
        );
        assert_eq!(
            catalog.get_in(Lang::En, "hello", Some(&args)),
            "Hello, 준회"
        );
        assert_eq!(catalog.get_in(Lang::Ko, "only-en", None), "English");
        assert_eq!(catalog.get_in(Lang::Ko, "nothing", None), "nothing");
        let mut args = FluentArgs::new();
        args.set("n", 1);
        assert_eq!(
            catalog.get_in(Lang::En, "windows", Some(&args)),
            "one window"
        );
        args.set("n", 3);
        assert_eq!(
            catalog.get_in(Lang::En, "windows", Some(&args)),
            "3 windows"
        );
        assert_eq!(catalog.get_in(Lang::Ko, "windows", Some(&args)), "창 3개");
    }

    #[test]
    fn a_thread_can_hold_a_language() {
        let catalog = Catalog::new(EN, KO);
        with_lang(Lang::Ko, || {
            assert_eq!(catalog.get("only-en", None), "English")
        });
        assert_eq!(with_lang(Lang::En, lang), Lang::En);
        assert_eq!(with_lang(Lang::Ko, || with_lang(Lang::En, lang)), Lang::En);
        assert_eq!(with_lang(Lang::Ko, lang), Lang::Ko);
    }

    #[test]
    fn a_chosen_language_goes_over_the_session() {
        choose(Some(Lang::Ko));
        assert_eq!(chosen(), Some(Lang::Ko));
        assert_eq!(lang(), Lang::Ko);
        assert_eq!(with_lang(Lang::En, lang), Lang::En);
        choose(Some(Lang::En));
        assert_eq!(lang(), Lang::En);
        choose(None);
        assert_eq!(chosen(), None);
        assert_eq!(lang(), Lang::from_env());
    }

    #[test]
    fn verify_finds_what_is_missing() {
        let dir = std::env::temp_dir().join(format!("subline-i18n-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(
            dir.join("a.rs"),
            "let a = tr!(\"hello\", name = x); let b = tr!( \"gone\"); include_str!(\"x\");",
        )
        .unwrap();
        let problems = Catalog::new(EN, KO).verify(&dir).unwrap_err();
        std::fs::remove_dir_all(&dir).unwrap();
        assert_eq!(
            problems,
            [
                "Ko lacks only-en",
                "no message gone",
                "only-en is not used",
                "windows is not used"
            ]
        );
    }
}
