use std::time::Instant;

use smithay::{
    backend::renderer::{
        ImportAll, ImportMem,
        element::{
            AsRenderElements, Kind,
            memory::MemoryRenderBufferRenderElement,
            solid::{SolidColorBuffer, SolidColorRenderElement},
            surface::WaylandSurfaceRenderElement,
            texture::TextureRenderElement,
            utils::{CropRenderElement, RescaleRenderElement},
        },
    },
    utils::{Logical, Point, Rectangle, Scale},
};
use subline_ipc::View;

use crate::{displays::Desk, motion::Motion, overview::Scene, perf::Laps, state::Subline, surfaces::Here};

smithay::backend::renderer::element::render_elements! {
    pub ShellElement<R> where R: ImportAll + ImportMem;
    Window = RescaleRenderElement<WaylandSurfaceRenderElement<R>>,
    Solid = SolidColorRenderElement,
    Memory = MemoryRenderBufferRenderElement<R>,
    Cropped = CropRenderElement<MemoryRenderBufferRenderElement<R>>,
    Baked = TextureRenderElement<<R as smithay::backend::renderer::RendererSuper>::TextureId>,
}

/// A display's elements, moved from its view in the space to its own origin; a mirror's also
/// scaled to fit.
pub type OutputElement<R> = smithay::backend::renderer::element::utils::RelocateRenderElement<RescaleRenderElement<ShellElement<R>>>;

pub const CLEAR: [f32; 4] = [0.05, 0.05, 0.05, 1.0];
const SHELL_BACKDROP: [f32; 4] = [0.11, 0.12, 0.14, 1.0];

/// Camera over the ribbon: zoom 1.0 is the ribbon itself, smaller zooms out around the screen
/// center; presence fades the ribbon out for home. Both spring between targets and can be held by
/// a finger, so every transition continues from what is on screen.
pub struct Camera {
    target: (f64, f64),
    motion: (Motion, Motion),
}

impl Default for Camera {
    fn default() -> Self {
        Self { target: (subline_config::Settings::default().number("overview.zoom"), 0.0), motion: (Motion::Still, Motion::Still) }
    }
}

impl Camera {
    pub fn zoom(&self, now: Instant) -> f64 {
        self.target.0 + self.motion.0.value(now)
    }

    pub fn presence(&self, now: Instant) -> f64 {
        (self.target.1 + self.motion.1.value(now)).clamp(0.0, 1.0)
    }

    pub fn aim(&mut self, (zoom, presence): (f64, f64), now: Instant, omega: f64) {
        self.motion.0.shift(self.target.0 - zoom, now, omega);
        self.motion.1.shift(self.target.1 - presence, now, omega);
        self.target = (zoom, presence);
    }

    pub fn snap(&mut self, target: (f64, f64)) {
        self.target = target;
        self.motion = (Motion::Still, Motion::Still);
    }

    pub fn drag(&mut self, zoom: f64, presence: f64) {
        self.motion = (Motion::Drag { offset: zoom - self.target.0 }, Motion::Drag { offset: presence - self.target.1 });
    }

    /// `zoom_velocity` carries the fingers' speed into the zoom's spring.
    pub fn release(&mut self, zoom_velocity: f64, now: Instant, omega: f64) {
        for (m, velocity) in [(&mut self.motion.0, zoom_velocity), (&mut self.motion.1, 0.0)] {
            if matches!(m, Motion::Drag { .. }) {
                m.release(velocity, now, omega);
            }
        }
    }

    pub fn tick(&mut self, now: Instant) -> bool {
        // A thousandth is well under a pixel or a shade at this panel's size.
        self.motion.0.tick(now, crate::motion::SETTLED) | self.motion.1.tick(now, crate::motion::SETTLED)
    }

    pub fn is_moving(&self) -> bool {
        matches!(self.motion.0, Motion::Spring { .. }) || matches!(self.motion.1, Motion::Spring { .. })
    }
}

impl Subline {
    /// The overview is the ribbon (or the grid) seen from further away.
    pub fn overview_zoom(&self) -> f64 {
        self.settings.number("overview.zoom")
    }

    /// Where the display at hand's camera rests for its view.
    pub fn camera_target(&self) -> (f64, f64) {
        match self.scene() {
            Some(scene) => scene.camera_target(),
            None => match self.desk().shell.view {
                View::Ribbon => (1.0, 1.0),
                View::Overview => (self.overview_zoom(), 1.0),
                View::Home => (self.overview_zoom(), 0.0),
            },
        }
    }

    /// The frame's elements, front first. Each part's build time goes to the slow-build log and,
    /// while recording, to `perf`.
    pub fn render_elements<R>(&mut self, renderer: &mut R, scale: f64) -> Vec<ShellElement<R>>
    where
        R: crate::bake::Bake,
        R::TextureId: Clone + Send + 'static,
    {
        let started = Instant::now();
        let bakes = self.bake_counts();
        let mut laps = Laps::new(started);
        let mut elements = self.scene_elements(renderer, scale, &mut laps);
        let build = started.elapsed();
        if build > self.refresh_interval() {
            let parts: Vec<String> = laps.spent.iter().filter(|(_, d)| d.as_micros() > 500).map(|(n, d)| format!("{n}={}us", d.as_micros())).collect();
            tracing::debug!(parts = parts.join(" "), "slow build");
        }
        let panel = self.on_main() && !self.displays.mirroring;
        if self.perf.on && panel {
            let now = self.bake_counts();
            self.perf.built(build, laps.spent, std::array::from_fn(|i| now[i] != bakes[i]));
        }
        if self.perf.overlay && panel {
            let overlay = self.perf_overlay(renderer, &elements, scale);
            elements.splice(0..0, overlay);
        }
        elements
    }

