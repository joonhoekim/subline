use std::collections::VecDeque;

/// Least-squares slope over the samples of the last `window_us`; never the last two points alone.
#[derive(Debug, Clone)]
pub struct VelocityTracker {
    window_us: u64,
    samples: VecDeque<(u64, f64)>,
}

impl VelocityTracker {
    pub fn new(window_us: u64) -> Self {
        Self {
            window_us,
            samples: VecDeque::new(),
        }
    }

    pub fn push(&mut self, t_us: u64, value: f64) {
        if self.samples.back().is_some_and(|&(t, _)| t_us < t) {
            self.samples.clear();
        }
        self.samples.push_back((t_us, value));
        while self
            .samples
            .front()
            .is_some_and(|&(t, _)| t + self.window_us < t_us)
        {
            self.samples.pop_front();
        }
    }

    /// Units per second.
    pub fn velocity(&self) -> f64 {
        let n = self.samples.len() as f64;
        if self.samples.len() < 2 {
            return 0.0;
        }
        let t0 = self.samples[0].0;
        let ts = || self.samples.iter().map(|&(t, _)| (t - t0) as f64 / 1e6);
        let mean_t = ts().sum::<f64>() / n;
        let mean_v = self.samples.iter().map(|&(_, v)| v).sum::<f64>() / n;
        let (mut num, mut den) = (0.0, 0.0);
        for (t, &(_, v)) in ts().zip(&self.samples) {
            num += (t - mean_t) * (v - mean_v);
            den += (t - mean_t) * (t - mean_t);
        }
        if den == 0.0 { 0.0 } else { num / den }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn linear_motion() {
        let mut v = VelocityTracker::new(100_000);
        for i in 0..20 {
            v.push(i * 8_333, i as f64 * 2.0);
        }
        assert!((v.velocity() - 2.0 / 0.008333).abs() < 1.0);
    }

    #[test]
    fn one_jittery_last_sample_does_not_dominate() {
        let mut v = VelocityTracker::new(100_000);
        for i in 0..12 {
            v.push(i * 8_333, 0.0);
        }
        v.push(12 * 8_333, 1.0);
        assert!(v.velocity() < 0.25 / 0.008333);
    }

    #[test]
    fn old_samples_fall_out() {
        let mut v = VelocityTracker::new(100_000);
        v.push(0, 0.0);
        v.push(10_000, 100.0);
        for i in 0..5 {
            v.push(500_000 + i * 10_000, 5.0);
        }
        assert_eq!(v.velocity(), 0.0);
    }
}
