//! Text as the keys that type it, so that a search finds what was typed with another of the
//! session's layouts on: "ㅠㄱㅁㅍㄷ" finds "brave", "alffl" finds "밀리", and with the layouts
//! `us,ru` "ghbdtn" finds "привет". Hangul is composed by key position; the rest are xkb's
//! layouts, as far as their characters differ: of two layouts that share a letter on different
//! keys (us and de) only the first is told. What an input method outside subline composes is
//! not known here.

use std::collections::HashMap;

use smithay::input::keyboard::{Keycode, xkb};

/// The session's xkb layouts, and for each character they type the US layout's character on
/// that key: read when first asked for.
#[derive(Default)]
pub struct Layouts {
    layout: String,
    variant: String,
    /// `home.search_one_key`: a query of one key is looked for by its key too.
    pub one_key: bool,
    keys: std::cell::OnceCell<HashMap<char, char>>,
}

impl Layouts {
    /// Of `keyboard.xkb_layout` and `keyboard.xkb_variant`; empty is xkb's own default.
    pub fn of(layout: &str, variant: &str) -> Self {
        Self {
            layout: layout.to_owned(),
            variant: variant.to_owned(),
            one_key: false,
            keys: Default::default(),
        }
    }

    /// A character that two layouts have on different keys is on the earlier layout's: what is
    /// typed with the later one on is then not found by it.
    fn read(&self) -> HashMap<char, char> {
        let context = xkb::Context::new(xkb::CONTEXT_NO_FLAGS);
        let named = |layout: &str, variant: &str| {
            xkb::Keymap::new_from_names(
                &context,
                "",
                "",
                layout,
                variant,
                None,
                xkb::KEYMAP_COMPILE_NO_FLAGS,
            )
        };
        let (Some(us), Some(map)) = (named("us", ""), named(&self.layout, &self.variant)) else {
            return HashMap::new();
        };
        let mut keys = HashMap::new();
        for layout in 0..map.num_layouts() {
            for code in (9..=255).map(Keycode::new) {
                let Some(key) = typed(&us, code, 0, 0) else {
                    continue;
                };
                for level in 0..2 {
                    if let Some(c) = typed(&map, code, layout, level) {
                        keys.entry(c).or_insert(key);
                    }
                }
            }
        }
        keys
    }

    /// The keys to look for a query's `word` by: none for one key where that is not wanted, as
    /// every Hangul name has "a" in it once it is keys.
    pub fn query(&self, word: &str) -> String {
        let keys = self.keys(word);
        if self.one_key || keys.chars().nth(1).is_some() {
            keys
        } else {
            String::new()
        }
    }

    /// The keys that type `text`, with no shift.
    pub fn keys(&self, text: &str) -> String {
        let at = self.keys.get_or_init(|| self.read());
        let mut keys = String::with_capacity(text.len());
        for c in text.chars() {
            match c {
                '\u{ac00}'..='\u{d7a3}' | '\u{3131}'..='\u{3163}' => {
                    keys.push_str(&subline_hangul::keys(c.encode_utf8(&mut [0; 4])));
                }
                _ => keys.push(*at.get(&c).unwrap_or(&c)),
            }
        }
        keys.to_lowercase()
    }
}

fn typed(map: &xkb::Keymap, code: Keycode, layout: u32, level: u32) -> Option<char> {
    let sym = *map.key_get_syms_by_level(code, layout, level).first()?;
    char::from_u32(xkb::keysym_to_utf32(sym)).filter(|c| *c != '\0' && !c.is_control())
}

/// Whether a query's `keys` (`Layouts::query`) are among a text's.
pub fn keys_in(keys: &str, text_keys: &str) -> bool {
    !keys.is_empty() && text_keys.contains(keys)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hangul_is_its_keys_whatever_the_layouts() {
        let none = Layouts::default();
        assert_eq!(none.keys("ㅠㄱㅁㅍㄷ"), "brave");
        assert_eq!(none.keys("밀리의서재"), "alffldmltjwo");
        assert_eq!(none.keys("꿀 Brave"), "rnf brave", "no shift");
    }

    #[test]
    fn a_layout_of_the_session_is_its_keys() {
        let layouts = Layouts::of("us,ru", "");
        assert_eq!(layouts.keys("Привет"), "ghbdtn");
        assert_eq!(layouts.keys("brave, 밀리"), "brave, alffl");
        let german = Layouts::of("de", "");
        assert_eq!(german.keys("zoom"), "yoom", "by where the key is");
        assert_eq!(
            Layouts::of("us,de", "").keys("zoom"),
            "zoom",
            "a letter both have is the first one's"
        );
        assert_eq!(Layouts::of("nowhere", "").keys("zoom"), "zoom");
    }

    #[test]
    fn one_key_is_looked_for_only_where_wanted() {
        let mut layouts = Layouts::default();
        assert_eq!(
            (layouts.query("ㅠ"), layouts.query("ㅠㄱ")),
            ("".into(), "br".into())
        );
        layouts.one_key = true;
        assert_eq!(layouts.query("ㅠ"), "b");
        assert!(keys_in("al", "alfl") && keys_in("a", "alfl") && !keys_in("", "alfl"));
    }
}
