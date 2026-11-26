//! When a display's frame is begun: as late before its vblank as the frames lately drawn say is
//! safe, so that what clients commit and what input moves until then is in it. A display learns
//! how long its frames take, keeps a margin on top that widens when a frame begun late misses
//! its vblank and narrows while none does, and begins that long before the vblank. Frames drawn
//! while the shell moves are learned apart from the rest, work and margin both: they take
//! longest and vary most, and a pen over a resting shell is not to pay for them.

use std::{collections::VecDeque, time::Duration};

/// Frames whose work is remembered, of each kind.
const KEPT: usize = 240;
/// Fewer than this and nothing is said yet: frames are begun at once.
const ENOUGH: usize = 8;
/// The share of the remembered frames whose work the lead covers; a rarer long one misses, and
/// the margin answers.
const COVERED: f64 = 0.95;

const MARGIN_START: Duration = Duration::from_micros(1500);
const MARGIN_LEAST: Duration = Duration::from_micros(500);
/// A missed frame widens the margin by this.
const WIDER: Duration = Duration::from_micros(500);
/// So many frames in a row on time narrow it by `NARROWER`.
const QUIET: u32 = 60;
const NARROWER: Duration = Duration::from_micros(50);
/// A timer may fire this late: a frame due sooner is begun now.
const SOON: Duration = Duration::from_micros(200);

#[derive(Debug)]
pub struct Pace {
    /// Resting frames, and those drawn while the shell moves.
    kinds: [Kind; 2],
}

#[derive(Debug)]
struct Kind {
    work: VecDeque<Duration>,
    margin: Duration,
    on_time: u32,
}

impl Default for Pace {
    fn default() -> Self {
        Self {
            kinds: [(); 2].map(|()| Kind {
                work: VecDeque::new(),
                margin: MARGIN_START,
                on_time: 0,
            }),
        }
    }
}

/// When to begin the next frame.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Begin {
    Now,
    /// At this time on the monotonic clock.
    At(Duration),
}

impl Pace {
    /// A frame that went to the screen took `work` from its beginning to being queued.
    pub fn worked(&mut self, moving: bool, work: Duration) {
        let kept = &mut self.kinds[moving as usize].work;
        if kept.len() == KEPT {
            kept.pop_front();
        }
        kept.push_back(work);
    }

    /// A frame begun late was shown a vblank or more after the one it was begun for.
    pub fn missed(&mut self, moving: bool, refresh: Duration) {
        let kind = &mut self.kinds[moving as usize];
        kind.margin = (kind.margin + WIDER).min(refresh);
        kind.on_time = 0;
    }

    /// A frame was shown at the vblank it was begun for.
    pub fn made(&mut self, moving: bool) {
        let kind = &mut self.kinds[moving as usize];
        kind.on_time += 1;
        if kind.on_time >= QUIET {
            kind.on_time = 0;
            kind.margin = kind.margin.saturating_sub(NARROWER).max(MARGIN_LEAST);
        }
    }

    pub fn margin(&self, moving: bool) -> Duration {
        self.kinds[moving as usize].margin
    }

    /// How long a frame of this kind is expected to take, once enough were drawn.
    pub fn work(&self, moving: bool) -> Option<Duration> {
        let kept = &self.kinds[moving as usize].work;
        if kept.len() < ENOUGH {
            return None;
        }
        let mut sorted: Vec<Duration> = kept.iter().copied().collect();
        sorted.sort_unstable();
        Some(sorted[((sorted.len() - 1) as f64 * COVERED).round() as usize])
    }

    /// How long before its vblank a frame is begun: its expected work and the margin, and while
    /// the shell moves a quarter of a refresh more, as those frames vary most.
    pub fn lead(&self, moving: bool, refresh: Duration) -> Option<Duration> {
        let generous = if moving { refresh / 4 } else { Duration::ZERO };
        Some(self.work(moving)? + self.margin(moving) + generous)
    }

    /// When to begin a frame asked for at `now`, the display's next vblank being `vblank`: at
    /// once where nothing is known or a whole refresh would be needed anyway; `lead` before the
    /// vblank; at once if that is past but the frame can still make it; else `lead` before the
    /// vblank after, with whatever comes until then. A display whose refresh varies (not
    /// `fixed`) has no vblank after to wait for: `vblank` is the soonest it shows another frame,
    /// and past the lead the frame is begun at once.
    pub fn begin(
        &self,
        moving: bool,
        now: Duration,
        vblank: Option<Duration>,
        refresh: Duration,
        fixed: bool,
    ) -> Begin {
        let (Some(vblank), Some(lead), Some(work)) =
            (vblank, self.lead(moving, refresh), self.work(moving))
        else {
            return Begin::Now;
        };
        if lead >= refresh {
            return Begin::Now;
        }
        let latest = vblank.saturating_sub(lead);
        if now + SOON < latest {
            Begin::At(latest)
        } else if !fixed || now + work + MARGIN_LEAST <= vblank {
            Begin::Now
        } else {
            Begin::At(vblank + refresh - lead)
        }
    }

