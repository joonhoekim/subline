use std::time::Instant;

use smithay::{
    backend::renderer::{
        ImportAll, ImportMem, Renderer,
        element::{
            AsRenderElements, Kind,
            memory::MemoryRenderBufferRenderElement,
            solid::{SolidColorBuffer, SolidColorRenderElement},
            surface::WaylandSurfaceRenderElement,
            utils::RescaleRenderElement,
        },
    },
    utils::{Logical, Point, Scale},
};
use subline_ipc::View;

use crate::{motion::Motion, state::Subline};

smithay::backend::renderer::element::render_elements! {
    pub ShellElement<R> where R: ImportAll + ImportMem;
    Window = RescaleRenderElement<WaylandSurfaceRenderElement<R>>,
    Solid = SolidColorRenderElement,
    Memory = MemoryRenderBufferRenderElement<R>,
}

pub const CLEAR: [f32; 4] = [0.05, 0.05, 0.05, 1.0];
/// The overview is the ribbon seen from further away (7장) [잠정].
pub const OVERVIEW_ZOOM: f64 = 0.4;
const SHELL_BACKDROP: [f32; 4] = [0.11, 0.12, 0.14, 1.0];

/// Camera over the ribbon: 1.0 is the ribbon itself, smaller zooms out around the screen center.
pub struct Camera {
    target: f64,
    motion: Motion,
    backdrop: SolidColorBuffer,
}

impl Default for Camera {
    fn default() -> Self {
        Self { target: 1.0, motion: Motion::Still, backdrop: SolidColorBuffer::new((1, 1), SHELL_BACKDROP) }
    }
}

impl Camera {
    pub fn zoom(&self, now: Instant) -> f64 {
        self.target + self.motion.value(now)
    }

    pub fn aim(&mut self, target: f64, now: Instant, omega: f64) {
        self.motion.shift(self.target - target, now, omega);
        self.target = target;
    }

    /// Holds the zoom where a finger puts it.
    pub fn drag(&mut self, zoom: f64) {
        self.motion = Motion::Drag { offset: zoom - self.target };
    }

    pub fn is_dragged(&self) -> bool {
        matches!(self.motion, Motion::Drag { .. })
    }

    pub fn release(&mut self, now: Instant, omega: f64) {
        if self.is_dragged() {
            self.motion.release(0.0, now, omega);
        }
    }

    pub fn tick(&mut self, now: Instant) -> bool {
        // A thousandth of the zoom is well under a pixel at this panel's size.
        self.motion.tick(now, 0.001)
    }

    pub fn is_moving(&self) -> bool {
        matches!(self.motion, Motion::Spring { .. })
    }
}

impl Subline {
    pub fn camera_target(&self) -> f64 {
        match self.shell.view {
            View::Ribbon => 1.0,
            View::Overview | View::Home => OVERVIEW_ZOOM,
        }
    }

    /// Everything on the output, front to back.
    pub fn render_elements<R>(&mut self, renderer: &mut R, scale: f64) -> Vec<ShellElement<R>>
    where
        R: Renderer + ImportAll + ImportMem,
        R::TextureId: Clone + Send + 'static,
    {
        let Some(view) = self.space.outputs().next().and_then(|o| self.space.output_geometry(o)) else {
            return Vec::new();
        };
        let mut elements = self.strip_elements(renderer, scale);
        elements.extend(self.indicator_elements(scale).into_iter().map(ShellElement::Solid));
        elements.extend(self.dock_elements(scale).into_iter().map(ShellElement::Solid));
        elements.extend(self.handle_element(scale).map(ShellElement::Solid));

        let zoom = self.camera.zoom(Instant::now());
        let center = view.loc.to_f64() + view.size.to_f64().to_point().downscale(2.0);
        let scale = Scale::from(scale);
        let windows: Vec<_> = self.space.elements().rev().cloned().collect();
        let home = self.shell.view == View::Home;
        for window in windows {
            // The space places a window's content; its surfaces start before that by any shadow.
            let Some(loc) = self.space.element_location(&window).map(|l| l - window.geometry().loc) else { continue };
            let target: Point<f64, Logical> = center + (loc.to_f64() - center).upscale(zoom);
            let origin = target.to_physical_precise_round(scale);
            let alpha = if home { 0.0 } else { 1.0 };
            for element in window.render_elements::<WaylandSurfaceRenderElement<R>>(renderer, origin, scale, alpha) {
                elements.push(ShellElement::Window(RescaleRenderElement::from_element(element, origin, zoom)));
            }
        }

        if self.shell.view != View::Ribbon || zoom < 0.999 {
            let backdrop = &mut self.camera.backdrop;
            backdrop.update(view.size, SHELL_BACKDROP);
            elements.push(ShellElement::Solid(SolidColorRenderElement::from_buffer(
                backdrop,
                view.loc.to_physical_precise_round(scale),
                scale,
                1.0,
                Kind::Unspecified,
            )));
        }
        elements
    }
}
