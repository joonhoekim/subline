//! The keyboard layouts xkeyboard-config knows, for choosing one: its rules files (evdev.xml) where
//! libxkbcommon looks for layouts, else what `xkbcli list` prints.

use std::{
    ffi::{CStr, OsStr, c_char, c_int, c_uint, c_void},
    os::unix::ffi::OsStrExt,
    path::PathBuf,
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

/// A layout with the languages its rules file says it is for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Listed {
    pub layout: Layout,
    /// ISO 639-2: "kor". A variant that names none has its layout's.
    pub languages: Vec<String>,
}

/// Every layout and variant, sorted by description; empty where none can be found.
pub fn layouts() -> Vec<Layout> {
    let mut layouts: Vec<Layout> = listed().into_iter().map(|l| l.layout).collect();
    layouts.sort_by(|a, b| {
        a.description
            .to_lowercase()
            .cmp(&b.description.to_lowercase())
    });
    layouts.dedup();
    layouts
}

/// Every layout and variant in the files' order, the user's own first.
pub fn listed() -> Vec<Listed> {
    let mut listed: Vec<Listed> = Vec::new();
    for dir in include_dirs() {
        let Ok(xml) = std::fs::read_to_string(dir.join("rules/evdev.xml")) else {
            continue;
        };
        for new in from_rules(&xml) {
            let same = |l: &Listed| {
                (&l.layout.name, &l.layout.variant) == (&new.layout.name, &new.layout.variant)
            };
            if !listed.iter().any(same) {
                listed.push(new);
            }
        }
    }
    if listed.is_empty()
        && let Ok(out) = Command::new("xkbcli").arg("list").output()
    {
        listed = from_xkbcli(&String::from_utf8_lossy(&out.stdout));
    }
    listed
}

/// Whether there is such a layout and variant (empty: the layout itself) to make a keymap of. The
/// rules files leave some out, so this looks at the layouts themselves.
pub fn exists(layout: &str, variant: &str) -> bool {
    include_dirs().iter().any(|dir| {
        std::fs::read(dir.join("symbols").join(layout)).is_ok_and(|symbols| {
            variant.is_empty() || defines(&String::from_utf8_lossy(&symbols), variant)
        })
    })
}

/// Whether a symbols file has a section `xkb_symbols "variant"`.
fn defines(symbols: &str, variant: &str) -> bool {
    symbols
        .lines()
        .map(|line| line.split("//").next().unwrap_or(""))
        .flat_map(|line| line.split("xkb_symbols").skip(1))
        .filter_map(|after| after.trim_start().strip_prefix('"')?.split('"').next())
        .any(|name| name == variant)
}

/// Where layouts are, as libxkbcommon says; where it cannot be asked, `$XKB_CONFIG_ROOT` and the
/// data directories.
fn include_dirs() -> Vec<PathBuf> {
    let dirs = xkbcommon_dirs();
    if !dirs.is_empty() {
        return dirs;
    }
    std::env::var_os("XKB_CONFIG_ROOT")
        .map(PathBuf::from)
        .into_iter()
        .chain(
            crate::system_data_dirs()
                .into_iter()
                .map(|d| d.join("X11/xkb")),
        )
        .filter(|d| d.is_dir())
        .collect()
}

