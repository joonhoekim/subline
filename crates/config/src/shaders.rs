//! Screen shader files: where they are, what they say of themselves, and their knobs.
//!
//! A shader is named by its path under `$XDG_CONFIG_HOME/subline/shaders` without `.frag` or
//! `.glsl` (hyprshade's) (`crt/crt`), or by a path (`~/x.frag`, `/x.frag`). Its first line `// name.frag — what it does`
//! describes it. A knob is a `#define` with a range in its comment, as rice-studio writes them:
//! `#define CURVE 0.2 // @0..0.3[:step] [!motion] what it does`. A knob's value is put into the
//! source as it is compiled, so a knob may stand where GLSL wants a constant.

use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
};

use subline_i18n::tr;

use crate::{Settings, document, remove_in, set_value};

/// `$XDG_CONFIG_HOME/subline/shaders`.
pub fn dir() -> PathBuf {
    crate::file::config_dir().join("shaders")
}

/// The file shader `name` is.
pub fn path(name: &str) -> PathBuf {
    if let Some(rest) = name.strip_prefix("~/") {
        return std::env::var_os("HOME")
            .map(PathBuf::from)
            .unwrap_or_default()
            .join(rest);
    }
    if name.starts_with('/') {
        return PathBuf::from(name);
    }
    let files = EXTENSIONS.map(|e| dir().join(format!("{name}.{e}")));
    files
        .iter()
        .find(|f| f.is_file())
        .unwrap_or(&files[0])
        .clone()
}

/// What a shader file in the shaders folder ends in, the first winning.
const EXTENSIONS: [&str; 2] = ["frag", "glsl"];

/// The shaders in the shaders folder, by name, in order.
pub fn available() -> Vec<String> {
    let root = dir();
    let mut names = Vec::new();
    collect(&root, &root, &mut names);
    names.sort();
    names.dedup();
    names
}

fn collect(root: &Path, at: &Path, names: &mut Vec<String>) {
    let Ok(entries) = std::fs::read_dir(at) else {
        return;
    };
    for entry in entries.flatten() {
        let p = entry.path();
        if p.is_dir() {
            if entry.file_name() != ".git" {
                collect(root, &p, names);
            }
        } else if p
            .extension()
            .is_some_and(|e| EXTENSIONS.iter().any(|x| e == *x))
            && let Ok(rel) = p.with_extension("").strip_prefix(root)
        {
            names.push(rel.to_string_lossy().into_owned());
        }
    }
}

/// What a shader's first comment line says after its name; lines before it (`#version`,
/// `precision`, blank) are passed over.
pub fn about(source: &str) -> String {
    let Some(text) = source
        .lines()
        .map(str::trim)
        .find(|l| !l.is_empty() && !l.starts_with('#') && !l.starts_with("precision"))
        .and_then(|l| l.strip_prefix("//"))
    else {
        return String::new();
    };
    match text.split_once('—').or_else(|| text.split_once(" - ")) {
        Some((_, about)) => about.trim().to_owned(),
        None => String::new(),
    }
}

/// A `#define` the user may turn.
#[derive(Debug, Clone, PartialEq)]
pub struct Knob {
    pub name: String,
    pub default: f64,
    pub min: f64,
    pub max: f64,
    pub step: f64,
    /// Written without a point: put back as a whole number.
    pub whole: bool,
    /// It turns motion on or off: 0 under reduced motion.
    pub motion: bool,
    pub about: String,
}

/// The knobs of `source`, in order.
pub fn knobs(source: &str) -> Vec<Knob> {
    source.lines().filter_map(knob).collect()
}

fn knob(line: &str) -> Option<Knob> {
    let rest = line.trim_start().strip_prefix("#define")?;
    let (code, comment) = rest.split_once("//")?;
    let mut words = code.split_whitespace();
    let (name, value) = (words.next()?, words.next()?);
    if words.next().is_some() {
        return None;
    }
    let literal = value.trim_end_matches(['f', 'F']);
    let default: f64 = literal.parse().ok()?;
    let spec = comment.trim_start().strip_prefix('@')?;
    let (range, about) = spec.split_once(char::is_whitespace).unwrap_or((spec, ""));
    let (range, step) = match range.split_once(':') {
        Some((r, s)) => (r, Some(s.parse::<f64>().ok()?)),
        None => (range, None),
    };
    let (min, max) = range.split_once("..")?;
    let (min, max): (f64, f64) = (min.parse().ok()?, max.parse().ok()?);
    if max <= min {
        return None;
    }
    let about = about.trim();
    let (motion, about) = match about.strip_prefix("!motion") {
        Some(rest) => (true, rest.trim()),
        None => (false, about),
    };
    let whole = !literal.contains(['.', 'e', 'E']);
    Some(Knob {
        name: name.to_owned(),
        default,
        min,
        max,
        step: step.unwrap_or(if whole { 1.0 } else { (max - min) / 100.0 }),
        whole,
        motion,
        about: about.to_owned(),
    })
}

