use std::hint::black_box;
use std::time::Instant;

use subline_hanja::{Candidate, before, meaning, symbols};

fn hanja(text: &str) -> Vec<&'static str> {
    before(text).iter().map(|c| c.hanja).collect()
}

/// The candidates that replace all of `hangul`.
fn of(hangul: &str) -> Vec<&'static str> {
    before(hangul)
        .iter()
        .filter(|c| c.hangul == hangul)
        .map(|c| c.hanja)
        .collect()
}

#[test]
fn the_longest_word_comes_first() {
    let found = before("우리는 대한민국");
    let first = |hangul: &str| found.iter().position(|c| c.hangul == hangul).unwrap();
    assert_eq!(
        found[0],
        Candidate {
            hangul: "대한민국",
            hanja: "大韓民國"
        }
    );
    assert_eq!(found[first("민국")].hanja, "民國");
    assert_eq!(found[first("국")].hanja, "國");
    assert!(first("민국") < first("국"));
    assert!(found[first("국")..].iter().all(|c| c.hangul == "국"));
    assert_eq!(hanja("한자")[0], "漢字");
    assert_eq!(hanja("한국")[0], "韓國");
}

#[test]
fn homophones_go_by_frequency() {
    assert_eq!(of("사과")[..2], ["謝過", "沙果"]);
    let history = of("역사");
    assert_eq!(history[0], "歷史");
    for word in ["驛舍", "役事", "力士"] {
        assert!(history.contains(&word), "{word}");
    }
    assert!(of("장애").contains(&"障礙"));
}

#[test]
fn no_candidate_shows_twice() {
    for text in ["대한민국", "역사", "사회주의", "구", "수", "여자"] {
        let found = before(text);
        for (i, a) in found.iter().enumerate() {
            assert!(!found[..i].contains(a), "{a:?}");
        }
    }
}

#[test]
fn only_text_that_ends_in_a_syllable_is_looked_up() {
    for text in [
        "", "한자 ", "한자a", "한자1", "한ㅈ", "ㅁ", "漢字", "한자.", "한자\n",
    ] {
        assert!(before(text).is_empty(), "{text:?}");
    }
    assert_eq!(hanja("漢字한자")[0], "漢字");
    assert_eq!(hanja("a한자")[0], "漢字");
}

#[test]
fn a_long_run_is_cut_to_its_end() {
    let text = "가".repeat(1300) + "대한민국";
    assert_eq!(before(&text), before("대한민국"));
}

#[test]
fn meanings_follow_the_reading() {
    assert_eq!(meaning('韓', '한'), Some("나라 이름 한, 한나라 한"));
    assert!(meaning('歷', '역').unwrap().contains("지낼 력"));
    assert!(meaning('樂', '락').unwrap().contains("즐거울 락"));
    assert!(meaning('樂', '악').unwrap().contains("풍류 악"));
    assert!(meaning('獰', '녕').unwrap().ends_with('영'));
    assert_eq!(meaning('a', '가'), None);
    assert_eq!(meaning('가', '가'), None);
    for (hanja, reading) in [('絕', '절'), ('晚', '만'), ('姊', '자'), ('豐', '풍')] {
        assert!(
            meaning(hanja, reading).unwrap().ends_with(reading),
            "{hanja}"
        );
    }
}

#[test]
fn every_character_of_ksx1001_has_a_meaning() {
    let standard: Vec<char> = include_str!("ksx1001.txt")
        .lines()
        .filter(|line| !line.starts_with('#'))
        .flat_map(str::chars)
        .collect();
    assert_eq!(standard.len(), 4620);
    for c in standard {
        assert!(meaning(c, ' ').is_some(), "{c}");
    }
}

#[test]
fn a_consonant_has_symbols() {
    assert!(symbols('ㅁ').contains(&'※') && symbols('ㅁ').contains(&'★'));
    let with = ('ㄱ'..='ㅎ').filter(|&jamo| !symbols(jamo).is_empty());
    assert_eq!(
        with.collect::<String>(),
        "ㄱㄲㄴㄷㄸㄹㅁㅂㅃㅅㅆㅇㅈㅊㅋㅌㅍㅎ"
    );
    for jamo in 'ㄱ'..='ㅎ' {
        for c in symbols(jamo) {
            assert!(!c.is_whitespace() && *c != '\u{ad}', "{jamo} {c:?}");
        }
    }
    assert!(symbols('ㅏ').is_empty() && symbols('가').is_empty() && symbols('a').is_empty());
}

#[test]
#[ignore = "a measurement: run with --release -- --ignored --nocapture"]
fn timings() {
    let start = Instant::now();
    black_box(meaning('韓', '한'));
    println!("first meaning {:?}", start.elapsed());
    let start = Instant::now();
    black_box(symbols('ㅁ'));
    println!("first symbols {:?}", start.elapsed());
    let long = "가".repeat(1300) + "구";
    for text in ["대한민국", "국제통화기금신탁통치반대구", "역사", &long] {
        const ROUNDS: u32 = 2000;
        let start = Instant::now();
        for _ in 0..ROUNDS {
            black_box(before(black_box(text)));
        }
        let each = start.elapsed() / ROUNDS;
        let found = before(text);
        let start = Instant::now();
        for _ in 0..ROUNDS {
            for c in &found {
                for (h, r) in c.hanja.chars().zip(c.hangul.chars()) {
                    black_box(meaning(h, r));
                }
            }
        }
        println!(
            "{} candidates: before {each:?}, all meanings {:?}",
            found.len(),
            start.elapsed() / ROUNDS
        );
    }
}
