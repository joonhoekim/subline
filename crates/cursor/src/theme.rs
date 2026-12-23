//! A cursor theme of subline's own form: a `theme.toml` with its pictures in it, as grids of
//! letters or SVG, or beside it. Read strictly: anything unknown or missing makes it broken as a whole, with the
//! place told, so that a typo is not guessed at.

use std::time::Duration;

use crate::{
    art::{self, Art, Canvas, Colours, Image, Layer, Paint, Palette},
    play::{Part, Timing},
    shape::{Icon, Shape, stand_ins},
};

/// Longer than this, a list of frames is a mistake.
const MAX_FRAMES: usize = 60;
const DEFAULT_FRAME_MS: i64 = 120;
/// A cursor's own size is this many units, unless the theme says.
const UNITS: f64 = 24.0;

/// A shape's frames in each part, and where it points.
#[derive(Debug, Clone, Default)]
struct Cut {
    hotspot: [f64; 2],
    frames: Vec<Vec<Layer>>,
    moving: Vec<Vec<Layer>>,
    rest: Vec<Vec<Layer>>,
    timing: Timing,
}

impl Cut {
    fn part(&self, part: Part) -> &[Vec<Layer>] {
        match part {
            Part::Frames => &self.frames,
            Part::Moving => &self.moving,
            Part::Rest => &self.rest,
        }
    }

    fn layers(&self) -> impl Iterator<Item = &Layer> {
        self.frames
            .iter()
            .chain(&self.moving)
            .chain(&self.rest)
            .flatten()
    }
}

#[derive(Debug, Clone)]
pub struct Theme {
    /// Shown in the settings app.
    pub title: String,
    units: f64,
    palette: Palette,
    art: Vec<(String, Art)>,
    shapes: Vec<(Icon, Cut)>,
}

/// Reads a theme from its text, each picture it names through `read` (once each) and the theme it
/// starts from through `base`.
pub fn parse(
    text: &str,
    mut read: impl FnMut(&str) -> Result<Vec<u8>, String>,
    base: impl FnOnce(&str) -> Option<Theme>,
) -> Result<Theme, String> {
    let table: toml::Table = text
        .parse()
        .map_err(|e: toml::de::Error| format!("TOML: {}", e.message()))?;
    let mut theme = match table.get("base") {
        None => Theme {
            title: String::new(),
            units: UNITS,
            palette: Palette::default(),
            art: Vec::new(),
            shapes: Vec::new(),
        },
        Some(name) => name
            .as_str()
            .and_then(base)
            .ok_or("base: the name of a built-in theme")?,
    };
    theme.title.clear();
    let mut wanted: Vec<String> = Vec::new();
    for (key, value) in &table {
        match key.as_str() {
            "base" => {}
            "version" => {
                if value.as_integer() != Some(1) {
                    return Err("version: 1".into());
                }
            }
            "name" => {
                theme.title = value
                    .as_str()
                    .filter(|t| !t.contains(char::is_control))
                    .ok_or("name: text on one line")?
                    .trim()
                    .to_owned();
            }
            "units" => {
                theme.units = number(value)
                    .filter(|u| (8.0..=art::MAX_SIDE as f64).contains(u))
                    .ok_or(format!("units: 8 to {}", art::MAX_SIDE))?;
            }
            "palette" => read_palette(value, &mut theme.palette)?,
            "art" => {
                for (name, text) in value.as_table().ok_or("art: written [art]")? {
                    if !is_name(name) {
                        return Err(format!("art.{name}: letters, digits, - and _"));
                    }
                    let text = text
                        .as_str()
                        .ok_or(format!("art.{name}: a grid or an SVG as text"))?;
                    let art = Art::written(text).map_err(|e| format!("art.{name}: {e}"))?;
                    theme.set_art(name, art);
                }
            }
            name => {
                let shape = Shape::named(name).ok_or_else(|| {
                    format!(
                        "{name}: not a cursor's CSS name, nor name, units, base, [palette] or [art]"
                    )
                })?;
                let cut = read_cut(name, value, Shape::is_busy(shape.icon))?;
                wanted.extend(cut.layers().map(|l| l.art.clone()));
                theme.shapes.retain(|(i, _)| *i != shape.icon);
                theme.shapes.push((shape.icon, cut));
            }
        }
    }
    for file in wanted.iter().filter(|name| name.contains('.')) {
        if theme.art(file).is_some() {
            continue;
        }
        let data = read(file)?;
        let art = if file.ends_with(".svg") {
            Art::svg(data)
        } else {
            Art::png(&data)
        };
        theme.set_art(file, art.map_err(|e| format!("{file}: {e}"))?);
    }
    theme.check()?;
    Ok(theme)
}

