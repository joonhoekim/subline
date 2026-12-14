//! App icons for the dock, the top bar, home and the launch card: app_id → .desktop entry → icon
//! theme → pixels.

use std::{
    collections::HashMap,
    fs,
    hash::{DefaultHasher, Hash, Hasher},
    path::{Path, PathBuf},
    sync::mpsc,
};

use smithay::{
    backend::{
        allocator::Fourcc,
        renderer::element::{
            Kind,
            memory::{MemoryRenderBuffer, MemoryRenderBufferRenderElement},
        },
    },
    reexports::calloop::{LoopHandle, channel},
    utils::{Logical, Rectangle, Transform},
};

use crate::{desktop, state::State};

const THEMES: [&str; 2] = ["hicolor", "Adwaita"];
const SIZES: [u32; 8] = [512, 256, 192, 128, 96, 64, 48, 32];

pub struct Icon {
    buffer: MemoryRenderBuffer,
    pixels: (i32, i32),
    /// A symbolic icon's coverage, and the colour it is drawn in now.
    ink: Option<(Vec<u8>, [u8; 4])>,
}

pub fn app_color(app_id: Option<&str>) -> [f32; 4] {
    let mut h = DefaultHasher::new();
    app_id.hash(&mut h);
    let hue = (h.finish() % 360) as f32 / 60.0;
    let x = 1.0 - (hue % 2.0 - 1.0).abs();
    let (r, g, b) = match hue as u32 {
        0 => (1.0, x, 0.0),
        1 => (x, 1.0, 0.0),
        2 => (0.0, 1.0, x),
        3 => (0.0, x, 1.0),
        4 => (x, 0.0, 1.0),
        _ => (1.0, 0.0, x),
    };
    let (lo, span) = (0.35, 0.5);
    [lo + span * r, lo + span * g, lo + span * b, 1.0]
}

impl Icon {
    pub fn from_pixels(bgra: &[u8], w: u32, h: u32) -> Self {
        Self {
            buffer: MemoryRenderBuffer::from_slice(
                bgra,
                Fourcc::Argb8888,
                (w as i32, h as i32),
                1,
                Transform::Normal,
                None,
            ),
            pixels: (w as i32, h as i32),
            ink: None,
        }
    }

    /// A symbolic icon from its coverage, drawn in `tint` until told another.
    fn symbolic(coverage: Vec<u8>, w: u32, h: u32, tint: [u8; 4]) -> Self {
        let mut icon = Self::from_pixels(&inked(&coverage, tint), w, h);
        icon.ink = Some((coverage, tint));
        icon
    }

    fn tint(&mut self, tint: [u8; 4]) {
        let Some((coverage, now)) = &mut self.ink else {
            return;
        };
        if *now != tint {
            *now = tint;
            self.buffer = MemoryRenderBuffer::from_slice(
                &inked(coverage, tint),
                Fourcc::Argb8888,
                self.pixels,
                1,
                Transform::Normal,
                None,
            );
        }
    }

    pub fn pixels(&self) -> (i32, i32) {
        self.pixels
    }

    pub fn element<R>(
        &self,
        renderer: &mut R,
        rect: Rectangle<i32, Logical>,
        scale: f64,
        alpha: f32,
    ) -> Option<MemoryRenderBufferRenderElement<R>>
    where
        R: crate::bake::Bake,
    {
        let src = Rectangle::from_size((self.pixels.0 as f64, self.pixels.1 as f64).into());
        MemoryRenderBufferRenderElement::from_buffer(
            renderer,
            rect.loc.to_f64().to_physical(scale),
            &self.buffer,
            Some(alpha),
            Some(src),
            Some(rect.size),
            Kind::Unspecified,
        )
        .ok()
    }
}

pub enum Lookup<'a> {
    Ready(&'a Icon),
    Pending,
    Missing,
}

impl<'a> Lookup<'a> {
    pub fn ready(self) -> Option<&'a Icon> {
        match self {
            Self::Ready(icon) => Some(icon),
            _ => None,
        }
    }
}