    fn scene_elements<R>(&mut self, renderer: &mut R, scale: f64, laps: &mut Laps) -> Vec<ShellElement<R>>
    where
        R: crate::bake::Bake,
        R::TextureId: Clone + Send + 'static,
    {
        self.surfaces_elements(renderer, scale, laps)
    }

    /// The windows laid out on display `here` through its camera, each with its focus line and
    /// dimming; the lines go over every window.
    pub fn windows_elements<R>(&mut self, here: &Here, renderer: &mut R, scale: f64, elements: &mut Vec<ShellElement<R>>, laps: &mut Laps)
    where
        R: crate::bake::Bake,
        R::TextureId: Clone + Send + 'static,
    {
        let (popup_window, stamp) = (self.input_popup_window(), self.layout_stamp());
        let Subline { displays, grids, settings, drag, space, dialogs, input_method, .. } = self;
        let Desk { shell, camera, motion, cells, grid_cells, overview, highlight, tiles, .. } = &mut *displays.list[here.display].desk;
        let scene = Scene::new(here, stamp, grids.get(here.grid), settings, *drag, shell, camera, motion, cells, grid_cells, overview, space, dialogs);
        let now = here.frame;
        let view = here.viewport;
        let (zoom, alpha) = (camera.zoom(now), camera.presence(now) as f32);
        let center = view.loc.to_f64() + view.size.to_f64().to_point().downscale(2.0);
        let scale = Scale::from(scale);
        let windows: Vec<_> = space.elements().rev().filter(|w| scene.laid_out_here(w)).cloned().collect();
        let over_windows = elements.len();
        let mut line = Vec::new();
        let mut lit_time = std::time::Duration::ZERO;
        for window in windows {
            if tiles.lifted() == Some(&window) {
                continue;
            }
            // The space places a window's content; its surfaces start before that by any shadow.
            let Some(geometry) = space.element_geometry(&window).map(|g| g.to_f64()) else { continue };
            let loc = geometry.loc - window.geometry().loc.to_f64();
            let spread = scene.spread_offset(scene.cell_center(&window, geometry), now);
            let target: Point<f64, Logical> = center + (loc - center).upscale(zoom) + spread + tiles.shift(&window, now);
            let origin = target.to_physical_precise_round(scale);
            let content = Rectangle::new(target + (geometry.loc - loc).upscale(zoom), geometry.size.upscale(zoom));
            let lit = Instant::now();
            let (focus_line, dim) = highlight.elements(renderer, settings, now, &window, content, zoom, alpha, scale.x);
            lit_time += lit.elapsed();
            line.extend(focus_line);
            elements.extend(dim);
            if popup_window.as_ref() == Some(&window) {
                elements.extend(input_method.popup_elements(renderer, origin, scale, zoom, alpha));
            }
            for element in window.render_elements::<WaylandSurfaceRenderElement<R>>(renderer, origin, scale, alpha) {
                elements.push(ShellElement::Window(RescaleRenderElement::from_element(element, origin, zoom)));
            }
        }
        elements.splice(over_windows..over_windows, line);
        laps.lap_without("windows", "highlight", lit_time);
    }

    /// Behind all on display `here`, wherever the ribbon does not cover it.
    pub fn wallpaper_elements<R>(&mut self, here: &Here, renderer: &mut R, scale: f64, elements: &mut Vec<ShellElement<R>>, laps: &mut Laps)
    where
        R: crate::bake::Bake,
        R::TextureId: Clone + Send + 'static,
    {
        let now = here.frame;
        let view = here.viewport;
        let background = self.layer_background(&here.output);
        let overview = self.overview_zoom();
        let Subline { displays, grids, settings, loop_handle, .. } = self;
        let Desk { shell, camera, motion, wallpaper, .. } = &mut *displays.list[here.display].desk;
        let (zoom, alpha) = (camera.zoom(now), camera.presence(now) as f32);
        let home = !crate::home::slots_in(grids.get(here.grid), view, overview, camera, motion, now).is_empty();
        if !(shell.view != View::Ribbon || zoom < 0.999 || alpha < 1.0 || home) {
            return;
        }
        if background {
            return;
        }
        if let Some(picture) = wallpaper.element(renderer, settings, loop_handle, view, scale) {
            elements.push(picture);
            laps.lap("wallpaper");
            return;
        }
        let backdrop = wallpaper.backdrop.get_or_insert_with(|| SolidColorBuffer::new((1, 1), SHELL_BACKDROP));
        backdrop.update(view.size, SHELL_BACKDROP);
        elements.push(ShellElement::Solid(SolidColorRenderElement::from_buffer(
            backdrop,
            view.loc.to_physical_precise_round(Scale::from(scale)),
            scale,
            1.0,
            Kind::Unspecified,
        )));
        laps.lap("wallpaper");
    }
}
