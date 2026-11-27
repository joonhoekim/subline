//! Input followed to the screen while `subline msg perf on`: each pen sample given to
//! a client is stamped as it is read, as its socket is flushed, as that client next commits, and
//! as the frame holding that commit is shown. The commit need not hold the sample (the client may
//! have begun drawing before it came): what is measured is the least the compositor adds.
//! All times are on the monotonic clock, as libinput's events and the vblanks are.

use std::{collections::VecDeque, time::Duration};

use subline_ipc::{ContentPerf, InputPerf};

use crate::perf::{RING, spread};

/// A sample whose client has committed nothing by then is given up.
const UNANSWERED: Duration = Duration::from_secs(1);

struct Sample<C> {
    client: C,
    event: Duration,
    read: Duration,
    flushed: Option<Duration>,
    /// When its client committed next, and on which display (none: any).
    committed: Option<(Duration, Option<String>)>,
    /// The display whose frame on its way holds that commit.
    in_frame: Option<String>,
}

/// One sample's way: read, flush, commit, shown, and all of it.
type Way = [Duration; 5];

/// `C` names a client.
pub struct Latency<C> {
    waiting: Vec<Sample<C>>,
    done: VecDeque<Way>,
    samples: u64,
    unanswered: u64,
}

impl<C> Default for Latency<C> {
    fn default() -> Self {
        Self {
            waiting: Vec::new(),
            done: VecDeque::new(),
            samples: 0,
            unanswered: 0,
        }
    }
}

impl<C: PartialEq> Latency<C> {
    pub fn reset(&mut self) {
        *self = Self::default();
    }

    /// A sample with the event time `event` was given to `client` at `now`.
    pub fn sample(&mut self, client: C, event: Duration, now: Duration) {
        let before = self.waiting.len();
        self.waiting
            .retain(|s| s.in_frame.is_some() || now.saturating_sub(s.read) < UNANSWERED);
        self.unanswered += (before - self.waiting.len()) as u64;
        self.waiting.push(Sample {
            client,
            event: event.min(now),
            read: now,
            flushed: None,
            committed: None,
            in_frame: None,
        });
    }

    pub fn flushed(&mut self, now: Duration) {
        for s in self.waiting.iter_mut().filter(|s| s.flushed.is_none()) {
            s.flushed = Some(now);
        }
    }

    /// `client` committed a surface shown on `output` (any display without one).
    pub fn committed(&mut self, client: &C, output: Option<String>, now: Duration) {
        for s in self
            .waiting
            .iter_mut()
            .filter(|s| s.flushed.is_some() && s.committed.is_none() && &s.client == client)
        {
            s.committed = Some((now, output.clone()));
        }
    }

    /// A frame of `output` went to the screen: it holds what was committed until now.
    pub fn submitted(&mut self, output: &str) {
        for s in self.waiting.iter_mut().filter(|s| s.in_frame.is_none()) {
            if let Some((_, on)) = &s.committed
                && on.as_deref().is_none_or(|on| on == output)
            {
                s.in_frame = Some(output.to_owned());
            }
        }
    }

    /// `output`'s frame on its way was shown at `at`.
    pub fn shown(&mut self, output: &str, at: Duration) {
        let mut i = 0;
        while i < self.waiting.len() {
            if self.waiting[i].in_frame.as_deref() != Some(output) {
                i += 1;
                continue;
            }
            let s = self.waiting.swap_remove(i);
            let (Some(flushed), Some((committed, _))) = (s.flushed, s.committed) else {
                continue;
            };
            if self.done.len() == RING {
                self.done.pop_front();
            }
            self.done.push_back([
                s.read - s.event,
                flushed.saturating_sub(s.read),
                committed.saturating_sub(flushed),
                at.saturating_sub(committed),
                at.saturating_sub(s.event),
            ]);
            self.samples += 1;
        }
    }

    pub fn status(&self) -> Option<InputPerf> {
        let part = |i: usize| spread(self.done.iter().map(|w| w[i]).collect()).unwrap_or_default();
        (!self.done.is_empty()).then(|| InputPerf {
            samples: self.samples,
            unanswered: self.unanswered,
            read: part(0),
            flush: part(1),
            commit: part(2),
            shown: part(3),
            total: part(4),
        })
    }
}

/// A window's commit waiting for the frame that shows it.
struct Commit<W> {
    window: W,
    at: Duration,
    /// The display that shows the window (none: any), and the one whose frame on its way holds
    /// the commit.
    output: Option<String>,
    in_frame: Option<String>,
}

/// What windows commit followed to the screen while `subline msg perf on`: how old each
/// window's content is when the frame holding it is shown. `W` names a window.
pub struct Content<W> {
    waiting: Vec<Commit<W>>,
    ages: VecDeque<Duration>,
    shown: u64,
    replaced: u64,
}

