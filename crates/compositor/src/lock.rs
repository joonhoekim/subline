//! The session locked by a client (ext-session-lock): each display shows only its lock surface,
//! black until it has one, and all input goes to them. The lock holds until the client unlocks;
//! a client that goes without unlocking leaves the screen locked, for another to take over.

use smithay::{
    backend::{
        input::InputTime,
        renderer::element::{
            Kind,
            solid::{SolidColorBuffer, SolidColorRenderElement},
            surface::{WaylandSurfaceRenderElement, render_elements_from_surface_tree},
            utils::RescaleRenderElement,
        },
    },
    output::Output,
    reexports::{
        wayland_protocols::ext::session_lock::v1::server::ext_session_lock_v1::ExtSessionLockV1,
        wayland_server::{Resource, protocol::wl_surface::WlSurface},
    },
    utils::{Logical, Point, SERIAL_COUNTER, Scale},
    wayland::{
        compositor::{send_surface_state, with_states},
        fractional_scale::with_fractional_scale,
        session_lock::{LockSurface, SessionLocker},
    },
};

use crate::{render::ShellElement, state::Subline};

#[derive(Default)]
pub struct Lock {
    pub locked: bool,
    /// The client holding the lock; a dead one may be replaced.
    owner: Option<ExtSessionLockV1>,
    /// Told once every display has shown a locked frame.
    pending: Option<SessionLocker>,
    /// Displays with a locked frame on its way to the screen.
    queued: Vec<Output>,
    /// Displays that showed one.
    drawn: Vec<Output>,
    surfaces: Vec<(Output, LockSurface)>,
    black: SolidColorBuffer,
}

impl Subline {
    /// A client asks to lock. One alive holding the lock already keeps it.
    pub fn lock_request(&mut self, locker: SessionLocker) {
        if self.lock_held() {
            return;
        }
        let relock = self.lock.locked;
        tracing::info!(relock, "session locked");
        if !relock {
            self.touch_cancel_all();
        }
        self.lock.locked = true;
        self.lock.owner = Some(locker.ext_session_lock().clone());
        self.lock.surfaces.retain(|(_, s)| s.alive());
        self.lock.queued.clear();
        self.lock.drawn.clear();
        self.lock.pending = Some(locker);
        if relock || self.displays.list.is_empty() || self.power.display_off {
            self.lock_confirm();
        }
        self.seat.get_touch().unwrap().cancel(self);
        self.request_redraw();
        self.relayout();
        // relayout gives the keyboard out only while there are displays.
        self.keyboard_focus_update();
        self.pointer_reset();
    }

    /// The pointer lets go of what it held and goes by what is under it now, whether the cursor
    /// shows or not: no app keeps it past a lock.
    fn pointer_reset(&mut self) {
        let pointer = self.seat.get_pointer().unwrap();
        let time = InputTime::from_micros(self.start_time.elapsed().as_micros() as u64);
        pointer.unset_grab(self, SERIAL_COUNTER.next_serial(), time);
        self.pointer_retarget();
    }

    /// Locked by a client that is still there.
    pub fn lock_held(&self) -> bool {
        self.lock.locked && self.lock.owner.as_ref().is_some_and(|o| o.is_alive())
    }

    fn lock_confirm(&mut self) {
        if let Some(locker) = self.lock.pending.take() {
            locker.lock();
        }
    }

    pub fn unlock(&mut self) {
        tracing::info!("session unlocked");
        self.lock = Lock::default();
        self.request_redraw();
        self.relayout();
        self.keyboard_focus_update();
        self.pointer_reset();
    }

    pub fn lock_surface_added(&mut self, surface: LockSurface, output: Output) {
        if !self.lock.locked {
            return;
        }
        let scale = output.current_scale();
        let wl = surface.wl_surface();
        output.enter(wl);
        with_states(wl, |states| {
            send_surface_state(wl, states, scale.integer_scale(), output.current_transform());
            with_fractional_scale(states, |f| f.set_preferred_scale(scale.fractional_scale()));
        });
        self.lock.surfaces.retain(|(o, s)| s.alive() && *o != output);
        self.lock.surfaces.push((output, surface));
        self.lock_configure();
        self.request_redraw();
        self.keyboard_focus_update();
    }

