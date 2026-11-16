//! Changes to the settings file as text: one key, a list, a binding, every knob back to its default; the rest of the file, comments and order, as it was.


use subline_i18n::tr;

use crate::*;

/// `text` with `key` set to `value`, or taken out for `None`; everything else in the file, its
/// comments and order included, stays as it was. A value equal to the default is taken out too,
/// so the file holds only what was changed.
pub fn edit(text: &str, key: &str, value: Option<Value>) -> Result<String, String> {
    let knob = Knob::get(key).ok_or_else(|| tr!("config-unknown", key = key))?;
    if let Some((_, tune)) = PER_LOOK.iter().find(|(k, _)| *k == key) {
        let doc: toml_edit::DocumentMut = text.parse().map_err(|e: toml_edit::TomlError| e.to_string())?;
        let default = Knob::get("appearance.look").expect("a knob").default;
        let look = doc.get("appearance").and_then(|t| t.get("look")).and_then(|l| l.as_str()).map(str::trim).map(str::to_owned);
        let look = look.unwrap_or_else(|| match default {
            Value::Text(t) => t.to_owned(),
            _ => unreachable!("appearance.look is text"),
        });
        let value = value.map(|v| match v {
            Value::Number(n) => Turned::Number(n),
            Value::Bool(b) => Turned::Word(b.to_string()),
            Value::Choice(c) | Value::Text(c) => Turned::Word(c.to_owned()),
            Value::Color(c) => Turned::Word(color_text(c)),
        });
        return edit_look_tune(text, &look, tune, value);
    }
    let text = migrate(text)?;
    let mut doc: toml_edit::DocumentMut = text.parse().map_err(|e: toml_edit::TomlError| e.to_string())?;
    if !doc.contains_key("version") {
        doc["version"] = toml_edit::value(VERSION);
    }
    let mut path: Vec<&str> = key.split('.').collect();
    let section = path.remove(0);
    let (name, within) = path.split_last().expect("knob keys are section.name");
    match value.filter(|v| *v != knob.default) {
        Some(v) => {
            let new: toml_edit::Value = match v {
                Value::Number(n) if n.fract() == 0.0 => (n as i64).into(),
                Value::Number(n) => n.into(),
                Value::Bool(b) => b.into(),
                Value::Choice(c) => c.into(),
                Value::Color(c) => color_text(c).into(),
                Value::Text(t) => t.into(),
            };
            let mut table = section_mut(&mut doc, section)?;
            for part in within {
                if table.get(part).is_none() {
                    let mut dotted = toml_edit::Table::new();
                    dotted.set_dotted(true);
                    table.insert(part, toml_edit::Item::Table(dotted));
                }
                table = table.get_mut(part).and_then(|t| t.as_table_like_mut()).ok_or_else(|| tr!("config-key-not-table", key = format!("{section}.{part}")))?;
            }
            match table.get_mut(name).and_then(|item| item.as_value_mut()) {
                Some(value) => {
                    let decor = value.decor().clone();
                    *value = new;
                    *value.decor_mut() = decor;
                }
                None => {
                    table.insert(name, toml_edit::value(new));
                }
            }
        }
        None => {
            if let Some(table) = doc.get_mut(section).and_then(|t| t.as_table_like_mut()) {
                remove_path(table, &path);
                if table.is_empty() && !doc[section].as_table().is_some_and(|t| t.iter().any(|(_, v)| v.is_table())) {
                    doc.remove(section);
                }
            }
        }
    }
    Ok(doc.to_string())
}

/// `text` with the renamed keys it sets (`RETIRED`) moved to the new ones it does not set, as
/// they read; the rest of the file as it was.
pub(crate) fn migrate(text: &str) -> Result<String, String> {
    let mut doc: toml_edit::DocumentMut = text.parse().map_err(|e: toml_edit::TomlError| e.to_string())?;
    let present = |doc: &toml_edit::DocumentMut, key: &str| {
        let (section, name) = key.split_once('.').expect("section.name");
        doc.get(section).and_then(|t| t.as_table_like()).is_some_and(|t| t.contains_key(name))
    };
    let old: Vec<(&str, &[&str])> = renamed().filter(|(old, _)| present(&doc, old)).collect();
    if old.is_empty() {
        return Ok(text.to_owned());
    }
    let (settings, _) = Settings::parse(text);
    for (key, _) in &old {
        let (section, name) = key.split_once('.').expect("section.name");
        if let Some(table) = doc.get_mut(section).and_then(|t| t.as_table_like_mut()) {
            table.remove(name);
            if table.is_empty() {
                doc.remove(section);
            }
        }
    }
    let mut text = doc.to_string();
    for key in old.iter().flat_map(|(_, new)| new.iter()).filter(|k| !settings.is_set(k)) {
        text = edit(&text, key, settings.value(key))?;
    }
    Ok(text)
}

