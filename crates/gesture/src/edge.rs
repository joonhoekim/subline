use crate::{Config, VelocityTracker};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Edge {
    Top,
    Bottom,
}

/// What a released edge drag asks for (4장, 5장).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EdgeOutcome {
    Cancel,
    Dock,
    Home,
    Overview,
    Strip,
    ControlCenter,
}

/// One finger dragging in from the top or bottom edge. Distances are millimetres from that edge.
#[derive(Debug, Clone)]
pub struct EdgeDrag {
    pub edge: Edge,
    distance: f64,
    velocity: VelocityTracker,
    anchor: f64,
    still_since_us: u64,
    past_threshold: bool,
    held: bool,
}

/// Changes worth showing or feeling while the finger is down.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum EdgeChange {
    Threshold { past: bool },
    Hold { armed: bool },
}

impl EdgeDrag {
    pub fn new(edge: Edge, t_us: u64, y: f64, config: &Config) -> Self {
        let mut drag = Self {
            edge,
            distance: 0.0,
            velocity: VelocityTracker::new(config.velocity_window_us),
            anchor: 0.0,
            still_since_us: t_us,
            past_threshold: false,
            held: false,
        };
        drag.distance = drag.inward(y, config);
        drag.anchor = drag.distance;
        drag.velocity.push(t_us, drag.distance);
        drag
    }

    /// Distance as a fraction of the screen height, for drawing.
    pub fn progress(&self, config: &Config) -> f64 {
        self.distance / config.screen_mm.1
    }

    fn inward(&self, y: f64, config: &Config) -> f64 {
        let from_top = y * config.screen_mm.1;
        match self.edge {
            Edge::Top => from_top,
            Edge::Bottom => config.screen_mm.1 - from_top,
        }
    }

    fn threshold(&self, config: &Config) -> f64 {
        match self.edge {
            Edge::Top => config.control_center_mm,
            Edge::Bottom => config.dock_threshold_mm,
        }
    }

    pub fn update(&mut self, t_us: u64, y: f64, config: &Config) -> Vec<EdgeChange> {
        self.distance = self.inward(y, config);
        self.velocity.push(t_us, self.distance);
        if (self.distance - self.anchor).abs() > config.hold_jitter_mm {
            self.anchor = self.distance;
            self.still_since_us = t_us;
        }
        let mut changes = Vec::new();
        let past = self.distance >= self.threshold(config);
        if past != self.past_threshold {
            self.past_threshold = past;
            changes.push(EdgeChange::Threshold { past });
        }
        changes.extend(self.tick(t_us, config));
        changes
    }

    /// Hold is judged by the clock as well as by events, because a resting finger sends none.
    pub fn tick(&mut self, now_us: u64, config: &Config) -> Option<EdgeChange> {
        let armed = self.edge == Edge::Bottom
            && self.past_threshold
            && now_us.saturating_sub(self.still_since_us) >= config.hold_us;
        if armed != self.held {
            // Once armed, only dropping back below the threshold disarms; moving on up keeps it.
            if armed || !self.past_threshold {
                self.held = armed;
                return Some(EdgeChange::Hold { armed });
            }
        }
        None
    }