/// `source` with each knob named in `values` set to its value (kept in its range), and motion
/// knobs at 0 when `still`.
pub fn apply(source: &str, values: &[(String, f64)], still: bool) -> String {
    let mut out = String::with_capacity(source.len());
    for line in source.lines() {
        match knob(line) {
            Some(k) => {
                let set = values
                    .iter()
                    .rev()
                    .find(|(n, _)| *n == k.name)
                    .map(|(_, v)| *v);
                let v = if still && k.motion {
                    0.0
                } else {
                    set.unwrap_or(k.default).clamp(k.min, k.max)
                };
                let text = if k.whole {
                    format!("{}", v.round() as i64)
                } else {
                    format!("{v:?}")
                };
                let indent = &line[..line.len() - line.trim_start().len()];
                out.push_str(&format!("{indent}#define {} {text}", k.name));
            }
            None => out.push_str(line),
        }
        out.push('\n');
    }
    out
}

/// A preset: a list of shaders and their values, written into `[shaders]` at once.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Preset {
    pub chain: Vec<String>,
    pub values: BTreeMap<String, Vec<(String, f64)>>,
}

/// `[shaders] chain` and a preset's `chain`.
pub(crate) fn read_chain(
    value: &toml::Value,
    key: &str,
    warnings: &mut Vec<String>,
) -> Vec<String> {
    let Some(list) = value.as_array() else {
        warnings.push(tr!("warning-not-string", key = key));
        return Vec::new();
    };
    let mut chain = Vec::new();
    for item in list {
        match item.as_str() {
            Some(n) if !n.trim().is_empty() => chain.push(n.trim().to_owned()),
            _ => warnings.push(tr!("warning-not-string", key = key)),
        }
    }
    chain
}

/// `[<key>."<shader>"] KNOB = value`, by shader.
pub(crate) fn read_values(
    value: &toml::Value,
    key: &str,
    warnings: &mut Vec<String>,
) -> BTreeMap<String, Vec<(String, f64)>> {
    let mut values = BTreeMap::new();
    let Some(shaders) = value.as_table() else {
        warnings.push(tr!("config-section-not-table", section = key));
        return values;
    };
    for (shader, knobs) in shaders {
        let Some(knobs) = knobs.as_table() else {
            warnings.push(tr!(
                "config-section-not-table",
                section = format!("{key}.{shader}")
            ));
            continue;
        };
        let mut set = Vec::new();
        for (knob, v) in knobs {
            match v.as_float().or(v.as_integer().map(|i| i as f64)) {
                Some(v) => set.push((knob.clone(), v)),
                None => warnings.push(tr!(
                    "warning-bad-value",
                    key = format!("{key}.{shader}.{knob}"),
                    reason = tr!("value-not-number")
                )),
            }
        }
        values.insert(shader.clone(), set);
    }
    values
}

/// `[shaders.presets.<name>]`: `chain` and `values`.
pub(crate) fn read_presets(
    value: &toml::Value,
    key: &str,
    warnings: &mut Vec<String>,
) -> BTreeMap<String, Preset> {
    let mut presets = BTreeMap::new();
    let Some(table) = value.as_table() else {
        warnings.push(tr!("config-section-not-table", section = key));
        return presets;
    };
    for (name, preset) in table {
        let at = format!("{key}.{name}");
        let Some(preset) = preset.as_table() else {
            warnings.push(tr!("config-section-not-table", section = at.as_str()));
            continue;
        };
        let mut p = Preset::default();
        for (field, v) in preset {
            match field.as_str() {
                "chain" => p.chain = read_chain(v, &format!("{at}.chain"), warnings),
                "values" => p.values = read_values(v, &format!("{at}.values"), warnings),
                _ => warnings.push(tr!("config-unknown", key = format!("{at}.{field}"))),
            }
        }
        presets.insert(name.clone(), p);
    }
    presets
}

/// The table `key` in `table`, made when it is not there: without a header of its own while it
/// holds only tables.
fn child<'a>(
    table: &'a mut dyn toml_edit::TableLike,
    key: &str,
) -> Result<&'a mut dyn toml_edit::TableLike, String> {
    if table.get(key).is_none() {
        let mut t = toml_edit::Table::new();
        t.set_implicit(true);
        table.insert(key, toml_edit::Item::Table(t));
    }
    table
        .get_mut(key)
        .and_then(|t| t.as_table_like_mut())
        .ok_or_else(|| tr!("config-key-not-table", key = key))
}

