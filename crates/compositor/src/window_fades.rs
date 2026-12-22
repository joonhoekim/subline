//! Windows come and go softly. One mapped without a launch card fades in, growing a little, once
//! it has drawn; one closed leaves its last frame where it was drawn, fading and shrinking, not
//! to be touched and told nothing. The windows that stay spring to their places (`tiles.rs`). One
//! going fullscreen or back morphs: its rectangle springs from where it was drawn to its new
//! place, the buffer covering it. One asked a new size that is slow to draw it morphs the same
//! way once it is late, and its old look fades out over the new one when that comes.

use std::time::{Duration, Instant};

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
        calloop::timer::{TimeoutAction, Timer},
        pixman::{FormatCode, Image, Operation},
        wayland_server::protocol::{wl_buffer::WlBuffer, wl_surface::WlSurface},
    },
    utils::{IsAlive, Logical, Point, Rectangle, Scale, Size},
    wayland::{
        compositor::{SurfaceData, TraversalAction, with_states, with_surface_tree_downward},
        shm::{shm_format_to_fourcc, with_buffer_contents},
    },
};

use crate::{
    bake::{Bake, Textures},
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
    morphing: Vec<Morph>,
    resizing: Vec<Resize>,
}

/// How long a window may take to draw a new size before it morphs to it.
const LATE: Duration = Duration::from_millis(50);
/// How long its content may take to follow the toplevel to the new size, and how long the old
/// look takes to fade out over the new.
const FOLLOW: Duration = Duration::from_secs(1);
const FADE: Duration = Duration::from_millis(80);

/// A window asked a new size at `since`, until it draws it.
struct Resize {
    window: Window,
    since: Instant,
    omega: f64,
    /// The size of each surface holding much of it when it was asked: the content drew the new
    /// size once those changed, as the toplevel's commit says nothing of its subsurfaces and
    /// frames of the old size may come still.
    content: Vec<(WlSurface, Size<i32, Logical>)>,
    /// Once late: how far where it was drawn was from its new place (x, y, width, height), which
    /// it springs to and follows as that moves; and where it was drawn last.
    morph: Option<([f64; 4], Reveal)>,
    drawn: Option<Rectangle<f64, Logical>>,
    /// Asked again as it morphed: it morphs on from where it was drawn last.
    again: Option<Rectangle<f64, Logical>>,
    /// Its look when it morphed, and how big that was.
    picture: Textures<()>,
    size: Size<f64, Logical>,
    /// When the toplevel drew the new size, and when the old look started fading out over it.
    drew: Option<Instant>,
    fade: Option<Instant>,
    /// Morphing or fading still, as of the last tick or since.
    moving: bool,
}

impl Resize {
    /// Once morphed, it fades out when its content drew the new size, or has been given time to.
    fn follow(&mut self, now: Instant) {
        if self.morph.is_none() || self.fade.is_some() {
            return;
        }
        if self.drew.is_none() && drew_asked(&self.window) {
            self.drew = Some(now);
        }
        let followed = || {
            self.content.iter().all(|(surface, size)| {
                !surface.alive() || surface_size(surface).is_none_or(|s| s != *size)
            })
        };
        if self
            .drew
            .is_some_and(|d| now.duration_since(d) >= FOLLOW || followed())
        {
            self.fade = Some(now);
            self.moving = true;
        }
    }

    fn faded(&self, now: Instant) -> f64 {
        self.fade.map_or(0.0, |f| {
            (crate::motion::timed(now.duration_since(f).as_secs_f64()) / FADE.as_secs_f64())
                .min(1.0)
        })
    }
}

/// A window going fullscreen or back: from the content's rectangle as it was drawn (screen,
/// logical) to where it is laid out now.
struct Morph {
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
/// `zoom`, and the view's offset then, which it follows as the cell view settles.
pub struct Ghost {
    output: Output,
    rect: Rectangle<f64, Logical>,
    zoom: f64,
    inset: Point<f64, Logical>,
    base: Point<f64, Logical>,
    surfaces: Vec<Kept>,
    reveal: Reveal,
    /// Over the top bar, with the fullscreen windows.
    front: bool,
}

/// How big a window coming or going is drawn at `shown` (0..1), around its middle.
pub fn grown(grow: f64, shown: f64) -> f64 {
    if crate::motion::reduced() {
        1.0
    } else {
        grow + (1.0 - grow) * shown
    }
}

impl WindowFades {
    /// `window` fades in once it draws.
    pub fn appear(&mut self, window: &Window) {
        self.appearing.push((window.clone(), None));
    }

