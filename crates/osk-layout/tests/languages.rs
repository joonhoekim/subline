//! The boards that come with the keyboard: every letter of each language can be typed, in both
//! forms, with and without the short ways on long presses.

use std::{collections::BTreeSet, path::Path, sync::Arc};

use subline_osk_layout::{
    Action, Arrangement, BUILT_IN, Form, Gives, Key, Keymap, Language, Layer, Letters, Style, View,
};

/// What each language is written with: the main letters of CLDR, and the marks and signs its
/// keyboards have. The first is a board's id.
const ALPHABETS: &[(&str, &str)] = &[
    (
        "ar",
        "ا ب ت ث ج ح خ د ذ ر ز س ش ص ض ط ظ ع غ ف ق ك ل م ن ه و ي ء آ أ ؤ إ ئ ة ى َ ِ ُ ّ ْ ً ٍ ٌ لا ، ؛ ؟",
    ),
    (
        "bn",
        "অ আ ই ঈ উ ঊ ঋ এ ঐ ও ঔ ক খ গ ঘ ঙ চ ছ জ ঝ ঞ ট ঠ ড ঢ ণ ত থ দ ধ ন প ফ ব ভ ম য র ল শ ষ স হ ড় ঢ় য় ৎ ং ঃ ঁ া ি ী ু ূ ৃ ে ৈ ো ৌ ্ ।",
    ),
    ("cangjie", ""),
    (
        "cs",
        "a á b c č d ď e é ě f g h i í j k l m n ň o ó p q r ř s š t ť u ú ů v w x y ý z ž",
    ),
    (
        "de",
        "a ä b c d e f g h i j k l m n o ö p q r s ß t u ü v w x y z",
    ),
    (
        "el",
        "α ά β γ δ ε έ ζ η ή θ ι ί ϊ ΐ κ λ μ ν ξ ο ό π ρ σ ς τ υ ύ ϋ ΰ φ χ ψ ω ώ Ά Έ Ή Ί Ό Ύ Ώ Ϊ Ϋ Σ Ω",
    ),
    (
        "es",
        "a á b c d e é f g h i í j k l m n ñ o ó p q r s t u ú ü v w x y z ¿ ¡",
    ),
    (
        "fa",
        "ا ب پ ت ث ج چ ح خ د ذ ر ز ژ س ش ص ض ط ظ ع غ ف ق ک گ ل م ن و ه ی آ أ ؤ ئ ء ة \u{200c} ، ؛ ؟",
    ),
    (
        "fr",
        "a à â æ b c ç d e é è ê ë f g h i î ï j k l m n o ô œ p q r s t u ù û ü v w x y ÿ z É À Ç",
    ),
    (
        "he",
        "א ב ג ד ה ו ז ח ט י כ ך ל מ ם נ ן ס ע פ ף צ ץ ק ר ש ת ׳ ״",
    ),
    (
        "hi",
        "अ आ इ ई उ ऊ ऋ ए ऐ ओ औ ऑ ऍ क ख ग घ ङ च छ ज झ ञ ट ठ ड ढ ण त थ द ध न प फ ब भ म य र ल व श ष स ह ळ ा ि ी ु ू ृ े ै ो ौ ॉ ॅ ् ं ँ ः ़ ऽ ॐ । क्ष त्र ज्ञ",
    ),
    (
        "hy",
        "ա բ գ դ ե զ է ը թ ժ ի լ խ ծ կ հ ձ ղ ճ մ յ ն շ ո չ պ ջ ռ ս վ տ ր ց ւ փ ք օ ֆ և Ա Խ Շ ։ ՞ ՜ ՛ ՝",
    ),
    (
        "ja",
        "a b c d e f g h i j k l m n o p q r s t u v w x y z ー 、 。",
    ),
    (
        "ja-flick",
        "あ い う え お か き く け こ さ し す せ そ た ち つ て と な に ぬ ね の は ひ ふ へ ほ ま み む め も や ゆ よ ら り る れ ろ わ を ん ー 、 。",
    ),
    (
        "ka",
        "ა ბ გ დ ე ვ ზ თ ი კ ლ მ ნ ო პ ჟ რ ს ტ უ ფ ქ ღ ყ შ ჩ ც ძ წ ჭ ხ ჯ ჰ",
    ),
    ("ko", ""),
    (
        "pl",
        "a ą b c ć d e ę f g h i j k l ł m n ń o ó p q r s ś t u v w x y z ź ż Ą Ł Ż",
    ),
    (
        "pt",
        "a á à â ã b c ç d e é ê f g h i í j k l m n o ó ô õ p q r s t u ú v w x y z",
    ),
    (
        "ru",
        "а б в г д е ё ж з и й к л м н о п р с т у ф х ц ч ш щ ъ ы ь э ю я Ё Ъ",
    ),
    (
        "th",
        "ก ข ฃ ค ฅ ฆ ง จ ฉ ช ซ ฌ ญ ฎ ฏ ฐ ฑ ฒ ณ ด ต ถ ท ธ น บ ป ผ ฝ พ ฟ ภ ม ย ร ฤ ล ฦ ว ศ ษ ส ห ฬ อ ฮ ะ ั า ำ ิ ี ึ ื ุ ู ฺ เ แ โ ใ ไ ๅ ๆ ็ ่ ้ ๊ ๋ ์ ํ ฯ ฿",
    ),
    (
        "tr",
        "a b c ç d e f g ğ h ı i j k l m n o ö p r s ş t u ü v y z İ I Ğ",
    ),
    (
        "uk",
        "а б в г ґ д е є ж з и і ї й к л м н о п р с т у ф х ц ч ш щ ь ю я ʼ Ґ Ї",
    ),
    (
        "vi",
        "a ă â b c d đ e ê f g h i j k l m n o ô ơ p q r s t u ư v w x y z á à ả ã ạ é ý ỵ Đ Ơ",
    ),
    ("zh-bopomofo", "， 。"),
    (
        "zh-pinyin",
        "a b c d e f g h i j k l m n o p q r s t u v w x y z ， 。",
    ),
];