/// The top-level table `name`, made when it is not there; one written inline stays inline.
pub(crate) fn section_mut<'a>(doc: &'a mut toml_edit::DocumentMut, name: &str) -> Result<&'a mut dyn toml_edit::TableLike, String> {
    if !doc.contains_key(name) {
        doc[name] = toml_edit::table();
    }
    doc[name].as_table_like_mut().ok_or_else(|| tr!("config-section-not-table", section = name))
}

/// Takes out `path` and the tables it leaves empty on the way.
pub(crate) fn remove_path(table: &mut dyn toml_edit::TableLike, path: &[&str]) {
    match path {
        [] => {}
        [name] => {
            table.remove(name);
        }
        [part, rest @ ..] => {
            if let Some(inner) = table.get_mut(part).and_then(|t| t.as_table_like_mut()) {
                remove_path(inner, rest);
                if inner.is_empty() {
                    table.remove(part);
                }
            }
        }
    }
}

/// `text` with the names of grid `grid`'s cells (counted from 0) set, the rest of the file as
/// it was. Trailing empty names are dropped, and with none left the key goes.
pub fn edit_cell_names(text: &str, grid: usize, names: &[String]) -> Result<String, String> {
    if grid > 8 {
        return Err(tr!("config-no-grid", grid = grid + 1));
    }
    let key = match grid {
        0 => "names".to_owned(),
        g => format!("names_{}", g + 1),
    };
    let mut doc: toml_edit::DocumentMut = text.parse().map_err(|e: toml_edit::TomlError| e.to_string())?;
    if !doc.contains_key("version") {
        doc["version"] = toml_edit::value(VERSION);
    }
    let keep = names.iter().rposition(|n| !n.trim().is_empty()).map_or(0, |i| i + 1);
    if keep == 0 {
        if let Some(table) = doc.get_mut("workspaces").and_then(|t| t.as_table_like_mut()) {
            table.remove(&key);
            if table.is_empty() {
                doc.remove("workspaces");
            }
        }
    } else {
        let array: toml_edit::Array = names[..keep].iter().map(|n| n.trim()).collect();
        section_mut(&mut doc, "workspaces")?.insert(&key, toml_edit::value(array));
    }
    Ok(doc.to_string())
}

/// `"5x3"`: 5 columns and 3 rows, as (rows, columns), each 1 to 9.
pub fn parse_grid_size(text: &str) -> Option<(usize, usize)> {
    let (columns, rows) = text.trim().split_once(['x', 'X', '×'])?;
    let n = |t: &str| t.trim().parse::<usize>().ok().filter(|n| (1..=9).contains(n));
    Some((n(rows)?, n(columns)?))
}

pub fn grid_size_text((rows, columns): (usize, usize)) -> String {
    format!("{columns}x{rows}")
}

/// `text` with grid `grid`'s (counted from 0) own size set, or taken out for none; the rest of
/// the file as it was.
pub fn edit_grid_size(text: &str, grid: usize, size: Option<(usize, usize)>) -> Result<String, String> {
    if grid > 8 {
        return Err(tr!("config-no-grid", grid = grid + 1));
    }
    let key = format!("size_{}", grid + 1);
    let mut doc: toml_edit::DocumentMut = text.parse().map_err(|e: toml_edit::TomlError| e.to_string())?;
    if !doc.contains_key("version") {
        doc["version"] = toml_edit::value(VERSION);
    }
    match size {
        None => {
            if let Some(table) = doc.get_mut("workspaces").and_then(|t| t.as_table_like_mut()) {
                table.remove(&key);
                if table.is_empty() {
                    doc.remove("workspaces");
                }
            }
        }
        Some(size) => {
            section_mut(&mut doc, "workspaces")?.insert(&key, toml_edit::value(grid_size_text(size)));
        }
    }
    Ok(doc.to_string())
}

