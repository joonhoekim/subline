//! The pointer's cursor, drawn by subline on the device (nested, the host draws it). It shows
//! while a mouse or touchpad is in use and hides at the next touch.

use smithay::{
    backend::{
        allocator::Fourcc,
        renderer::{
            ImportAll, ImportMem, Renderer,
            element::{
                Kind,
                memory::{MemoryRenderBuffer, MemoryRenderBufferRenderElement},
                surface::{WaylandSurfaceRenderElement, render_elements_from_surface_tree},
                utils::RescaleRenderElement,
            },
        },
    },
    input::pointer::{CursorIcon, CursorImageStatus, CursorImageSurfaceData},
    utils::{Logical, Point, Rectangle, Transform},
    wayland::compositor::with_states,
};

use crate::{render::ShellElement, state::Subline};

/// Nominal size in logical px.
const SIZE: u32 = 24;

pub struct Cursor {
    pub status: CursorImageStatus,
    pub visible: bool,
    /// The backend draws a cursor (the device); a host desktop draws its own.
    pub drawn: bool,
    /// The theme's image for an icon at a pixel size: buffer and hotspot in logical px.
    loaded: Option<(CursorIcon, u32, MemoryRenderBuffer, Point<i32, Logical>)>,
}

impl Default for Cursor {
    fn default() -> Self {
        Self { status: CursorImageStatus::default_named(), visible: false, drawn: false, loaded: None }
    }
}

fn load(icon: CursorIcon, px: u32, scale: f64) -> Option<(MemoryRenderBuffer, Point<i32, Logical>)> {
    let theme = xcursor::CursorTheme::load(&std::env::var("XCURSOR_THEME").unwrap_or_else(|_| "Adwaita".into()));
    let path = [icon.name()].into_iter().chain(icon.alt_names().iter().copied()).chain(["default", "left_ptr"]).find_map(|n| theme.load_icon(n))?;
    let images = xcursor::parser::parse_xcursor(&std::fs::read(path).ok()?)?;
    let image = images.iter().min_by_key(|i| (i.size as i32 - px as i32).abs())?;
    let buffer = MemoryRenderBuffer::from_slice(&image.pixels_rgba, Fourcc::Abgr8888, (image.width as i32, image.height as i32), 1, Transform::Normal, None);
    let hotspot = Point::from(((image.xhot as f64 / scale).round() as i32, (image.yhot as f64 / scale).round() as i32));
    Some((buffer, hotspot))
}

impl Subline {
    /// The cursor on the display showing `view`, if the pointer is there.
    pub fn cursor_elements<R>(&mut self, renderer: &mut R, scale: f64, view: Rectangle<i32, Logical>) -> Vec<ShellElement<R>>
    where
        R: Renderer + ImportAll + ImportMem,
        R::TextureId: Clone + Send + 'static,
    {
        if !self.cursor.drawn || !self.cursor.visible {
            return Vec::new();
        }
        let Some(pointer) = self.seat.get_pointer() else { return Vec::new() };
        let pos = pointer.current_location();
        if !view.to_f64().contains(pos) {
            return Vec::new();
        }
        let pos = pos - view.loc.to_f64();
        match self.cursor.status.clone() {
            CursorImageStatus::Hidden => Vec::new(),
            CursorImageStatus::Surface(surface) => {
                let hotspot = with_states(&surface, |states| {
                    states.data_map.get::<CursorImageSurfaceData>().map(|d| d.lock().unwrap().hotspot).unwrap_or_default()
                });
                let origin = (pos - hotspot.to_f64()).to_physical_precise_round(scale);
                render_elements_from_surface_tree::<_, WaylandSurfaceRenderElement<R>>(renderer, &surface, origin, scale, 1.0, Kind::Cursor)
                    .into_iter()
                    .map(|e| ShellElement::Window(RescaleRenderElement::from_element(e, origin, 1.0)))
                    .collect()
            }
            CursorImageStatus::Named(icon) => {
                let px = (SIZE as f64 * scale).round() as u32;
                if self.cursor.loaded.as_ref().is_none_or(|(i, p, _, _)| *i != icon || *p != px) {
                    self.cursor.loaded = load(icon, px, scale).map(|(b, h)| (icon, px, b, h));
                }
                let Some((_, _, buffer, hotspot)) = &self.cursor.loaded else { return Vec::new() };
                let at = (pos - hotspot.to_f64()).to_physical(scale);
                MemoryRenderBufferRenderElement::from_buffer(renderer, at, buffer, None, None, None, Kind::Cursor)
                    .ok()
                    .map(ShellElement::Memory)
                    .into_iter()
                    .collect()
            }
        }
    }
}
