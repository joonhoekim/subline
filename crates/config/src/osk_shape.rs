//! An on-screen keyboard shape of one's own: a TOML file of rows of keys that takes the place of
//! the keyboard's Latin layers. Anything it does not know makes it broken as a whole, so a typo
//! is told, not guessed at.

use std::path::{Path, PathBuf};

use subline_osk_layout::{Action, Modifier, Shape, ShapeKey, named_keys};

/// Bigger than this, a shape file is not read.
pub const MAX_BYTES: u64 = 64 * 1024;
pub const MAX_ROWS: usize = 8;
pub const MAX_KEYS: usize = 30;
const MAX_LABEL: usize = 16;
const MAX_NAME: usize = 64;
const WIDTH: (f64, f64) = (0.25, 15.0);

/// Whether `name` can be a shape file's name: no way out of the directory.
pub fn valid_name(name: &str) -> bool {
    !name.is_empty() && name.len() <= MAX_NAME && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
}

/// `$XDG_CONFIG_HOME/subline/osk`.
pub fn dir() -> PathBuf {
    crate::file::config_dir().join("osk")
}

/// The file `name` reads, if it can be one.
pub fn path(name: &str) -> Option<PathBuf> {
    valid_name(name).then(|| dir().join(format!("{name}.toml")))
}

/// The shape files in `dir`, by name.
pub fn found(dir: &Path) -> Vec<String> {
    let mut names: Vec<String> = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .filter_map(|e| {
            let path = e.ok()?.path();
            (path.extension()? == "toml").then_some(())?;
            let name = path.file_stem()?.to_str()?.to_owned();
            valid_name(&name).then_some(name)
        })
        .collect();
    names.sort();
    names
}

/// Reads the shape at `path`: its size checked before it is read.
pub fn load(path: &Path) -> Result<Shape, String> {
    let meta = std::fs::metadata(path).map_err(|e| e.to_string())?;
    if !meta.is_file() {
        return Err("not a file".into());
    }
    if meta.len() > MAX_BYTES {
        return Err(format!("bigger than {MAX_BYTES} bytes"));
    }
    parse(&std::fs::read_to_string(path).map_err(|e| e.to_string())?)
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
        _ => return named_keys().into_iter().find(|(name, _, _)| *name == word).map(|(_, code, _)| Action::Key(code)),
    })
}

fn actions() -> String {
    let mut words = vec!["shift", "backspace", "space", "enter", "language", "symbols", "function", "ctrl", "alt", "super"];
    words.extend(named_keys().iter().map(|(name, _, _)| *name));
    words.join(", ")
}

fn one_char(value: &toml::Value, at: &str) -> Result<char, String> {
    let text = value.as_str().ok_or_else(|| format!("{at}: one character in quotes"))?;
    let mut chars = text.chars();
    match (chars.next(), chars.next()) {
        (Some(c), None) if !c.is_control() => Ok(c),
        _ => Err(format!("{at}: {text:?} is not one character")),
    }
}

fn key(value: &toml::Value, at: &str) -> Result<(ShapeKey, Option<String>, f64), String> {
    if value.is_str() {
        return Ok((ShapeKey::Char { plain: one_char(value, at)?, shift: None }, None, 1.0));
    }
    let table = value.as_table().ok_or_else(|| format!("{at}: a character in quotes or {{ char = … }}, {{ code = … }}, {{ action = … }}"))?;
    let (mut what, mut shift, mut label, mut width) = (None, None, None, 1.0);
    for (name, value) in table {
        let at = format!("{at}.{name}");
        match name.as_str() {
            "char" | "code" | "action" if what.is_some() => return Err(format!("{at}: a key is one of char, code and action")),
            "char" => what = Some(ShapeKey::Char { plain: one_char(value, &at)?, shift: None }),
            "code" => {
                let code = value.as_integer().filter(|c| (1..=255).contains(c)).ok_or_else(|| format!("{at}: an evdev key code from 1 to 255"))?;
                what = Some(ShapeKey::Code(code as u32));
            }
            "action" => {
                let word = value.as_str().ok_or_else(|| format!("{at}: one of {}", actions()))?;
                what = Some(ShapeKey::Action(action(word).ok_or_else(|| format!("{at}: {word:?} is not one of {}", actions()))?));
            }
            "shift" => shift = Some(one_char(value, &at)?),
            "label" => {
                let text = value.as_str().filter(|t| t.chars().count() <= MAX_LABEL && !t.chars().any(char::is_control)).ok_or_else(|| format!("{at}: text of at most {MAX_LABEL} characters"))?;
                label = Some(text.to_owned());
            }
            "width" => {
                let w = value.as_float().or_else(|| value.as_integer().map(|i| i as f64)).ok_or_else(|| format!("{at}: a number"))?;
                if !(WIDTH.0..=WIDTH.1).contains(&w) {
                    return Err(format!("{at}: from {} to {} key units", WIDTH.0, WIDTH.1));
                }
                width = w;
            }
            other => return Err(format!("{at}: {other} is not a key's; char, shift, code, action, label or width")),
        }
    }
    let what = match (what, shift) {
        (Some(ShapeKey::Char { plain, .. }), shift) => ShapeKey::Char { plain, shift },
        (Some(_), Some(_)) => return Err(format!("{at}: shift goes with char")),
        (Some(what), None) => what,
        (None, _) => return Err(format!("{at}: one of char, code and action")),
    };
    Ok((what, label, width))
}

