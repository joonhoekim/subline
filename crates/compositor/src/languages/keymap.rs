//! The keymap of the session's languages: their layouts as its groups.

use std::collections::BTreeSet;

use smithay::input::keyboard::{Keycode, Keysym, xkb};
use subline_languages::Xkb;
use subline_osk_layout::{Keymap, LEVELS, code};

/// Keys that switch languages or convert to Hanja in place of being a modifier, in every group.
/// xkb's own options for them reach the first group only.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Replaced {
    pub right_alt: bool,
    pub right_ctrl: bool,
}

impl Replaced {
    /// The keys' names, what each types, and the option that takes the modifier off it.
    fn keys(self) -> impl Iterator<Item = [&'static str; 3]> {
        [
            (self.right_alt, ["RALT", "Hangul", "korean:ralt_hangul"]),
            (
                self.right_ctrl,
                ["RCTL", "Hangul_Hanja", "korean:rctrl_hanja"],
            ),
        ]
        .into_iter()
        .filter_map(|(on, key)| on.then_some(key))
    }
}

/// xkb's two lists of the layouts: "us,ru" and "dvorak,".
pub fn lists(layouts: &[Xkb]) -> [String; 2] {
    let list = |part: fn(&Xkb) -> &str| layouts.iter().map(part).collect::<Vec<_>>().join(",");
    [list(|x| &x.layout), list(|x| &x.variant)]
}

pub fn compile(layouts: &[Xkb], options: &str, replaced: Replaced) -> Option<xkb::Keymap> {
    let options = Some(options)
        .filter(|o| !o.is_empty())
        .into_iter()
        .chain(replaced.keys().map(|[.., option]| option))
        .collect::<Vec<_>>()
        .join(",");
    let context = xkb::Context::new(xkb::CONTEXT_NO_FLAGS);
    let [layout, variant] = lists(layouts);
    let map = xkb::Keymap::new_from_names(
        &context,
        "",
        "",
        &layout,
        &variant,
        (!options.is_empty()).then_some(options),
        xkb::KEYMAP_COMPILE_NO_FLAGS,
    )?;
    if layouts.len() < 2 || replaced == Replaced::default() {
        return Some(map);
    }
    let text = replaced
        .keys()
        .fold(text_of(&map), |text, [key, sym, _]| in_all(text, key, sym));
    xkb::Keymap::new_from_string(
        &context,
        text,
        xkb::KEYMAP_FORMAT_TEXT_V1,
        xkb::KEYMAP_COMPILE_NO_FLAGS,
    )
}

pub fn text_of(map: &xkb::Keymap) -> String {
    map.get_as_string(xkb::KEYMAP_FORMAT_TEXT_V1)
}

/// `text`, as xkb writes a keymap, with `sym` alone on the key `name`: a key with one group has it
/// in all.
fn in_all(text: String, name: &str, sym: &str) -> String {
    let head = format!("key <{name}>");
    let Some(from) = text.find(&head) else {
        return text;
    };
    let Some(len) = text[from..].find("};") else {
        return text;
    };
    format!(
        "{}{head} {{ [ {sym} ] {}",
        &text[..from],
        &text[from + len..]
    )
}

/// The right Alt's place, in evdev's count.
const RIGHT_ALT: u32 = 100;

/// Whether some group has AltGr on the right Alt.
pub fn right_alt_is_altgr(map: &xkb::Keymap) -> bool {
    (0..map.num_layouts()).any(|group| {
        map.key_get_syms_by_level(Keycode::new(RIGHT_ALT + 8), group, 0)
            .contains(&Keysym::ISO_Level3_Shift)
    })
}

/// What each key position types in the map's `group`. A dead key shows its accent.
pub fn typed_by(map: &xkb::Keymap, group: u32) -> Keymap {
    let sym = |code: u32, level| {
        let syms = map.key_get_syms_by_level(Keycode::new(code + 8), group, level);
        syms.first().copied()
    };
    let mut dead = BTreeSet::new();
    let level3 = [RIGHT_ALT]
        .into_iter()
        .chain(1..=255)
        .find(|&code| sym(code, 0) == Some(Keysym::ISO_Level3_Shift));
    // What a key gives with others held depends on its type: xkb says.
    let mut held = [
        level3.map(|key| vec![key]),
        level3.map(|key| vec![key, code::LEFTSHIFT]),
    ]
    .map(|keys| {
        let keys = keys?;
        let mut state = xkb::State::new(map);
        state.update_mask(0, 0, 0, 0, 0, group);
        for key in keys {
            state.update_key(Keycode::new(key + 8), xkb::KeyDirection::Down);
        }
        Some(state)
    });
    let keys: Vec<(u32, [Option<char>; LEVELS])> = (1..=255u32)
        .filter_map(|code| {
            let plain = sym(code, 0).and_then(printable)?;
            let shift = sym(code, 1).and_then(printable).or(Some(plain));
            for level in 0..2 {
                if sym(code, level as u32).is_some_and(super::accent::begins) {
                    dead.insert((code, level));
                }
            }
            let [third, fourth] = held.each_mut().map(|state| {
                let sym = state.as_ref()?.key_get_one_sym(Keycode::new(code + 8));
                printable(sym)
            });
            let third = third.filter(|&c| c != plain);
            Some((
                code,
                [
                    Some(plain),
                    shift,
                    third,
                    fourth.filter(|_| third.is_some()),
                ],
            ))
        })
        .collect();
    let name = map.layout_get_name(group).to_owned();
    let name = name.split(" (").next().unwrap_or_default();
    Keymap::new(name, keys, level3).with_dead(dead)
}