    /// The top edge is judged by distance alone; the bottom also by a flick up or back down (3장).
    pub fn release(&mut self, t_us: u64, config: &Config) -> EdgeOutcome {
        self.tick(t_us, config);
        let (distance, velocity) = (self.distance, self.velocity.velocity());
        match self.edge {
            Edge::Bottom if velocity <= -config.edge_flick_mm_s => EdgeOutcome::Cancel,
            Edge::Bottom if self.held => EdgeOutcome::Overview,
            Edge::Bottom if distance >= config.dock_threshold_mm || velocity >= config.edge_flick_mm_s => {
                EdgeOutcome::Home
            }
            Edge::Bottom if distance >= config.edge_cancel_mm => EdgeOutcome::Dock,
            Edge::Top if distance >= config.control_center_mm => EdgeOutcome::ControlCenter,
            Edge::Top if distance >= config.edge_cancel_mm => EdgeOutcome::Strip,
            _ => EdgeOutcome::Cancel,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// y for a point `mm` above the bottom edge.
    fn up(mm: f64) -> f64 {
        1.0 - mm / Config::default().screen_mm.1
    }

    fn drag(samples: &[(u64, f64)]) -> (EdgeDrag, Vec<EdgeChange>) {
        let c = Config::default();
        let mut d = EdgeDrag::new(Edge::Bottom, samples[0].0, up(samples[0].1), &c);
        let changes = samples[1..].iter().flat_map(|&(t, mm)| d.update(t, up(mm), &c)).collect();
        (d, changes)
    }

    #[test]
    fn short_drag_released_is_the_dock() {
        let (mut d, _) = drag(&[(0, 0.5), (50_000, 10.0), (100_000, 15.0), (300_000, 15.0)]);
        assert_eq!(d.release(310_000, &Config::default()), EdgeOutcome::Dock);
    }

    #[test]
    fn past_the_threshold_and_released_is_home() {
        let (mut d, changes) = drag(&[(0, 0.5), (50_000, 15.0), (100_000, 30.0), (120_000, 36.0)]);
        assert!(changes.contains(&EdgeChange::Threshold { past: true }));
        assert_eq!(d.release(130_000, &Config::default()), EdgeOutcome::Home);
    }

    #[test]
    fn a_short_flick_up_is_home() {
        let (mut d, _) = drag(&[(0, 0.5), (16_000, 5.0), (32_000, 10.0), (48_000, 15.0)]);
        assert_eq!(d.release(50_000, &Config::default()), EdgeOutcome::Home);
    }

    #[test]
    fn resting_past_the_threshold_is_the_overview() {
        let (mut d, changes) = drag(&[(0, 0.5), (50_000, 18.0), (100_000, 32.0), (130_000, 32.4)]);
        assert!(!changes.contains(&EdgeChange::Hold { armed: true }));
        assert_eq!(d.tick(290_000, &Config::default()), Some(EdgeChange::Hold { armed: true }));
        assert_eq!(d.release(400_000, &Config::default()), EdgeOutcome::Overview);
    }

    #[test]
    fn a_hold_is_seen_at_release_even_without_ticks() {
        let (mut d, _) = drag(&[(0, 0.5), (50_000, 18.0), (100_000, 32.0)]);
        assert_eq!(d.release(400_000, &Config::default()), EdgeOutcome::Overview);
    }

    #[test]
    fn dragging_back_down_cancels() {
        let (mut d, changes) = drag(&[(0, 0.5), (60_000, 30.0), (400_000, 30.0), (500_000, 12.0), (600_000, 1.0), (700_000, 1.0)]);
        assert!(changes.contains(&EdgeChange::Hold { armed: false }));
        assert_eq!(d.release(710_000, &Config::default()), EdgeOutcome::Cancel);
    }

    #[test]
    fn hold_below_the_threshold_is_not_the_overview() {
        let (mut d, _) = drag(&[(0, 0.5), (50_000, 15.0), (400_000, 15.0)]);
        assert_eq!(d.release(450_000, &Config::default()), EdgeOutcome::Dock);
    }

    #[test]
    fn top_edge_peeks_the_strip_or_opens_control_center() {
        let c = Config::default();
        let mut d = EdgeDrag::new(Edge::Top, 0, 0.5 / c.screen_mm.1, &c);
        d.update(100_000, 15.0 / c.screen_mm.1, &c);
        d.update(300_000, 15.0 / c.screen_mm.1, &c);
        assert_eq!(d.release(310_000, &c), EdgeOutcome::Strip);
        let mut d = EdgeDrag::new(Edge::Top, 0, 0.5 / c.screen_mm.1, &c);
        d.update(100_000, 50.0 / c.screen_mm.1, &c);
        d.update(300_000, 50.0 / c.screen_mm.1, &c);
        assert_eq!(d.release(310_000, &c), EdgeOutcome::ControlCenter);
    }
}
