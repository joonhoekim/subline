//! Keyboard skins: a look file's keyboard alone, to lay over whatever look is drawn. A skin gives
//! some of `[colors.keyboard]`'s colours (the rest are the look's) and how the keys are drawn
//! (`[keyboard]`). It changes only the drawing: where a key is touched stays. Read as strictly as
//! a look file.

use crate::{
    Role,
    file::{color, word},
};

/// How a key's body is drawn.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KeyStyle {
    /// Filled, with an edge beneath: as the keyboard is drawn without a skin.
    Fill,
    /// A line around it, nothing in it.
    Outline,
    /// Filled, without the edge beneath.
    Flat,
}

/// How the keys are drawn: what a skin's `[keyboard]` gives, each `None` as the keyboard has it.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Keys {
    pub style: Option<KeyStyle>,
    /// The corner radius, as a share of the row's height.
    pub radius: Option<f64>,
    /// The space between two keys' bodies, as a share of the row's height; the keys are touched
    /// where they are whatever it is.
    pub gap: Option<f64>,
    /// The outline's width in pixels, for `KeyStyle::Outline`.
    pub outline: Option<u8>,
    /// The labels' size, times as they are; never past what fits the key.
    pub text_scale: Option<f64>,
    /// The language's name on the space bar.
    pub space_label: Option<bool>,
}

/// When a keyboard shader's time runs.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Animate {
    /// While the keyboard moves and for a moment after a touch: a still keyboard draws nothing.
    #[default]
    Touch,
    /// All the while the keyboard is up, at the cost of a frame every refresh.
    Always,
}

/// A skin's shaders, by the names of their files beside it.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Shaders {
    /// Paints the panel behind the keys: a pixel shader, no texture.
    pub background: Option<String>,
    /// Draws the keys' and labels' pictures (`tex`).
    pub keys: Option<String>,
    pub animate: Animate,
    /// `#define` knobs set, by file: as the screen shaders' `[shaders.values]`.
    pub values: Vec<(String, Vec<(String, f64)>)>,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct Skin {
    pub name: String,
    /// The keyboard's colours it gives, straight (not premultiplied).
    pub colors: Vec<(Role, [u8; 4])>,
    pub keys: Keys,
    pub shaders: Shaders,
}

impl Skin {
    /// `role`'s colour in the skin, premultiplied as the look keeps its own, if it gives one.
    pub fn color(&self, role: Role) -> Option<[u8; 4]> {
        self.colors
            .iter()
            .find(|(r, _)| *r == role)
            .map(|(_, c)| crate::premultiply(*c))
    }
}

/// The keyboard's roles a skin can give, by name: the panel and keys first, as one goes over a
/// keyboard, then their states.
pub fn roles() -> impl Iterator<Item = (Role, &'static str)> {
    const ORDER: [&str; 18] = [
        "panel",
        "key",
        "key_text",
        "special",
        "special_text",
        "enter",
        "enter_text",
        "edge",
        "hint",
        "language_dim",
        "pressed",
        "latched",
        "locked",
        "lock_mark",
        "preview",
        "preview_picked",
        "preview_text",
        "shadow",
    ];
    ORDER.into_iter().map(|name| {
        (
            Role::by_name("keyboard", name).expect("a keyboard role"),
            name,
        )
    })
}

/// A skin as its file is written: what `parse` reads back as it.
pub fn to_text(skin: &Skin) -> String {
    let hex = |c: [u8; 4]| match c[3] {
        255 => format!("\"#{:02x}{:02x}{:02x}\"", c[0], c[1], c[2]),
        a => format!("\"#{:02x}{:02x}{:02x}{a:02x}\"", c[0], c[1], c[2]),
    };
    let mut out = format!("version = 1\nname = {:?}\n", skin.name);
    if !skin.colors.is_empty() {
        out.push_str("\n[colors.keyboard]\n");
        for (role, name) in roles() {
            if let Some((_, c)) = skin.colors.iter().find(|(r, _)| *r == role) {
                out.push_str(&format!("{name} = {}\n", hex(*c)));
            }
        }
    }
    let k = &skin.keys;
    let mut keys = Vec::new();
    if let Some(style) = k.style {
        keys.push(format!(
            "style = \"{}\"",
            match style {
                KeyStyle::Fill => "fill",
                KeyStyle::Outline => "outline",
                KeyStyle::Flat => "flat",
            }
        ));
    }
    for (name, value) in [
        ("radius", k.radius),
        ("gap", k.gap),
        ("text_scale", k.text_scale),
    ] {
        if let Some(v) = value {
            keys.push(format!("{name} = {}", (v * 100.0).round() / 100.0));
        }
    }
    if let Some(w) = k.outline {
        keys.push(format!("outline = {w}"));
    }
    if let Some(on) = k.space_label {
        keys.push(format!("space_label = {on}"));
    }
    if !keys.is_empty() {
        out.push_str("\n[keyboard]\n");
        for line in keys {
            out.push_str(&line);
            out.push('\n');
        }
    }
    let s = &skin.shaders;
    if s.background.is_some() || s.keys.is_some() {
        out.push_str("\n[keyboard.shader]\n");
        for (name, file) in [("background", &s.background), ("keys", &s.keys)] {
            if let Some(file) = file {
                out.push_str(&format!("{name} = {file:?}\n"));
            }
        }
        if s.animate == Animate::Always {
            out.push_str("animate = \"always\"\n");
        }
        for (file, knobs) in &s.values {
            out.push_str(&format!("\n[keyboard.shader.values.{file:?}]\n"));
            for (k, v) in knobs {
                out.push_str(&format!("{k} = {v:?}\n"));
            }
        }
    }
    out
}

