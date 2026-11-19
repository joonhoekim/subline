use crate::{Config, VelocityTracker};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Edge {
    Top,
    Bottom,
    /// The lower part of the right edge, which calls up the keyboard.
    Right,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EdgeOutcome {
    Cancel,
    Tap,
    Dock,
    Home,
    Overview,
    /// The overview zoomed further out to the whole grid.
    Whole,
    Strip,
    ControlCenter,
    Keyboard,
}

/// What a top-edge drag goes through, which the compositor picks from where it began.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum TopStages {
    /// Peeking the strip, then a panel.
    #[default]
    Panel,
    /// Out from the ribbon to the overview, then to the whole grid if there is one.
    Zoom { whole: bool },
}

/// One finger dragging in from the top or bottom edge. Distances are millimetres from that edge.
#[derive(Debug, Clone)]
pub struct EdgeDrag {
    pub edge: Edge,
    start: (f64, f64),
    distance: f64,
    /// Furthest from where it started, in mm.
    travel: f64,
    velocity: VelocityTracker,
    stage: u8,
    pub(crate) top: TopStages,
}

/// The finger crossed into another stage (0 = the first); worth a haptic tick.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct EdgeChange {
    pub stage: u8,
}

impl EdgeDrag {
    pub fn new(edge: Edge, t_us: u64, (x, y): (f64, f64), config: &Config) -> Self {
        let mut drag =
            Self { edge, start: (x, y), distance: 0.0, travel: 0.0, velocity: VelocityTracker::new(config.velocity_window_us), stage: 0, top: TopStages::Panel };
        drag.distance = drag.inward((x, y), config);
        drag.velocity.push(t_us, drag.distance);
        drag
    }

    pub fn distance_mm(&self) -> f64 {
        self.distance
    }

    pub fn progress(&self, config: &Config) -> f64 {
        self.distance / config.screen_mm.1
    }

    fn inward(&self, (x, y): (f64, f64), config: &Config) -> f64 {
        let from_top = y * config.screen_mm.1;
        match self.edge {
            Edge::Top => from_top,
            Edge::Bottom => config.screen_mm.1 - from_top,
            Edge::Right => (self.start.0 - x) * config.screen_mm.0,
        }
    }

    fn stage_at(&self, distance: f64, config: &Config) -> u8 {
        match self.edge {
            Edge::Top => match self.top {
                TopStages::Panel => (distance >= config.control_center_mm) as u8,
                TopStages::Zoom { whole } => (distance >= config.top_overview_mm) as u8 + (whole && distance >= config.top_whole_mm) as u8,
            },
            Edge::Right => (distance >= config.keyboard_mm) as u8,
            Edge::Bottom => (distance >= config.dock_threshold_mm) as u8 + (config.bottom_overview && distance >= config.home_mm) as u8,
        }
    }

    pub fn update(&mut self, t_us: u64, at: (f64, f64), config: &Config) -> Option<EdgeChange> {
        self.distance = self.inward(at, config);
        let moved = ((at.0 - self.start.0) * config.screen_mm.0).hypot((at.1 - self.start.1) * config.screen_mm.1);
        self.travel = self.travel.max(moved);
        self.velocity.push(t_us, self.distance);
        let stage = self.stage_at(self.distance, config);
        (stage != self.stage).then(|| {
            self.stage = stage;
            EdgeChange { stage }
        })
    }

