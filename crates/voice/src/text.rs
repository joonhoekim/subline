//! Text front end of Supertonic 3, as its reference `helper.py` does it.

use unicode_normalization::UnicodeNormalization;

pub const LANGS: &[&str] = &[
    "en", "ko", "ja", "ar", "bg", "cs", "da", "de", "el", "es", "et", "fi", "fr", "hi", "hr", "hu", "id", "it", "lt", "lv", "nl", "pl",
    "pt", "ro", "ru", "sk", "sl", "sv", "tr", "uk", "vi", "na",
];

fn is_emoji(c: char) -> bool {
    matches!(c as u32,
        0x1f600..=0x1f64f | 0x1f300..=0x1f5ff | 0x1f680..=0x1f6ff | 0x1f700..=0x1f77f | 0x1f780..=0x1f7ff
        | 0x1f800..=0x1f8ff | 0x1f900..=0x1f9ff | 0x1fa00..=0x1fa6f | 0x1fa70..=0x1faff | 0x2600..=0x26ff
        | 0x2700..=0x27bf | 0x1f1e6..=0x1f1ff)
}

fn replace(c: char, out: &mut String) {
    match c {
        '–' | '‑' | '—' => out.push('-'),
        '_' | '[' | ']' | '|' | '/' | '#' | '→' | '←' => out.push(' '),
        '“' | '”' => out.push('"'),
        '‘' | '’' | '´' | '`' => out.push('\''),
        '@' => out.push_str(" at "),
        '♥' | '☆' | '♡' | '©' | '\\' => {}
        c if is_emoji(c) => {}
        c => out.push(c),
    }
}

/// Normalizes `text` and wraps it in language tags; the result is what the indexer reads.
pub fn preprocess(text: &str, lang: &str) -> String {
    let mut s = String::new();
    for c in text.nfkd() {
        replace(c, &mut s);
    }
    let mut out = String::with_capacity(s.len());
    let mut space = false;
    for c in s.chars() {
        if c.is_whitespace() {
            space = true;
            continue;
        }
        if space && !out.is_empty() && !matches!(c, ',' | '.' | '!' | '?' | ';' | ':' | '\'') {
            out.push(' ');
        }
        space = false;
        if matches!(c, '"' | '\'') && out.ends_with(c) {
            continue;
        }
        out.push(c);
    }
    let ends = out.chars().last().is_some_and(|c| ".!?;:,'\")]}…。」』】〉》›»".contains(c));
    if !ends {
        out.push('.');
    }
    format!("<{lang}>{out}</{lang}>")
}

pub fn guess_lang(text: &str) -> &'static str {
    if text.chars().any(|c| ('\u{3040}'..='\u{30ff}').contains(&c)) {
        "ja"
    } else if text.chars().any(|c| matches!(c, '\u{ac00}'..='\u{d7a3}' | '\u{1100}'..='\u{11ff}' | '\u{3130}'..='\u{318f}')) {
        "ko"
    } else {
        "en"
    }
}

fn sentences(para: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let mut start = 0;
    let mut chars = para.char_indices().peekable();
    while let Some((i, c)) = chars.next() {
        if !matches!(c, '.' | '!' | '?' | '。') {
            continue;
        }
        let Some(&(j, n)) = chars.peek() else { break };
        if !n.is_whitespace() {
            continue;
        }
        let word = para[start..i].rsplit(char::is_whitespace).next().unwrap_or("");
        if c == '.' && word.len() == 1 && word.chars().all(|w| w.is_ascii_uppercase()) {
            continue;
        }
        out.push(para[start..j].trim());
        start = j;
    }
    let rest = para[start..].trim();
    if !rest.is_empty() {
        out.push(rest);
    }
    out
}

/// Paragraphs, then sentences packed up to `max_len` characters.
pub fn chunks(text: &str, max_len: usize) -> Vec<String> {
    let mut out = Vec::new();
    let mut paras = Vec::new();
    let mut cur = String::new();
    for line in text.trim().lines() {
        if line.trim().is_empty() {
            if !cur.trim().is_empty() {
                paras.push(std::mem::take(&mut cur));
            }
            cur.clear();
        } else {
            if !cur.is_empty() {
                cur.push('\n');
            }
            cur.push_str(line);
        }
    }
    if !cur.trim().is_empty() {
        paras.push(cur);
    }
    for para in &paras {
        let mut cur = String::new();
        for s in sentences(para.trim()) {
            if cur.chars().count() + s.chars().count() < max_len {
                if !cur.is_empty() {
                    cur.push(' ');
                }
                cur.push_str(s);
            } else {
                if !cur.is_empty() {
                    out.push(std::mem::take(&mut cur));
                }
                cur = s.to_owned();
            }
        }
        if !cur.is_empty() {
            out.push(cur);
        }
    }
    out
}

/// Splits `s` near its middle at a space (or anywhere if it has none), for a chunk that came
/// out longer than the NPU graphs take.
pub fn halve(s: &str) -> (String, String) {
    let chars: Vec<char> = s.chars().collect();
    let mid = chars.len() / 2;
    let cut = (0..mid).rev().chain(mid..chars.len()).find(|&i| chars[i].is_whitespace()).filter(|&i| i > 0).unwrap_or(mid.max(1));
    let a: String = chars[..cut].iter().collect();
    let b: String = chars[cut..].iter().collect();
    (a.trim().to_owned(), b.trim().to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn preprocess_like_helper() {
        assert_eq!(preprocess("Hello ,  world", "en"), "<en>Hello, world.</en>");
        assert_eq!(preprocess("a — b", "en"), "<en>a - b.</en>");
        assert_eq!(preprocess("say \"\"hi\"\"", "en"), "<en>say \"hi\"</en>");
        assert_eq!(preprocess("끝!", "ko"), format!("<ko>{}!</ko>", "끝".nfkd().collect::<String>()));
    }

    #[test]
    fn chunking() {
        assert_eq!(chunks("A. B is here. Next one.", 300), vec!["A. B is here. Next one."]);
        assert_eq!(chunks("First one. Second one.", 12), vec!["First one.", "Second one."]);
        assert_eq!(chunks("p1.\n\np2.", 300), vec!["p1.", "p2."]);
        assert_eq!(sentences("Mr. A. Smith left. Bye."), vec!["Mr.", "A. Smith left.", "Bye."]);
    }

    #[test]
    fn langs() {
        assert_eq!(guess_lang("안녕"), "ko");
        assert_eq!(guess_lang("こんにちは"), "ja");
        assert_eq!(guess_lang("hi"), "en");
    }
}
