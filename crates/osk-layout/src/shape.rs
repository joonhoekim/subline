//! A keyboard shape as data: the pages of keys a TOML file writes. The built-in boards are such
//! files; a file of one's own replaces the pages it writes. Anything it does not know makes it
//! broken as a whole, so a typo is told, not guessed at.

use crate::{Action, Layer, Modifier, keymap::named_keys};

pub(crate) const MAX_ROWS: usize = 8;
pub(crate) const MAX_KEYS: usize = 30;
const MAX_LABEL: usize = 16;
const MAX_LONG: usize = 8;
const WIDTH: (f64, f64) = (0.25, 15.0);
const UNITS: (f64, f64) = (4.0, 30.0);

/// A page of keys. The pages of letters have a shifted twin made from the same keys.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Page {
    Letters,
    /// The letters of a language whose keys are flicked, in place of `Letters`.
    Flick,
    Symbols,
    Symbols2,
    Function,
}

impl Page {
    pub const ALL: [Self; 5] = [
        Self::Letters,
        Self::Flick,
        Self::Symbols,
        Self::Symbols2,
        Self::Function,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Self::Letters => "letters",
            Self::Flick => "flick",
            Self::Symbols => "symbols",
            Self::Symbols2 => "symbols2",
            Self::Function => "function",
        }
    }
}

/// Which of a language's rows of letters stand at a place.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Rows {
    /// Every row but the last, one below the other.
    Rest,
    /// The next row not placed yet.
    Next,
}

/// A key the language may have its own character for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Part {
    Comma,
    Period,
}

/// What a key is.
#[derive(Debug, Clone, PartialEq)]
pub enum ShapeKey {
    /// Types `plain`, or `shift` (the capital when not given) with Shift.
    Char {
        plain: char,
        shift: Option<char>,
    },
    /// A key position: shows what the input method makes of it, else `own` or what the keymap
    /// says.
    Code {
        code: u32,
        own: Option<(char, Option<char>)>,
    },
    Action(Action),
    /// Letters of the language, a key each.
    Letters(Rows),
}

#[derive(Debug, Clone, PartialEq)]
pub struct KeyDef {
    pub key: ShapeKey,
    /// What it shows if not its own; `shift_label` on the shifted twin, else `label`.
    pub label: Option<String>,
    pub shift_label: Option<String>,
    /// In key units.
    pub width: f64,
    /// Offered on a long press after what the page's `long` finds.
    pub long: Vec<char>,
    /// Each letter offers on a long press the character in the same row and order on this page.
    pub long_from: Option<Page>,
    pub part: Option<Part>,
}

impl KeyDef {
    pub fn new(key: ShapeKey, width: f64) -> Self {
        Self {
            key,
            label: None,
            shift_label: None,
            width,
            long: Vec::new(),
            long_from: None,
            part: None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct RowDef {
    pub keys: Vec<KeyDef>,
    /// On the split keyboard the keys before this go left. Without it a row is cut at its space
    /// bar, or in half.
    pub split: Option<usize>,
    /// Key units left empty before the first key.
    pub indent: f64,
}

/// Where a long press looks for what else a key types.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LongFrom {
    /// The same key on the shifted twin (or the plain one, shifted).
    Shift,
    /// The key in the same place on another page.
    Page(Page),
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct PageDef {
    /// The width its rows are spread over, if not the shape's.
    pub units: Option<f64>,
    pub rows: Vec<RowDef>,
    pub long: Vec<LongFrom>,
}

/// A keyboard shape: pages of rows of keys.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Shape {
    /// The width every row is spread over, in key units; a wider row spreads over its own.
    pub units: Option<f64>,
    pub pages: Vec<(Page, PageDef)>,
}

impl Shape {
    pub fn page(&self, page: Page) -> Option<&PageDef> {
        self.pages.iter().find(|(p, _)| *p == page).map(|(_, d)| d)
    }
}

/// The words `action` takes.
fn action(word: &str) -> Option<Action> {
    Some(match word {
        "shift" => Action::Shift,
        "backspace" => Action::Backspace,
        "space" => Action::Space,
        "enter" => Action::Enter,
        "language" => Action::Language,
        "symbols" => Action::Symbols,
        "function" => Action::Function,
        "ctrl" => Action::Mod(Modifier::Ctrl),
        "alt" => Action::Mod(Modifier::Alt),
        "super" => Action::Mod(Modifier::Super),
        "letters" => Action::Page(None),
        "cycle_kana" => Action::CycleKana,
        "symbols_page" => Action::Page(Some(Layer::Symbols)),
        "symbols2_page" => Action::Page(Some(Layer::Symbols2)),
        "function_page" => Action::Page(Some(Layer::Function)),
        _ => {
            return named_keys()
                .iter()
                .find(|(name, _, _)| *name == word)
                .map(|(_, code, _)| Action::Key(*code));
        }
    })
}

/// The word a shape file (and a sound pack) names `action` by.
pub fn action_word(action: &Action) -> Option<&'static str> {
    action_words()
        .into_iter()
        .find(|w| self::action(w).as_ref() == Some(action))
}

/// Every word an action can be named by.
pub fn action_words() -> Vec<&'static str> {
    let mut words = vec![
        "shift",
        "backspace",
        "space",
        "enter",
        "language",
        "symbols",
        "function",
        "ctrl",
        "alt",
        "super",
        "letters",
        "cycle_kana",
        "symbols_page",
        "symbols2_page",
        "function_page",
    ];
    words.extend(named_keys().iter().map(|(name, _, _)| *name));
    words
}

