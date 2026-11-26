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

/// A page of keys. The Hangul and Latin pages have a shifted twin made from the same keys.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Page {
    Hangul,
    Latin,
    Symbols,
    Symbols2,
    Function,
}

impl Page {
    pub const ALL: [Self; 5] = [
        Self::Hangul,
        Self::Latin,
        Self::Symbols,
        Self::Symbols2,
        Self::Function,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Self::Hangul => "hangul",
            Self::Latin => "latin",
            Self::Symbols => "symbols",
            Self::Symbols2 => "symbols2",
            Self::Function => "function",
        }
    }
}

/// What a key is.
#[derive(Debug, Clone, PartialEq)]
pub enum ShapeKey {
    /// Types `plain`, or `shift` (the capital when not given) with Shift.
    Char {
        plain: char,
        shift: Option<char>,
    },
    /// A key position: shows and types what the keymap says, or is sent as it is.
    Code(u32),
    Action(Action),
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
    /// A key position there only when the keymap types a letter on it, so a keymap's letters
    /// are not lost where a board leaves out a US layout's punctuation.
    pub if_letter: bool,
}

impl KeyDef {
    pub fn new(key: ShapeKey, width: f64) -> Self {
        Self {
            key,
            label: None,
            shift_label: None,
            width,
            long: Vec::new(),
            if_letter: false,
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
pub fn action_word(action: Action) -> Option<&'static str> {
    action_words()
        .into_iter()
        .find(|w| self::action(w) == Some(action))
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
        format!("{at}: a character in quotes or {{ char = … }}, {{ code = … }}, {{ action = … }}")
    })?;
    let (mut what, mut shift) = (None, None);
    let mut def = KeyDef::new(ShapeKey::Code(0), 1.0);
    for (name, value) in table {
        let at = format!("{at}.{name}");
        match name.as_str() {
            "char" | "code" | "action" if what.is_some() => {
                return Err(format!("{at}: a key is one of char, code and action"));
            }
            "char" => {
                what = Some(ShapeKey::Char {
                    plain: one_char(value, &at)?,
                    shift: None,
                })
            }
            "code" => {
                let code = value
                    .as_integer()
                    .filter(|c| (1..=255).contains(c))
                    .ok_or_else(|| format!("{at}: an evdev key code from 1 to 255"))?;
                what = Some(ShapeKey::Code(code as u32));
            }
            "action" => {
                let word = value
                    .as_str()
                    .ok_or_else(|| format!("{at}: one of {}", actions()))?;
                what = Some(ShapeKey::Action(action(word).ok_or_else(|| {
                    format!("{at}: {word:?} is not one of {}", actions())
                })?));
            }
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
            "if_letter" => {
                def.if_letter = value
                    .as_bool()
                    .ok_or_else(|| format!("{at}: true or false"))?
            }
            other => {
                return Err(format!(
                    "{at}: {other} is not a key's; char, shift, code, action, label, shift_label, long, if_letter or width"
                ));
            }
        }
    }
    def.key = match (what, shift) {
        (Some(ShapeKey::Char { plain, .. }), shift) => ShapeKey::Char { plain, shift },
        (Some(_), Some(_)) => return Err(format!("{at}: shift goes with char")),
        (Some(what), None) => what,
        (None, _) => return Err(format!("{at}: one of char, code and action")),
    };
    if def.shift_label.is_some() && !matches!(def.key, ShapeKey::Char { .. }) {
        return Err(format!("{at}: shift_label goes with char"));
    }
    if def.if_letter && !matches!(def.key, ShapeKey::Code(_)) {
        return Err(format!("{at}: if_letter goes with code"));
    }
    Ok(def)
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
            "long" => {
                let list = value
                    .as_array()
                    .ok_or_else(|| format!("{name}.long: [ … ] of shift and page names"))?;
                for word in list {
                    let word = word.as_str().unwrap_or_default();
                    def.long.push(match word {
                        "shift" => LongFrom::Shift,
                        _ => LongFrom::Page(
                            Page::ALL
                                .into_iter()
                                .find(|p| p.name() == word)
                                .ok_or_else(|| {
                                    format!("{name}.long: {word:?} is not shift or a page")
                                })?,
                        ),
                    });
                }
            }
            other => {
                return Err(format!(
                    "{name}.{other}: not a page's; [[{name}.row]] or long"
                ));
            }
        }
    }
    if def.rows.is_empty() {
        return Err(format!("{name}: no [[{name}.row]]"));
    }
    Ok(def)
}

