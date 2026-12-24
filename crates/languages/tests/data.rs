//! `data/languages.toml` is of one piece.

use std::collections::BTreeSet;

use subline_languages::{EngineMode, MethodId, languages};

#[test]
fn every_language_is_whole_and_no_two_look_the_same() {
    let (mut codes, mut shorts, mut names) = (BTreeSet::new(), BTreeSet::new(), BTreeSet::new());
    for l in languages() {
        assert!(codes.insert(&l.code), "{} twice", l.code);
        assert!(shorts.insert(&l.short), "{}: {} is taken", l.code, l.short);
        assert!(names.insert(&l.name), "{}: {} is taken", l.code, l.name);
        assert!(names.insert(&l.korean) || l.code == "ko", "{}", l.korean);
        assert!(!l.sample.is_empty() && !l.english.is_empty(), "{}", l.code);
        assert!(!l.korean.is_empty(), "{}", l.code);
        assert_eq!((l.iso639.len(), l.script.len()), (3, 4), "{}", l.code);
        let methods: BTreeSet<&str> = l.methods.iter().map(|m| m.name()).collect();
        assert_eq!(methods.len(), l.methods.len(), "{}: a name twice", l.code);
        assert!(!methods.contains("none"));
        assert!(l.regions.iter().all(|r| !r.names.is_empty()), "{}", l.code);
    }
    assert_eq!(codes.len(), 93);
}

#[test]
fn a_zone_is_one_languages() {
    let mut zones = BTreeSet::new();
    for l in languages() {
        for zone in l
            .zones
            .iter()
            .chain(l.regions.iter().flat_map(|r| &r.zones))
        {
            assert!(zones.insert(zone), "{zone} twice");
        }
    }
}

#[test]
fn only_what_was_tried_is_reviewed() {
    let reviewed: Vec<&str> = languages()
        .iter()
        .filter(|l| l.reviewed)
        .map(|l| l.code.as_str())
        .collect();
    assert_eq!(reviewed, ["en", "ko"]);
}

#[test]
fn the_engines_languages() {
    let engine = |code: &str| {
        let language = subline_languages::language(code).unwrap();
        language
            .methods
            .iter()
            .map(|m| (*m, m.name()))
            .collect::<Vec<_>>()
    };
    let rime = |id| MethodId::Engine(EngineMode::Rime(id));
    assert_eq!(engine("ja"), [(MethodId::Engine(EngineMode::Mozc), "mozc")]);
    assert_eq!(engine("zh-Hans"), [(rime("luna_pinyin_simp"), "pinyin")]);
    assert_eq!(
        engine("zh-Hant"),
        [
            (rime("bopomofo_tw"), "bopomofo"),
            (rime("luna_pinyin_tw"), "pinyin"),
            (rime("cangjie5"), "cangjie")
        ]
    );
    assert_eq!(engine("yue"), [(rime("jyut6ping3"), "jyutping")]);
}