fn number(value: &toml::Value) -> Option<f64> {
    value
        .as_float()
        .or_else(|| value.as_integer().map(|n| n as f64))
        .filter(|n| n.is_finite())
}

fn is_name(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 64
        && name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
}

/// A picture's file name: beside the theme, no way out of its folder.
fn is_file(name: &str) -> bool {
    [".svg", ".png"]
        .iter()
        .any(|end| name.strip_suffix(end).is_some_and(is_name))
}

fn read_palette(value: &toml::Value, palette: &mut Palette) -> Result<(), String> {
    for (letter, colour) in value.as_table().ok_or("palette: written [palette]")? {
        let mut chars = letter.chars();
        let (Some(one), None) = (chars.next(), chars.next()) else {
            return Err(format!("palette.{letter}: one letter"));
        };
        if matches!(one, '.' | ' ') {
            return Err("palette: . and a space are clear".into());
        }
        let paint = colour.as_str().and_then(Paint::parse).ok_or(format!(
            "palette.{letter}: \"#rrggbb\", \"#rrggbbaa\", accent, text or ground"
        ))?;
        palette.set(one, paint);
    }
    Ok(())
}

fn read_cut(name: &str, value: &toml::Value, busy: bool) -> Result<Cut, String> {
    let table = value
        .as_table()
        .ok_or(format!("{name}: written [{name}]"))?;
    let mut cut = Cut::default();
    let mut ms = [None, None, None];
    for (key, value) in table {
        let at = format!("{name}.{key}");
        match key.as_str() {
            "hotspot" => {
                let spot: Option<Vec<f64>> = value
                    .as_array()
                    .and_then(|a| a.iter().map(number).collect());
                match spot.as_deref() {
                    Some(&[x, y]) if x >= 0.0 && y >= 0.0 => cut.hotspot = [x, y],
                    _ => return Err(format!("{at}: [x, y] in units from the corner")),
                }
            }
            "frames" => cut.frames = read_frames(value, &at)?,
            "moving" => cut.moving = read_frames(value, &at)?,
            "rest" => cut.rest = read_frames(value, &at)?,
            "frame_ms" => ms[0] = Some((value, at)),
            "moving_ms" => ms[1] = Some((value, at)),
            "rest_ms" => ms[2] = Some((value, at)),
            _ => {
                return Err(format!(
                    "{at}: not one of hotspot, frames, moving, rest, frame_ms, moving_ms, rest_ms"
                ));
            }
        }
    }
    if cut.frames.is_empty() {
        return Err(format!("{name}.frames: a shape needs one frame or more"));
    }
    let times = |given: &Option<(&toml::Value, String)>, frames: &[Vec<Layer>]| match given {
        None => Ok(vec![
            Duration::from_millis(DEFAULT_FRAME_MS as u64);
            frames.len()
        ]),
        Some((value, at)) => read_times(value, at, frames.len()),
    };
    cut.timing = Timing {
        frames: times(&ms[0], &cut.frames)?,
        moving: times(&ms[1], &cut.moving)?,
        rest: times(&ms[2], &cut.rest)?,
        busy,
    };
    Ok(cut)
}

/// One frame or a list of them, each a picture or several over one another:
/// `"arrow"`, `"arrow + sparkle@14,2"`.
fn read_frames(value: &toml::Value, at: &str) -> Result<Vec<Vec<Layer>>, String> {
    let frame = |value: &toml::Value| {
        let text = value.as_str().ok_or(format!("{at}: a picture's name"))?;
        text.split('+')
            .map(|layer| read_layer(layer.trim()).ok_or(format!(
                "{at}: {layer:?} is not in [art], an .svg or .png beside the theme, or one of them with @x,y"
            )))
            .collect::<Result<Vec<Layer>, String>>()
    };
    match value.as_array() {
        Some(list) if !list.is_empty() && list.len() <= MAX_FRAMES => {
            list.iter().map(frame).collect()
        }
        Some(_) => Err(format!("{at}: one to {MAX_FRAMES} frames")),
        None => Ok(vec![frame(value)?]),
    }
}

