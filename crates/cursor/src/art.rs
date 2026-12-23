//! What a cursor is made of and how it becomes pixels: grids of letters, SVG and PNG pictures,
//! laid over one another.

use resvg::{
    tiny_skia::{IntSize, Pixmap, PixmapPaint, Transform},
    usvg,
};

/// The look's colours, for themes that take them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Colours {
    pub accent: [u8; 3],
    pub text: [u8; 3],
    pub ground: [u8; 3],
}

impl Default for Colours {
    /// For pictures made with no look at hand.
    fn default() -> Self {
        Self {
            accent: [0x35, 0x84, 0xe4],
            text: [0xff, 0xff, 0xff],
            ground: [0x1c, 0x1c, 0x22],
        }
    }
}

/// A colour as a theme gives it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Paint {
    Fixed([u8; 4]),
    Accent,
    Text,
    Ground,
}

impl Paint {
    /// `#rrggbb`, `#rrggbbaa`, or the word for one of the look's.
    pub fn parse(text: &str) -> Option<Self> {
        match text {
            "accent" => return Some(Self::Accent),
            "text" => return Some(Self::Text),
            "ground" => return Some(Self::Ground),
            _ => {}
        }
        let hex = text.strip_prefix('#').filter(|h| h.is_ascii())?;
        let byte = |i: usize| u8::from_str_radix(hex.get(i..i + 2)?, 16).ok();
        let alpha = match hex.len() {
            6 => 255,
            8 => byte(6)?,
            _ => return None,
        };
        Some(Self::Fixed([byte(0)?, byte(2)?, byte(4)?, alpha]))
    }

    fn rgba(self, colours: &Colours) -> [u8; 4] {
        let opaque = |[r, g, b]: [u8; 3]| [r, g, b, 255];
        match self {
            Self::Fixed(c) => c,
            Self::Accent => opaque(colours.accent),
            Self::Text => opaque(colours.text),
            Self::Ground => opaque(colours.ground),
        }
    }
}

/// A picture frames are put together from. Sizes are in the theme's units.
#[derive(Debug, Clone)]
pub enum Art {
    /// Rows of letters, each a palette colour; `.` and a space are clear.
    Grid(Vec<Vec<char>>),
    Svg {
        text: String,
        size: [f64; 2],
    },
    /// One pixel is one unit.
    Png(Pixmap),
}

/// No picture is wider or taller, in units.
pub const MAX_SIDE: usize = 96;
/// No cursor is drawn wider or taller, in pixels.
const MAX_PX: f64 = 1024.0;

impl Art {
    /// Written in the theme's file itself: an SVG document, or a grid over several lines, of
    /// which the first and last may be empty.
    pub fn written(text: &str) -> Result<Self, String> {
        if text.trim_start().starts_with("<svg") {
            Self::svg(text.trim().into())
        } else {
            Self::grid(text)
        }
    }

    fn grid(text: &str) -> Result<Self, String> {
        let rows: Vec<Vec<char>> = text
            .trim_matches('\n')
            .lines()
            .map(|l| l.trim_end().chars().collect())
            .collect();
        let wide = rows.iter().map(Vec::len).max().unwrap_or(0);
        if wide == 0 || wide > MAX_SIDE || rows.len() > MAX_SIDE {
            return Err(format!("a grid is 1 to {MAX_SIDE} letters each way"));
        }
        Ok(Self::Grid(rows))
    }

    pub fn svg(data: Vec<u8>) -> Result<Self, String> {
        let text = String::from_utf8(data).map_err(|_| "not text")?;
        let tree =
            usvg::Tree::from_str(&text, &usvg::Options::default()).map_err(|e| e.to_string())?;
        let size = [tree.size().width() as f64, tree.size().height() as f64];
        if size.iter().any(|&s| s > MAX_SIDE as f64) {
            return Err(format!("wider or taller than {MAX_SIDE}"));
        }
        Ok(Self::Svg { text, size })
    }