/// `text` with the dock's pinned apps set, the rest of the file as it was; with none the key goes.
pub fn edit_dock_pinned(text: &str, apps: &[String]) -> Result<String, String> {
    edit_list(text, "dock", "pinned", (!apps.is_empty()).then_some(apps))
}

/// `text` with the apps home leaves out set; with none the key goes.
pub fn edit_home_hidden(text: &str, apps: &[String]) -> Result<String, String> {
    edit_list(text, "home", "hidden", (!apps.is_empty()).then_some(apps))
}

/// `text` with `[control_center] tiles` set to `tiles`, or taken out for every tile in its
/// order.
pub fn edit_control_center_tiles(text: &str, tiles: Option<&[String]>) -> Result<String, String> {
    edit_list(text, "control_center", "tiles", tiles)
}

/// `text` with a list of strings set, or taken out (and its section with it once empty).
pub(crate) fn edit_list(text: &str, section: &str, key: &str, items: Option<&[String]>) -> Result<String, String> {
    let mut doc: toml_edit::DocumentMut = text.parse().map_err(|e: toml_edit::TomlError| e.to_string())?;
    if !doc.contains_key("version") {
        doc["version"] = toml_edit::value(VERSION);
    }
    let Some(items) = items else {
        if let Some(table) = doc.get_mut(section).and_then(|t| t.as_table_like_mut()) {
            table.remove(key);
            if table.is_empty() {
                doc.remove(section);
            }
        }
        return Ok(doc.to_string());
    };
    let array: toml_edit::Array = items.iter().map(String::as_str).collect();
    let table = section_mut(&mut doc, section)?;
    match table.get_mut(key).and_then(|item| item.as_value_mut()) {
        Some(value) => {
            let decor = value.decor().clone();
            *value = array.into();
            *value.decor_mut() = decor;
        }
        None => {
            table.insert(key, toml_edit::value(array));
        }
    }
    Ok(doc.to_string())
}

/// `text` with look `look`'s tune `tune` set, or taken out (and its tables with it once empty).
pub fn edit_look_tune(text: &str, look: &str, tune: &str, value: Option<Turned>) -> Result<String, String> {
    let mut doc: toml_edit::DocumentMut = text.parse().map_err(|e: toml_edit::TomlError| e.to_string())?;
    if !doc.contains_key("version") {
        doc["version"] = toml_edit::value(VERSION);
    }
    let Some(value) = value else {
        if let Some(looks) = doc.get_mut("look").and_then(|t| t.as_table_like_mut()) {
            remove_path(looks, &[look, tune]);
            if looks.is_empty() {
                doc.remove("look");
            }
        }
        return Ok(doc.to_string());
    };
    if !doc.contains_key("look") {
        let mut looks = toml_edit::Table::new();
        looks.set_implicit(true);
        doc["look"] = toml_edit::Item::Table(looks);
    }
    let looks = doc["look"].as_table_like_mut().ok_or_else(|| tr!("config-section-not-table", section = "look"))?;
    if looks.get(look).is_none() {
        looks.insert(look, toml_edit::table());
    }
    let table = looks.get_mut(look).and_then(|t| t.as_table_like_mut()).ok_or_else(|| tr!("config-key-not-table", key = format!("look.{look}")))?;
    let new: toml_edit::Value = match value {
        Turned::Number(v) => {
            let v = (v * 1000.0).round() / 1000.0;
            if v.fract() == 0.0 { (v as i64).into() } else { v.into() }
        }
        Turned::Word(w) => w.into(),
    };
    match table.get_mut(tune).and_then(|item| item.as_value_mut()) {
        Some(old) => {
            let decor = old.decor().clone();
            *old = new;
            *old.decor_mut() = decor;
        }
        None => {
            table.insert(tune, toml_edit::value(new));
        }
    }
    Ok(doc.to_string())
}