fn shaders_mut(doc: &mut toml_edit::DocumentMut) -> Result<&mut dyn toml_edit::TableLike, String> {
    child(doc.as_table_mut(), "shaders")
}

fn number(v: f64) -> toml_edit::Value {
    let v = (v * 1e6).round() / 1e6;
    if v.fract() == 0.0 && v.abs() < 1e15 {
        (v as i64).into()
    } else {
        v.into()
    }
}

fn set_chain(table: &mut dyn toml_edit::TableLike, chain: &[String]) {
    set_value(
        table,
        "chain",
        chain
            .iter()
            .map(String::as_str)
            .collect::<toml_edit::Array>()
            .into(),
    );
}

/// Puts shader `shader`'s `values` in `table`, in place of what was there.
fn set_values(
    table: &mut dyn toml_edit::TableLike,
    shader: &str,
    values: &[(String, f64)],
) -> Result<(), String> {
    table.remove(shader);
    if values.is_empty() {
        return Ok(());
    }
    let knobs = child(table, shader)?;
    for (knob, v) in values {
        set_value(knobs, knob, number(*v));
    }
    Ok(())
}

fn set_chain_in(doc: &mut toml_edit::DocumentMut, chain: &[String]) -> Result<(), String> {
    match chain.is_empty() {
        true => remove_in(doc, "shaders", &["chain"]),
        false => set_chain(shaders_mut(doc)?, chain),
    }
    Ok(())
}

/// `text` with `[shaders] chain` set (taken out when empty).
pub fn edit_chain(text: &str, chain: &[String]) -> Result<String, String> {
    let mut doc = document(text)?;
    set_chain_in(&mut doc, chain)?;
    Ok(doc.to_string())
}

/// `text` with shader `shader`'s knob `knob` set in `[shaders.values]`, or taken out.
pub fn edit_value(
    text: &str,
    shader: &str,
    knob: &str,
    value: Option<f64>,
) -> Result<String, String> {
    let mut doc = document(text)?;
    match value {
        Some(v) => set_value(
            child(child(shaders_mut(&mut doc)?, "values")?, shader)?,
            knob,
            number(v),
        ),
        None => remove_in(&mut doc, "shaders", &["values", shader, knob]),
    }
    Ok(doc.to_string())
}

/// `text` with preset `name`'s list as the chain, and its values for its shaders in place of
/// theirs.
pub fn apply_preset(text: &str, name: &str) -> Result<String, String> {
    let (settings, _) = Settings::parse(text);
    let preset = settings
        .shader_presets
        .get(name)
        .ok_or_else(|| tr!("config-unknown", key = format!("shaders.presets.{name}")))?;
    let mut doc = document(text)?;
    set_chain_in(&mut doc, &preset.chain)?;
    for shader in &preset.chain {
        remove_in(&mut doc, "shaders", &["values", shader]);
        let values = preset.values.get(shader).map_or(&[][..], Vec::as_slice);
        if !values.is_empty() {
            set_values(child(shaders_mut(&mut doc)?, "values")?, shader, values)?;
        }
    }
    Ok(doc.to_string())
}

/// `text` with the shaders now and their values kept as preset `name`, in place of one so named.
pub fn save_preset(text: &str, name: &str) -> Result<String, String> {
    let name = name.trim();
    if name.is_empty() {
        return Err(tr!("config-unknown", key = "shaders.presets"));
    }
    let (settings, _) = Settings::parse(text);
    let chain = settings.screen_shaders();
    let mut doc = document(text)?;
    let presets = child(shaders_mut(&mut doc)?, "presets")?;
    presets.remove(name);
    let preset = child(presets, name)?;
    set_chain(preset, &chain);
    for shader in &chain {
        let values = settings.shader_values(shader);
        if !values.is_empty() {
            set_values(child(preset, "values")?, shader, values)?;
        }
    }
    Ok(doc.to_string())
}

/// `text` without preset `name`.
pub fn delete_preset(text: &str, name: &str) -> Result<String, String> {
    let mut doc = document(text)?;
    remove_in(&mut doc, "shaders", &["presets", name]);
    Ok(doc.to_string())
}

