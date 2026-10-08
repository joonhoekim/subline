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

/// Battery levels warned about once each per discharge [%].
const BATTERY_WARNINGS: [u8; 2] = [15, 5];

pub struct Power {
    pub display_off: bool,
    last_input: Instant,
    inhibitors: HashSet<WlSurface>,
    /// The lowest level warned about since the battery last charged.
    warned: Option<u8>,
}

impl Default for Power {
    fn default() -> Self {
        Self { display_off: false, last_input: Instant::now(), inhibitors: HashSet::new(), warned: None }
    }
}

/// The battery's charge in percent and whether it is discharging, from sysfs.
fn battery() -> Option<(u8, bool)> {
    let dir = std::fs::read_dir("/sys/class/power_supply").ok()?.filter_map(Result::ok).find(|e| {
        std::fs::read_to_string(e.path().join("type")).is_ok_and(|t| t.trim() == "Battery")
    })?;
    let read = |name: &str| std::fs::read_to_string(dir.path().join(name)).ok().map(|s| s.trim().to_owned());
    Some((read("capacity")?.parse().ok()?, read("status")? == "Discharging"))
}

impl Subline {
    /// Starts watching for idleness; the backend turns the screen off and on.
    pub fn power_start(&mut self) {
        let _ = self.loop_handle.insert_source(Timer::from_duration(IDLE_CHECK), |_, _, state| {
            state.power_idle_check();
            TimeoutAction::ToDuration(IDLE_CHECK)
        });
    }

    fn power_battery_check(&mut self) {
        let Some((level, discharging)) = battery() else { return };
        if !discharging {
            self.power.warned = None;
            return;
        }
        let due = BATTERY_WARNINGS.into_iter().filter(|w| level <= *w).min();
        if let Some(w) = due.filter(|w| self.power.warned.is_none_or(|warned| *w < warned)) {
            self.power.warned = Some(w);
            let summary = format!("배터리 {level}% 남음");
            let body = if w <= 5 { "곧 꺼집니다. 지금 충전기를 연결해 주세요" } else { "충전기를 연결해 주세요" };
            self.notes_post("배터리", &summary, body, Some("battery-caution-symbolic".into()));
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
