use std::time::Instant;

use smithay::{
    backend::renderer::element::{
        AsRenderElements, Kind,
        memory::MemoryRenderBufferRenderElement,
        solid::{SolidColorBuffer, SolidColorRenderElement},
        surface::{WaylandSurfaceRenderElement, render_elements_from_surface_tree},
        texture::TextureRenderElement,
        utils::{CropRenderElement, RescaleRenderElement},
    },
    desktop::{PopupManager, Space, Window},
    utils::{Logical, Physical, Point, Rectangle, Scale},
};
use subline_ipc::{Rendition, View};

use crate::look::{Role, role_f32};
use crate::{bake::Bake, displays::Desk, perf::Laps, scene::Scene, state::Subline, surfaces::Here};

smithay::backend::renderer::element::render_elements! {
    pub ShellElement<R> where R: Bake;
    Window = RescaleRenderElement<WaylandSurfaceRenderElement<R>>,
    Solid = SolidColorRenderElement,
    Memory = MemoryRenderBufferRenderElement<R>,
    Cropped = CropRenderElement<MemoryRenderBufferRenderElement<R>>,
    Baked = TextureRenderElement<<R as smithay::backend::renderer::RendererSuper>::TextureId>,
    Kept = RescaleRenderElement<TextureRenderElement<<R as smithay::backend::renderer::RendererSuper>::TextureId>>,
    Morphed = CropRenderElement<RescaleRenderElement<WaylandSurfaceRenderElement<R>>>,
    Sharp = crate::sharp::Sharp<RescaleRenderElement<WaylandSurfaceRenderElement<R>>>,
    SharpMorphed = CropRenderElement<crate::sharp::Sharp<RescaleRenderElement<WaylandSurfaceRenderElement<R>>>>,
    Glass = crate::glass::GlassSlot,
    Shaded = crate::osk::shader::Shaded<TextureRenderElement<<R as smithay::backend::renderer::RendererSuper>::TextureId>>,
    ShadedFill = crate::osk::shader::ShadedFill,
}

/// A display's elements, moved from its view in the space to its own origin; a mirror's also
/// scaled to fit.
pub type OutputElement<R> = smithay::backend::renderer::element::utils::RelocateRenderElement<
    RescaleRenderElement<ShellElement<R>>,
>;

/// Where nothing is drawn: the look's.
pub fn clear() -> [f32; 4] {
    role_f32(Role::WindowsClear)
}

/// The visible content and surface origin in the space, before camera and gesture transforms.
pub(crate) struct TileView {
    pub geometry: Rectangle<i32, Logical>,
    pub origin: Point<f64, Logical>,
    pub scale: f64,
}

pub(crate) fn tile_view(space: &Space<Window>, window: &Window) -> Option<TileView> {
    let at = space.element_location(window)?;
    let app = window.geometry();
    let mut geometry = Rectangle::new(at, app.size);
    let mut scale = 1.0;
    if let Some(cut) = crate::state::tile_cut(window) {
        if (app.size.w > cut.w || app.size.h > cut.h)
            && !app.is_empty()
            && !cut.is_empty()
            && crate::floating::is_floating(window)
        {
            scale = (cut.w as f64 / app.size.w as f64).min(cut.h as f64 / app.size.h as f64);
            geometry.size = app.size.to_f64().upscale(scale).to_i32_round();
            geometry.loc += (cut - geometry.size).downscale(2).to_point();
        } else {
            geometry.size = (app.size.w.min(cut.w), app.size.h.min(cut.h)).into();
        }
    }
    Some(TileView {
        origin: geometry.loc.to_f64() - app.loc.to_f64().upscale(scale),
        geometry,
        scale,
    })
}

impl Subline {
    /// The overview is the cell view (or the grid) seen from further away.
    pub fn overview_zoom(&self) -> f64 {
        self.settings.number("overview.zoom")
    }

    /// Where the display at hand's camera rests for its view.
    pub fn camera_target(&self) -> (f64, f64) {
        match self.scene() {
            Some(scene) => scene.camera_target(),
            None => match self.desk().shell.view {
                View::Cell => (1.0, 1.0),
                View::Overview => (self.overview_zoom(), 1.0),
                View::Home if self.home_panel().is_some() => (1.0, 0.0),
                View::Home => (self.overview_zoom(), 0.0),
            },
        }
    }