    /// Whether `window` shows as it is laid out: come in, and at its size.
    pub fn rests(&self, window: &Window) -> bool {
        !self.morphs(window)
            && !self.appearing.iter().any(|(w, _)| w == window)
            && !self
                .resizing
                .iter()
                .any(|r| &r.window == window && r.morph.is_some())
    }

    /// Whether `window` waits for its first frame to fade in.
    pub fn waits(&self, window: &Window) -> bool {
        self.appearing
            .iter()
            .any(|(w, r)| w == window && r.is_none())
    }

    /// `window` drew its first frame: it fades in, or with `shows` false (it went somewhere
    /// else than a grid) comes as it is.
    pub fn drew(&mut self, window: &Window, shows: bool, now: Instant, omega: f64) {
        let Some(i) = self
            .appearing
            .iter()
            .position(|(w, r)| w == window && r.is_none())
        else {
            return;
        };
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
        self.morphing
            .retain_mut(|t| t.window.alive() && !t.reveal.settled(now, SETTLED));
        self.resizing.retain_mut(|r| {
            r.follow(now);
            let morphed = r
                .morph
                .as_mut()
                .is_some_and(|(_, reveal)| !reveal.settled(now, SETTLED));
            let fading = r.fade.is_some() && r.faded(now) < 1.0;
            r.moving = morphed
                || fading
                || (r.morph.is_some() && r.fade.is_none() && drew_asked(&r.window));
            r.window.alive() && (r.moving || !drew_asked(&r.window))
        });
        self.kept.clear();
    }

    pub fn animating(&self) -> bool {
        !self.closing.is_empty()
            || !self.morphing.is_empty()
            || self.appearing.iter().any(|(_, r)| r.is_some())
            || self.resizing.iter().any(|r| r.moving)
    }

    /// `window` was asked a new size. One already morphing morphs on from where it is drawn.
    pub fn asked(&mut self, window: &Window, now: Instant, omega: f64) {
        match self.resizing.iter_mut().find(|r| &r.window == window) {
            Some(r) => {
                r.since = now;
                r.content = content(window);
                r.drew = None;
                if r.morph.take().is_some() {
                    r.again = r.drawn;
                    r.fade = None;
                    r.moving = true;
                }
            }
            None => self.resizing.push(Resize {
                window: window.clone(),
                since: now,
                omega,
                content: content(window),
                morph: None,
                drawn: None,
                again: None,
                picture: Textures::default(),
                size: Size::default(),
                drew: None,
                fade: None,
                moving: false,
            }),
        }
    }

    /// Where `window`, drawn at `drawn` and laid out at `laid` (screen, logical), is drawn as it
    /// is late to draw its new size, and what shows there: its look when it morphed covering the
    /// rectangle until its content drew the new size, then fading out over that.
    #[allow(clippy::too_many_arguments)]
    pub fn late_elements<R>(
        &mut self,
        renderer: &mut R,
        window: &Window,
        drawn: Rectangle<f64, Logical>,
        laid: Rectangle<f64, Logical>,
        scale: f64,
        alpha: f32,
        now: Instant,
    ) -> Option<Late<R>>
    where
        R: Bake,
    {
        let r = self.resizing.iter_mut().find(|r| &r.window == window)?;
        if r.morph.is_none() {
            let from = match r.again.take() {
                Some(again) => again,
                None if drew_asked(window) || now.duration_since(r.since) < LATE => return None,
                None => drawn,
            };
            let mut reveal = Reveal::at(0.0);
            reveal.aim(true, now, r.omega);
            let off = [
                from.loc.x - laid.loc.x,
                from.loc.y - laid.loc.y,
                from.size.w - laid.size.w,
                from.size.h - laid.size.h,
            ];
            r.morph = Some((off, reveal));
            r.moving = true;
            r.size = window.geometry().size.to_f64();
            picture(renderer, window, scale, R::kept(&mut r.picture));
        }
        let (off, reveal) = r.morph.as_ref()?;
        let rect = morph_rect(laid, *off, 1.0 - reveal.value(now));
        r.drawn = Some(rect);
        r.follow(now);
        let mut elements = Vec::new();
        let gone = r.faded(now);
        if let (Some(kept), true) = (
            R::kept(&mut r.picture),
            gone < 1.0 && r.size.w > 0.0 && r.size.h > 0.0,
        ) {
            let k = (rect.size.w / r.size.w).max(rect.size.h / r.size.h);
            let part = Rectangle::new(
                (r.size.upscale(k) - rect.size)
                    .downscale(2.0 * k)
                    .to_point(),
                rect.size.downscale(k),
            );
            let src = part.upscale(scale);
            let loc = rect.loc.to_i32_round();
            elements.push(kept.element_src(
                0,
                src,
                loc,
                rect.size.to_i32_round(),
                scale,
                (alpha * (1.0 - gone) as f32) as f64,
            ));
        }
        elements.extend(morphed_elements(renderer, window, rect, scale, alpha));
        Some((rect, elements))
    }

