//! App icons for the dock and the strip: app_id → .desktop entry → icon theme → pixels.

use std::{
    collections::HashMap,
    fs,
    path::{Path, PathBuf},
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
    utils::{Logical, Rectangle, Transform},
};

const THEMES: [&str; 2] = ["hicolor", "Adwaita"];
const SIZES: [u32; 8] = [512, 256, 192, 128, 96, 64, 48, 32];

pub struct Icon {
    buffer: MemoryRenderBuffer,
    pixels: (i32, i32),
}

impl Icon {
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

/// Loaded once per icon and size; a name without an icon is remembered as such.
#[derive(Default)]
pub struct Icons {
    names: HashMap<String, String>,
    loaded: HashMap<(String, u32), Option<Icon>>,
}

impl Icons {
    /// The icon for a window's `app_id`, rasterized for `px` device pixels.
    pub fn get(&mut self, app_id: &str, px: u32) -> Option<&Icon> {
        let name = self.names.entry(app_id.to_owned()).or_insert_with(|| icon_name(app_id).unwrap_or_else(|| app_id.to_owned())).clone();
        self.named(&name, px)
    }

    /// The icon a .desktop entry's Icon key names (a theme name or a path).
    pub fn named(&mut self, name: &str, px: u32) -> Option<&Icon> {
        self.loaded
            .entry((name.to_owned(), px))
            .or_insert_with(|| {
                let path = icon_path(name);
                tracing::debug!(name, ?path, "icon");
                load(&path?, px)
            })
            .as_ref()
    }
}

pub fn data_dirs() -> Vec<PathBuf> {
    let home = std::env::var_os("HOME").map(PathBuf::from).unwrap_or_default();
    let mut dirs = vec![std::env::var_os("XDG_DATA_HOME").map(PathBuf::from).unwrap_or_else(|| home.join(".local/share"))];
    let system = std::env::var("XDG_DATA_DIRS").ok().filter(|s| !s.is_empty());
    dirs.extend(system.as_deref().unwrap_or("/usr/local/share:/usr/share").split(':').map(PathBuf::from));
    dirs.push(home.join(".local/share/flatpak/exports/share"));
    dirs.push("/var/lib/flatpak/exports/share".into());
    dirs
}

/// The .desktop entry's Icon key; apps whose app_id names no entry are matched by
/// StartupWMClass or a case-insensitive file name.
fn icon_name(app_id: &str) -> Option<String> {
    let dirs: Vec<PathBuf> = data_dirs().into_iter().map(|d| d.join("applications")).collect();
    let exact = dirs.iter().map(|d| d.join(format!("{app_id}.desktop"))).find(|p| p.is_file());
    let entry = exact.or_else(|| {
        let lower = app_id.to_lowercase();
        dirs.iter().filter_map(|d| fs::read_dir(d).ok()).flatten().filter_map(Result::ok).map(|e| e.path()).find(|p| {
            let stem = p.file_stem().map(|s| s.to_string_lossy().to_lowercase()).unwrap_or_default();
            stem == lower
                || stem.rsplit('.').next() == Some(lower.as_str())
                || desktop_key(p, "StartupWMClass").is_some_and(|c| c.eq_ignore_ascii_case(app_id))
        })
    });
    entry.and_then(|p| desktop_key(&p, "Icon"))
}

pub fn desktop_key(path: &Path, key: &str) -> Option<String> {
    let text = fs::read_to_string(path).ok()?;
    let mut in_entry = false;
    for line in text.lines() {
        let line = line.trim();
        if line.starts_with('[') {
            in_entry = line == "[Desktop Entry]";
        } else if in_entry && let Some((k, v)) = line.split_once('=') && k.trim() == key {
            return Some(v.trim().to_owned());
        }
    }
    None
}

fn icon_path(name: &str) -> Option<PathBuf> {
    if Path::new(name).is_absolute() {
        return Some(PathBuf::from(name)).filter(|p| p.is_file());
    }
    let bases: Vec<PathBuf> = data_dirs().into_iter().map(|d| d.join("icons")).collect();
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

fn load(path: &Path, px: u32) -> Option<Icon> {
    let (rgba, w, h) = if path.extension().is_some_and(|e| e == "svg") { svg(path, px)? } else { png(path)? };
    // Argb8888 is B, G, R, A in memory, premultiplied; resvg already premultiplies.
    let bgra: Vec<u8> = rgba.chunks_exact(4).flat_map(|p| [p[2], p[1], p[0], p[3]]).collect();
    let buffer = MemoryRenderBuffer::from_slice(&bgra, Fourcc::Argb8888, (w as i32, h as i32), 1, Transform::Normal, None);
    Some(Icon { buffer, pixels: (w as i32, h as i32) })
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn desktop_entry_keys() {
        let dir = std::env::temp_dir().join(format!("subline-icons-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join("a.desktop");
        fs::write(&path, "[Desktop Entry]\nName=A\nIcon=org.example.A\n[Desktop Action new]\nIcon=other\n").unwrap();
        assert_eq!(desktop_key(&path, "Icon").as_deref(), Some("org.example.A"));
        assert_eq!(desktop_key(&path, "StartupWMClass"), None);
        fs::remove_dir_all(dir).unwrap();
    }
}
