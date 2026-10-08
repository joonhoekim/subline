use std::time::Instant;

use subline_gesture::Spring;

/// Visual offset of the ribbon from its settled layout along one axis, in logical pixels.
#[derive(Debug, Clone, Copy, Default)]
pub enum Motion {
    #[default]
    Still,
    Drag { offset: f64 },
    Spring { spring: Spring, start: Instant },
}

/// Close enough to rest for an offset in logical pixels.
pub const SETTLED_PX: f64 = 0.5;

impl Motion {
    pub fn value(&self, now: Instant) -> f64 {
        match *self {
            Self::Still => 0.0,
            Self::Drag { offset } => offset,
            Self::Spring { spring, start } => spring.value(now.duration_since(start).as_secs_f64()),
        }
    }

    pub fn velocity(&self, now: Instant) -> f64 {
        match *self {
            Self::Spring { spring, start } => spring.velocity_at(now.duration_since(start).as_secs_f64()),
            _ => 0.0,
        }
    }

    pub fn is_moving(&self) -> bool {
        !matches!(self, Self::Still)
    }

    /// The settled layout jumped by `-delta`; keep what is on screen where it is and let it spring home.
    pub fn shift(&mut self, delta: f64, now: Instant, omega: f64) {
        if delta == 0.0 {
            return;
        }
        *self = match *self {
            Self::Drag { offset } => Self::Drag { offset: offset + delta },
            other => Self::Spring {
                spring: Spring::new(omega, other.value(now) + delta, other.velocity(now)),
                start: now,
            },
        };
    }

    /// Rest is left to the next tick, which knows what counts as rest in this motion's units.
    pub fn release(&mut self, velocity: f64, now: Instant, omega: f64) {
        *self = Self::Spring { spring: Spring::new(omega, self.value(now), velocity), start: now };
    }

    /// Returns whether it is still moving.
    /// `settled` is the distance from rest that counts as rest, in this motion's units.
    pub fn tick(&mut self, now: Instant, settled: f64) -> bool {
        if let Self::Spring { spring, start } = *self
            && spring.is_done(now.duration_since(start).as_secs_f64(), settled)
        {
            *self = Self::Still;
        }
        self.is_moving()
    }
}

/// A value that springs to a target and can be held by a finger on the way.
#[derive(Debug, Default, Clone, Copy)]
pub struct Slide {
    pub target: f64,
    pub motion: Motion,
}

impl Slide {
    pub fn at(target: f64) -> Self {
        Self { target, motion: Motion::Still }
    }

    pub fn value(&self, now: Instant) -> f64 {
        self.target + self.motion.value(now)
    }

    pub fn hold(&mut self, value: f64) {
        self.motion = Motion::Drag { offset: value - self.target };
    }

    pub fn go(&mut self, target: f64, velocity: f64, now: Instant, omega: f64) {
        let value = self.value(now);
        self.target = target;
        self.motion = Motion::Drag { offset: value - target };
        self.motion.release(velocity, now, omega);
    }

    pub fn settled(&mut self, now: Instant, within: f64) -> bool {
        !self.motion.tick(now, within)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn letting_go_keeps_a_small_offset_moving() {
        // A zoom offset is far below a pixel's worth; release must not mistake it for rest.
        let now = Instant::now();
        let mut m = Motion::Drag { offset: -0.24 };
        m.release(0.0, now, 20.0);
        assert!((m.value(now) + 0.24).abs() < 1e-9);
        assert!(m.is_moving());
    }
}