    /// How far the new look of each window of `windows` late to draw its new size has come in,
    /// in thousandths.
    pub fn late_state<'a>(
        &self,
        windows: impl Iterator<Item = &'a Window>,
        now: Instant,
    ) -> Vec<subline_ipc::Appearing> {
        windows
            .filter_map(|w| {
                self.resizing
                    .iter()
                    .find(|r| &r.window == w && r.morph.is_some())
            })
            .map(|r| subline_ipc::Appearing {
                id: crate::state::window_id(&r.window),
                shown: (r.faded(now) * 1000.0).round() as u32,
            })
            .collect()
    }

    pub fn morphs(&self, window: &Window) -> bool {
        self.morphing.iter().any(|t| &t.window == window)
    }

    /// Where `window`, laid out at `content` (screen, logical), is drawn while it morphs.
    pub fn morphed(
        &self,
        window: &Window,
        content: Rectangle<f64, Logical>,
        now: Instant,
    ) -> Option<Rectangle<f64, Logical>> {
        let morph = self.morphing.iter().find(|t| &t.window == window)?;
        let t = morph.reveal.value(now);
        let mix = |a: f64, b: f64| a + (b - a) * t;
        let (a, b) = (morph.from, content);
        Some(Rectangle::new(
            (mix(a.loc.x, b.loc.x), mix(a.loc.y, b.loc.y)).into(),
            (mix(a.size.w, b.size.w), mix(a.size.h, b.size.h)).into(),
        ))
    }

    /// How far each window of `windows` morphing is, in thousandths.
    pub fn morphing_state<'a>(
        &self,
        windows: impl Iterator<Item = &'a Window>,
        now: Instant,
    ) -> Vec<subline_ipc::Appearing> {
        windows
            .filter_map(|w| self.morphing.iter().find(|t| &t.window == w))
            .map(|t| subline_ipc::Appearing {
                id: crate::state::window_id(&t.window),
                shown: (t.reveal.value(now).clamp(0.0, 1.0) * 1000.0).round() as u32,
            })
            .collect()
    }

    /// How much of each window still fading in on `windows` shows, in thousandths.
    pub fn appearing_state<'a>(
        &self,
        windows: impl Iterator<Item = &'a Window>,
        now: Instant,
    ) -> Vec<subline_ipc::Appearing> {
        windows
            .filter(|w| self.appearing.iter().any(|(a, _)| a == *w))
            .map(|w| subline_ipc::Appearing {
                id: crate::state::window_id(w),
                shown: (self.shown(w, now) * 1000.0).round() as u32,
            })
            .collect()
    }

    /// How much of each closed window still shows on `output`, in thousandths.
    pub fn closing_state(&self, output: &Output, now: Instant) -> Vec<u32> {
        self.closing
            .iter()
            .filter(|g| &g.output == output)
            .map(|g| (g.reveal.value(now).clamp(0.0, 1.0) * 1000.0).round() as u32)
            .collect()
    }

    /// The closed windows on `output`, front first, moved by how far the view is now from where
    /// it was then: under the camera's `presence`.
    /// Those `front` go over the top bar with the fullscreen windows.
    #[allow(clippy::too_many_arguments)]
    pub fn ghost_elements<R: crate::bake::Bake>(
        &self,
        renderer: &R,
        output: &Output,
        front: bool,
        now: Instant,
        scale: f64,
        presence: f32,
        view: Point<f64, Logical>,
        grow: f64,
    ) -> Vec<ShellElement<R>> {
        let mut elements = Vec::new();
        for ghost in self
            .closing
            .iter()
            .filter(|g| &g.output == output && g.front == front)
        {
            let shown = ghost.reveal.value(now).clamp(0.0, 1.0);
            if shown <= 0.0 {
                continue;
            }
            let k = grown(grow, shown);
            let rect = ghost.rect;
            let middle = rect.loc
                + rect.size.downscale(2.0).to_point()
                + (view - ghost.base).upscale(ghost.zoom);
            let zoom = ghost.zoom * k;
            let origin = (middle
                - rect.size.upscale(k).downscale(2.0).to_point()
                - ghost.inset.upscale(zoom))
            .to_physical_precise_round(scale);
            for surface in &ghost.surfaces {
                let (Some(texture), Some(view)) = (
                    renderer.kept_texture(&surface.state, surface.pixels.as_ref()),
                    surface.state.view(),
                ) else {
                    continue;
                };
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
                elements.push(ShellElement::Kept(RescaleRenderElement::from_element(
                    element, origin, zoom,
                )));
            }
        }
        elements
    }
}