fn given(key: &Key) -> Option<String> {
    match &key.action {
        Action::Type(typed) => Some(match &typed.gives {
            Gives::Text(text) | Gives::Dead(text) => text.clone(),
            Gives::Us(c) => format!("us {c}"),
        }),
        _ => None,
    }
}

/// Everything the letters pages type.
fn reached(letters: &Letters, form: Form, shortcuts: bool) -> BTreeSet<String> {
    let arrangement = Arrangement {
        style: Style::Mobile,
        split_style: Style::Mobile,
        ..Arrangement::FULL
    };
    let view = View {
        arrangement: &arrangement,
        letters,
        keys_only: false,
        form,
        size: (1000.0, 250.0),
    };
    let mut out = BTreeSet::new();
    for layer in [Layer::Letters, Layer::LettersShift] {
        if layer == Layer::LettersShift && !letters.has_shift() {
            continue;
        }
        for key in view.keys(layer) {
            let others = view.alternates(layer, &key, shortcuts);
            out.extend(
                [&key]
                    .into_iter()
                    .chain(&key.flick)
                    .chain(&others)
                    .filter_map(given),
            );
        }
    }
    out
}

fn board(id: &str) -> Letters {
    Letters::built_in(id, Arc::new(Keymap::us())).unwrap()
}

#[test]
fn every_file_in_the_folder_is_built_in_and_reads() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("languages");
    let files: BTreeSet<String> = std::fs::read_dir(dir)
        .unwrap()
        .map(|f| f.unwrap().path())
        .filter(|p| p.extension().is_some_and(|e| e == "toml"))
        .map(|p| p.file_stem().unwrap().to_str().unwrap().to_owned())
        .collect();
    let built_in: BTreeSet<String> = BUILT_IN.iter().map(|(id, _)| (*id).to_owned()).collect();
    assert_eq!(files, built_in);
    let tested: BTreeSet<String> = ALPHABETS.iter().map(|(id, _)| (*id).to_owned()).collect();
    assert_eq!(files, tested, "each with its alphabet here");
    for (id, text) in BUILT_IN {
        Language::parse(text).unwrap_or_else(|e| panic!("{id}: {e}"));
        assert!(text.starts_with("# "), "{id}: its origin first");
    }
}

