//! Windows come and go softly. One mapped without a launch card fades in, growing a little, once
//! it has drawn; one closed leaves its last frame where it was drawn, fading and shrinking, not
//! to be touched and told nothing. The windows that stay spring to their places (`tiles.rs`). One
//! going fullscreen or back turns: its rectangle springs from where it was drawn to its new
//! place, the buffer covering it.

use std::time::Instant;

use smithay::{
    backend::renderer::{
        element::{
            AsRenderElements, Id, Kind,
            surface::WaylandSurfaceRenderElement,
            texture::TextureRenderElement,
            utils::{CropRenderElement, RescaleRenderElement},
        },
        pixman::PixmanTexture,
        utils::{RendererSurfaceState, RendererSurfaceStateUserData},
    },
    desktop::Window,
    output::Output,
    reexports::{
        pixman::{FormatCode, Image, Operation},
        wayland_server::protocol::{wl_buffer::WlBuffer, wl_surface::WlSurface},
    },
    utils::{IsAlive, Logical, Point, Rectangle, Scale},
    wayland::{
        compositor::{SurfaceData, TraversalAction, with_states, with_surface_tree_downward},
        shm::{shm_format_to_fourcc, with_buffer_contents},
    },
};

use crate::{
    motion::{Reveal, SETTLED},
    render::ShellElement,
    state::Subline,
};

#[derive(Default)]
pub struct WindowFades {
    /// Mapped without a card: waiting for its first frame, then fading in.
    appearing: Vec<(Window, Option<Reveal>)>,
    closing: Vec<Ghost>,
    /// Surfaces taken from a window whose surface went before its toplevel, as when its client
    /// is gone at once; the toplevel follows in the same dispatch.
    kept: Vec<(Window, Vec<Kept>)>,
    turning: Vec<Turn>,
}

/// A window going fullscreen or back: from the content's rectangle as it was drawn (screen,
/// logical) to where it is laid out now.
struct Turn {
    window: Window,
    from: Rectangle<f64, Logical>,
    reveal: Reveal,
}

/// A surface's last picture, from the window's top-left surface corner.
struct Kept {
    offset: Point<f64, Logical>,
    state: RendererSurfaceState,
    pixels: Option<PixmanTexture>,
    id: Id,
}

/// What a closed window left on `output`: its content's rectangle as drawn, at the camera's
/// `zoom`, and the view's offset then, which it follows as the ribbon settles.
pub struct Ghost {
    output: Output,
    rect: Rectangle<f64, Logical>,
    zoom: f64,
    inset: Point<f64, Logical>,
    base: Point<f64, Logical>,
    surfaces: Vec<Kept>,
    reveal: Reveal,
    /// Over the strip, with the fullscreen windows.
    front: bool,
}

/// How big a window coming or going is drawn at `shown` (0..1), around its middle.
pub fn grown(grow: f64, shown: f64) -> f64 {
    if crate::motion::reduced() { 1.0 } else { grow + (1.0 - grow) * shown }
}

impl WindowFades {
    /// `window` fades in once it draws.
    pub fn appear(&mut self, window: &Window) {
        self.appearing.push((window.clone(), None));
    }

    /// Whether `window` waits for its first frame to fade in.
    pub fn waits(&self, window: &Window) -> bool {
        self.appearing.iter().any(|(w, r)| w == window && r.is_none())
    }

    /// `window` drew its first frame: it fades in, or with `shows` false (it went somewhere
    /// else than a grid) comes as it is.
    pub fn drew(&mut self, window: &Window, shows: bool, now: Instant, omega: f64) {
        let Some(i) = self.appearing.iter().position(|(w, r)| w == window && r.is_none()) else { return };
        if !shows {
            self.appearing.remove(i);
            return;
        }
        let mut reveal = Reveal::at(0.0);
        reveal.aim(true, now, omega);
        self.appearing[i].1 = Some(reveal);
    }

    /// How much of `window` shows as it comes, 1 when it is there.
    pub fn shown(&self, window: &Window, now: Instant) -> f64 {
        match self.appearing.iter().find(|(w, _)| w == window) {
            Some((_, Some(r))) => r.value(now).clamp(0.0, 1.0),
            Some((_, None)) => 0.0,
            None => 1.0,
        }
    }

