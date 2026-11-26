use crate::{Config, EdgeAction, Ladder, VelocityTracker};

/// The screen's sides as seen, whatever way the display is turned.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Edge {
    Top,
    Bottom,
    Left,
    Right,
}

impl Edge {
    pub const ALL: [Self; 4] = [Self::Top, Self::Bottom, Self::Left, Self::Right];

    /// At the top or the left; else at the bottom or the right.
    pub fn is_first(self) -> bool {
        matches!(self, Edge::Top | Edge::Left)
    }

    /// Along the top and the bottom zones go left to right; along the sides, top to bottom.
    pub fn is_horizontal(self) -> bool {
        matches!(self, Edge::Top | Edge::Bottom)
    }
}

/// Where a pull let go of lands.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EdgeOutcome {
    /// The top edge's touches are the shell's from the start, so one that hardly moved is a tap.
    Tap,
    /// A stage of its ladder; 0 is where nothing happens.
    Stage(u8),
}

/// One finger pulling in from an edge. Distances are millimetres from that edge.
#[derive(Debug, Clone)]
pub struct EdgeDrag {
    pub edge: Edge,
    pub action: EdgeAction,
    pub(crate) ladder: Ladder,
    start: (f64, f64),
    distance: f64,
    /// Furthest from where it started, in mm.
    travel: f64,
    velocity: VelocityTracker,
    ticks: u8,
}

/// The finger crossed a stop that ticks; `stage` counts those behind it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct EdgeChange {
    pub stage: u8,
}

impl EdgeDrag {
    pub fn new(
        edge: Edge,
        action: EdgeAction,
        t_us: u64,
        (x, y): (f64, f64),
        config: &Config,
    ) -> Self {
        let mut drag = Self {
            edge,
            action,
            ladder: action.ladder(config),
            start: (x, y),
            distance: 0.0,
            travel: 0.0,
            velocity: VelocityTracker::new(config.velocity_window_us),
            ticks: 0,
        };
        drag.distance = drag.inward((x, y), config);
        drag.velocity.push(t_us, drag.distance);
        drag
    }

    /// The compositor's to say once the pull has begun: the stages only it knows of.
    pub(crate) fn set_ladder(&mut self, ladder: Ladder) {
        self.ticks = ladder.ticks_at(self.distance);
        self.ladder = ladder;
    }

    /// Distance from the edge as a fraction of the screen height, whichever edge it is.
    pub fn progress(&self, config: &Config) -> f64 {
        self.distance / config.screen_mm.1
    }

    fn inward(&self, (x, y): (f64, f64), config: &Config) -> f64 {
        let (w, h) = config.screen_mm;
        match self.edge {
            Edge::Top => y * h,
            Edge::Bottom => (1.0 - y) * h,
            Edge::Left => x * w,
            Edge::Right => (1.0 - x) * w,
        }
    }

    pub fn update(&mut self, t_us: u64, at: (f64, f64), config: &Config) -> Option<EdgeChange> {
        self.distance = self.inward(at, config);
        let moved = ((at.0 - self.start.0) * config.screen_mm.0)
            .hypot((at.1 - self.start.1) * config.screen_mm.1);
        self.travel = self.travel.max(moved);
        self.velocity.push(t_us, self.distance);
        let ticks = self.ladder.ticks_at(self.distance);
        (ticks != self.ticks).then(|| {
            self.ticks = ticks;
            EdgeChange { stage: ticks }
        })
    }