#[test]
fn every_letter_can_be_typed() {
    for (id, alphabet) in ALPHABETS {
        let letters = board(id);
        for form in [Form::Full, Form::Split] {
            for shortcuts in [true, false] {
                let reached = reached(&letters, form, shortcuts);
                let missing: Vec<&str> = alphabet
                    .split(' ')
                    .filter(|l| !l.is_empty() && !reached.contains(*l))
                    .collect();
                assert!(missing.is_empty(), "{id} {form:?}: no {missing:?}");
            }
        }
    }
}

#[test]
fn an_input_methods_keys_are_all_there() {
    for (id, keys) in [
        ("ko", "qwertyuiopasdfghjklzxcvbnmQWERTOP"),
        ("zh-bopomofo", "1234567890-qwertyuiopasdfghjkl;zxcvbnm,./"),
        ("cangjie", "qwertyuiopasdfghjklzxcvbnm"),
    ] {
        for form in [Form::Full, Form::Split] {
            let reached = reached(&board(id), form, false);
            for key in keys.chars() {
                assert!(
                    reached.contains(&format!("us {key}")),
                    "{id} {form:?}: {key}"
                );
            }
        }
    }
}

#[test]
fn keys_stay_in_rows_a_finger_can_hit() {
    for (id, _) in BUILT_IN {
        let letters = board(id);
        let arrangement = Arrangement {
            style: Style::Mobile,
            split_style: Style::Mobile,
            ..Arrangement::FULL
        };
        for (form, width) in [(Form::Full, 800.0), (Form::Split, 1280.0)] {
            let view = View {
                arrangement: &arrangement,
                letters: &letters,
                keys_only: false,
                form,
                size: (width, 250.0),
            };
            let keys = view.keys(Layer::Letters);
            let right = |k: &Key| k.rect.0 + k.rect.2;
            let enter = keys.iter().find(|k| k.action == Action::Enter).unwrap();
            assert!(
                (right(enter) - width).abs() < 1e-6,
                "{id} {form:?}: the bottom row to the edge"
            );
            for key in keys {
                let (x, y, w, h) = key.rect;
                assert!(
                    w > 60.0 && h >= 50.0,
                    "{id} {form:?}: {} {w}x{h}",
                    key.label
                );
                assert!(
                    x >= -1e-6 && x + w <= width + 1e-6 && y + h <= 250.0 + 1e-6,
                    "{id} {form:?}: {} within the board",
                    key.label
                );
            }
        }
    }
}

#[test]
fn shift_over_a_long_press_gives_capitals() {
    let mobile = Arrangement {
        style: Style::Mobile,
        ..Arrangement::FULL
    };
    let ru = board("ru");
    let view = View {
        arrangement: &mobile,
        letters: &ru,
        keys_only: false,
        form: Form::Full,
        size: (1000.0, 250.0),
    };
    let offered = |layer, label: &str| -> Vec<String> {
        let keys = view.keys(layer);
        let key = keys.iter().find(|k| k.label == label).unwrap();
        let others = view.alternates(layer, key, true);
        others.into_iter().map(|k| k.label).collect()
    };
    assert_eq!(offered(Layer::Letters, "е"), ["ё", "Е", "5"]);
    assert_eq!(offered(Layer::LettersShift, "Е"), ["Ё", "е", "5"]);
}

#[test]
fn the_twelve_keys_are_whole_on_the_right_in_landscape() {
    let mobile = Arrangement {
        split_style: Style::Mobile,
        ..Arrangement::FULL
    };
    let letters = board("ja-flick");
    let view = View {
        arrangement: &mobile,
        letters: &letters,
        keys_only: false,
        form: Form::Split,
        size: (1280.0, 250.0),
    };
    let keys = view.keys(Layer::Letters);
    let kana: Vec<&Key> = keys.iter().filter(|k| !k.flick.is_empty()).collect();
    assert_eq!(kana.len(), 11, "each once, and ゛゜小");
    assert!(kana.iter().all(|k| k.rect.0 > 640.0));
    let ka = kana.iter().find(|k| k.label == "か").unwrap();
    let five: Vec<&str> = ka.flick.iter().map(|k| k.label.as_str()).collect();
    assert_eq!(five, ["か", "き", "く", "け", "こ"]);
    assert!(keys.iter().any(|k| k.action == Action::CycleKana));
    assert!(!keys.iter().any(|k| k.action == Action::Shift));
}

