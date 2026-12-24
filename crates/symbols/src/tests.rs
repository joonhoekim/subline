use std::collections::HashSet;

use crate::haystack::Script;
use crate::table::{Line, lines};
use crate::{Group, Symbol, all, find, of, search};

fn texts(query: &str) -> Vec<&'static str> {
    search(query, &[]).iter().map(|s| s.text).collect()
}

fn first(query: &str) -> &'static str {
    texts(query).first().copied().unwrap_or_default()
}

/// Where `text` comes for `query`.
fn place(query: &str, text: &str) -> usize {
    texts(query)
        .iter()
        .position(|t| *t == text)
        .unwrap_or_else(|| panic!("{query} does not find {text}"))
}

#[test]
fn every_line_is_a_symbol() {
    for line in lines() {
        assert!(Line::read(line).is_some(), "{line}");
    }
    assert_eq!(lines().count(), all().len());
}

#[test]
fn no_symbol_is_there_twice() {
    let mut seen = HashSet::new();
    for symbol in all() {
        assert!(seen.insert(symbol.text), "{}", symbol.text);
    }
}

#[test]
fn every_group_has_symbols_and_they_are_in_order() {
    let grouped: Vec<Symbol> = Group::ALL.iter().flat_map(|&g| of(g)).copied().collect();
    assert_eq!(grouped, all());
    for &group in Group::ALL {
        assert!(!of(group).is_empty(), "{}", group.name());
        assert!(of(group).iter().all(|s| s.group == group));
    }
}

#[test]
fn every_symbol_is_named_in_both_languages() {
    for s in all() {
        assert!(!s.text.is_empty() && !s.en.trim().is_empty(), "{s:?}");
        assert!(!s.ko.trim().is_empty(), "{s:?}");
    }
}

#[test]
fn what_cannot_be_seen_or_is_on_the_keyboard_is_left_out() {
    for s in all().iter().filter(|s| !s.group.emoji()) {
        assert_eq!(s.text.chars().count(), 1, "{s:?}");
        assert!(!s.text.contains(char::is_whitespace), "{s:?}");
        assert!(!s.text.is_ascii() || s.text == "$", "{s:?}");
    }
    for hidden in ["\u{a0}", "\u{ad}", "\u{200b}", "\u{200d}", "\u{2011}"] {
        assert_eq!(find(hidden), None);
    }
    assert!(all().iter().all(|s| !s.text.contains('\u{1f3fd}')));
}

#[test]
fn the_names_written_by_hand_are_in_the_data() {
    let data: Vec<Line> = lines().filter_map(Line::read).collect();
    let names = include_str!("../data/names.txt");
    for line in names
        .lines()
        .filter(|l| !l.is_empty() && !l.starts_with("# "))
    {
        let mut fields = line.split('\t');
        let text = fields.next().unwrap();
        let symbol = data
            .iter()
            .find(|l| l.symbol.text == text)
            .unwrap_or_else(|| panic!("{text} is not in symbols.txt"));
        let name = fields.next().unwrap();
        assert!(name == "-" || symbol.symbol.ko == name, "{line}");
        let known = |more: &str| {
            let names = [symbol.symbol.ko, symbol.symbol.en];
            let keywords = symbol.ko_more.split('|').chain(symbol.en_more.split('|'));
            names
                .into_iter()
                .chain(keywords)
                .any(|k| k.eq_ignore_ascii_case(more))
        };
        for more in fields
            .next()
            .into_iter()
            .flat_map(|f| f.split('|'))
            .filter(|m| !m.is_empty())
        {
            assert!(known(more), "{text} {more}");
        }
        if let Some(english) = fields.next() {
            assert_eq!(symbol.symbol.en, english);
        }
    }
}

#[test]
fn keys_from_the_tables_are_the_composers() {
    let script = Script::new();
    for c in ('가'..='힣').chain('ㄱ'..='ㅣ') {
        let mut keys = String::new();
        script.keys(c, &mut keys);
        assert_eq!(keys, subline_hangul::keys(&c.to_string()));
    }
}

#[test]
fn a_symbol_used_lately_is_found_by_its_text() {
    assert_eq!(find("※").map(|s| s.group), Some(Group::Punctuation));
    assert_eq!(find("❤️").map(|s| s.group), Some(Group::Smileys));
    assert_eq!(find("❤").map(|s| s.group), Some(Group::Shapes));
    assert_eq!(find("없음"), None);
}

#[test]
fn an_empty_query_finds_nothing() {
    assert!(texts("").is_empty());
    assert!(texts("  \t").is_empty());
}

#[test]
fn korean_and_english_names_find_together() {
    assert_eq!(first("당구장"), "※");
    assert_eq!(first("루트"), "√");
    assert_eq!(first("제곱미터"), "㎡");
    assert_eq!(first("평방미터"), "㎡");
    assert_eq!(first("주식회사"), "㈜");
    assert_eq!(first("섭씨"), "℃");
    assert_eq!(first("인치"), "″");
    assert_eq!(first("m2"), "㎡");
    assert_eq!(first("square root"), "√");
    for (query, text) in [
        ("가운데점", "·"),
        ("꺾쇠", "「"),
        ("네모", "■"),
        ("동그라미", "○"),
        ("엔터", "⏎"),
        ("별", "★"),
        ("체크", "✓"),
    ] {
        assert!(
            place(query, text) < 12,
            "{query} {text}: {:?}",
            texts(query)
        );
    }
}

