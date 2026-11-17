//! A two-finger scroll that comes to rest at the edge of the touchpad it was heading for goes on
//! at a steady pace until a finger lifts or clearly moves: for long pages and scrollback on a
//! small pad. libinput says how the scroll went (its sign carries natural scrolling, its pace is
//! the content's) and the touchpad's own contacts say where the fingers are; libinput sends
//! nothing while they rest.

use std::collections::VecDeque;

/// Fingers staying within this of where they stopped are at rest: a resting fingertip's place
/// wanders a few tenths of a mm.
const REST_MM: f64 = 0.5;
/// The pace of the scroll is taken over this long before the fingers came to rest, and libinput's
/// scroll for the frame they stopped in may come this long after it.
const PACE_US: u64 = 300_000;
const SLACK_US: u64 = 30_000;
const SHORTEST_US: u64 = 50_000;
/// libinput's scroll is kept for the longest rest before going on and the pace before it.
const KEPT_US: u64 = 3_000_000;
/// The scroll that goes on reaches its speed over this long, so one begun by a pause not meant
/// for it has moved little by the time the fingers lift.
const RAMP_US: u64 = 300_000;
const PERIOD_US: u64 = 8_000;
/// A late tick scrolls for this many periods at most.
const LATE: u64 = 4;
/// Where the fingers rest follows them this fast while the scroll goes on: a hand tiring over a
/// long page drifts, a finger meaning to end it moves many times faster.
const DRIFT_MM_S: f64 = 0.5;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ContinueConfig {
    /// The finger nearest the edge rests this close to it.
    pub edge_mm: f64,
    /// The scroll going on is never slower or faster than these, in the scroll's own units
    /// (logical pixels) a second.
    pub slowest: f64,
    pub fastest: f64,
    /// The share of the pace the fingers scrolled at as they came to the edge.
    pub follow: f64,
    /// The rest before the scroll goes on.
    pub delay_us: u64,
    /// A finger moving this far from where it rested ends the scroll going on.
    pub leave_mm: f64,
}

impl Default for ContinueConfig {
    fn default() -> Self {
        Self { edge_mm: 4.0, slowest: 20.0, fastest: 400.0, follow: 0.1, delay_us: 250_000, leave_mm: 1.5 }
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

/// What ended a scroll going on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum End {
    /// Fewer than two fingers are left.
    Lifted,
    /// More than two are down.
    Extra,
    /// A finger moved further than `leave_mm`.
    Moved,
    /// libinput's scroll ended.
    Stopped,
    /// A press, another gesture or the session going away took the touchpad.
    Taken,
}

/// What became of fingers that rested for the delay.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Verdict {
    /// The scroll goes on at this speed.
    Goes { speed: f64 },
    /// libinput was not scrolling as they came to rest, or they had not been seen moving.
    NoScroll,
    /// The finger nearest the edge they went towards is further from it than `edge_mm`.
    Outside,
}

/// What was decided and why, for the record of a trial.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Note {
    Rest {
        at: u64,
        since: u64,
        fingers: [(f64, f64); 2],
        vertical: bool,
        /// From the nearer finger to the edge headed for [mm]; none without a heading.
        to_edge: Option<f64>,
        /// libinput's scroll before the rest, units a second.
        pace: f64,
        verdict: Verdict,
    },
    End {
        at: u64,
        why: End,
        fingers: Option<[(f64, f64); 2]>,
        /// How far the finger that moved most was last seen from where it rested [mm].
        moved: f64,
        ran_us: u64,
        sent: f64,
    },
}

#[derive(Debug, Clone, Copy, PartialEq)]
struct Rest {
    at: Pair,
    since: u64,
    judged: bool,
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Phase {
    Idle,
    Going { since: u64, last: u64, speed: f64, sent: f64 },
}

#[derive(Debug, Clone)]
pub struct EdgeContinue {
    pub config: ContinueConfig,
    /// The touchpad's width and height [mm].
    size: (f64, f64),
    seen: Option<(u64, Pair)>,
    rest: Option<Rest>,
    /// The way the fingers' middle last went [mm].
    heading: (f64, f64),
    /// libinput's scroll, each with when it came.
    scrolls: VecDeque<(u64, f64, f64)>,
    phase: Phase,
    vertical: bool,
    /// The sign of the scroll that goes on.
    out: f64,
    notes: Option<Vec<Note>>,
}

fn apart(a: &Pair, b: &Pair) -> f64 {
    let d = |a: Contact, b: Contact| (a.x - b.x).hypot(a.y - b.y);
    d(a[0], b[0]).max(d(a[1], b[1]))
}

fn middle(p: &Pair) -> (f64, f64) {
    ((p[0].x + p[1].x) / 2.0, (p[0].y + p[1].y) / 2.0)
}

fn places(p: &Pair) -> [(f64, f64); 2] {
    [(p[0].x, p[0].y), (p[1].x, p[1].y)]
}

impl EdgeContinue {
    pub fn new(config: ContinueConfig) -> Self {
        Self { config, size: (0.0, 0.0), seen: None, rest: None, heading: (0.0, 0.0), scrolls: VecDeque::new(), phase: Phase::Idle, vertical: true, out: 0.0, notes: None }
    }

