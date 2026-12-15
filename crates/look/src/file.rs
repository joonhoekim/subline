//! Look files: the built-in ones, complete, and one's own, which start from a built-in look
//! (`base`) and set colours, parts and what `follow` means. Data only: nothing in one runs or
//! names another file, and anything it does not know makes it broken as a whole, so a typo is
//! told, not guessed at.

use crate::{
    BUILT_IN, COLORS, Card, Corners, Font, Glass, Look, Material, Meter, Numbers, Palette, Parts,
    ROLES, Role, System, Toggle, Tone, built_in, roles, straight,
};

/// What a look file sets by one of a few words, as the file, the settings app and the parser
/// all have it.
pub struct Choice {
    /// Its table and name: `parts.meter`.
    pub key: &'static str,
    pub words: &'static [&'static str],
    /// Its words are numbers, written without quotes.
    pub bare: bool,
    get: fn(&Look) -> &'static str,
    set: fn(&mut Look, &str),
}

impl Choice {
    pub fn now(&self, look: &Look) -> &'static str {
        (self.get)(look)
    }

    fn read(&self, look: &mut Look, value: &toml::Value) -> Result<(), String> {
        let (key, words) = (self.key, self.words);
        let given = match self.bare {
            true => value.as_integer().map(|n| n.to_string()),
            false => value.as_str().map(str::to_owned),
        };
        let given = given.ok_or_else(|| format!("{key}: one of {}", words.join(", ")))?;
        if !words.contains(&given.as_str()) {
            return Err(format!(
                "{key}: {given:?} is not one of {}",
                words.join(", ")
            ));
        }
        (self.set)(look, &given);
        Ok(())
    }
}

macro_rules! choice {
    ($key:literal $enum:ident $($field:ident).+) => {
        Choice {
            key: $key,
            words: $enum::WORDS,
            bare: false,
            get: |look| look.$($field).+.word(),
            set: |look, word| {
                if let Some(v) = $enum::of(word) {
                    look.$($field).+ = v;
                }
            },
        }
    };
}

/// Every choice, in the order a file is written in.
pub const CHOICES: &[Choice] = &[
    choice!("parts.numbers" Numbers parts.numbers),
    choice!("parts.meter" Meter parts.meter),
    choice!("parts.toggle" Toggle parts.toggle),
    choice!("parts.card" Card parts.card),
    Choice {
        key: "parts.edge",
        words: &["1", "2"],
        bare: true,
        get: |look| if look.parts.edge == 2 { "2" } else { "1" },
        set: |look, word| look.parts.edge = if word == "2" { 2 } else { 1 },
    },
    choice!("parts.corners" Corners parts.corners),
    choice!("parts.font" Font parts.font),
    choice!("follow.system" System system),
    choice!("follow.apps" Tone apps),
    Choice {
        key: "glass.material",
        words: &[NO_GLASS, Material::Frosted.word(), Material::Liquid.word()],
        bare: false,
        get: |look| look.glass.map_or(NO_GLASS, |g| g.material.word()),
        set: |look, word| match Material::of(word) {
            Some(material) => look.glass.get_or_insert(PLAIN_GLASS).material = material,
            None => look.glass = None,
        },
    },
];

/// The `glass.material` of a look that is not glass, whatever else its `[glass]` says.
const NO_GLASS: &str = "none";

/// What `[glass]` starts from over a look that has none.
const PLAIN_GLASS: Glass = Glass {
    material: Material::Frosted,
    blur: 12.0,
    refraction: 18.0,
    rim: 0.3,
    opacity: 0.45,
    fallback: "veil",
};

fn names_in(table: &str) -> Vec<&'static str> {
    CHOICES
        .iter()
        .filter_map(|c| c.key.strip_prefix(table)?.strip_prefix('.'))
        .collect()
}

fn table(text: &str) -> Result<toml::Table, String> {
    text.parse().map_err(|e: toml::de::Error| {
        let line = e
            .span()
            .and_then(|s| text.get(..s.start))
            .map(|before| before.matches('\n').count() + 1);
        match line {
            Some(line) => format!("line {line}: {}", e.message()),
            None => e.message().to_owned(),
        }
    })
}

