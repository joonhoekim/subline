//! A two-finger scroll that comes to rest at the edge of the touchpad it was heading for goes on
//! until the fingers lift or move, as Windows' Precision Touchpad host does. libinput says how
//! the scroll went (its sign carries natural scrolling) and the touchpad's own contacts say
//! where the fingers are; libinput sends nothing while they rest.

/// Speed against distance from the edge, both as shares of the whole: measured on Windows with
/// a Surface Pro 9 Type Cover as 13000 wheel units a second within 1 mm of the edge, 6500 at
/// 1.5 mm, 3600 at 2 mm and none from 3 mm.
const MEASURED: [(f64, f64); 5] = [(0.0, 1.0), (1.0 / 3.0, 1.0), (0.5, 0.5), (2.0 / 3.0, 3600.0 / 13000.0), (1.0, 0.0)];
/// Fingers creeping this far from where they stopped are moving, however slowly.
const DRIFT_MM: f64 = 1.0;
/// Resting fingers may send no frame at all: none for this long after a moving one is a rest.
const QUIET_US: u64 = 50_000;
/// A late tick scrolls for this many periods at most.
const LATE: f64 = 4.0;

/// How the speed falls from the edge to the zone's inner end.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Curve {
    /// As measured on Windows: full within a third of the zone, then steeply down.
    #[default]
    Measured,
    Linear,
    /// Flat near the edge and near the inner end (smoothstep).
    Ease,
}

impl Curve {
    pub fn named(name: &str) -> Self {
        match name {
            "linear" => Curve::Linear,
            "ease" => Curve::Ease,
            _ => Curve::Measured,
        }
    }

