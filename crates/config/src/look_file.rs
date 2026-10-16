//! A look of one's own: a TOML file that starts from a built-in look and sets colours and parts.
//! Data only, as a lock style is: anything it does not know makes it broken as a whole.

use std::path::{Path, PathBuf};

use subline_desktop::look::{Base, Card, Look, Meter, Numbers, Toggle};

use crate::lock_style::{MAX_BYTES, valid_name};

/// `$XDG_CONFIG_HOME/subline/look`.
pub fn dir() -> PathBuf {
    crate::file::config_dir().join("look")
}

/// The file `name` reads, if it can be one.
pub fn path(name: &str) -> Option<PathBuf> {
    (valid_name(name) && Base::parse(name).is_none()).then(|| dir().join(format!("{name}.toml")))
}

/// The look files in `dir`, by name.
pub fn found(dir: &Path) -> Vec<String> {
    crate::lock_style::found(dir).into_iter().filter(|n| Base::parse(n).is_none()).collect()
}

pub fn load(path: &Path) -> Result<Look, String> {
    let meta = std::fs::metadata(path).map_err(|e| e.to_string())?;
    if !meta.is_file() {
        return Err("not a file".into());
    }
    if meta.len() > MAX_BYTES {
        return Err(format!("bigger than {MAX_BYTES} bytes"));
    }
    parse(&std::fs::read_to_string(path).map_err(|e| e.to_string())?)
}

pub fn parse(text: &str) -> Result<Look, String> {
    let table: toml::Table = text.parse().map_err(|e: toml::de::Error| e.message().to_owned())?;
    let base = match table.get("base") {
        None => Base::Default,
        Some(v) => v.as_str().and_then(Base::parse).ok_or_else(|| format!("base: one of {}", Base::NAMES.join(", ")))?,
    };
    let mut look = base.look();
    for (key, value) in &table {
        match key.as_str() {
            "base" => {}
            "colors" => {
                let colors = value.as_table().ok_or("colors: a table")?;
                for (name, value) in colors {
                    let key = format!("colors.{name}");
                    let color = crate::lock_style::color(value, &key)?;
                    *look.palette.slot(name).ok_or_else(|| format!("{key}: not a colour's name"))? = color;
                }
            }
            "parts" => {
                let parts = value.as_table().ok_or("parts: a table")?;
                for (name, value) in parts {
                    let word = value.as_str().ok_or_else(|| format!("parts.{name}: a word"))?;
                    let bad = |choices: &str| format!("parts.{name}: {word:?} is not one of {choices}");
                    match name.as_str() {
                        "numbers" => look.parts.numbers = [("shell", Numbers::Shell), ("dots", Numbers::Dots), ("segment", Numbers::Segment)].into_iter().find(|(w, _)| *w == word).ok_or_else(|| bad("shell, dots, segment"))?.1,
                        "meter" => look.parts.meter = [("bar", Meter::Bar), ("dots", Meter::Dots)].into_iter().find(|(w, _)| *w == word).ok_or_else(|| bad("bar, dots"))?.1,
                        "toggle" => look.parts.toggle = [("fill", Toggle::Fill), ("dot", Toggle::Dot)].into_iter().find(|(w, _)| *w == word).ok_or_else(|| bad("fill, dot"))?.1,
                        "card" => look.parts.card = [("fill", Card::Fill), ("outline", Card::Outline)].into_iter().find(|(w, _)| *w == word).ok_or_else(|| bad("fill, outline"))?.1,
                        _ => return Err(format!("parts.{name}: not a part (numbers, meter, toggle, card)")),
                    }
                }
            }
            other => return Err(format!("{other}: not known (base, colors, parts)")),
        }
    }
    Ok(look)
}

#[cfg(test)]
mod tests {
    use super::*;
    use subline_desktop::look::{DEFAULT, DOTS};

    #[test]
    fn a_look_file_starts_from_its_base_and_sets_what_it_says() {
        assert_eq!(parse(""), Ok(DEFAULT));
        let look = parse("base = \"dots\"\n[colors]\nlit = \"#ffb000\"\n[parts]\nmeter = \"bar\"\n").unwrap();
        assert_eq!((look.base, look.palette.lit, look.palette.unlit, look.parts.meter, look.parts.toggle), (Base::Dots, [255, 176, 0, 255], DOTS.palette.unlit, Meter::Bar, Toggle::Dot));
        let look = parse("[parts]\nnumbers = \"segment\"\n").unwrap();
        assert_eq!((look.base, look.parts.numbers, look.parts.meter), (Base::Default, Numbers::Segment, Meter::Bar));
        assert_eq!(parse("base = \"segment\"\n"), Ok(subline_desktop::look::SEGMENT));
        assert!(parse("[parts]\nnumbers = \"segments\"\n").is_err_and(|e| e.contains("shell, dots, segment")));
        for broken in ["base = \"glass\"", "[colors]\nlitt = \"#fff000\"", "[colors]\nlit = \"red\"", "[parts]\nmeter = \"ring\"", "[parts]\nicons = \"mono\"", "layout = 1", "[[colors]]"] {
            assert!(parse(broken).is_err(), "{broken}");
        }
    }

    #[test]
    fn the_examples_are_good_looks() {
        for text in [include_str!("../../../tools/looks/amber.toml"), include_str!("../../../tools/looks/soft.toml")] {
            assert!(parse(text).is_ok(), "{text}");
        }
    }

    #[test]
    fn built_in_names_are_no_files() {
        assert!(path("dots").is_none() && path("segment").is_none() && path("default").is_none() && path("../x").is_none());
        assert!(path("night").is_some_and(|p| p.ends_with("look/night.toml")));
    }
}
