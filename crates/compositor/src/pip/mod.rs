//! Picture in picture: windows out of the grids, each floating in a corner of its display over
//! the windows and under the shell, staying there whatever the cell view does. Rules (the
//! browsers' own and `[pip] rules`) or a hand make a window one. The app's move and resize
//! requests, two fingers and a flick past an edge move it; it follows and then springs.

mod draw;
mod grab;
mod place;
mod touch;

use std::time::Instant;

use smithay::{
    desktop::{Window, WindowSurfaceType},
    output::Output,
    reexports::{
        wayland_protocols::xdg::shell::server::xdg_toplevel,
        wayland_server::protocol::wl_surface::WlSurface,
    },
    utils::{Logical, Point, Rectangle},
    wayland::{compositor::with_states, shell::xdg::SurfaceCachedState},
};
use subline_ipc::View;
use subline_motion::{Motion, SETTLED_PX, Slide};

pub use place::{Bounds, Corner, Side};

use crate::state::{Subline, parent_of};

#[derive(Default)]
pub struct Pip {
    /// The one in front last.
    entries: Vec<Entry>,
    /// Keys go to it, until a press elsewhere or the focus moving.
    pub keys: Option<Window>,
    fingers: Vec<touch::Finger>,
    pinch: Option<touch::Pinch>,
}

/// How far in from the display's side a put away one is taken by a finger: the overview's
/// least for a button.
const STASHED_REACH_MM: f64 = 9.0;

pub struct Entry {
    pub window: Window,
    pub output: Output,
    /// The corner it rests in, or the nearest to where it rests free.
    pub corner: Corner,
    /// Where it rests when it is not snapped to its corner, as `Bounds::rest` takes it.
    free: Option<(f64, f64)>,
    pub stashed: Option<Side>,
    /// Told it is suspended and sent no frame callbacks while put away.
    paused: bool,
    /// What the app was last asked for; none until its first buffer says its shape.
    pub size: Option<(i32, i32)>,
    /// The size drawn, and how far it is drawn from where it rests.
    w: Slide,
    h: Slide,
    x: Motion,
    y: Motion,
    /// A finger or the pointer has it.
    held: bool,
}

/// A rule made the window picture in picture once; rules leave it alone from then on.
struct Picked;

impl Pip {
    pub fn windows(&self) -> impl Iterator<Item = &Window> {
        self.entries.iter().map(|e| &e.window)
    }

    pub fn has(&self, window: &Window) -> bool {
        self.entries.iter().any(|e| &e.window == window)
    }

    fn get(&self, window: &Window) -> Option<&Entry> {
        self.entries.iter().find(|e| &e.window == window)
    }

    fn get_mut(&mut self, window: &Window) -> Option<&mut Entry> {
        self.entries.iter_mut().find(|e| &e.window == window)
    }

    pub fn animating(&self) -> bool {
        !self.fingers.is_empty()
            || self.entries.iter().any(|e| {
                e.held
                    || e.x.is_moving()
                    || e.y.is_moving()
                    || e.w.motion.is_moving()
                    || e.h.motion.is_moving()
            })
    }
}

pub(crate) fn limits(window: &Window) -> ((i32, i32), (i32, i32)) {
    with_states(window.toplevel().unwrap().wl_surface(), |states| {
        let mut cached = states.cached_state.get::<SurfaceCachedState>();
        let c = cached.current();
        ((c.min_size.w, c.min_size.h), (c.max_size.w, c.max_size.h))
    })
}

fn names(window: &Window) -> (String, String) {
    (
        crate::state::window_app_id(window).unwrap_or_default(),
        crate::state::window_title(window).unwrap_or_default(),
    )
}

impl Subline {
    /// Where windows of display `output` may rest.
    pub fn pip_bounds(&self, output: &Output) -> Option<Bounds> {
        let view = self.space.output_geometry(output)?;
        let a = self.insets_of(output).area(view.size.w, view.size.h);
        let mm = self.px_per_mm(output);
        Some(Bounds {
            view: (view.size.w as f64, view.size.h as f64),
            area: subline_geom::Rect::new(a.x as f64, a.y as f64, a.w as f64, a.h as f64),
            margin: self.settings.number("pip.margin"),
            tab: mm * self.settings.number("pip.tab_mm"),
        })
    }

