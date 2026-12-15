//! Look files of one's own, found in the config directory (`subline_look::file::parse` reads
//! them), and changes to one as text: a value at a time, its comments and order as they were.

use std::path::Path;

use subline_look::{
    BUILT_IN, Look,
    file::{self, parse},
};
use toml_edit::{DocumentMut, TableLike, TomlError};

use crate::{
    edit::{remove_in, set_value},
    file::Folder,
};

/// `$XDG_CONFIG_HOME/subline/look/<name>.toml`.
pub const FOLDER: Folder = Folder::new("look", &BUILT_IN);

/// Reads the look at `path`.
pub fn load(path: &Path) -> Result<Look, String> {
    parse(&FOLDER.read(path)?)
}

/// The look `name` is, a built-in one or a file of one's own as it reads now.
pub fn named(name: &str) -> Result<Look, String> {
    match subline_look::built_in(name) {
        Some(look) => Ok(look),
        None => load(&FOLDER.path(name).ok_or("not a look's name")?),
    }
}

/// What one's own look `name` calls itself, if its file says.
pub fn title(name: &str) -> Option<String> {
    file::name(&FOLDER.read(&FOLDER.path(name)?).ok()?)
}

/// A name for a new look's file not taken yet: `look`, `look-2`, …
pub fn fresh_name() -> String {
    unused(&FOLDER.dir())
}

fn unused(dir: &Path) -> String {
    (1..)
        .map(|n| match n {
            1 => "look".to_owned(),
            n => format!("look-{n}"),
        })
        .find(|n| std::fs::symlink_metadata(dir.join(format!("{n}.toml"))).is_err())
        .expect("names enough")
}

/// Writes `text` as the look file `name`.
pub fn save(name: &str, text: &str) -> std::io::Result<()> {
    let path = FOLDER
        .path(name)
        .ok_or_else(|| std::io::Error::other("not a look's name"))?;
    crate::file::write_atomic(&path, text)
}

/// A value set in a look file.
#[derive(Debug, Clone, PartialEq)]
pub enum Put {
    Text(String),
    Number(f64),
}

/// `text`, a look file, with `key` (`name`, `colors.text`, `glass.blur`) set; the rest of it as
/// it was.
pub fn edit(text: &str, key: &str, put: &Put) -> Result<String, String> {
    let mut doc = document(text)?;
    let value = match put {
        Put::Text(t) => t.as_str().into(),
        Put::Number(n) => {
            let n = (n * 1000.0).round() / 1000.0;
            match n.fract() == 0.0 {
                true => (n as i64).into(),
                false => n.into(),
            }
        }
    };
    let (table, name) = match key.split_once('.') {
        None => (doc.as_table_mut() as &mut dyn TableLike, key),
        Some((table, name)) => (
            doc.entry(table)
                .or_insert_with(toml_edit::table)
                .as_table_like_mut()
                .ok_or_else(|| format!("{table}: a table"))?,
            name,
        ),
    };
    set_value(table, name, value);
    Ok(doc.to_string())
}

/// `config`, the settings' text, with what look `from` has of its own in `[look.<from>]` given
/// to look `to` as well, but for `without`; what a look once called `to` left there goes.
pub fn copy_values(config: &str, from: &str, to: &str, without: &[&str]) -> Result<String, String> {
    let mut doc = document(config)?;
    let mut copied = toml_edit::Table::new();
    let values = doc
        .get("look")
        .and_then(|l| l.get(from))
        .and_then(|l| l.as_table_like());
    for (key, value) in values
        .into_iter()
        .flat_map(|v| v.iter())
        .filter(|(k, _)| !without.contains(k))
    {
        if let Some(value) = value.as_value() {
            copied.insert(key, toml_edit::value(value.clone().decorated(" ", "")));
        }
    }
    if copied.is_empty() {
        remove_in(&mut doc, "look", &[to]);
    } else if let Some(looks) = doc.get_mut("look").and_then(|l| l.as_table_like_mut()) {
        looks.remove(to);
        looks.insert(to, toml_edit::Item::Table(copied));
    }
    Ok(doc.to_string())
}

/// `config` without what look `name` has of its own in it.
pub fn forget_values(config: &str, name: &str) -> Result<String, String> {
    let mut doc = document(config)?;
    remove_in(&mut doc, "look", &[name]);
    Ok(doc.to_string())
}

