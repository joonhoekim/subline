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
    stage: u8,
}

/// The finger crossed into another stage (0 = the first); worth a haptic tick (3장).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct EdgeChange {
    pub stage: u8,
}

impl EdgeDrag {
    pub fn new(edge: Edge, t_us: u64, y: f64, config: &Config) -> Self {
        let mut drag = Self { edge, distance: 0.0, velocity: VelocityTracker::new(config.velocity_window_us), stage: 0 };
        drag.distance = drag.inward(y, config);
        drag.velocity.push(t_us, drag.distance);
        drag
    }

    pub fn distance_mm(&self) -> f64 {
        self.distance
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

    fn stage_at(&self, distance: f64, config: &Config) -> u8 {
        match self.edge {
            Edge::Top => (distance >= config.control_center_mm) as u8,
            Edge::Bottom => (distance >= config.dock_threshold_mm) as u8 + (distance >= config.home_mm) as u8,
        }
    }

    pub fn update(&mut self, t_us: u64, y: f64, config: &Config) -> Option<EdgeChange> {
        self.distance = self.inward(y, config);
        self.velocity.push(t_us, self.distance);
        let stage = self.stage_at(self.distance, config);
        (stage != self.stage).then(|| {
            self.stage = stage;
            EdgeChange { stage }
        })
    }

    /// Judged on release by distance alone, plus a flick for the bottom edge; never by time (4장).
    pub fn release(&mut self, config: &Config) -> EdgeOutcome {
        let (distance, velocity) = (self.distance, self.velocity.velocity());
        match self.edge {
            Edge::Bottom if velocity <= -config.edge_flick_mm_s => EdgeOutcome::Cancel,
            Edge::Bottom if distance >= config.home_mm || velocity >= config.edge_flick_mm_s => EdgeOutcome::Home,
            Edge::Bottom if distance >= config.dock_threshold_mm => EdgeOutcome::Overview,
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
        let changes = samples[1..].iter().filter_map(|&(t, mm)| d.update(t, up(mm), &c)).collect();
        (d, changes)
    }

    #[test]
    fn shortest_is_the_dock() {
        let (mut d, changes) = drag(&[(0, 0.5), (50_000, 10.0), (100_000, 15.0), (300_000, 15.0)]);
        assert!(changes.is_empty());
        assert_eq!(d.release(&Config::default()), EdgeOutcome::Dock);
    }

    #[test]
    fn short_is_the_overview_without_waiting() {
        let (mut d, changes) = drag(&[(0, 0.5), (50_000, 20.0), (100_000, 40.0), (300_000, 40.0)]);
        assert_eq!(changes, [EdgeChange { stage: 1 }]);
        assert_eq!(d.release(&Config::default()), EdgeOutcome::Overview);
    }

    #[test]
    fn long_is_home() {
        let (mut d, changes) = drag(&[(0, 0.5), (60_000, 40.0), (120_000, 80.0), (400_000, 80.0)]);
        assert_eq!(changes, [EdgeChange { stage: 1 }, EdgeChange { stage: 2 }]);
        assert_eq!(d.release(&Config::default()), EdgeOutcome::Home);
    }

    #[test]
    fn a_short_flick_up_is_home() {
        let (mut d, _) = drag(&[(0, 0.5), (16_000, 5.0), (32_000, 10.0), (48_000, 15.0)]);
        assert_eq!(d.release(&Config::default()), EdgeOutcome::Home);
    }

    #[test]
    fn coming_back_down_moves_back_through_the_stages() {
        let (mut d, changes) = drag(&[(0, 0.5), (60_000, 80.0), (400_000, 30.0), (700_000, 1.0), (800_000, 1.0)]);
        assert_eq!(changes, [EdgeChange { stage: 2 }, EdgeChange { stage: 1 }, EdgeChange { stage: 0 }]);
        assert_eq!(d.release(&Config::default()), EdgeOutcome::Cancel);
    }

    #[test]
    fn top_edge_peeks_the_strip_or_opens_control_center() {
        let c = Config::default();
        let mut d = EdgeDrag::new(Edge::Top, 0, 0.5 / c.screen_mm.1, &c);
        d.update(100_000, 15.0 / c.screen_mm.1, &c);
        d.update(300_000, 15.0 / c.screen_mm.1, &c);
        assert_eq!(d.release(&c), EdgeOutcome::Strip);
        let mut d = EdgeDrag::new(Edge::Top, 0, 0.5 / c.screen_mm.1, &c);
        d.update(100_000, 50.0 / c.screen_mm.1, &c);
        d.update(300_000, 50.0 / c.screen_mm.1, &c);
        assert_eq!(d.release(&c), EdgeOutcome::ControlCenter);
    }
}
