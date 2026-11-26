//! Layer-shell surfaces (another shell's bar, dock, launcher, wallpaper) as each display lays
//! them out: drawn at their layer's place in the surface table, outside the camera; hit before
//! the windows (top, overlay) or after them (bottom, background); their exclusive zones kept
//! clear of windows. While the top bar is shown a surface hanging from the top edge hangs from
//! the top bar instead.

use std::time::Duration;

use smithay::{
    backend::renderer::element::{
        AsRenderElements, surface::WaylandSurfaceRenderElement, utils::RescaleRenderElement,
    },
    desktop::{LayerSurface, WindowSurfaceType, layer_map_for_output},
    output::Output,
    reexports::wayland_server::protocol::wl_surface::WlSurface,
    utils::{Logical, Point, Scale},
    wayland::shell::wlr_layer::{Anchor, KeyboardInteractivity, Layer},
};

use crate::{
    render::ShellElement,
    state::{Insets, Subline},
};

/// Front to back.
pub const ABOVE_WINDOWS: &[Layer] = &[Layer::Overlay, Layer::Top];
pub const UNDER_WINDOWS: &[Layer] = &[Layer::Bottom, Layer::Background];

fn hangs_from_top(layer: &LayerSurface) -> bool {
    let anchor = layer.cached_state().anchor;
    anchor.contains(Anchor::TOP) && !anchor.contains(Anchor::BOTTOM)
}

impl Subline {
    /// How far down the display's layer surfaces hanging from the top edge are moved.
    fn layer_drop(&self) -> i32 {
        self.top_bar_reserve()
    }

    /// `output`'s layer surfaces on `layers`, front first, each with where it lies in the space.
    pub fn layers_on(
        &self,
        output: &Output,
        layers: &[Layer],
    ) -> Vec<(LayerSurface, Point<i32, Logical>)> {
        let Some(view) = self.space.output_geometry(output) else {
            return Vec::new();
        };
        let drop = self.layer_drop();
        let map = layer_map_for_output(output);
        layers
            .iter()
            .flat_map(|&layer| map.layers_on(layer).rev())
            .filter_map(|l| {
                let geo = map.layer_geometry(l)?;
                let down = if hangs_from_top(l) { drop } else { 0 };
                Some((l.clone(), view.loc + geo.loc + Point::from((0, down))))
            })
            .collect()
    }

    /// What layer surfaces keep clear along each side of the display at hand.
    pub fn layer_insets_of(&self, output: &Output) -> Insets {
        let Some(view) = self.space.output_geometry(output) else {
            return Insets::default();
        };
        let zone = layer_map_for_output(output).non_exclusive_zone();
        if zone.size.w <= 0 || zone.size.h <= 0 {
            return Insets::default();
        }
        Insets {
            top: zone.loc.y,
            left: zone.loc.x,
            right: (view.size.w - zone.loc.x - zone.size.w).max(0),
            bottom: (view.size.h - zone.loc.y - zone.size.h).max(0),
        }
    }

    /// Lays every display's layer surfaces out anew (sizes, scales and turns may have changed).
    pub fn layers_arrange(&mut self) {
        for output in self.displays.outputs() {
            layer_map_for_output(&output).arrange();
        }
    }

    /// The display at hand's layer surfaces on `layer`, as drawn: outside the camera.
    pub fn layer_elements<R>(
        &mut self,
        output: &Output,
        renderer: &mut R,
        scale: f64,
        layer: Layer,
        elements: &mut Vec<ShellElement<R>>,
    ) where
        R: crate::bake::Bake,
    {
        for (surface, at) in self.layers_on(output, &[layer]) {
            let origin = at.to_physical_precise_round(scale);
            let parts: Vec<WaylandSurfaceRenderElement<R>> =
                surface.render_elements(renderer, origin, Scale::from(scale), 1.0);
            elements.extend(
                parts.into_iter().map(|e| {
                    ShellElement::Window(RescaleRenderElement::from_element(e, origin, 1.0))
                }),
            );
        }
    }

    /// Whether `output` has a background of its own from a layer surface.
    pub fn layer_background(&self, output: &Output) -> bool {
        layer_map_for_output(output)
            .layers_on(Layer::Background)
            .next()
            .is_some()
    }