fn actions() -> String {
    action_words().join(", ")
}

fn one_char(value: &toml::Value, at: &str) -> Result<char, String> {
    let text = value
        .as_str()
        .ok_or_else(|| format!("{at}: one character in quotes"))?;
    let mut chars = text.chars();
    match (chars.next(), chars.next()) {
        (Some(c), None) if !c.is_control() => Ok(c),
        _ => Err(format!("{at}: {text:?} is not one character")),
    }
}

fn number(value: &toml::Value, at: &str, range: (f64, f64), unit: &str) -> Result<f64, String> {
    let n = value
        .as_float()
        .or_else(|| value.as_integer().map(|i| i as f64))
        .ok_or_else(|| format!("{at}: a number"))?;
    if !(range.0..=range.1).contains(&n) {
        return Err(format!("{at}: from {} to {} {unit}", range.0, range.1));
    }
    Ok(n)
}

fn label(value: &toml::Value, at: &str) -> Result<String, String> {
    let text = value
        .as_str()
        .filter(|t| t.chars().count() <= MAX_LABEL && !t.chars().any(char::is_control))
        .ok_or_else(|| format!("{at}: text of at most {MAX_LABEL} characters"))?;
    Ok(text.to_owned())
}

fn key(value: &toml::Value, at: &str) -> Result<KeyDef, String> {
    if value.is_str() {
        return Ok(KeyDef::new(
            ShapeKey::Char {
                plain: one_char(value, at)?,
                shift: None,
            },
            1.0,
        ));
    }
    let table = value.as_table().ok_or_else(|| {
        format!("{at}: a character in quotes or {{ char = … }}, {{ code = … }}, {{ action = … }}, {{ letters = … }}")
    })?;
    let (mut what, mut char, mut shift) = (None, None, None);
    let mut def = KeyDef::new(ShapeKey::Letters(Rows::Next), 1.0);
    for (name, value) in table {
        let at = format!("{at}.{name}");
        match name.as_str() {
            "code" | "action" | "letters" if what.is_some() => {
                return Err(format!("{at}: a key is one of code, action and letters"));
            }
            "char" => char = Some(one_char(value, &at)?),
            "code" => {
                let code = value
                    .as_integer()
                    .filter(|c| (1..=255).contains(c))
                    .ok_or_else(|| format!("{at}: an evdev key code from 1 to 255"))?;
                what = Some(ShapeKey::Code {
                    code: code as u32,
                    own: None,
                });
            }
            "action" => {
                let word = value
                    .as_str()
                    .ok_or_else(|| format!("{at}: one of {}", actions()))?;
                what = Some(ShapeKey::Action(action(word).ok_or_else(|| {
                    format!("{at}: {word:?} is not one of {}", actions())
                })?));
            }
            "letters" => {
                what = Some(ShapeKey::Letters(match value.as_str() {
                    Some("rest") => Rows::Rest,
                    Some("next") => Rows::Next,
                    _ => return Err(format!("{at}: rest or next")),
                }))
            }
            "part" => {
                def.part = Some(match value.as_str() {
                    Some("comma") => Part::Comma,
                    Some("period") => Part::Period,
                    _ => return Err(format!("{at}: comma or period")),
                })
            }
            "long_from" => def.long_from = Some(page_named(value, &at)?),
            "shift" => shift = Some(one_char(value, &at)?),
            "label" => def.label = Some(label(value, &at)?),
            "shift_label" => def.shift_label = Some(label(value, &at)?),
            "long" => {
                let list = value
                    .as_array()
                    .filter(|l| l.len() <= MAX_LONG)
                    .ok_or_else(|| format!("{at}: [ … ] of at most {MAX_LONG} characters"))?;
                def.long = list
                    .iter()
                    .enumerate()
                    .map(|(i, c)| one_char(c, &format!("{at} {}", i + 1)))
                    .collect::<Result<_, _>>()?;
            }
            "width" => def.width = number(value, &at, WIDTH, "key units")?,
            other => {
                return Err(format!(
                    "{at}: {other} is not a key's; char, shift, code, action, letters, label, shift_label, long, long_from, part or width"
                ));
            }
        }
    }
    def.key = match (what, char) {
        (None, Some(plain)) => ShapeKey::Char { plain, shift },
        (Some(ShapeKey::Code { code, .. }), Some(plain)) => ShapeKey::Code {
            code,
            own: Some((plain, shift)),
        },
        (Some(_), Some(_)) => {
            return Err(format!(
                "{at}: a key is one of char, code, action and letters"
            ));
        }
        (Some(_), None) if shift.is_some() => return Err(format!("{at}: shift goes with char")),
        (Some(what), None) => what,
        (None, None) => return Err(format!("{at}: one of char, code, action and letters")),
    };
    let is_char = matches!(def.key, ShapeKey::Char { .. });
    if def.shift_label.is_some() && !is_char {
        return Err(format!("{at}: shift_label goes with char"));
    }
    if def.part.is_some() && !is_char {
        return Err(format!("{at}: part goes with char"));
    }
    if def.long_from.is_some() && !matches!(def.key, ShapeKey::Letters(_)) {
        return Err(format!("{at}: long_from goes with letters"));
    }
    Ok(def)
}

