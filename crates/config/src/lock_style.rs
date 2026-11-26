//! A lock screen style of one's own: a TOML file of the lock screen's elements, where each goes,
//! how big, in what colour and font. Data only: nothing in it runs, names another file or shows
//! more than the built-in styles can (never what a notification says). Anything it does not
//! know makes it broken as a whole, so a typo is told, not guessed at.

use std::path::Path;

use crate::file::Folder;

/// The styles drawn by the shell itself; any other name is a file in `FOLDER`.
pub const BUILT_IN: [&str; 5] = ["a", "b", "c", "d", "e"];
pub(crate) const MAX_ITEMS: usize = 64;
pub(crate) const MAX_TEXT: usize = 200;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Background {
    Black,
    Wallpaper,
    /// The wallpaper darkened.
    Dim,
    Color,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Font {
    Shell,
    Dots,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Panel {
    Field,
    Dots,
}

/// Where an item's `x` and `y` count from, and which way its text runs from there.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Anchor {
    /// -1 left, 0 middle, 1 right.
    pub h: i8,
    /// -1 top, 0 middle, 1 bottom.
    pub v: i8,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Kind {
    Clock,
    Date,
    /// As text ("80%") or a row of 24 dots.
    Battery {
        row: bool,
    },
    /// The day's 24 hours as dots.
    Today,
    Next {
        title: bool,
    },
    /// The count, or each app's dots and name.
    Notifications {
        apps: bool,
    },
    Text(String),
}

#[derive(Debug, Clone, PartialEq)]
pub struct Item {
    pub kind: Kind,
    pub anchor: Anchor,
    /// Shares of the shorter side, inward from the anchor.
    pub x: f64,
    pub y: f64,
    pub size: f64,
    pub width: f64,
    pub color: [u8; 4],
    pub font: Font,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Style {
    pub background: Background,
    pub color: [u8; 4],
    pub panel: Panel,
    pub accent: [u8; 4],
    pub items: Vec<Item>,
}

/// `$XDG_CONFIG_HOME/subline/lock/<name>.toml`.
pub const FOLDER: Folder = Folder::new("lock", &BUILT_IN);

/// Reads the style at `path`.
pub fn load(path: &Path) -> Result<Style, String> {
    parse(&FOLDER.read(path)?)
}

pub(crate) fn color(value: &toml::Value, key: &str) -> Result<[u8; 4], String> {
    let text = value
        .as_str()
        .ok_or_else(|| format!("{key}: a colour is \"#rrggbb\" or \"#rrggbbaa\""))?;
    let hex = text.trim().strip_prefix('#').unwrap_or(text.trim());
    let byte = |i: usize| {
        hex.get(i..i + 2)
            .and_then(|h| u8::from_str_radix(h, 16).ok())
    };
    match (hex.len(), hex.is_ascii()) {
        (6, true) => Some([byte(0), byte(2), byte(4), Some(255)]),
        (8, true) => Some([byte(0), byte(2), byte(4), byte(6)]),
        _ => None,
    }
    .and_then(|c| Some([c[0]?, c[1]?, c[2]?, c[3]?]))
    .ok_or_else(|| format!("{key}: {text:?} is not \"#rrggbb\" or \"#rrggbbaa\""))
}

fn word<'a>(value: &'a toml::Value, key: &str, words: &[&str]) -> Result<&'a str, String> {
    value
        .as_str()
        .filter(|w| words.contains(w))
        .ok_or_else(|| format!("{key}: one of {}", words.join(", ")))
}

fn share(value: &toml::Value, key: &str, min: f64, max: f64) -> Result<f64, String> {
    let v = value
        .as_float()
        .or_else(|| value.as_integer().map(|i| i as f64))
        .ok_or_else(|| format!("{key}: a number"))?;
    if !(min..=max).contains(&v) {
        return Err(format!("{key}: from {min} to {max}"));
    }
    Ok(v)
}

fn anchor(text: &str) -> Option<Anchor> {
    let (v, h) = match text {
        "top-left" => (-1, -1),
        "top" => (-1, 0),
        "top-right" => (-1, 1),
        "left" => (0, -1),
        "center" => (0, 0),
        "right" => (0, 1),
        "bottom-left" => (1, -1),
        "bottom" => (1, 0),
        "bottom-right" => (1, 1),
        _ => return None,
    };
    Some(Anchor { h, v })
}

const ANCHORS: [&str; 9] = [
    "top-left",
    "top",
    "top-right",
    "left",
    "center",
    "right",
    "bottom-left",
    "bottom",
    "bottom-right",
];

pub fn parse(text: &str) -> Result<Style, String> {
    let table: toml::Table = text
        .parse()
        .map_err(|e: toml::de::Error| format!("TOML: {}", e.message()))?;
    let mut style = Style {
        background: Background::Black,
        color: [0, 0, 0, 255],
        panel: Panel::Field,
        accent: [0x35, 0x84, 0xe4, 255],
        items: Vec::new(),
    };
    let mut font = Font::Shell;
    let mut items = None;
    for (key, value) in &table {
        match key.as_str() {
            "version" => {
                if value.as_integer() != Some(1) {
                    return Err("version: 1".into());
                }
            }
            "background" => {
                style.background = match word(value, key, &["black", "wallpaper", "dim", "color"])?
                {
                    "wallpaper" => Background::Wallpaper,
                    "dim" => Background::Dim,
                    "color" => Background::Color,
                    _ => Background::Black,
                }
            }
            "color" => style.color = color(value, key)?,
            "font" => {
                font = if word(value, key, &["shell", "dots"])? == "dots" {
                    Font::Dots
                } else {
                    Font::Shell
                }
            }
            "panel" => {
                style.panel = if word(value, key, &["field", "dots"])? == "dots" {
                    Panel::Dots
                } else {
                    Panel::Field
                }
            }
            "accent" => style.accent = color(value, key)?,
            "item" => items = Some(value.as_array().ok_or("item: written [[item]]")?),
            other => return Err(format!("{other}: not a key of a lock style")),
        }
    }
    let items = items.filter(|i| !i.is_empty()).ok_or("no [[item]]")?;
    if items.len() > MAX_ITEMS {
        return Err(format!("more than {MAX_ITEMS} items"));
    }
    for (n, item) in items.iter().enumerate() {
        style
            .items
            .push(parse_item(item, font).map_err(|e| format!("item {}: {e}", n + 1))?);
    }
    Ok(style)
}

fn parse_item(value: &toml::Value, font: Font) -> Result<Item, String> {
    let table = value.as_table().ok_or("a table")?;
    let kind = table.get("kind").ok_or("kind: missing")?;
    let kind = word(
        kind,
        "kind",
        &[
            "clock",
            "date",
            "battery",
            "today",
            "next",
            "notifications",
            "text",
        ],
    )?;
    let mut item = Item {
        kind: Kind::Clock,
        anchor: Anchor { h: -1, v: -1 },
        x: 0.0,
        y: 0.0,
        size: 0.03,
        width: 0.86,
        color: [242, 242, 242, 255],
        font,
    };
    let (mut form, mut title, mut text) = (None, None, None);
    for (key, value) in table {
        match key.as_str() {
            "kind" => {}
            "anchor" => item.anchor = anchor(word(value, key, &ANCHORS)?).expect("an anchor"),
            "x" => item.x = share(value, key, -1.0, 1.0)?,
            "y" => item.y = share(value, key, -1.0, 2.0)?,
            "size" => item.size = share(value, key, 0.005, 0.5)?,
            "width" => item.width = share(value, key, 0.05, 2.0)?,
            "color" => item.color = color(value, key)?,
            "font" => {
                item.font = if word(value, key, &["shell", "dots"])? == "dots" {
                    Font::Dots
                } else {
                    Font::Shell
                }
            }
            "form" if matches!(kind, "battery" | "notifications") => form = Some(value),
            "title" if kind == "next" => {
                title = Some(value.as_bool().ok_or("title: true or false")?)
            }
            "text" if kind == "text" => {
                let t = value.as_str().ok_or("text: a string")?;
                if t.chars().count() > MAX_TEXT {
                    return Err(format!("text: {MAX_TEXT} characters at most"));
                }
                if t.chars().any(char::is_control) {
                    return Err("text: one line".into());
                }
                text = Some(t.to_owned());
            }
            other => return Err(format!("{other}: not a key of a {kind} item")),
        }
    }
    item.kind = match kind {
        "clock" => Kind::Clock,
        "date" => Kind::Date,
        "battery" => Kind::Battery {
            row: form
                .map(|f| word(f, "form", &["text", "row"]))
                .transpose()?
                == Some("row"),
        },
        "today" => Kind::Today,
        "next" => Kind::Next {
            title: title.unwrap_or(false),
        },
        "notifications" => Kind::Notifications {
            apps: form
                .map(|f| word(f, "form", &["count", "apps"]))
                .transpose()?
                == Some("apps"),
        },
        _ => Kind::Text(text.ok_or("text: missing")?),
    };
    Ok(item)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_style_reads_with_its_defaults() {
        let s = parse("version = 1\nbackground = \"dim\"\nfont = \"dots\"\n[[item]]\nkind = \"clock\"\nanchor = \"bottom-left\"\nx = 0.07\ny = 0.3\nsize = 0.14\ncolor = \"#c9ccd2\"\n[[item]]\nkind = \"battery\"\nform = \"row\"\nfont = \"shell\"\n[[item]]\nkind = \"text\"\ntext = \"hi\"\ncolor = \"#11223344\"\n").unwrap();
        assert_eq!(s.background, Background::Dim);
        assert_eq!(
            s.items[0],
            Item {
                kind: Kind::Clock,
                anchor: Anchor { h: -1, v: 1 },
                x: 0.07,
                y: 0.3,
                size: 0.14,
                width: 0.86,
                color: [0xc9, 0xcc, 0xd2, 255],
                font: Font::Dots
            }
        );
        assert_eq!(
            (s.items[1].kind.clone(), s.items[1].font),
            (Kind::Battery { row: true }, Font::Shell)
        );
        assert_eq!(
            (s.items[2].kind.clone(), s.items[2].color),
            (Kind::Text("hi".into()), [0x11, 0x22, 0x33, 0x44])
        );
    }

    #[test]
    fn anything_unknown_breaks_it() {
        for (text, why) in [
            ("[[item]\n", "TOML"),
            ("version = 1\n", "no [[item]]"),
            ("version = 2\n[[item]]\nkind = \"clock\"\n", "version"),
            (
                "command = \"rm -rf ~\"\n[[item]]\nkind = \"clock\"\n",
                "command",
            ),
            ("[[item]]\nkind = \"picture\"\n", "kind"),
            (
                "[[item]]\nkind = \"clock\"\npath = \"/etc/passwd\"\n",
                "path",
            ),
            ("[[item]]\nkind = \"clock\"\ntext = \"x\"\n", "text"),
            (
                "[[item]]\nkind = \"notifications\"\nform = \"summary\"\n",
                "form",
            ),
            ("[[item]]\nkind = \"clock\"\ncolor = \"red\"\n", "color"),
            ("[[item]]\nkind = \"clock\"\nsize = 3\n", "size"),
            ("[[item]]\nkind = \"text\"\n", "text"),
            ("[[item]]\nkind = \"text\"\ntext = \"a\\nb\"\n", "one line"),
        ] {
            let err = parse(text).unwrap_err();
            assert!(err.contains(why), "{text:?}: {err}");
        }
        let many = "[[item]]\nkind = \"clock\"\n".repeat(MAX_ITEMS + 1);
        assert!(parse(&many).is_err());
    }

    #[test]
    fn a_name_never_leaves_the_directory() {
        for name in ["../x", "a/b", "", ".hidden", "x.toml", "~"] {
            assert!(FOLDER.path(name).is_none(), "{name}");
        }
        assert!(FOLDER.path("e").is_none(), "built in");
        assert!(
            FOLDER
                .path("my-style_2")
                .unwrap()
                .ends_with("lock/my-style_2.toml")
        );
    }

    #[test]
    fn the_shipped_examples_read() {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tools/lock-styles");
        let names = FOLDER.found_in(&dir);
        assert_eq!(names, ["minimal", "thumb-dots"]);
        for name in names {
            load(&dir.join(format!("{name}.toml"))).unwrap_or_else(|e| panic!("{name}: {e}"));
        }
    }
}
