//! A radio switched on or off (Wi-Fi, Bluetooth), followed from the switch until its service
//! says it is there. The shell and the settings app show the wait from this and take no second
//! switch while the radio is still turning. Every limit is a backstop: what ends a wait is the
//! service's state, as fast or slow as the machine's radio is.

use std::time::{Duration, Instant};

/// Longer than a radio should take to power on or off: past it, the switch failed.
pub const TURN_LIMIT: Duration = Duration::from_secs(20);
/// How long Wi-Fi, once on, is followed looking for and joining a network it knows.
pub(crate) const JOIN_LIMIT: Duration = Duration::from_secs(45);
/// How often a wait is read again.
pub const POLL: Duration = Duration::from_millis(250);
/// How long a finished scan may lead to nothing before there is taken to be nothing to join.
const SETTLE: Duration = Duration::from_secs(1);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Phase {
    /// On its way to the state asked.
    Turning,
    /// On, looking for a network it knows (Wi-Fi).
    Looking,
    /// On, joining one (Wi-Fi).
    Joining,
    /// There.
    Done,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Step {
    /// Still on the way; the phase to show.
    Wait(Phase),
    Done,
    /// It did not get there in time.
    Failed,
}

/// A wait on one switch, fed what the service says each time it is read.
#[derive(Clone, Debug)]
pub struct Follow {
    start: Instant,
    /// When it was first seen on, and the scan it had then.
    up: Option<(Instant, Option<i64>)>,
    /// When a scan newer than that one was first seen.
    scanned: Option<Instant>,
}

impl Follow {
    pub fn new(now: Instant) -> Self {
        Self {
            start: now,
            up: None,
            scanned: None,
        }
    }

    /// `phase` as read now, and the time of the device's last scan where there is one (Wi-Fi's
    /// LastScan): the scan that finds nothing to join ends the looking.
    pub fn step(&mut self, phase: Phase, last_scan: Option<i64>, now: Instant) -> Step {
        match phase {
            Phase::Done => Step::Done,
            Phase::Turning if now.duration_since(self.start) > TURN_LIMIT => Step::Failed,
            Phase::Turning => Step::Wait(Phase::Turning),
            Phase::Looking | Phase::Joining => {
                let (up, scan) = *self.up.get_or_insert((now, last_scan));
                if self.scanned.is_none() && last_scan.is_some() && last_scan != scan {
                    self.scanned = Some(now);
                }
                let nothing = phase == Phase::Looking
                    && self
                        .scanned
                        .is_some_and(|t| now.duration_since(t) >= SETTLE);
                if nothing || now.duration_since(up) > JOIN_LIMIT {
                    Step::Done
                } else {
                    Step::Wait(phase)
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_radio_that_never_turns_fails_at_the_limit() {
        let t = Instant::now();
        let mut f = Follow::new(t);
        assert_eq!(
            f.step(Phase::Turning, None, t + Duration::from_secs(1)),
            Step::Wait(Phase::Turning)
        );
        assert_eq!(
            f.step(Phase::Turning, None, t + TURN_LIMIT + POLL),
            Step::Failed
        );
        assert_eq!(Follow::new(t).step(Phase::Done, None, t + POLL), Step::Done);
    }

    #[test]
    fn looking_ends_when_a_scan_finds_nothing_to_join() {
        let t = Instant::now();
        let at = |ms: u64| t + Duration::from_millis(ms);
        let mut f = Follow::new(t);
        assert_eq!(
            f.step(Phase::Turning, Some(5), at(100)),
            Step::Wait(Phase::Turning)
        );
        assert_eq!(
            f.step(Phase::Looking, Some(5), at(200)),
            Step::Wait(Phase::Looking)
        );
        assert_eq!(
            f.step(Phase::Looking, Some(5), at(5000)),
            Step::Wait(Phase::Looking),
            "the old scan says nothing"
        );
        assert_eq!(
            f.step(Phase::Looking, Some(9), at(7000)),
            Step::Wait(Phase::Looking),
            "a new scan, a moment to join from it"
        );
        assert_eq!(f.step(Phase::Looking, Some(9), at(8100)), Step::Done);
    }

    #[test]
    fn joining_is_followed_past_the_scan() {
        let t = Instant::now();
        let at = |ms: u64| t + Duration::from_millis(ms);
        let mut f = Follow::new(t);
        assert_eq!(
            f.step(Phase::Looking, Some(1), at(0)),
            Step::Wait(Phase::Looking)
        );
        assert_eq!(
            f.step(Phase::Joining, Some(2), at(7000)),
            Step::Wait(Phase::Joining)
        );
        assert_eq!(
            f.step(Phase::Joining, Some(2), at(9000)),
            Step::Wait(Phase::Joining)
        );
        assert_eq!(f.step(Phase::Done, Some(2), at(10000)), Step::Done);
        assert_eq!(
            f.step(Phase::Joining, Some(2), at(0) + JOIN_LIMIT + POLL),
            Step::Done,
            "left to join on its own"
        );
    }
}