enum Slot {
    Ready(Icon),
    Pending,
    Missing,
}

/// Name, size in pixels, corner radius in pixels (0 for none).
type Key = (String, u32, u32);
type Decoded = (Key, Option<(Vec<u8>, u32, u32)>);

/// Found and decoded on a thread of their own, never on the render path; a name without an
/// icon is remembered as such.
#[derive(Default)]
pub struct Icons {
    /// app_id (or its last segment, or a StartupWMClass), lowercased → the entry's Icon key.
    index: Option<HashMap<String, String>>,
    loaded: HashMap<Key, Slot>,
    worker: Option<mpsc::Sender<Key>>,
    /// Counts the icons decoded, so what was drawn with one pending knows to draw again.
    pub generation: u64,
}

impl Icons {
    /// The icons decoded, for `subline msg mem`.
    pub fn memory(&self) -> subline_ipc::MemRow {
        let ready = self.loaded.values().filter_map(|s| match s {
            Slot::Ready(icon) => Some(icon),
            _ => None,
        });
        let (count, bytes) = ready.fold((0, 0), |(n, b), i| {
            (
                n + 1,
                b + i.pixels.0 as u64 * i.pixels.1 as u64 * 4
                    + i.ink.as_ref().map_or(0, |ink| ink.0.len() as u64),
            )
        });
        subline_ipc::MemRow {
            name: "icons".into(),
            count,
            bytes,
            gpu: false,
        }
    }

    pub fn start(&mut self, handle: &LoopHandle<'static, State>) {
        let (requests, pending) = mpsc::channel::<Key>();
        let (done, source) = channel::channel::<Decoded>();
        let inserted = handle.insert_source(source, |event, _, state| {
            if let channel::Event::Msg((key, pixels)) = event {
                let slot = match pixels {
                    Some((bgra, w, h)) if key.0.ends_with("-symbolic") => {
                        Slot::Ready(Icon::symbolic(
                            bgra.as_chunks::<4>().0.iter().map(|p| p[3]).collect(),
                            w,
                            h,
                            crate::look::pal().icon,
                        ))
                    }
                    Some((bgra, w, h)) => Slot::Ready(Icon::from_pixels(&bgra, w, h)),
                    None => Slot::Missing,
                };
                state.icons.loaded.insert(key, slot);
                state.icons.generation += 1;
                state.request_redraw();
            }
        });
        if inserted.is_err() {
            return;
        }
        std::thread::spawn(move || {
            for (name, px, radius) in pending {
                let path = icon_path(&name);
                tracing::debug!(name, ?path, "icon");
                let own = OWN
                    .iter()
                    .find(|(own, _)| *own == name)
                    .and_then(|(_, data)| svg(data.as_bytes(), px))
                    .map(|(rgba, w, h)| {
                        (
                            rgba.as_chunks::<4>()
                                .0
                                .iter()
                                .flat_map(|p| [p[3]; 4])
                                .collect(),
                            w,
                            h,
                        )
                    });
                let pixels =
                    own.or_else(|| path.and_then(|p| decode(&p, px)))
                        .map(|(bgra, w, h)| {
                            (
                                round_corners(
                                    bgra,
                                    w,
                                    h,
                                    radius as f64 * w.min(h) as f64 / px as f64,
                                ),
                                w,
                                h,
                            )
                        });
                if done.send(((name, px, radius), pixels)).is_err() {
                    break;
                }
            }
        });
        self.worker = Some(requests);
    }

    /// After apps are installed or removed: their entries are read again, and the icons not
    /// found are looked for again, as they may have come with them.
    pub fn forget_apps(&mut self) {
        self.index = None;
        self.loaded.retain(|_, slot| !matches!(slot, Slot::Missing));
        self.generation += 1;
    }