    /// The scroll is going on by itself.
    pub fn going(&self) -> bool {
        matches!(self.phase, Phase::Going { .. })
    }

    /// Keeps what is decided from now on for `notes`, or stops keeping it.
    pub fn noting(&mut self, on: bool) {
        self.notes = on.then(Vec::new);
    }

    pub fn notes(&mut self) -> Vec<Note> {
        self.notes.as_mut().map(std::mem::take).unwrap_or_default()
    }

    /// libinput's finger scroll went on by this much at `t_us`.
    pub fn scrolled(&mut self, t_us: u64, dx: f64, dy: f64) {
        if dx == 0.0 && dy == 0.0 {
            return;
        }
        while self.scrolls.front().is_some_and(|s| s.0 + KEPT_US < t_us) {
            self.scrolls.pop_front();
        }
        self.scrolls.push_back((t_us, dx, dy));
    }

    /// libinput's scroll ended (the fingers lifted), or something else has the touchpad now.
    pub fn ended(&mut self, t_us: u64, why: End) {
        self.scrolls.clear();
        self.end(t_us, why);
    }

    fn end(&mut self, at: u64, why: End) {
        if let Phase::Going { since, sent, .. } = std::mem::replace(&mut self.phase, Phase::Idle)
            && let Some(notes) = &mut self.notes
        {
            let fingers = self.seen.map(|(_, p)| p);
            let moved = fingers.zip(self.rest).map_or(0.0, |(p, rest)| apart(&p, &rest.at));
            notes.push(Note::End { at, why, fingers: fingers.map(|p| places(&p)), moved, ran_us: at.saturating_sub(since), sent });
        }
    }

    /// The fingers on a touchpad of `size` [mm] as of one frame. Anything but two is no scroll.
    pub fn contacts(&mut self, t_us: u64, size: (f64, f64), contacts: &[Contact]) {
        self.size = size;
        let &[a, b] = contacts else {
            self.end(t_us, if contacts.len() < 2 { End::Lifted } else { End::Extra });
            (self.seen, self.rest) = (None, None);
            return;
        };
        let cur = if a.id <= b.id { [a, b] } else { [b, a] };
        let Some(rest) = self.rest.filter(|r| r.at[0].id == cur[0].id && r.at[1].id == cur[1].id) else {
            self.end(t_us, End::Lifted);
            self.seen = Some((t_us, cur));
            self.rest = Some(Rest { at: cur, since: t_us, judged: false });
            self.heading = (0.0, 0.0);
            return;
        };
        let before = self.seen.replace((t_us, cur));
        let going = self.going();
        let mut at = rest.at;
        if going && let Some((was, held)) = before {
            // Towards where they were until this frame: a touchpad may tell nothing while they rest.
            let reach = DRIFT_MM_S * t_us.saturating_sub(was) as f64 / 1e6;
            for (p, c) in at.iter_mut().zip(&held) {
                let (dx, dy) = (c.x - p.x, c.y - p.y);
                let k = (reach / dx.hypot(dy)).min(1.0);
                if k.is_finite() {
                    (p.x, p.y) = (p.x + dx * k, p.y + dy * k);
                }
            }
        }
        let moved = apart(&cur, &at);
        if moved > if going { self.config.leave_mm } else { REST_MM } {
            let (to, from) = (middle(&cur), middle(&rest.at));
            let step = (to.0 - from.0, to.1 - from.1);
            let turned = step.0 * self.heading.0 + step.1 * self.heading.1 < 0.0;
            // Only the stroke that came to rest tells the edge: not the one before a rest or a turn.
            self.heading = if rest.judged || turned { step } else { (self.heading.0 * 0.5 + step.0, self.heading.1 * 0.5 + step.1) };
            self.rest = Some(Rest { at, ..rest });
            self.end(t_us, End::Moved);
            self.rest = Some(Rest { at: cur, since: t_us, judged: false });
        } else {
            self.rest = Some(Rest { at, ..rest });
        }
    }