    /// The frame's elements, front first, as `rendition` holds them. Each part's build time goes
    /// to the slow-build log and, while recording, to `perf`.
    pub fn render_elements<R>(
        &mut self,
        here: &Here,
        renderer: &mut R,
        scale: f64,
        rendition: Rendition,
    ) -> Vec<ShellElement<R>>
    where
        R: crate::bake::Bake,
    {
        let started = Instant::now();
        let bakes = self.bake_counts(here.display);
        let rasters = self.paint.rasters;
        let mut laps = Laps::new(started);
        let mut elements = self.surfaces_elements(here, renderer, scale, rendition, &mut laps);
        renderer.glass(
            &mut elements,
            here.viewport.to_physical_precise_round(scale),
        );
        laps.lap("glass");
        let build = started.elapsed();
        if build > self.refresh_of(&here.output) {
            let parts: Vec<String> = laps
                .spent
                .iter()
                .filter(|(_, d)| d.as_micros() > 500)
                .map(|(n, d)| format!("{n}={}us", d.as_micros()))
                .collect();
            tracing::debug!(parts = parts.join(" "), "slow build");
        }
        let panel = here.main && !here.mirror;
        if self.perf.on && panel {
            let now = self.bake_counts(here.display);
            let made = std::array::from_fn(|i| (self.paint.rasters[i] - rasters[i]) as u32);
            self.perf.built(
                build,
                laps.spent,
                std::array::from_fn(|i| now[i] != bakes[i]),
                made,
            );
        }
        if self.perf.overlay && panel && rendition == Rendition::AsShown {
            let overlay = self.perf_overlay(here.viewport, renderer, &elements, scale);
            elements.splice(0..0, overlay);
        }
        elements
    }