/// `text` with the background picture set, the rest of the file as it was; an empty path takes
/// the key out.
pub fn edit_background_image(text: &str, path: &str) -> Result<String, String> {
    edit_text(text, "background", "image", path)
}

/// `text` with the display an external touchscreen lies on set (a connector's name or part of
/// its EDID), the rest of the file as it was; an empty one takes the key out.
pub fn edit_touch_output(text: &str, output: &str) -> Result<String, String> {
    edit_text(text, "touch", "output", output)
}

/// A string that is no knob set in its section; empty, it is taken out, and its section with it
/// when nothing else is there.
fn edit_text(text: &str, section: &str, key: &str, new: &str) -> Result<String, String> {
    let mut doc: toml_edit::DocumentMut = text.parse().map_err(|e: toml_edit::TomlError| e.to_string())?;
    if !doc.contains_key("version") {
        doc["version"] = toml_edit::value(VERSION);
    }
    let new = new.trim();
    if new.is_empty() {
        if let Some(table) = doc.get_mut(section).and_then(|t| t.as_table_like_mut()) {
            table.remove(key);
            if table.is_empty() {
                doc.remove(section);
            }
        }
        return Ok(doc.to_string());
    }
    let table = section_mut(&mut doc, section)?;
    match table.get_mut(key).and_then(|item| item.as_value_mut()) {
        Some(value) => {
            let decor = value.decor().clone();
            *value = new.into();
            *value.decor_mut() = decor;
        }
        None => {
            table.insert(key, toml_edit::value(new));
        }
    }
    Ok(doc.to_string())
}

/// `text` with the `[keys.bind]` entry for `combo` set to `action`, or taken out for `None`;
/// everything else in the file stays as it was. An entry spelled differently for the same keys
/// is the one changed, keeping its place and comment; further ones for the same keys go.
pub fn edit_binding(text: &str, combo: &str, action: Option<&str>) -> Result<String, String> {
    let mut doc: toml_edit::DocumentMut = text.parse().map_err(|e: toml_edit::TomlError| e.to_string())?;
    if !doc.contains_key("version") {
        doc["version"] = toml_edit::value(VERSION);
    }
    let bind = doc.get_mut("keys").and_then(|k| k.get_mut("bind")).and_then(|b| b.as_table_like_mut());
    let mut done = false;
    if let Some(bind) = bind {
        let same: Vec<String> = bind.iter().map(|(k, _)| k.to_owned()).filter(|k| same_combo(k, combo)).collect();
        for (i, key) in same.iter().enumerate() {
            match (i, action) {
                (0, Some(action)) => {
                    if let Some(value) = bind.get_mut(key).and_then(|item| item.as_value_mut()) {
                        let decor = value.decor().clone();
                        *value = action.into();
                        *value.decor_mut() = decor;
                    }
                    done = true;
                }
                _ => {
                    bind.remove(key);
                }
            }
        }
        if bind.is_empty() {
            if let Some(keys) = doc.get_mut("keys").and_then(|k| k.as_table_like_mut()) {
                keys.remove("bind");
                if keys.is_empty() {
                    doc.remove("keys");
                }
            }
        }
    }
    if let (Some(action), false) = (action, done) {
        if !doc.contains_key("keys") {
            let mut keys = toml_edit::Table::new();
            keys.set_implicit(true);
            doc["keys"] = toml_edit::Item::Table(keys);
        }
        let keys = doc["keys"].as_table_like_mut().ok_or_else(|| tr!("config-section-not-table", section = "keys"))?;
        if keys.get("bind").is_none() {
            keys.insert("bind", toml_edit::table());
        }
        let bind = keys.get_mut("bind").and_then(|b| b.as_table_like_mut()).ok_or_else(|| tr!("config-section-not-table", section = "keys.bind"))?;
        bind.insert(combo.trim(), toml_edit::value(action));
    }
    Ok(doc.to_string())
}

/// `text` with every knob at its default (taken out of the file); key bindings, workspace
/// names, pinned and hidden apps and the background picture stay.
pub fn reset_knobs(text: &str) -> Result<String, String> {
    KNOBS.iter().try_fold(text.to_owned(), |text, knob| edit(&text, knob.key, None))
}
