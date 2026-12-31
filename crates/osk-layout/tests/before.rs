//! Korean and US English, key for key: what each key shows, types, offers on a long press and
//! where it is, on each supported board and form. `UPDATE_BOARDS=1` writes the list anew.

use std::{fmt::Write, sync::Arc};

use subline_osk_layout::{
    Action, Arrangement, Form, Gives, Key, Keymap, Layer, Letters, Style, View,
};

fn typed(key: &Key) -> String {
    match &key.action {
        Action::Type(typed) => match &typed.gives {
            Gives::Text(text) | Gives::Dead(text) => format!("types {text}"),
            Gives::Us(c) => format!("types {c}"),
        },
        other => format!("{other:?}"),
    }
}

fn list() -> String {
    let us = Arc::new(Keymap::us());
    let korean = Letters::built_in("ko", us.clone()).unwrap();
    let english = Letters::of_keymap(us);
    let layers = [
        ("hangul", &korean, Layer::Letters),
        ("hangul shifted", &korean, Layer::LettersShift),
        ("latin", &english, Layer::Letters),
        ("latin shifted", &english, Layer::LettersShift),
        ("symbols", &korean, Layer::Symbols),
        ("symbols2", &korean, Layer::Symbols2),
        ("function", &korean, Layer::Function),
    ];
    let mut out = String::new();
    for style in Style::ALL {
        let arrangement = Arrangement {
            style,
            split_style: style,
            ..Arrangement::FULL
        };
        for (form, size) in [(Form::Full, (952.0, 250.0)), (Form::Split, (1520.0, 250.0))] {
            if style == Style::Wide && form == Form::Full {
                continue;
            }
            for (name, letters, layer) in layers {
                let view = View {
                    arrangement: &arrangement,
                    letters,
                    keys_only: false,
                    form,
                    size,
                };
                writeln!(out, "# {} {form:?} {name}", style.name()).unwrap();
                let hints = view.hints(layer, true);
                for key in view.keys(layer) {
                    let (x, y, w, h) = key.rect;
                    write!(
                        out,
                        "{x:.2} {y:.2} {w:.2} {h:.2} | {} | {}",
                        key.label,
                        typed(&key)
                    )
                    .unwrap();
                    for other in view.alternates(layer, &key, true) {
                        write!(out, " | {} {}", other.label, typed(&other)).unwrap();
                    }
                    if let Some((_, left, right)) = hints.iter().find(|h| h.0 == key.rect) {
                        let shown = |h: &Option<String>| h.clone().unwrap_or_default();
                        write!(out, " | hints {}", shown(left)).unwrap();
                        if let Some(right) = right {
                            write!(out, " {right}").unwrap();
                        }
                    }
                    out.push('\n');
                }
            }
        }
    }
    out
}

#[test]
fn korean_and_us_english_are_as_they_were() {
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/before.txt");
    let now = list();
    if std::env::var_os("UPDATE_BOARDS").is_some() {
        std::fs::write(path, &now).unwrap();
    }
    let before = std::fs::read_to_string(path).unwrap();
    for (n, (now, before)) in now.lines().zip(before.lines()).enumerate() {
        assert_eq!(now, before, "line {}", n + 1);
    }
    assert_eq!(now.lines().count(), before.lines().count());
}

#[test]
fn the_other_pages_are_the_same_in_both_languages() {
    let us = Arc::new(Keymap::us());
    let letters = [
        Letters::built_in("ko", us.clone()).unwrap(),
        Letters::of_keymap(us),
    ];
    for style in Style::ALL {
        let arrangement = Arrangement {
            style,
            ..Arrangement::FULL
        };
        for layer in [Layer::Symbols, Layer::Symbols2, Layer::Function] {
            let [korean, english] = [0, 1].map(|i| {
                View {
                    arrangement: &arrangement,
                    letters: &letters[i],
                    keys_only: false,
                    form: Form::Full,
                    size: (952.0, 250.0),
                }
                .keys(layer)
            });
            assert_eq!(korean, english, "{style:?} {layer:?}");
        }
    }
}
