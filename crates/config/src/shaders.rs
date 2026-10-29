//! Screen shader files: where they are, what they say of themselves, and their knobs.
//!
//! A shader is named by its path under `$XDG_CONFIG_HOME/subline/shaders` without `.frag`
//! (`crt/crt`), or by a path (`~/x.frag`, `/x.frag`). Its first line `// name.frag — what it does`
//! describes it. A knob is a `#define` with a range in its comment, as rice-studio writes them:
//! `#define CURVE 0.2 // @0..0.3[:step] [!motion] what it does`. A knob's value is put into the
//! source as it is compiled, so a knob may stand where GLSL wants a constant.

use std::path::{Path, PathBuf};

/// `$XDG_CONFIG_HOME/subline/shaders`.
pub fn dir() -> PathBuf {
    crate::file::config_dir().join("shaders")
}

/// The file shader `name` is.
pub fn path(name: &str) -> PathBuf {
    if let Some(rest) = name.strip_prefix("~/") {
        return std::env::var_os("HOME").map(PathBuf::from).unwrap_or_default().join(rest);
    }
    if name.starts_with('/') {
        return PathBuf::from(name);
    }
    dir().join(format!("{name}.frag"))
}

/// The shaders in the shaders folder, by name, in order.
pub fn available() -> Vec<String> {
    let root = dir();
    let mut names = Vec::new();
    collect(&root, &root, &mut names);
    names.sort();
    names
}

fn collect(root: &Path, at: &Path, names: &mut Vec<String>) {
    let Ok(entries) = std::fs::read_dir(at) else { return };
    for entry in entries.flatten() {
        let p = entry.path();
        if p.is_dir() {
            collect(root, &p, names);
        } else if p.extension().is_some_and(|e| e == "frag")
            && let Ok(rel) = p.with_extension("").strip_prefix(root)
        {
            names.push(rel.to_string_lossy().into_owned());
        }
    }
}

/// What a shader's first comment line says after its name.
pub fn about(source: &str) -> String {
    let first = source.lines().next().unwrap_or_default().trim();
    let Some(text) = first.strip_prefix("//") else { return String::new() };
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
    Some(Knob { name: name.to_owned(), default, min, max, step: step.unwrap_or(if whole { 1.0 } else { (max - min) / 100.0 }), whole, motion, about: about.to_owned() })
}

/// `source` with each knob named in `values` set to its value (kept in its range), and motion
/// knobs at 0 when `still`.
pub fn apply(source: &str, values: &[(String, f64)], still: bool) -> String {
    let mut out = String::with_capacity(source.len());
    for line in source.lines() {
        match knob(line) {
            Some(k) => {
                let set = values.iter().rev().find(|(n, _)| *n == k.name).map(|(_, v)| *v);
                let v = if still && k.motion { 0.0 } else { set.unwrap_or(k.default).clamp(k.min, k.max) };
                let text = if k.whole { format!("{}", v.round() as i64) } else { format!("{v:?}") };
                let indent = &line[..line.len() - line.trim_start().len()];
                out.push_str(&format!("{indent}#define {} {text}", k.name));
            }
            None => out.push_str(line),
        }
        out.push('\n');
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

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
        let k = knobs(CRT);
        assert_eq!(k.iter().map(|k| k.name.as_str()).collect::<Vec<_>>(), ["CURVE", "ROLL", "TAPS"]);
        assert_eq!((k[0].min, k[0].max, k[0].whole, k[0].about.as_str()), (0.0, 0.3, false, "how far the glass bulges"));
        assert!((k[0].step - 0.003).abs() < 1e-9);
        assert_eq!((k[1].step, k[1].motion, k[1].about.as_str()), (0.5, true, "the hum bar rolls"));
        assert_eq!((k[2].whole, k[2].step), (true, 1.0));
    }

    #[test]
    fn values_go_into_the_source_in_their_range() {
        let out = apply(CRT, &[("CURVE".into(), 0.1), ("TAPS".into(), 40.0)], false);
        assert!(out.contains("#define CURVE 0.1\n"), "{out}");
        assert!(out.contains("#define TAPS 16\n"), "kept in range, whole: {out}");
        assert!(out.contains("#define ROLL 1.0\n"), "the default: {out}");
        assert!(out.contains("#define PLAIN 3\n") && out.contains("#define ODD 2 // not a knob\n"));
        assert!(apply(CRT, &[], true).contains("#define ROLL 0.0\n"), "still: motion off");
    }

    #[test]
    fn names_are_under_the_shaders_folder_or_paths() {
        assert!(path("crt/crt").ends_with("subline/shaders/crt/crt.frag"));
        assert_eq!(path("/tmp/x.frag"), PathBuf::from("/tmp/x.frag"));
    }
}