    /// Where `e` is drawn now, from its display's corner.
    fn pip_drawn(&self, e: &Entry, now: Instant) -> Option<Rectangle<f64, Logical>> {
        e.size?;
        let bounds = self.pip_bounds(&e.output)?;
        let size = (e.w.value(now), e.h.value(now));
        let (x, y) = bounds.rest(e.corner, e.free, e.stashed, size);
        Some(Rectangle::new(
            (x + e.x.value(now), y + e.y.value(now)).into(),
            size.into(),
        ))
    }

    /// Where `e` is drawn in the space.
    fn pip_drawn_in_space(&self, e: &Entry, now: Instant) -> Option<Rectangle<f64, Logical>> {
        let view = self.space.output_geometry(&e.output)?;
        let mut rect = self.pip_drawn(e, now)?;
        rect.loc += view.loc.to_f64();
        Some(rect)
    }

    /// How much display `output` shows of its picture in picture: all over the cell view and home
    /// (an empty cell's too), less as its camera draws back from the cell view to the overview.
    pub fn pip_alpha(&self, output: &Output) -> f32 {
        let Some(desk) = self.displays.get(output).map(|d| &d.desk) else {
            return 0.0;
        };
        let now = self.frame;
        let far = self.overview_zoom();
        let near = if far < 1.0 {
            ((desk.scene.camera.view_zoom(now) - far) / (1.0 - far)).clamp(0.0, 1.0)
        } else {
            1.0
        };
        (1.0 - desk.scene.camera.presence(now).clamp(0.0, 1.0) * (1.0 - near)) as f32
    }

    /// Its picture in picture takes fingers and the pointer: shown whole, nothing modal up.
    fn pip_live(&self, output: &Output) -> bool {
        self.modal().is_none()
            && self
                .displays
                .get(output)
                .is_some_and(|d| d.desk.shell.view != View::Overview)
            && self.pip_alpha(output) > 0.99
    }

    /// The window drawn at `pos`, front first, while it takes input.
    pub fn pip_at(&self, pos: Point<f64, Logical>) -> Option<Window> {
        let now = self.frame;
        self.pip
            .entries
            .iter()
            .rev()
            .find(|e| {
                self.pip_live(&e.output)
                    && self
                        .pip_drawn_in_space(e, now)
                        .is_some_and(|r| self.pip_reach(e, r).contains(pos))
            })
            .map(|e| e.window.clone())
    }

    /// Where a finger takes it: one put away is taken a finger's width in from its tab, which
    /// is narrower than the edge's band beside it.
    fn pip_reach(&self, e: &Entry, drawn: Rectangle<f64, Logical>) -> Rectangle<f64, Logical> {
        if e.stashed.is_none() {
            return drawn;
        }
        let more = (self.px_per_mm(&e.output) * STASHED_REACH_MM
            - drawn
                .size
                .w
                .min(self.px_per_mm(&e.output) * self.settings.number("pip.tab_mm")))
        .max(0.0);
        Rectangle::new(
            (drawn.loc.x - more, drawn.loc.y).into(),
            (drawn.size.w + 2.0 * more, drawn.size.h).into(),
        )
    }

    /// The client surface of a picture in picture at `pos`, and its origin as this point sees
    /// it through the window's scale. Nothing over one put away: its tab is the shell's.
    pub fn pip_surface_under(
        &self,
        pos: Point<f64, Logical>,
    ) -> Option<(WlSurface, Point<f64, Logical>)> {
        let window = self.pip_at(pos)?;
        let e = self.pip.get(&window)?;
        if e.stashed.is_some() {
            return None;
        }
        let drawn = self.pip_drawn_in_space(e, self.frame)?;
        let geo = window.geometry();
        if geo.is_empty() {
            return None;
        }
        let (sx, sy) = (
            drawn.size.w / geo.size.w as f64,
            drawn.size.h / geo.size.h as f64,
        );
        let local = Point::from(((pos.x - drawn.loc.x) / sx, (pos.y - drawn.loc.y) / sy))
            + geo.loc.to_f64();
        let (surface, at) = window.surface_under(local, WindowSurfaceType::ALL)?;
        Some((surface, pos - (local - at.to_f64())))
    }