    pub fn tick(&mut self, now: Instant) {
        self.appearing.retain_mut(|(w, r)| match r {
            Some(r) => !r.settled(now, SETTLED),
            None => w.alive(),
        });
        self.closing.retain_mut(|g| !g.reveal.settled(now, SETTLED));
        self.turning.retain_mut(|t| t.window.alive() && !t.reveal.settled(now, SETTLED));
        self.kept.clear();
    }

    pub fn animating(&self) -> bool {
        !self.closing.is_empty() || !self.turning.is_empty() || self.appearing.iter().any(|(_, r)| r.is_some())
    }

    pub fn turns(&self, window: &Window) -> bool {
        self.turning.iter().any(|t| &t.window == window)
    }

    /// Where `window`, laid out at `content` (screen, logical), is drawn while it turns.
    pub fn turned(&self, window: &Window, content: Rectangle<f64, Logical>, now: Instant) -> Option<Rectangle<f64, Logical>> {
        let turn = self.turning.iter().find(|t| &t.window == window)?;
        let t = turn.reveal.value(now);
        let mix = |a: f64, b: f64| a + (b - a) * t;
        let (a, b) = (turn.from, content);
        Some(Rectangle::new((mix(a.loc.x, b.loc.x), mix(a.loc.y, b.loc.y)).into(), (mix(a.size.w, b.size.w), mix(a.size.h, b.size.h)).into()))
    }

    /// How far each window of `windows` turning is, in thousandths.
    pub fn turning_state<'a>(&self, windows: impl Iterator<Item = &'a Window>, now: Instant) -> Vec<subline_ipc::Appearing> {
        windows
            .filter_map(|w| self.turning.iter().find(|t| &t.window == w))
            .map(|t| subline_ipc::Appearing { id: crate::state::window_id(&t.window), shown: (t.reveal.value(now).clamp(0.0, 1.0) * 1000.0).round() as u32 })
            .collect()
    }

    /// How much of each window still fading in on `windows` shows, in thousandths.
    pub fn appearing_state<'a>(&self, windows: impl Iterator<Item = &'a Window>, now: Instant) -> Vec<subline_ipc::Appearing> {
        windows
            .filter(|w| self.appearing.iter().any(|(a, _)| a == *w))
            .map(|w| subline_ipc::Appearing { id: crate::state::window_id(w), shown: (self.shown(w, now) * 1000.0).round() as u32 })
            .collect()
    }

    /// How much of each closed window still shows on `output`, in thousandths.
    pub fn closing_state(&self, output: &Output, now: Instant) -> Vec<u32> {
        self.closing.iter().filter(|g| &g.output == output).map(|g| (g.reveal.value(now).clamp(0.0, 1.0) * 1000.0).round() as u32).collect()
    }

    /// The closed windows on `output`, front first, moved by how far the view is now from where
    /// it was then: under the camera's `presence`.
    /// Those `front` go over the strip with the fullscreen windows.
    #[allow(clippy::too_many_arguments)]
    pub fn ghost_elements<R: crate::bake::Bake>(&self, renderer: &R, output: &Output, front: bool, now: Instant, scale: f64, presence: f32, view: Point<f64, Logical>, grow: f64) -> Vec<ShellElement<R>>
    where
        R::TextureId: Clone + Send + 'static,
    {
        let mut elements = Vec::new();
        for ghost in self.closing.iter().filter(|g| &g.output == output && g.front == front) {
            let shown = ghost.reveal.value(now).clamp(0.0, 1.0);
            if shown <= 0.0 {
                continue;
            }
            let k = grown(grow, shown);
            let rect = ghost.rect;
            let middle = rect.loc + rect.size.downscale(2.0).to_point() + (view - ghost.base).upscale(ghost.zoom);
            let zoom = ghost.zoom * k;
            let origin = (middle - rect.size.upscale(k).downscale(2.0).to_point() - ghost.inset.upscale(zoom)).to_physical_precise_round(scale);
            for surface in &ghost.surfaces {
                let (Some(texture), Some(view)) = (renderer.kept_texture(&surface.state, surface.pixels.as_ref()), surface.state.view()) else { continue };
                let element = TextureRenderElement::from_static_texture(
                    surface.id.clone(),
                    renderer.context_id(),
                    origin.to_f64() + surface.offset.to_physical(scale),
                    texture,
                    surface.state.buffer_scale(),
                    surface.state.buffer_transform(),
                    Some(presence * shown as f32),
                    Some(view.src),
                    Some(view.dst),
                    None,
                    Kind::Unspecified,
                );
                elements.push(ShellElement::Kept(RescaleRenderElement::from_element(element, origin, zoom)));
            }
        }
        elements
    }
}