impl<W> Default for Content<W> {
    fn default() -> Self {
        Self {
            waiting: Vec::new(),
            ages: VecDeque::new(),
            shown: 0,
            replaced: 0,
        }
    }
}

impl<W: PartialEq> Content<W> {
    pub fn reset(&mut self) {
        *self = Self::default();
    }

    /// `window`, shown on `output` (any display without one), committed at `now`. A commit of
    /// its that no frame holds yet is replaced: it never reaches the screen by itself.
    pub fn committed(&mut self, window: W, output: Option<String>, now: Duration) {
        self.waiting
            .retain(|c| c.in_frame.is_some() || now.saturating_sub(c.at) < UNANSWERED);
        match self
            .waiting
            .iter_mut()
            .find(|c| c.in_frame.is_none() && c.window == window)
        {
            Some(before) => {
                before.at = now;
                before.output = output;
                self.replaced += 1;
            }
            None => self.waiting.push(Commit {
                window,
                at: now,
                output,
                in_frame: None,
            }),
        }
    }

    /// A frame of `output` went to the screen: it holds what was committed until now.
    pub fn submitted(&mut self, output: &str) {
        for c in self.waiting.iter_mut().filter(|c| c.in_frame.is_none()) {
            if c.output.as_deref().is_none_or(|on| on == output) {
                c.in_frame = Some(output.to_owned());
            }
        }
    }

    /// `output`'s frame on its way was shown at `at`.
    pub fn shown(&mut self, output: &str, at: Duration) {
        let mut i = 0;
        while i < self.waiting.len() {
            if self.waiting[i].in_frame.as_deref() != Some(output) {
                i += 1;
                continue;
            }
            let c = self.waiting.swap_remove(i);
            if self.ages.len() == RING {
                self.ages.pop_front();
            }
            self.ages.push_back(at.saturating_sub(c.at));
            self.shown += 1;
        }
    }

    pub fn status(&self) -> Option<ContentPerf> {
        Some(ContentPerf {
            shown: self.shown,
            replaced: self.replaced,
            age: spread(self.ages.iter().copied().collect())?,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ms(n: u64) -> Duration {
        Duration::from_millis(n)
    }

    #[test]
    fn a_sample_is_followed_to_the_frame_that_shows_its_clients_next_commit() {
        let mut l = Latency::<u32>::default();
        l.sample(1, ms(100), ms(101));
        l.committed(&1, None, ms(102));
        l.submitted("a");
        l.shown("a", ms(110));
        assert!(
            l.status().is_none(),
            "a commit before the flush answers nothing"
        );

        l.flushed(ms(103));
        l.sample(1, ms(104), ms(104));
        l.committed(&2, None, ms(105));
        l.committed(&1, Some("b".into()), ms(106));
        l.submitted("a");
        l.shown("a", ms(110));
        assert!(
            l.status().is_none(),
            "another client's commit, another display's frame"
        );

        l.submitted("b");
        l.shown("b", ms(120));
        let s = l.status().unwrap();
        assert_eq!(
            (
                s.samples,
                s.read.max_us,
                s.flush.max_us,
                s.commit.max_us,
                s.shown.max_us,
                s.total.max_us
            ),
            (1, 1000, 2000, 3000, 14000, 20000)
        );
        assert_eq!(s.total.p50_us, 20000);

        l.flushed(ms(125));
        l.committed(&1, None, ms(126));
        l.submitted("a");
        l.shown("a", ms(130));
        assert_eq!(
            l.status().unwrap().samples,
            2,
            "the sample not flushed before waits for the next commit"
        );

        l.sample(3, ms(200), ms(200));
        l.sample(3, ms(1300), ms(1300));
        assert_eq!(l.unanswered, 1);
    }

    #[test]
    fn a_commit_is_as_old_as_the_time_to_the_vblank_that_shows_its_frame() {
        let mut c = Content::<u32>::default();
        assert!(c.status().is_none());
        c.committed(1, Some("a".into()), ms(100));
        c.committed(2, Some("b".into()), ms(101));
        c.committed(1, Some("a".into()), ms(104));
        c.submitted("a");
        c.committed(1, Some("a".into()), ms(107));
        c.shown("b", ms(108));
        assert!(c.status().is_none(), "no frame of that display on its way");
        c.shown("a", ms(110));
        let s = c.status().unwrap();
        assert_eq!(
            (s.shown, s.replaced, s.age.max_us),
            (1, 1, 6000),
            "the later of two commits before the frame; the one after waits for the next"
        );
        c.submitted("a");
        c.submitted("b");
        c.shown("a", ms(120));
        c.shown("b", ms(121));
        let s = c.status().unwrap();
        assert_eq!((s.shown, s.age.p50_us, s.age.max_us), (3, 13000, 20000));
    }
}
