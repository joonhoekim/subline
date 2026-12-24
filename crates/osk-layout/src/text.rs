//! What a character is, as far as a keyboard cares: a letter, a mark that needs a letter to stand
//! on, one with a capital, one that is turned round in right-to-left text.

use unicode_general_category::{GeneralCategory, get_general_category};

pub fn is_mark(c: char) -> bool {
    matches!(
        get_general_category(c),
        GeneralCategory::NonspacingMark
            | GeneralCategory::SpacingMark
            | GeneralCategory::EnclosingMark
    )
}

/// Part of a language's writing: a letter, or a mark on one.
pub fn is_letter(text: &str) -> bool {
    text.chars()
        .next()
        .is_some_and(|c| c.is_alphabetic() || is_mark(c))
}

pub(crate) fn is_native_digit(c: char) -> bool {
    !c.is_ascii() && get_general_category(c) == GeneralCategory::DecimalNumber
}

/// Georgian: its letters have capitals in Unicode that nobody types.
fn mkhedruli(c: char) -> bool {
    ('\u{10d0}'..='\u{10ff}').contains(&c)
}

/// The capital of a key's text; none where it is not one letter with one capital.
pub(crate) fn capital(text: &str) -> Option<String> {
    let mut chars = text.chars();
    let (Some(c), None) = (chars.next(), chars.next()) else {
        return None;
    };
    let mut upper = c.to_uppercase();
    match (upper.next(), upper.next()) {
        (Some(u), None) if u != c && !mkhedruli(c) => Some(u.to_string()),
        _ => None,
    }
}

/// Written from right to left.
pub(crate) fn is_rtl(c: char) -> bool {
    matches!(u32::from(c), 0x590..=0x8ff | 0xfb1d..=0xfdff | 0xfe70..=0xfeff | 0x1_0800..=0x1_0fff | 0x1_e800..=0x1_efff)
}

const PAIRS: [(char, char); 7] = [
    ('(', ')'),
    ('[', ']'),
    ('{', '}'),
    ('<', '>'),
    ('«', '»'),
    ('‹', '›'),
    ('≤', '≥'),
];

fn mirrored(c: char) -> Option<char> {
    PAIRS.iter().find_map(|&(open, close)| {
        (c == open)
            .then_some(close)
            .or((c == close).then_some(open))
    })
}

/// `text` as a key shows it: a mark alone stands on a dotted circle, a character with no shape is
/// named, and in right-to-left text a bracket is drawn as it will look there.
pub(crate) fn shown(text: &str, rtl: bool) -> String {
    let mut chars = text.chars();
    match (chars.next(), chars.next()) {
        (Some('\u{200c}'), None) => "ZWNJ".to_owned(),
        (Some('\u{200d}'), None) => "ZWJ".to_owned(),
        (Some(c), None) if rtl => mirrored(c).map_or_else(|| on_circle(text), |m| m.to_string()),
        _ => on_circle(text),
    }
}

fn on_circle(text: &str) -> String {
    if text.starts_with(is_mark) {
        format!("\u{25cc}{text}")
    } else {
        text.to_owned()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn capitals_are_one_letter_for_one() {
        assert_eq!(capital("é").as_deref(), Some("É"));
        for none in ["ß", "ა", "ㅂ", "È", "1", "क्ष"] {
            assert_eq!(capital(none), None, "{none}");
        }
    }

    #[test]
    fn a_key_shows_marks_and_brackets_as_they_can_be_seen() {
        assert_eq!(shown("่", false), "◌่");
        assert_eq!(shown("ก", false), "ก");
        assert_eq!(shown("(", true), ")");
        assert_eq!(shown("(", false), "(");
        assert_eq!(shown("\u{200c}", true), "ZWNJ");
        assert!(is_letter("्") && is_letter("й") && !is_letter("、") && !is_letter("1"));
    }
}