/// The size `window` is laid out at: what it was last asked to be, before it draws it.
pub fn laid_size(window: &Window) -> smithay::utils::Size<f64, Logical> {
    let asked = window.toplevel().and_then(|t| t.with_pending_state(|s| s.size)).filter(|s| s.w > 0 && s.h > 0);
    asked.unwrap_or(window.geometry().size).to_f64()
}

/// `window` drawn into `rect` (screen, logical) as it turns: its buffer covering the rectangle
/// around its middle, cut to it.
pub fn turned_elements<R>(renderer: &mut R, window: &Window, rect: Rectangle<f64, Logical>, scale: f64, alpha: f32) -> Vec<ShellElement<R>>
where
    R: crate::bake::Bake,
    R::TextureId: Clone + Send + 'static,
{
    let geometry = window.geometry().to_f64();
    if geometry.size.w <= 0.0 || geometry.size.h <= 0.0 {
        return Vec::new();
    }
    let k = (rect.size.w / geometry.size.w).max(rect.size.h / geometry.size.h);
    let content = rect.loc + (rect.size - geometry.size.upscale(k)).downscale(2.0).to_point();
    let origin = (content - geometry.loc.upscale(k)).to_physical_precise_round(scale);
    let crop = rect.to_physical_precise_round(scale);
    window
        .render_elements::<WaylandSurfaceRenderElement<R>>(renderer, origin, Scale::from(scale), alpha)
        .into_iter()
        .filter_map(|e| CropRenderElement::from_element(RescaleRenderElement::from_element(e, origin, k), scale, crop))
        .map(ShellElement::Turned)
        .collect()
}

/// `root` and its subsurfaces as last drawn, taken from them: from here on only the picture
/// shows them. With `copy` (drawing on the CPU, whose textures read the client's memory) the
/// pixels of shared-memory buffers are copied.
fn take(root: &WlSurface, copy: bool) -> Vec<Kept> {
    let mut kept = Vec::new();
    with_surface_tree_downward(
        root,
        Point::<f64, Logical>::default(),
        |_, states, at| match view_offset(states) {
            Some(offset) => TraversalAction::DoChildren(*at + offset),
            None => TraversalAction::SkipChildren,
        },
        |_, states, at| kept.extend(take_one(states, *at, copy)),
        |_, _, _| true,
    );
    // A surface on its way out has let go of its subsurfaces, itself among them.
    if kept.is_empty() {
        kept.extend(with_states(root, |states| take_one(states, Point::default(), copy)));
    }
    kept
}

fn view_offset(states: &SurfaceData) -> Option<Point<f64, Logical>> {
    let data = states.data_map.get::<RendererSurfaceStateUserData>()?;
    let view = data.lock().unwrap().view()?;
    Some(view.offset.to_f64())
}

fn take_one(states: &SurfaceData, at: Point<f64, Logical>, copy: bool) -> Option<Kept> {
    let data = states.data_map.get::<RendererSurfaceStateUserData>()?;
    let mut guard = data.lock().unwrap();
    let view = guard.view()?;
    let state = std::mem::take(&mut *guard);
    let pixels = if copy { state.buffer().and_then(|b| copy_shm(b)) } else { None };
    Some(Kept { offset: at + view.offset.to_f64(), state, pixels, id: Id::new() })
}