/// Whether `window` drew the size it was last asked.
fn drew_asked(window: &Window) -> bool {
    let Some(toplevel) = window.toplevel() else {
        return true;
    };
    toplevel.with_pending_state(|s| s.size)
        == toplevel.with_committed_state(|s| s.and_then(|s| s.size))
}

/// `window`'s surfaces holding a quarter of its content or more, with their sizes.
fn content(window: &Window) -> Vec<(WlSurface, Size<i32, Logical>)> {
    let whole = window.geometry().size;
    let mut content = Vec::new();
    window.with_surfaces(|surface, states| {
        if let Some(size) = state_size(states).filter(|s| 4 * s.w * s.h >= whole.w * whole.h) {
            content.push((surface.clone(), size));
        }
    });
    content
}

fn surface_size(surface: &WlSurface) -> Option<Size<i32, Logical>> {
    with_states(surface, state_size)
}

fn state_size(states: &SurfaceData) -> Option<Size<i32, Logical>> {
    let data = states.data_map.get::<RendererSurfaceStateUserData>()?;
    data.lock().unwrap().view().map(|v| v.dst)
}

impl crate::bake::Picture for () {
    const KIND: &'static str = "window-fade";
}

/// `window` drawn into a texture as it shows now, its content's rectangle at `scale`.
fn picture<R>(
    renderer: &mut R,
    window: &Window,
    scale: f64,
    kept: &mut Option<crate::bake::Baked<R::TextureId, ()>>,
) where
    R: Bake,
{
    let geometry = window.geometry();
    let origin = Point::<i32, Logical>::default() - geometry.loc;
    let origin = origin.to_physical_precise_round(scale);
    let elements: Vec<ShellElement<R>> = window
        .render_elements::<WaylandSurfaceRenderElement<R>>(
            renderer,
            origin,
            Scale::from(scale),
            1.0,
        )
        .into_iter()
        .map(|e| ShellElement::Window(RescaleRenderElement::from_element(e, origin, 1.0)))
        .collect();
    crate::bake::bake_into(
        renderer,
        kept,
        (),
        geometry.size.to_physical_precise_round(scale),
        scale,
        &elements,
    );
}

/// Where a window late to draw its new size is drawn: `k` of the way from where it is laid out
/// back by `off` (x, y, width, height) to where it was drawn when it morphed. Laid out smaller since
/// (its tile shrank again), the way back can take it past nothing: no smaller than that.
fn morph_rect(laid: Rectangle<f64, Logical>, off: [f64; 4], k: f64) -> Rectangle<f64, Logical> {
    Rectangle::new(
        (laid.loc.x + off[0] * k, laid.loc.y + off[1] * k).into(),
        (
            (laid.size.w + off[2] * k).max(0.0),
            (laid.size.h + off[3] * k).max(0.0),
        )
            .into(),
    )
}