    /// The windows laid out on display `here` through its camera, each with its focus line and
    /// dimming; the lines go over every window.
    pub fn windows_elements<R>(
        &mut self,
        here: &Here,
        renderer: &mut R,
        scale: f64,
        elements: &mut Vec<ShellElement<R>>,
        laps: &mut Laps,
    ) where
        R: crate::bake::Bake,
    {
        let (popup_window, stamp) = (self.input_popup_window(), self.layout_stamp());
        let under_panel = crate::home::panel(&self.settings, self.grids.get(here.grid)).is_some();
        let mut front = self.fullscreen_in_front(here.display);
        front.extend(self.pip.windows().cloned());
        front.extend(self.drawers_windows());
        let Subline {
            displays,
            grids,
            settings,
            gestures,
            space,
            dialogs,
            input_method,
            window_fades,
            ..
        } = self;
        let Desk {
            shell,
            highlight,
            tiles,
            moves,
            scene: scenery,
            ..
        } = &mut *displays.list[here.display].desk;
        let scene = Scene::new(
            here,
            stamp,
            grids.get(here.grid),
            settings,
            gestures.drag,
            shell,
            scenery,
            space,
            dialogs,
        );
        let now = here.frame;
        let view = here.viewport;
        // Home as a panel goes over the windows rather than in their place.
        let (zoom, alpha) = (
            scenery.camera.zoom(now),
            if under_panel {
                1.0
            } else {
                scenery.camera.presence(now) as f32
            },
        );
        let fade = moves.fade.as_ref().map(|f| (f.progress(now), f.lean(now)));
        let (zoom, alpha) = fade.map_or((zoom, alpha), |(p, lean)| (zoom * lean, alpha * p as f32));
        let center = view.loc.to_f64() + view.size.to_f64().to_point().downscale(2.0);
        let scale = Scale::from(scale);
        let at_rest = zoom > 0.999;
        let sharp = settings.flag("display.sharp_scaling") && renderer.sharpens();
        let windows: Vec<_> = space
            .elements()
            .rev()
            .filter(|w| scene.laid_out_here(w))
            .cloned()
            .collect();
        let over_windows = elements.len();
        let grow = settings.number("gesture.window_grow");
        let mut line = Vec::new();
        // Dialogs, over the others' focus lines and ghosts: one in the display's middle crosses tiles.
        let (mut dialog_line, mut under_dialogs) = (Vec::new(), over_windows);
        // Over every window, as a press finds them: a menu reaches past its tile.
        let mut menus = Vec::new();
        let mut lit_time = std::time::Duration::ZERO;
        for window in windows {
            if tiles.lifted().and_then(crate::tile::Tile::window) == Some(&window)
                || tiles.carried() == Some(&window)
                || front.contains(&window)
            {
                continue;
            }
            let Some(tile) = tile_view(space, &window) else {
                continue;
            };
            let geometry = tile.geometry.to_f64();
            let loc = tile.origin;
            let spread = scene.spread_offset(scene.cell_center(&window, geometry), now);
            let mut target: Point<f64, Logical> = center
                + (loc - center).upscale(zoom)
                + spread
                + tiles.shift(crate::state::window_id(&window), now);
            let shown = window_fades.shown(&window, now);
            let (zoom, alpha) = match shown < 1.0 {
                true => {
                    let k = crate::window_fades::grown(grow, shown);
                    let middle = target
                        + (geometry.loc - loc + geometry.size.downscale(2.0).to_point())
                            .upscale(zoom);
                    target = middle + (target - middle).upscale(k);
                    (zoom * k, alpha * shown as f32)
                }
                false => (zoom, alpha),
            };
            let origin = target.to_physical_precise_round(scale);
            let lift = tiles.scale(crate::state::window_id(&window), now);
            let (zoom, alpha) = (zoom * lift, alpha * crate::tiles::lifted_alpha(lift));
            let drawn = |r: Rectangle<f64, Logical>| {
                Rectangle::new(target + (r.loc - loc).upscale(zoom), r.size.upscale(zoom))
            };
            let content = drawn(geometry);
            let laid = if tile.scale < 1.0 {
                content
            } else {
                Rectangle::new(
                    content.loc,
                    crate::window_fades::laid_size(&window).upscale(zoom),
                )
            };
            let morphed = window_fades
                .morphs(&window)
                .then(|| window_fades.morphed(&window, laid, now))
                .flatten();
            let late = (morphed.is_none() && tile.scale == 1.0)
                .then(|| {
                    // From all it has drawn, not the tile's worth of it: a window whose tile
                    // shrank goes from its whole old look to the new place.
                    let whole = drawn(Rectangle::new(
                        geometry.loc,
                        window.geometry().size.to_f64(),
                    ));
                    window_fades.late_elements(renderer, &window, whole, laid, scale.x, alpha, now)
                })
                .flatten();
            let content = morphed
                .or(late.as_ref().map(|(rect, _)| *rect))
                .unwrap_or(content);
            let lit = Instant::now();
            let (focus_line, dim) = highlight.elements(
                renderer,
                settings,
                now,
                crate::state::window_id(&window),
                content,
                zoom,
                alpha,
                scale.x,
            );
            lit_time += lit.elapsed();
            let dialog = dialogs.contains(&window);
            if dialog {
                dialog_line.extend(focus_line)
            } else {
                line.extend(focus_line)
            }
            elements.extend(dim);
            if let Some(rect) = morphed {
                elements.extend(crate::window_fades::morphed_elements(
                    renderer, &window, rect, scale.x, alpha,
                ));
                under_dialogs = if dialog {
                    elements.len()
                } else {
                    under_dialogs
                };
                continue;
            }
            if let Some((_, late)) = late {
                elements.extend(late);
                under_dialogs = if dialog {
                    elements.len()
                } else {
                    under_dialogs
                };
                continue;
            }
            let zoom = zoom * tile.scale;
            if popup_window.as_ref() == Some(&window) {
                elements.extend(input_method.popup_elements(renderer, origin, scale, zoom, alpha));
            }
            let drawn = window_elements(
                renderer,
                &window,
                origin,
                scale,
                alpha,
                zoom,
                sharp,
                cut(&window, content, at_rest),
            );
            menus.extend(drawn.popups);
            elements.extend(drawn.surfaces);
            under_dialogs = if dialog {
                elements.len()
            } else {
                under_dialogs
            };
        }
        let offset = (
            scenery.motion.0.value(now).round(),
            scenery.motion.1.value(now).round(),
        )
            .into();
        elements.splice(
            under_dialogs..under_dialogs,
            window_fades.ghost_elements(
                renderer,
                &here.output,
                false,
                now,
                scale.x,
                alpha,
                offset,
                grow,
            ),
        );
        elements.splice(under_dialogs..under_dialogs, line);
        elements.splice(over_windows..over_windows, dialog_line);
        elements.splice(over_windows..over_windows, menus);
        if let (Some(fade), Some((p, _))) = (&moves.fade, fade) {
            let (zoom, alpha) = (
                scenery.camera.zoom(now),
                scenery.camera.presence(now) as f32 * (1.0 - p) as f32,
            );
            for (window, loc) in fade
                .left
                .iter()
                .filter(|(w, _)| space.element_geometry(w).is_none())
            {
                let origin =
                    (center + (*loc - center).upscale(zoom)).to_physical_precise_round(scale);
                for element in window.render_elements::<WaylandSurfaceRenderElement<R>>(
                    renderer, origin, scale, alpha,
                ) {
                    elements.push(ShellElement::Window(RescaleRenderElement::from_element(
                        element, origin, zoom,
                    )));
                }
            }
        }
        laps.lap_without("windows", "highlight", lit_time);
    }

