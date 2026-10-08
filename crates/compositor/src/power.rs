//! The screen's power: the power key turns it off and on, and it goes off by itself after a
//! while without input unless an app asks it to stay (idle-inhibit, e.g. a video playing).
//! Off, touches are dropped; the power key or any keyboard key brings it back.

use std::{
    collections::HashSet,
    time::{Duration, Instant},
};

use smithay::{
    reexports::{
        calloop::timer::{TimeoutAction, Timer},
        wayland_server::{Resource, protocol::wl_surface::WlSurface},
    },
    wayland::idle_inhibit::IdleInhibitHandler,
};

use crate::state::Subline;

const IDLE_CHECK: Duration = Duration::from_secs(10);

pub struct Power {
    pub display_off: bool,
    last_input: Instant,
    inhibitors: HashSet<WlSurface>,
}

impl Default for Power {
    fn default() -> Self {
        Self { display_off: false, last_input: Instant::now(), inhibitors: HashSet::new() }
    }
}

impl Subline {
    /// Starts watching for idleness; the backend turns the screen off and on.
    pub fn power_start(&mut self) {
        let _ = self.loop_handle.insert_source(Timer::from_duration(IDLE_CHECK), |_, _, state| {
            state.power_idle_check();
            TimeoutAction::ToDuration(IDLE_CHECK)
        });
    }

    fn power_idle_check(&mut self) {
        let minutes = self.settings.number("display.idle_off_min");
        self.power.inhibitors.retain(|s| s.is_alive());
        if minutes <= 0.0 || self.power.display_off || !self.power.inhibitors.is_empty() {
            return;
        }
        if self.power.last_input.elapsed() >= Duration::from_secs_f64(minutes * 60.0) {
            self.set_display(false);
        }
    }

    pub fn set_display(&mut self, on: bool) {
        if self.power.display_off == !on {
            return;
        }
        tracing::info!(on, "display");
        self.power.display_off = !on;
        self.power.last_input = Instant::now();
        self.request_redraw();
    }

    /// Any input: the idle clock starts over.
    pub fn power_input(&mut self) {
        self.power.last_input = Instant::now();
    }
}

impl IdleInhibitHandler for Subline {
    fn inhibit(&mut self, surface: WlSurface) {
        self.power.inhibitors.insert(surface);
    }

    fn uninhibit(&mut self, surface: WlSurface) {
        self.power.inhibitors.remove(&surface);
    }
}