pub fn parse(text: &str) -> Result<Shape, String> {
    let table: toml::Table = text.parse().map_err(|e: toml::de::Error| format!("TOML: {}", e.message()))?;
    let mut rows = None;
    for (key, value) in &table {
        match key.as_str() {
            "version" => {
                if value.as_integer() != Some(1) {
                    return Err("version: 1".into());
                }
            }
            "name" => {
                value.as_str().ok_or("name: text")?;
            }
            "row" => rows = Some(value.as_array().ok_or("row: written [[row]]")?),
            other => return Err(format!("{other}: not a key of a keyboard shape; version, name or [[row]]")),
        }
    }
    let rows = rows.filter(|r| !r.is_empty()).ok_or("no [[row]]")?;
    if rows.len() > MAX_ROWS {
        return Err(format!("more than {MAX_ROWS} rows"));
    }
    let mut shape = Shape { rows: Vec::new() };
    for (n, row) in rows.iter().enumerate() {
        let at = format!("row {}", n + 1);
        let table = row.as_table().ok_or_else(|| format!("{at}: written [[row]]"))?;
        let mut keys = None;
        for (name, value) in table {
            match name.as_str() {
                "keys" => keys = Some(value.as_array().ok_or_else(|| format!("{at}: keys = [ … ]"))?),
                other => return Err(format!("{at}: {other} is not a row's; keys")),
            }
        }
        let keys = keys.filter(|k| !k.is_empty()).ok_or_else(|| format!("{at}: no keys"))?;
        if keys.len() > MAX_KEYS {
            return Err(format!("{at}: more than {MAX_KEYS} keys"));
        }
        shape.rows.push(keys.iter().enumerate().map(|(i, k)| key(k, &format!("{at}, key {}", i + 1))).collect::<Result<_, _>>()?);
    }
    Ok(shape)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_shape_reads_its_keys() {
        let shape = parse(
            r#"version = 1
name = "mine"
[[row]]
keys = ["q", { char = "ä", shift = "Ä" }, { code = 16 }, { action = "backspace", width = 2 }]
[[row]]
keys = [{ action = "esc", label = "Esc!" }, { action = "space", width = 6.5 }]
"#,
        )
        .unwrap();
        assert_eq!(shape.rows[0][0], (ShapeKey::Char { plain: 'q', shift: None }, None, 1.0));
        assert_eq!(shape.rows[0][1].0, ShapeKey::Char { plain: 'ä', shift: Some('Ä') });
        assert_eq!(shape.rows[0][2].0, ShapeKey::Code(16));
        assert_eq!(shape.rows[0][3], (ShapeKey::Action(Action::Backspace), None, 2.0));
        assert_eq!(shape.rows[1][0], (ShapeKey::Action(Action::Key(1)), Some("Esc!".into()), 1.0));
    }

    #[test]
    fn anything_unknown_breaks_it_with_where() {
        let broken = |text: &str| parse(text).unwrap_err();
        assert!(broken("").contains("no [[row]]"));
        assert!(broken("colour = 1\n[[row]]\nkeys = [\"a\"]\n").contains("colour"));
        assert!(broken("[[row]]\nkeys = [\"ab\"]\n").contains("row 1, key 1"));
        assert!(broken("[[row]]\nkeys = [{ action = \"jump\" }]\n").contains("jump"));
        assert!(broken("[[row]]\nkeys = [{ char = \"a\", code = 30 }]\n").contains("one of"));
        assert!(broken("[[row]]\nkeys = [{ code = 30, shift = \"A\" }]\n").contains("shift goes with char"));
        assert!(broken("[[row]]\nkeys = [{ char = \"a\", width = 99 }]\n").contains("width"));
        assert!(broken("[[row]]\nkeys = [{ char = \"a\", size = 2 }]\n").contains("size"));
        assert!(broken("version = 2\n[[row]]\nkeys = [\"a\"]\n").contains("version"));
        assert!(!valid_name("../x") && valid_name("colemak-dh"));
    }

    #[test]
    fn the_examples_read() {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tools/osk-layouts");
        let names = found(&dir);
        assert!(!names.is_empty());
        for name in names {
            load(&dir.join(format!("{name}.toml"))).unwrap_or_else(|e| panic!("{name}: {e}"));
        }
    }
}