    pub fn png(data: &[u8]) -> Result<Self, String> {
        let mut decoder = png::Decoder::new(std::io::Cursor::new(data));
        decoder.set_transformations(png::Transformations::ALPHA | png::Transformations::STRIP_16);
        let mut reader = decoder.read_info().map_err(|e| e.to_string())?;
        let (w, h) = (reader.info().width, reader.info().height);
        if w as usize > MAX_SIDE || h as usize > MAX_SIDE {
            return Err(format!("wider or taller than {MAX_SIDE}"));
        }
        let mut data = vec![0; reader.output_buffer_size().ok_or("too big")?];
        let info = reader.next_frame(&mut data).map_err(|e| e.to_string())?;
        let pixels = data[..info.buffer_size()].chunks_exact(info.color_type.samples());
        let mut rgba = Vec::with_capacity((w * h * 4) as usize);
        for pixel in pixels {
            rgba.extend(premultiplied(match *pixel {
                [r, g, b, a] => [r, g, b, a],
                [v, a] => [v, v, v, a],
                _ => return Err(format!("colour type {:?}", info.color_type)),
            }));
        }
        IntSize::from_wh(w, h)
            .and_then(|size| Pixmap::from_vec(rgba, size))
            .map(Self::Png)
            .ok_or_else(|| "empty".into())
    }

    /// Whether it is made of whole pixels, which only a whole multiple shows evenly.
    pub fn is_pixels(&self) -> bool {
        match self {
            Self::Grid(_) | Self::Png(_) => true,
            Self::Svg { .. } => false,
        }
    }

    pub fn size(&self) -> [f64; 2] {
        match self {
            Self::Grid(rows) => [
                rows.iter().map(Vec::len).max().unwrap_or(0) as f64,
                rows.len() as f64,
            ],
            Self::Svg { size, .. } => *size,
            Self::Png(map) => [map.width() as f64, map.height() as f64],
        }
    }

    /// The letters a grid uses.
    pub fn letters(&self) -> Vec<char> {
        let mut letters = match self {
            Self::Grid(rows) => rows.concat(),
            Self::Svg { .. } | Self::Png(_) => Vec::new(),
        };
        letters.retain(|&c| !is_clear(c));
        letters.sort_unstable();
        letters.dedup();
        letters
    }

    fn draw(&self, onto: &mut Pixmap, at: [f64; 2], k: f64, palette: &Palette, colours: &Colours) {
        let place = Transform::from_row(
            k as f32,
            0.0,
            0.0,
            k as f32,
            (at[0] * k) as f32,
            (at[1] * k) as f32,
        );
        let map = match self {
            Self::Svg { text, .. } => {
                let options = usvg::Options {
                    style_sheet: Some(style_sheet(colours)),
                    ..Default::default()
                };
                if let Ok(tree) = usvg::Tree::from_str(text, &options) {
                    resvg::render(&tree, place, &mut onto.as_mut());
                }
                return;
            }
            Self::Png(map) => map.clone(),
            Self::Grid(rows) => {
                let [w, h] = self.size();
                let Some(mut map) = Pixmap::new(w as u32, h as u32) else {
                    return;
                };
                let across = w as usize;
                for (y, row) in rows.iter().enumerate() {
                    for (x, letter) in row.iter().enumerate() {
                        let Some(paint) = palette.get(*letter) else {
                            continue;
                        };
                        let i = (y * across + x) * 4;
                        map.data_mut()[i..i + 4]
                            .copy_from_slice(&premultiplied(paint.rgba(colours)));
                    }
                }
                map
            }
        };
        // Nearest by default, so each pixel stays a square.
        onto.draw_pixmap(0, 0, map.as_ref(), &PixmapPaint::default(), place, None);
    }
}

fn is_clear(letter: char) -> bool {
    matches!(letter, '.' | ' ')
}

fn premultiplied([r, g, b, a]: [u8; 4]) -> [u8; 4] {
    let by = |c: u8| ((c as u32 * a as u32 + 127) / 255) as u8;
    [by(r), by(g), by(b), a]
}

/// Classes an SVG gives what is to take the look's colours; its own stay where there is no look.
fn style_sheet(colours: &Colours) -> String {
    [
        ("accent", colours.accent),
        ("text", colours.text),
        ("ground", colours.ground),
    ]
    .iter()
    .map(|(name, [r, g, b])| {
        let hex = format!("#{r:02x}{g:02x}{b:02x}");
        format!(".look-{name}{{fill:{hex}}}.look-{name}-line{{stroke:{hex}}}.look-{name}-stop{{stop-color:{hex}}}")
    })
    .collect()
}

/// Letters and their colours.
#[derive(Debug, Clone, Default)]
pub struct Palette(Vec<(char, Paint)>);

