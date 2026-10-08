use std::hash::{DefaultHasher, Hash, Hasher};

use smithay::{
    backend::renderer::{
        ImportAll, ImportMem, Renderer,
        element::{
            Kind,
            solid::{SolidColorBuffer, SolidColorRenderElement},
        },
    },
    desktop::Window,
    utils::{Logical, Point, Rectangle},
};
use subline_ipc::View;

use crate::{ipc::ipc_window, render::ShellElement, state::Subline};

const TILE: i32 = 48;
const GAP: i32 = 12;
const MARGIN: i32 = 16;
// Premultiplied alpha.
const BACKDROP: [f32; 4] = [0.0, 0.0, 0.0, 0.55];

#[derive(Default)]
pub struct Dock {
    buffers: Vec<SolidColorBuffer>,
    handle: Option<SolidColorBuffer>,
    keyboard_hint: Option<SolidColorBuffer>,
}

const HANDLE: (i32, i32) = (120, 5);
const HANDLE_GAP: i32 = 8;
const KEYBOARD_HINT: (i32, i32) = (5, 72);
// Premultiplied alpha; grey, white is too bright.
const HANDLE_COLOR: [f32; 4] = [0.33, 0.33, 0.33, 0.6];

pub struct DockLayout {
    pub backdrop: Rectangle<i32, Logical>,
    pub tiles: Vec<(Rectangle<i32, Logical>, Window)>,
}

impl Subline {
    /// Running apps, one tile per app_id in ribbon order (7장). Pinned apps come with config (P6).
    pub fn dock_layout(&self) -> Option<DockLayout> {
        // While the bottom edge is dragged the dock rises with the finger (4장).
        let rising = match self.edge {
            Some((subline_gesture::Edge::Bottom, progress)) if !self.shell.dock => {
                let config = &self.recognizer.config;
                Some((progress * config.screen_mm.1 / config.dock_threshold_mm).min(1.0))
            }
            _ => None,
        };
        if !(self.shell.dock || rising.is_some()) || self.shell.view == View::Home {
            return None;
        }
        let view = self.space.outputs().next().and_then(|o| self.space.output_geometry(o))?;
        let mut seen = Vec::new();
        let apps: Vec<Window> = self
            .ribbon
            .windows()
            .filter(|w| {
                let id = ipc_window(w).app_id;
                let new = !seen.contains(&id);
                seen.push(id);
                new
            })
            .cloned()
            .collect();
        let n = apps.len().max(1) as i32;
        let size = (n * TILE + (n + 1) * GAP, TILE + 2 * GAP);
        let hidden = ((1.0 - rising.unwrap_or(1.0)) * (MARGIN + size.1) as f64) as i32;
        let origin = (view.loc.x + (view.size.w - size.0) / 2, view.loc.y + view.size.h - MARGIN - size.1 + hidden);
        let backdrop = Rectangle::new(origin.into(), size.into());
        let tiles = apps
            .into_iter()
            .zip(0..)
            .map(|(w, i)| (Rectangle::new((origin.0 + GAP + i * (TILE + GAP), origin.1 + GAP).into(), (TILE, TILE).into()), w))
            .collect();
        Some(DockLayout { backdrop, tiles })
    }

    pub fn dock_window_at(&self, pos: Point<f64, Logical>) -> Option<Option<Window>> {
        let layout = self.dock_layout()?;
        if !layout.backdrop.to_f64().contains(pos) {
            return None;
        }
        Some(layout.tiles.into_iter().find(|(r, _)| r.to_f64().contains(pos)).map(|(_, w)| w))
    }

    /// A visual cue only: the bottom-edge gesture works along the whole edge (4장).
    // TODO(P6): the setting that hides it, and hiding it over fullscreen apps.
    pub fn handle_element(&mut self, scale: f64) -> Option<SolidColorRenderElement> {
        if self.shell.view != View::Ribbon || self.shell.dock || self.edge.is_some() {
            return None;
        }
        let view = self.space.outputs().next().and_then(|o| self.space.output_geometry(o))?;
        let loc = (view.loc.x + (view.size.w - HANDLE.0) / 2, view.loc.y + view.size.h - HANDLE_GAP - HANDLE.1);
        let buffer = self.dock.handle.get_or_insert_with(|| SolidColorBuffer::new(HANDLE, HANDLE_COLOR));
        let loc: Point<i32, Logical> = loc.into();
        Some(SolidColorRenderElement::from_buffer(buffer, loc.to_physical_precise_round(scale), scale, 1.0, Kind::Unspecified))
    }

