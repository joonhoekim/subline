//! Settings (원칙 6): every knob with its description, unit, range and default in one table,
//! read from TOML (`~/.config/subline/config.toml`). A value that is missing, of the wrong
//! type or out of range falls back to its default with a warning; nothing in a settings file
//! can stop the shell.

use std::collections::BTreeMap;

/// The settings format's version; files from later versions are read for the keys known here.
pub const VERSION: i64 = 1;

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Value {
    Number(f64),
    Bool(bool),
    Choice(&'static str),
}

#[derive(Debug, Clone, Copy)]
pub enum Kind {
    Number { min: f64, max: f64 },
    Bool,
    Choice(&'static [&'static str]),
}

#[derive(Debug)]
pub struct Knob {
    /// `section.name`, as written in the file.
    pub key: &'static str,
    /// A few words for a settings screen.
    pub title: &'static str,
    pub kind: Kind,
    pub default: Value,
    pub unit: &'static str,
    /// What it does, for people and for agents editing the file.
    pub about: &'static str,
}

const fn number(key: &'static str, title: &'static str, default: f64, min: f64, max: f64, unit: &'static str, about: &'static str) -> Knob {
    Knob { key, title, kind: Kind::Number { min, max }, default: Value::Number(default), unit, about }
}

const fn flag(key: &'static str, title: &'static str, default: bool, about: &'static str) -> Knob {
    Knob { key, title, kind: Kind::Bool, default: Value::Bool(default), unit: "", about }
}

/// Every knob subline reads [잠정: the values are starting points, tuned on the device].
pub static KNOBS: &[Knob] = &[
    number("gesture.edge_mm", "엣지 폭", 3.5, 2.0, 8.0, "mm", "화면 위·아래 끝에서 이만큼 안에서 시작한 터치는 셸이 바로 가져간다(2장)"),
    number("gesture.decision_window_ms", "세 손가락 판정 시간", 60.0, 20.0, 200.0, "ms", "세 번째 손가락이 첫 손가락 뒤 이 시간 안에 닿아야 셸 제스처 후보가 된다(2장)"),
    number("gesture.move_threshold_mm", "움직임 문턱", 3.0, 1.0, 10.0, "mm", "손가락이 이만큼 움직여야 제스처가 시작된다(2장)"),
    number("gesture.spring_omega", "스프링 세기", 20.0, 8.0, 40.0, "1/s", "손을 뗀 뒤의 스프링 상수. 클수록 빨리 멈춘다(3장)"),
    number("gesture.dock_mm", "독 거리", 25.0, 10.0, 60.0, "mm", "하단 끌기: 이보다 짧으면 독, 길면 오버뷰(4장)"),
    number("gesture.home_mm", "홈 거리", 50.0, 20.0, 100.0, "mm", "하단 끌기: 이보다 길면 홈(4장)"),
    number("gesture.flick_mm_s", "던지기 속도", 300.0, 100.0, 1000.0, "mm/s", "하단에서 이보다 빠르게 던지면 거리와 상관없이 홈(4장)"),
    number("gesture.keyboard_edge_from", "키보드 엣지 시작 높이", 0.6, 0.2, 0.9, "화면 높이 비율", "우측 엣지의 이 높이 아래에서 안쪽으로 쓸면 키보드를 부른다(8장)"),
    number("gesture.keyboard_mm", "키보드 호출 거리", 10.0, 4.0, 30.0, "mm", "우측 엣지에서 키보드를 부르려면 이만큼 안쪽으로 쓸어야 한다(8장)"),
    flag("haptics.enabled", "제스처 진동", true, "제스처 단계 경계의 진동(3장)"),
    flag("haptics.keys", "키 진동", true, "화상 키보드 키를 누를 때의 진동(3장)"),
    Knob {
        key: "display.rotation_animation",
        title: "회전 애니메이션",
        kind: Kind::Choice(&["none", "turn"]),
        default: Value::Choice("none"),
        unit: "",
        about: "자동 회전 때의 애니메이션: none(바로 바뀜), turn(옛 화면과 새 화면이 함께 돈다)(11장)",
    },
    flag("session.restore", "다시 열기", true, "다음 로그인 때 열려 있던 앱을 다시 열고 워크스페이스·순서·폭을 돌려준다(6장)"),
    flag("hints.handle", "하단 핸들", true, "하단 핸들을 그린다. 꺼도 하단 엣지 제스처는 동작한다(4장)"),
    flag("hints.keyboard", "키보드 힌트", true, "우측 엣지의 키보드 힌트를 그린다(8장)"),
    flag("strip.ribbon_icons", "창 아이콘", true, "상단 스트립 가운데에 리본 순서대로 창 아이콘을 보인다(5장)"),
    number("keyboard.repeat_delay_ms", "반복 지연", 500.0, 150.0, 2000.0, "ms", "키를 누르고 있으면 이 시간 뒤부터 반복된다"),
    number("keyboard.repeat_rate", "반복 속도", 30.0, 5.0, 60.0, "회/s", "키 반복 속도"),
    Knob {
        key: "keys.preset",
        title: "단축키 묶음",
        kind: Kind::Choice(&["default", "ijkl"]),
        default: Value::Choice("default"),
        unit: "",
        about: "단축키 묶음: default(9장의 표), ijkl(niri·Hyprland에서 쓰던 IJKL 키맵). [keys.bind]의 \"조합\" = \"동작\"이 그 위에 덧씌워진다(9장)",
    },
    Knob {
        key: "keys.mod",
        title: "Mod 키",
        kind: Kind::Choice(&["super", "alt"]),
        default: Value::Choice("super"),
        unit: "",
        about: "단축키의 Mod 키. 다른 데스크톱 안에 중첩해 띄우면 Super를 그쪽이 가져가므로 Alt를 쓴다(9장)",
    },
];