/// The preset the shaders and their values are now, if one is.
pub fn current_preset(settings: &Settings) -> Option<&str> {
    let chain = settings.screen_shaders();
    let same = |a: &[(String, f64)], b: &[(String, f64)]| {
        a.len() == b.len()
            && a.iter()
                .all(|(k, v)| b.iter().any(|(k2, v2)| k == k2 && (v - v2).abs() < 1e-6))
    };
    settings
        .shader_presets
        .iter()
        .find(|(_, p)| {
            p.chain == chain
                && chain.iter().all(|s| {
                    same(
                        settings.shader_values(s),
                        p.values.get(s).map_or(&[], Vec::as_slice),
                    )
                })
        })
        .map(|(n, _)| n.as_str())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shaders_are_named_by_their_folders_and_git_is_passed_over() {
        let root = std::env::temp_dir().join(format!("subline-shaders-{}", std::process::id()));
        for f in [
            "top.frag",
            "ricing/retro/crt.frag",
            "eyes/paper.frag",
            "eyes/paper.glsl",
            "hypr/vibrance.glsl",
            "dots/.config/hypr/crt.frag",
            ".git/x.frag",
            "eyes/notes.txt",
        ] {
            let p = root.join(f);
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            std::fs::write(p, "").unwrap();
        }
        let mut names = Vec::new();
        collect(&root, &root, &mut names);
        names.sort();
        std::fs::remove_dir_all(&root).unwrap();
        names.dedup();
        assert_eq!(
            names,
            [
                "dots/.config/hypr/crt",
                "eyes/paper",
                "hypr/vibrance",
                "ricing/retro/crt",
                "top"
            ]
        );
    }

    const CRT: &str = "// crt.frag — an old screen: curve, scanlines
#define CURVE 0.207 // @0..0.3 how far the glass bulges
#define ROLL 1.0 // @0..1:0.5 !motion the hum bar rolls
#define TAPS 8 // @1..16 samples
#define PLAIN 3
#define ODD 2 // not a knob
void main() {}
";

    #[test]
    fn a_shader_tells_what_it_is_and_its_knobs() {
        assert_eq!(about(CRT), "an old screen: curve, scanlines");
        assert_eq!(
            about("#version 300 es\n\n// crt.frag — an old screen\nvoid main() {}\n"),
            "an old screen",
            "past #version"
        );
        assert_eq!(
            about("void main() {}\n// x.frag — late\n"),
            "",
            "only before the code"
        );
        let k = knobs(CRT);
        assert_eq!(
            k.iter().map(|k| k.name.as_str()).collect::<Vec<_>>(),
            ["CURVE", "ROLL", "TAPS"]
        );
        assert_eq!(
            (k[0].min, k[0].max, k[0].whole, k[0].about.as_str()),
            (0.0, 0.3, false, "how far the glass bulges")
        );
        assert!((k[0].step - 0.003).abs() < 1e-9);
        assert_eq!(
            (k[1].step, k[1].motion, k[1].about.as_str()),
            (0.5, true, "the hum bar rolls")
        );
        assert_eq!((k[2].whole, k[2].step), (true, 1.0));
    }

    #[test]
    fn values_go_into_the_source_in_their_range() {
        let out = apply(CRT, &[("CURVE".into(), 0.1), ("TAPS".into(), 40.0)], false);
        assert!(out.contains("#define CURVE 0.1\n"), "{out}");
        assert!(
            out.contains("#define TAPS 16\n"),
            "kept in range, whole: {out}"
        );
        assert!(out.contains("#define ROLL 1.0\n"), "the default: {out}");
        assert!(out.contains("#define PLAIN 3\n") && out.contains("#define ODD 2 // not a knob\n"));
        assert!(
            apply(CRT, &[], true).contains("#define ROLL 0.0\n"),
            "still: motion off"
        );
    }

    #[test]
    fn presets_are_read_without_warnings_and_are_not_the_chain() {
        let text = "[shaders]\nchain = [\"crt/crt\"]\n[shaders.presets.cozy]\nchain = [\"warm\", \"crt/crt\"]\n[shaders.presets.cozy.values.\"crt/crt\"]\nCURVE = 0.1\n";
        let (s, warnings) = Settings::parse(text);
        assert!(warnings.is_empty(), "{warnings:?}");
        assert_eq!(s.screen_shaders(), ["crt/crt"], "a preset is not the chain");
        let cozy = &s.shader_presets["cozy"];
        assert_eq!(cozy.chain, ["warm", "crt/crt"]);
        assert_eq!(cozy.values["crt/crt"], [("CURVE".to_owned(), 0.1)]);
        let (_, warnings) = Settings::parse("[shaders.presets.cozy]\nchain = [1]\nodd = 2\n");
        assert_eq!(warnings.len(), 2, "{warnings:?}");
    }

    #[test]
    fn the_chain_is_written_in_order() {
        let text = "# mine\n[display]\nscale = 2\n";
        let out = edit_chain(text, &["b".into(), "crt/crt".into()]).unwrap();
        let (s, warnings) = Settings::parse(&out);
        assert!(warnings.is_empty(), "{warnings:?}");
        assert_eq!(s.screen_shaders(), ["b", "crt/crt"]);
        assert!(out.contains("# mine\n[display]\nscale = 2\n"), "{out}");
        let out = edit_chain(&out, &["crt/crt".into(), "b".into()]).unwrap();
        assert_eq!(Settings::parse(&out).0.screen_shaders(), ["crt/crt", "b"]);
        let out = edit_chain(&out, &[]).unwrap();
        assert!(!out.contains("shaders"), "{out}");
        assert!(Settings::parse(&out).0.screen_shaders().is_empty());
        assert!(
            edit_chain("[shaders\n", &[]).is_err(),
            "a broken file is not written over"
        );
    }

    #[test]
    fn knob_values_go_under_their_shader_and_come_out_again() {
        let out = edit_value("", "crt/crt", "CURVE", Some(0.1200000001)).unwrap();
        let out = edit_value(&out, "crt/crt", "TAPS", Some(4.0)).unwrap();
        assert!(
            out.contains("[shaders.values.\"crt/crt\"]\nCURVE = 0.12\nTAPS = 4\n"),
            "{out}"
        );
        assert!(
            !out.contains("[shaders]\n") && !out.contains("[shaders.values]\n"),
            "no empty headers: {out}"
        );
        let (s, warnings) = Settings::parse(&out);
        assert!(warnings.is_empty(), "{warnings:?}");
        assert_eq!(
            s.shader_values("crt/crt"),
            [("CURVE".to_owned(), 0.12), ("TAPS".to_owned(), 4.0)]
        );
        let out = edit_value(&out, "crt/crt", "CURVE", None).unwrap();
        let out = edit_value(&out, "crt/crt", "TAPS", None).unwrap();
        assert!(!out.contains("shaders"), "{out}");
    }

    #[test]
    fn a_preset_is_saved_from_what_runs_and_put_back() {
        let mut text = edit_chain("", &["crt/crt".into(), "warm".into()]).unwrap();
        text = edit_value(&text, "crt/crt", "CURVE", Some(0.1)).unwrap();
        text = edit_value(&text, "other", "X", Some(1.0)).unwrap();
        text = save_preset(&text, " cozy ").unwrap();
        let (s, warnings) = Settings::parse(&text);
        assert!(warnings.is_empty(), "{warnings:?}\n{text}");
        assert_eq!(
            s.shader_presets["cozy"],
            Preset {
                chain: vec!["crt/crt".into(), "warm".into()],
                values: [("crt/crt".to_owned(), vec![("CURVE".to_owned(), 0.1)])].into()
            }
        );
        assert_eq!(current_preset(&s), Some("cozy"));

        text = edit_chain(&text, &["warm".into()]).unwrap();
        text = edit_value(&text, "crt/crt", "CURVE", Some(0.3)).unwrap();
        text = edit_value(&text, "crt/crt", "TAPS", Some(2.0)).unwrap();
        assert_eq!(current_preset(&Settings::parse(&text).0), None);
        text = apply_preset(&text, "cozy").unwrap();
        let (s, _) = Settings::parse(&text);
        assert_eq!(s.screen_shaders(), ["crt/crt", "warm"]);
        assert_eq!(
            s.shader_values("crt/crt"),
            [("CURVE".to_owned(), 0.1)],
            "the preset's values in place of those turned since"
        );
        assert_eq!(
            s.shader_values("other"),
            [("X".to_owned(), 1.0)],
            "a shader the preset leaves out keeps its values"
        );
        assert_eq!(current_preset(&s), Some("cozy"));
        assert!(apply_preset(&text, "none").is_err());

        text = save_preset(&text, "cozy").unwrap();
        assert_eq!(
            Settings::parse(&text).0.shader_presets.len(),
            1,
            "saved again in place"
        );
        text = delete_preset(&text, "cozy").unwrap();
        assert!(Settings::parse(&text).0.shader_presets.is_empty());
        assert!(!text.contains("presets"), "{text}");
        assert!(save_preset(&text, "  ").is_err());
    }

    #[test]
    fn names_are_under_the_shaders_folder_or_paths() {
        assert!(path("crt/crt").ends_with("subline/shaders/crt/crt.frag"));
        assert_eq!(path("/tmp/x.frag"), PathBuf::from("/tmp/x.frag"));
    }
}
