//! Automatic brightness (`display.auto_brightness`): the ambient light (`providers/light.rs`, or
//! a test's IPC `light`) sets the built-in panel's backlight through subline-power's curve, with
//! the owner's own changes kept on top. It stands still while the power policy has the screen
//! dimmed or off.

use std::sync::mpsc;

use smithay::reexports::calloop::timer::{TimeoutAction, Timer};
use subline_power::light::{Auto, STEP};

use crate::{providers::light, state::Subline};

#[derive(Default)]
pub struct AutoBrightness {
    auto: Auto,
    on: bool,
    claimed: bool,
    sensor: Option<mpsc::Sender<light::Command>>,
    stepping: bool,
    sets: u64,
}

impl Subline {
    pub fn brightness_configure(&mut self) {
        let on = self.settings.flag("display.auto_brightness");
        if on != self.brightness.on {
            tracing::info!(on, "automatic brightness");
            self.brightness.on = on;
            self.brightness.auto.reset();
        }
        self.brightness_claim_sync();
    }

    /// The sensor is held while it is on and the screen is (the device's session only; tests
    /// say the light themselves).
    pub fn brightness_claim_sync(&mut self) {
        let want = self.brightness.on && self.power.screen_on() && self.caps.drm;
        if want == self.brightness.claimed {
            return;
        }
        self.brightness.claimed = want;
        if want && self.brightness.sensor.is_none() {
            let tx = crate::state::to_loop(&self.loop_handle, |state, lux| {
                state.brightness_light(lux);
            });
            self.brightness.sensor = Some(light::start(tx));
        }
        if let Some(sensor) = &self.brightness.sensor {
            let _ = sensor.send(if want {
                light::Command::Claim
            } else {
                light::Command::Release
            });
        }
    }

    pub fn brightness_light(&mut self, lux: f64) {
        if !self.brightness.on {
            return;
        }
        tracing::debug!(lux, "ambient light");
        self.brightness.auto.light(lux);
        self.brightness_step();
    }

    /// One step toward where the light asks; steps on while it moves.
    fn brightness_step(&mut self) {
        let held = !self.power.screen_on();
        if let Some(level) =
            self.brightness
                .auto
                .step(self.providers.brightness(), held, std::time::Instant::now())
        {
            self.brightness.sets += 1;
            self.providers.set_brightness(level);
            self.request_redraw();
        }
        if self.brightness.auto.is_moving() && !self.brightness.stepping {
            self.brightness.stepping = true;
            let _ = self
                .loop_handle
                .insert_source(Timer::from_duration(STEP), |_, _, state| {
                    state.brightness.stepping = false;
                    if state.brightness.on {
                        state.brightness_step();
                    }
                    TimeoutAction::Drop
                });
        }
    }

    pub fn brightness_state(&self) -> Option<subline_ipc::AutoBrightness> {
        let b = &self.brightness;
        let thousandths = |v: f64| (v * 1000.0).round();
        b.on.then(|| subline_ipc::AutoBrightness {
            lux: b.auto.lux().map(|l| l.round().max(0.0) as u32),
            target: b.auto.target().map(|t| thousandths(t) as u32),
            offset: thousandths(b.auto.offset) as i32,
            sets: b.sets,
        })
    }

    /// The backlight in its own units, first set to exactly `set` (below the dimmest the slider
    /// and keys reach, 0 included) if asked; nothing without a backlight.
    pub fn backlight_exact(&mut self, set: Option<u64>) -> Option<subline_ipc::Response> {
        use subline_sysinfo::Sampler;
        let now = subline_sysinfo::Backlight::sample(
            &crate::providers::root(),
            None,
            std::time::Instant::now(),
        )?;
        let max = now.max.max(1);
        let value = match set {
            Some(value) => {
                let value = value.min(max);
                self.providers.set_brightness(value as f64 / max as f64);
                self.request_redraw();
                value
            }
            None => self
                .providers
                .brightness()
                .map_or(now.brightness, |b| (b * max as f64).round() as u64),
        };
        let dimmest = (subline_power::DIMMEST * max as f64).round() as u64;
        Some(subline_ipc::Response::Backlight {
            value,
            dimmest,
            max,
        })
    }

    /// The keyboard's backlight, first set to `set` if asked; nothing without one. Asked for, it
    /// is read anew for the next time, but not while nobody sees the shell.
    pub fn keyboard_backlight(&mut self, set: Option<u32>) -> Option<subline_ipc::Response> {
        if let Some(level) = set {
            self.providers.set_keyboard_backlight(level);
            self.request_redraw();
        }
        if self.shell_seen() {
            self.providers.read_keyboard_backlight();
        }
        self.providers
            .keyboard_backlight()
            .map(|l| subline_ipc::Response::KeyboardBacklight {
                value: l.level,
                max: l.max,
            })
    }
}