    /// How far a finger is from the edge the fingers went towards.
    fn to_edge(&self, c: &Contact) -> Option<f64> {
        let (at, size, toward) = if self.vertical { (c.y, self.size.1, self.heading.1) } else { (c.x, self.size.0, self.heading.0) };
        (toward != 0.0).then(|| (if toward > 0.0 { size - at } else { at }).max(0.0))
    }

    /// The fingers have rested for the delay: at the edge the scroll was heading for it goes on,
    /// at a share of the pace they came there with.
    fn judge(&mut self, at: u64) {
        let Some(rest) = &mut self.rest else { return };
        rest.judged = true;
        if let Some((_, now)) = self.seen {
            rest.at = now;
        }
        let (since, pair) = (rest.since, rest.at);
        let stroke = || self.scrolls.iter().filter(|s| s.0 + PACE_US >= since && s.0 <= since + SLACK_US);
        let (dx, dy) = stroke().fold((0.0, 0.0), |(dx, dy), s| (dx + s.1, dy + s.2));
        self.vertical = dy.abs() >= dx.abs();
        let of = |s: &(u64, f64, f64)| if self.vertical { s.2 } else { s.1 };
        let along = if self.vertical { dy } else { dx };
        // What came after the first of them came over the time from it to the last.
        let pace = stroke().next().zip(stroke().last()).map_or(0.0, |(first, last)| (along - of(first)).abs() * 1e6 / (last.0 - first.0).max(SHORTEST_US) as f64);
        let to_edge = self.to_edge(&pair[0]).zip(self.to_edge(&pair[1])).map(|(a, b)| a.min(b));
        let verdict = match to_edge {
            Some(mm) if along != 0.0 && mm <= self.config.edge_mm + 1e-9 => Verdict::Goes { speed: (self.config.follow * pace).clamp(self.config.slowest, self.config.fastest.max(self.config.slowest)) },
            Some(_) if along != 0.0 => Verdict::Outside,
            _ => Verdict::NoScroll,
        };
        if let Verdict::Goes { speed } = verdict {
            self.out = along.signum();
            self.phase = Phase::Going { since: at, last: at, speed, sent: 0.0 };
        }
        if let Some(notes) = &mut self.notes {
            notes.push(Note::Rest { at, since, fingers: places(&pair), vertical: self.vertical, to_edge, pace, verdict });
        }
    }

    /// When `tick` is due next; none while only input can change anything.
    pub fn deadline(&self) -> Option<u64> {
        match self.phase {
            Phase::Idle => self.rest.filter(|r| !r.judged && !self.scrolls.is_empty()).map(|r| r.since + self.config.delay_us),
            Phase::Going { last, .. } => Some(last + PERIOD_US),
        }
    }