    /// Marks the part of the right edge that calls up the keyboard (8장), centered in it.
    // TODO(P6): the setting that hides it.
    pub fn keyboard_hint_element(&mut self, scale: f64) -> Option<SolidColorRenderElement> {
        if self.shell.view != View::Ribbon || self.osk.is_up() || self.edge.is_some() {
            return None;
        }
        let view = self.space.outputs().next().and_then(|o| self.space.output_geometry(o))?;
        let from = self.recognizer.config.keyboard_edge_from;
        let zone_top = view.loc.y + (view.size.h as f64 * from) as i32;
        let zone_h = view.loc.y + view.size.h - zone_top;
        let loc: Point<i32, Logical> =
            (view.loc.x + view.size.w - HANDLE_GAP - KEYBOARD_HINT.0, zone_top + (zone_h - KEYBOARD_HINT.1) / 2).into();
        let buffer = self.dock.keyboard_hint.get_or_insert_with(|| SolidColorBuffer::new(KEYBOARD_HINT, HANDLE_COLOR));
        Some(SolidColorRenderElement::from_buffer(buffer, loc.to_physical_precise_round(scale), scale, 1.0, Kind::Unspecified))
    }

    pub fn dock_elements<R>(&mut self, renderer: &mut R, scale: f64) -> Vec<ShellElement<R>>
    where
        R: Renderer + ImportAll + ImportMem,
        R::TextureId: Clone + Send + 'static,
    {
        let Some(layout) = self.dock_layout() else { return Vec::new() };
        let mut elements = Vec::new();
        let mut rects = Vec::new();
        for (rect, window) in &layout.tiles {
            let app_id = ipc_window(window).app_id;
            let px = (rect.size.w as f64 * scale).round() as u32;
            match app_id.as_deref().and_then(|id| self.icons.get(id, px)) {
                Some(icon) => elements.extend(icon.element(renderer, *rect, scale, 1.0).map(ShellElement::Memory)),
                None => rects.push((*rect, app_color(app_id.as_deref()))),
            }
        }
        rects.push((layout.backdrop, BACKDROP));
        let buffers = &mut self.dock.buffers;
        buffers.resize_with(rects.len(), || SolidColorBuffer::new((1, 1), [0.0; 4]));
        elements.extend(rects.into_iter().zip(buffers.iter_mut()).map(|((rect, color), buffer)| {
            buffer.update(rect.size, color);
            ShellElement::Solid(SolidColorRenderElement::from_buffer(
                buffer,
                rect.loc.to_physical_precise_round(scale),
                scale,
                1.0,
                Kind::Unspecified,
            ))
        }));
        elements
    }
}

/// Stands in for an app without an icon.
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

impl Subline {
    /// Touches that start on the dock are the dock's; any other touch closes a dock shown over
    /// the ribbon and goes on to the app.
    pub fn dock_claims(&mut self, event: subline_gesture::TouchEvent) -> bool {
        use subline_gesture::TouchEvent;
        match event {
            TouchEvent::Down { slot, x, y } => {
                let Some(pos) = self.denormalized(x, y) else { return false };
                if self.dock_window_at(pos).is_some() {
                    self.dock_slot = Some((slot, pos));
                    return true;
                }
                if self.shell.dock && self.shell.view == View::Ribbon {
                    self.shell.dock = false;
                }
                false
            }
            TouchEvent::Motion { slot, .. } | TouchEvent::Up { slot } => self.dock_slot.is_some_and(|(s, _)| s == slot),
            TouchEvent::Frame | TouchEvent::Cancel => self.dock_slot.is_some(),
        }
    }

    pub fn dock_touch(&mut self, event: subline_gesture::TouchEvent) {
        use subline_gesture::TouchEvent;
        match event {
            // Swiping the dock down puts it away (4장).
            TouchEvent::Motion { x, y, .. } => {
                let (Some(pos), Some((_, start))) = (self.denormalized(x, y), self.dock_slot) else { return };
                let threshold = 2.0 * self.recognizer.config.move_threshold_mm * self.extent(subline_gesture::Axis::Vertical)
                    / self.recognizer.config.screen_mm.1;
                if pos.y - start.y > threshold {
                    self.dock_slot = None;
                    if self.shell.view == View::Ribbon {
                        self.shell.dock = false;
                    }
                }
            }
            TouchEvent::Up { .. } => {
                let Some((_, pos)) = self.dock_slot.take() else { return };
                if let Some(Some(window)) = self.dock_window_at(pos) {
                    self.ribbon.focus_window(&window);
                    self.set_view(View::Ribbon);
                    self.shell.dock = false;
                    self.relayout();
                }
            }
            TouchEvent::Cancel => self.dock_slot = None,
            _ => {}
        }
    }
}
