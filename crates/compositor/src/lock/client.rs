//! A lock client (ext-session-lock): each display shows its lock surface, black until it has
//! one, and all input goes to them. A client that goes without unlocking leaves the session
//! locked, the shell's own lock standing in until another client takes over.

use smithay::{
    backend::renderer::element::{
        Kind,
        surface::{WaylandSurfaceRenderElement, render_elements_from_surface_tree},
        utils::RescaleRenderElement,
    },
    output::Output,
    reexports::{
        wayland_protocols::ext::session_lock::v1::server::ext_session_lock_v1::ExtSessionLockV1,
        wayland_server::{Resource, protocol::wl_surface::WlSurface},
    },
    utils::{Logical, Point, Scale},
    wayland::{
        compositor::{send_surface_state, with_states},
        fractional_scale::with_fractional_scale,
        session_lock::{LockSurface, SessionLocker},
    },
};

use super::Holder;
use crate::{render::ShellElement, state::Subline};

#[derive(Default)]
pub struct Client {
    /// The client holding the lock.
    pub(super) owner: Option<ExtSessionLockV1>,
    /// Told once every display has shown a locked frame.
    pub(super) locker: Option<SessionLocker>,
    pub(super) surfaces: Vec<(Output, LockSurface)>,
}

impl Client {
    pub fn alive(&self) -> bool {
        self.owner.as_ref().is_some_and(|o| o.is_alive())
    }
}

impl Subline {
    /// A client asks to lock. It may take the lock while the session is unlocked, while the shell
    /// waits for `lock.command`'s client, or from a lock that has no client of its own any more;
    /// never from the shell's own lock: that would unlock it without the password.
    pub fn lock_request(&mut self, locker: SessionLocker) {
        let free = match self.lock.holder() {
            None | Some(Holder::Waiting | Holder::StandingIn | Holder::Broken) => true,
            Some(Holder::Client) => !self.lock.client.alive(),
            Some(holder @ Holder::Own) => {
                tracing::info!(?holder, "a lock client was refused: the lock is held");
                false
            }
        };
        if !free {
            return;
        }
        let relock = self.lock.locked();
        tracing::info!(relock, "session locked by a client");
        if !relock {
            self.lock_take();
        }
        self.lock_untype();
        self.lock.hold_by(Holder::Client);
        self.lock.unlock.reset();
        self.lock.client.owner = Some(locker.ext_session_lock().clone());
        self.lock.client.surfaces.retain(|(_, s)| s.alive());
        // Already shown locked: the client hears at once.
        if relock && !self.lock_pending() {
            locker.lock();
        } else {
            self.lock.client.locker = Some(locker);
            if !relock {
                self.lock_await();
            }
        }
        self.osk_aim();
        if !relock {
            self.power_event(subline_power::Event::Lock);
        }
        self.request_redraw();
    }

    /// The client that holds the lock unlocked.
    pub fn lock_client_unlock(&mut self) {
        if self.lock.holds(Holder::Client) {
            self.lock_release();
        }
    }

    pub fn lock_surface_added(&mut self, surface: LockSurface, output: Output) {
        if !self.lock.locked()
            || self.lock.client.owner.as_ref() != Some(surface.ext_session_lock())
        {
            return;
        }
        let scale = output.current_scale();
        let wl = surface.wl_surface();
        output.enter(wl);
        with_states(wl, |states| {
            send_surface_state(
                wl,
                states,
                scale.integer_scale(),
                output.current_transform(),
            );
            with_fractional_scale(states, |f| f.set_preferred_scale(scale.fractional_scale()));
        });
        self.lock
            .client
            .surfaces
            .retain(|(o, s)| s.alive() && *o != output);
        self.lock.client.surfaces.push((output, surface));
        self.lock_configure();
        self.request_redraw();
        self.keyboard_focus_update();
    }

    /// Each lock surface the size of its display.
    pub fn lock_configure(&mut self) {
        for (output, surface) in &self.lock.client.surfaces {
            let Some(view) = self.space.output_geometry(output) else {
                continue;
            };
            surface.with_pending_state(|state| {
                state.size = Some((view.size.w.max(1) as u32, view.size.h.max(1) as u32).into())
            });
            surface.send_configure();
        }
    }

    pub fn lock_surface_of(&self, output: &Output) -> Option<WlSurface> {
        if !self.lock.holds(Holder::Client) {
            return None;
        }
        self.lock
            .client
            .surfaces
            .iter()
            .find(|(o, s)| o == output && s.alive())
            .map(|(_, s)| s.wl_surface().clone())
    }

    /// The lock surface for the keyboard: the display at hand's, else any.
    pub fn lock_keyboard_surface(&self) -> Option<WlSurface> {
        if !self.lock.holds(Holder::Client) {
            return None;
        }
        self.current_output()
            .and_then(|o| self.lock_surface_of(o))
            .or_else(|| {
                self.lock
                    .client
                    .surfaces
                    .iter()
                    .find(|(_, s)| s.alive())
                    .map(|(_, s)| s.wl_surface().clone())
            })
    }

    pub fn lock_surface_under(
        &self,
        pos: Point<f64, Logical>,
    ) -> Option<(WlSurface, Point<f64, Logical>)> {
        let output = self.output_at(pos)?;
        let view = self.space.output_geometry(&output)?;
        let surface = self.lock_surface_of(&output)?;
        smithay::desktop::utils::under_from_surface_tree(
            &surface,
            pos - view.loc.to_f64(),
            (0, 0),
            smithay::desktop::WindowSurfaceType::ALL,
        )
        .map(|(s, p)| (s, (p + view.loc).to_f64()))
    }

    /// The client's lock surface on `output`, if it has made one.
    pub(super) fn lock_client_elements<R>(
        &mut self,
        output: &Output,
        renderer: &mut R,
        scale: f64,
        alpha: f32,
    ) -> Option<Vec<ShellElement<R>>>
    where
        R: crate::bake::Bake,
    {
        let view = self.space.output_geometry(output)?;
        let origin = view.loc.to_physical_precise_round(scale);
        let surface = self.lock_surface_of(output)?;
        let parts: Vec<WaylandSurfaceRenderElement<R>> = render_elements_from_surface_tree(
            renderer,
            &surface,
            origin,
            Scale::from(scale),
            alpha,
            Kind::Unspecified,
        );
        Some(
            parts
                .into_iter()
                .map(|e| ShellElement::Window(RescaleRenderElement::from_element(e, origin, 1.0)))
                .collect(),
        )
    }

    /// Frame callbacks for `output`'s lock surface.
    pub fn lock_send_frames(&self, output: &Output, time: std::time::Duration) {
        if let Some(surface) = self.lock_surface_of(output) {
            smithay::desktop::utils::send_frames_surface_tree(
                &surface,
                output,
                time,
                None,
                |_, _| Some(output.clone()),
            );
        }
    }
}