fn page_named(value: &toml::Value, at: &str) -> Result<Page, String> {
    let word = value.as_str().unwrap_or_default();
    Page::ALL
        .into_iter()
        .find(|p| p.name() == word)
        .ok_or_else(|| format!("{at}: {word:?} is not a page"))
}

fn rows(value: &toml::Value, at: &str) -> Result<Vec<RowDef>, String> {
    let rows = value
        .as_array()
        .filter(|r| !r.is_empty())
        .ok_or_else(|| format!("{at}: written [[{at}]]"))?;
    if rows.len() > MAX_ROWS {
        return Err(format!("{at}: more than {MAX_ROWS} rows"));
    }
    let mut out = Vec::new();
    for (n, row) in rows.iter().enumerate() {
        let at = format!("{at} {}", n + 1);
        let table = row
            .as_table()
            .ok_or_else(|| format!("{at}: written [[row]]"))?;
        let mut def = RowDef::default();
        let mut keys = None;
        for (name, value) in table {
            match name.as_str() {
                "keys" => {
                    keys = Some(
                        value
                            .as_array()
                            .ok_or_else(|| format!("{at}: keys = [ … ]"))?,
                    )
                }
                "split" => {
                    let split = value
                        .as_integer()
                        .filter(|&s| s > 0)
                        .ok_or_else(|| format!("{at}: split, the number of keys on the left"))?;
                    def.split = Some(split as usize);
                }
                "indent" => {
                    def.indent = number(value, &format!("{at}.indent"), (0.0, 4.0), "key units")?
                }
                other => {
                    return Err(format!(
                        "{at}: {other} is not a row's; keys, split or indent"
                    ));
                }
            }
        }
        let keys = keys
            .filter(|k| !k.is_empty())
            .ok_or_else(|| format!("{at}: no keys"))?;
        if keys.len() > MAX_KEYS {
            return Err(format!("{at}: more than {MAX_KEYS} keys"));
        }
        def.keys = keys
            .iter()
            .enumerate()
            .map(|(i, k)| key(k, &format!("{at}, key {}", i + 1)))
            .collect::<Result<_, _>>()?;
        if def.split.is_some_and(|s| s >= def.keys.len()) {
            return Err(format!("{at}: split leaves no key on the right"));
        }
        out.push(def);
    }
    Ok(out)
}

