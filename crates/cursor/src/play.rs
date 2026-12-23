//! Which frame is shown when. A cursor moves while it is used and comes to rest when it is left
//! alone, at the end of a turn so that it does not stop halfway; at rest nothing is due, so
//! nothing is drawn. All of it follows from three times, so any moment can be asked about.

use std::time::Duration;

/// Left alone this long, the turn under way is its last.
pub const REST_AFTER: Duration = Duration::from_secs(3);
/// The same for a shape that says something is at work.
pub const BUSY_REST_AFTER: Duration = Duration::from_secs(60);
/// The pointer counts as moving this long after its last motion.
const MOVING_FOR: Duration = Duration::from_millis(150);
/// No frame is shown shorter, whatever a theme asks for.
pub const MIN_FRAME: Duration = Duration::from_millis(16);

/// The frames of a shape, by when they are shown.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Part {
    /// Turn after turn while the pointer is in use.
    Frames,
    /// In their stead while it moves.
    Moving,
    /// Once when it is left alone; the last one stays.
    Rest,
}

/// How long each frame of each part is shown.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Timing {
    pub frames: Vec<Duration>,
    pub moving: Vec<Duration>,
    pub rest: Vec<Duration>,
    /// Something is at work: it goes on for `BUSY_REST_AFTER`.
    pub busy: bool,
}

/// A frame, and in how long another takes its place; `None` when none does until the pointer
/// moves.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Shown {
    pub part: Part,
    pub index: usize,
    pub next: Option<Duration>,
}

impl Shown {
    const STILL: Self = Self {
        part: Part::Frames,
        index: 0,
        next: None,
    };
}

/// When the pointer began and last moved, and when its shape appeared, on one clock.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Play {
    /// The shape appeared, or the pointer moved again after a rest.
    since: Duration,
    /// The motion under way, or the last one, began.
    moving_since: Duration,
    moved: Duration,
    /// Last pressed or scrolled.
    used: Duration,
}

impl Play {
    /// Another shape is shown from `now` on.
    pub fn shape_changed(&mut self, now: Duration) {
        self.since = now;
    }

    /// The pointer moves.
    pub fn moved(&mut self, now: Duration, timing: &Timing) {
        if now.saturating_sub(self.moved) >= MOVING_FOR {
            self.moving_since = now;
        }
        if self.resting(now, timing) {
            self.since = now;
        }
        self.moved = now;
    }

    /// It is pressed or scrolls where it is.
    pub fn used(&mut self, now: Duration, timing: &Timing) {
        if self.resting(now, timing) {
            self.since = now;
        }
        self.used = now;
    }

    /// Whether it has come to rest, and using it would start it again.
    fn resting(&self, now: Duration, timing: &Timing) -> bool {
        now >= self.end(timing)
    }

    /// The turns of `frames` begin here.
    fn turns_from(&self, timing: &Timing) -> Duration {
        if timing.moving.is_empty() {
            self.since
        } else {
            self.since.max(self.moved + MOVING_FOR)
        }
    }

    /// The last turn ends here.
    fn end(&self, timing: &Timing) -> Duration {
        let after = if timing.busy {
            BUSY_REST_AFTER
        } else {
            REST_AFTER
        };
        let from = self.turns_from(timing);
        let due = self.moved.max(self.used).max(self.since) + after;
        let turn = turn(&timing.frames);
        if timing.frames.len() < 2 {
            return due;
        }
        let turns = due
            .saturating_sub(from)
            .as_nanos()
            .div_ceil(turn.as_nanos());
        from + turn * turns as u32
    }

    pub fn at(&self, now: Duration, timing: &Timing) -> Shown {
        if !timing.moving.is_empty() && now < self.moved + MOVING_FOR {
            let (index, left) = in_turn(&timing.moving, now.saturating_sub(self.moving_since));
            let still_in = self.moved + MOVING_FOR - now;
            return Shown {
                part: Part::Moving,
                index,
                next: Some(left.map_or(still_in, |left| left.min(still_in))),
            };
        }
        let end = self.end(timing);
        if now < end {
            let (index, left) =
                in_turn(&timing.frames, now.saturating_sub(self.turns_from(timing)));
            return Shown {
                part: Part::Frames,
                index,
                next: left.or((!timing.rest.is_empty()).then(|| end - now)),
            };
        }
        let mut past = now - end;
        let last = timing.rest.len().saturating_sub(1);
        for (index, &shown) in timing.rest.iter().enumerate() {
            if index == last || past < shown {
                return Shown {
                    part: Part::Rest,
                    index,
                    next: (index != last).then(|| shown - past),
                };
            }
            past -= shown;
        }
        Shown::STILL
    }

    /// With motion turned down: the first frame, for good.
    pub fn still() -> Shown {
        Shown::STILL
    }
}

fn turn(frames: &[Duration]) -> Duration {
    frames
        .iter()
        .map(|&f| f.max(MIN_FRAME))
        .sum::<Duration>()
        .max(MIN_FRAME)
}

/// The frame shown `past` the start of a first turn, and how long it stays; one alone stays.
fn in_turn(frames: &[Duration], past: Duration) -> (usize, Option<Duration>) {
    if frames.len() < 2 {
        return (0, None);
    }
    let mut left = (past.as_nanos() % turn(frames).as_nanos()) as u64;
    for (index, &shown) in frames.iter().enumerate() {
        let shown = shown.max(MIN_FRAME).as_nanos() as u64;
        if left < shown {
            return (index, Some(Duration::from_nanos(shown - left)));
        }
        left -= shown;
    }
    (0, Some(MIN_FRAME))
}

