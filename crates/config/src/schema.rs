//! The settings table written out for people (Markdown) and tools (JSON).

use subline_i18n::tr;

use crate::*;

/// The schema as a Markdown table: every knob, what it does, its unit, range and default.
pub fn schema_markdown() -> String {
    let mut out = tr!("schema-head", version = VERSION);
    out.push_str("\n\n");
    out.push_str(&tr!("schema-columns"));
    out.push_str("\n| --- | --- | --- | --- | --- |\n");
    for knob in KNOBS {
        let range = match knob.kind {
            Kind::Number { min, max } => format!("{min}~{max}"),
            Kind::Bool => "true, false".to_owned(),
            Kind::Choice(c) => c.join(", "),
            Kind::Color => "\"#rrggbb\"".to_owned(),
            Kind::Text => tr!("schema-text"),
        };
        let default = match knob.default {
            Value::Number(v) => v.to_string(),
            Value::Bool(v) => v.to_string(),
            Value::Choice(v) => format!("\"{v}\""),
            Value::Color(c) => format!("\"{}\"", color_text(c)),
            Value::Text(t) => format!("\"{t}\""),
        };
        out.push_str(&format!(
            "| `{}` | {} | {} | {range} | {default} |\n",
            knob.key,
            knob.about(),
            knob.unit.text()
        ));
    }
    out
}

/// The schema as JSON, for tools that build on it (the settings app reads `KNOBS` itself).
pub fn schema_json() -> String {
    let knobs: Vec<serde_json::Value> = KNOBS
        .iter()
        .map(|k| {
            let mut v = serde_json::json!({ "key": k.key, "title": k.title(), "about": k.about(), "unit": k.unit.text(), "default": value_json(k.default) });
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
                Kind::Color => v["kind"] = "color".into(),
                Kind::Text => v["kind"] = "text".into(),
            }
            v
        })
        .collect();
    serde_json::to_string_pretty(&serde_json::json!({ "version": VERSION, "knobs": knobs }))
        .unwrap()
}

pub(crate) fn value_json(value: Value) -> serde_json::Value {
    match value {
        Value::Number(v) => v.into(),
        Value::Bool(v) => v.into(),
        Value::Choice(v) => v.into(),
        Value::Color(c) => color_text(c).into(),
        Value::Text(t) => t.into(),
    }
}
