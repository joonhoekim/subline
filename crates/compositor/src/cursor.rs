//! The pointer's cursor, drawn by subline. It shows
//! while a mouse or touchpad is in use and hides at the next touch. A pen over an app that takes
//! it has its tool's cursor drawn the same way where the tool is (`pen_cursor_shown`).

use smithay::{
    backend::{
        allocator::Fourcc,
        renderer::element::{
            Kind,
            memory::{MemoryRenderBuffer, MemoryRenderBufferRenderElement},
            surface::{WaylandSurfaceRenderElement, render_elements_from_surface_tree},
            utils::RescaleRenderElement,
        },
    },
    input::pointer::{CursorIcon, CursorImageStatus, CursorImageSurfaceData},
    utils::{Logical, Physical, Point, Rectangle, Size, Transform},
    wayland::compositor::with_states,
};

use crate::{render::ShellElement, state::Subline};

/// Nominal size in logical px, until the settings say (`appearance.cursor_size`); below scale 1
/// it stays that many screen pixels so that a scale which holds more does not shrink the pointer.
const SIZE: u32 = 24;

pub struct Cursor {
    pub status: CursorImageStatus,
    pub visible: bool,
    /// The theme's image for an icon at a pixel size.
    loaded: Option<(CursorIcon, u32, Image)>,
}

/// A theme's cursor image: hotspot and size in screen px.
struct Image {
    buffer: MemoryRenderBuffer,
    hotspot: Point<i32, Physical>,
    size: Size<i32, Physical>,
}

impl Default for Cursor {
    fn default() -> Self {
        Self {
            status: CursorImageStatus::default_named(),
            visible: false,
            loaded: None,
        }
    }
}

fn load(icon: CursorIcon, px: u32) -> Option<Image> {
    let theme = xcursor::CursorTheme::load(
        &std::env::var("XCURSOR_THEME").unwrap_or_else(|_| "Adwaita".into()),
    );
    let path = [icon.name()]
        .into_iter()
        .chain(icon.alt_names().iter().copied())
        .chain(["default", "left_ptr"])
        .find_map(|n| theme.load_icon(n))?;
    let images = xcursor::parser::parse_xcursor(&std::fs::read(path).ok()?)?;
    let image = images
        .iter()
        .min_by_key(|i| (i.size as i32 - px as i32).abs())?;
    let buffer = MemoryRenderBuffer::from_slice(
        &image.pixels_rgba,
        Fourcc::Abgr8888,
        (image.width as i32, image.height as i32),
        1,
        Transform::Normal,
        None,
    );
    Some(Image {
        buffer,
        hotspot: Point::from((image.xhot as i32, image.yhot as i32)),
        size: Size::from((image.width as i32, image.height as i32)),
    })
}

impl Subline {
    /// The cursor on the display showing `view`, if the pointer is there.
    pub fn cursor_elements<R>(
        &mut self,
        renderer: &mut R,
        scale: f64,
        view: Rectangle<i32, Logical>,
    ) -> Vec<ShellElement<R>>
    where
        R: crate::bake::Bake,
    {
        let (pos, status) = match self.pen_cursor_shown() {
            Some(tool) => tool,
            None if self.cursor.visible => match self.seat.get_pointer() {
                Some(pointer) => (pointer.current_location(), self.cursor.status.clone()),
                None => return Vec::new(),
            },
            None => return Vec::new(),
        };
        if !view.to_f64().contains(pos) {
            return Vec::new();
        }
        match status {
            CursorImageStatus::Hidden => Vec::new(),
            CursorImageStatus::Surface(surface) if !smithay::utils::IsAlive::alive(&surface) => {
                Vec::new()
            }
            CursorImageStatus::Surface(surface) => {
                let hotspot = with_states(&surface, |states| {
                    states
                        .data_map
                        .get::<CursorImageSurfaceData>()
                        .map(|d| d.lock().unwrap().hotspot)
                        .unwrap_or_default()
                });
                let origin = (pos - hotspot.to_f64()).to_physical_precise_round(scale);
                render_elements_from_surface_tree::<_, WaylandSurfaceRenderElement<R>>(
                    renderer,
                    &surface,
                    origin,
                    scale,
                    1.0,
                    Kind::Cursor,
                )
                .into_iter()
                .map(|e| ShellElement::Window(RescaleRenderElement::from_element(e, origin, 1.0)))
                .collect()
            }
            CursorImageStatus::Named(icon) => {
                let size = if self.access.cursor_size == 0 {
                    SIZE
                } else {
                    self.access.cursor_size
                };
                let px = (size as f64 * scale.max(1.0)).round() as u32;
                if self
                    .cursor
                    .loaded
                    .as_ref()
                    .is_none_or(|(i, p, ..)| *i != icon || *p != px)
                {
                    self.cursor.loaded = load(icon, px).map(|image| (icon, px, image));
                }
                let Some((
                    _,
                    _,
                    Image {
                        buffer,
                        hotspot,
                        size: image,
                    },
                )) = &self.cursor.loaded
                else {
                    return Vec::new();
                };
                let at = pos.to_physical(scale) - hotspot.to_f64();
                let whole = Rectangle::from_size(Size::<f64, Logical>::from((
                    image.w as f64,
                    image.h as f64,
                )));
                let size = image.to_f64().to_logical(scale).to_i32_round();
                MemoryRenderBufferRenderElement::from_buffer(
                    renderer,
                    at,
                    buffer,
                    None,
                    Some(whole),
                    Some(size),
                    Kind::Cursor,
                )
                .ok()
                .map(ShellElement::Memory)
                .into_iter()
                .collect()
            }
        }
    }
}