fn page(value: &toml::Value, name: &str) -> Result<PageDef, String> {
    let table = value
        .as_table()
        .ok_or_else(|| format!("{name}: written [{name}]"))?;
    let mut def = PageDef::default();
    for (key, value) in table {
        match key.as_str() {
            "row" => def.rows = rows(value, &format!("{name}.row"))?,
            "units" => {
                def.units = Some(number(value, &format!("{name}.units"), UNITS, "key units")?)
            }
            "long" => {
                let list = value
                    .as_array()
                    .ok_or_else(|| format!("{name}.long: [ … ] of shift and page names"))?;
                for word in list {
                    def.long.push(match word.as_str() {
                        Some("shift") => LongFrom::Shift,
                        _ => LongFrom::Page(page_named(word, &format!("{name}.long"))?),
                    });
                }
            }
            other => {
                return Err(format!(
                    "{name}.{other}: not a page's; [[{name}.row]], units or long"
                ));
            }
        }
    }
    if def.rows.is_empty() {
        return Err(format!("{name}: no [[{name}.row]]"));
    }
    let placed: Vec<Rows> = def
        .rows
        .iter()
        .flat_map(|r| &r.keys)
        .filter_map(|k| match k.key {
            ShapeKey::Letters(rows) => Some(rows),
            ShapeKey::Char { .. } | ShapeKey::Code { .. } | ShapeKey::Action(_) => None,
        })
        .collect();
    // A board may have one row of letters or four: none may be left without a place.
    let whole = match name {
        "letters" => placed.is_empty() || placed == [Rows::Rest, Rows::Next],
        "flick" => placed == [Rows::Next; 4],
        _ => placed.is_empty(),
    };
    if !whole {
        return Err(format!(
            "{name}: letters are \"rest\" and then \"next\" on [letters], four times \"next\" on [flick], and nowhere else"
        ));
    }
    let alone = |r: &RowDef| {
        r.keys.len() == 1
            || !r
                .keys
                .iter()
                .any(|k| k.key == ShapeKey::Letters(Rows::Rest))
    };
    if !def.rows.iter().all(alone) {
        return Err(format!("{name}: letters = \"rest\" has a row to itself"));
    }
    Ok(def)
}