/// The symbol key `code` gives with Shift or without in the map's `group`.
pub fn sym_of(map: &xkb::Keymap, group: u32, code: u32, shift: bool) -> Keysym {
    let code = Keycode::new(code + 8);
    let levels = map.num_levels_for_key(code, group);
    let level = u32::from(shift).min(levels.saturating_sub(1));
    let syms = map.key_get_syms_by_level(code, group, level);
    syms.first().copied().unwrap_or(Keysym::NoSymbol)
}

/// What a key shows while an accent waits; nothing for the Compose key.
pub fn accent_shown(sym: Keysym) -> Option<char> {
    printable(sym)
}

fn printable(sym: Keysym) -> Option<char> {
    match char::from_u32(xkb::keysym_to_utf32(sym)) {
        Some(c) if c != '\0' && !c.is_control() => Some(c),
        _ => Some(match xkb::keysym_get_name(sym).as_str() {
            "dead_grave" => '`',
            "dead_acute" => '´',
            "dead_circumflex" => '^',
            "dead_tilde" => '~',
            "dead_diaeresis" => '¨',
            "dead_cedilla" => '¸',
            "dead_abovering" => '°',
            "dead_caron" => 'ˇ',
            "dead_macron" => '¯',
            "dead_breve" => '˘',
            "dead_doubleacute" => '˝',
            "dead_ogonek" => '˛',
            "dead_abovedot" => '˙',
            _ => return None,
        }),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn layouts(names: &[&str]) -> Vec<Xkb> {
        names.iter().map(|n| n.parse().unwrap()).collect()
    }

    fn compiled(names: &[&str], replaced: Replaced) -> Option<xkb::Keymap> {
        let map = compile(&layouts(names), "", replaced);
        if map.is_none() {
            eprintln!("skipped: no xkb data here");
        }
        map
    }

    #[test]
    fn a_replaced_key_is_so_in_every_group() {
        let replaced = Replaced {
            right_alt: true,
            right_ctrl: true,
        };
        for names in [&["us"][..], &["us", "ru", "de"], &["de", "us"]] {
            let Some(map) = compiled(names, replaced) else {
                return;
            };
            assert_eq!(map.num_layouts() as usize, names.len());
            for group in 0..map.num_layouts() {
                let sym = |code| map.key_get_syms_by_level(Keycode::new(code), group, 0);
                assert_eq!(sym(108), [Keysym::Hangul], "{names:?} {group}");
                assert_eq!(sym(105), [Keysym::Hangul_Hanja], "{names:?} {group}");
                let mut state = xkb::State::new(&map);
                state.update_mask(0, 0, 0, 0, 0, group);
                for code in [108, 105] {
                    state.update_key(Keycode::new(code), xkb::KeyDirection::Down);
                }
                assert_eq!(
                    state.serialize_mods(xkb::STATE_MODS_EFFECTIVE),
                    0,
                    "no modifier is left on them"
                );
            }
        }
    }

    #[test]
    fn a_layout_with_altgr_is_told_wherever_it_is() {
        let none = Replaced::default();
        for (names, altgr) in [
            (&["us"][..], false),
            (&["us", "ru"], false),
            (&["us", "de"], true),
            (&["de", "us"], true),
        ] {
            let Some(map) = compiled(names, none) else {
                return;
            };
            assert_eq!(right_alt_is_altgr(&map), altgr, "{names:?}");
        }
    }

    #[test]
    fn variants_stay_with_their_layouts() {
        assert_eq!(
            lists(&layouts(&["us(dvorak)", "ru", "de(nodeadkeys)"])),
            ["us,ru,de", "dvorak,,nodeadkeys"]
        );
    }
}