/// One's own look file. A shared colour it changes reaches the surfaces whose own colour its base
/// gave instead of following that one; those the file gives itself stay.
pub fn parse(text: &str) -> Result<Look, String> {
    let table = table(text)?;
    let base = match table.get("base") {
        None => crate::default(),
        Some(v) => v
            .as_str()
            .and_then(built_in)
            .ok_or_else(|| format!("base: one of {}", BUILT_IN.join(", ")))?,
    };
    let (mut look, given) = apply(&table, base)?;
    if let Some(glass) = look.glass
        && built_in(glass.fallback).is_none_or(|l| l.glass.is_some())
    {
        return Err(format!(
            "glass.fallback: one of {}",
            fallbacks().collect::<Vec<_>>().join(", ")
        ));
    }
    look.derive_over(&base, given.roles);
    Ok(look)
}

/// The built-in looks that can stand in for a glass one where there is no GPU.
fn fallbacks() -> impl Iterator<Item = &'static str> {
    BUILT_IN
        .into_iter()
        .filter(|n| built_in(n).is_some_and(|l| l.glass.is_none()))
}

/// What the look file calls itself, if it does.
pub fn name(text: &str) -> Option<String> {
    let table: toml::Table = text.parse().ok()?;
    let name = table.get("name")?.as_str()?.trim();
    (!name.is_empty()).then(|| name.to_owned())
}