    /// Rules have their say on a window's first commit (true: it is picture in picture now)
    /// and whenever its title or app_id changes later, once.
    pub fn pip_rules_check(&mut self, window: &Window) -> bool {
        if self.pip.has(window)
            || parent_of(window).is_some()
            || window.user_data().get::<Picked>().is_some()
        {
            return false;
        }
        let (app_id, title) = names(window);
        if !subline_config::pip::picks(&self.settings.pip_rules, &app_id, &title) {
            return false;
        }
        window.user_data().insert_if_missing_threadsafe(|| Picked);
        tracing::info!(app_id, title, "picture in picture by a rule");
        self.pip_make(window);
        true
    }

    /// A toplevel's title or app_id changed.
    pub fn pip_named(&mut self, surface: &WlSurface) {
        let Some(window) = self.window_for_surface(surface) else {
            return;
        };
        if window.toplevel().unwrap().is_initial_configure_sent() {
            self.pip_rules_check(&window);
        }
    }

    /// `window` floats from where it is (a tile, or nowhere yet) to a free corner of its display.
    fn pip_make(&mut self, window: &Window) {
        let now = Instant::now();
        let omega = self.recognizer.config.spring_omega;
        let Some(output) = self
            .output_of(window)
            .or_else(|| self.current_output().cloned())
        else {
            return;
        };
        let was = self
            .space
            .element_geometry(window)
            .zip(self.space.output_geometry(&output))
            .map(|(g, v)| {
                let mut g = g.to_f64();
                g.loc -= v.loc.to_f64();
                g
            });
        self.fullscreen_forget(window);
        self.remove_window_anywhere(window);
        self.drawer_drop(window);
        let taken: Vec<Corner> = self
            .pip
            .entries
            .iter()
            .filter(|e| e.output == output && e.stashed.is_none())
            .map(|e| e.corner)
            .collect();
        let corner = Corner::ORDER
            .into_iter()
            .find(|c| !taken.contains(c))
            .unwrap_or(Corner::BottomRight);
        let mut e = Entry {
            window: window.clone(),
            output: output.clone(),
            corner,
            free: None,
            stashed: None,
            paused: false,
            size: None,
            w: Slide::at(0.0),
            h: Slide::at(0.0),
            x: Motion::Still,
            y: Motion::Still,
            held: false,
        };
        if let (Some(was), Some(bounds)) = (
            was.filter(|_| !window.geometry().is_empty()),
            self.pip_bounds(&output),
        ) {
            let (min, max) = limits(window);
            let aspect = if min.0 > 0 && min.1 > 0 {
                min.0 as f64 / min.1 as f64
            } else {
                16.0 / 9.0
            };
            let w = bounds.first_width(aspect, min, max);
            let size = (w.round() as i32, (w / aspect).round() as i32);
            e.size = Some(size);
            e.w = Slide::at(size.0 as f64);
            e.h = Slide::at(size.1 as f64);
            e.w.hold(was.size.w);
            e.h.hold(was.size.h);
            e.w.motion.release(0.0, now, omega);
            e.h.motion.release(0.0, now, omega);
            let (rx, ry) = bounds.rest(corner, None, None, (was.size.w, was.size.h));
            e.x = Motion::Drag {
                offset: was.loc.x - rx,
            };
            e.y = Motion::Drag {
                offset: was.loc.y - ry,
            };
            e.x.release(0.0, now, omega);
            e.y.release(0.0, now, omega);
        }
        self.pip.entries.push(e);
        let toplevel = window.toplevel().unwrap();
        toplevel.with_pending_state(|state| {
            state.size = None;
            for s in [
                xdg_toplevel::State::TiledLeft,
                xdg_toplevel::State::TiledRight,
                xdg_toplevel::State::TiledTop,
                xdg_toplevel::State::TiledBottom,
                xdg_toplevel::State::Fullscreen,
                xdg_toplevel::State::Activated,
            ] {
                state.states.unset(s);
            }
        });
        self.pip_configure(window);
        self.pip_scale(window, &output);
        self.shell_changed();
        self.relayout();
    }

