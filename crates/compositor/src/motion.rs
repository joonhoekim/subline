use std::time::Instant;

use subline_gesture::Spring;

/// Visual offset of the ribbon from its settled layout along one axis, in logical pixels.
#[derive(Debug, Clone, Copy)]
pub enum Motion {
    Still,
    Drag { offset: f64 },
    Spring { spring: Spring, start: Instant },
}

const SETTLED_PX: f64 = 0.5;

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

    pub fn release(&mut self, velocity: f64, now: Instant, omega: f64) {
        *self = Self::Spring { spring: Spring::new(omega, self.value(now), velocity), start: now };
        self.tick(now);
    }

    /// Returns whether it is still moving.
    pub fn tick(&mut self, now: Instant) -> bool {
        if let Self::Spring { spring, start } = *self
            && spring.is_done(now.duration_since(start).as_secs_f64(), SETTLED_PX)
        {
            *self = Self::Still;
        }
        self.is_moving()
    }
}