#[cfg(test)]
mod tests {
    use super::*;

    const fn ms(n: u64) -> Duration {
        Duration::from_millis(n)
    }

    fn timing(frames: usize, moving: usize, rest: usize) -> Timing {
        Timing {
            frames: vec![ms(100); frames],
            moving: vec![ms(50); moving],
            rest: vec![ms(200); rest],
            busy: false,
        }
    }

    /// Follows `next` from `from` until nothing is due: what was shown, with when.
    fn run(play: &Play, timing: &Timing, from: Duration) -> Vec<(u64, Part, usize)> {
        let mut now = from;
        let mut seen = Vec::new();
        for _ in 0..10_000 {
            let shown = play.at(now, timing);
            seen.push((now.as_millis() as u64, shown.part, shown.index));
            match shown.next {
                Some(next) => {
                    assert!(next > Duration::ZERO, "always further on");
                    now += next;
                }
                None => return seen,
            }
        }
        panic!("never came to rest");
    }

    #[test]
    fn it_stops_on_the_first_frame_at_the_end_of_a_turn() {
        let t = timing(3, 0, 0);
        let mut play = Play::default();
        play.shape_changed(ms(1000));
        play.moved(ms(1000), &t);
        let seen = run(&play, &t, ms(1000));
        assert_eq!(
            seen[..4].iter().map(|s| s.2).collect::<Vec<_>>(),
            [0, 1, 2, 0]
        );
        assert_eq!(*seen.last().unwrap(), (4000, Part::Frames, 0));
        play.moved(ms(1350), &t);
        assert_eq!(
            *run(&play, &t, ms(1400)).last().unwrap(),
            (4600, Part::Frames, 0),
            "3 s after the last motion, then to the end of the turn"
        );
    }

    #[test]
    fn it_moves_again_from_the_first_frame() {
        let t = timing(3, 0, 1);
        let mut play = Play::default();
        play.moved(ms(1000), &t);
        assert_eq!(play.at(ms(60_000), &t).part, Part::Rest);
        assert_eq!(play.at(ms(60_000), &t).next, None);
        play.moved(ms(60_050), &t);
        let shown = play.at(ms(60_050), &t);
        assert_eq!((shown.part, shown.index), (Part::Frames, 0));
        assert_eq!(shown.next, Some(ms(100)));
    }

    #[test]
    fn a_press_wakes_it_without_moving_it() {
        let t = timing(2, 2, 1);
        let mut play = Play::default();
        play.moved(ms(1000), &t);
        assert_eq!(play.at(ms(60_000), &t).part, Part::Rest);
        for at in (60_000..70_000).step_by(500) {
            play.used(ms(at), &t);
            assert_eq!(play.at(ms(at + 499), &t).part, Part::Frames);
        }
        assert_eq!(
            run(&play, &t, ms(70_000)).last().unwrap(),
            &(72_600, Part::Rest, 0)
        );
    }

    #[test]
    fn moving_then_waiting_then_resting() {
        let t = timing(2, 2, 3);
        let mut play = Play::default();
        play.shape_changed(ms(1000));
        for at in (1000..1500).step_by(10) {
            play.moved(ms(at), &t);
        }
        assert_eq!(play.at(ms(1060), &t).part, Part::Moving);
        assert_eq!(
            play.at(ms(1480), &t).index,
            1,
            "its turn is not begun again"
        );
        let seen = run(&play, &t, ms(1490));
        let parts: Vec<Part> = seen.iter().map(|s| s.1).collect();
        assert_eq!(parts[0], Part::Moving);
        let still = seen.iter().find(|s| s.1 == Part::Frames).unwrap();
        assert_eq!(still.0, 1640);
        assert_eq!(
            seen[seen.len() - 3..]
                .iter()
                .map(|s| (s.1, s.2))
                .collect::<Vec<_>>(),
            [(Part::Rest, 0), (Part::Rest, 1), (Part::Rest, 2)]
        );
    }

    #[test]
    fn one_picture_is_never_due() {
        let t = timing(1, 0, 0);
        let mut play = Play::default();
        play.moved(ms(10), &t);
        assert_eq!(play.at(ms(11), &t), Shown::STILL);
        let resting = timing(1, 0, 2);
        assert_eq!(
            play.at(ms(11), &resting).next,
            Some(REST_AFTER - ms(1)),
            "only its rest is"
        );
    }

    #[test]
    fn what_is_at_work_goes_on() {
        let t = Timing {
            busy: true,
            ..timing(2, 0, 0)
        };
        let mut play = Play::default();
        play.shape_changed(ms(0));
        assert!(play.at(ms(30_000), &t).next.is_some());
        assert_eq!(play.at(ms(60_000), &t).next, None);
    }

    #[test]
    fn a_frame_of_no_length_is_not_endless() {
        let t = Timing {
            frames: vec![Duration::ZERO; 4],
            ..Timing::default()
        };
        let mut play = Play::default();
        play.moved(ms(5), &t);
        assert!(run(&play, &t, ms(5)).len() < 300);
    }
}