/// A built-in look's file: every colour, part and `follow` given, no `base`.
pub(crate) fn parse_built_in(name: &'static str, text: &str) -> Result<Look, String> {
    let table = table(text)?;
    if table.contains_key("base") {
        return Err("base: a built-in look starts from nothing".into());
    }
    let blank = Look {
        palette: Palette::BLANK,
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
        .chain(names_in("parts").iter().map(|p| format!("parts.{p}")))
        .chain(["follow.system".to_owned()])
        .find(|k| !given.keys.contains(k))
    {
        return Err(format!("{missing}: a built-in look gives everything"));
    }
    Ok(look)
}

/// What a file gave: its keys, and the surfaces' colours among them as `Look::given` has them.
#[derive(Default)]
struct Given {
    keys: Vec<String>,
    roles: u128,
}

/// `table` set onto `look`, and what it gave.
fn apply(table: &toml::Table, mut look: Look) -> Result<(Look, Given), String> {
    let mut given = Given::default();
    for (key, value) in table {
        match key.as_str() {
            "base" => {}
            "name" => {
                value.as_str().ok_or("name: text")?;
            }
            "colors" => {
                for (name, value) in value.as_table().ok_or("colors: a table")? {
                    if let Some(section) = value.as_table() {
                        for (role, value) in section {
                            let key = format!("colors.{name}.{role}");
                            let r = Role::by_name(name, role)
                                .ok_or_else(|| format!("{key}: not a colour of a surface"))?;
                            look.roles[r as usize] = crate::premultiply(color(value, &key)?);
                            given.roles |= 1 << r as usize;
                        }
                        continue;
                    }
                    let key = format!("colors.{name}");
                    let color = color(value, &key)?;
                    *look.palette.slot(name).ok_or_else(|| {
                        format!("{key}: not a colour's name ({})", COLORS.join(", "))
                    })? = color;
                    given.keys.push(key);
                }
            }
            section @ ("parts" | "follow") => {
                for (name, value) in value
                    .as_table()
                    .ok_or_else(|| format!("{section}: a table"))?
                {
                    let key = format!("{section}.{name}");
                    CHOICES
                        .iter()
                        .find(|c| c.key == key)
                        .ok_or_else(|| {
                            format!("{key}: not known ({})", names_in(section).join(", "))
                        })?
                        .read(&mut look, value)?;
                    given.keys.push(key);
                }
            }
            "glass" => glass(
                &mut look,
                value.as_table().ok_or("glass: a table")?,
                &mut given,
            )?,
            other => {
                return Err(format!(
                    "{other}: not known (name, base, colors, parts, follow, glass)"
                ));
            }
        }
    }
    look.given |= given.roles;
    Ok((look, given))
}

fn glass(look: &mut Look, table: &toml::Table, given: &mut Given) -> Result<(), String> {
    let mut glass = look.glass.unwrap_or(PLAIN_GLASS);
    let mut material = None;
    for (name, value) in table {
        let key = format!("glass.{name}");
        match name.as_str() {
            "material" => material = Some(value),
            "fallback" => {
                glass.fallback = value
                    .as_str()
                    .and_then(|v| BUILT_IN.into_iter().find(|n| *n == v))
                    .ok_or_else(|| format!("{key}: a built-in look that is not glass"))?;
            }
            _ => {
                let (Some(&(_, max, _)), Some(number)) = (
                    Glass::NUMBERS.iter().find(|(n, ..)| *n == name),
                    glass.number(name),
                ) else {
                    return Err(format!(
                        "{key}: not known (material, {}, fallback)",
                        Glass::NUMBERS.map(|(n, ..)| n).join(", ")
                    ));
                };
                *number = value
                    .as_float()
                    .or(value.as_integer().map(|i| i as f64))
                    .filter(|v| (0.0..=max as f64).contains(v))
                    .ok_or_else(|| format!("{key}: a number from 0 to {max}"))?
                    as f32;
            }
        }
        given.keys.push(key);
    }
    look.glass = Some(glass);
    if let Some(value) = material {
        CHOICES
            .iter()
            .find(|c| c.key == "glass.material")
            .expect("in the table")
            .read(look, value)?;
    }
    Ok(())
}

/// A look file of one's own called `name` that draws `look`, a built-in one perhaps tuned:
/// every shared colour, choice and number given, each with what `about` says of its key, and
/// the surfaces' colours (`about("surfaces")`) commented out, as they follow the shared ones
/// until given.
pub fn to_text(look: &Look, name: &str, about: &dyn Fn(&str) -> String) -> String {
    let mut out = format!(
        "name = {}\nbase = \"{}\"\n\n[colors]\n",
        toml::Value::from(name),
        look.base
    );
    let mut palette = look.palette;
    for name in COLORS {
        let color = palette.slot(name).expect("a colour's name");
        out.push_str(&format!(
            "{name} = \"{}\"  # {}\n",
            hex(*color),
            about(&format!("colors.{name}"))
        ));
    }
    let mut glass = look.glass.unwrap_or(PLAIN_GLASS);
    let mut section = "";
    for choice in CHOICES {
        let (table, name) = choice.key.split_once('.').expect("table.name");
        if table != section {
            section = table;
            out.push_str(&format!("\n[{table}]\n"));
        }
        let quote = if choice.bare { "" } else { "\"" };
        out.push_str(&format!(
            "{name} = {quote}{}{quote}  # {}: {}\n",
            choice.now(look),
            about(choice.key),
            choice.words.join(", ")
        ));
    }
    // [glass] is the last table of the choices.
    for (name, max, _) in Glass::NUMBERS {
        let value = *glass.number(name).expect("glass has its numbers");
        out.push_str(&format!(
            "{name} = {}  # {}: 0 - {max}\n",
            rounded(value),
            about(&format!("glass.{name}"))
        ));
    }
    out.push_str(&format!(
        "fallback = \"{}\"  # {}: {}\n",
        glass.fallback,
        about("glass.fallback"),
        fallbacks().collect::<Vec<_>>().join(", ")
    ));
    out.push_str(&format!("\n# {}\n", about("surfaces")));
    let mut section = "";
    for (&(surface, name), color) in ROLES.iter().zip(look.roles) {
        if surface != section {
            section = surface;
            out.push_str(&format!("#\n# [colors.{surface}]\n"));
        }
        out.push_str(&format!("# {name} = \"{}\"\n", hex(straight(color))));
    }
    out
}

/// A colour as a look file has it.
pub fn hex([r, g, b, a]: [u8; 4]) -> String {
    match a {
        255 => format!("#{r:02x}{g:02x}{b:02x}"),
        a => format!("#{r:02x}{g:02x}{b:02x}{a:02x}"),
    }
}

/// A number as a file has it, without what an `f32` adds to it.
fn rounded(v: f32) -> f64 {
    (f64::from(v) * 1000.0).round() / 1000.0
}

/// `text`, a look file, with `look`'s tunes written into it as they are there: the look `look` is
/// once `text` is `look`'s untuned file.
pub fn with_tunes(text: &str, look: &Look) -> Result<String, String> {
    let tunes = look.tunes();
    if tunes.is_empty() {
        return Ok(text.to_owned());
    }
    let mut table = table(text)?;
    let glass = table
        .entry("glass")
        .or_insert_with(|| toml::Table::new().into())
        .as_table_mut()
        .ok_or("glass: a table")?;
    for tune in tunes {
        glass.insert(
            tune.name.to_owned(),
            toml::Value::Float(rounded(tune.value)),
        );
    }
    Ok(table.to_string())
}

/// One of `words`, said by `value`.
pub(crate) fn word<T>(
    value: &toml::Value,
    key: &str,
    words: &[&str],
    of: fn(&str) -> Option<T>,
) -> Result<T, String> {
    let text = value
        .as_str()
        .ok_or_else(|| format!("{key}: one of {}", words.join(", ")))?;
    of(text).ok_or_else(|| format!("{key}: {text:?} is not one of {}", words.join(", ")))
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
