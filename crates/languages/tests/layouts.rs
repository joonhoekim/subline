//! The data's layouts against the machine's libxkbcommon and xkeyboard-config.

use std::collections::BTreeSet;

use subline_languages::{Xkb, languages, layouts_for};
use xkbcommon::xkb;

/// None where the machine has no layouts.
fn context() -> Option<xkb::Context> {
    let context = xkb::Context::new(xkb::CONTEXT_NO_FLAGS);
    if keymap(&context, &Xkb::new("us", "")).is_none() {
        eprintln!("skipped: libxkbcommon finds no layouts here");
        return None;
    }
    Some(context)
}

fn keymap(context: &xkb::Context, layout: &Xkb) -> Option<xkb::Keymap> {
    let (name, variant) = (&layout.layout, &layout.variant);
    let flags = xkb::KEYMAP_COMPILE_NO_FLAGS;
    xkb::Keymap::new_from_names(context, "evdev", "pc105", name, variant, None, flags)
}

fn types_a_to_z(keymap: &xkb::Keymap) -> bool {
    let mut left: BTreeSet<u32> = (u32::from(b'a')..=u32::from(b'z')).collect();
    keymap.key_for_each(|keymap, key| {
        for sym in keymap.key_get_syms_by_level(key, 0, 0) {
            left.remove(&sym.raw());
        }
    });
    left.is_empty()
}

fn in_the_data() -> BTreeSet<Xkb> {
    languages()
        .iter()
        .flat_map(|l| {
            let regions = l.regions.iter().filter_map(|r| r.layout.as_ref());
            [&l.layout].into_iter().chain(&l.layouts).chain(regions)
        })
        .cloned()
        .collect()
}

#[test]
fn every_layout_compiles_and_types_latin_letters_where_it_says() {
    let Some(context) = context() else { return };
    for layout in in_the_data() {
        let keymap =
            keymap(&context, &layout).unwrap_or_else(|| panic!("{layout} does not compile"));
        assert_eq!(layout.latin(), types_a_to_z(&keymap), "{layout}");
    }
}

#[test]
fn every_language_has_its_layouts_here() {
    if context().is_none() {
        return;
    }
    for language in languages() {
        let layouts = layouts_for(&language.code);
        assert_eq!(layouts.first(), Some(&language.layout), "{}", language.code);
    }
    let has = |code: &str, layout: &str| layouts_for(code).contains(&layout.parse().unwrap());
    assert!(has("de", "at"), "xkeyboard-config's own list is joined in");
    assert!(has("ru", "us(rus)") || has("ru", "ru(dos)"));
    assert!(!has("en", "us(rus)"));
    assert!(layouts_for("tlh").is_empty());
}