    /// The vblank a frame begun at `now` is for: the next it can make.
    pub fn target(
        &self,
        moving: bool,
        now: Duration,
        vblank: Duration,
        refresh: Duration,
    ) -> Duration {
        match self.work(moving) {
            Some(work) if now + work > vblank => vblank + refresh,
            _ => vblank,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn us(n: u64) -> Duration {
        Duration::from_micros(n)
    }

    const REFRESH: Duration = Duration::from_micros(8333);

    fn paced(work: u64) -> Pace {
        let mut pace = Pace::default();
        for _ in 0..ENOUGH {
            pace.worked(false, us(work));
        }
        pace
    }

    #[test]
    fn a_frame_is_begun_its_work_and_the_margin_before_the_vblank() {
        assert_eq!(
            Pace::default().begin(false, us(1000), Some(us(8333)), REFRESH, true),
            Begin::Now,
            "nothing known yet"
        );
        let pace = paced(1000);
        assert_eq!(pace.lead(false, REFRESH), Some(us(2500)));
        assert_eq!(
            pace.begin(false, us(100), None, REFRESH, true),
            Begin::Now,
            "a display whose vblanks are not known"
        );
        assert_eq!(
            pace.begin(false, us(100), Some(us(8333)), REFRESH, true),
            Begin::At(us(5833))
        );
        assert_eq!(
            pace.begin(false, us(6500), Some(us(8333)), REFRESH, true),
            Begin::Now,
            "past the lead, but it can make it"
        );
        assert_eq!(
            pace.begin(false, us(7500), Some(us(8333)), REFRESH, true),
            Begin::At(us(8333 + 5833)),
            "too late: before the next, with what comes until then"
        );
        assert_eq!(
            (
                pace.target(false, us(6500), us(8333), REFRESH),
                pace.target(false, us(7500), us(8333), REFRESH)
            ),
            (us(8333), us(16666))
        );
        assert_eq!(
            pace.begin(false, us(100), Some(us(8333)), REFRESH, false),
            Begin::At(us(5833)),
            "a refresh that varies: as late before the soonest it shows"
        );
        assert_eq!(
            pace.begin(false, us(7500), Some(us(8333)), REFRESH, false),
            Begin::Now,
            "and past that at once: it shows when it is ready"
        );
        assert_eq!(
            paced(9000).begin(false, us(100), Some(us(8333)), REFRESH, true),
            Begin::Now,
            "frames that take a refresh are begun at the flip"
        );
    }

    #[test]
    fn frames_drawn_while_the_shell_moves_are_given_more() {
        let mut pace = paced(1000);
        assert_eq!(
            pace.begin(true, us(100), Some(us(8333)), REFRESH, true),
            Begin::Now,
            "none of them drawn yet"
        );
        for _ in 0..ENOUGH {
            pace.worked(true, us(3000));
        }
        assert_eq!(
            pace.lead(true, REFRESH),
            Some(us(3000 + 1500) + REFRESH / 4)
        );
        assert_eq!(
            pace.work(false),
            Some(us(1000)),
            "the resting frames are counted apart"
        );
    }

    #[test]
    fn a_rare_long_frame_is_not_planned_for_but_a_miss_widens_the_margin() {
        let mut pace = Pace::default();
        for i in 0..100 {
            pace.worked(false, us(if i % 50 == 0 { 6000 } else { 1000 }));
        }
        assert_eq!(pace.work(false), Some(us(1000)));
        pace.missed(false, REFRESH);
        pace.missed(false, REFRESH);
        assert_eq!(
            (pace.margin(false), pace.margin(true)),
            (us(2500), us(1500)),
            "frames of the other kind keep theirs"
        );
        for _ in 0..QUIET * 3 {
            pace.made(false);
        }
        assert_eq!(
            pace.margin(false),
            us(2350),
            "and narrows while frames are on time"
        );
        for _ in 0..QUIET * 100 {
            pace.made(false);
        }
        assert_eq!(pace.margin(false), MARGIN_LEAST);
        for _ in 0..100 {
            pace.missed(false, REFRESH);
        }
        assert_eq!(
            pace.margin(false),
            REFRESH,
            "never more than a refresh: then every frame is begun at the flip"
        );
    }
}
