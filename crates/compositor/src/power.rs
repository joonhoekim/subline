//! Screen power: the power key, and idle blanking unless an app inhibits it. Off, touches are
//! dropped; the power key or any keyboard key brings it back.

use std::{
    collections::HashSet,
    time::{Duration, Instant},
};

use smithay::{
    reexports::{
        calloop::timer::{TimeoutAction, Timer},
        wayland_server::{Resource, protocol::wl_surface::WlSurface},
    },
};

use subline_i18n::tr;
use subline_sysinfo::Charge;

use crate::{providers::Consumer, state::Subline};

const IDLE_CHECK: Duration = Duration::from_secs(10);

/// Battery levels warned about once each per discharge [%].
const BATTERY_WARNINGS: [u8; 2] = [15, 5];

pub struct Power {
    pub display_off: bool,
    last_input: Instant,
    /// The owner's last input; `last_input` also restarts when the screen goes on or off.
    touched: Instant,
    pub inhibitors: HashSet<WlSurface>,
    warned: Option<u8>,
}

impl Default for Power {
    fn default() -> Self {
        Self { display_off: false, last_input: Instant::now(), touched: Instant::now(), inhibitors: HashSet::new(), warned: None }
    }
}

impl Subline {
    pub fn power_start(&mut self) {
        self.providers_watch(Consumer::BatteryWarning, 1);
        let _ = self.loop_handle.insert_source(Timer::from_duration(IDLE_CHECK), |_, _, state| {
            state.power_idle_check();
            TimeoutAction::ToDuration(IDLE_CHECK)
        });
    }

    fn power_battery_check(&mut self) {
        let Some(battery) = self.providers.battery else { return };
        let level = battery.percent.round() as u8;
        if battery.charge != Charge::Discharging {
            self.power.warned = None;
            return;
        }
        let due = BATTERY_WARNINGS.into_iter().filter(|w| level <= *w).min();
        if let Some(w) = due.filter(|w| self.power.warned.is_none_or(|warned| *w < warned)) {
            self.power.warned = Some(w);
            let summary = tr!("power-battery-left", level = level);
            let body = if w <= 5 { tr!("power-charge-now") } else { tr!("power-charge") };
            self.notes_post(&tr!("power-battery"), &summary, &body, Some("battery-caution-symbolic".into()));
        }
    }

    fn power_idle_check(&mut self) {
        self.power_battery_check();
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
        if !on {
            self.lock_dark();
        }
        // A screen off draws no frame to stop the panel's readings from.
        self.pages_watch(Instant::now());
        self.request_redraw();
    }

    pub fn power_input(&mut self) {
        self.power.last_input = Instant::now();
        self.power.touched = self.power.last_input;
        self.idle_activity();
    }

    pub fn untouched_for(&self) -> Duration {
        self.power.touched.elapsed()
    }

    pub fn power_idle_for(&self) -> Duration {
        self.power.last_input.elapsed()
    }

    /// A window keeps the screen from going idle.
    pub fn power_inhibited(&mut self) -> bool {
        self.power.inhibitors.retain(|s| s.is_alive());
        !self.power.inhibitors.is_empty()
    }
}

