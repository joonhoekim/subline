//! What the board that follows the keymap shows of an input method and of dead keys.

use std::{
    collections::{BTreeMap, BTreeSet},
    sync::Arc,
};

use subline_osk_layout::{
    Action, Arrangement, Form, Gives, Key, Keymap, Layer, Letters, Stroke, Style, View,
};

/// q's and equals' places.
const Q: u32 = 16;
const EQUALS: u32 = 13;

fn key(letters: &Letters, keys_only: bool, layer: Layer, label: &str) -> Option<Key> {
    let arrangement = Arrangement {
        style: Style::Full,
        ..Arrangement::FULL
    };
    let view = View {
        arrangement: &arrangement,
        letters,
        keys_only,
        form: Form::Full,
        size: (952.0, 250.0),
    };
    view.keys(layer).into_iter().find(|k| k.label == label)
}

fn gives(key: &Key) -> Gives {
    match &key.action {
        Action::Type(typed) => typed.gives.clone(),
        other => panic!("{other:?} types nothing"),
    }
}

#[test]
fn a_key_shows_what_the_method_makes_of_it() {
    let names = [((Q, false), "ቅ".to_owned()), ((Q, true), "ቕ".to_owned())];
    let letters = Letters::of_keymap(Arc::new(Keymap::us())).with_names(BTreeMap::from(names));
    let plain = key(&letters, false, Layer::Letters, "ቅ").expect("on q");
    assert_eq!(gives(&plain), Gives::Us('q'));
    let shifted = key(&letters, false, Layer::LettersShift, "ቕ").expect("on Q");
    assert_eq!(gives(&shifted), Gives::Us('Q'));
    assert!(key(&letters, false, Layer::Letters, "w").is_some());
    let bare = key(&letters, true, Layer::Letters, "q").expect("only keys go: the layout's");
    assert_eq!(gives(&bare), Gives::Text("q".into()));
}

#[test]
fn a_dead_key_is_told_from_its_accent() {
    let accent = [(EQUALS, [Some('´'), Some('`'), None, None])];
    let keymap = Keymap::new("German", accent, None);
    let dead = BTreeSet::from([(EQUALS, 0)]);
    let letters = Letters::of_keymap(Arc::new(keymap.with_dead(dead)));
    let acute = key(&letters, false, Layer::Letters, "´").expect("the accent's key");
    let Action::Type(typed) = &acute.action else {
        panic!("it types");
    };
    assert_eq!(typed.gives, Gives::Dead("´".into()));
    assert_eq!(typed.stroke, Some(Stroke::plain(EQUALS)));
    let grave = key(&letters, false, Layer::LettersShift, "`").expect("no dead key");
    assert_eq!(gives(&grave), Gives::Text("`".into()));
}