    /// Asks the app for the size it was given, if it was.
    fn pip_configure(&self, window: &Window) {
        let toplevel = window.toplevel().unwrap();
        if let Some((w, h)) = self.pip.get(window).and_then(|e| e.size) {
            toplevel.with_pending_state(|state| state.size = Some((w, h).into()));
        }
        if toplevel.is_initial_configure_sent() {
            toplevel.send_pending_configure();
        }
    }

    fn pip_scale(&self, window: &Window, output: &Output) {
        let scale = output.current_scale().fractional_scale();
        window.with_surfaces(|_, states| {
            smithay::wayland::fractional_scale::with_fractional_scale(states, |f| {
                f.set_preferred_scale(scale)
            })
        });
    }

    /// A picture in picture window committed: its first buffer gives its shape and so its
    /// size; a later one of another shape draws it that shape.
    pub fn pip_commit(&mut self, window: &Window) {
        let geo = window.geometry();
        if geo.is_empty() || !self.pip.has(window) {
            return;
        }
        let now = Instant::now();
        let omega = self.recognizer.config.spring_omega;
        let (min, max) = limits(window);
        let aspect = geo.size.w as f64 / geo.size.h as f64;
        let Some(bounds) = self
            .pip
            .get(window)
            .and_then(|e| self.pip_bounds(&e.output))
        else {
            return;
        };
        let e = self.pip.get_mut(window).unwrap();
        if e.size.is_none() {
            let w = bounds.first_width(aspect, min, max);
            let size = (w.round() as i32, (w / aspect).round() as i32);
            e.size = Some(size);
            e.w = Slide::at(size.0 as f64);
            e.h = Slide::at(size.1 as f64);
            if size != (geo.size.w, geo.size.h) {
                self.pip_configure(window);
            }
            self.pip_place();
            return;
        }
        let tall = e.w.target / aspect;
        if !e.held && (e.h.target - tall).abs() > 0.5 {
            e.h.aim(tall, now, omega);
        }
    }

    /// Tells the app its window is suspended (it may stop drawing), or not any more.
    fn pip_suspend(&self, window: &Window, suspended: bool) {
        let toplevel = window.toplevel().unwrap();
        let changed = toplevel.with_pending_state(|state| {
            if suspended {
                state.states.set(xdg_toplevel::State::Suspended)
            } else {
                state.states.unset(xdg_toplevel::State::Suspended)
            }
        });
        if changed && toplevel.is_initial_configure_sent() {
            toplevel.send_pending_configure();
        }
    }

    /// Each window put away draws no more, if the settings say so; one brought out draws again.
    pub fn pip_pause_follow(&mut self) {
        let pause = self.settings.flag("pip.stash_pause");
        let mut changed = Vec::new();
        for e in &mut self.pip.entries {
            let want = pause && e.stashed.is_some();
            if e.paused != want {
                e.paused = want;
                changed.push((e.window.clone(), want));
            }
        }
        for (window, paused) in changed {
            tracing::debug!(paused, "picture in picture drawing");
            self.pip_suspend(&window, paused);
        }
    }

    /// Put away, it is sent no frame callbacks.
    pub fn pip_paused(&self, window: &Window) -> bool {
        self.pip.get(window).is_some_and(|e| e.paused)
    }