fn copy_shm(buffer: &WlBuffer) -> Option<PixmanTexture> {
    with_buffer_contents(buffer, |ptr, len, data| {
        let format = FormatCode::try_from(shm_format_to_fourcc(data.format)?).ok()?;
        if len < (data.offset + data.stride * data.height) as usize {
            return None;
        }
        let (w, h) = (data.width as usize, data.height as usize);
        // Safety: read only here, within the pool's mapping checked above.
        let from = unsafe { Image::from_raw_mut(format, w, h, ptr.offset(data.offset as isize) as *mut u32, data.stride as usize, false) }.ok()?;
        let mut to = Image::new(format, w, h, false).ok()?;
        to.composite32(Operation::Src, &from, None, (0, 0), (0, 0), (0, 0), (w as i32, h as i32));
        Some(PixmanTexture::from(to))
    })
    .ok()
    .flatten()
}

impl Subline {
    /// A window's surface goes: if its toplevel is still there (its client went at once), its
    /// last picture is taken now, while the surface still has it.
    pub fn window_surface_gone(&mut self, surface: &WlSurface) {
        let Some(window) = self.window_for_surface(surface) else { return };
        if self.drawn_grid(&window).is_none() {
            return;
        }
        let kept = take(surface, !self.caps.shader);
        self.window_fades.kept.push((window, kept));
    }

    /// What `window`, about to be closed, leaves where it is drawn: on the display showing its
    /// grid (a dialog's, its parent's), over the strip if it was. Placed once the windows are laid
    /// out without it.
    pub fn window_ghost(&mut self, window: &Window) -> Option<(usize, Ghost)> {
        let kept = self.window_fades.kept.iter().position(|(w, _)| w == window).map(|i| self.window_fades.kept.remove(i).1);
        let display = self.display_of_grid(self.drawn_grid(window)?)?;
        let placed = self.dialog_parent(window).unwrap_or_else(|| window.clone());
        let front = self.fullscreen_in_front(display).contains(window);
        let (rect, shift, zoom) = self.with_display_at(display, |s| Some((s.tile_rect(window)?, s.tile_shift(&placed), s.desk().camera.zoom(s.frame))))?;
        let rect = self.window_fades.turned(window, Rectangle::new(rect.loc + shift, rect.size), Instant::now()).unwrap_or(Rectangle::new(rect.loc + shift, rect.size));
        let surfaces = kept.unwrap_or_else(|| take(window.toplevel().unwrap().wl_surface(), !self.caps.shader));
        let mut reveal = Reveal::at(self.window_fades.shown(window, Instant::now()));
        reveal.aim(false, Instant::now(), self.recognizer.config.spring_omega);
        self.window_fades.appearing.retain(|(w, _)| w != window);
        let output = self.displays.list[display].output.clone();
        self.window_fades.turning.retain(|t| &t.window != window);
        Some((display, Ghost { output, rect, zoom, inset: window.geometry().loc.to_f64(), base: Point::default(), surfaces, reveal, front }))
    }

    /// The ghost of a closed window starts to fade, following the view from where it is now.
    pub fn window_ghost_placed(&mut self, (display, mut ghost): (usize, Ghost)) {
        let Some(desk) = self.displays.list.get(display).map(|d| &d.desk) else { return };
        let now = Instant::now();
        ghost.base = (desk.motion.0.value(now).round(), desk.motion.1.value(now).round()).into();
        self.window_fades.closing.push(ghost);
        self.request_redraw();
    }

    /// `window` is about to go fullscreen or back: it turns from where it is drawn now, on the
    /// display showing its grid. Reduce motion leaves it to jump.
    pub fn window_turn(&mut self, window: &Window) {
        if crate::motion::reduced() {
            return;
        }
        let Some(display) = self.drawn_grid(window).and_then(|g| self.display_of_grid(g)) else { return };
        let front = self.fullscreen_in_front(display).contains(window);
        let drawn = self.with_display_at(display, |s| match front {
            true => s.space.element_geometry(window).map(|g| g.to_f64()),
            false => Some(Rectangle::new(s.tile_rect(window)?.loc + s.tile_shift(window), s.tile_rect(window)?.size)),
        });
        let Some(drawn) = drawn else { return };
        let now = Instant::now();
        let from = self.window_fades.turned(window, drawn, now).unwrap_or(drawn);
        let mut reveal = Reveal::at(0.0);
        reveal.aim(true, now, self.recognizer.config.spring_omega);
        self.window_fades.turning.retain(|t| &t.window != window);
        self.window_fades.turning.push(Turn { window: window.clone(), from, reveal });
        self.request_redraw();
    }
}