/// The size `window` is laid out at: what it was last asked to be, before it draws it.
pub fn laid_size(window: &Window) -> smithay::utils::Size<f64, Logical> {
    let asked = window
        .toplevel()
        .and_then(|t| t.with_pending_state(|s| s.size))
        .filter(|s| s.w > 0 && s.h > 0);
    asked.unwrap_or(window.geometry().size).to_f64()
}

/// `window` drawn into `rect` (screen, logical) as it morphs: its buffer covering the rectangle
/// around its middle, cut to it.
pub fn morphed_elements<R>(
    renderer: &mut R,
    window: &Window,
    rect: Rectangle<f64, Logical>,
    scale: f64,
    alpha: f32,
) -> Vec<ShellElement<R>>
where
    R: crate::bake::Bake,
{
    let geometry = window.geometry().to_f64();
    if geometry.size.w <= 0.0 || geometry.size.h <= 0.0 {
        return Vec::new();
    }
    let k = (rect.size.w / geometry.size.w).max(rect.size.h / geometry.size.h);
    let content = rect.loc
        + (rect.size - geometry.size.upscale(k))
            .downscale(2.0)
            .to_point();
    let origin = (content - geometry.loc.upscale(k)).to_physical_precise_round(scale);
    let crop = rect.to_physical_precise_round(scale);
    window
        .render_elements::<WaylandSurfaceRenderElement<R>>(
            renderer,
            origin,
            Scale::from(scale),
            alpha,
        )
        .into_iter()
        .filter_map(|e| {
            CropRenderElement::from_element(
                RescaleRenderElement::from_element(e, origin, k),
                scale,
                crop,
            )
        })
        .map(ShellElement::Morphed)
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
        kept.extend(with_states(root, |states| {
            take_one(states, Point::default(), copy)
        }));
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
    let pixels = if copy {
        state.buffer().and_then(|b| copy_shm(b))
    } else {
        None
    };
    Some(Kept {
        offset: at + view.offset.to_f64(),
        state,
        pixels,
        id: Id::new(),
    })
}

fn copy_shm(buffer: &WlBuffer) -> Option<PixmanTexture> {
    with_buffer_contents(buffer, |ptr, len, data| {
        let format = FormatCode::try_from(shm_format_to_fourcc(data.format)?).ok()?;
        if len < (data.offset + data.stride * data.height) as usize {
            return None;
        }
        let (w, h) = (data.width as usize, data.height as usize);
        // Safety: read only here, within the pool's mapping checked above.
        let from = unsafe {
            Image::from_raw_mut(
                format,
                w,
                h,
                ptr.offset(data.offset as isize) as *mut u32,
                data.stride as usize,
                false,
            )
        }
        .ok()?;
        let mut to = Image::new(format, w, h, false).ok()?;
        to.composite32(
            Operation::Src,
            &from,
            None,
            (0, 0),
            (0, 0),
            (0, 0),
            (w as i32, h as i32),
        );
        Some(PixmanTexture::from(to))
    })
    .ok()
    .flatten()
}

/// Where a window late to draw its new size is drawn, and what shows there.
pub type Late<R> = (Rectangle<f64, Logical>, Vec<ShellElement<R>>);

impl Subline {
    /// A window's surface goes: if its toplevel is still there (its client went at once), its
    /// last picture is taken now, while the surface still has it.
    pub fn window_surface_gone(&mut self, surface: &WlSurface) {
        let Some(window) = self.window_for_surface(surface) else {
            return;
        };
        if self.drawn_grid(&window).is_none() {
            return;
        }
        let kept = take(surface, !self.caps.shader);
        self.window_fades.kept.push((window, kept));
    }