    /// The window carried into the next cell on display `here`, over the cells sliding under it.
    pub fn carried_elements<R>(
        &mut self,
        here: &Here,
        renderer: &mut R,
        scale: f64,
    ) -> Vec<ShellElement<R>>
    where
        R: crate::bake::Bake,
    {
        let sharp = self.settings.flag("display.sharp_scaling") && renderer.sharpens();
        let Subline {
            displays,
            space,
            window_fades,
            ..
        } = self;
        let Desk {
            tiles,
            scene: crate::scene::Scenery { camera, .. },
            ..
        } = &*displays.list[here.display].desk;
        let Some(window) = tiles.carried() else {
            return Vec::new();
        };
        let Some(tile) = tile_view(space, window) else {
            return Vec::new();
        };
        let geometry = tile.geometry.to_f64();
        let (now, view) = (here.frame, here.viewport);
        let (zoom, alpha) = (camera.zoom(now), camera.presence(now) as f32);
        let center = view.loc.to_f64() + view.size.to_f64().to_point().downscale(2.0);
        let loc = tile.origin;
        let target = center
            + (loc - center).upscale(zoom)
            + tiles.shift(crate::state::window_id(window), now);
        let content = Rectangle::new(
            target + (geometry.loc - loc).upscale(zoom),
            geometry.size.upscale(zoom),
        );
        let laid = Rectangle::new(
            content.loc,
            crate::window_fades::laid_size(window).upscale(zoom),
        );
        let whole = Rectangle::new(content.loc, window.geometry().size.to_f64().upscale(zoom));
        if tile.scale == 1.0
            && let Some((_, late)) =
                window_fades.late_elements(renderer, window, whole, laid, scale, alpha, now)
        {
            return late;
        }
        let origin = target.to_physical_precise_round(Scale::from(scale));
        window_elements(
            renderer,
            window,
            origin,
            Scale::from(scale),
            alpha,
            zoom * tile.scale,
            sharp,
            cut(window, content, false),
        )
        .together()
    }

    /// Behind all on display `here`, wherever the cell view does not cover it.
    pub fn wallpaper_elements<R>(
        &mut self,
        here: &Here,
        renderer: &mut R,
        scale: f64,
        elements: &mut Vec<ShellElement<R>>,
        laps: &mut Laps,
    ) where
        R: crate::bake::Bake,
    {
        let now = here.frame;
        let view = here.viewport;
        let background = self.layer_background(&here.output);
        let overview = self.overview_zoom();
        let Subline {
            displays,
            grids,
            settings,
            loop_handle,
            ..
        } = self;
        let Desk {
            shell,
            wallpaper,
            moves,
            scene: crate::scene::Scenery { camera, motion, .. },
            ..
        } = &mut *displays.list[here.display].desk;
        let (zoom, alpha) = (camera.zoom(now), camera.presence(now) as f32);
        let home =
            !crate::home::slots_in(grids.get(here.grid), view, overview, camera, motion, now)
                .is_empty();
        if !(shell.view != View::Cell
            || zoom < 0.999
            || alpha < 1.0
            || home
            || moves.fade.is_some())
        {
            return;
        }
        if background {
            return;
        }
        if let Some(picture) = wallpaper.element(renderer, settings, loop_handle, view, scale, 1.0)
        {
            elements.push(picture);
            laps.lap("wallpaper");
            return;
        }
        let ground = crate::look::pal().ground.map(|c| c as f32 / 255.0);
        let backdrop = wallpaper
            .backdrop
            .get_or_insert_with(|| SolidColorBuffer::new((1, 1), ground));
        elements.push(ShellElement::Solid(crate::draw::solid(
            backdrop, view, ground, scale, 1.0,
        )));
        laps.lap("wallpaper");
    }
}

/// Where `window`'s surfaces are cut, drawn at `content`: to its tile when it draws larger than
/// the tile, and at rest when anything of it (a shadow the app draws) lies outside its
/// content, which would show over the tile or the cell beside it. A window within its tile is
/// not cut, and stays a candidate for scanout.
fn cut(
    window: &Window,
    content: Rectangle<f64, Logical>,
    at_rest: bool,
) -> Option<Rectangle<f64, Logical>> {
    let tile = crate::state::tile_cut(window)?;
    let geometry = window.geometry();
    let over = geometry.size.w > tile.w || geometry.size.h > tile.h;
    let spills = at_rest && !geometry.contains_rect(window.bbox());
    (over || spills).then_some(content)
}

