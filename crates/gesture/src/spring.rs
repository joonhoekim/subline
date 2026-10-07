/// Critically damped spring pulling `offset` to zero, starting with the hand's velocity.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Spring {
    pub omega: f64,
    pub offset: f64,
    pub velocity: f64,
}

impl Spring {
    pub fn new(omega: f64, offset: f64, velocity: f64) -> Self {
        Self { omega, offset, velocity }
    }

    pub fn value(&self, t: f64) -> f64 {
        (self.offset + (self.velocity + self.omega * self.offset) * t) * (-self.omega * t).exp()
    }

    pub fn velocity_at(&self, t: f64) -> f64 {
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
}