    fn pip_forget(&mut self, window: &Window) {
        if self.pip.keys.as_ref() == Some(window) {
            self.pip.keys = None;
            self.keyboard_focus_update();
        }
        self.pip.fingers.retain(|f| &f.window != window);
        if self.pip.pinch.as_ref().is_some_and(|p| &p.window == window) {
            self.pip.pinch = None;
        }
    }

    /// The app's window went: true if it was picture in picture.
    pub fn pip_gone(&mut self, surface: &WlSurface) -> bool {
        let Some(window) = self
            .pip
            .windows()
            .find(|w| w.toplevel().unwrap().wl_surface() == surface)
            .cloned()
        else {
            return false;
        };
        self.pip.entries.retain(|e| e.window != window);
        self.pip_forget(&window);
        self.space.unmap_elem(&window);
        self.emit(subline_ipc::Event::WindowClosed {
            id: crate::state::window_id(&window),
        });
        match self.pip_owner(&window) {
            Some(owner) => self.go_to_window(&owner),
            None => self.relayout(),
        }
        true
    }

    /// The window of `pip`'s app that had the keyboard last: of its client, else of its app_id.
    fn pip_owner(&self, pip: &Window) -> Option<Window> {
        use smithay::reexports::wayland_server::Resource;
        let client = pip
            .toplevel()
            .unwrap()
            .wl_surface()
            .client()
            .map(|c| c.id());
        let app_id = names(pip).0;
        let all: Vec<Window> = self
            .grids
            .windows()
            .filter(|w| parent_of(w).is_none())
            .cloned()
            .collect();
        let recent = crate::switcher::by_recent(self.switcher.recent(), &all);
        let same_client = |w: &&Window| {
            client.is_some()
                && w.toplevel().unwrap().wl_surface().client().map(|c| c.id()) == client
        };
        recent
            .iter()
            .find(same_client)
            .or_else(|| {
                recent
                    .iter()
                    .find(|w| !app_id.is_empty() && names(w).0 == app_id)
            })
            .cloned()
    }

    /// Keys to `window` (a picture in picture), or back to the cell view; whether that changed.
    pub fn pip_take_keys(&mut self, window: Option<Window>) -> bool {
        if self.pip.keys == window {
            return false;
        }
        self.pip.keys = window;
        true
    }

    pub fn pip_keys_surface(&self) -> Option<WlSurface> {
        self.pip
            .keys
            .as_ref()
            .map(|w| w.toplevel().unwrap().wl_surface().clone())
    }

    /// Each window where it is drawn, in front of every other window; one whose display went
    /// moves to the keyboard's, in the same corner.
    pub fn pip_place(&mut self) {
        if self.pip.entries.is_empty() {
            return;
        }
        let fallback = self
            .keyboard_index()
            .or(Some(0))
            .and_then(|i| self.displays.list.get(i))
            .map(|d| d.output.clone());
        let mut moved = Vec::new();
        for e in &mut self.pip.entries {
            if self.displays.index(&e.output).is_none()
                && let Some(to) = &fallback
            {
                e.output = to.clone();
                e.stashed = None;
                e.x = Motion::Still;
                e.y = Motion::Still;
                moved.push((e.window.clone(), to.clone()));
            }
        }
        if !moved.is_empty() {
            self.pip_pause_follow();
        }
        for (window, output) in moved {
            self.pip_scale(&window, &output);
        }
        let now = self.frame;
        let placed: Vec<(Window, Point<i32, Logical>)> = self
            .pip
            .entries
            .iter()
            .filter_map(|e| {
                Some((
                    e.window.clone(),
                    self.pip_drawn_in_space(e, now)
                        .map(|r| r.loc.to_i32_round())
                        .or_else(|| Some(self.space.output_geometry(&e.output)?.loc))?,
                ))
            })
            .collect();
        for (window, at) in placed {
            self.space.map_element(window.clone(), at, false);
            self.space.raise_element(&window, false);
        }
    }

    /// The motion of the windows let go, once a frame.
    pub fn pip_tick(&mut self, now: Instant) {
        if self.pip.entries.is_empty() {
            return;
        }
        for e in &mut self.pip.entries {
            e.x.tick(now, SETTLED_PX);
            e.y.tick(now, SETTLED_PX);
            e.w.settled(now, SETTLED_PX);
            e.h.settled(now, SETTLED_PX);
        }
        self.pip_place();
    }

