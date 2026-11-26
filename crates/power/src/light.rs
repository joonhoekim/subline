//! Automatic brightness: the ambient light as a backlight level, the owner's own adjustment kept
//! on top of it, and the backlight brought there slowly.

use std::time::{Duration, Instant};

/// The curve's brightest light [lux]; brighter is full brightness.
const FULL_LUX: f64 = 2000.0;
const FLOOR: f64 = 0.05;
/// A level this far from the backlight is worth moving to.
const WORTH: f64 = 0.04;
/// The backlight is taken to be what was set within this.
const SAME: f64 = 0.01;
pub(crate) const RAMP: Duration = Duration::from_secs(2);
/// How often the backlight is stepped while it moves.
pub const STEP: Duration = Duration::from_millis(100);

/// The backlight `lux` asks for, 0.05..1.
pub fn level(lux: f64) -> f64 {
    (FLOOR + (1.0 - FLOOR) * (1.0 + lux.max(0.0)).log10() / (1.0 + FULL_LUX).log10())
        .clamp(FLOOR, 1.0)
}

#[derive(Debug, Clone, Copy, Default)]
pub struct Auto {
    lux: Option<f64>,
    /// The owner's adjustment, added to the curve.
    pub offset: f64,
    /// What was last set and for what light, to tell the owner's changes from its own.
    set: Option<(f64, f64)>,
    ramp: Option<(f64, f64, Instant)>,
}

impl Auto {
    pub fn light(&mut self, lux: f64) {
        self.lux = Some(lux);
    }

    pub fn lux(&self) -> Option<f64> {
        self.lux
    }

    /// Where it is going, with the owner's adjustment.
    pub fn target(&self) -> Option<f64> {
        self.lux
            .map(|lux| (level(lux) + self.offset).clamp(crate::DIMMEST, 1.0))
    }

    pub fn is_moving(&self) -> bool {
        self.ramp.is_some()
    }

    /// Off: the adjustment is forgotten.
    pub fn reset(&mut self) {
        *self = Self::default();
    }

    /// The backlight to set at `now`, given what it is (`None` without one); `held` while the
    /// screen is dimmed or off, when nothing moves and nothing is learned.
    pub fn step(&mut self, backlight: Option<f64>, held: bool, now: Instant) -> Option<f64> {
        let (Some(current), Some(lux)) = (backlight, self.lux) else {
            return None;
        };
        if held {
            self.ramp = None;
            return None;
        }
        if let Some((set, then)) = self.set
            && (set - current).abs() > SAME
        {
            self.offset = current - level(then);
            self.set = Some((current, then));
            self.ramp = None;
        }
        if self.ramp.is_none() {
            let target = self.target()?;
            if (target - current).abs() <= WORTH && self.set.is_some() {
                return None;
            }
            if (target - current).abs() <= SAME {
                self.set = Some((current, lux));
                return None;
            }
            self.ramp = Some((current, target, now));
        }
        let (from, to, start) = self.ramp?;
        let t = (now.saturating_duration_since(start).as_secs_f64() / RAMP.as_secs_f64()).min(1.0);
        if t >= 1.0 {
            self.ramp = None;
        }
        let value = from + (to - from) * t;
        self.set = Some((value, lux));
        ((value - current).abs() > 1e-4).then_some(value)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_curve_rises_with_light_and_stays_in_range() {
        assert_eq!(level(0.0), FLOOR);
        assert_eq!(level(-5.0), FLOOR);
        assert!((level(FULL_LUX) - 1.0).abs() < 1e-9);
        assert_eq!(level(1e6), 1.0);
        let office = level(400.0);
        assert!(office > 0.7 && office < 0.85, "{office}");
        assert!(level(10.0) < level(100.0) && level(100.0) < office);
    }

    /// Steps until it stops moving; the last value set.
    fn settle(auto: &mut Auto, mut backlight: f64, now: &mut Instant) -> f64 {
        for _ in 0..100 {
            *now += STEP;
            if let Some(v) = auto.step(Some(backlight), false, *now) {
                backlight = v;
            }
            if !auto.is_moving() {
                break;
            }
        }
        backlight
    }

    #[test]
    fn it_ramps_to_the_light_and_keeps_the_owners_adjustment() {
        let mut now = Instant::now();
        let mut auto = Auto::default();
        assert_eq!(
            auto.step(Some(0.5), false, now),
            None,
            "nothing without a reading"
        );
        auto.light(10.0);
        let first = auto.step(Some(0.5), false, now);
        assert_eq!(first, None, "the ramp starts where the backlight is");
        assert!(auto.is_moving());
        now += RAMP / 2;
        let half = auto.step(Some(0.5), false, now).unwrap();
        assert!((half - (0.5 + level(10.0)) / 2.0).abs() < 1e-9, "{half}");
        let b = settle(&mut auto, half, &mut now);
        assert!((b - level(10.0)).abs() < 1e-9);

        // The owner turns it up by 0.2: that stays on top of the light from now on, though the
        // light changed before it was next looked at.
        let mine = b + 0.2;
        auto.light(400.0);
        auto.step(Some(mine), false, now);
        assert!((auto.offset - 0.2).abs() < 1e-9, "{}", auto.offset);
        let b = settle(&mut auto, mine, &mut now);
        assert!((b - (level(400.0) + 0.2).min(1.0)).abs() < 1e-9, "{b}");
    }

    #[test]
    fn small_changes_and_dim_screens_leave_it_be() {
        let mut now = Instant::now();
        let mut auto = Auto::default();
        auto.light(100.0);
        auto.step(Some(0.2), false, now);
        let b = settle(&mut auto, 0.2, &mut now);
        auto.light(110.0);
        assert_eq!(auto.step(Some(b), false, now), None, "a flicker of light");
        assert!(!auto.is_moving());
        auto.light(1000.0);
        assert_eq!(
            auto.step(Some(b * 0.4), true, now),
            None,
            "dimmed: neither moved nor learned"
        );
        assert_eq!(auto.offset, 0.0);
        auto.step(Some(b), false, now);
        assert!(auto.is_moving(), "undimmed, it follows the light again");
        auto.reset();
        assert_eq!((auto.offset, auto.lux()), (0.0, None));
    }
}