/// Reads a shape (`version = 3`): pages `[letters]`, `[flick]`, `[symbols]`, `[symbols2]` and
/// `[function]`, each with `[[<page>.row]]`.
pub fn parse(text: &str) -> Result<Shape, String> {
    let table: toml::Table = text
        .parse()
        .map_err(|e: toml::de::Error| format!("TOML: {}", e.message()))?;
    if table.get("version").and_then(|v| v.as_integer()) != Some(3) {
        return Err("version: 3".into());
    }
    let mut shape = Shape::default();
    for (key, value) in &table {
        match key.as_str() {
            "version" => {}
            "name" => {
                value.as_str().ok_or("name: text")?;
            }
            "units" => shape.units = Some(number(value, "units", UNITS, "key units")?),
            name if Page::ALL.iter().any(|p| p.name() == name) => {
                let p = Page::ALL.into_iter().find(|p| p.name() == name).unwrap();
                shape.pages.push((p, page(value, name)?));
            }
            other => {
                return Err(format!(
                    "{other}: not a key of a keyboard shape; version, name, units, [letters], [flick], [symbols], [symbols2] or [function]"
                ));
            }
        }
    }
    if shape.pages.is_empty() {
        return Err("no page".into());
    }
    Ok(shape)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_shape_reads_its_keys() {
        let shape = parse(
            r#"version = 3
name = "mine"
[letters]
[[letters.row]]
keys = ["q", { char = "ä", shift = "Ä" }, { code = 16 }, { action = "backspace", width = 2 }]
[[letters.row]]
keys = [{ action = "esc", label = "Esc!" }, { action = "space", width = 6.5 }]
"#,
        )
        .unwrap();
        let rows = &shape.page(Page::Letters).unwrap().rows;
        assert_eq!(
            rows[0].keys[0],
            KeyDef::new(
                ShapeKey::Char {
                    plain: 'q',
                    shift: None
                },
                1.0
            )
        );
        assert_eq!(
            rows[0].keys[1].key,
            ShapeKey::Char {
                plain: 'ä',
                shift: Some('Ä')
            }
        );
        assert_eq!(
            rows[0].keys[2].key,
            ShapeKey::Code {
                code: 16,
                own: None
            }
        );
        assert_eq!(
            rows[0].keys[3],
            KeyDef::new(ShapeKey::Action(Action::Backspace), 2.0)
        );
        assert_eq!(
            (&rows[1].keys[0].key, rows[1].keys[0].label.as_deref()),
            (&ShapeKey::Action(Action::Key(1)), Some("Esc!"))
        );
    }

    #[test]
    fn anything_unknown_breaks_it_with_where() {
        let broken = |text: &str| parse(text).unwrap_err();
        assert!(broken("").contains("version"));
        assert!(
            broken("version = 2\n[letters]\n[[letters.row]]\nkeys = [\"a\"]\n").contains("version")
        );
        assert!(
            broken("version = 3\ncolour = 1\n[letters]\n[[letters.row]]\nkeys = [\"a\"]\n")
                .contains("colour")
        );
        assert!(
            broken("version = 3\n[letters]\n[[letters.row]]\nkeys = [\"ab\"]\n")
                .contains("letters.row 1, key 1")
        );
        assert!(
            broken("version = 3\n[letters]\n[[letters.row]]\nkeys = [{ action = \"jump\" }]\n")
                .contains("jump")
        );
        assert!(
            broken("version = 3\n[letters]\n[[letters.row]]\nkeys = [{ action = \"esc\", code = 30 }]\n")
                .contains("one of")
        );
        assert!(
            broken(
                "version = 3\n[letters]\n[[letters.row]]\nkeys = [{ code = 30, shift = \"A\" }]\n"
            )
            .contains("shift goes with char")
        );
        assert!(
            broken(
                "version = 3\n[letters]\n[[letters.row]]\nkeys = [{ char = \"a\", width = 99 }]\n"
            )
            .contains("width")
        );
        assert!(
            broken(
                "version = 3\n[letters]\n[[letters.row]]\nkeys = [{ char = \"a\", size = 2 }]\n"
            )
            .contains("size")
        );
    }

    #[test]
    fn a_shape_writes_pages() {
        let shape = parse(
            r#"version = 3
units = 10
[symbols]
[[symbols.row]]
keys = ["1", "2"]
[letters]
long = ["shift", "symbols"]
[[letters.row]]
split = 1
keys = [{ char = "q", shift = "Q", label = "ㅂ", shift_label = "ㅃ", long = ["1"] }, "w"]
"#,
        )
        .unwrap();
        assert_eq!(shape.units, Some(10.0));
        let letters = shape.page(Page::Letters).unwrap();
        assert_eq!(
            letters.long,
            [LongFrom::Shift, LongFrom::Page(Page::Symbols)]
        );
        assert_eq!(letters.rows[0].split, Some(1));
        let q = &letters.rows[0].keys[0];
        assert_eq!(
            (
                q.label.as_deref(),
                q.shift_label.as_deref(),
                q.long.as_slice()
            ),
            (Some("ㅂ"), Some("ㅃ"), ['1'].as_slice())
        );
        assert!(shape.page(Page::Flick).is_none());
        let broken = |text: &str| parse(text).unwrap_err();
        assert!(
            broken("version = 3\n[[row]]\nkeys = [\"a\"]\n").contains("row"),
            "no bare rows"
        );
        assert!(
            broken("version = 3\n[letters]\nlong = [\"emoji\"]\n[[letters.row]]\nkeys = [\"a\"]\n")
                .contains("emoji")
        );
        assert!(
            broken("version = 3\n[letters]\n[[letters.row]]\nsplit = 2\nkeys = [\"a\", \"b\"]\n")
                .contains("split")
        );
        assert!(broken("version = 3\n[letters]\n").contains("no [[letters.row]]"));
        assert!(broken("version = 3\n").contains("no page"));
    }

    #[test]
    fn the_built_in_shapes_read() {
        for style in crate::Style::ALL {
            parse(style.text()).unwrap_or_else(|e| panic!("{style:?}: {e}"));
        }
    }
}
