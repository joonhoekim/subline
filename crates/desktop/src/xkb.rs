//! The keyboard layouts xkeyboard-config knows, for choosing one: its rules file (evdev.xml) under
//! `$XKB_CONFIG_ROOT` or `X11/xkb` of a data directory, else what `xkbcli list` prints.

use std::{
    path::{Path, PathBuf},
    process::Command,
};

/// A layout, or one of its variants.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Layout {
    /// As `keyboard.xkb_layout` takes it: "us".
    pub name: String,
    /// Empty for the layout itself.
    pub variant: String,
    /// "English (US)", "English (Dvorak)".
    pub description: String,
}

/// Every layout and variant, sorted by description; empty where none can be found.
pub fn layouts() -> Vec<Layout> {
    let found = rules_file()
        .and_then(|path| std::fs::read_to_string(path).ok())
        .map(|xml| from_rules(&xml))
        .filter(|l| !l.is_empty())
        .or_else(|| {
            let out = Command::new("xkbcli").arg("list").output().ok()?;
            Some(from_xkbcli(&String::from_utf8_lossy(&out.stdout)))
        });
    let mut layouts = found.unwrap_or_default();
    layouts.sort_by(|a, b| {
        a.description
            .to_lowercase()
            .cmp(&b.description.to_lowercase())
    });
    layouts.dedup();
    layouts
}

fn rules_file() -> Option<PathBuf> {
    let roots = std::env::var_os("XKB_CONFIG_ROOT")
        .map(PathBuf::from)
        .into_iter()
        .chain(
            crate::system_data_dirs()
                .into_iter()
                .map(|d| d.join("X11/xkb")),
        );
    roots
        .map(|root| root.join("rules/evdev.xml"))
        .find(|p| Path::is_file(p))
}

/// Where the first `<tag>` (or `<tag attributes>`) of `text` starts, and where its body does.
fn open_tag(text: &str, tag: &str) -> Option<(usize, usize)> {
    let mut from = 0;
    while let Some(at) = text[from..].find(&format!("<{tag}")).map(|i| i + from) {
        let after = at + 1 + tag.len();
        match text[after..].chars().next() {
            Some('>') => return Some((at, after + 1)),
            Some(' ') => return text[after..].find('>').map(|end| (at, after + end + 1)),
            _ => from = after,
        }
    }
    None
}

/// The text inside the first `<tag>` of `text`.
fn inner<'a>(text: &'a str, tag: &str) -> Option<&'a str> {
    let (_, start) = open_tag(text, tag)?;
    let end = text[start..].find(&format!("</{tag}>"))? + start;
    Some(text[start..end].trim())
}

/// The bodies of each `<tag>…</tag>` in `text`, in order.
fn blocks<'a>(text: &'a str, tag: &str) -> Vec<&'a str> {
    let close = format!("</{tag}>");
    let mut out = Vec::new();
    let mut rest = text;
    while let Some((_, start)) = open_tag(rest, tag) {
        let body = &rest[start..];
        let Some(end) = body.find(&close) else { break };
        out.push(&body[..end]);
        rest = &body[end + close.len()..];
    }
    out
}

fn unescape(text: &str) -> String {
    text.replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&apos;", "'")
        .replace("&amp;", "&")
}

/// The layouts of an xkeyboard-config rules file.
pub(crate) fn from_rules(xml: &str) -> Vec<Layout> {
    let Some(list) = inner(xml, "layoutList") else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for layout in blocks(list, "layout") {
        let item = inner(layout, "configItem").unwrap_or("");
        let (Some(name), Some(description)) = (inner(item, "name"), inner(item, "description"))
        else {
            continue;
        };
        out.push(Layout {
            name: name.to_owned(),
            variant: String::new(),
            description: unescape(description),
        });
        for variant in blocks(inner(layout, "variantList").unwrap_or(""), "variant") {
            let item = inner(variant, "configItem").unwrap_or("");
            if let (Some(v), Some(d)) = (inner(item, "name"), inner(item, "description")) {
                out.push(Layout {
                    name: name.to_owned(),
                    variant: v.to_owned(),
                    description: unescape(d),
                });
            }
        }
    }
    out
}

