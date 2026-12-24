use std::time::Instant;

use crate::{
    model::{Chapter, Facts, PASSED, SHOWN, Step, chapters},
    progress::Progress,
};

/// Where the tour is at its step.
#[derive(Debug, Clone, PartialEq)]
pub enum Stage {
    /// At it; the facts and the time when it began.
    Step(Box<Facts>, Instant),
    /// Just done, shown so until then; whether it was done here and not found done.
    Passed(Instant, bool),
    /// Past the last step of the last chapter.
    End,
}

/// Every step of every chapter in order, as (chapter, step).
pub(crate) fn places() -> impl DoubleEndedIterator<Item = (usize, usize)> {
    chapters()
        .iter()
        .enumerate()
        .flat_map(|(c, ch)| (0..ch.steps.len()).map(move |s| (c, s)))
}

/// A tour under way: one step of the steps of every chapter laid end to end.
#[derive(Debug, Clone, PartialEq)]
pub struct Walk {
    pub chapter: usize,
    pub step: usize,
    pub stage: Stage,
    /// The step was found done when it came: it goes on unmarked.
    already: bool,
    /// Come back to with "Back": one found done waits until it is undone and done again.
    returned: bool,
}

impl Walk {
    /// At the first step of `chapter` that applies.
    pub fn start(chapter: usize, facts: &Facts, now: Instant) -> Walk {
        Walk::start_at(chapter, 0, facts, now)
    }

    /// At step `step` of `chapter`, or the first after it that applies.
    pub fn start_at(chapter: usize, step: usize, facts: &Facts, now: Instant) -> Walk {
        let mut walk = Walk {
            chapter,
            step,
            stage: Stage::End,
            already: false,
            returned: false,
        };
        walk.forward((chapter, step), true, facts, now);
        walk
    }