    /// What `window`, about to be closed, leaves where it is drawn: on the display showing its
    /// grid (a dialog's, its parent's), over the top bar if it was. Placed once the windows are laid
    /// out without it.
    pub fn window_ghost(&mut self, window: &Window) -> Option<(usize, Ghost)> {
        let kept = self
            .window_fades
            .kept
            .iter()
            .position(|(w, _)| w == window)
            .map(|i| self.window_fades.kept.remove(i).1);
        let display = self.display_of_grid(self.drawn_grid(window)?)?;
        let front = self.fullscreen_in_front(display).contains(window);
        let (rect, shift, zoom) = self.with_display_at(display, |s| {
            Some((
                s.tile_rect(window)?,
                s.tile_shift(&window.into()),
                s.desk().scene.camera.zoom(s.frame),
            ))
        })?;
        let rect = self
            .window_fades
            .morphed(
                window,
                Rectangle::new(rect.loc + shift, rect.size),
                Instant::now(),
            )
            .unwrap_or(Rectangle::new(rect.loc + shift, rect.size));
        let surfaces = kept
            .unwrap_or_else(|| take(window.toplevel().unwrap().wl_surface(), !self.caps.shader));
        let mut reveal = Reveal::at(self.window_fades.shown(window, Instant::now()));
        reveal.aim(false, Instant::now(), self.recognizer.config.spring_omega);
        self.window_fades.appearing.retain(|(w, _)| w != window);
        let output = self.displays.list[display].output.clone();
        self.window_fades.morphing.retain(|t| &t.window != window);
        self.window_fades.resizing.retain(|r| &r.window != window);
        Some((
            display,
            Ghost {
                output,
                rect,
                zoom,
                inset: window.geometry().loc.to_f64(),
                base: Point::default(),
                surfaces,
                reveal,
                front,
            },
        ))
    }

    /// The ghost of a closed window starts to fade, following the view from where it is now.
    pub fn window_ghost_placed(&mut self, (display, mut ghost): (usize, Ghost)) {
        let Some(desk) = self.displays.list.get(display).map(|d| &d.desk) else {
            return;
        };
        let now = Instant::now();
        ghost.base = (
            desk.scene.motion.0.value(now).round(),
            desk.scene.motion.1.value(now).round(),
        )
            .into();
        self.window_fades.closing.push(ghost);
        self.request_redraw();
    }

    /// `window` was asked a new size: it morphs to it if it is late to draw it. Reduce motion
    /// leaves it as it is, and one not drawn yet or morphing already has nothing to morph from.
    pub fn window_resized(&mut self, window: &Window) {
        if crate::motion::reduced()
            || self.window_fades.morphs(window)
            || self.window_fades.waits(window)
            || window.geometry().is_empty()
        {
            return;
        }
        self.window_fades
            .asked(window, Instant::now(), self.recognizer.config.spring_omega);
        let _ = self
            .loop_handle
            .insert_source(Timer::from_duration(LATE), |_, _, state| {
                state.request_redraw();
                TimeoutAction::Drop
            });
    }

    /// `window` is about to go fullscreen or back: it morphs from where it is drawn now, on the
    /// display showing its grid. Reduce motion leaves it to jump.
    pub fn window_morph(&mut self, window: &Window) {
        if crate::motion::reduced() {
            return;
        }
        let Some(display) = self
            .drawn_grid(window)
            .and_then(|g| self.display_of_grid(g))
        else {
            return;
        };
        let front = self.fullscreen_in_front(display).contains(window);
        let drawn = self.with_display_at(display, |s| match front {
            true => s.space.element_geometry(window).map(|g| g.to_f64()),
            false => Some(Rectangle::new(
                s.tile_rect(window)?.loc + s.tile_shift(&window.into()),
                s.tile_rect(window)?.size,
            )),
        });
        let Some(drawn) = drawn else { return };
        let now = Instant::now();
        let from = self
            .window_fades
            .morphed(window, drawn, now)
            .unwrap_or(drawn);
        let mut reveal = Reveal::at(0.0);
        reveal.aim(true, now, self.recognizer.config.spring_omega);
        self.window_fades.morphing.retain(|t| &t.window != window);
        self.window_fades.morphing.push(Morph {
            window: window.clone(),
            from,
            reveal,
        });
        self.request_redraw();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// tests/random.rs found it: a window that morphed growing (drawn 200 high, laid out 900) and
    /// was then laid out 100 high went to a height below nothing on its way back.
    #[test]
    fn a_window_laid_out_smaller_mid_morph_is_no_smaller_than_nothing() {
        let laid = Rectangle::new((0.0, 0.0).into(), (400.0, 100.0).into());
        let off = [0.0, 0.0, -100.0, -700.0];
        let rect = morph_rect(laid, off, 0.3);
        assert_eq!((rect.size.w, rect.size.h), (370.0, 0.0));
        let back = morph_rect(laid, [0.0, 0.0, 0.0, 100.0], 0.5);
        assert_eq!(back.size.h, 150.0);
    }
}