/// A shader's file name: beside the skin, no way out of its folder.
fn shader_file(value: &toml::Value, key: &str) -> Result<String, String> {
    let name = value
        .as_str()
        .ok_or_else(|| format!("{key}: a file name in quotes"))?;
    let ok = name.len() <= 64
        && (name.ends_with(".glsl") || name.ends_with(".frag"))
        && !name.starts_with('.')
        && name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || "-_.".contains(c));
    ok.then(|| name.to_owned()).ok_or_else(|| {
        format!("{key}: {name:?} is not a .glsl or .frag file's name beside the skin")
    })
}

fn shaders(table: &toml::Table) -> Result<Shaders, String> {
    let mut out = Shaders::default();
    for (name, value) in table {
        let key = format!("keyboard.shader.{name}");
        match name.as_str() {
            "background" => out.background = Some(shader_file(value, &key)?),
            "keys" => out.keys = Some(shader_file(value, &key)?),
            "animate" => {
                out.animate = word(
                    value,
                    &key,
                    &[("touch", Animate::Touch), ("always", Animate::Always)],
                )?
            }
            "values" => {
                for (file, knobs) in value
                    .as_table()
                    .ok_or_else(|| format!("{key}: [{key}.\"<file>\"]"))?
                {
                    let knobs = knobs.as_table().ok_or_else(|| {
                        format!("{key}.{file}: a table of #define names and numbers")
                    })?;
                    let knobs = knobs
                        .iter()
                        .map(|(k, v)| {
                            Ok((
                                k.clone(),
                                v.as_float()
                                    .or_else(|| v.as_integer().map(|i| i as f64))
                                    .ok_or_else(|| format!("{key}.{file}.{k}: a number"))?,
                            ))
                        })
                        .collect::<Result<_, String>>()?;
                    out.values.push((file.clone(), knobs));
                }
            }
            other => {
                return Err(format!(
                    "keyboard.shader.{other}: not one of background, keys, animate, values"
                ));
            }
        }
    }
    Ok(out)
}

fn number(value: &toml::Value, key: &str, range: (f64, f64)) -> Result<f64, String> {
    let n = value
        .as_float()
        .or_else(|| value.as_integer().map(|i| i as f64))
        .ok_or_else(|| format!("{key}: a number"))?;
    (range.0..=range.1)
        .contains(&n)
        .then_some(n)
        .ok_or_else(|| format!("{key}: from {} to {}", range.0, range.1))
}

