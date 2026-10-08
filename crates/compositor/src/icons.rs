//! App icons for the dock, the strip, home and the launch card: app_id → .desktop entry → icon
//! theme → pixels.

use std::{
    collections::HashMap,
    fs,
    path::{Path, PathBuf},
    sync::mpsc,
};

use smithay::{
    backend::{
        allocator::Fourcc,
        renderer::{
            ImportMem, Renderer,
            element::{
                Kind,
                memory::{MemoryRenderBuffer, MemoryRenderBufferRenderElement},
            },
        },
    },
    reexports::calloop::{LoopHandle, channel},
    utils::{Logical, Rectangle, Transform},
};

use crate::{desktop, state::Subline};

const THEMES: [&str; 2] = ["hicolor", "Adwaita"];
const SIZES: [u32; 8] = [512, 256, 192, 128, 96, 64, 48, 32];

pub struct Icon {
    buffer: MemoryRenderBuffer,
    pixels: (i32, i32),
}

impl Icon {
    /// From premultiplied B, G, R, A pixels, `w` by `h`.
    pub fn from_pixels(bgra: &[u8], w: u32, h: u32) -> Self {
        Self { buffer: MemoryRenderBuffer::from_slice(bgra, Fourcc::Argb8888, (w as i32, h as i32), 1, Transform::Normal, None), pixels: (w as i32, h as i32) }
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
        R: Renderer + ImportMem,
        R::TextureId: Clone + Send + 'static,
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

/// Where an icon stands: loaded, being loaded on the worker thread, or not to be found.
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

type Decoded = (String, u32, Option<(Vec<u8>, u32, u32)>);

/// Icons by name and size. They are found and decoded on a thread of their own, never on the
/// render path; each is loaded once, and a name without an icon is remembered as such.
#[derive(Default)]
pub struct Icons {
    /// app_id (or its last segment, or a StartupWMClass), lowercased → the entry's Icon key.
    index: Option<HashMap<String, String>>,
    loaded: HashMap<(String, u32), Slot>,
    worker: Option<mpsc::Sender<(String, u32)>>,
}

impl Icons {
    /// Starts the worker; decoded icons come back into the loop and ask for a redraw.
    pub fn start(&mut self, handle: &LoopHandle<'static, Subline>) {
        let (requests, pending) = mpsc::channel::<(String, u32)>();
        let (done, source) = channel::channel::<Decoded>();
        let inserted = handle.insert_source(source, |event, _, state| {
            if let channel::Event::Msg((name, px, pixels)) = event {
                let slot = match pixels {
                    Some((bgra, w, h)) => Slot::Ready(Icon::from_pixels(&bgra, w, h)),
                    None => Slot::Missing,
                };
                state.icons.loaded.insert((name, px), slot);
                state.request_redraw();
            }
        });
        if inserted.is_err() {
            return;
        }
        std::thread::spawn(move || {
            for (name, px) in pending {
                let path = icon_path(&name);
                tracing::debug!(name, ?path, "icon");
                if done.send((name, px, path.and_then(|p| decode(&p, px)))).is_err() {
                    break;
                }
            }
        });
        self.worker = Some(requests);
    }

    /// The icon for a window's `app_id`, rasterized for `px` device pixels.
    pub fn get(&mut self, app_id: &str, px: u32) -> Lookup<'_> {
        let index = self.index.get_or_insert_with(index);
        let lower = app_id.to_lowercase();
        let name = index
            .get(&lower)
            .or_else(|| index.get(lower.rsplit('.').next().unwrap_or(&lower)))
            .cloned()
            .unwrap_or_else(|| app_id.to_owned());
        self.named(&name, px)
    }

    /// The icon a .desktop entry's Icon key names (a theme name or a path).
    pub fn named(&mut self, name: &str, px: u32) -> Lookup<'_> {
        let key = (name.to_owned(), px);
        if !self.loaded.contains_key(&key) {
            let requested = self.worker.as_ref().is_some_and(|w| w.send(key.clone()).is_ok());
            self.loaded.insert(key.clone(), if requested { Slot::Pending } else { Slot::Missing });
        }
        match &self.loaded[&key] {
            Slot::Ready(icon) => Lookup::Ready(icon),
            Slot::Pending => Lookup::Pending,
            Slot::Missing => Lookup::Missing,
        }
    }
}