fn read_layer(text: &str) -> Option<Layer> {
    let (art, at) = match text.split_once('@') {
        None => (text, [0.0, 0.0]),
        Some((art, at)) => {
            let (x, y) = at.split_once(',')?;
            let units = |t: &str| {
                t.trim()
                    .parse::<f64>()
                    .ok()
                    .filter(|n| (0.0..=art::MAX_SIDE as f64).contains(n))
            };
            (art.trim(), [units(x)?, units(y)?])
        }
    };
    (is_name(art) || is_file(art)).then(|| Layer {
        art: art.to_owned(),
        at,
    })
}

/// One time for every frame, or one for each.
fn read_times(value: &toml::Value, at: &str, frames: usize) -> Result<Vec<Duration>, String> {
    let time = |value: &toml::Value| {
        value
            .as_integer()
            .filter(|ms| (16..=60_000).contains(ms))
            .map(|ms| Duration::from_millis(ms as u64))
            .ok_or(format!("{at}: 16 to 60000 ms"))
    };
    match value.as_array() {
        None => Ok(vec![time(value)?; frames]),
        Some(list) if list.len() == frames => list.iter().map(time).collect(),
        Some(_) => Err(format!(
            "{at}: one time, or one for each of {frames} frames"
        )),
    }
}

impl Theme {
    fn art(&self, name: &str) -> Option<&Art> {
        self.art.iter().find(|(n, _)| n == name).map(|(_, a)| a)
    }

    /// In place of the one of that name, in the base's shapes too.
    fn set_art(&mut self, name: &str, art: Art) {
        self.art.retain(|(n, _)| n != name);
        self.art.push((name.to_owned(), art));
    }

    fn check(&self) -> Result<(), String> {
        if !self.shapes.iter().any(|(i, _)| *i == Icon::Default) {
            return Err("default: a theme needs its arrow".into());
        }
        for (icon, cut) in &self.shapes {
            for layer in cut.layers() {
                let art = self
                    .art(&layer.art)
                    .ok_or_else(|| format!("{}: {:?} is not in [art]", icon.name(), layer.art))?;
                if let Some(letter) = art
                    .letters()
                    .into_iter()
                    .find(|&l| self.palette.get(l).is_none())
                {
                    return Err(format!("art.{}: {letter:?} is not in [palette]", layer.art));
                }
            }
            let size = self.canvas_size(cut);
            if (0..2).any(|i| cut.hotspot[i] >= size[i]) {
                return Err(format!("{}.hotspot: outside the picture", icon.name()));
            }
        }
        Ok(())
    }

    fn canvas_size(&self, cut: &Cut) -> [f64; 2] {
        cut.layers().fold([0.0, 0.0], |size: [f64; 2], layer| {
            let own = self.art(&layer.art).map_or([0.0, 0.0], Art::size);
            [0, 1].map(|i| size[i].max(layer.at[i] + own[i]))
        })
    }

    /// The shape drawn for `icon`: its own, or what stands in for it.
    fn cut(&self, icon: Icon) -> &Cut {
        stand_ins(icon)
            .find_map(|i| self.shapes.iter().find(|(own, _)| *own == i))
            .or_else(|| self.shapes.first())
            .map(|(_, cut)| cut)
            .expect("checked to have an arrow")
    }

    /// Whether the theme draws `icon` itself.
    pub fn has(&self, icon: Icon) -> bool {
        self.shapes.iter().any(|(own, _)| *own == icon)
    }

    pub fn timing(&self, icon: Icon) -> Timing {
        Timing {
            busy: Shape::is_busy(icon),
            ..self.cut(icon).timing.clone()
        }
    }

    /// Whether another look's colours make another picture.
    pub fn follows_look(&self) -> bool {
        self.palette.follows_look()
            || self
                .art
                .iter()
                .any(|(_, art)| matches!(art, Art::Svg { text, .. } if text.contains("look-")))
    }