/// The include path of a new libxkbcommon context. Its last directory is fixed when the library is
/// built, and on NixOS neither a variable nor a data directory leads there. The library is opened
/// rather than linked: whoever draws with GTK or Smithay has it loaded.
fn xkbcommon_dirs() -> Vec<PathBuf> {
    type New = unsafe extern "C" fn(c_int) -> *mut c_void;
    type Count = unsafe extern "C" fn(*mut c_void) -> c_uint;
    type Get = unsafe extern "C" fn(*mut c_void, c_uint) -> *const c_char;
    type Unref = unsafe extern "C" fn(*mut c_void);

    // SAFETY: the types are those of xkbcommon.h, each symbol is checked before it is made a
    // function, and the library is never closed. A string lives as long as the context, and is
    // copied before that goes.
    unsafe {
        let library = libc::dlopen(c"libxkbcommon.so.0".as_ptr(), libc::RTLD_NOW);
        if library.is_null() {
            return Vec::new();
        }
        let symbol = |name: &CStr| {
            let at = libc::dlsym(library, name.as_ptr());
            (!at.is_null()).then_some(at)
        };
        let (Some(new), Some(count), Some(get), Some(unref)) = (
            symbol(c"xkb_context_new"),
            symbol(c"xkb_context_num_include_paths"),
            symbol(c"xkb_context_include_path_get"),
            symbol(c"xkb_context_unref"),
        ) else {
            return Vec::new();
        };
        let new = std::mem::transmute::<*mut c_void, New>(new);
        let count = std::mem::transmute::<*mut c_void, Count>(count);
        let get = std::mem::transmute::<*mut c_void, Get>(get);
        let unref = std::mem::transmute::<*mut c_void, Unref>(unref);

        let context = new(0);
        if context.is_null() {
            return Vec::new();
        }
        let dirs = (0..count(context))
            .map(|i| get(context, i))
            .filter(|dir| !dir.is_null())
            .map(|dir| PathBuf::from(OsStr::from_bytes(CStr::from_ptr(dir).to_bytes())))
            .collect();
        unref(context);
        dirs
    }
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
fn from_rules(xml: &str) -> Vec<Listed> {
    let Some(list) = inner(xml, "layoutList") else {
        return Vec::new();
    };
    let languages = |item| -> Vec<String> {
        blocks(inner(item, "languageList").unwrap_or(""), "iso639Id")
            .into_iter()
            .map(|id| id.trim().to_owned())
            .collect()
    };
    let mut out = Vec::new();
    for layout in blocks(list, "layout") {
        let item = inner(layout, "configItem").unwrap_or("");
        let (Some(name), Some(description)) = (inner(item, "name"), inner(item, "description"))
        else {
            continue;
        };
        let own = languages(item);
        out.push(Listed {
            layout: Layout {
                name: name.to_owned(),
                variant: String::new(),
                description: unescape(description),
            },
            languages: own.clone(),
        });
        for variant in blocks(inner(layout, "variantList").unwrap_or(""), "variant") {
            let item = inner(variant, "configItem").unwrap_or("");
            if let (Some(v), Some(d)) = (inner(item, "name"), inner(item, "description")) {
                let named = languages(item);
                out.push(Listed {
                    layout: Layout {
                        name: name.to_owned(),
                        variant: v.to_owned(),
                        description: unescape(d),
                    },
                    languages: if named.is_empty() { own.clone() } else { named },
                });
            }
        }
    }
    out
}

/// The layouts of `xkbcli list`'s YAML: `- layout: 'us'` then its `variant:` and
/// `description:` lines. It says nothing of languages.
fn from_xkbcli(text: &str) -> Vec<Listed> {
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
    out.into_iter()
        .filter(|l| !l.name.is_empty())
        .map(|layout| Listed {
            layout,
            languages: Vec::new(),
        })
        .collect()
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
        <languageList><iso639Id>eng</iso639Id></languageList>
      </configItem>
      <variantList>
        <variant><configItem popularity="exotic"><name>dvorak</name><description>English (Dvorak)</description></configItem></variant>
        <variant><configItem><name>rus</name><description>Russian (US)</description><languageList><iso639Id>rus</iso639Id></languageList></configItem></variant>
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
            .map(|l| &l.layout)
            .map(|l| (l.name.as_str(), l.variant.as_str(), l.description.as_str()))
            .collect();
        assert_eq!(
            names,
            [
                ("us", "", "English (US)"),
                ("us", "dvorak", "English (Dvorak)"),
                ("us", "rus", "Russian (US)"),
                ("kr", "", "Korean"),
                ("in", "", "Indian & more")
            ]
        );
        let languages: Vec<&[String]> = l.iter().map(|l| l.languages.as_slice()).collect();
        assert_eq!(
            languages[..4],
            [["eng"].as_slice(), &["eng"], &["rus"], &[]]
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
    fn a_variant_is_a_section_of_its_layout() {
        let symbols = "default partial alphanumeric_keys\nxkb_symbols \"basic\" {\n};\n// xkb_symbols \"gone\"\npartial xkb_symbols \"dvorak\" {";
        assert!(defines(symbols, "dvorak"));
        assert!(!defines(symbols, "gone"));
        assert!(!defines(symbols, "dvo"));
    }

    #[test]
    fn what_is_listed_exists() {
        let listed = listed();
        if listed.is_empty() || include_dirs().is_empty() {
            eprintln!("skipped: no layouts on this machine");
            return;
        }
        assert!(exists("us", "") && exists("us", "dvorak"));
        assert!(!exists("us", "dvorka") && !exists("nowhere", ""));
    }

    #[test]
    fn layouts_from_xkbcli() {
        let text = "models:\n- name: 'pc105'\n  description: 'Generic'\n\nlayouts:\n- layout: 'us'\n  variant: ''\n  brief: 'en'\n  description: 'English (US)'\n- layout: 'us'\n  variant: 'dvorak'\n  brief: 'en'\n  description: 'English (Dvorak)'\n\noptions:\n- name: 'korean:ralt_hangul'\n  description: 'Right Alt as Hangul'\n";
        let l = from_xkbcli(text);
        assert_eq!(l.len(), 2);
        assert_eq!(
            (
                l[1].layout.name.as_str(),
                l[1].layout.variant.as_str(),
                l[1].layout.description.as_str()
            ),
            ("us", "dvorak", "English (Dvorak)")
        );
    }
}
