//! Words typed through every method.

mod common;

use common::{method, typed, words};
use subline_languages::{Key, MethodId, languages};

fn word(id: MethodId, keys: &str) -> String {
    let mut method = method(id);
    typed(&mut *method, keys) + &method.flush()
}

fn check(id: MethodId, words: &[(String, String)]) {
    let wrong: Vec<String> = words
        .iter()
        .map(|(keys, text)| (keys, text, word(id, keys)))
        .filter(|(_, text, got)| *text != got)
        .map(|(keys, text, got)| format!("{keys}: {got}, not {text}"))
        .collect();
    assert!(
        wrong.is_empty(),
        "{id:?}: {} of {} wrong\n{}",
        wrong.len(),
        words.len(),
        wrong.join("\n")
    );
}

#[test]
fn every_table_types_its_words() {
    for id in languages().iter().flat_map(|l| &l.methods) {
        if let MethodId::Table(name) = id {
            let words = words(name);
            assert!(words.len() >= 40, "{name}: {} words", words.len());
            check(*id, &words);
        }
    }
}

#[test]
fn a_key_shows_what_its_method_makes_of_it() {
    let face = |id, c| {
        let text = Some(c);
        method_id(id).face(Key { us: text, text })
    };
    assert_eq!(face("am:sera", 'h').as_deref(), Some("ህ"));
    assert_eq!(face("ta:tamil99", 'h').as_deref(), Some("க"));
    assert_eq!(face("ko", 'q').as_deref(), Some("ㅂ"));
    assert_eq!(face("ko", '1'), None);
    assert_eq!(face("vi:telex", 'w'), None, "the layout's w");
}

fn method_id(of: &str) -> MethodId {
    let (code, name) = of.split_once(':').unwrap_or((of, ""));
    let language = languages().iter().find(|l| l.code == code).unwrap();
    let named = language.methods.iter().find(|m| m.name() == name);
    *named.unwrap_or(&language.methods[0])
}

#[test]
fn telex_types_as_unikey_does() {
    let words = words("vi-telex");
    assert_eq!(words.len(), 1307);
    check(MethodId::Telex, &words);
}

/// The vectors' words with each mark's digit after its letter and the tone's at the end.
#[test]
fn vni_types_the_same_words() {
    let spelt = |text: &str| {
        let (mut keys, mut tone) = (String::new(), None);
        for c in text.chars() {
            let low = c.to_lowercase().next().unwrap();
            #[rustfmt::skip]
            let rows = [
                ("aáàảãạ", "a"), ("âấầẩẫậ", "a6"), ("ăắằẳẵặ", "a8"), ("eéèẻẽẹ", "e"),
                ("êếềểễệ", "e6"), ("iíìỉĩị", "i"), ("oóòỏõọ", "o"), ("ôốồổỗộ", "o6"),
                ("ơớờởỡợ", "o7"), ("uúùủũụ", "u"), ("ưứừửữự", "u7"), ("yýỳỷỹỵ", "y"), ("đ", "d9"),
            ];
            let row = rows.iter().find(|(row, _)| row.contains(low));
            let letter = row.map_or(low.to_string(), |(row, spelt)| {
                let at = row.chars().position(|v| v == low).unwrap();
                tone = (at > 0).then_some(at).or(tone);
                (*spelt).to_owned()
            });
            let upper = c != low;
            keys += &if upper { letter.to_uppercase() } else { letter };
        }
        keys + &tone.map_or(String::new(), |t| t.to_string())
    };
    let words: Vec<(String, String)> = words("vi-telex")
        .into_iter()
        .filter(|(keys, text)| keys != text)
        .map(|(_, text)| (spelt(&text), text))
        .collect();
    check(MethodId::Vni, &words);
}

