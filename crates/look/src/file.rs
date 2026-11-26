//! Look files: the built-in ones, complete, and one's own, which start from a built-in look
//! (`base`) and set colours, parts and what `follow` means. Data only: nothing in one runs or
//! names another file, and anything it does not know makes it broken as a whole, so a typo is
//! told, not guessed at.

use crate::{
    BUILT_IN, Card, Corners, Font, Glass, Look, Material, Meter, Numbers, Palette, Parts, Role,
    System, Toggle, Tone, built_in, roles,
};

const COLORS: [&str; 22] = [
    "text",
    "dim",
    "muted",
    "faint",
    "dim_cool",
    "faint_cool",
    "accent",
    "amber",
    "red",
    "panel",
    "osd",
    "card",
    "raised",
    "field",
    "track",
    "hole",
    "edge",
    "lit",
    "unlit",
    "ground",
    "icon",
    "scrim",
];
/// The built-in looks that are glass, which cannot stand in for one.
const GLASS: [&str; 1] = ["glass"];
const PARTS: [&str; 7] = [
    "numbers", "meter", "toggle", "card", "edge", "corners", "font",
];

/// One's own look file.
pub fn parse(text: &str) -> Result<Look, String> {
    let table: toml::Table = text
        .parse()
        .map_err(|e: toml::de::Error| e.message().to_owned())?;
    let look = match table.get("base") {
        None => crate::default(),
        Some(v) => v
            .as_str()
            .and_then(built_in)
            .ok_or_else(|| format!("base: one of {}", BUILT_IN.join(", ")))?,
    };
    let (mut look, _) = apply(&table, look)?;
    look.derive();
    Ok(look)
}

/// A built-in look's file: every colour, part and `follow` given, no `base`.
pub(crate) fn parse_built_in(name: &'static str, text: &str) -> Result<Look, String> {
    let table: toml::Table = text
        .parse()
        .map_err(|e: toml::de::Error| e.message().to_owned())?;
    if table.contains_key("base") {
        return Err("base: a built-in look starts from nothing".into());
    }
    let blank = Look {
        palette: Palette {
            white: [0; 4],
            dim: [0; 4],
            muted: [0; 4],
            faint: [0; 4],
            dim_cool: [0; 4],
            faint_cool: [0; 4],
            accent: [0; 4],
            amber: [0; 4],
            red: [0; 4],
            panel_bg: [0; 4],
            osd_bg: [0; 4],
            card_bg: [0; 4],
            raised: [0; 4],
            field_bg: [0; 4],
            track: [0; 4],
            hole: [0; 4],
            edge: [0; 4],
            lit: [0; 4],
            unlit: [0; 4],
            ground: [0; 4],
            icon: [0; 4],
            scrim: [0; 4],
        },
        parts: Parts {
            numbers: Numbers::Shell,
            meter: Meter::Bar,
            toggle: Toggle::Fill,
            card: Card::Fill,
            edge: 1,
            corners: Corners::Round,
            font: Font::Shell,
        },
        glass: None,
        base: name,
        system: System::List,
        apps: Tone::Dark,
        roles: [[0; 4]; roles::COUNT],
        given: 0,
    };
    let (mut look, given) = apply(&table, blank)?;
    look.derive();
    if let Some(missing) = COLORS
        .iter()
        .map(|c| format!("colors.{c}"))
        .chain(PARTS.iter().map(|p| format!("parts.{p}")))
        .chain(["follow.system".to_owned()])
        .find(|k| !given.contains(k))
    {
        return Err(format!("{missing}: a built-in look gives everything"));
    }
    Ok(look)
}

/// `table` set onto `look`, and every key it gave.
fn apply(table: &toml::Table, mut look: Look) -> Result<(Look, Vec<String>), String> {
    let mut given = Vec::new();
    for (key, value) in table {
        match key.as_str() {
            "base" => {}
            "colors" => {
                for (name, value) in value.as_table().ok_or("colors: a table")? {
                    if let Some(section) = value.as_table() {
                        for (role, value) in section {
                            let key = format!("colors.{name}.{role}");
                            let r = Role::by_name(name, role)
                                .ok_or_else(|| format!("{key}: not a colour of a surface"))?;
                            look.roles[r as usize] = crate::premultiply(color(value, &key)?);
                            look.given |= 1 << r as usize;
                        }
                        continue;
                    }
                    let key = format!("colors.{name}");
                    let color = color(value, &key)?;
                    *look.palette.slot(name).ok_or_else(|| {
                        format!("{key}: not a colour's name ({})", COLORS.join(", "))
                    })? = color;
                    given.push(key);
                }
            }
            "parts" => {
                for (name, value) in value.as_table().ok_or("parts: a table")? {
                    part(&mut look.parts, name, value)?;
                    given.push(format!("parts.{name}"));
                }
            }
            "follow" => {
                for (name, value) in value.as_table().ok_or("follow: a table")? {
                    match name.as_str() {
                        "system" => {
                            look.system = word(
                                value,
                                "follow.system",
                                &[
                                    ("list", System::List),
                                    ("cards", System::Cards),
                                    ("graphs", System::Graphs),
                                    ("dots", System::Dots),
                                ],
                            )?
                        }
                        "apps" => {
                            look.apps = word(
                                value,
                                "follow.apps",
                                &[("dark", Tone::Dark), ("light", Tone::Light)],
                            )?
                        }
                        _ => return Err(format!("follow.{name}: not known (system, apps)")),
                    }
                    given.push(format!("follow.{name}"));
                }
            }
            "glass" => {
                let mut glass = look.glass.unwrap_or(Glass {
                    material: Material::Frosted,
                    blur: 12.0,
                    refraction: 0.0,
                    rim: 0.3,
                    opacity: 0.45,
                    fallback: "veil",
                });
                for (name, value) in value.as_table().ok_or("glass: a table")? {
                    glass_value(&mut glass, name, value)?;
                    given.push(format!("glass.{name}"));
                }
                look.glass = Some(glass);
            }
            other => {
                return Err(format!(
                    "{other}: not known (base, colors, parts, follow, glass)"
                ));
            }
        }
    }
    Ok((look, given))
}