    /// Holds `window` with its top left corner at `loc` of its display, at `size` or the size it
    /// has.
    fn pip_hold(&mut self, window: &Window, loc: (f64, f64), size: Option<(f64, f64)>) {
        let now = self.frame;
        let Some(bounds) = self
            .pip
            .get(window)
            .and_then(|e| self.pip_bounds(&e.output))
        else {
            return;
        };
        let Some(e) = self.pip.get_mut(window) else {
            return;
        };
        e.held = true;
        let (w, h) = size.unwrap_or((e.w.value(now), e.h.value(now)));
        e.w.hold(w);
        e.h.hold(h);
        let (rx, ry) = bounds.rest(e.corner, e.free, e.stashed, (w, h));
        e.x = Motion::Drag { offset: loc.0 - rx };
        e.y = Motion::Drag { offset: loc.1 - ry };
        self.pip_place();
        self.request_redraw();
    }

    /// Lets `window` go at `velocity` (px/s): to the corner of the quarter it is thrown into,
    /// or (not snapping) where that throw takes it, or put away past an edge. A new `size` is
    /// asked of the app.
    fn pip_release(&mut self, window: &Window, velocity: (f64, f64), size: Option<(f64, f64)>) {
        let now = self.frame;
        let omega = self.recognizer.config.spring_omega;
        let decel = self.recognizer.config.projection_decel_s;
        let snap = self.settings.flag("pip.snap");
        let Some(drawn) = self.pip.get(window).and_then(|e| self.pip_drawn(e, now)) else {
            return;
        };
        let Some(bounds) = self
            .pip
            .get(window)
            .and_then(|e| self.pip_bounds(&e.output))
        else {
            return;
        };
        let thrown = (
            drawn.loc.x + velocity.0 * decel,
            drawn.loc.y + velocity.1 * decel,
        );
        let middle = (thrown.0 + drawn.size.w / 2.0, thrown.1 + drawn.size.h / 2.0);
        let (corner, stashed) = bounds.landing(middle);
        let resting = size.unwrap_or((drawn.size.w, drawn.size.h));
        let Some(e) = self.pip.get_mut(window) else {
            return;
        };
        e.held = false;
        e.corner = match stashed {
            Some(side) => Corner::of(side == Side::Right, corner.bottom()),
            None => corner,
        };
        e.free = (!snap).then(|| {
            let (fx, fy) = bounds.free_at(thrown, resting);
            match stashed {
                Some(side) => ((side == Side::Right) as u8 as f64, fy),
                None => (fx, fy),
            }
        });
        e.stashed = stashed;
        if let Some((w, h)) = size {
            e.size = Some((w.round() as i32, h.round() as i32));
            e.w.target = w;
            e.h.target = h;
            e.w.motion = Motion::Drag {
                offset: drawn.size.w - w,
            };
            e.h.motion = Motion::Drag {
                offset: drawn.size.h - h,
            };
        }
        e.w.motion.release(0.0, now, omega);
        e.h.motion.release(0.0, now, omega);
        let (rx, ry) = bounds.rest(e.corner, e.free, e.stashed, (drawn.size.w, drawn.size.h));
        e.x = Motion::Drag {
            offset: drawn.loc.x - rx,
        };
        e.y = Motion::Drag {
            offset: drawn.loc.y - ry,
        };
        e.x.release(velocity.0, now, omega);
        e.y.release(velocity.1, now, omega);
        tracing::debug!(corner = e.corner.name(), free = ?e.free, stashed = ?e.stashed.map(Side::name), "picture in picture let go");
        if size.is_some() {
            self.pip_configure(window);
        }
        self.pip_pause_follow();
        self.request_redraw();
    }