impl Palette {
    pub fn get(&self, letter: char) -> Option<Paint> {
        self.0.iter().find(|(l, _)| *l == letter).map(|(_, p)| *p)
    }

    pub fn set(&mut self, letter: char, paint: Paint) {
        self.0.retain(|(l, _)| *l != letter);
        self.0.push((letter, paint));
    }

    /// Whether a colour is the look's, so that another look draws it anew.
    pub fn follows_look(&self) -> bool {
        self.0.iter().any(|(_, p)| !matches!(p, Paint::Fixed(_)))
    }
}

/// A picture and where its corner is, in units from the frame's.
#[derive(Debug, Clone, PartialEq)]
pub struct Layer {
    pub art: String,
    pub at: [f64; 2],
}

/// A frame as pixels: premultiplied RGBA, the hotspot in pixels from the corner.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Image {
    pub width: u32,
    pub height: u32,
    pub hotspot: [u32; 2],
    pub rgba: Vec<u8>,
}

/// How a shape's frames are drawn: alike in size and hotspot, so that only the picture changes.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Canvas {
    pub size: [f64; 2],
    pub hotspot: [f64; 2],
    /// Pixels a unit.
    pub k: f64,
}

/// `layers`' pictures over one another.
pub fn draw(
    layers: &[(&Art, [f64; 2])],
    canvas: Canvas,
    palette: &Palette,
    colours: &Colours,
) -> Option<Image> {
    let side = |units: f64| (units * canvas.k).ceil().clamp(1.0, MAX_PX) as u32;
    let mut map = Pixmap::new(side(canvas.size[0]), side(canvas.size[1]))?;
    for (art, at) in layers {
        art.draw(&mut map, *at, canvas.k, palette, colours);
    }
    let (width, height) = (map.width(), map.height());
    let spot = |units: f64, side: u32| ((units * canvas.k).floor().max(0.0) as u32).min(side - 1);
    Some(Image {
        width,
        height,
        hotspot: [
            spot(canvas.hotspot[0], width),
            spot(canvas.hotspot[1], height),
        ],
        rgba: map.take(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_grid_grows_by_whole_pixels() {
        let art = Art::grid("\nab\n.a\n").unwrap();
        let mut palette = Palette::default();
        palette.set('a', Paint::parse("#ff0000").unwrap());
        palette.set('b', Paint::parse("#0000ff80").unwrap());
        let image = draw(
            &[(&art, [0.0, 0.0])],
            Canvas {
                size: [2.0, 2.0],
                hotspot: [1.0, 0.0],
                k: 3.0,
            },
            &palette,
            &Colours::default(),
        )
        .unwrap();
        assert_eq!((image.width, image.height, image.hotspot), (6, 6, [3, 0]));
        let at = |x: usize, y: usize| &image.rgba[(y * 6 + x) * 4..][..4];
        assert_eq!(at(2, 2), [255, 0, 0, 255]);
        assert_eq!(at(3, 2), [0, 0, 128, 128], "premultiplied");
        assert_eq!(at(0, 3), [0, 0, 0, 0]);
        assert_eq!(at(5, 5), [255, 0, 0, 255]);
    }

    #[test]
    fn an_svg_takes_the_looks_colours_by_class() {
        let art = Art::svg(
            br##"<svg xmlns="http://www.w3.org/2000/svg" width="2" height="1"><rect width="1" height="1" fill="#010203"/><rect class="look-accent" x="1" width="1" height="1" fill="#010203"/></svg>"##.to_vec(),
        )
        .unwrap();
        let image = draw(
            &[(&art, [0.0, 0.0])],
            Canvas {
                size: art.size(),
                hotspot: [0.0, 0.0],
                k: 1.0,
            },
            &Palette::default(),
            &Colours {
                accent: [9, 8, 7],
                ..Colours::default()
            },
        )
        .unwrap();
        assert_eq!(image.rgba, [1, 2, 3, 255, 9, 8, 7, 255]);
    }

    #[test]
    fn colours_are_read() {
        assert_eq!(Paint::parse("accent"), Some(Paint::Accent));
        assert_eq!(Paint::parse("#01020304"), Some(Paint::Fixed([1, 2, 3, 4])));
        for bad in ["", "red", "#123", "#12345é", "#gggggg"] {
            assert_eq!(Paint::parse(bad), None, "{bad}");
        }
    }
}