pub fn parse(text: &str) -> Result<Skin, String> {
    let table: toml::Table = text
        .parse()
        .map_err(|e: toml::de::Error| format!("TOML: {}", e.message()))?;
    let mut skin = Skin::default();
    for (key, value) in &table {
        match key.as_str() {
            "version" => {
                if value.as_integer() != Some(1) {
                    return Err("version: 1".into());
                }
            }
            "name" => skin.name = value.as_str().ok_or("name: text")?.to_owned(),
            "colors" => {
                for (screen, value) in value.as_table().ok_or("colors: a table")? {
                    if screen != "keyboard" {
                        return Err(format!(
                            "colors.{screen}: a skin colours only [colors.keyboard]"
                        ));
                    }
                    for (name, value) in value.as_table().ok_or("colors.keyboard: a table")? {
                        let key = format!("colors.keyboard.{name}");
                        let role = Role::by_name("keyboard", name)
                            .ok_or_else(|| format!("{key}: not a colour of the keyboard"))?;
                        skin.colors.push((role, color(value, &key)?));
                    }
                }
            }
            "keyboard" => {
                for (name, value) in value.as_table().ok_or("keyboard: a table")? {
                    let key = format!("keyboard.{name}");
                    let keys = &mut skin.keys;
                    match name.as_str() {
                        "style" => {
                            keys.style = Some(word(
                                value,
                                &key,
                                &[
                                    ("fill", KeyStyle::Fill),
                                    ("outline", KeyStyle::Outline),
                                    ("flat", KeyStyle::Flat),
                                ],
                            )?)
                        }
                        "radius" => keys.radius = Some(number(value, &key, (0.0, 0.5))?),
                        "gap" => keys.gap = Some(number(value, &key, (0.0, 0.25))?),
                        "outline" => {
                            keys.outline = Some(number(value, &key, (1.0, 4.0))?.round() as u8)
                        }
                        "text_scale" => keys.text_scale = Some(number(value, &key, (0.8, 1.3))?),
                        "space_label" => {
                            keys.space_label = Some(
                                value
                                    .as_bool()
                                    .ok_or_else(|| format!("{key}: true or false"))?,
                            )
                        }
                        "shader" => {
                            skin.shaders =
                                shaders(value.as_table().ok_or("keyboard.shader: a table")?)?
                        }
                        other => {
                            return Err(format!(
                                "keyboard.{other}: not one of style, radius, gap, outline, text_scale, space_label, [keyboard.shader]"
                            ));
                        }
                    }
                }
            }
            other => {
                return Err(format!(
                    "{other}: not a key of a keyboard skin; version, name, [colors.keyboard] or [keyboard]"
                ));
            }
        }
    }
    Ok(skin)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_skin_gives_some_colours_and_how_keys_are_drawn() {
        let skin = parse(
            r##"version = 1
name = "Mint"
[colors.keyboard]
key = "#2a3b36"
panel = "#101816e6"
[keyboard]
style = "outline"
radius = 0.3
space_label = false
"##,
        )
        .unwrap();
        assert_eq!(skin.color(Role::OskKey), Some([0x2a, 0x3b, 0x36, 255]));
        assert_eq!(
            skin.color(Role::OskPanel).map(|c| c[3]),
            Some(0xe6),
            "kept premultiplied"
        );
        assert_eq!(skin.color(Role::OskEnter), None, "the rest are the look's");
        assert_eq!(
            (skin.keys.style, skin.keys.radius, skin.keys.space_label),
            (Some(KeyStyle::Outline), Some(0.3), Some(false))
        );
        assert_eq!(skin.keys.gap, None);
    }

    #[test]
    fn a_skin_written_reads_back_the_same() {
        let skin = Skin {
            name: "Mine \"2\"".into(),
            colors: vec![
                (Role::OskEnter, [1, 2, 3, 255]),
                (Role::OskPanel, [16, 24, 22, 230]),
            ],
            keys: Keys {
                style: Some(KeyStyle::Flat),
                radius: Some(0.25),
                gap: None,
                outline: Some(2),
                text_scale: Some(1.1),
                space_label: Some(false),
            },
            shaders: Shaders::default(),
        };
        let back = parse(&to_text(&skin)).unwrap();
        assert_eq!(
            (back.name.as_str(), back.keys),
            (skin.name.as_str(), skin.keys)
        );
        assert_eq!(back.colors.len(), 2);
        assert_eq!(
            back.colors
                .iter()
                .find(|(r, _)| *r == Role::OskPanel)
                .map(|(_, c)| *c),
            Some([16, 24, 22, 230])
        );
        assert_eq!(
            roles().count(),
            crate::ROLES
                .iter()
                .filter(|(s, _)| *s == "keyboard")
                .count(),
            "every keyboard role once"
        );
        assert_eq!(parse(&to_text(&Skin::default())), Ok(Skin::default()));
    }

    #[test]
    fn a_skin_names_its_shaders_beside_it() {
        let skin = parse(
            r#"[keyboard.shader]
background = "aurora.glsl"
keys = "ripple.frag"
animate = "always"
[keyboard.shader.values."ripple.frag"]
SPEED = 1.4
"#,
        )
        .unwrap();
        let s = &skin.shaders;
        assert_eq!(
            (s.background.as_deref(), s.keys.as_deref(), s.animate),
            (Some("aurora.glsl"), Some("ripple.frag"), Animate::Always)
        );
        assert_eq!(
            s.values,
            [("ripple.frag".to_owned(), vec![("SPEED".to_owned(), 1.4)])]
        );
        assert_eq!(parse(&to_text(&skin)), Ok(skin), "and writes them back");
        assert!(
            parse("[keyboard.shader]\nkeys = \"../x.glsl\"\n")
                .unwrap_err()
                .contains("beside the skin")
        );
        assert!(
            parse("[keyboard.shader]\nsparkle = 1\n")
                .unwrap_err()
                .contains("sparkle")
        );
    }

    #[test]
    fn anything_unknown_breaks_it_with_where() {
        let broken = |text: &str| parse(text).unwrap_err();
        assert!(broken("[colors.top_bar]\nbg = \"#000000\"\n").contains("colors.top_bar"));
        assert!(broken("[colors.keyboard]\nkeyy = \"#000000\"\n").contains("keyy"));
        assert!(broken("[colors.keyboard]\nkey = \"green\"\n").contains("#rrggbb"));
        assert!(broken("[keyboard]\nstyle = \"bubbly\"\n").contains("bubbly"));
        assert!(broken("[keyboard]\nradius = 2\n").contains("radius"));
        assert!(broken("[keyboard]\nwobble = 1\n").contains("wobble"));
        assert!(broken("[parts]\ncard = \"dots\"\n").contains("parts"));
    }
}
