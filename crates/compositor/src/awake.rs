//! What keeps the machine from sleeping by itself.

use crate::state::Subline;

/// How much of a program's own text is kept [characters]; a row shows what fits of it.
const KEPT: usize = 160;

/// A program's text as one line of what can be seen: no control characters, nothing that turns
/// the direction of the text around it, and an end.
pub fn clean(text: &str) -> String {
    let hidden = |c: char| {
        matches!(c, '\u{200b}' | '\u{200e}' | '\u{200f}' | '\u{202a}'..='\u{202e}'
            | '\u{2060}'..='\u{2069}' | '\u{feff}')
    };
    let mut out = String::new();
    let mut count = 0;
    let mut gap = false;
    for c in text.chars().filter(|c| !hidden(*c)) {
        if c.is_whitespace() || c.is_control() {
            gap = !out.is_empty();
            continue;
        }
        if count >= KEPT {
            out.push('…');
            break;
        }
        if std::mem::take(&mut gap) {
            out.push(' ');
            count += 1;
        }
        out.push(c);
        count += 1;
    }
    out
}

impl Subline {
    /// Whether something holds only the sleep off, behind the lock too.
    pub fn sleep_held(&self) -> bool {
        // A sleeping machine cannot ring: idle sleep waits while a timer runs.
        self.portal.inhibits.suspend()
            || self.providers.idle_locks.held
            || self.countdowns.model.running()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_programs_text_is_one_line_with_an_end() {
        assert_eq!(clean("  a\n\tb\u{7}c\u{1b}[31m "), "a b c [31m");
        assert_eq!(clean("a\u{202e}b\u{2066}c\u{200b}"), "abc");
        assert_eq!(clean("\n\u{0}"), "");
        assert_eq!(clean("백업 👩‍💻"), "백업 👩‍💻");
        let long = clean(&"가".repeat(5000));
        assert_eq!(long.chars().count(), KEPT + 1);
        assert!(long.ends_with('…'));
    }
}
