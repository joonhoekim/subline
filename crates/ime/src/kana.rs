/// Each row goes round: the kana, then what one more press of the ゛゜小 key makes of it. The
/// small form comes first where it is the one more often meant.
const ROUNDS: [&str; 30] = [
    "あぁ",
    "いぃ",
    "うぅゔ",
    "えぇ",
    "おぉ",
    "かが",
    "きぎ",
    "くぐ",
    "けげ",
    "こご",
    "さざ",
    "しじ",
    "すず",
    "せぜ",
    "そぞ",
    "ただ",
    "ちぢ",
    "つっづ",
    "てで",
    "とど",
    "はばぱ",
    "ひびぴ",
    "ふぶぷ",
    "へべぺ",
    "ほぼぽ",
    "やゃ",
    "ゆゅ",
    "よょ",
    "わゎ",
    "゛゜",
];

/// The next form of a kana, if it has another.
pub fn next(kana: char) -> Option<char> {
    let round = ROUNDS.iter().find(|round| round.contains(kana))?;
    let mut after = round.chars().skip_while(|c| *c != kana).skip(1);
    after.next().or_else(|| round.chars().next())
}

#[cfg(test)]
mod tests {
    use super::next;

    #[test]
    fn a_kana_goes_through_its_forms_and_round() {
        let mut seen = String::from("は");
        for _ in 0..3 {
            seen.extend(next(seen.chars().last().unwrap()));
        }
        assert_eq!(seen, "はばぱは");
        assert_eq!(next('か'), Some('が'));
        assert_eq!(next('づ'), Some('つ'));
        assert_eq!(next('ん'), None);
        assert_eq!(next('k'), None);
    }
}