#[test]
fn a_key_that_is_not_the_methods_ends_the_word() {
    for (id, keys, text) in [
        (MethodId::Telex, "tieengs Vieejt", "tiếng Việt"),
        (MethodId::Vni, "2024 tie6ng1", "2024 tiếng"),
        (
            MethodId::Table("hi-phonetic"),
            "namaste, bhaarat",
            "नमस्ते, भारत",
        ),
        (MethodId::Table("am-sera"), "selam", "ሰላም"),
        (MethodId::Table("ml-mozhi"), "avan avaL", "അവൻ അവൾ"),
        (MethodId::Hangul, "dkssud gktpdy", "안녕 하세요"),
    ] {
        assert_eq!(word(id, keys), text);
    }
}

#[test]
fn digits_and_plain_symbols_type_themselves() {
    let keys = "2024 $5 #1 * ^ 3";
    for id in languages().iter().flat_map(|l| &l.methods) {
        if matches!(id, MethodId::Table(_)) {
            assert_eq!(word(*id, keys), keys, "{id:?}");
        }
    }
    assert_eq!(word(MethodId::Table("te-phonetic"), "ka5$"), "క5$");
    assert_eq!(word(MethodId::Table("hi-phonetic"), "k5"), "क5");
    assert_eq!(word(MethodId::Table("bn-phonetic"), "[ka]"), "[ক]");
    assert_eq!(
        word(MethodId::Table("ml-mozhi"), "k^ =5"),
        "കൃ ൫",
        "spelt out"
    );
    assert_eq!(word(MethodId::Table("am-sera"), "`5"), "፭");
}

/// By position a method types the same on any layout; by text it follows the layout.
#[test]
fn a_method_reads_what_it_says() {
    let on_azerty = |id: MethodId, us: char, text: char| {
        let mut method = method(id);
        method.key(Key {
            us: Some(us),
            text: Some(text),
        });
        method.flush()
    };
    assert_eq!(on_azerty(MethodId::Hangul, 'q', 'a'), "ㅂ");
    assert_eq!(on_azerty(MethodId::Table("ta-tamil99"), 'q', 'a'), "ஆ");
    assert_eq!(on_azerty(MethodId::Telex, 'q', 'a'), "a");
    assert_eq!(on_azerty(MethodId::Table("hi-phonetic"), 'q', 'a'), "अ");
}

#[test]
fn backspace_takes_the_last_letter() {
    let after = |id: MethodId, keys: &str| {
        let mut method = method(id);
        typed(&mut *method, keys);
        let step = method.backspace();
        assert!(step.taken && step.commit.is_empty());
        step.preedit
    };
    for (keys, left) in [
        ("tieengs", "tiến"),
        ("toans", "tóa"),
        ("Vieejt", "Việ"),
        ("dduwowngf", "đườn"),
        ("aaa", "a"),
        ("as", ""),
        ("thuowcs", "thuớ"),
    ] {
        assert_eq!(after(MethodId::Telex, keys), left, "{keys}");
    }
    assert_eq!(after(MethodId::Vni, "tie6ng1"), "tiến");
    let hindi = MethodId::Table("hi-phonetic");
    assert_eq!(after(hindi, "kaa"), "क");
    assert_eq!(after(hindi, "kh"), "", "the letter, not its last key");
    assert_eq!(after(MethodId::Table("am-sera"), "sela"), "ሰ");
    assert_eq!(after(MethodId::Hangul, "gks"), "하");
}

#[test]
fn backspace_with_nothing_composed_is_the_fields() {
    for language in languages() {
        for mut method in language.methods.iter().filter_map(|m| m.start()) {
            assert!(!method.backspace().taken);
            typed(&mut *method, "ka ");
            assert!(!method.backspace().taken, "{}", language.code);
        }
    }
}

/// Keys that are no word cost no more at the end than at the beginning, and none is lost.
#[test]
fn a_word_without_end() {
    for language in languages() {
        for id in &language.methods {
            let Some(mut method) = id.start() else {
                continue;
            };
            for i in 0..2000u32 {
                let c = char::from(b'a' + (i * 7 % 26) as u8);
                let step = method.key(Key {
                    us: Some(c),
                    text: Some(c),
                });
                assert!(step.preedit.chars().count() <= 100, "{id:?}");
            }
        }
    }
    let long = "nguyeenx".repeat(20);
    let text = word(MethodId::Telex, &long);
    assert!(text.ends_with(&long[40..]), "{text}");
}