/// A window as drawn, front first: its popups, which go over what lies beside the window, and its
/// own surfaces.
pub(crate) struct WindowDrawn<R: crate::bake::Bake> {
    pub popups: Vec<ShellElement<R>>,
    pub surfaces: Vec<ShellElement<R>>,
}

impl<R: crate::bake::Bake> WindowDrawn<R> {
    /// The popups right over the window's own surfaces.
    pub fn together(mut self) -> Vec<ShellElement<R>> {
        self.popups.extend(self.surfaces);
        self.popups
    }
}

/// `window` drawn from `origin` at `zoom`, its surfaces cut to `cut` while its popups go past it;
/// off 1:1 through the sharp filter if `sharp`.
#[allow(clippy::too_many_arguments)]
pub(crate) fn window_elements<R>(
    renderer: &mut R,
    window: &Window,
    origin: Point<i32, Physical>,
    scale: Scale<f64>,
    alpha: f32,
    zoom: f64,
    sharp: bool,
    cut: Option<Rectangle<f64, Logical>>,
) -> WindowDrawn<R>
where
    R: crate::bake::Bake,
{
    let rescale = |e| RescaleRenderElement::from_element(e, origin, zoom);
    let sharp = sharp && (zoom - 1.0).abs() > 1e-4;
    let texel = |e: &WaylandSurfaceRenderElement<R>| crate::sharp::texel(e).filter(|_| sharp);
    let drawn = |e: WaylandSurfaceRenderElement<R>| match texel(&e) {
        Some(texel) => ShellElement::Sharp(crate::sharp::Sharp::new(rescale(e), texel)),
        None => ShellElement::Window(rescale(e)),
    };
    let Some(toplevel) = window.toplevel() else {
        return WindowDrawn {
            popups: Vec::new(),
            surfaces: window
                .render_elements(renderer, origin, scale, alpha)
                .into_iter()
                .map(drawn)
                .collect(),
        };
    };
    let surface = toplevel.wl_surface();
    let popups = PopupManager::popups_for_surface(surface)
        .flat_map(|(popup, offset)| {
            let at = origin
                + (window.geometry().loc + offset - popup.geometry().loc)
                    .to_physical_precise_round(scale);
            render_elements_from_surface_tree::<_, WaylandSurfaceRenderElement<R>>(
                renderer,
                popup.wl_surface(),
                at,
                scale,
                alpha,
                Kind::Unspecified,
            )
        })
        .map(drawn)
        .collect();
    let own = render_elements_from_surface_tree::<_, WaylandSurfaceRenderElement<R>>(
        renderer,
        surface,
        origin,
        scale,
        alpha,
        Kind::ScanoutCandidate,
    )
    .into_iter();
    let surfaces = match cut {
        None => own.map(drawn).collect(),
        Some(cut) => {
            let crop = cut.to_physical_precise_round(scale);
            own.filter_map(|e| match texel(&e) {
                Some(texel) => CropRenderElement::from_element(
                    crate::sharp::Sharp::new(rescale(e), texel),
                    scale,
                    crop,
                )
                .map(ShellElement::SharpMorphed),
                None => CropRenderElement::from_element(rescale(e), scale, crop)
                    .map(ShellElement::Morphed),
            })
            .collect()
        }
    };
    WindowDrawn { popups, surfaces }
}

/// `window`'s popups and surfaces from `origin`, front first, as the space would give them; its
/// own surfaces may go on a plane of the display as they are (direct scanout).
pub fn surface_elements<R>(
    renderer: &mut R,
    window: &Window,
    origin: Point<i32, Physical>,
    scale: Scale<f64>,
    alpha: f32,
) -> Vec<WaylandSurfaceRenderElement<R>>
where
    R: crate::bake::Bake,
{
    let Some(toplevel) = window.toplevel() else {
        return window.render_elements(renderer, origin, scale, alpha);
    };
    let surface = toplevel.wl_surface();
    let mut elements: Vec<WaylandSurfaceRenderElement<R>> =
        PopupManager::popups_for_surface(surface)
            .flat_map(|(popup, offset)| {
                let at = origin
                    + (window.geometry().loc + offset - popup.geometry().loc)
                        .to_physical_precise_round(scale);
                render_elements_from_surface_tree(
                    renderer,
                    popup.wl_surface(),
                    at,
                    scale,
                    alpha,
                    Kind::Unspecified,
                )
            })
            .collect();
    elements.extend(render_elements_from_surface_tree(
        renderer,
        surface,
        origin,
        scale,
        alpha,
        Kind::ScanoutCandidate,
    ));
    elements
}