/// `text`, a look file, with `look`'s tunes written into it as they are there: the look `look` is
/// once `text` is `look`'s untuned file.
pub fn with_tunes(text: &str, look: &Look) -> Result<String, String> {
    let tunes = look.tunes();
    if tunes.is_empty() {
        return Ok(text.to_owned());
    }
    let mut table: toml::Table = text
        .parse()
        .map_err(|e: toml::de::Error| e.message().to_owned())?;
    let glass = table
        .entry("glass")
        .or_insert_with(|| toml::Table::new().into())
        .as_table_mut()
        .ok_or("glass: a table")?;
    for tune in tunes {
        glass.insert(
            tune.name.to_owned(),
            toml::Value::Float((tune.value as f64 * 1000.0).round() / 1000.0),
        );
    }
    Ok(table.to_string())
}

fn part(parts: &mut Parts, name: &str, value: &toml::Value) -> Result<(), String> {
    let key = format!("parts.{name}");
    match name {
        "numbers" => {
            parts.numbers = word(
                value,
                &key,
                &[
                    ("shell", Numbers::Shell),
                    ("dots", Numbers::Dots),
                    ("segment", Numbers::Segment),
                ],
            )?
        }
        "meter" => parts.meter = word(value, &key, &[("bar", Meter::Bar), ("dots", Meter::Dots)])?,
        "toggle" => {
            parts.toggle = word(value, &key, &[("fill", Toggle::Fill), ("dot", Toggle::Dot)])?
        }
        "card" => {
            parts.card = word(
                value,
                &key,
                &[("fill", Card::Fill), ("outline", Card::Outline)],
            )?
        }
        "corners" => {
            parts.corners = word(
                value,
                &key,
                &[("round", Corners::Round), ("square", Corners::Square)],
            )?
        }
        "font" => parts.font = word(value, &key, &[("shell", Font::Shell), ("mono", Font::Mono)])?,
        "edge" => {
            parts.edge = value
                .as_integer()
                .filter(|w| matches!(w, 1 | 2))
                .ok_or("parts.edge: 1 or 2")? as i32
        }
        _ => return Err(format!("{key}: not a part ({})", PARTS.join(", "))),
    }
    Ok(())
}

fn glass_value(glass: &mut Glass, name: &str, value: &toml::Value) -> Result<(), String> {
    let key = format!("glass.{name}");
    let number = |most: f64| {
        value
            .as_float()
            .or(value.as_integer().map(|i| i as f64))
            .filter(|v| (0.0..=most).contains(v))
            .map(|v| v as f32)
            .ok_or(format!("{key}: a number from 0 to {most}"))
    };
    match name {
        "material" => {
            glass.material = word(
                value,
                &key,
                &[("frosted", Material::Frosted), ("liquid", Material::Liquid)],
            )?
        }
        "fallback" => {
            let names: Vec<&str> = BUILT_IN
                .iter()
                .copied()
                .filter(|n| !GLASS.contains(n))
                .collect();
            glass.fallback = value
                .as_str()
                .and_then(|v| names.iter().copied().find(|n| *n == v))
                .ok_or_else(|| format!("{key}: one of {}", names.join(", ")))?;
        }
        _ => match Glass::NUMBERS.iter().find(|(n, ..)| *n == name) {
            Some(&(_, max, _)) => {
                *glass.number(name).expect("glass has its numbers") = number(max as f64)?
            }
            None => {
                return Err(format!(
                    "{key}: not known (material, blur, refraction, rim, opacity, fallback)"
                ));
            }
        },
    }
    Ok(())
}

pub(crate) fn word<T: Copy>(
    value: &toml::Value,
    key: &str,
    choices: &[(&str, T)],
) -> Result<T, String> {
    let names = || {
        choices
            .iter()
            .map(|(w, _)| *w)
            .collect::<Vec<_>>()
            .join(", ")
    };
    let text = value
        .as_str()
        .ok_or_else(|| format!("{key}: one of {}", names()))?;
    choices
        .iter()
        .find(|(w, _)| *w == text)
        .map(|(_, v)| *v)
        .ok_or_else(|| format!("{key}: {text:?} is not one of {}", names()))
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