/// Where only keys go, nothing shows that no key types.
#[test]
fn only_keys_shows_what_the_keymap_types() {
    let us = Keymap::us();
    for (id, _) in BUILT_IN {
        for style in Style::ALL {
            let letters = board(id);
            let arrangement = Arrangement {
                style,
                ..Arrangement::FULL
            };
            let view = View {
                arrangement: &arrangement,
                letters: letters.shown(true),
                keys_only: true,
                form: Form::Full,
                size: (1000.0, 250.0),
            };
            for layer in [
                Layer::Letters,
                Layer::LettersShift,
                Layer::Symbols,
                Layer::Symbols2,
                Layer::Function,
            ] {
                for key in view.keys(layer) {
                    for k in [&key]
                        .into_iter()
                        .chain(&view.alternates(layer, &key, true))
                    {
                        if let Some(text) = given(k) {
                            assert!(us.stroke(&text).is_some(), "{id} {layer:?}: {text}");
                            if !"()[]{}<>".contains(&text) {
                                assert_eq!(k.label, text, "{id}: as it goes in");
                            }
                        }
                    }
                }
            }
        }
    }
    assert!(board("ko").composed() && !board("ru").composed());
}

#[test]
fn native_digits_commas_and_brackets() {
    let mobile = Arrangement {
        style: Style::Mobile,
        ..Arrangement::FULL
    };
    let ar = board("ar");
    let view = View {
        arrangement: &mobile,
        letters: &ar,
        keys_only: false,
        form: Form::Full,
        size: (1000.0, 250.0),
    };
    let symbols = view.keys(Layer::Symbols);
    let find = |text: &str| {
        symbols
            .iter()
            .find(|k| given(k).as_deref() == Some(text))
            .unwrap_or_else(|| panic!("no {text}"))
    };
    let one = view.alternates(Layer::Symbols, find("١"), false);
    assert_eq!(one[0].label, "1", "the other digits on a long press");
    find("،");
    assert_eq!(find("(").label, ")", "as it looks in right-to-left text");
    assert!(symbols.iter().any(|k| k.label == "أ ب ج"));
}

#[test]
fn a_file_with_anything_unknown_is_broken() {
    let broken = |text: &str| Language::parse(text).unwrap_err();
    let ok = "version = 1\nname = \"x\"\nletters = [\"a b\"]\n";
    assert!(Language::parse(ok).is_ok());
    for (more, told) in [
        ("colour = 1", "colour"),
        ("shift = [\"A\"]", "shift"),
        ("types = [\"a B\"]", "types 1, key 2"),
        ("digits = \"1 2\"", "ten"),
        ("direction = \"up\"", "direction"),
        ("kind = \"flick\"", "4 rows"),
        ("[long]\nc = \"ç\"", "long.c"),
        ("comma = \", a\\u0000b\"", "control"),
    ] {
        let why = broken(&format!("{ok}{more}\n"));
        assert!(why.contains(told), "{more}: {why}");
    }
    assert!(broken("version = 2\nname = \"x\"\nletters = [\"a\"]\n").contains("version"));
    assert!(broken("version = 1\nletters = [\"a\"]\n").contains("name"));
    let wide = format!(
        "version = 1\nname = \"x\"\nletters = [\"{}\"]\n",
        "a ".repeat(14)
    );
    assert!(broken(&wide).contains("13"));
}

/// xkeyboard-config has a layout, `empty`, that types nothing.
#[test]
fn a_layout_without_letters_has_a_board() {
    let letters = Letters::of_keymap(Arc::new(Keymap::new("Empty", [], None)));
    for style in Style::ALL {
        let arrangement = Arrangement {
            style,
            ..Arrangement::FULL
        };
        for form in [Form::Full, Form::Split] {
            let view = View {
                arrangement: &arrangement,
                letters: &letters,
                keys_only: false,
                form,
                size: (1000.0, 250.0),
            };
            for layer in [Layer::Letters, Layer::LettersShift, Layer::Symbols] {
                assert!(!view.keys(layer).is_empty(), "{form:?} {layer:?}");
            }
        }
    }
}