    pub fn get(&mut self, app_id: &str, px: u32) -> Lookup<'_> {
        let name = self.name_of(app_id);
        self.named(&name, px)
    }

    /// The icon name an app_id's entry gives, or the app_id itself.
    pub fn name_of(&mut self, app_id: &str) -> String {
        let index = self.index.get_or_insert_with(index);
        let lower = app_id.to_lowercase();
        index
            .get(&lower)
            .or_else(|| index.get(lower.rsplit('.').next().unwrap_or(&lower)))
            .cloned()
            .unwrap_or_else(|| app_id.to_owned())
    }

    pub fn named(&mut self, name: &str, px: u32) -> Lookup<'_> {
        self.rounded(name, px, 0)
    }

    /// An app's icon cut like the shell's app tiles, `side` logical px across.
    pub fn tile(&mut self, name: &str, side: i32, scale: f64) -> Lookup<'_> {
        let px = (side as f64 * scale).round() as u32;
        let radius = (crate::theme::RADIUS_SMALL as f64 * scale).round() as u32;
        self.rounded(name, px, radius)
    }

    /// The icon cut to a rounded square once, when it is decoded; `radius` is in the pixels of `px`.
    pub fn rounded(&mut self, name: &str, px: u32, radius: u32) -> Lookup<'_> {
        let key = (name.to_owned(), px, radius);
        if !self.loaded.contains_key(&key) {
            let requested = self
                .worker
                .as_ref()
                .is_some_and(|w| w.send(key.clone()).is_ok());
            self.loaded.insert(
                key.clone(),
                if requested {
                    Slot::Pending
                } else {
                    Slot::Missing
                },
            );
        }
        match self.loaded.get_mut(&key).expect("inserted") {
            Slot::Ready(icon) => {
                icon.tint(crate::look::pal().icon);
                Lookup::Ready(icon)
            }
            Slot::Pending => Lookup::Pending,
            Slot::Missing => Lookup::Missing,
        }
    }
}

fn index() -> HashMap<String, String> {
    let mut index = HashMap::new();
    for (id, entry) in desktop::applications() {
        let Some(icon) = entry.get("Icon").map(str::to_owned) else {
            continue;
        };
        let id = id.to_lowercase();
        if let Some(class) = entry.get("StartupWMClass") {
            index
                .entry(class.to_lowercase())
                .or_insert_with(|| icon.clone());
        }
        if let Some(last) = id.rsplit('.').next() {
            index.entry(last.to_owned()).or_insert_with(|| icon.clone());
        }
        index.insert(id, icon);
    }
    index
}

/// The shell's own symbolic icons, for what Adwaita has no picture of and for what the top bar
/// marks too: a tile and its mark are one drawing.
const OWN: [(&str, &str); 15] = [
    (
        "subline-resource-monitor-symbolic",
        include_str!("../icons/resource-monitor.svg"),
    ),
    (
        "subline-grayscale-symbolic",
        include_str!("../icons/grayscale.svg"),
    ),
    (
        "subline-invert-colors-symbolic",
        include_str!("../icons/invert-colors.svg"),
    ),
    (
        "subline-reduce-motion-symbolic",
        include_str!("../icons/reduce-motion.svg"),
    ),
    (
        "subline-focus-dim-symbolic",
        include_str!("../icons/focus-dim.svg"),
    ),
    (
        "subline-charge-limit-symbolic",
        include_str!("../icons/charge-limit.svg"),
    ),
    (
        "subline-keep-awake-symbolic",
        include_str!("../icons/keep-awake.svg"),
    ),
    ("subline-torch-symbolic", include_str!("../icons/torch.svg")),
    ("subline-quiet-symbolic", include_str!("../icons/quiet.svg")),
    (
        "subline-mic-muted-symbolic",
        include_str!("../icons/mic-muted.svg"),
    ),
    ("subline-saver-symbolic", include_str!("../icons/saver.svg")),
    (
        "subline-hotspot-symbolic",
        include_str!("../icons/hotspot.svg"),
    ),
    ("subline-vpn-symbolic", include_str!("../icons/vpn.svg")),
    (
        "subline-lock-hold-symbolic",
        include_str!("../icons/lock-hold.svg"),
    ),
    (
        "subline-airplane-symbolic",
        include_str!("../icons/airplane.svg"),
    ),
];