    /// Where it lands, as its ladder judges; never by time. Also the speed it was let go at, in
    /// progress (screen heights) per second.
    pub fn release(&mut self, config: &Config) -> (EdgeOutcome, f64) {
        let velocity = self.velocity.velocity();
        let outcome = if self.edge == Edge::Top && self.travel <= config.move_threshold_mm {
            EdgeOutcome::Tap
        } else {
            EdgeOutcome::Stage(self.ladder.land(self.distance, velocity, config))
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
        let mut d = EdgeDrag::new(
            Edge::Bottom,
            EdgeAction::DockHome,
            samples[0].0,
            (0.5, up(samples[0].1)),
            &c,
        );
        let changes = samples[1..]
            .iter()
            .filter_map(|&(t, mm)| d.update(t, (0.5, up(mm)), &c))
            .collect();
        (d, changes)
    }

    #[test]
    fn shortest_is_the_dock() {
        let (mut d, changes) = drag(&[(0, 0.5), (50_000, 10.0), (100_000, 15.0), (300_000, 15.0)]);
        assert!(changes.is_empty());
        assert_eq!(d.release(&Config::default()).0, EdgeOutcome::Stage(1));
    }

    #[test]
    fn past_the_dock_is_home_without_waiting() {
        let (mut d, changes) = drag(&[(0, 0.5), (50_000, 20.0), (100_000, 30.0), (300_000, 30.0)]);
        assert_eq!(changes, [EdgeChange { stage: 1 }]);
        assert_eq!(d.release(&Config::default()).0, EdgeOutcome::Stage(2));
    }

    #[test]
    fn long_is_home() {
        let (mut d, changes) = drag(&[(0, 0.5), (60_000, 40.0), (120_000, 80.0), (400_000, 80.0)]);
        assert_eq!(changes, [EdgeChange { stage: 1 }]);
        assert_eq!(d.release(&Config::default()).0, EdgeOutcome::Stage(2));
    }

    #[test]
    fn with_the_overview_stage_the_middle_is_the_overview() {
        let c = Config {
            bottom_overview: true,
            ..Config::default()
        };
        let run = |samples: &[(u64, f64)]| {
            let mut d = EdgeDrag::new(
                Edge::Bottom,
                EdgeAction::DockHome,
                samples[0].0,
                (0.5, up(samples[0].1)),
                &c,
            );
            let changes: Vec<_> = samples[1..]
                .iter()
                .filter_map(|&(t, mm)| d.update(t, (0.5, up(mm)), &c))
                .collect();
            (d.release(&c).0, changes)
        };
        assert_eq!(
            run(&[(0, 0.5), (50_000, 10.0), (100_000, 15.0), (300_000, 15.0)]).0,
            EdgeOutcome::Stage(1)
        );
        assert_eq!(
            run(&[(0, 0.5), (50_000, 20.0), (100_000, 40.0), (300_000, 40.0)]),
            (EdgeOutcome::Stage(2), vec![EdgeChange { stage: 1 }])
        );
        let (outcome, changes) = run(&[(0, 0.5), (60_000, 40.0), (120_000, 80.0), (400_000, 80.0)]);
        assert_eq!(
            (outcome, changes),
            (
                EdgeOutcome::Stage(3),
                vec![EdgeChange { stage: 1 }, EdgeChange { stage: 2 }]
            )
        );
        assert_eq!(
            run(&[(0, 0.5), (16_000, 5.0), (32_000, 10.0), (48_000, 15.0)]).0,
            EdgeOutcome::Stage(3),
            "a flick"
        );
    }

    #[test]
    fn a_short_flick_up_is_home() {
        let (mut d, _) = drag(&[(0, 0.5), (16_000, 5.0), (32_000, 10.0), (48_000, 15.0)]);
        let c = Config::default();
        let (outcome, velocity) = d.release(&c);
        assert_eq!(outcome, EdgeOutcome::Stage(2));
        assert!(
            (250.0..350.0).contains(&(velocity * c.screen_mm.1)),
            "the lift's speed in progress/s: {velocity}"
        );
    }

    #[test]
    fn coming_back_down_moves_back_through_the_stages() {
        let (mut d, changes) = drag(&[
            (0, 0.5),
            (60_000, 80.0),
            (400_000, 30.0),
            (700_000, 1.0),
            (800_000, 1.0),
        ]);
        assert_eq!(changes, [EdgeChange { stage: 1 }, EdgeChange { stage: 0 }]);
        assert_eq!(d.release(&Config::default()).0, EdgeOutcome::Stage(0));
    }

    #[test]
    fn top_edge_peeks_the_top_bar_or_opens_control_center() {
        let c = Config::default();
        let mut d = EdgeDrag::new(
            Edge::Top,
            EdgeAction::ControlCenter,
            0,
            (0.5, 0.5 / c.screen_mm.1),
            &c,
        );
        d.update(100_000, (0.5, 15.0 / c.screen_mm.1), &c);
        d.update(300_000, (0.5, 15.0 / c.screen_mm.1), &c);
        assert_eq!(d.release(&c).0, EdgeOutcome::Stage(1));
        let mut d = EdgeDrag::new(
            Edge::Top,
            EdgeAction::ControlCenter,
            0,
            (0.5, 0.5 / c.screen_mm.1),
            &c,
        );
        d.update(100_000, (0.5, 50.0 / c.screen_mm.1), &c);
        d.update(300_000, (0.5, 50.0 / c.screen_mm.1), &c);
        assert_eq!(d.release(&c).0, EdgeOutcome::Stage(2));
        let mut d = EdgeDrag::new(
            Edge::Top,
            EdgeAction::ControlCenter,
            0,
            (0.5, 4.0 / c.screen_mm.1),
            &c,
        );
        d.update(100_000, (0.505, 4.5 / c.screen_mm.1), &c);
        assert_eq!(d.release(&c).0, EdgeOutcome::Tap);
    }

    fn zoom(whole: bool, samples: &[(u64, f64)]) -> (EdgeDrag, Vec<EdgeChange>) {
        let c = Config::default();
        let down = |mm: f64| (0.02, mm / c.screen_mm.1);
        let mut d = EdgeDrag::new(
            Edge::Top,
            EdgeAction::Zoom,
            samples[0].0,
            down(samples[0].1),
            &c,
        );
        d.set_ladder(Ladder::zoom(&c, whole));
        let changes = samples[1..]
            .iter()
            .filter_map(|&(t, mm)| d.update(t, down(mm), &c))
            .collect();
        (d, changes)
    }

    #[test]
    fn the_top_zoom_goes_deeper_with_distance() {
        let c = Config::default();
        let (mut d, changes) = zoom(
            true,
            &[(0, 0.5), (100_000, 5.0), (300_000, 7.0), (600_000, 7.0)],
        );
        assert!(changes.is_empty());
        assert_eq!(
            d.release(&c).0,
            EdgeOutcome::Stage(0),
            "short of the overview"
        );
        let (mut d, changes) = zoom(
            true,
            &[(0, 0.5), (100_000, 15.0), (300_000, 30.0), (600_000, 30.0)],
        );
        assert_eq!(changes, [EdgeChange { stage: 1 }]);
        assert_eq!(d.release(&c).0, EdgeOutcome::Stage(1));
        let (mut d, changes) = zoom(
            true,
            &[(0, 0.5), (100_000, 30.0), (300_000, 65.0), (600_000, 65.0)],
        );
        assert_eq!(changes, [EdgeChange { stage: 1 }, EdgeChange { stage: 2 }]);
        assert_eq!(d.release(&c).0, EdgeOutcome::Stage(2));
        let (mut d, _) = zoom(
            true,
            &[(0, 0.5), (16_000, 5.0), (32_000, 10.0), (48_000, 15.0)],
        );
        assert_eq!(
            d.release(&c).0,
            EdgeOutcome::Stage(2),
            "a flick down goes deepest"
        );
    }

    #[test]
    fn without_a_whole_grid_the_top_zoom_stops_at_the_overview() {
        let c = Config::default();
        let (mut d, changes) = zoom(
            false,
            &[(0, 0.5), (100_000, 30.0), (300_000, 65.0), (600_000, 65.0)],
        );
        assert_eq!(
            changes,
            [EdgeChange { stage: 1 }],
            "no tick where there is no stage"
        );
        assert_eq!(d.release(&c).0, EdgeOutcome::Stage(1));
        let (mut d, _) = zoom(
            false,
            &[(0, 0.5), (16_000, 5.0), (32_000, 10.0), (48_000, 15.0)],
        );
        assert_eq!(d.release(&c).0, EdgeOutcome::Stage(1));
    }

    #[test]
    fn the_top_zoom_comes_back_up_to_cancel() {
        let c = Config::default();
        let (mut d, changes) = zoom(
            true,
            &[
                (0, 0.5),
                (100_000, 65.0),
                (500_000, 30.0),
                (900_000, 4.0),
                (1_200_000, 4.0),
            ],
        );
        assert_eq!(
            changes,
            [
                EdgeChange { stage: 2 },
                EdgeChange { stage: 1 },
                EdgeChange { stage: 0 }
            ]
        );
        assert_eq!(d.release(&c).0, EdgeOutcome::Stage(0));
        let (mut d, _) = zoom(
            true,
            &[
                (0, 0.5),
                (200_000, 40.0),
                (216_000, 32.0),
                (232_000, 24.0),
                (248_000, 16.0),
            ],
        );
        assert_eq!(d.release(&c).0, EdgeOutcome::Stage(0), "a flick back up");
        let (mut d, _) = zoom(true, &[(0, 0.5), (100_000, 1.0)]);
        assert_eq!(d.release(&c).0, EdgeOutcome::Tap);
    }

    #[test]
    fn right_edge_calls_the_keyboard_inward() {
        let c = Config::default();
        let mm_x = |mm: f64| mm / c.screen_mm.0;
        let mut d = EdgeDrag::new(Edge::Right, EdgeAction::Keyboard, 0, (0.999, 0.8), &c);
        d.update(100_000, (0.999 - mm_x(12.0), 0.8), &c);
        assert_eq!(d.release(&c).0, EdgeOutcome::Stage(1), "inward");
        let mut d = EdgeDrag::new(Edge::Right, EdgeAction::Keyboard, 0, (0.999, 0.8), &c);
        d.update(100_000, (0.999 - mm_x(4.0), 0.8), &c);
        d.update(400_000, (0.999 - mm_x(4.0), 0.8), &c);
        assert_eq!(
            d.release(&c).0,
            EdgeOutcome::Stage(0),
            "too short, and at rest"
        );
        let mut d = EdgeDrag::new(Edge::Right, EdgeAction::Keyboard, 0, (0.999, 0.8), &c);
        d.update(100_000, (0.999 - mm_x(4.0), 0.8), &c);
        assert_eq!(
            d.release(&c).0,
            EdgeOutcome::Stage(1),
            "short but going in: carried there"
        );
        let mut d = EdgeDrag::new(Edge::Right, EdgeAction::Keyboard, 0, (0.999, 0.8), &c);
        d.set_ladder(Ladder::keyboard(&c, false));
        d.update(100_000, (0.999 - mm_x(4.0), 0.8), &c);
        assert_eq!(
            d.release(&c).0,
            EdgeOutcome::Stage(0),
            "one that is up goes by distance"
        );
    }

    #[test]
    fn an_action_keeps_its_stages_on_another_edge() {
        let c = Config::default();
        let mm_x = |mm: f64| mm / c.screen_mm.0;
        let mut d = EdgeDrag::new(Edge::Left, EdgeAction::Keyboard, 0, (0.001, 0.5), &c);
        d.update(100_000, (0.001 + mm_x(12.0), 0.5), &c);
        assert_eq!(
            d.release(&c).0,
            EdgeOutcome::Stage(1),
            "inward from the left"
        );
        let mut d = EdgeDrag::new(Edge::Right, EdgeAction::DockHome, 0, (0.999, 0.5), &c);
        d.update(100_000, (0.999 - mm_x(15.0), 0.5), &c);
        d.update(300_000, (0.999 - mm_x(15.0), 0.5), &c);
        assert_eq!(d.release(&c).0, EdgeOutcome::Stage(1));
    }
}