    /// Judged on release by distance alone, plus a flick for the bottom edge and the zoom; never
    /// by time. Also the speed it was let go at, in progress (screen heights) per second.
    pub fn release(&mut self, config: &Config) -> (EdgeOutcome, f64) {
        let (distance, velocity) = (self.distance, self.velocity.velocity());
        let deepest = |whole| if whole { EdgeOutcome::Whole } else { EdgeOutcome::Overview };
        let outcome = match (self.edge, self.top) {
            (Edge::Bottom, _) if velocity <= -config.edge_flick_mm_s => EdgeOutcome::Cancel,
            (Edge::Bottom, _) if config.bottom_overview && (distance >= config.home_mm || velocity >= config.edge_flick_mm_s) => EdgeOutcome::Home,
            (Edge::Bottom, _) if config.bottom_overview && distance >= config.dock_threshold_mm => EdgeOutcome::Overview,
            (Edge::Bottom, _) if distance >= config.dock_threshold_mm || velocity >= config.edge_flick_mm_s => EdgeOutcome::Home,
            (Edge::Bottom, _) if distance >= config.edge_cancel_mm => EdgeOutcome::Dock,
            (Edge::Top, _) if self.travel <= config.move_threshold_mm => EdgeOutcome::Tap,
            (Edge::Top, TopStages::Zoom { .. }) if velocity <= -config.edge_flick_mm_s => EdgeOutcome::Cancel,
            (Edge::Top, TopStages::Zoom { whole }) if distance >= config.top_whole_mm || velocity >= config.edge_flick_mm_s => deepest(whole),
            (Edge::Top, TopStages::Zoom { .. }) if distance >= config.top_overview_mm => EdgeOutcome::Overview,
            (Edge::Top, TopStages::Panel) if distance >= config.control_center_mm => EdgeOutcome::ControlCenter,
            (Edge::Top, TopStages::Panel) if distance >= config.edge_cancel_mm => EdgeOutcome::Strip,
            (Edge::Right, _) if distance >= config.keyboard_mm => EdgeOutcome::Keyboard,
            _ => EdgeOutcome::Cancel,
        };
        (outcome, velocity / config.screen_mm.1)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn up(mm: f64) -> f64 {
        1.0 - mm / Config::default().screen_mm.1
    }

    fn drag(samples: &[(u64, f64)]) -> (EdgeDrag, Vec<EdgeChange>) {
        let c = Config::default();
        let mut d = EdgeDrag::new(Edge::Bottom, samples[0].0, (0.5, up(samples[0].1)), &c);
        let changes = samples[1..].iter().filter_map(|&(t, mm)| d.update(t, (0.5, up(mm)), &c)).collect();
        (d, changes)
    }

    #[test]
    fn shortest_is_the_dock() {
        let (mut d, changes) = drag(&[(0, 0.5), (50_000, 10.0), (100_000, 15.0), (300_000, 15.0)]);
        assert!(changes.is_empty());
        assert_eq!(d.release(&Config::default()).0, EdgeOutcome::Dock);
    }

    #[test]
    fn past_the_dock_is_home_without_waiting() {
        let (mut d, changes) = drag(&[(0, 0.5), (50_000, 20.0), (100_000, 30.0), (300_000, 30.0)]);
        assert_eq!(changes, [EdgeChange { stage: 1 }]);
        assert_eq!(d.release(&Config::default()).0, EdgeOutcome::Home);
    }

    #[test]
    fn long_is_home() {
        let (mut d, changes) = drag(&[(0, 0.5), (60_000, 40.0), (120_000, 80.0), (400_000, 80.0)]);
        assert_eq!(changes, [EdgeChange { stage: 1 }]);
        assert_eq!(d.release(&Config::default()).0, EdgeOutcome::Home);
    }

    #[test]
    fn with_the_overview_stage_the_middle_is_the_overview() {
        let c = Config { bottom_overview: true, ..Config::default() };
        let run = |samples: &[(u64, f64)]| {
            let mut d = EdgeDrag::new(Edge::Bottom, samples[0].0, (0.5, up(samples[0].1)), &c);
            let changes: Vec<_> = samples[1..].iter().filter_map(|&(t, mm)| d.update(t, (0.5, up(mm)), &c)).collect();
            (d.release(&c).0, changes)
        };
        assert_eq!(run(&[(0, 0.5), (50_000, 10.0), (100_000, 15.0), (300_000, 15.0)]).0, EdgeOutcome::Dock);
        assert_eq!(run(&[(0, 0.5), (50_000, 20.0), (100_000, 40.0), (300_000, 40.0)]), (EdgeOutcome::Overview, vec![EdgeChange { stage: 1 }]));
        let (outcome, changes) = run(&[(0, 0.5), (60_000, 40.0), (120_000, 80.0), (400_000, 80.0)]);
        assert_eq!((outcome, changes), (EdgeOutcome::Home, vec![EdgeChange { stage: 1 }, EdgeChange { stage: 2 }]));
        assert_eq!(run(&[(0, 0.5), (16_000, 5.0), (32_000, 10.0), (48_000, 15.0)]).0, EdgeOutcome::Home, "a flick");
    }

    #[test]
    fn a_short_flick_up_is_home() {
        let (mut d, _) = drag(&[(0, 0.5), (16_000, 5.0), (32_000, 10.0), (48_000, 15.0)]);
        let c = Config::default();
        let (outcome, velocity) = d.release(&c);
        assert_eq!(outcome, EdgeOutcome::Home);
        assert!((250.0..350.0).contains(&(velocity * c.screen_mm.1)), "the lift's speed in progress/s: {velocity}");
    }

    #[test]
    fn coming_back_down_moves_back_through_the_stages() {
        let (mut d, changes) = drag(&[(0, 0.5), (60_000, 80.0), (400_000, 30.0), (700_000, 1.0), (800_000, 1.0)]);
        assert_eq!(changes, [EdgeChange { stage: 1 }, EdgeChange { stage: 0 }]);
        assert_eq!(d.release(&Config::default()).0, EdgeOutcome::Cancel);
    }

    #[test]
    fn top_edge_peeks_the_strip_or_opens_control_center() {
        let c = Config::default();
        let mut d = EdgeDrag::new(Edge::Top, 0, (0.5, 0.5 / c.screen_mm.1), &c);
        d.update(100_000, (0.5, 15.0 / c.screen_mm.1), &c);
        d.update(300_000, (0.5, 15.0 / c.screen_mm.1), &c);
        assert_eq!(d.release(&c).0, EdgeOutcome::Strip);
        let mut d = EdgeDrag::new(Edge::Top, 0, (0.5, 0.5 / c.screen_mm.1), &c);
        d.update(100_000, (0.5, 50.0 / c.screen_mm.1), &c);
        d.update(300_000, (0.5, 50.0 / c.screen_mm.1), &c);
        assert_eq!(d.release(&c).0, EdgeOutcome::ControlCenter);
        let mut d = EdgeDrag::new(Edge::Top, 0, (0.5, 4.0 / c.screen_mm.1), &c);
        d.update(100_000, (0.505, 4.5 / c.screen_mm.1), &c);
        assert_eq!(d.release(&c).0, EdgeOutcome::Tap);
    }

    fn zoom(whole: bool, samples: &[(u64, f64)]) -> (EdgeDrag, Vec<EdgeChange>) {
        let c = Config::default();
        let down = |mm: f64| (0.02, mm / c.screen_mm.1);
        let mut d = EdgeDrag::new(Edge::Top, samples[0].0, down(samples[0].1), &c);
        d.top = TopStages::Zoom { whole };
        let changes = samples[1..].iter().filter_map(|&(t, mm)| d.update(t, down(mm), &c)).collect();
        (d, changes)
    }

    #[test]
    fn the_top_zoom_goes_deeper_with_distance() {
        let c = Config::default();
        let (mut d, changes) = zoom(true, &[(0, 0.5), (100_000, 5.0), (300_000, 7.0), (600_000, 7.0)]);
        assert!(changes.is_empty());
        assert_eq!(d.release(&c).0, EdgeOutcome::Cancel, "short of the overview");
        let (mut d, changes) = zoom(true, &[(0, 0.5), (100_000, 15.0), (300_000, 30.0), (600_000, 30.0)]);
        assert_eq!(changes, [EdgeChange { stage: 1 }]);
        assert_eq!(d.release(&c).0, EdgeOutcome::Overview);
        let (mut d, changes) = zoom(true, &[(0, 0.5), (100_000, 30.0), (300_000, 65.0), (600_000, 65.0)]);
        assert_eq!(changes, [EdgeChange { stage: 1 }, EdgeChange { stage: 2 }]);
        assert_eq!(d.release(&c).0, EdgeOutcome::Whole);
        let (mut d, _) = zoom(true, &[(0, 0.5), (16_000, 5.0), (32_000, 10.0), (48_000, 15.0)]);
        assert_eq!(d.release(&c).0, EdgeOutcome::Whole, "a flick down goes deepest");
    }

    #[test]
    fn without_a_whole_grid_the_top_zoom_stops_at_the_overview() {
        let c = Config::default();
        let (mut d, changes) = zoom(false, &[(0, 0.5), (100_000, 30.0), (300_000, 65.0), (600_000, 65.0)]);
        assert_eq!(changes, [EdgeChange { stage: 1 }], "no tick where there is no stage");
        assert_eq!(d.release(&c).0, EdgeOutcome::Overview);
        let (mut d, _) = zoom(false, &[(0, 0.5), (16_000, 5.0), (32_000, 10.0), (48_000, 15.0)]);
        assert_eq!(d.release(&c).0, EdgeOutcome::Overview);
    }

    #[test]
    fn the_top_zoom_comes_back_up_to_cancel() {
        let c = Config::default();
        let (mut d, changes) = zoom(true, &[(0, 0.5), (100_000, 65.0), (500_000, 30.0), (900_000, 4.0), (1_200_000, 4.0)]);
        assert_eq!(changes, [EdgeChange { stage: 2 }, EdgeChange { stage: 1 }, EdgeChange { stage: 0 }]);
        assert_eq!(d.release(&c).0, EdgeOutcome::Cancel);
        let (mut d, _) = zoom(true, &[(0, 0.5), (200_000, 40.0), (216_000, 32.0), (232_000, 24.0), (248_000, 16.0)]);
        assert_eq!(d.release(&c).0, EdgeOutcome::Cancel, "a flick back up");
        let (mut d, _) = zoom(true, &[(0, 0.5), (100_000, 1.0)]);
        assert_eq!(d.release(&c).0, EdgeOutcome::Tap);
    }

    #[test]
    fn right_edge_calls_the_keyboard_inward() {
        let c = Config::default();
        let mm_x = |mm: f64| mm / c.screen_mm.0;
        let mut d = EdgeDrag::new(Edge::Right, 0, (0.999, 0.8), &c);
        d.update(100_000, (0.999 - mm_x(12.0), 0.8), &c);
        assert_eq!(d.release(&c).0, EdgeOutcome::Keyboard, "inward");
        let mut d = EdgeDrag::new(Edge::Right, 0, (0.999, 0.8), &c);
        d.update(100_000, (0.999 - mm_x(4.0), 0.8), &c);
        assert_eq!(d.release(&c).0, EdgeOutcome::Cancel, "too short");
    }
}