    /// The share of the full speed at `x`, the distance as a share of the zone.
    fn at(self, x: f64) -> f64 {
        let x = x.clamp(0.0, 1.0);
        match self {
            Curve::Measured => MEASURED.windows(2).find(|w| x <= w[1].0).map_or(0.0, |w| w[0].1 + (w[1].1 - w[0].1) * (x - w[0].0) / (w[1].0 - w[0].0)),
            Curve::Linear => 1.0 - x,
            Curve::Ease => {
                let t = 1.0 - x;
                t * t * (3.0 - 2.0 * t)
            }
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ContinueConfig {
    /// Both fingers rest this close to the edge; the speed is none from here inwards.
    pub edge_mm: f64,
    /// The scroll at the edge itself, in the scroll's own units (logical pixels) a second.
    pub speed: f64,
    pub curve: Curve,
    /// A finger moving less than this between two frames is at rest.
    pub still_mm: f64,
    /// The rest before the scroll goes on.
    pub delay_us: u64,
    /// Scroll events a second.
    pub rate: f64,
}

impl Default for ContinueConfig {
    fn default() -> Self {
        Self { edge_mm: 3.0, speed: 1625.0, curve: Curve::Measured, still_mm: 0.3, delay_us: 100_000, rate: 150.0 }
    }
}

/// A finger on the touchpad, in mm from its top left corner.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Contact {
    pub id: i32,
    pub x: f64,
    pub y: f64,
}

type Pair = [Contact; 2];

#[derive(Debug, Clone, Copy, PartialEq)]
enum Phase {
    Idle,
    Armed { since: u64 },
    Going { last: u64 },
}

#[derive(Debug, Clone)]
pub struct EdgeContinue {
    pub config: ContinueConfig,
    /// The touchpad's width and height [mm].
    size: (f64, f64),
    prev: Option<Pair>,
    /// Where the fingers last stood still or last moved from.
    anchor: Option<Pair>,
    /// The way the fingers' middle last went [mm].
    heading: (f64, f64),
    /// The last frame they moved in, until they are seen at rest.
    moved: Option<u64>,
    /// libinput's scroll while one goes on, the later events weighing more.
    scroll: Option<(f64, f64)>,
    phase: Phase,
    vertical: bool,
    /// The sign of the scroll that goes on, and of the fingers' way to the edge.
    out: f64,
    toward: f64,
    /// Scroll units a second now.
    speed: f64,
}

fn apart(a: &Pair, b: &Pair) -> f64 {
    let d = |a: Contact, b: Contact| (a.x - b.x).hypot(a.y - b.y);
    d(a[0], b[0]).max(d(a[1], b[1]))
}

fn middle(p: &Pair) -> (f64, f64) {
    ((p[0].x + p[1].x) / 2.0, (p[0].y + p[1].y) / 2.0)
}

impl EdgeContinue {
    pub fn new(config: ContinueConfig) -> Self {
        Self { config, size: (0.0, 0.0), prev: None, anchor: None, heading: (0.0, 0.0), moved: None, scroll: None, phase: Phase::Idle, vertical: true, out: 0.0, toward: 0.0, speed: 0.0 }
    }

    /// The scroll is going on by itself.
    pub fn going(&self) -> bool {
        matches!(self.phase, Phase::Going { .. })
    }

    /// libinput's finger scroll went on by this much. One against the scroll going on by itself
    /// ends it: the fingers turned back.
    pub fn scrolled(&mut self, dx: f64, dy: f64) {
        if dx == 0.0 && dy == 0.0 {
            return;
        }
        let was = self.scroll.unwrap_or((0.0, 0.0));
        self.scroll = Some((was.0 * 0.5 + dx, was.1 * 0.5 + dy));
        let along = if self.vertical { dy } else { dx };
        if self.phase != Phase::Idle && along * self.out < 0.0 {
            self.phase = Phase::Idle;
        }
    }

    /// libinput's scroll ended (the fingers lifted), or something else has the touchpad now: a
    /// press, a pinch, a swipe.
    pub fn ended(&mut self) {
        self.scroll = None;
        self.moved = None;
        self.phase = Phase::Idle;
    }

    /// The fingers on a touchpad of `size` [mm] as of one frame. Anything but two is no scroll.
    pub fn contacts(&mut self, t_us: u64, size: (f64, f64), contacts: &[Contact]) {
        self.size = size;
        let &[a, b] = contacts else {
            (self.prev, self.anchor, self.moved, self.phase) = (None, None, None, Phase::Idle);
            return;
        };
        let cur = if a.id <= b.id { [a, b] } else { [b, a] };
        let same = |p: &Pair| p[0].id == cur[0].id && p[1].id == cur[1].id;
        let Some(prev) = self.prev.replace(cur).filter(same) else {
            (self.anchor, self.moved, self.phase) = (Some(cur), None, Phase::Idle);
            return;
        };
        let anchor = self.anchor.unwrap_or(prev);
        let going = self.phase != Phase::Idle;
        let from = if apart(&cur, &prev) > self.config.still_mm {
            Some(prev)
        } else if !going && apart(&cur, &anchor) > DRIFT_MM {
            Some(anchor)
        } else {
            None
        };
        if let Some(from) = from {
            let (to, from) = (middle(&cur), middle(&from));
            let step = (to.0 - from.0, to.1 - from.1);
            self.heading = if self.moved.is_some() { (self.heading.0 * 0.5 + step.0, self.heading.1 * 0.5 + step.1) } else { step };
            (self.moved, self.anchor, self.phase) = (Some(t_us), Some(cur), Phase::Idle);
        } else if going {
            // Creeping inside the zone: the speed follows the distance.
            match self.reach(&cur) {
                Some(d) => self.speed = self.speed_at(d),
                None => self.phase = Phase::Idle,
            }
            self.anchor = Some(cur);
        } else if self.moved.take().is_some() {
            self.settle(&cur, t_us);
        }
    }

    fn speed_at(&self, mm: f64) -> f64 {
        self.config.speed * self.config.curve.at(mm / self.config.edge_mm)
    }

    /// How far the nearer finger is from the edge they went towards, when both are in the zone.
    fn reach(&self, cur: &Pair) -> Option<f64> {
        let far = |c: &Contact| {
            let (at, size) = if self.vertical { (c.y, self.size.1) } else { (c.x, self.size.0) };
            (if self.toward > 0.0 { size - at } else { at }).max(0.0)
        };
        let (a, b) = (far(&cur[0]), far(&cur[1]));
        (a.max(b) <= self.config.edge_mm + 1e-9).then_some(a.min(b))
    }

    /// The fingers came to rest at `since`: at the edge the scroll was heading for it is armed.
    fn settle(&mut self, cur: &Pair, since: u64) {
        let Some(scroll) = self.scroll else { return };
        self.vertical = scroll.1.abs() >= scroll.0.abs();
        let (out, toward) = if self.vertical { (scroll.1, self.heading.1) } else { (scroll.0, self.heading.0) };
        if out == 0.0 || toward == 0.0 {
            return;
        }
        (self.out, self.toward) = (out.signum(), toward.signum());
        if let Some(d) = self.reach(cur) {
            self.speed = self.speed_at(d);
            self.phase = Phase::Armed { since };
        }
    }

    /// When `tick` is due next; none while only input can change anything.
    pub fn deadline(&self) -> Option<u64> {
        match self.phase {
            Phase::Idle => self.moved.filter(|_| self.scroll.is_some()).map(|t| t + QUIET_US),
            Phase::Armed { since } => Some(since + self.config.delay_us),
            Phase::Going { last } => Some(last + (1e6 / self.config.rate) as u64),
        }
    }

    /// The scroll due at `t_us`, in the units and with the sign of libinput's.
    pub fn tick(&mut self, t_us: u64) -> Option<(f64, f64)> {
        if self.phase == Phase::Idle
            && let Some(moved) = self.moved.filter(|m| t_us >= m + QUIET_US)
        {
            self.moved = None;
            if let Some(cur) = self.prev {
                self.settle(&cur, moved);
            }
        }
        let period = 1e6 / self.config.rate;
        let us = match self.phase {
            Phase::Armed { since } if t_us >= since + self.config.delay_us => period,
            Phase::Going { last } if t_us > last => ((t_us - last) as f64).min(LATE * period),
            _ => return None,
        };
        self.phase = Phase::Going { last: t_us };
        let amount = self.out * self.speed * us / 1e6;
        (amount != 0.0).then(|| if self.vertical { (0.0, amount) } else { (amount, 0.0) })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The Type Cover's touchpad.
    const PAD: (f64, f64) = (96.2, 52.4);
    const MS: u64 = 1000;

    struct Run {
        pad: EdgeContinue,
        t: u64,
        scrolled: f64,
    }

    impl Run {
        fn new() -> Self {
            Self { pad: EdgeContinue::new(ContinueConfig::default()), t: 0, scrolled: 0.0 }
        }

        /// Every tick due until `to`.
        fn until(&mut self, to: u64) {
            while let Some(at) = self.pad.deadline().filter(|at| *at <= to) {
                self.t = at.max(self.t);
                if let Some((dx, dy)) = self.pad.tick(self.t) {
                    self.scrolled += dx + dy;
                }
                if self.pad.deadline() == Some(at) {
                    break;
                }
            }
            self.t = to;
        }

        /// A frame of fingers at these places, 10 ms after the last.
        fn frame(&mut self, at: &[(f64, f64)]) {
            self.until(self.t + 10 * MS);
            let contacts: Vec<Contact> = at.iter().enumerate().map(|(i, &(x, y))| Contact { id: i as i32, x, y }).collect();
            self.pad.contacts(self.t, PAD, &contacts);
        }

        /// Two fingers going down the pad from `from` to `to` mm, libinput scrolling by `sign` a mm.
        fn scroll(&mut self, from: f64, to: f64, sign: f64) {
            let steps = 20;
            for i in 0..=steps {
                let y = from + (to - from) * i as f64 / steps as f64;
                self.frame(&[(40.0, y), (55.0, y)]);
                if i > 0 {
                    self.pad.scrolled(0.0, sign * (to - from) / steps as f64);
                }
            }
        }

        fn rest(&mut self, ms: u64) -> f64 {
            let before = self.scrolled;
            self.until(self.t + ms * MS);
            self.scrolled - before
        }
    }

    #[test]
    fn a_scroll_resting_at_the_edge_goes_on_until_the_fingers_lift() {
        let mut run = Run::new();
        run.scroll(20.0, 51.9, 1.0);
        assert_eq!(run.rest(95), 0.0, "not before they have rested 100 ms");
        let went = run.rest(1000);
        assert!((went - 1625.0).abs() < 20.0, "a second at the edge: {went}");
        run.frame(&[]);
        run.pad.ended();
        assert_eq!(run.rest(500), 0.0, "lifted");
    }

    #[test]
    fn it_goes_the_way_libinput_scrolled() {
        for sign in [1.0, -1.0] {
            let mut run = Run::new();
            run.scroll(20.0, 51.9, sign);
            assert!(run.rest(500) * sign > 0.0, "natural scrolling or not, as before");
            let mut up = Run::new();
            up.scroll(30.0, 0.4, sign);
            assert!(up.rest(500) * sign < 0.0, "towards the top edge");
        }
    }

    #[test]
    fn a_still_frame_arms_it_too() {
        let mut run = Run::new();
        run.scroll(20.0, 51.9, 1.0);
        run.frame(&[(40.0, 51.9), (55.0, 51.95)]);
        assert_eq!(run.rest(85), 0.0);
        assert!(run.rest(30) > 0.0, "100 ms after the still frame");
    }

    #[test]
    fn the_middle_and_the_edge_behind_do_nothing() {
        let mut run = Run::new();
        run.scroll(10.0, 30.0, 1.0);
        assert_eq!(run.rest(1000), 0.0, "in the middle");
        let mut run = Run::new();
        run.scroll(20.0, 48.0, 1.0);
        assert_eq!(run.rest(1000), 0.0, "4.4 mm from the edge");
        let mut run = Run::new();
        run.scroll(20.0, 1.0, 1.0);
        run.scroll(1.0, 2.0, 1.0);
        assert_eq!(run.rest(1000), 0.0, "going away from the edge beside it");
    }

    #[test]
    fn only_libinputs_two_finger_scroll_goes_on() {
        let mut run = Run::new();
        for i in 0..=20 {
            let y = 20.0 + 31.9 * i as f64 / 20.0;
            run.frame(&[(40.0, y), (55.0, y)]);
        }
        assert_eq!(run.rest(1000), 0.0, "two fingers libinput did not scroll with: a pinch");

        let mut run = Run::new();
        for i in 0..=20 {
            run.frame(&[(40.0, 20.0 + 31.9 * i as f64 / 20.0)]);
            run.pad.scrolled(0.0, 1.5);
        }
        assert_eq!(run.rest(1000), 0.0, "one finger");

        let mut run = Run::new();
        run.scroll(20.0, 51.9, 1.0);
        run.frame(&[(40.0, 51.9), (55.0, 51.9), (70.0, 51.9)]);
        assert_eq!(run.rest(1000), 0.0, "a third finger");

        let mut run = Run::new();
        run.scroll(20.0, 51.9, 1.0);
        run.pad.ended();
        assert_eq!(run.rest(1000), 0.0, "a press or a gesture took the touchpad");
    }

    #[test]
    fn moving_away_or_back_ends_it_at_once() {
        let mut run = Run::new();
        run.scroll(20.0, 51.9, 1.0);
        assert!(run.rest(400) > 0.0);
        run.frame(&[(40.0, 51.0), (55.0, 51.0)]);
        assert!(!run.pad.going(), "0.9 mm in a frame");
        run.frame(&[(40.0, 51.0), (55.0, 51.0)]);
        assert_eq!(run.rest(1000), 0.0, "and resting there after going back is no scroll towards the edge");

        let mut run = Run::new();
        run.scroll(20.0, 51.9, 1.0);
        assert!(run.rest(400) > 0.0);
        run.pad.scrolled(0.0, -0.5);
        assert!(!run.pad.going(), "libinput scrolled the other way");

        let mut run = Run::new();
        run.scroll(20.0, 51.9, 1.0);
        assert!(run.rest(400) > 0.0);
        for i in 1..=20 {
            let y = 51.9 - 0.2 * i as f64;
            run.frame(&[(40.0, y), (55.0, y)]);
        }
        assert!(!run.pad.going(), "crept out of the zone, 0.2 mm a frame");
    }

    #[test]
    fn the_speed_follows_the_distance_as_measured() {
        let at = |mm: f64, curve: Curve| {
            let mut run = Run::new();
            run.pad.config.curve = curve;
            run.scroll(20.0, PAD.1 - mm, 1.0);
            run.rest(150);
            run.rest(1000)
        };
        for (mm, speed) in [(0.5, 1625.0), (1.0, 1625.0), (1.5, 812.5), (2.0, 450.0), (2.9, 45.0)] {
            let went = at(mm, Curve::Measured);
            assert!((went - speed).abs() < speed * 0.03 + 1.0, "{mm} mm: {went}");
        }
        assert!((at(1.5, Curve::Linear) - 812.5).abs() < 20.0);
        assert!((at(0.75, Curve::Ease) - 1625.0 * 0.84375).abs() < 30.0);

        let mut run = Run::new();
        run.scroll(20.0, 51.9, 1.0);
        run.rest(150);
        for i in 1..=30 {
            let back = 0.1 * i as f64;
            run.frame(&[(40.0, 51.9 - back.min(1.0)), (55.0, 51.9 - back.min(1.5))]);
        }
        let went = run.rest(1000);
        assert!((went - 812.5).abs() < 20.0, "crept back to 1.5 and 2 mm: the nearer finger's distance, live: {went}");
    }

    #[test]
    fn sideways_too() {
        let mut run = Run::new();
        for i in 0..=20 {
            let x = 60.0 + 35.0 * i as f64 / 20.0;
            run.frame(&[(x, 20.0), (x, 35.0)]);
            run.pad.scrolled(-1.75, 0.0);
        }
        let went = run.rest(1000);
        assert!(went < -1000.0, "towards the right edge, the way libinput scrolled: {went}");
    }
}