fn document(text: &str) -> Result<DocumentMut, String> {
    text.parse().map_err(|e: TomlError| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn built_in_names_are_no_files() {
        assert!(BUILT_IN.iter().all(|n| FOLDER.path(n).is_none()) && FOLDER.path("../x").is_none());
        assert!(
            FOLDER
                .path("night")
                .is_some_and(|p| p.ends_with("look/night.toml"))
        );
    }

    #[test]
    fn a_new_file_takes_no_ones_name() {
        let dir = std::env::temp_dir().join(format!("subline-look-names-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        assert_eq!(unused(&dir), "look");
        std::fs::write(dir.join("look.toml"), "broken [").unwrap();
        assert_eq!(unused(&dir), "look-2");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_change_keeps_comments_and_surfaces() {
        let mine = "# by hand\nbase = \"dots\"\n\n[colors]\nlit = \"#ffb000\" # amber\n\n[colors.top_bar]\nbg = \"#102030\" # the bar\n# the end\n";
        let put = |text: &str, key, v: &str| edit(text, key, &Put::Text(v.into())).unwrap();
        let out = put(mine, "colors.lit", "#00ff00");
        assert_eq!(out, mine.replace("#ffb000", "#00ff00"));
        let out = put(&out, "name", "Night");
        let out = put(&out, "colors.text", "#ffffff");
        let out = edit(&out, "parts.edge", &Put::Number(2.0)).unwrap();
        let out = edit(&out, "glass.opacity", &Put::Number(0.35000001)).unwrap();
        for kept in [
            "# by hand\n",
            "# amber\n",
            "bg = \"#102030\" # the bar\n",
            "# the end\n",
        ] {
            assert!(out.contains(kept), "{kept:?} in\n{out}");
        }
        assert!(out.contains("opacity = 0.35\n"), "{out}");
        let look = parse(&out).unwrap_or_else(|e| panic!("{e}\n{out}"));
        assert_eq!(
            (look.palette.lit, look.palette.white, look.parts.edge),
            ([0, 255, 0, 255], [255; 4], 2)
        );
        assert_eq!(look.role(subline_look::Role::TopBarBg), [16, 32, 48, 255]);
        assert_eq!(file::name(&out).as_deref(), Some("Night"));
        let bare = put(
            "[colors.top_bar]\nbg = \"#102030\"\n",
            "colors.text",
            "#ffffff",
        );
        assert!(
            parse(&bare).is_ok_and(|l| l.palette.white == [255; 4]),
            "{bare}"
        );
        assert!(edit("colors = 1\n", "colors.text", &Put::Text("#ffffff".into())).is_err());
    }

    #[test]
    fn a_looks_values_are_copied_and_forgotten() {
        let config = "version = 1\n# mine\n[look.dots]\nlock = \"b\" # big\nkeyboard = \"warm\"\nopacity = 0.2\n";
        let out = copy_values(config, "dots", "look", &["opacity"]).unwrap();
        let settings = crate::Settings::parse(&format!("{out}\n[appearance]\nlook = \"look\"\n"));
        assert!(settings.1.is_empty(), "{:?}\n{out}", settings.1);
        assert_eq!(settings.0.text("lock.style"), "b");
        assert_eq!(settings.0.text("keyboard.skin"), "warm");
        assert_eq!(settings.0.look_number("look", "opacity"), None);
        assert!(out.starts_with(config), "{out}");
        assert_eq!(copy_values(config, "veil", "look", &[]).unwrap(), config);
        let left = format!("{config}[look.look]\nopacity = 0.2\nsystem = \"cards\"\n");
        assert_eq!(copy_values(&left, "veil", "look", &[]).unwrap(), config);
        assert_eq!(
            copy_values(&left, "dots", "look", &["opacity"]).unwrap(),
            copy_values(config, "dots", "look", &["opacity"]).unwrap(),
            "a look deleted by hand leaves nothing to the next of its name"
        );
        assert_eq!(
            forget_values(&out, "look").unwrap().trim_end(),
            config.trim_end()
        );
        assert_eq!(
            forget_values("version = 1\n[look.look]\nlock = \"b\"\n", "look").unwrap(),
            "version = 1\n"
        );
    }

    #[test]
    fn a_built_in_look_written_down_is_edited_where_it_is() {
        let look = subline_look::built_in("paper").unwrap();
        let text = file::to_text(&look, "Paper 2", &|key| format!("about {key}"));
        let out = edit(&text, "glass.material", &Put::Text("liquid".into())).unwrap();
        assert_eq!(
            out,
            text.replace("material = \"none\"", "material = \"liquid\"")
        );
        assert!(parse(&out).unwrap().glass.is_some());
    }
}