/// One of the shell's own icons drawn `px` square in `ink`, as an SVG of its own: the top bar's
/// marks are these.
pub fn own_svg(name: &str, px: i32, ink: &str) -> Option<String> {
    let (_, data) = OWN.iter().find(|(own, _)| *own == name)?;
    Some(
        data.replacen(
            r#"width="16" height="16""#,
            &format!(r#"width="{px}" height="{px}""#),
            1,
        )
        .replace("#2e3436", ink),
    )
}

fn icon_path(name: &str) -> Option<PathBuf> {
    if Path::new(name).is_absolute() {
        return Some(PathBuf::from(name)).filter(|p| p.is_file());
    }
    let bases: Vec<PathBuf> = desktop::data_dirs()
        .into_iter()
        .map(|d| d.join("icons"))
        .collect();
    if name.ends_with("-symbolic") {
        return bases
            .iter()
            .flat_map(|b| {
                ["actions", "devices", "categories", "status", "ui", "legacy"]
                    .map(|c| b.join(format!("Adwaita/symbolic/{c}/{name}.svg")))
            })
            .find(|p| p.is_file());
    }
    for theme in THEMES {
        for base in &bases {
            let dir = base.join(theme);
            let svg = dir.join(format!("scalable/apps/{name}.svg"));
            if svg.is_file() {
                return Some(svg);
            }
            for size in SIZES {
                let png = dir.join(format!("{size}x{size}/apps/{name}.png"));
                if png.is_file() {
                    return Some(png);
                }
            }
        }
    }
    desktop::system_data_dirs()
        .iter()
        .flat_map(|d| ["svg", "png"].map(|ext| d.join(format!("pixmaps/{name}.{ext}"))))
        .find(|p| p.is_file())
}

/// A tray item's icon by name: under the item's own theme path (flat, or laid out as hicolor),
/// then the shell's themes in the folders status icons are kept in.
pub fn status_icon_path(name: &str, theme_path: &str) -> Option<PathBuf> {
    if name.is_empty() {
        return None;
    }
    if Path::new(name).is_absolute() {
        return Some(PathBuf::from(name)).filter(|p| p.is_file());
    }
    let mut themes: Vec<PathBuf> = Vec::new();
    if !theme_path.is_empty() {
        let own = PathBuf::from(theme_path);
        if let Some(p) = ["svg", "png"]
            .iter()
            .map(|ext| own.join(format!("{name}.{ext}")))
            .find(|p| p.is_file())
        {
            return Some(p);
        }
        themes.push(own.join("hicolor"));
        themes.push(own);
    }
    if let Some(p) = icon_path(name) {
        return Some(p);
    }
    let bases: Vec<PathBuf> = desktop::data_dirs()
        .into_iter()
        .map(|d| d.join("icons"))
        .collect();
    themes.extend(
        THEMES
            .iter()
            .flat_map(|t| bases.iter().map(move |b| b.join(t))),
    );
    const KINDS: [&str; 5] = ["status", "apps", "devices", "panel", "notifications"];
    for dir in &themes {
        for kind in KINDS {
            let svg = dir.join(format!("scalable/{kind}/{name}.svg"));
            if svg.is_file() {
                return Some(svg);
            }
            for size in SIZES.iter().chain(&[24, 22, 16]) {
                let png = dir.join(format!("{size}x{size}/{kind}/{name}.png"));
                if png.is_file() {
                    return Some(png);
                }
            }
        }
    }
    None
}

/// Pixels for an Argb8888 buffer: B, G, R, A in memory, premultiplied (resvg already is).
fn decode(path: &Path, px: u32) -> Option<(Vec<u8>, u32, u32)> {
    let (rgba, w, h) = if path.extension().is_some_and(|e| e == "svg") {
        svg(&fs::read(path).ok()?, px)?
    } else {
        at_most(png(path)?, px)
    };
    // Symbolic icons are drawn in the theme's dark ink; the shell shows them white.
    let white = path
        .file_stem()
        .is_some_and(|s| s.to_string_lossy().ends_with("-symbolic"));
    Some((
        rgba.as_chunks::<4>()
            .0
            .iter()
            .flat_map(|p| {
                if white {
                    [p[3]; 4]
                } else {
                    [p[2], p[1], p[0], p[3]]
                }
            })
            .collect(),
        w,
        h,
    ))
}

/// A picture bigger than `px` made `px` on its longer side: the theme's largest PNG is found first.
fn at_most((rgba, w, h): (Vec<u8>, u32, u32), px: u32) -> (Vec<u8>, u32, u32) {
    if px == 0 || w.max(h) <= px {
        return (rgba, w, h);
    }
    let Some(image) = image::RgbaImage::from_raw(w, h, rgba) else {
        return (Vec::new(), 0, 0);
    };
    let k = px as f64 / w.max(h) as f64;
    let (sw, sh) = (
        ((w as f64 * k).round() as u32).max(1),
        ((h as f64 * k).round() as u32).max(1),
    );
    (
        image::imageops::resize(&image, sw, sh, image::imageops::FilterType::CatmullRom).into_raw(),
        sw,
        sh,
    )
}

/// Argb8888 pixels of `coverage` in `tint`, premultiplied.
fn inked(coverage: &[u8], tint: [u8; 4]) -> Vec<u8> {
    let [r, g, b, a] = tint.map(u32::from);
    coverage
        .iter()
        .flat_map(|&c| {
            let alpha = c as u32 * a / 255;
            [b * alpha / 255, g * alpha / 255, r * alpha / 255, alpha].map(|v| v as u8)
        })
        .collect()
}

/// Premultiplied pixels outside a rounded square cut away, antialiased over one pixel.
fn round_corners(mut bgra: Vec<u8>, w: u32, h: u32, radius: f64) -> Vec<u8> {
    if radius <= 0.0 {
        return bgra;
    }
    let (w, h) = (w as usize, h as usize);
    let r = radius.min(w.min(h) as f64 / 2.0);
    for y in 0..h {
        let py = y as f64 + 0.5;
        let dy = (r - py).max(py - (h as f64 - r)).max(0.0);
        if dy == 0.0 {
            continue;
        }
        for x in 0..w {
            let px = x as f64 + 0.5;
            let dx = (r - px).max(px - (w as f64 - r)).max(0.0);
            let coverage = (r + 0.5 - dx.hypot(dy)).clamp(0.0, 1.0);
            if coverage < 1.0 {
                let i = (y * w + x) * 4;
                for c in &mut bgra[i..i + 4] {
                    *c = (*c as f64 * coverage).round() as u8;
                }
            }
        }
    }
    bgra
}

fn svg(data: &[u8], px: u32) -> Option<(Vec<u8>, u32, u32)> {
    let tree = resvg::usvg::Tree::from_data(data, &Default::default()).ok()?;
    let size = tree.size();
    let k = px as f32 / size.width().max(size.height());
    let mut pixmap = resvg::tiny_skia::Pixmap::new(px, px)?;
    let dx = (px as f32 - size.width() * k) / 2.0;
    let dy = (px as f32 - size.height() * k) / 2.0;
    resvg::render(
        &tree,
        resvg::tiny_skia::Transform::from_row(k, 0.0, 0.0, k, dx, dy),
        &mut pixmap.as_mut(),
    );
    Some((pixmap.take(), px, px))
}

fn png(path: &Path) -> Option<(Vec<u8>, u32, u32)> {
    let mut decoder = png::Decoder::new(std::io::BufReader::new(fs::File::open(path).ok()?));
    decoder.set_transformations(png::Transformations::normalize_to_color8());
    let mut reader = decoder.read_info().ok()?;
    let mut buf = vec![0; reader.output_buffer_size()?];
    let info = reader.next_frame(&mut buf).ok()?;
    let pixels = &buf[..info.buffer_size()];
    let rgba: Vec<u8> = match info.color_type {
        png::ColorType::Rgba => pixels.to_vec(),
        png::ColorType::Rgb => pixels
            .as_chunks::<3>()
            .0
            .iter()
            .flat_map(|p| [p[0], p[1], p[2], 255])
            .collect(),
        png::ColorType::GrayscaleAlpha => pixels
            .as_chunks::<2>()
            .0
            .iter()
            .flat_map(|p| [p[0], p[0], p[0], p[1]])
            .collect(),
        png::ColorType::Grayscale => pixels.iter().flat_map(|&g| [g, g, g, 255]).collect(),
        png::ColorType::Indexed => return None,
    };
    let premultiplied = rgba
        .as_chunks::<4>()
        .0
        .iter()
        .flat_map(|p| {
            let a = p[3] as u32;
            [
                (p[0] as u32 * a / 255) as u8,
                (p[1] as u32 * a / 255) as u8,
                (p[2] as u32 * a / 255) as u8,
                p[3],
            ]
        })
        .collect();
    Some((premultiplied, info.width, info.height))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_big_picture_is_made_as_big_as_asked() {
        let (rgba, w, h) = at_most((vec![255; 512 * 256 * 4], 512, 256), 64);
        assert_eq!((w, h, rgba.len()), (64, 32, 64 * 32 * 4));
        assert!(rgba.iter().all(|&c| c == 255));
        assert_eq!(
            at_most((vec![0; 16 * 4], 4, 4), 64).1,
            4,
            "a small one stays"
        );
    }

    #[test]
    fn symbolic_icons_take_the_looks_ink() {
        let coverage = [0, 128, 255];
        assert_eq!(
            inked(&coverage, [255, 255, 255, 255]),
            [0, 0, 0, 0, 128, 128, 128, 128, 255, 255, 255, 255],
            "white is as before looks"
        );
        assert_eq!(
            inked(&coverage, [51, 255, 102, 255])[8..],
            [102, 255, 51, 255]
        );
    }

    #[test]
    fn corners_are_cut_round() {
        let out = round_corners(vec![255; 20 * 20 * 4], 20, 20, 6.0);
        let alpha = |x: usize, y: usize| out[(y * 20 + x) * 4 + 3];
        assert_eq!(
            (alpha(0, 0), alpha(19, 19), alpha(19, 0), alpha(0, 19)),
            (0, 0, 0, 0)
        );
        assert_eq!(
            (alpha(10, 0), alpha(0, 10), alpha(10, 10), alpha(3, 3)),
            (255, 255, 255, 255)
        );
        assert!(alpha(1, 1) < 255, "the curve is antialiased");
        assert_eq!(out[0..3], [0, 0, 0], "color goes with alpha, premultiplied");
    }

    #[test]
    fn a_status_icon_is_found_under_its_own_theme_path() {
        let dir = std::env::temp_dir().join(format!("subline-status-icon-{}", std::process::id()));
        fs::create_dir_all(dir.join("hicolor/22x22/status")).unwrap();
        fs::write(dir.join("flat.png"), b"").unwrap();
        fs::write(dir.join("hicolor/22x22/status/laid-out.png"), b"").unwrap();
        let theme = dir.to_str().unwrap();
        assert_eq!(status_icon_path("flat", theme), Some(dir.join("flat.png")));
        assert_eq!(
            status_icon_path("laid-out", theme),
            Some(dir.join("hicolor/22x22/status/laid-out.png"))
        );
        assert_eq!(status_icon_path("subline-no-such-icon", theme), None);
        assert_eq!(status_icon_path("", theme), None);
        let _ = fs::remove_dir_all(dir);
    }
}