#[test]
fn case_does_not_matter() {
    assert_eq!(texts("HEART"), texts("heart"));
    assert_eq!(first("KM"), "㎞");
}

#[test]
fn every_word_has_to_be_found() {
    let hearts = texts("하트 빨간색");
    assert_eq!(hearts[0], "❤️");
    assert!(!hearts.contains(&"💙"));
    assert!(texts("화살표 없는말").is_empty());
    assert!(texts("화살표 right").contains(&"→"));
}

#[test]
fn spaces_in_a_name_may_be_left_out() {
    assert_eq!(first("오른쪽화살표"), first("오른쪽 화살표"));
}

#[test]
fn a_syllable_not_finished_yet_finds() {
    for query in ["화사", "화살ㅍ", "하ㅌ", "핱"] {
        assert!(!texts(query).is_empty(), "{query}");
    }
    assert!(texts("화살ㅍ").contains(&"→"));
    assert!(texts("화사").contains(&"→"));
    assert!(texts("핱").contains(&"♥"));
    assert!(texts("하ㅌ").contains(&"♥"));
}

#[test]
fn the_other_layout_finds() {
    assert!(texts("ghktkf").contains(&"→"));
    assert_eq!(texts("ghktkfvy"), texts("화살표"));
    assert!(texts("ㅗㄷㅁㄱㅅ").contains(&"♥"));
    // "do" is 애 and "go" is 해: English that short stays English.
    assert!(!texts("go").contains(&"☀️"));
}

#[test]
fn initial_consonants_find() {
    assert!(texts("ㅎㅅㅍ").contains(&"→"));
    assert!(place("ㅇㄹㅉㅎㅅㅍ", "→") < 3);
    assert_eq!(first("ㅇㄹㅉ ㅎㅅㅍ"), first("ㅇㄹㅉㅎㅅㅍ"));
    assert!(texts("ㄷㄱㅈ").contains(&"※"));
    // A composer that joins ㄱ and ㅅ.
    assert_eq!(texts("ㄳ"), texts("ㄱㅅ"));
    // One consonant is only looked for as it is written.
    assert_eq!(first("ㄱ"), "㈀");
    assert!(texts("ㄱ").len() < 20);
}

#[test]
fn a_code_point_or_the_symbol_itself_finds_it() {
    for query in ["U+203B", "u+203b", "203b", "203B", "※", " ※ "] {
        assert_eq!(first(query), "※", "{query}");
    }
    assert_eq!(first("1f600"), "😀");
    assert_eq!(first("U+2764"), "❤");
    assert_eq!(first("👍🏽"), "👍");
    assert_eq!(texts("❤")[..2], ["❤", "❤️"]);
    assert_ne!(first("203"), "※");
    assert!(texts("U+").is_empty() && texts("U+D800").is_empty());
    assert!(texts("U+FFFFFFFFFF").is_empty());
}

#[test]
fn better_matches_come_first() {
    let ranked = texts("하트");
    let at = |text| ranked.iter().position(|t| *t == text).unwrap();
    // The name, the start of a name, a keyword, the start of a word.
    assert!(place("원", "₩") < 2 && place("원", "○") < 2);
    assert!(place("원", "🐒") < place("원", "●"));
    assert!(at("♥") < at("♡"));
    // As good, a character comes before an emoji.
    assert!(place("화살표", "→") < place("화살표", "📲"));
    assert!(at("♥") < at("❤️"));
    assert!(place("star", "⭐") < place("star", "🌟"));
    // The middle of a word is last.
    assert!(place("파이", "🥧") < place("파이", "π"));
    assert!(place("파이", "π") < place("파이", "🍍"));
    assert!(place("파이", "🍍") < place("파이", "🕵️"));
}

#[test]
fn a_short_query_is_not_flooded_from_inside_words() {
    let inside = |query: &str| {
        search(query, &[])
            .iter()
            .filter(|s| {
                let line = lines().find(|l| l.starts_with(&format!("{}\t", s.text)));
                let names = line.unwrap().split(['\t', '|']);
                !names
                    .flat_map(|n| n.split(|c: char| !c.is_alphanumeric()))
                    .any(|w| subline_hangul::keys(w).starts_with(&subline_hangul::keys(query)))
            })
            .count()
    };
    assert_eq!(inside("원"), 0);
    assert_eq!(inside("별"), 0);
    let pies = texts("파이");
    assert_eq!(pies[0], "🥧");
    assert!(pies[..4].contains(&"π"), "{pies:?}");
    assert!(place("별", "★") < 3 && place("별", "☆") < 12);
    assert!(place("원", "○") < 3);
}

#[test]
fn one_letter_that_is_only_inside_words_still_finds() {
    let only_inside = all().iter().any(|s| s.ko.contains('켓'));
    assert_eq!(!texts("켓").is_empty(), only_inside);
}

#[test]
fn the_ones_used_lately_come_first_among_equals() {
    assert_ne!(first("화살표"), "↓");
    let recent = ["↓".to_owned(), "→".to_owned()];
    let found = search("화살표", &recent);
    assert_eq!([found[0].text, found[1].text], ["↓", "→"]);
    // Not before a better match.
    let recent = ["🐒".to_owned(), "○".to_owned()];
    let won: Vec<_> = search("원", &recent).iter().map(|s| s.text).collect();
    assert_eq!(won[..3], ["○", "₩", "🐒"]);
}