    /// The surface of a layer on `layers` under `pos`, on whichever display shows it, and where
    /// that surface's origin lies.
    pub fn layer_surface_under(
        &self,
        pos: Point<f64, Logical>,
        layers: &[Layer],
    ) -> Option<(WlSurface, Point<f64, Logical>)> {
        let output = self.output_at(pos)?;
        self.layers_on(&output, layers)
            .into_iter()
            .find_map(|(layer, at)| {
                layer
                    .surface_under(pos - at.to_f64(), WindowSurfaceType::ALL)
                    .map(|(s, p)| (s, (p + at).to_f64()))
            })
    }

    /// The layers drawn over the windows at `pos`: only the overlay over a fullscreen window.
    pub fn layers_over(&self, pos: Point<f64, Logical>) -> &'static [Layer] {
        if self.fullscreen_over(pos) {
            &[Layer::Overlay]
        } else {
            ABOVE_WINDOWS
        }
    }

    /// The layer surface (on any display) whose tree or popups hold `surface`.
    pub fn layer_of(&self, surface: &WlSurface) -> Option<(Output, LayerSurface)> {
        self.displays
            .outputs()
            .into_iter()
            .chain(self.displays.mirrors.iter().map(|m| m.output.clone()))
            .find_map(|o| {
                let layer = layer_map_for_output(&o)
                    .layer_for_surface(surface, WindowSurfaceType::ALL)
                    .cloned();
                layer.map(|l| (o, l))
            })
    }

    /// The layer surface that asks for every key, over all others: the front one on the
    /// overlay, else on the top layer.
    pub fn layer_exclusive(&self) -> Option<WlSurface> {
        self.displays.outputs().iter().find_map(|o| {
            let map = layer_map_for_output(o);
            ABOVE_WINDOWS.iter().find_map(|&layer| {
                map.layers_on(layer)
                    .rev()
                    .find(|l| {
                        l.cached_state().keyboard_interactivity == KeyboardInteractivity::Exclusive
                    })
                    .map(|l| l.wl_surface().clone())
            })
        })
    }

    /// Whether `surface` is a mapped layer surface that may have the keyboard once clicked.
    pub fn layer_takes_keys(&self, surface: &WlSurface) -> bool {
        self.layer_of(surface)
            .is_some_and(|(_, l)| l.wl_surface() == surface && l.can_receive_keyboard_focus())
    }

    /// A finger landing on a layer surface on `layers` is the layer's until it lifts; the
    /// surface hears it through the seat as an app would.
    pub fn layer_claims(&mut self, event: subline_gesture::TouchEvent, layers: &[Layer]) -> bool {
        use subline_gesture::TouchEvent;
        match event {
            TouchEvent::Down { slot, x, y } => {
                let Some(pos) = self.denormalized(x, y) else {
                    return false;
                };
                let layers: Vec<Layer> = layers
                    .iter()
                    .copied()
                    .filter(|&l| l != Layer::Top || !self.fullscreen_over(pos))
                    .collect();
                if self.layer_surface_under(pos, &layers).is_none() {
                    return false;
                }
                self.layer_touches.push(slot);
                true
            }
            TouchEvent::Motion { slot, .. } => self.layer_touches.contains(&slot),
            TouchEvent::Up { slot } => {
                let held = self.layer_touches.contains(&slot);
                self.layer_touches.retain(|&s| s != slot);
                held
            }
            TouchEvent::Frame => !self.layer_touches.is_empty(),
            TouchEvent::Cancel => !std::mem::take(&mut self.layer_touches).is_empty(),
        }
    }

    /// Frame callbacks for `output`'s layer surfaces and their popups.
    pub fn layers_send_frames(&self, output: &Output, time: Duration, throttle: Duration) {
        let map = layer_map_for_output(output);
        for layer in map.layers() {
            layer.send_frame(output, time, Some(throttle), |_, _| Some(output.clone()));
        }
    }

    /// The layer surfaces of a display that went: they are told to close, as the protocol asks.
    pub fn layers_close(&mut self, output: &Output) {
        let mut map = layer_map_for_output(output);
        for layer in map.layers().cloned().collect::<Vec<_>>() {
            layer.layer_surface().send_close();
            map.unmap_layer(&layer);
        }
    }
}