    /// Each lock surface the size of its display.
    pub fn lock_configure(&mut self) {
        for (output, surface) in &self.lock.surfaces {
            let Some(view) = self.space.output_geometry(output) else { continue };
            surface.with_pending_state(|state| state.size = Some((view.size.w.max(1) as u32, view.size.h.max(1) as u32).into()));
            surface.send_configure();
        }
    }

    /// The lock is not yet confirmed: what is still on some screen may be from before it.
    pub fn lock_pending(&self) -> bool {
        self.lock.pending.is_some()
    }

    /// `output` sent a frame to the screen, drawn locked if the lock is pending.
    pub fn lock_queued(&mut self, output: &Output) {
        if self.lock.pending.is_some() && !self.lock.queued.contains(output) {
            self.lock.queued.push(output.clone());
        }
    }

    /// `output`'s frame reached the screen. Once every display, mirrors too, has shown a locked
    /// frame, the client hears the session is locked; a frame that failed or was never sent
    /// (another VT has the screen) does not count.
    pub fn lock_shown(&mut self, output: &Output) {
        if self.lock.pending.is_none() || !self.lock.queued.contains(output) {
            return;
        }
        if !self.lock.drawn.contains(output) {
            self.lock.drawn.push(output.clone());
        }
        if self.displays.list.iter().map(|d| &d.output).chain(self.displays.mirrors.iter().map(|m| &m.output)).all(|o| self.lock.drawn.contains(o)) {
            self.lock_confirm();
        }
    }

    /// The screens went dark: nothing from before the lock shows any more.
    pub fn lock_dark(&mut self) {
        self.lock_confirm();
    }

    pub fn lock_surface_of(&self, output: &Output) -> Option<WlSurface> {
        self.lock.surfaces.iter().find(|(o, s)| o == output && s.alive()).map(|(_, s)| s.wl_surface().clone())
    }

    /// The lock surface for the keyboard: the display at hand's, else any.
    pub fn lock_keyboard_surface(&self) -> Option<WlSurface> {
        self.current_output().and_then(|o| self.lock_surface_of(o)).or_else(|| self.lock.surfaces.iter().find(|(_, s)| s.alive()).map(|(_, s)| s.wl_surface().clone()))
    }

    pub fn lock_surface_under(&self, pos: Point<f64, Logical>) -> Option<(WlSurface, Point<f64, Logical>)> {
        let output = self.output_at(pos)?;
        let view = self.space.output_geometry(&output)?;
        let surface = self.lock_surface_of(&output)?;
        smithay::desktop::utils::under_from_surface_tree(&surface, pos - view.loc.to_f64(), (0, 0), smithay::desktop::WindowSurfaceType::ALL)
            .map(|(s, p)| (s, (p + view.loc).to_f64()))
    }

    /// The display at hand while locked: its lock surface, or black.
    pub fn lock_elements<R>(&mut self, output: &Output, renderer: &mut R, scale: f64) -> Vec<ShellElement<R>>
    where
        R: crate::bake::Bake,
        R::TextureId: Clone + Send + 'static,
    {
        let Some(view) = self.space.output_geometry(output) else { return Vec::new() };
        let origin = view.loc.to_physical_precise_round(scale);
        if let Some(surface) = self.lock_surface_of(output) {
            let parts: Vec<WaylandSurfaceRenderElement<R>> = render_elements_from_surface_tree(renderer, &surface, origin, Scale::from(scale), 1.0, Kind::Unspecified);
            return parts.into_iter().map(|e| ShellElement::Window(RescaleRenderElement::from_element(e, origin, 1.0))).collect();
        }
        self.lock.black.update(view.size, [0.0, 0.0, 0.0, 1.0]);
        vec![ShellElement::Solid(SolidColorRenderElement::from_buffer(&self.lock.black, origin, scale, 1.0, Kind::Unspecified))]
    }

    /// Frame callbacks for `output`'s lock surface.
    pub fn lock_send_frames(&self, output: &Output, time: std::time::Duration) {
        if let Some(surface) = self.lock_surface_of(output) {
            smithay::desktop::utils::send_frames_surface_tree(&surface, output, time, None, |_, _| Some(output.clone()));
        }
    }
}
