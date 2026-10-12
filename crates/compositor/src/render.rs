use std::time::Instant;

use smithay::{
    backend::renderer::{
        ImportAll, ImportMem, Renderer,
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

use crate::{motion::Motion, perf::Laps, state::Subline};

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
    backdrop: SolidColorBuffer,
}

impl Default for Camera {
    fn default() -> Self {
        Self {
            target: (subline_config::Settings::default().number("overview.zoom"), 0.0),
            motion: (Motion::Still, Motion::Still),
            backdrop: SolidColorBuffer::new((1, 1), SHELL_BACKDROP),
        }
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
        self.motion.0.tick(now, 0.001) | self.motion.1.tick(now, 0.001)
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

    pub fn camera_target(&self) -> (f64, f64) {
        match self.shell.view {
            View::Ribbon => (1.0, 1.0),
            View::Overview if self.shell.whole => (self.whole_zoom().unwrap_or(self.overview_zoom()), 1.0),
            View::Overview => (self.overview_zoom(), 1.0),
            View::Home => (self.overview_zoom(), 0.0),
        }
    }

    /// The frame's elements, front first. Each part's build time goes to the slow-build log and,
    /// while recording, to `perf`.
    pub fn render_elements<R>(&mut self, renderer: &mut R, scale: f64) -> Vec<ShellElement<R>>
    where
        R: crate::home::Bake,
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
        let panel = self.on_main() && !self.screens.mirroring;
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
        R: crate::home::Bake,
        R::TextureId: Clone + Send + 'static,
    {
        let Some(view) = self.view() else {
            return Vec::new();
        };
        let (main, keyboard) = (self.on_main(), self.on_keyboard());
        if self.greeter.is_some() {
            if !main {
                return self.cursor_elements(renderer, scale, view);
            }
            let mut elements = self.osk_elements(renderer, scale);
            laps.lap("osk");
            elements.extend(self.greeter_elements(renderer, scale));
            laps.lap("greeter");
            return elements;
        }
        let mut elements = self.cursor_elements(renderer, scale, view);
        if keyboard {
            elements.extend(self.osd_elements(renderer, scale));
        }
        laps.lap("cursor+osd");
        elements.extend(self.strip_elements(renderer, scale));
        laps.lap("strip");
        if keyboard {
            elements.extend(self.banner_elements(renderer, scale));
            elements.extend(self.launch_elements(renderer, scale));
            elements.extend(self.indicator_elements(scale).into_iter().map(ShellElement::Solid));
        }
        laps.lap("banner+launch+indicator");
        if self.on_osk_display() {
            elements.extend(self.osk_elements(renderer, scale));
        }
        laps.lap("osk");
        elements.extend(self.dock_elements(renderer, scale));
        laps.lap("dock");
        if self.on_touch_display() {
            elements.extend(self.handle_element(scale).map(ShellElement::Solid));
            elements.extend(self.keyboard_hint_element(scale).map(ShellElement::Solid));
        }
        elements.extend(self.home_elements(renderer, scale));
        laps.lap("home");
        elements.extend(self.cover_elements(renderer, scale));
        laps.lap("cover");
        elements.extend(self.tiles_elements(renderer, scale));
        elements.extend(self.overview_elements(renderer, scale));
        laps.lap("overview");

        let now = self.frame;
        let (zoom, alpha) = (self.camera.zoom(now), self.camera.presence(now) as f32);
        let center = view.loc.to_f64() + view.size.to_f64().to_point().downscale(2.0);
        let scale = Scale::from(scale);
        let windows: Vec<_> = self.space.elements().rev().filter(|w| self.laid_out_here(w)).cloned().collect();
        let over_windows = elements.len();
        let mut line = Vec::new();
        let mut highlight = std::time::Duration::ZERO;
        for window in windows {
            if self.lifted() == Some(&window) {
                continue;
            }
            // The space places a window's content; its surfaces start before that by any shadow.
            let Some(geometry) = self.space.element_geometry(&window).map(|g| g.to_f64()) else { continue };
            let loc = geometry.loc - window.geometry().loc.to_f64();
            let spread = self.spread_offset(self.cell_center(&window, geometry), now);
            let target: Point<f64, Logical> = center + (loc - center).upscale(zoom) + spread + self.tile_shift(&window);
            let origin = target.to_physical_precise_round(scale);
            let content = Rectangle::new(target + (geometry.loc - loc).upscale(zoom), geometry.size.upscale(zoom));
            let lit = Instant::now();
            let (focus_line, dim) = self.highlight_elements(renderer, &window, content, zoom, alpha, scale.x);
            highlight += lit.elapsed();
            line.extend(focus_line);
            elements.extend(dim);
            for element in window.render_elements::<WaylandSurfaceRenderElement<R>>(renderer, origin, scale, alpha) {
                elements.push(ShellElement::Window(RescaleRenderElement::from_element(element, origin, zoom)));
            }
        }
        elements.splice(over_windows..over_windows, line);
        laps.lap_without("windows", "highlight", highlight);

        if self.shell.view != View::Ribbon || zoom < 0.999 || alpha < 1.0 || !self.home_slots(now).is_empty() {
            if let Some(wallpaper) = self.wallpaper_element(renderer, scale.x) {
                elements.push(wallpaper);
                laps.lap("wallpaper");
                return elements;
            }
            let backdrop = &mut self.camera.backdrop;
            backdrop.update(view.size, SHELL_BACKDROP);
            elements.push(ShellElement::Solid(SolidColorRenderElement::from_buffer(
                backdrop,
                view.loc.to_physical_precise_round(scale),
                scale,
                1.0,
                Kind::Unspecified,
            )));
            laps.lap("wallpaper");
        }
        elements
    }
}

/// `rect`'s rounded shape filled from the left to `fraction` of its width: the whole shape cut
/// off, so its left end keeps the curve at any fraction.
#[allow(clippy::too_many_arguments)]
pub fn progress_fill<R>(
    paint: &mut crate::text::Paint,
    renderer: &mut R,
    rect: Rectangle<i32, Logical>,
    radius: i32,
    color: [u8; 4],
    fraction: f64,
    scale: f64,
    alpha: f32,
) -> Option<ShellElement<R>>
where
    R: Renderer + ImportAll + ImportMem,
    R::TextureId: Clone + Send + 'static,
{
    let w = (rect.size.w as f64 * fraction.clamp(0.0, 1.0)).round() as i32;
    if w <= 0 {
        return None;
    }
    let element = paint.rounded(rect.size, radius, color, scale).element(renderer, rect.loc, scale, alpha)?;
    let clip = Rectangle::<i32, Logical>::new(rect.loc, (w, rect.size.h).into()).to_physical_precise_round(scale);
    CropRenderElement::from_element(element, scale, clip).map(ShellElement::Cropped)
}