#[derive(Debug, Clone, PartialEq)]
pub struct Settings {
    values: BTreeMap<&'static str, Value>,
    /// `[keys.bind]`: key combination → action, in file order.
    pub bindings: Vec<(String, String)>,
    /// `[workspaces] names`: the first workspace's name first; empty for none (7장).
    pub workspace_names: Vec<String>,
}

impl Default for Settings {
    fn default() -> Self {
        Self { values: KNOBS.iter().map(|k| (k.key, k.default)).collect(), bindings: Vec::new(), workspace_names: Vec::new() }
    }
}

impl Settings {
    /// Reads a settings file; anything it cannot use is left at its default and reported.
    pub fn parse(text: &str) -> (Self, Vec<String>) {
        let mut settings = Self::default();
        let mut warnings = Vec::new();
        let table: toml::Table = match text.parse() {
            Ok(table) => table,
            Err(err) => return (settings, vec![format!("설정 파일을 읽지 못해 기본값을 씁니다: {err}")]),
        };
        let mut seen = Vec::new();
        for (section, entries) in &table {
            if section == "version" {
                match entries.as_integer() {
                    Some(v) if v > VERSION => warnings.push(format!("version {v}은 이 subline({VERSION})보다 새 형식입니다. 아는 값만 읽습니다")),
                    Some(_) => {}
                    None => warnings.push("version은 정수여야 합니다".to_owned()),
                }
                continue;
            }
            let Some(entries) = entries.as_table() else {
                warnings.push(format!("[{section}]는 표여야 합니다"));
                continue;
            };
            for (name, value) in entries {
                let key = format!("{section}.{name}");
                if key == "keys.bind" {
                    match value.as_table() {
                        Some(binds) => {
                            for (combo, action) in binds {
                                match action.as_str() {
                                    Some(action) => settings.bindings.push((combo.clone(), action.to_owned())),
                                    None => warnings.push(format!("keys.bind.{combo}: 동작은 문자열이어야 합니다")),
                                }
                            }
                        }
                        None => warnings.push("[keys.bind]는 표여야 합니다".to_owned()),
                    }
                    continue;
                }
                if key == "workspaces.names" {
                    match value.as_array() {
                        Some(names) => settings.workspace_names = names.iter().map(|n| n.as_str().unwrap_or("").trim().to_owned()).collect(),
                        None => warnings.push("workspaces.names는 문자열 목록이어야 합니다".to_owned()),
                    }
                    continue;
                }
                let Some(knob) = KNOBS.iter().find(|k| k.key == key) else {
                    warnings.push(format!("모르는 설정 {key}"));
                    continue;
                };
                seen.push(knob.key);
                match read(knob, value) {
                    Ok(v) => {
                        settings.values.insert(knob.key, v);
                    }
                    Err(why) => warnings.push(format!("{key}: {why}, 기본값을 씁니다")),
                }
            }
        }
        (settings, warnings)
    }

    pub fn number(&self, key: &str) -> f64 {
        match self.values.get(key) {
            Some(Value::Number(v)) => *v,
            _ => panic!("no number setting {key}"),
        }
    }

    pub fn flag(&self, key: &str) -> bool {
        match self.values.get(key) {
            Some(Value::Bool(v)) => *v,
            _ => panic!("no flag setting {key}"),
        }
    }

    pub fn choice(&self, key: &str) -> &'static str {
        match self.values.get(key) {
            Some(Value::Choice(v)) => v,
            _ => panic!("no choice setting {key}"),
        }
    }
}