/// Reads a shape (`version = 2`): pages `[hangul]`, `[latin]`, `[symbols]`, `[symbols2]` and
/// `[function]`, each with `[[<page>.row]]`.
pub fn parse(text: &str) -> Result<Shape, String> {
    let table: toml::Table = text
        .parse()
        .map_err(|e: toml::de::Error| format!("TOML: {}", e.message()))?;
    if table.get("version").and_then(|v| v.as_integer()) != Some(2) {
        return Err("version: 2".into());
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
                    "{other}: not a key of a keyboard shape; version, name, units, [hangul], [latin], [symbols], [symbols2] or [function]"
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
            r#"version = 2
name = "mine"
[latin]
[[latin.row]]
keys = ["q", { char = "ä", shift = "Ä" }, { code = 16 }, { action = "backspace", width = 2 }]
[[latin.row]]
keys = [{ action = "esc", label = "Esc!" }, { action = "space", width = 6.5 }]
"#,
        )
        .unwrap();
        let rows = &shape.page(Page::Latin).unwrap().rows;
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
        assert_eq!(rows[0].keys[2].key, ShapeKey::Code(16));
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
            broken("version = 1\n[latin]\n[[latin.row]]\nkeys = [\"a\"]\n").contains("version")
        );
        assert!(
            broken("version = 2\ncolour = 1\n[latin]\n[[latin.row]]\nkeys = [\"a\"]\n")
                .contains("colour")
        );
        assert!(
            broken("version = 2\n[latin]\n[[latin.row]]\nkeys = [\"ab\"]\n")
                .contains("latin.row 1, key 1")
        );
        assert!(
            broken("version = 2\n[latin]\n[[latin.row]]\nkeys = [{ action = \"jump\" }]\n")
                .contains("jump")
        );
        assert!(
            broken("version = 2\n[latin]\n[[latin.row]]\nkeys = [{ char = \"a\", code = 30 }]\n")
                .contains("one of")
        );
        assert!(
            broken("version = 2\n[latin]\n[[latin.row]]\nkeys = [{ code = 30, shift = \"A\" }]\n")
                .contains("shift goes with char")
        );
        assert!(
            broken("version = 2\n[latin]\n[[latin.row]]\nkeys = [{ char = \"a\", width = 99 }]\n")
                .contains("width")
        );
        assert!(
            broken("version = 2\n[latin]\n[[latin.row]]\nkeys = [{ char = \"a\", size = 2 }]\n")
                .contains("size")
        );
    }

    #[test]
    fn a_shape_writes_pages() {
        let shape = parse(
            r#"version = 2
units = 10
[symbols]
[[symbols.row]]
keys = ["1", "2"]
[hangul]
long = ["shift", "symbols"]
[[hangul.row]]
split = 1
keys = [{ char = "q", shift = "Q", label = "ㅂ", shift_label = "ㅃ", long = ["1"] }, "w"]
"#,
        )
        .unwrap();
        assert_eq!(shape.units, Some(10.0));
        let hangul = shape.page(Page::Hangul).unwrap();
        assert_eq!(
            hangul.long,
            [LongFrom::Shift, LongFrom::Page(Page::Symbols)]
        );
        assert_eq!(hangul.rows[0].split, Some(1));
        let q = &hangul.rows[0].keys[0];
        assert_eq!(
            (
                q.label.as_deref(),
                q.shift_label.as_deref(),
                q.long.as_slice()
            ),
            (Some("ㅂ"), Some("ㅃ"), ['1'].as_slice())
        );
        assert!(shape.page(Page::Latin).is_none());
        let broken = |text: &str| parse(text).unwrap_err();
        assert!(
            broken("version = 2\n[[row]]\nkeys = [\"a\"]\n").contains("row"),
            "no bare rows"
        );
        assert!(
            broken("version = 2\n[latin]\nlong = [\"emoji\"]\n[[latin.row]]\nkeys = [\"a\"]\n")
                .contains("emoji")
        );
        assert!(
            broken("version = 2\n[latin]\n[[latin.row]]\nsplit = 2\nkeys = [\"a\", \"b\"]\n")
                .contains("split")
        );
        assert!(broken("version = 2\n[latin]\n").contains("no [[latin.row]]"));
        assert!(broken("version = 2\n").contains("no page"));
    }

    #[test]
    fn the_built_in_shapes_read() {
        for style in crate::Style::ALL {
            parse(style.text()).unwrap_or_else(|e| panic!("{style:?}: {e}"));
        }
    }
}
