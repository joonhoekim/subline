//! Text as the keys that type it, so that a search finds what was typed with another of the
//! session's layouts on: "ㅠㄱㅁㅍㄷ" finds "brave", "alffl" finds "밀리", and with the layouts
//! `us,ru` "ghbdtn" finds "привет". Hangul is composed by key position; the rest are xkb's
//! layouts. What an input method outside subline composes is not known here.

use std::collections::HashMap;

use smithay::input::keyboard::{Keycode, xkb};

/// For each character the session's layouts type, the US layout's character on that key.
#[derive(Default)]
pub struct Layouts {
    keys: HashMap<char, char>,
}

impl Layouts {
    /// Of `keyboard.xkb_layout` and `keyboard.xkb_variant`. A character that two layouts have
    /// on different keys is on the earlier layout's.
    pub fn read(layout: &str, variant: &str) -> Self {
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
        let (Some(us), Some(map)) = (named("us", ""), named(layout, variant)) else {
            return Self::default();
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
        Self { keys }
    }

    /// The keys that type `text`, with no shift.
    pub fn keys(&self, text: &str) -> String {
        let mut keys = String::with_capacity(text.len());
        for c in text.chars() {
            match c {
                '\u{ac00}'..='\u{d7a3}' | '\u{3131}'..='\u{3163}' => {
                    keys.push_str(&subline_hangul::keys(c.encode_utf8(&mut [0; 4])));
                }
                _ => keys.push(*self.keys.get(&c).unwrap_or(&c)),
            }
        }
        keys.to_lowercase()
    }
}

fn typed(map: &xkb::Keymap, code: Keycode, layout: u32, level: u32) -> Option<char> {
    let sym = *map.key_get_syms_by_level(code, layout, level).first()?;
    char::from_u32(xkb::keysym_to_utf32(sym)).filter(|c| *c != '\0' && !c.is_control())
}

/// Whether a query's `keys` are among a text's. One key is too little to go by: every Hangul
/// name has "a" in it once it is keys.
pub fn keys_in(keys: &str, text_keys: &str) -> bool {
    keys.chars().nth(1).is_some() && text_keys.contains(keys)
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
        let layouts = Layouts::read("us,ru", "");
        assert_eq!(layouts.keys("Привет"), "ghbdtn");
        assert_eq!(layouts.keys("brave, 밀리"), "brave, alffl");
        let german = Layouts::read("de", "");
        assert_eq!(german.keys("zoom"), "yoom", "by where the key is");
        assert_eq!(Layouts::read("nowhere", "").keys("zoom"), "zoom");
    }

    #[test]
    fn one_key_finds_nothing() {
        assert!(keys_in("al", "alfl") && !keys_in("a", "alfl") && !keys_in("", "alfl"));
    }
}