fn read(knob: &Knob, value: &toml::Value) -> Result<Value, String> {
    match knob.kind {
        Kind::Number { min, max } => {
            let v = value.as_float().or_else(|| value.as_integer().map(|i| i as f64)).ok_or("숫자여야 합니다")?;
            if (min..=max).contains(&v) { Ok(Value::Number(v)) } else { Err(format!("{v}는 {min}~{max} 밖입니다")) }
        }
        Kind::Bool => value.as_bool().map(Value::Bool).ok_or_else(|| "true나 false여야 합니다".to_owned()),
        Kind::Choice(choices) => {
            let v = value.as_str().ok_or("문자열이어야 합니다")?;
            choices.iter().find(|c| **c == v).map(|c| Value::Choice(c)).ok_or_else(|| format!("{v}는 {} 중 하나여야 합니다", choices.join(", ")))
        }
    }
}

/// The schema as a Markdown table: every knob, what it does, its unit, range and default.
pub fn schema_markdown() -> String {
    let mut out = format!("subline 설정 (version {VERSION}). `~/.config/subline/config.toml`, 저장하면 바로 적용된다.\n\n");
    out.push_str("| 키 | 설명 | 단위 | 범위 | 기본값 |\n| --- | --- | --- | --- | --- |\n");
    for knob in KNOBS {
        let range = match knob.kind {
            Kind::Number { min, max } => format!("{min}~{max}"),
            Kind::Bool => "true, false".to_owned(),
            Kind::Choice(c) => c.join(", "),
        };
        let default = match knob.default {
            Value::Number(v) => v.to_string(),
            Value::Bool(v) => v.to_string(),
            Value::Choice(v) => format!("\"{v}\""),
        };
        out.push_str(&format!("| `{}` | {} | {} | {range} | {default} |\n", knob.key, knob.about, knob.unit));
    }
    out
}

/// The schema as JSON, for tools that build on it (the settings app reads `KNOBS` itself).
pub fn schema_json() -> String {
    let knobs: Vec<serde_json::Value> = KNOBS
        .iter()
        .map(|k| {
            let mut v = serde_json::json!({ "key": k.key, "title": k.title, "about": k.about, "unit": k.unit, "default": value_json(k.default) });
            match k.kind {
                Kind::Number { min, max } => {
                    v["kind"] = "number".into();
                    v["min"] = min.into();
                    v["max"] = max.into();
                }
                Kind::Bool => v["kind"] = "bool".into(),
                Kind::Choice(c) => {
                    v["kind"] = "choice".into();
                    v["choices"] = c.into();
                }
            }
            v
        })
        .collect();
    serde_json::to_string_pretty(&serde_json::json!({ "version": VERSION, "knobs": knobs })).unwrap()
}

fn value_json(value: Value) -> serde_json::Value {
    match value {
        Value::Number(v) => v.into(),
        Value::Bool(v) => v.into(),
        Value::Choice(v) => v.into(),
    }
}

impl Knob {
    pub fn get(key: &str) -> Option<&'static Knob> {
        KNOBS.iter().find(|k| k.key == key)
    }
}

impl Settings {
    /// The value of a knob, whatever its kind.
    pub fn value(&self, key: &str) -> Option<Value> {
        self.values.get(key).copied()
    }
}

/// `text` with `key` set to `value`, or taken out for `None`; everything else in the file, its
/// comments and order included, stays as it was. A value equal to the default is taken out too,
/// so the file holds only what was changed [잠정].
pub fn edit(text: &str, key: &str, value: Option<Value>) -> Result<String, String> {
    let knob = Knob::get(key).ok_or_else(|| format!("모르는 설정 {key}"))?;
    let mut doc: toml_edit::DocumentMut = text.parse().map_err(|e: toml_edit::TomlError| e.to_string())?;
    if !doc.contains_key("version") {
        doc["version"] = toml_edit::value(VERSION);
    }
    let (section, name) = key.split_once('.').expect("knob keys are section.name");
    match value.filter(|v| *v != knob.default) {
        Some(v) => {
            let item = match v {
                Value::Number(n) if n.fract() == 0.0 => toml_edit::value(n as i64),
                Value::Number(n) => toml_edit::value(n),
                Value::Bool(b) => toml_edit::value(b),
                Value::Choice(c) => toml_edit::value(c),
            };
            if !doc.contains_table(section) {
                doc[section] = toml_edit::table();
            }
            doc[section][name] = item;
        }
        None => {
            if let Some(table) = doc.get_mut(section).and_then(|t| t.as_table_like_mut()) {
                table.remove(name);
                if table.is_empty() && !doc[section].as_table().is_some_and(|t| t.iter().any(|(_, v)| v.is_table())) {
                    doc.remove(section);
                }
            }
        }
    }
    Ok(doc.to_string())
}