    /// The scroll due at `t_us`, in the units and with the sign of libinput's.
    pub fn tick(&mut self, t_us: u64) -> Option<(f64, f64)> {
        if self.phase == Phase::Idle && self.deadline().is_some_and(|due| t_us >= due) {
            self.judge(t_us);
            return None;
        }
        let Phase::Going { since, last, speed, sent } = &mut self.phase else { return None };
        if t_us <= *last {
            return None;
        }
        let us = (t_us - *last).min(LATE * PERIOD_US);
        let ramp = ((t_us - *since) as f64 / RAMP_US as f64).min(1.0);
        let amount = self.out * *speed * ramp * us as f64 / 1e6;
        *last = t_us;
        *sent += amount;
        Some(if self.vertical { (0.0, amount) } else { (amount, 0.0) })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The Type Cover's touchpad.
    const PAD: (f64, f64) = (96.2, 52.4);
    const MS: u64 = 1000;
    /// libinput's scroll for a mm of the fingers' way.
    const PER_MM: f64 = 12.0;

    struct Run {
        pad: EdgeContinue,
        t: u64,
        scrolled: f64,
    }

    impl Run {
        fn new() -> Self {
            let mut pad = EdgeContinue::new(ContinueConfig::default());
            pad.noting(true);
            Self { pad, t: 0, scrolled: 0.0 }
        }

        /// Every tick due until `to`.
        fn until(&mut self, to: u64) {
            while let Some(at) = self.pad.deadline().filter(|at| *at <= to) {
                self.t = at.max(self.t);
                if let Some((dx, dy)) = self.pad.tick(self.t) {
                    self.scrolled += dx + dy;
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

        /// Two fingers, the second 6 mm behind, going down the pad from `from` to `to` mm at
        /// `mm_s`, libinput scrolling by `sign` times their way.
        fn stroke(&mut self, from: f64, to: f64, mm_s: f64, sign: f64) {
            let steps = ((to - from).abs() / mm_s * 100.0).round().max(1.0) as usize;
            let back = 6.0 * (to - from).signum();
            for i in 0..=steps {
                let y = from + (to - from) * i as f64 / steps as f64;
                self.frame(&[(40.0, y), (55.0, y - back)]);
                if i > 0 {
                    self.pad.scrolled(self.t, 0.0, sign * PER_MM * (to - from) / steps as f64);
                }
            }
        }

        fn rest(&mut self, ms: u64) -> f64 {
            let before = self.scrolled;
            self.until(self.t + ms * MS);
            self.scrolled - before
        }

        fn lift(&mut self) {
            self.frame(&[]);
            self.pad.ended(self.t, End::Stopped);
        }

        fn speed(&mut self) -> Option<f64> {
            self.pad.notes().iter().rev().find_map(|n| match n {
                Note::Rest { verdict: Verdict::Goes { speed }, .. } => Some(*speed),
                _ => None,
            })
        }

        fn ended(&mut self) -> Option<End> {
            self.pad.notes().iter().rev().find_map(|n| match n {
                Note::End { why, .. } => Some(*why),
                _ => None,
            })
        }
    }

    #[test]
    fn a_scroll_resting_at_the_edge_goes_on_until_the_fingers_lift() {
        let mut run = Run::new();
        run.stroke(20.0, 51.0, 30.0, 1.0);
        assert_eq!(run.rest(245), 0.0, "not before they have rested 250 ms");
        run.rest(305);
        let went = run.rest(1000);
        assert!((went - 36.0).abs() < 1.0, "a tenth of the 360 a second they came with: {went}");
        run.frame(&[(40.0, 51.4), (55.0, 45.0)]);
        run.lift();
        assert_eq!(run.rest(500), 0.0, "lifted");
        let notes = run.pad.notes();
        assert!(matches!(notes[..], [.., Note::End { why: End::Lifted, moved, .. }] if (moved - 0.4).abs() < 0.02), "and how far the fingers had crept is kept: {notes:?}");
    }

    #[test]
    fn it_begins_gently() {
        let mut run = Run::new();
        run.stroke(20.0, 51.0, 100.0, 1.0);
        run.rest(250);
        let first = run.rest(100);
        let whole = run.rest(100);
        assert!(first > 0.0 && first < 0.25 * 12.0, "a sixth of the speed over the first 100 ms: {first}");
        assert!(first < whole);
        run.rest(100);
        let whole = run.rest(100);
        assert!((whole - 12.0).abs() < 1.0, "120 a second from 300 ms on: {whole}");
    }

    #[test]
    fn it_goes_the_way_libinput_scrolled() {
        for sign in [1.0, -1.0] {
            let mut run = Run::new();
            run.stroke(20.0, 51.0, 60.0, sign);
            assert!(run.rest(800) * sign > 0.0, "natural scrolling or not, as before");
            let mut up = Run::new();
            up.stroke(30.0, 1.0, 60.0, sign);
            assert!(up.rest(800) * sign < 0.0, "towards the top edge");
        }
    }

    #[test]
    fn the_speed_is_a_share_of_the_pace_they_came_with_between_the_slowest_and_the_fastest() {
        let speed = |mm_s: f64, config: ContinueConfig| {
            let mut run = Run::new();
            run.pad.config = config;
            run.stroke(10.0, 51.0, mm_s, 1.0);
            run.rest(300);
            run.speed().unwrap()
        };
        let d = ContinueConfig::default();
        for (mm_s, px_s) in [(5.0, 20.0), (30.0, 36.0), (100.0, 120.0), (250.0, 300.0), (500.0, 400.0)] {
            let got = speed(mm_s, d);
            assert!((got - px_s).abs() < px_s * 0.05, "{mm_s} mm/s: {got}");
        }
        assert_eq!(speed(100.0, ContinueConfig { follow: 0.0, ..d }), 20.0, "following nothing: the slowest, always");
        assert_eq!(speed(100.0, ContinueConfig { slowest: 80.0, fastest: 80.0, ..d }), 80.0, "one speed");
        assert_eq!(speed(100.0, ContinueConfig { slowest: 80.0, fastest: 30.0, ..d }), 80.0);

        // Slowing into the edge: the pace of the last 300 ms, not of the sweep before.
        let mut run = Run::new();
        run.stroke(10.0, 40.0, 200.0, 1.0);
        run.stroke(40.0, 51.0, 30.0, 1.0);
        run.rest(300);
        let got = run.speed().unwrap();
        assert!((got - 36.0).abs() < 3.0, "{got}");
    }

    #[test]
    fn the_speed_does_not_follow_the_fingers_once_it_goes() {
        let mut run = Run::new();
        run.stroke(20.0, 50.0, 100.0, 1.0);
        run.rest(600);
        let before = run.rest(500);
        // A lifting finger's place creeps towards the edge by a mm before it is gone.
        let from = run.scrolled;
        for i in 1..=5 {
            run.frame(&[(40.0, 50.0 + 0.2 * i as f64), (55.0, 44.0)]);
        }
        run.rest(450);
        let during = run.scrolled - from;
        assert!((during - before).abs() < 1.5, "{before} then {during}");
    }

    #[test]
    fn the_nearer_finger_is_the_one_at_the_edge() {
        let mut run = Run::new();
        run.stroke(20.0, 49.0, 60.0, 1.0);
        assert!(run.rest(800) > 0.0, "3.4 mm, the other finger 9.4 mm");
        let mut run = Run::new();
        run.stroke(20.0, 47.5, 60.0, 1.0);
        assert_eq!(run.rest(1000), 0.0, "4.9 mm from the edge");
        assert!(matches!(run.pad.notes()[..], [Note::Rest { verdict: Verdict::Outside, to_edge: Some(mm), .. }] if (mm - 4.9).abs() < 0.01));
    }

    #[test]
    fn the_middle_and_the_edge_behind_do_nothing() {
        let mut run = Run::new();
        run.stroke(10.0, 30.0, 60.0, 1.0);
        assert_eq!(run.rest(1000), 0.0, "in the middle");
        let mut run = Run::new();
        run.stroke(20.0, 1.0, 60.0, 1.0);
        run.stroke(1.0, 3.0, 60.0, 1.0);
        assert_eq!(run.rest(1000), 0.0, "going away from the edge beside it");
    }

    #[test]
    fn a_pause_shorter_than_the_delay_is_no_rest() {
        let mut run = Run::new();
        run.stroke(20.0, 51.0, 60.0, 1.0);
        run.rest(200);
        run.stroke(51.0, 30.0, 60.0, 1.0);
        assert_eq!(run.scrolled, 0.0, "turned back after 200 ms");
        run.rest(1000);
        assert_eq!(run.scrolled, 0.0);

        // Creeping on, a mm every 100 ms, is no rest either.
        let mut run = Run::new();
        run.stroke(20.0, 49.0, 60.0, 1.0);
        run.stroke(49.0, 52.0, 10.0, 1.0);
        assert_eq!(run.scrolled, 0.0);
    }

    #[test]
    fn only_libinputs_two_finger_scroll_goes_on() {
        let mut run = Run::new();
        for i in 0..=20 {
            let y = 20.0 + 31.0 * i as f64 / 20.0;
            run.frame(&[(40.0, y), (55.0, y)]);
        }
        assert_eq!(run.rest(1000), 0.0, "two fingers libinput did not scroll with: a pinch");
        assert_eq!(run.pad.deadline(), None);

        let mut run = Run::new();
        for i in 0..=20 {
            run.frame(&[(40.0, 20.0 + 31.0 * i as f64 / 20.0)]);
            run.pad.scrolled(run.t, 0.0, 1.5);
        }
        assert_eq!(run.rest(1000), 0.0, "one finger");

        let mut run = Run::new();
        run.stroke(20.0, 51.0, 60.0, 1.0);
        run.frame(&[(40.0, 51.0), (55.0, 45.0), (70.0, 51.0)]);
        assert_eq!(run.rest(1000), 0.0, "a third finger");

        let mut run = Run::new();
        run.stroke(20.0, 51.0, 60.0, 1.0);
        run.pad.ended(run.t, End::Taken);
        assert_eq!(run.rest(1000), 0.0, "a press or a gesture took the touchpad");
    }

    #[test]
    fn what_a_resting_finger_does_goes_on_and_a_meant_move_ends_it() {
        let mut run = Run::new();
        run.stroke(20.0, 50.0, 60.0, 1.0);
        run.rest(600);
        // Trembling by 0.3 mm, and libinput scrolling a little each way with it.
        for i in 0..100 {
            let wobble = if i % 2 == 0 { 0.3 } else { -0.3 };
            run.frame(&[(40.0 + wobble, 50.0 - wobble), (55.0, 44.0 + wobble)]);
            run.pad.scrolled(run.t, 0.0, -wobble * PER_MM);
        }
        assert!(run.pad.going(), "trembling");
        // An adjustment: a mm back within 100 ms, held.
        for i in 1..=10 {
            run.frame(&[(40.0, 50.0 - 0.1 * i as f64), (55.0, 44.0 - 0.1 * i as f64)]);
        }
        run.rest(500);
        assert!(run.pad.going(), "1 mm back");
        // Drifting 3 mm over 12 s.
        for i in 1..=1200 {
            run.frame(&[(40.0 + 0.0025 * i as f64, 49.0), (55.0 + 0.0025 * i as f64, 43.0)]);
        }
        assert!(run.pad.going(), "0.25 mm/s for 12 s");
        assert_eq!(run.ended(), None);

        // Clearly back: 2 mm in 100 ms.
        for i in 1..=10 {
            run.frame(&[(43.0, 49.0 - 0.2 * i as f64), (58.0, 43.0 - 0.2 * i as f64)]);
        }
        assert!(!run.pad.going());
        assert!(matches!(run.pad.notes()[..], [Note::End { why: End::Moved, moved, .. }] if moved > 1.5 && moved < 1.8));
        assert_eq!(run.rest(1000), 0.0, "and resting there after going back is no scroll towards the edge");
    }

    #[test]
    fn a_touchpad_silent_while_they_rest_tells_the_move_all_the_same() {
        let mut run = Run::new();
        run.stroke(20.0, 50.0, 60.0, 1.0);
        assert!(run.rest(5000) > 0.0, "no frame for 5 s");
        run.frame(&[(40.0, 48.0), (55.0, 42.0)]);
        assert_eq!(run.ended(), Some(End::Moved), "2 mm in the first frame after");
    }

    #[test]
    fn pushing_on_towards_the_edge_ends_it_and_the_rest_after_goes_on_slowly() {
        let mut run = Run::new();
        run.stroke(20.0, 50.0, 200.0, 1.0);
        run.rest(600);
        assert!(run.speed().is_some_and(|s| (s - 240.0).abs() < 1.0));
        run.stroke(50.0, 52.0, 10.0, 1.0);
        assert_eq!(run.ended(), Some(End::Moved));
        run.rest(300);
        assert_eq!(run.speed(), Some(20.0), "a nudge's pace: the slowest");
    }

    #[test]
    fn one_finger_lifting_or_libinputs_stop_ends_it_at_once() {
        let mut run = Run::new();
        run.stroke(20.0, 51.0, 60.0, 1.0);
        run.rest(600);
        run.frame(&[(40.0, 51.0)]);
        assert!(!run.pad.going());
        assert_eq!(run.rest(500), 0.0);

        let mut run = Run::new();
        run.stroke(20.0, 51.0, 60.0, 1.0);
        run.rest(600);
        run.pad.ended(run.t, End::Stopped);
        assert_eq!(run.ended(), Some(End::Stopped));
        assert_eq!(run.rest(500), 0.0);
    }

    #[test]
    fn a_late_tick_makes_up_four_periods_at_most() {
        let mut run = Run::new();
        run.stroke(20.0, 51.0, 100.0, 1.0);
        run.rest(1000);
        run.t += 500 * MS;
        let (_, dy) = run.pad.tick(run.t).unwrap();
        assert!((dy - 120.0 * 0.032).abs() < 1e-9, "{dy}");
    }

    #[test]
    fn sideways_too() {
        let mut run = Run::new();
        for i in 0..=20 {
            let x = 60.0 + 35.0 * i as f64 / 20.0;
            run.frame(&[(x, 20.0), (x - 4.0, 35.0)]);
            run.pad.scrolled(run.t, -21.0, 0.0);
        }
        let went = run.rest(1250);
        assert!((went + 210.0 * 0.85).abs() < 3.0, "towards the right edge, the way libinput scrolled, a tenth of 2100 a second: {went}");
    }
}