    pub fn chapter(&self) -> &'static Chapter {
        &chapters()[self.chapter]
    }

    /// The step shown, done or not; none past the end.
    pub fn step(&self) -> Option<&'static Step> {
        (self.stage != Stage::End).then(|| &self.chapter().steps[self.step])
    }

    fn at(&mut self, (chapter, step): (usize, usize), facts: &Facts, now: Instant) {
        (self.chapter, self.step) = (chapter, step);
        self.stage = Stage::Step(Box::new(facts.clone()), now);
        self.already = chapters()[chapter].steps[step].done(facts, facts);
        self.returned = false;
    }

    /// Whether the step at hand is done by the shell as it is now, shown long enough or not.
    pub fn met(&self, facts: &Facts) -> bool {
        match &self.stage {
            Stage::Step(then, _) => self.chapter().steps[self.step].done(then, facts),
            Stage::Passed(..) => true,
            Stage::End => false,
        }
    }

    /// To the first step from `from` on (`from` itself if `with`), or the end.
    fn forward(&mut self, from: (usize, usize), with: bool, facts: &Facts, now: Instant) {
        let found = places().find(|&p| if with { p >= from } else { p > from });
        match found {
            Some(place) => self.at(place, facts, now),
            None => self.stage = Stage::End,
        }
    }

    /// The shell as it is now: a step done shows so, then gives way to the next. Whether it
    /// moved on; `Passed` comes once for each step done.
    pub fn tick(&mut self, facts: &Facts, now: Instant) -> bool {
        match &self.stage {
            Stage::Step(..) if !self.met(facts) => {
                (self.already, self.returned) = (false, false);
                false
            }
            Stage::Step(_, since)
                if now.duration_since(*since) >= SHOWN && !(self.returned && self.already) =>
            {
                self.stage = Stage::Passed(now, !self.already);
                true
            }
            Stage::Passed(at, _) if now.duration_since(*at) >= PASSED => {
                self.forward((self.chapter, self.step), false, facts, now);
                true
            }
            _ => false,
        }
    }

    /// "Next" on a read step, or "Skip".
    pub fn next(&mut self, facts: &Facts, now: Instant) {
        if self.stage != Stage::End {
            self.forward((self.chapter, self.step), false, facts, now);
        }
    }

    /// "Back": the step before, across chapters; from the end, the last one.
    pub fn back(&mut self, facts: &Facts, now: Instant) {
        let here = (self.chapter, self.step);
        let end = self.stage == Stage::End;
        if let Some(place) = places().rev().find(|&p| end || p < here) {
            self.at(place, facts, now);
            self.returned = true;
        }
    }

    /// Whether there is a step to go back to.
    pub fn can_go_back(&self) -> bool {
        self.stage == Stage::End || places().any(|p| p < (self.chapter, self.step))
    }

    /// The chapter's steps: done (in `progress`), and which is shown.
    pub fn dots(&self, progress: &Progress) -> Vec<(bool, bool)> {
        let chapter = self.chapter();
        (0..chapter.steps.len())
            .map(|i| {
                (
                    progress.has(&chapter.id, &chapter.steps[i].id),
                    self.stage != Stage::End && i == self.step,
                )
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{Cond, Fact, chapter, place};
    use std::time::Duration;

    fn facts() -> Facts {
        Facts {
            view: "cell".into(),
            windows: 1,
            focused: Some(1),
            place: Some((0, 0)),
            display: Some(0),
            ..Facts::default()
        }
    }

    #[test]
    fn a_place_names_a_chapter_or_a_step_of_it() {
        assert_eq!(place("space"), Some((0, 0)));
        let (c, s) = place("tiles.left").unwrap();
        assert_eq!(chapters()[c].steps[s].id, "left");
        assert_eq!(place("tiles.nothing"), None);
        assert_eq!(place("nothing"), None);
        let walk = Walk::start_at(c, s, &facts(), Instant::now());
        assert_eq!(walk.step().unwrap().id, "left");
    }

    #[test]
    fn a_step_is_done_by_what_changed_since_it_began() {
        let then = facts();
        let mut now = then.clone();
        assert!(!Cond::MoreWindows.met(&then, &now));
        now.windows = 3;
        assert!(
            Cond::MoreWindows.met(&then, &now),
            "however many there were"
        );
        assert!(!Cond::FewerWindows.met(&then, &now) && Cond::FewerWindows.met(&now, &then));
        assert!(!Cond::Changed(Fact::Focused).met(&then, &now));
        now.focused = Some(2);
        assert!(Cond::Changed(Fact::Focused).met(&then, &now));
        assert!(
            !Cond::Changed(Fact::Place).met(&then, &now),
            "another window is no move"
        );
        let mut moved = then.clone();
        moved.place = Some((0, 1));
        assert!(Cond::Changed(Fact::Place).met(&then, &moved));
        assert!(Cond::View("cell".into()).met(&then, &then));
        let below = Facts {
            cell: (0, 1),
            ..then.clone()
        };
        assert!(Cond::Changed(Fact::Cell).met(&then, &below));
        let elsewhere = Facts {
            display: Some(1),
            cell: (1, 1),
            ..then.clone()
        };
        assert!(
            !Cond::Changed(Fact::Cell).met(&then, &elsewhere),
            "the hand on another display is no move down"
        );
        assert!(!Cond::Changed(Fact::Grid).met(&then, &elsewhere));
        assert!(Cond::Changed(Fact::Grid).met(
            &then,
            &Facts {
                cell: (1, 0),
                ..then.clone()
            }
        ));
        let two = Facts {
            arrangement: vec![(1, (0, 0)), (2, (0, 1))],
            ..then.clone()
        };
        let traded = Facts {
            arrangement: vec![(2, (0, 0)), (1, (0, 1))],
            ..then.clone()
        };
        let more = Facts {
            arrangement: vec![(1, (0, 0)), (2, (0, 1)), (3, (0, 2))],
            ..then.clone()
        };
        assert!(Cond::Changed(Fact::Arrangement).met(&two, &traded));
        assert!(
            !Cond::Changed(Fact::Arrangement).met(&two, &more),
            "a window added moves none"
        );
    }

    #[test]
    fn a_step_found_done_goes_on_unmarked_and_one_gone_back_to_waits() {
        let keyboard = chapter("keyboard").unwrap();
        let mut f = facts();
        let t = Instant::now();
        let mut walk = Walk::start(keyboard, &f, t);
        assert_eq!(walk.step().unwrap().id, "osk");
        f.osk = true;
        assert!(walk.tick(&f, t + SHOWN));
        assert_eq!(
            walk.stage,
            Stage::Passed(t + SHOWN, true),
            "done here: kept as done"
        );
        assert!(walk.tick(&f, t + SHOWN + PASSED));
        assert_eq!(walk.step().unwrap().id, "language");
        walk.back(&f, t);
        assert_eq!(walk.step().unwrap().id, "osk");
        assert!(
            !walk.tick(&f, t + SHOWN * 3),
            "back at a step already done, it stays to be seen"
        );
        f.osk = false;
        assert!(!walk.tick(&f, t + SHOWN * 3));
        f.osk = true;
        assert!(walk.tick(&f, t + SHOWN * 3), "undone and done again");
        let space = chapter("space").unwrap();
        let (c, s) = place("space.back").unwrap();
        let mut skipped = Walk::start_at(c, s, &facts(), t);
        assert_eq!(skipped.chapter, space);
        assert!(skipped.tick(&facts(), t + SHOWN));
        assert_eq!(
            skipped.stage,
            Stage::Passed(t + SHOWN, false),
            "away from the overview already: on, not done"
        );
    }

    #[test]
    fn a_walk_goes_on_across_chapters_and_back() {
        let screen = chapter("screen").unwrap();
        let mut f = facts();
        let t = Instant::now();
        let mut walk = Walk::start(screen, &f, t);
        assert_eq!(walk.step().unwrap().id, "top-bar");
        assert!(!walk.tick(&f, t + SHOWN), "a read step waits for Next");
        walk.next(&f, t);
        assert_eq!(walk.step().unwrap().id, "home");
        f.view = "home".into();
        assert!(!walk.tick(&f, t), "read before it is done");
        let t = t + SHOWN;
        assert!(walk.tick(&f, t));
        assert!(matches!(walk.stage, Stage::Passed(..)));
        assert!(
            !walk.tick(&f, t + Duration::from_millis(100)),
            "shown done a moment"
        );
        assert!(walk.tick(&f, t + PASSED));
        assert_eq!(walk.step().unwrap().id, "dock-windows");
        walk.next(&f, t + PASSED);
        assert_eq!(
            (walk.chapter, walk.step().unwrap().id.as_str()),
            (screen + 1, chapters()[screen + 1].steps[0].id.as_str()),
            "on into the next chapter"
        );
        walk.back(&f, t);
        assert_eq!(
            (walk.chapter, walk.step().unwrap().id.as_str()),
            (screen, "dock-windows"),
            "back across the chapters"
        );
        let first = Walk::start(0, &f, t);
        assert!(!first.can_go_back());
        let mut last = Walk::start(chapters().len() - 1, &f, t);
        while last.step().is_some() {
            last.next(&f, t);
        }
        assert_eq!(last.stage, Stage::End);
        last.back(&f, t);
        assert!(last.step().is_some(), "from the end, the last step");
    }
}