    /// Out from past the edge to its corner.
    fn pip_unstash(&mut self, window: &Window) {
        let now = self.frame;
        let omega = self.recognizer.config.spring_omega;
        let Some(drawn) = self.pip.get(window).and_then(|e| self.pip_drawn(e, now)) else {
            return;
        };
        let Some(bounds) = self
            .pip
            .get(window)
            .and_then(|e| self.pip_bounds(&e.output))
        else {
            return;
        };
        let Some(e) = self.pip.get_mut(window) else {
            return;
        };
        e.held = false;
        e.stashed = None;
        e.w.motion.release(0.0, now, omega);
        e.h.motion.release(0.0, now, omega);
        let (rx, ry) = bounds.rest(e.corner, e.free, None, (drawn.size.w, drawn.size.h));
        e.x = Motion::Drag {
            offset: drawn.loc.x - rx,
        };
        e.y = Motion::Drag {
            offset: drawn.loc.y - ry,
        };
        e.x.release(0.0, now, omega);
        e.y.release(0.0, now, omega);
        self.pip_pause_follow();
        self.request_redraw();
    }

    /// A click on the tab of a window put away brings it out, and goes no further.
    pub fn pip_tab_click(&mut self, pos: Point<f64, Logical>) -> bool {
        let Some(window) = self
            .pip_at(pos)
            .filter(|w| self.pip.get(w).is_some_and(|e| e.stashed.is_some()))
        else {
            return false;
        };
        self.pip_unstash(&window);
        true
    }

    /// What IPC tells of each window.
    pub fn pip_state(&self) -> Vec<subline_ipc::PipState> {
        let now = self.frame;
        let rect = |r: Rectangle<f64, Logical>| {
            [
                r.loc.x.round() as i32,
                r.loc.y.round() as i32,
                r.size.w.round() as i32,
                r.size.h.round() as i32,
            ]
        };
        self.pip
            .entries
            .iter()
            .map(|e| {
                let drawn = self.pip_drawn(e, now);
                let rest = self.pip_bounds(&e.output).map(|b| {
                    let size = (e.w.target, e.h.target);
                    let (x, y) = b.rest(e.corner, e.free, e.stashed, size);
                    Rectangle::new((x, y).into(), size.into())
                });
                let (min, max) = limits(&e.window);
                subline_ipc::PipState {
                    window: crate::ipc::ipc_window(&e.window),
                    display: e.output.name(),
                    rect: drawn.map_or([0; 4], rect),
                    rest: rest.map_or([0; 4], rect),
                    corner: e.corner.name().to_owned(),
                    stashed: e.stashed.map(|s| s.name().to_owned()),
                    paused: e.paused,
                    size: e.size.map_or([0, 0], |(w, h)| [w, h]),
                    min: [min.0, min.1],
                    max: [max.0, max.1],
                    keys: self.pip.keys.as_ref() == Some(&e.window),
                    moving: e.held
                        || e.x.is_moving()
                        || e.y.is_moving()
                        || e.w.motion.is_moving()
                        || e.h.motion.is_moving(),
                }
            })
            .collect()
    }

    /// What `verify_invariants` finds wrong.
    #[cfg(debug_assertions)]
    pub fn pip_broken(&self) -> Vec<String> {
        let mut broken = Vec::new();
        for (i, e) in self.pip.entries.iter().enumerate() {
            let id = crate::state::window_id(&e.window);
            if self.pip.entries[..i].iter().any(|o| o.window == e.window) {
                broken.push(format!("window {id} picture in picture twice"));
            }
            if self.grid_of_window(&e.window).is_some() {
                broken.push(format!("window {id} both picture in picture and in a grid"));
            }
            if self.dialogs.contains(&e.window) || self.fullscreen.contains(&e.window) {
                broken.push(format!(
                    "window {id} both picture in picture and a dialog or fullscreen"
                ));
            }
        }
        if let Some(keys) = &self.pip.keys
            && !self.pip.has(keys)
        {
            broken.push(format!(
                "keys to window {}, which is not picture in picture",
                crate::state::window_id(keys)
            ));
        }
        broken
    }
}