/// Every application entry's icon under the names a window's app_id may take.
fn index() -> HashMap<String, String> {
    let mut index = HashMap::new();
    for (id, entry) in desktop::applications() {
        let Some(icon) = entry.get("Icon").map(str::to_owned) else { continue };
        let id = id.to_lowercase();
        if let Some(class) = entry.get("StartupWMClass") {
            index.entry(class.to_lowercase()).or_insert_with(|| icon.clone());
        }
        if let Some(last) = id.rsplit('.').next() {
            index.entry(last.to_owned()).or_insert_with(|| icon.clone());
        }
        index.insert(id, icon);
    }
    index
}

fn icon_path(name: &str) -> Option<PathBuf> {
    if Path::new(name).is_absolute() {
        return Some(PathBuf::from(name)).filter(|p| p.is_file());
    }
    let bases: Vec<PathBuf> = desktop::data_dirs().into_iter().map(|d| d.join("icons")).collect();
    if name.ends_with("-symbolic") {
        return bases.iter().flat_map(|b| ["actions", "devices", "categories", "status"].map(|c| b.join(format!("Adwaita/symbolic/{c}/{name}.svg")))).find(|p| p.is_file());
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
    ["svg", "png"].iter().map(|ext| PathBuf::from(format!("/usr/share/pixmaps/{name}.{ext}"))).find(|p| p.is_file())
}

/// Pixels for an Argb8888 buffer: B, G, R, A in memory, premultiplied (resvg already is).
fn decode(path: &Path, px: u32) -> Option<(Vec<u8>, u32, u32)> {
    let (rgba, w, h) = if path.extension().is_some_and(|e| e == "svg") { svg(path, px)? } else { png(path)? };
    // Symbolic icons are drawn in the theme's dark ink; the shell shows them white.
    let white = path.file_stem().is_some_and(|s| s.to_string_lossy().ends_with("-symbolic"));
    Some((rgba.chunks_exact(4).flat_map(|p| if white { [p[3]; 4] } else { [p[2], p[1], p[0], p[3]] }).collect(), w, h))
}

fn svg(path: &Path, px: u32) -> Option<(Vec<u8>, u32, u32)> {
    let tree = resvg::usvg::Tree::from_data(&fs::read(path).ok()?, &Default::default()).ok()?;
    let size = tree.size();
    let k = px as f32 / size.width().max(size.height());
    let mut pixmap = resvg::tiny_skia::Pixmap::new(px, px)?;
    let dx = (px as f32 - size.width() * k) / 2.0;
    let dy = (px as f32 - size.height() * k) / 2.0;
    resvg::render(&tree, resvg::tiny_skia::Transform::from_row(k, 0.0, 0.0, k, dx, dy), &mut pixmap.as_mut());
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
        png::ColorType::Rgb => pixels.chunks_exact(3).flat_map(|p| [p[0], p[1], p[2], 255]).collect(),
        png::ColorType::GrayscaleAlpha => pixels.chunks_exact(2).flat_map(|p| [p[0], p[0], p[0], p[1]]).collect(),
        png::ColorType::Grayscale => pixels.iter().flat_map(|&g| [g, g, g, 255]).collect(),
        png::ColorType::Indexed => return None,
    };
    let premultiplied = rgba
        .chunks_exact(4)
        .flat_map(|p| {
            let a = p[3] as u32;
            [(p[0] as u32 * a / 255) as u8, (p[1] as u32 * a / 255) as u8, (p[2] as u32 * a / 255) as u8, p[3]]
        })
        .collect();
    Some((premultiplied, info.width, info.height))
}
