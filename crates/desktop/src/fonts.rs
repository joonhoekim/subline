//! Whether text can be drawn with the fonts installed, as fontconfig knows them.

use std::process::{Command, Stdio};

/// Whether some installed font has every character of `sample`, a word or two in the language
/// asked about. True where fontconfig's tools cannot say.
pub fn drawable(sample: &str) -> bool {
    let Some(pattern) = pattern(sample) else {
        return true;
    };
    Command::new("fc-list")
        .args([&pattern, "file"])
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()
        .map_or(true, |out| !out.status.success() || !out.stdout.is_empty())
}

/// The fontconfig pattern of the fonts with all of `sample`; none where it has nothing to draw.
fn pattern(sample: &str) -> Option<String> {
    let mut codes: Vec<u32> = sample
        .chars()
        .filter(|c| !c.is_whitespace() && !c.is_control() && !matches!(c, '\u{200b}'..='\u{200f}'))
        .map(u32::from)
        .collect();
    codes.sort_unstable();
    codes.dedup();
    let codes: Vec<String> = codes.iter().map(|c| format!("{c:x}")).collect();
    (!codes.is_empty()).then(|| format!(":charset={}", codes.join(" ")))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_pattern_has_each_character_once() {
        assert_eq!(
            pattern("\u{e44}\u{e17}\u{e22} \u{e17}").as_deref(),
            Some(":charset=e17 e22 e44")
        );
        assert_eq!(pattern("a\u{200c}b\n").as_deref(), Some(":charset=61 62"));
        assert_eq!(pattern(" "), None);
    }

    #[test]
    fn what_no_font_has_cannot_be_drawn() {
        if !crate::on_path("fc-list") {
            return eprintln!("skipped: no fc-list");
        }
        if !drawable("a") {
            return eprintln!("skipped: fontconfig has no fonts");
        }
        assert!(drawable(""));
        assert!(!drawable("a\u{e0fff}"), "a character that is not assigned");
    }
}