/// The layouts of `xkbcli list`'s YAML: `- layout: 'us'` then its `variant:` and
/// `description:` lines.
pub(crate) fn from_xkbcli(text: &str) -> Vec<Layout> {
    let value = |line: &str, key: &str| -> Option<String> {
        let rest = line
            .trim_start_matches(['-', ' '])
            .strip_prefix(key)?
            .strip_prefix(':')?
            .trim();
        Some(rest.trim_matches(['\'', '"']).replace("''", "'"))
    };
    let mut out: Vec<Layout> = Vec::new();
    let mut in_layouts = false;
    for line in text.lines() {
        if !line.starts_with(' ') && !line.starts_with('-') {
            in_layouts = line.trim_end() == "layouts:";
            continue;
        }
        if !in_layouts {
            continue;
        }
        if let Some(name) = value(line, "layout") {
            out.push(Layout {
                name,
                variant: String::new(),
                description: String::new(),
            });
        } else if let (Some(v), Some(last)) = (value(line, "variant"), out.last_mut()) {
            last.variant = v;
        } else if let (Some(d), Some(last)) = (value(line, "description"), out.last_mut()) {
            last.description = d;
        }
    }
    out.retain(|l| !l.name.is_empty());
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn layouts_and_variants_from_the_rules() {
        let xml = r#"<?xml version="1.0"?>
<xkbConfigRegistry version="1.1">
  <modelList><model><configItem><name>pc105</name><description>Generic</description></configItem></model></modelList>
  <layoutList>
    <layout>
      <configItem>
        <name>us</name>
        <shortDescription>en</shortDescription>
        <description>English (US)</description>
      </configItem>
      <variantList>
        <variant><configItem popularity="exotic"><name>dvorak</name><description>English (Dvorak)</description></configItem></variant>
      </variantList>
    </layout>
    <layout>
      <configItem><name>kr</name><description>Korean</description></configItem>
    </layout>
    <layout><configItem><name>in</name><description>Indian &amp; more</description></configItem></layout>
  </layoutList>
  <optionList><group><configItem><name>korean</name><description>Korean Hangul/Hanja keys</description></configItem></group></optionList>
</xkbConfigRegistry>"#;
        let l = from_rules(xml);
        let names: Vec<(&str, &str, &str)> = l
            .iter()
            .map(|l| (l.name.as_str(), l.variant.as_str(), l.description.as_str()))
            .collect();
        assert_eq!(
            names,
            [
                ("us", "", "English (US)"),
                ("us", "dvorak", "English (Dvorak)"),
                ("kr", "", "Korean"),
                ("in", "", "Indian & more")
            ]
        );
    }

    #[test]
    fn the_machines_layouts_include_us_if_it_has_any() {
        let layouts = layouts();
        assert!(
            layouts.is_empty()
                || layouts
                    .iter()
                    .any(|l| l.name == "us" && l.variant.is_empty()),
            "{} layouts",
            layouts.len()
        );
    }

    #[test]
    fn layouts_from_xkbcli() {
        let text = "models:\n- name: 'pc105'\n  description: 'Generic'\n\nlayouts:\n- layout: 'us'\n  variant: ''\n  brief: 'en'\n  description: 'English (US)'\n- layout: 'us'\n  variant: 'dvorak'\n  brief: 'en'\n  description: 'English (Dvorak)'\n\noptions:\n- name: 'korean:ralt_hangul'\n  description: 'Right Alt as Hangul'\n";
        let l = from_xkbcli(text);
        assert_eq!(l.len(), 2);
        assert_eq!(
            (
                l[1].name.as_str(),
                l[1].variant.as_str(),
                l[1].description.as_str()
            ),
            ("us", "dvorak", "English (Dvorak)")
        );
    }
}
