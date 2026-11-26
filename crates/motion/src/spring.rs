/// Spring pulling `offset` to zero, starting with the hand's velocity: critically damped unless
/// `zeta` (the damping ratio) is below 1, when it overshoots and swings back.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Spring {
    pub omega: f64,
    pub offset: f64,
    pub velocity: f64,
    pub zeta: f64,
}

impl Spring {
    pub fn new(omega: f64, offset: f64, velocity: f64) -> Self {
        Self {
            omega,
            offset,
            velocity,
            zeta: 1.0,
        }
    }

    pub fn damped(omega: f64, zeta: f64, offset: f64, velocity: f64) -> Self {
        Self {
            omega,
            offset,
            velocity,
            zeta: zeta.clamp(0.05, 1.0),
        }
    }

    /// The swing's angular frequency and the decay rate, when it swings.
    fn swing(&self) -> Option<(f64, f64)> {
        (self.zeta < 1.0).then(|| {
            (
                self.omega * (1.0 - self.zeta * self.zeta).sqrt(),
                self.zeta * self.omega,
            )
        })
    }

    pub fn value(&self, t: f64) -> f64 {
        if let Some((wd, decay)) = self.swing() {
            let b = (self.velocity + decay * self.offset) / wd;
            return (self.offset * (wd * t).cos() + b * (wd * t).sin()) * (-decay * t).exp();
        }
        (self.offset + (self.velocity + self.omega * self.offset) * t) * (-self.omega * t).exp()
    }

    pub(crate) fn velocity_at(&self, t: f64) -> f64 {
        if let Some((wd, decay)) = self.swing() {
            let b = (self.velocity + decay * self.offset) / wd;
            return (self.velocity * (wd * t).cos()
                - (decay * b + self.offset * wd) * (wd * t).sin())
                * (-decay * t).exp();
        }
        let b = self.velocity + self.omega * self.offset;
        (b - self.omega * (self.offset + b * t)) * (-self.omega * t).exp()
    }

    pub fn is_done(&self, t: f64, epsilon: f64) -> bool {
        self.value(t).abs() < epsilon && self.velocity_at(t).abs() < epsilon * self.omega
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn starts_where_and_how_fast_it_was_released() {
        let s = Spring::new(20.0, 100.0, -300.0);
        assert_eq!(s.value(0.0), 100.0);
        assert!((s.velocity_at(0.0) + 300.0).abs() < 1e-9);
    }

    #[test]
    fn settles_without_overshoot_when_released_still() {
        let s = Spring::new(20.0, 100.0, 0.0);
        let mut t = 0.0;
        while t < 1.0 {
            assert!(s.value(t) >= 0.0);
            t += 0.001;
        }
        assert!(s.is_done(0.6, 0.5));
    }

    #[test]
    fn critical_damping_is_the_plain_spring() {
        let (plain, damped) = (
            Spring::new(20.0, 100.0, -300.0),
            Spring::damped(20.0, 1.0, 100.0, -300.0),
        );
        for t in [0.0, 0.013, 0.1, 0.37] {
            assert_eq!(plain.value(t).to_bits(), damped.value(t).to_bits());
            assert_eq!(
                plain.velocity_at(t).to_bits(),
                damped.velocity_at(t).to_bits()
            );
        }
    }

    #[test]
    fn less_damped_it_overshoots_and_still_settles() {
        let s = Spring::damped(20.0, 0.6, 100.0, 0.0);
        assert_eq!(s.value(0.0), 100.0);
        assert!(s.velocity_at(0.0).abs() < 1e-9);
        let (mut t, mut lowest) = (0.0, f64::MAX);
        while t < 1.0 {
            lowest = lowest.min(s.value(t));
            t += 0.001;
        }
        assert!(lowest < -5.0, "swings past: {lowest}");
        assert!(!s.is_done(0.1, 0.5));
        assert!(s.is_done(1.0, 0.5));
    }

    #[test]
    fn its_velocity_is_the_slope_of_its_value() {
        let s = Spring::damped(20.0, 0.7, 100.0, -800.0);
        for t in [0.0, 0.02, 0.05, 0.11, 0.3] {
            let h = 1e-6;
            let slope = (s.value(t + h) - s.value(t - h)) / (2.0 * h);
            assert!(
                (slope - s.velocity_at(t)).abs() < 1e-3 * slope.abs().max(1.0),
                "{t}: {slope} against {}",
                s.velocity_at(t)
            );
        }
    }
}