    /// A frame for a cursor `px` pixels in size. Whole pixels grow by a whole number of times.
    pub fn image(
        &self,
        icon: Icon,
        part: Part,
        index: usize,
        px: u32,
        colours: &Colours,
    ) -> Option<Image> {
        let cut = self.cut(icon);
        let frame = cut.part(part).get(index)?;
        let layers: Vec<(&Art, [f64; 2])> = frame
            .iter()
            .filter_map(|l| self.art(&l.art).map(|a| (a, l.at)))
            .collect();
        let k = px as f64 / self.units;
        let pixels = self.shapes.iter().any(|(_, cut)| {
            cut.layers()
                .any(|l| self.art(&l.art).is_some_and(Art::is_pixels))
        });
        let canvas = Canvas {
            size: self.canvas_size(cut),
            hotspot: cut.hotspot,
            k: if pixels { k.round().max(1.0) } else { k },
        };
        art::draw(&layers, canvas, &self.palette, colours)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SMALL: &str = r##"
name = "작은 것"
units = 8
[palette]
a = "#ff0000"
b = "accent"
[art]
arrow = """
aa
a.
"""
dot = "b"
[default]
hotspot = [1, 0]
frames = ["arrow", "arrow + dot@1,1"]
frame_ms = [500, 100]
rest = "dot"
"##;

    fn none(_: &str) -> Result<Vec<u8>, String> {
        Err("no files".into())
    }

    fn small() -> Theme {
        parse(SMALL, none, |_| None).unwrap()
    }

    #[test]
    fn a_theme_in_one_file() {
        let theme = small();
        assert_eq!(theme.title, "작은 것");
        let timing = theme.timing(Icon::Default);
        assert_eq!(
            timing.frames,
            [Duration::from_millis(500), Duration::from_millis(100)]
        );
        let image = theme
            .image(Icon::Default, Part::Frames, 1, 8, &Colours::default())
            .unwrap();
        assert_eq!((image.width, image.height, image.hotspot), (2, 2, [1, 0]));
        assert_eq!(image.rgba[12..], [0x35, 0x84, 0xe4, 255]);
        let twice = theme
            .image(Icon::Default, Part::Rest, 0, 19, &Colours::default())
            .unwrap();
        assert_eq!((twice.width, twice.height), (4, 4), "2.4 times is 2");
        assert!(theme.follows_look());
        assert!(!theme.has(Icon::Text));
        assert!(theme.timing(Icon::Wait).busy, "though the arrow stands in");
    }

    #[test]
    fn a_base_is_recoloured_and_added_to() {
        let theme = parse(
            "base = \"small\"\n[palette]\na = \"#00ff00\"\n[text]\nframes = \"dot\"\n",
            none,
            |name| (name == "small").then(small),
        )
        .unwrap();
        assert_eq!(theme.title, "");
        let image = |icon| {
            theme
                .image(icon, Part::Frames, 0, 8, &Colours::default())
                .unwrap()
        };
        assert_eq!(image(Icon::Default).rgba[..4], [0, 255, 0, 255]);
        assert_eq!(image(Icon::Text).width, 1);
    }

    #[test]
    fn what_is_wrong_is_told() {
        for (text, why) in [
            ("[default", "TOML"),
            ("version = 2", "version"),
            ("name = \"a\"", "default"),
            ("[arrow]\nframes = \"a\"", "CSS name"),
            ("[default]\nhotspot = [0, 0]", "one frame"),
            ("[default]\nframes = []", "one to"),
            ("[default]\nframes = \"x\"", "not in [art]"),
            ("[default]\nframes = \"../x.svg\"", "beside the theme"),
            ("[default]\nframes = \"x.svg\"", "no files"),
            ("[default]\nframes = \"x@1\"", "@x,y"),
            ("[art]\nx = \"a\"\n[default]\nframes = \"x\"", "[palette]"),
            ("[palette]\nab = \"#000000\"", "one letter"),
            ("[palette]\na = \"red\"", "#rrggbb"),
            ("base = \"none\"", "built-in"),
            (
                "[palette]\na=\"accent\"\n[art]\nx = \"a\"\n[default]\nframes = \"x\"\nhotspot = [1, 0]",
                "outside",
            ),
            (
                "[palette]\na=\"accent\"\n[art]\nx = \"a\"\n[default]\nframes = \"x\"\nframe_ms = [20, 20]",
                "one for each",
            ),
        ] {
            let told = parse(text, none, |_| None).unwrap_err();
            assert!(told.contains(why), "{text}: {told}");
        }
    }
}