/// `text` with the workspace names set (7장), the rest of the file as it was. Trailing empty
/// names are dropped, and with none left the key goes.
pub fn edit_workspace_names(text: &str, names: &[String]) -> Result<String, String> {
    let mut doc: toml_edit::DocumentMut = text.parse().map_err(|e: toml_edit::TomlError| e.to_string())?;
    if !doc.contains_key("version") {
        doc["version"] = toml_edit::value(VERSION);
    }
    let keep = names.iter().rposition(|n| !n.trim().is_empty()).map_or(0, |i| i + 1);
    if keep == 0 {
        if let Some(table) = doc.get_mut("workspaces").and_then(|t| t.as_table_like_mut()) {
            table.remove("names");
            if table.is_empty() {
                doc.remove("workspaces");
            }
        }
    } else {
        if !doc.contains_table("workspaces") {
            doc["workspaces"] = toml_edit::table();
        }
        let array: toml_edit::Array = names[..keep].iter().map(|n| n.trim()).collect();
        doc["workspaces"]["names"] = toml_edit::value(array);
    }
    Ok(doc.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_values_and_falls_back_with_warnings() {
        let text = "version = 1\n[gesture]\nedge_mm = 5\nspring_omega = 99.0\nnope = 1\n[haptics]\nkeys = false\n[display]\nrotation_animation = \"spin\"\n";
        let (s, warnings) = Settings::parse(text);
        assert_eq!(s.number("gesture.edge_mm"), 5.0, "integers are numbers too");
        assert_eq!(s.number("gesture.spring_omega"), 20.0, "out of range: default");
        assert!(!s.flag("haptics.keys"));
        assert_eq!(s.choice("display.rotation_animation"), "none");
        assert_eq!(warnings.len(), 3, "{warnings:?}");
    }

    #[test]
    fn broken_files_and_later_versions() {
        let (s, warnings) = Settings::parse("[gesture\n");
        assert_eq!(s, Settings::default());
        assert_eq!(warnings.len(), 1);
        let (s, warnings) = Settings::parse("version = 2\n[hints]\nhandle = false\n");
        assert!(!s.flag("hints.handle"));
        assert_eq!(warnings.len(), 1);
    }

    #[test]
    fn key_bindings() {
        let (s, warnings) = Settings::parse("[keys]\npreset = \"ijkl\"\n[keys.bind]\n\"Mod+Return\" = \"spawn:foot\"\n\"Mod+E\" = \"none\"\n");
        assert!(warnings.is_empty(), "{warnings:?}");
        assert_eq!(s.choice("keys.preset"), "ijkl");
        assert_eq!(s.bindings, [("Mod+Return".to_owned(), "spawn:foot".to_owned()), ("Mod+E".to_owned(), "none".to_owned())]);
    }

    #[test]
    fn edits_keep_the_rest_of_the_file() {
        let text = "# mine\nversion = 1\n\n[gesture]\n# feels right\nedge_mm = 5\n\n[keys.bind]\n\"Mod+E\" = \"none\"\n";
        let out = edit(text, "gesture.home_mm", Some(Value::Number(60.0))).unwrap();
        assert!(out.contains("# mine") && out.contains("# feels right") && out.contains("home_mm = 60"), "{out}");
        let (s, warnings) = Settings::parse(&out);
        assert!(warnings.is_empty(), "{warnings:?}");
        assert_eq!(s.number("gesture.home_mm"), 60.0);
        assert_eq!(s.bindings.len(), 1);
        let out = edit(&out, "gesture.home_mm", Some(Value::Number(50.0))).unwrap();
        assert!(!out.contains("home_mm"), "the default is taken out: {out}");
        let out = edit("", "haptics.keys", Some(Value::Bool(false))).unwrap();
        assert_eq!(out, "version = 1\n\n[haptics]\nkeys = false\n");
        let out = edit(&out, "haptics.keys", None).unwrap();
        assert_eq!(out, "version = 1\n");
        assert!(schema_json().contains("\"gesture.edge_mm\""));
        let out = edit_workspace_names("version = 1\n", &["메일".into(), "".into(), "코딩".into(), "".into()]).unwrap();
        assert_eq!(Settings::parse(&out).0.workspace_names, ["메일", "", "코딩"]);
        assert_eq!(edit_workspace_names(&out, &[]).unwrap(), "version = 1\n");
    }

    #[test]
    fn every_default_is_in_range() {
        let (s, warnings) = Settings::parse("");
        assert!(warnings.is_empty());
        for knob in KNOBS {
            if let (Kind::Number { min, max }, Value::Number(v)) = (knob.kind, knob.default) {
                assert!((min..=max).contains(&v), "{}", knob.key);
            }
        }
        assert!(schema_markdown().contains("`gesture.edge_mm`"));
        let _ = s;
    }
}
