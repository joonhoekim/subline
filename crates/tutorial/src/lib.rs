//! The tour (docs/design/tutorial.md): chapters of steps done on the shell itself. The steps are
//! data (`steps.toml`); a step is done when the shell's facts come to what it names, or change
//! from what they were when it began. What has been done is kept in a progress file.

mod i18n;

use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
    sync::OnceLock,
    time::{Duration, Instant},
};

use serde::{Deserialize, Serialize};
use subline_i18n::tr;

/// How long a step done shows it before the next.
pub(crate) const PASSED: Duration = Duration::from_millis(800);
/// How long a step is shown before it can be done: one already done when it comes is read
/// first, not flashed past.
pub const SHOWN: Duration = Duration::from_millis(900);

#[derive(Debug, Clone, PartialEq)]
pub struct Chapter {
    pub id: String,
    ko: String,
    en: String,
    pub steps: Vec<Step>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Step {
    pub id: String,
    ko: String,
    en: String,
    /// The way a finger does it where no gesture is bound to the action: words, as the edges'.
    touch: Option<(String, String)>,
    /// The action it teaches, by its name in the action table (or a key's `grid:<n>`).
    pub action: Option<String>,
    /// Actions taught with it, each shown with its name.
    pub with: Vec<String>,
    pub done: Vec<Cond>,
    /// Read and "Next": nothing to do.
    pub read: bool,
    /// What is drawn beside its words.
    pub figure: Option<Figure>,
}

/// A step's picture, drawn by the shell from the person's settings and windows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Figure {
    /// The direction keys as bound, the step's own lit.
    Keys,
    /// The grid's cells, the one at hand lit with its tiles.
    Space,
    /// That, framed as the overview sees it.
    Overview,
    /// That, framed whole.
    Whole,
    /// Each display's grids, the one it shows lit.
    Grids,
    /// That, with another display beside where there is one display.
    Displays,
}

/// What a step waits for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Cond {
    View(String),
    /// Away from that view.
    NotView(String),
    Whole,
    Panel(String),
    Detail,
    Osk,
    NotOsk,
    Capture,
    Picker,
    /// At the default cell.
    Default,
    /// More windows than when the step began.
    MoreWindows,
    /// Fewer.
    FewerWindows,
    Changed(Fact),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Fact {
    Focused,
    Cell,
    Width,
    Maximized,
    Hangul,
    /// The window that had the focus is in another cell.
    Place,
    /// Another grid on the same display.
    Grid,
    /// A window is somewhere else among the windows: another cell or order.
    Arrangement,
    /// A window is in another grid.
    Sent,
}

impl Cond {
    pub fn parse(text: &str) -> Option<Cond> {
        Some(match text.split_once(':') {
            Some(("view", v @ ("home" | "overview" | "cell"))) => Cond::View(v.into()),
            Some(("view", v @ ("!home" | "!overview" | "!cell"))) => Cond::NotView(v[1..].into()),
            Some(("panel", p @ ("control-center" | "notifications"))) => Cond::Panel(p.into()),
            Some(("more", "windows")) => Cond::MoreWindows,
            Some(("fewer", "windows")) => Cond::FewerWindows,
            Some(("changed", fact)) => Cond::Changed(match fact {
                "focused" => Fact::Focused,
                "cell" => Fact::Cell,
                "width" => Fact::Width,
                "maximized" => Fact::Maximized,
                "hangul" => Fact::Hangul,
                "place" => Fact::Place,
                "grid" => Fact::Grid,
                "arrangement" => Fact::Arrangement,
                "sent" => Fact::Sent,
                _ => return None,
            }),
            None => match text {
                "whole" => Cond::Whole,
                "detail" => Cond::Detail,
                "osk" => Cond::Osk,
                "!osk" => Cond::NotOsk,
                "default" => Cond::Default,
                "capture" => Cond::Capture,
                "picker" => Cond::Picker,
                _ => return None,
            },
            _ => return None,
        })
    }

    /// Whether `now` meets it, `then` being the facts when the step began.
    pub fn met(&self, then: &Facts, now: &Facts) -> bool {
        match self {
            Cond::View(v) => now.view == *v,
            Cond::NotView(v) => now.view != *v,
            Cond::Whole => now.whole,
            Cond::Panel(p) => now.panel.as_deref() == Some(p),
            Cond::Detail => now.detail,
            Cond::Osk => now.osk,
            Cond::NotOsk => !now.osk,
            Cond::Default => now.default,
            Cond::Capture => now.capture,
            Cond::Picker => now.picker,
            Cond::MoreWindows => now.windows > then.windows,
            Cond::FewerWindows => now.windows < then.windows,
            Cond::Changed(Fact::Focused) => now.focused.is_some() && now.focused != then.focused,
            Cond::Changed(Fact::Cell) => {
                now.display == then.display
                    && now.cell.0 == then.cell.0
                    && now.cell.1 != then.cell.1
            }
            Cond::Changed(Fact::Grid) => now.display == then.display && now.cell.0 != then.cell.0,
            Cond::Changed(Fact::Sent) => now.homes.iter().any(|(id, grid)| {
                then.homes
                    .iter()
                    .any(|(was, before)| was == id && before != grid)
            }),
            Cond::Changed(Fact::Arrangement) => now.arrangement.iter().any(|(id, at)| {
                then.arrangement
                    .iter()
                    .any(|(was, before)| was == id && before != at)
            }),
            Cond::Changed(Fact::Width) => now.focused == then.focused && now.width != then.width,
            Cond::Changed(Fact::Maximized) => now.maximized != then.maximized,
            Cond::Changed(Fact::Hangul) => now.hangul != then.hangul,
            Cond::Changed(Fact::Place) => {
                now.focused.is_some() && now.focused == then.focused && now.place != then.place
            }
        }
    }
}

/// The shell as the tour reads it, made by the compositor from what its IPC state shows.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Facts {
    /// "cell", "home" or "overview".
    pub view: String,
    pub whole: bool,
    /// "control-center", "notifications", or another panel's name.
    pub panel: Option<String>,
    pub detail: bool,
    pub osk: bool,
    pub hangul: bool,
    pub capture: bool,
    pub picker: bool,
    pub windows: usize,
    pub focused: Option<u64>,
    /// The display at hand.
    pub display: Option<usize>,
    /// The grid at hand and its current cell.
    pub cell: (usize, usize),
    /// The current cell is the default one.
    pub default: bool,
    /// Every window of the grid at hand, by id: its cell and its place in it.
    pub arrangement: Vec<(u64, (usize, usize))>,
    /// Every window of every grid, by id: its grid.
    pub homes: Vec<(u64, usize)>,
    /// Where the focused window lies: its grid and cell.
    pub place: Option<(usize, usize)>,
    /// The focused tile's share of its split.
    pub width: Option<String>,
    pub maximized: bool,
}

#[derive(Deserialize)]
struct Data {
    chapter: Vec<ChapterData>,
    skip: BTreeMap<String, String>,
}

#[derive(Deserialize)]
struct ChapterData {
    id: String,
    ko: String,
    en: String,
    step: Vec<StepData>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct StepData {
    id: String,
    ko: String,
    en: String,
    touch_ko: Option<String>,
    touch_en: Option<String>,
    action: Option<String>,
    #[serde(default)]
    with: Vec<String>,
    #[serde(default)]
    done: Vec<String>,
    #[serde(default)]
    read: bool,
    figure: Option<String>,
}

struct Tour {
    chapters: Vec<Chapter>,
    skip: BTreeMap<String, String>,
}

/// Every problem in `text` as the tour's data, or the chapters and the actions passed over.
fn parse(text: &str) -> Result<(Vec<Chapter>, BTreeMap<String, String>), Vec<String>> {
    let data: Data = toml::from_str(text).map_err(|e| vec![e.to_string()])?;
    let mut problems = Vec::new();
    let mut chapters = Vec::new();
    for c in data.chapter {
        let mut steps = Vec::new();
        for s in c.step {
            let mut done = Vec::new();
            for d in &s.done {
                match Cond::parse(d) {
                    Some(cond) => done.push(cond),
                    None => problems.push(format!("{}.{}: no condition {d}", c.id, s.id)),
                }
            }
            if s.done.is_empty() != s.read {
                problems.push(format!(
                    "{}.{}: a step is read or has something to do, one of the two",
                    c.id, s.id
                ));
            }
            for action in s.action.iter().chain(&s.with) {
                if !is_action(action) {
                    problems.push(format!("{}.{}: no action {action}", c.id, s.id));
                }
            }
            if !s.with.is_empty() && s.action.is_none() {
                problems.push(format!("{}.{}: with goes with an action", c.id, s.id));
            }
            if s.ko.trim().is_empty() || s.en.trim().is_empty() {
                problems.push(format!("{}.{}: a text in each language", c.id, s.id));
            }
            let touch = match (s.touch_ko, s.touch_en) {
                (Some(ko), Some(en)) if !ko.trim().is_empty() && !en.trim().is_empty() => {
                    Some((ko, en))
                }
                (None, None) => None,
                _ => {
                    problems.push(format!(
                        "{}.{}: the finger's way in each language",
                        c.id, s.id
                    ));
                    None
                }
            };
            let figure = match s.figure.as_deref() {
                None => None,
                Some("keys") => Some(Figure::Keys),
                Some("space") => Some(Figure::Space),
                Some("overview") => Some(Figure::Overview),
                Some("whole") => Some(Figure::Whole),
                Some("grids") => Some(Figure::Grids),
                Some("displays") => Some(Figure::Displays),
                Some(f) => {
                    problems.push(format!("{}.{}: no figure {f}", c.id, s.id));
                    None
                }
            };
            steps.push(Step {
                id: s.id,
                ko: s.ko,
                en: s.en,
                touch,
                action: s.action,
                with: s.with,
                done,
                read: s.read,
                figure,
            });
        }
        chapters.push(Chapter {
            id: c.id,
            ko: c.ko,
            en: c.en,
            steps,
        });
    }
    if problems.is_empty() {
        Ok((chapters, data.skip))
    } else {
        Err(problems)
    }
}

/// An action's name, or a key's `grid:<n>` or `send-to-grid:<n>` (the grids have no action of
/// their own).
fn is_action(name: &str) -> bool {
    use subline_config::bind::Bound;
    matches!(
        Bound::parse(name),
        Some(Bound::Action(_) | Bound::Grid(_) | Bound::SendToGrid(_))
    )
}

fn tour() -> &'static Tour {
    static TOUR: OnceLock<Tour> = OnceLock::new();
    TOUR.get_or_init(|| {
        let (chapters, skip) = parse(include_str!("../steps.toml"))
            .unwrap_or_else(|problems| panic!("steps.toml: {}", problems.join("; ")));
        Tour { chapters, skip }
    })
}

pub fn chapters() -> &'static [Chapter] {
    &tour().chapters
}

/// The actions the tour does not teach, and why.
pub fn skipped() -> &'static BTreeMap<String, String> {
    &tour().skip
}

pub fn chapter(id: &str) -> Option<usize> {
    chapters().iter().position(|c| c.id == id)
}

/// "chapter" or "chapter.step": the chapter and the step to begin at.
pub fn place(id: &str) -> Option<(usize, usize)> {
    let (c, s) = id.split_once('.').map_or((id, None), |(c, s)| (c, Some(s)));
    let chapter = chapter(c)?;
    let step = match s {
        Some(s) => chapters()[chapter].steps.iter().position(|st| st.id == s)?,
        None => 0,
    };
    Some((chapter, step))
}

fn local<'a>(ko: &'a str, en: &'a str) -> &'a str {
    match subline_i18n::lang() {
        subline_i18n::Lang::Ko => ko,
        subline_i18n::Lang::En => en,
    }
}

impl Chapter {
    pub fn title(&self) -> &str {
        local(&self.ko, &self.en)
    }
}

impl Step {
    pub fn text(&self) -> &str {
        local(&self.ko, &self.en)
    }

    /// The way a finger does it, in words.
    pub fn touch(&self) -> Option<&str> {
        self.touch.as_ref().map(|(ko, en)| local(ko, en))
    }

    pub fn done(&self, then: &Facts, now: &Facts) -> bool {
        !self.read && self.done.iter().all(|c| c.met(then, now))
    }
}

/// Where the tour is at its step.
#[derive(Debug, Clone, PartialEq)]
pub enum Stage {
    /// At it; the facts and the time when it began.
    Step(Facts, Instant),
    /// Just done, shown so until then; whether it was done here and not found done.
    Passed(Instant, bool),
    /// Past the last step of the last chapter.
    End,
}

/// Every step of every chapter in order, as (chapter, step).
fn places() -> impl DoubleEndedIterator<Item = (usize, usize)> {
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
        self.stage = Stage::Step(facts.clone(), now);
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

/// What has been done, kept across sessions: `$XDG_STATE_HOME/subline/tutorial.json`.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Progress {
    /// Steps done, as "chapter.step". A chapter id alone, from before, is all its steps.
    #[serde(default)]
    pub done: Vec<String>,
    /// The first login's offer was made.
    #[serde(default)]
    pub offered: bool,
}

impl Progress {
    pub fn path() -> PathBuf {
        subline_config::file::state_dir().join("tutorial.json")
    }

    /// None when there is no file yet: a first login.
    pub fn load(path: &Path) -> Option<Progress> {
        let text = std::fs::read_to_string(path).ok()?;
        let mut progress: Progress = serde_json::from_str(&text).unwrap_or_default();
        let old: Vec<String> = progress
            .done
            .iter()
            .filter(|d| !d.contains('.'))
            .cloned()
            .collect();
        progress.done.retain(|d| d.contains('.'));
        for id in old {
            if let Some(c) = chapters().iter().find(|c| c.id == id) {
                for s in &c.steps {
                    progress.mark(&c.id, &s.id);
                }
            }
        }
        Some(progress)
    }

    /// Written whole beside it and moved over it: cut off halfway, the old one stays.
    pub fn save(&self, path: &Path) -> std::io::Result<()> {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        let new = path.with_extension("json.new");
        std::fs::write(&new, serde_json::to_string_pretty(self).unwrap_or_default())?;
        std::fs::rename(&new, path)
    }

    pub fn mark(&mut self, chapter: &str, step: &str) {
        let id = format!("{chapter}.{step}");
        if !self.done.contains(&id) {
            self.done.push(id);
        }
    }

    pub fn has(&self, chapter: &str, step: &str) -> bool {
        self.done
            .iter()
            .any(|d| d.split_once('.') == Some((chapter, step)))
    }

    /// Every step of the chapter done.
    pub fn chapter_done(&self, chapter: &Chapter) -> bool {
        chapter.steps.iter().all(|s| self.has(&chapter.id, &s.id))
    }

    /// Steps done, of all.
    pub fn count(&self) -> (usize, usize) {
        let all: Vec<(usize, usize)> = places().collect();
        (
            all.iter()
                .filter(|&&(c, s)| self.has(&chapters()[c].id, &chapters()[c].steps[s].id))
                .count(),
            all.len(),
        )
    }

    /// The first step not done, or the first.
    pub fn next_place(&self) -> (usize, usize) {
        places()
            .find(|&(c, s)| !self.has(&chapters()[c].id, &chapters()[c].steps[s].id))
            .unwrap_or((0, 0))
    }
}

/// The ways `action` is done, as the person's settings bind them: its keys (`bindings` as
/// combo and action, `main` the Mod key's name) and its gestures. A gesture to the column beside
/// moves to the cell beside, not to the tile: not told there.
pub fn how(
    action: &str,
    bindings: &[(String, String)],
    main: &str,
    settings: &subline_config::Settings,
) -> Vec<String> {
    let mut ways: Vec<String> = Vec::new();
    if let Some(combo) = key(action, bindings, main) {
        ways.push(combo);
    }
    if settings.flag("shell.edges")
        && let Some(edge) = edge(action)
    {
        ways.push(edge);
    }
    let beside = matches!(action, "focus-left" | "focus-right");
    for knob in subline_config::KNOBS
        .iter()
        .filter(|k| k.key.starts_with("gestures."))
    {
        if !beside && settings.choice(knob.key) == action {
            ways.push(knob.title());
        }
    }
    ways
}

/// The first key bound to `action`, its Mod named `main`.
fn key(action: &str, bindings: &[(String, String)], main: &str) -> Option<String> {
    let (combo, _) = bindings.iter().find(|(_, a)| a == action)?;
    Some(
        combo
            .split('+')
            .map(|p| {
                if p.eq_ignore_ascii_case("mod") {
                    main
                } else {
                    p
                }
            })
            .collect::<Vec<_>>()
            .join("+"),
    )
}

/// The ways `step` is done, as the card tells them. A step teaching several actions names each
/// with its key. On a touch display (`touch`) the finger's way comes first.
pub fn ways(
    step: &Step,
    bindings: &[(String, String)],
    main: &str,
    settings: &subline_config::Settings,
    touch: bool,
) -> Vec<String> {
    let mut ways: Vec<String> = step
        .touch()
        .filter(|_| touch)
        .map(str::to_owned)
        .into_iter()
        .collect();
    let Some(action) = &step.action else {
        return ways;
    };
    if step.with.is_empty() {
        ways.extend(how(action, bindings, main, settings));
        return ways;
    }
    ways.extend(std::iter::once(action).chain(&step.with).filter_map(|a| {
        let key = key(a, bindings, main)?;
        Some(match subline_config::Action::named(a) {
            Some(named) => format!("{} {key}", subline_config::Label::label(&named)),
            None => key,
        })
    }));
    ways
}

/// A key of the direction keys' figure, in logical pixels from its corner.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Cap {
    pub label: String,
    pub at: (i32, i32),
    pub size: (i32, i32),
    /// The way it moves: up, left, down, right.
    pub arrow: Option<Dir>,
    /// The key the step presses.
    pub lit: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Dir {
    Up,
    Left,
    Down,
    Right,
}

pub(crate) const CAP: i32 = 44;
pub(crate) const CAP_GAP: i32 = 5;
/// Mod and Shift, wider, in the column before the arrows.
const WIDE: i32 = 72;

/// The four ways and the actions that go them, as the figure lays them out.
const WAYS: [(Dir, &str, &str); 4] = [
    (Dir::Up, "focus-up", "move-tile-up"),
    (Dir::Left, "focus-left", "move-tile-left"),
    (Dir::Down, "focus-down", "move-tile-down"),
    (Dir::Right, "focus-right", "move-tile-right"),
];

/// The direction keys as `bindings` bind them (the first "Mod+<one key>" of each way), an
/// inverted T after the Mod key (`main` its name), Shift over it when the step carries the
/// window; the keys `action` presses lit. None when a way has no such key.
pub fn keys(
    bindings: &[(String, String)],
    action: Option<&str>,
    main: &str,
) -> Option<(Vec<Cap>, (i32, i32))> {
    let key_of = |name: &str| {
        bindings.iter().find_map(|(c, a)| {
            let parts: Vec<&str> = c.split('+').collect();
            (a == name
                && parts.len() == 2
                && parts[0].eq_ignore_ascii_case("mod")
                && parts[1].chars().count() == 1)
                .then(|| parts[1].to_uppercase())
        })
    };
    let labels: Vec<String> = WAYS
        .iter()
        .map(|(_, go, _)| key_of(go))
        .collect::<Option<_>>()?;
    let carry = WAYS.iter().any(|(_, _, carry)| Some(*carry) == action);
    let lit = |i: usize| Some(WAYS[i].1) == action || Some(WAYS[i].2) == action;
    let any = (0..4).any(lit);
    let x0 = WIDE + CAP_GAP;
    let row = CAP + CAP_GAP;
    let mut caps = Vec::new();
    if carry {
        caps.push(Cap {
            label: "Shift".into(),
            at: (0, 0),
            size: (WIDE, CAP),
            arrow: None,
            lit: true,
        });
    }
    caps.push(Cap {
        label: main.into(),
        at: (0, row),
        size: (WIDE, CAP),
        arrow: None,
        lit: any,
    });
    let places = [
        (x0 + row, 0),
        (x0, row),
        (x0 + row, row),
        (x0 + 2 * row, row),
    ];
    for (i, (dir, _, _)) in WAYS.iter().enumerate() {
        caps.push(Cap {
            label: labels[i].clone(),
            at: places[i],
            size: (CAP, CAP),
            arrow: Some(*dir),
            lit: lit(i),
        });
    }
    Some((caps, (x0 + 3 * CAP + 2 * CAP_GAP, 2 * CAP + CAP_GAP)))
}

/// The space as the figure draws it: the compositor's grid at hand.
#[derive(Debug, Clone, PartialEq)]
pub struct Space {
    /// Rows and columns.
    pub grid: (usize, usize),
    /// The cell at hand.
    pub at: usize,
    /// The tiles of the cell at hand, x, y, w, h as fractions of it.
    pub tiles: Vec<[f64; 4]>,
    /// The overview's zoom; none when it shows the whole grid.
    pub zoom: Option<f64>,
}

/// A shape of the space's figure, in logical pixels from its corner.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Shape {
    pub at: (i32, i32),
    pub size: (i32, i32),
    pub kind: ShapeKind,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ShapeKind {
    Cell,
    /// The cell at hand.
    Here,
    Tile,
    /// An outline: what the overview shows.
    Frame,
}

const FIGURE_W: i32 = 200;
const FIGURE_MIN_W: i32 = 180;
const CELL_GAP: i32 = 4;

/// The space's figure: shapes from the back, its size, and its caption.
pub fn space(space: &Space, figure: Figure) -> (Vec<Shape>, (i32, i32), String) {
    let mut shapes = Vec::new();
    let shape = |at: (i32, i32), size: (i32, i32), kind| Shape { at, size, kind };
    let (rows, cols) = space.grid;
    let (rows, cols) = (rows.max(1), cols.max(1));
    let cw = ((FIGURE_W - CELL_GAP * (cols as i32 - 1)) / cols as i32).min(60);
    let ch = cw * 5 / 8;
    for i in 0..rows * cols {
        let at = (
            (i % cols) as i32 * (cw + CELL_GAP),
            (i / cols) as i32 * (ch + CELL_GAP),
        );
        let here = i == space.at;
        shapes.push(shape(
            at,
            (cw, ch),
            if here {
                ShapeKind::Here
            } else {
                ShapeKind::Cell
            },
        ));
        if here {
            // An empty cell shows how it splits.
            let example = [[0.0, 0.0, 0.5, 1.0], [0.5, 0.0, 0.5, 1.0]];
            let tiles = if space.tiles.is_empty() {
                &example[..]
            } else {
                &space.tiles[..]
            };
            let (iw, ih) = ((cw - 4) as f64, (ch - 4) as f64);
            for [x, y, w, h] in tiles {
                let (x0, y0) = (
                    at.0 + 2 + (x * iw).round() as i32,
                    at.1 + 2 + (y * ih).round() as i32,
                );
                let (x1, y1) = (
                    at.0 + 2 + ((x + w) * iw).round() as i32,
                    at.1 + 2 + ((y + h) * ih).round() as i32,
                );
                shapes.push(shape(
                    (x0 + 1, y0 + 1),
                    ((x1 - x0 - 2).max(1), (y1 - y0 - 2).max(1)),
                    ShapeKind::Tile,
                ));
            }
        }
    }
    let all = (
        cols as i32 * (cw + CELL_GAP) - CELL_GAP,
        rows as i32 * (ch + CELL_GAP) - CELL_GAP,
    );
    let here = (
        ((space.at % cols) as i32) * (cw + CELL_GAP),
        ((space.at / cols) as i32) * (ch + CELL_GAP),
    );
    let frame = match (figure, space.zoom) {
        (Figure::Whole, _) | (Figure::Overview, None) => Some(((-3, -3), (all.0 + 6, all.1 + 6))),
        (Figure::Overview, Some(zoom)) => {
            let (w, h) = (
                (cw as f64 / zoom).round() as i32,
                (ch as f64 / zoom).round() as i32,
            );
            Some(((here.0 + cw / 2 - w / 2, here.1 + ch / 2 - h / 2), (w, h)))
        }
        _ => None,
    };
    shapes.extend(frame.map(|(at, size)| shape(at, size, ShapeKind::Frame)));
    let caption = match figure {
        Figure::Overview | Figure::Whole => tr!("tutorial-space-seen"),
        _ => tr!("tutorial-space-grid", rows = rows, columns = cols),
    };
    // From the corner: a frame may reach out past the cells.
    let (x0, y0) = shapes
        .iter()
        .fold((0, 0), |(x, y), s| (x.min(s.at.0), y.min(s.at.1)));
    for s in &mut shapes {
        s.at = (s.at.0 - x0, s.at.1 - y0);
    }
    let size = shapes.iter().fold((0, 0), |(w, h), s| {
        (w.max(s.at.0 + s.size.0), h.max(s.at.1 + s.size.1))
    });
    // Narrow ones in the middle of room enough for the caption.
    let room = size.0.max(FIGURE_MIN_W);
    for s in &mut shapes {
        s.at.0 += (room - size.0) / 2;
    }
    (shapes, (room, size.1), caption)
}

/// A display's grids, as the grids' figure draws them.
#[derive(Debug, Clone, PartialEq)]
pub struct Shelf {
    /// The display's name (its connector).
    pub name: String,
    pub grids: Vec<GridBox>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct GridBox {
    /// Counted from 1.
    pub number: usize,
    /// Rows and columns.
    pub shape: (usize, usize),
    /// Each cell has windows.
    pub used: Vec<bool>,
    /// Its display shows it.
    pub shown: bool,
}

/// A figure's labels and where each begins.
pub type Labels = Vec<((i32, i32), String)>;

const MINI_CELL: (i32, i32) = (11, 7);
const MINI_GAP: i32 = 2;
const LINE: i32 = 15;

/// The grids' figure: a row per display (as the overview's grid buttons), each grid a small
/// grid after its number, the one shown lit, the cells with windows filled. Shapes from the
/// back, its words, its size and its caption.
pub fn grids(shelves: &[Shelf], figure: Figure) -> (Vec<Shape>, Labels, (i32, i32), String) {
    let mut shapes = Vec::new();
    let mut words = Vec::new();
    let mut rows: Vec<(String, &[GridBox])> = shelves
        .iter()
        .map(|s| (s.name.clone(), &s.grids[..]))
        .collect();
    let other = figure == Figure::Displays && rows.len() < 2;
    if other {
        rows.push((tr!("tutorial-grids-other"), &[]));
    }
    let named = rows.len() > 1;
    let mut y = 0;
    let mut widest = 0;
    for (name, boxes) in &rows {
        if named {
            words.push(((2, y), name.clone()));
            y += LINE + 2;
        }
        let tallest = boxes
            .iter()
            .map(|b| b.shape.0 as i32 * (MINI_CELL.1 + MINI_GAP) - MINI_GAP)
            .max()
            .unwrap_or(3 * (MINI_CELL.1 + MINI_GAP) - MINI_GAP);
        let mut x = 6;
        for b in boxes.iter() {
            let (rows, cols) = (b.shape.0.max(1), b.shape.1.max(1));
            words.push(((x, y + 4 + (tallest - LINE) / 2), b.number.to_string()));
            x += 12;
            let (w, h) = (
                cols as i32 * (MINI_CELL.0 + MINI_GAP) - MINI_GAP,
                rows as i32 * (MINI_CELL.1 + MINI_GAP) - MINI_GAP,
            );
            let top = y + 5 + (tallest - h) / 2;
            if b.shown {
                shapes.push(Shape {
                    at: (x - 2, top - 2),
                    size: (w + 4, h + 4),
                    kind: ShapeKind::Here,
                });
            }
            for i in 0..rows * cols {
                let at = (
                    x + (i % cols) as i32 * (MINI_CELL.0 + MINI_GAP),
                    top + (i / cols) as i32 * (MINI_CELL.1 + MINI_GAP),
                );
                let kind = if b.used.get(i).copied().unwrap_or(false) {
                    ShapeKind::Tile
                } else {
                    ShapeKind::Cell
                };
                shapes.push(Shape {
                    at,
                    size: MINI_CELL,
                    kind,
                });
            }
            x += w + 10;
        }
        let row_w = x.max(120);
        shapes.push(Shape {
            at: (0, y),
            size: (row_w, tallest + 10),
            kind: ShapeKind::Frame,
        });
        widest = widest.max(row_w);
        y += tallest + 10 + 6;
    }
    let size = (widest.max(FIGURE_MIN_W), y - 6);
    let caption = match figure {
        Figure::Displays => tr!("tutorial-grids-displays"),
        _ => tr!("tutorial-grids"),
    };
    (shapes, words, size, caption)
}

/// The shell's own edge for `action`.
fn edge(action: &str) -> Option<String> {
    Some(match action {
        "home" => tr!("tutorial-edge-home"),
        "overview" => tr!("tutorial-edge-overview"),
        "control-center" => tr!("tutorial-edge-control-center"),
        "notifications" => tr!("tutorial-edge-notifications"),
        "toggle-keyboard" => tr!("tutorial-edge-keyboard"),
        _ => return None,
    })
}

/// The card's own words.
pub fn words() -> Words {
    Words {
        next: tr!("tutorial-next"),
        skip: tr!("tutorial-skip"),
        all_done: tr!("tutorial-all-done"),
        contents: tr!("tutorial-contents"),
        back: tr!("tutorial-back"),
        done: tr!("tutorial-done"),
        offer_app: tr!("tutorial-offer-app"),
        offer: tr!("tutorial-offer"),
        offer_body: tr!("tutorial-offer-body"),
        offer_start: tr!("tutorial-offer-start"),
        unbound: tr!("tutorial-unbound"),
    }
}

pub struct Words {
    pub next: String,
    pub skip: String,
    pub all_done: String,
    pub contents: String,
    pub back: String,
    pub done: String,
    pub offer_app: String,
    pub offer: String,
    pub offer_body: String,
    pub offer_start: String,
    pub unbound: String,
}

#[cfg(test)]
mod tests {
    use super::*;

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
    fn the_data_reads() {
        assert!(!chapters().is_empty());
        let ids: Vec<&str> = chapters().iter().map(|c| c.id.as_str()).collect();
        let mut unique = ids.clone();
        unique.sort();
        unique.dedup();
        assert_eq!(unique.len(), ids.len(), "chapter ids are unique");
        for c in chapters() {
            let mut steps: Vec<&str> = c.steps.iter().map(|s| s.id.as_str()).collect();
            steps.sort();
            let n = steps.len();
            steps.dedup();
            assert_eq!(steps.len(), n, "{}: step ids are unique", c.id);
        }
    }

    /// Every action is taught by a step or passed over with a reason: an action added without
    /// its step fails here.
    #[test]
    fn every_action_is_taught_or_skipped() {
        let taught: Vec<&str> = chapters()
            .iter()
            .flat_map(|c| &c.steps)
            .flat_map(|s| s.action.iter().chain(&s.with))
            .map(String::as_str)
            .collect();
        for name in subline_config::Action::ALL.iter().map(|a| a.name()) {
            let skipped = tour()
                .skip
                .get(name)
                .is_some_and(|why| !why.trim().is_empty());
            assert!(
                taught.contains(&name) || skipped,
                "{name} is neither in a step of steps.toml nor in its [skip] with a reason"
            );
            assert!(
                !(taught.contains(&name) && skipped),
                "{name} is taught and skipped"
            );
        }
        for name in tour().skip.keys() {
            assert!(
                subline_config::Action::named(name).is_some(),
                "[skip] names no action {name}"
            );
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
    fn the_direction_keys_are_the_bindings() {
        let ijkl: Vec<(String, String)> = [
            ("Mod+I", "focus-up"),
            ("Mod+J", "focus-left"),
            ("Mod+Left", "focus-left"),
            ("Mod+K", "focus-down"),
            ("Mod+L", "focus-right"),
            ("Mod+Shift+K", "move-tile-down"),
        ]
        .map(|(c, a)| (c.to_owned(), a.to_owned()))
        .into();
        let labels = |caps: &[Cap]| caps.iter().map(|c| c.label.clone()).collect::<Vec<_>>();
        let lit = |caps: &[Cap]| {
            caps.iter()
                .filter(|c| c.lit)
                .map(|c| c.label.clone())
                .collect::<Vec<_>>()
        };
        let (caps, size) = keys(&ijkl, Some("focus-left"), "Super").unwrap();
        assert_eq!(labels(&caps), ["Super", "I", "J", "K", "L"]);
        assert_eq!(lit(&caps), ["Super", "J"], "Mod goes with the arrow");
        assert_eq!(caps[1].at, (WIDE + CAP_GAP + CAP + CAP_GAP, 0), "I above K");
        assert_eq!(
            size,
            (WIDE + CAP_GAP + 3 * CAP + 2 * CAP_GAP, 2 * CAP + CAP_GAP)
        );
        let (carry, _) = keys(&ijkl, Some("move-tile-down"), "Alt").unwrap();
        assert_eq!(lit(&carry), ["Shift", "Alt", "K"]);
        assert_eq!(carry[0].at, (0, 0), "Shift over Mod");
        let (none, _) = keys(&ijkl, None, "Super").unwrap();
        assert!(lit(&none).is_empty());
        let wasd: Vec<(String, String)> = [
            ("Mod+W", "focus-up"),
            ("Mod+A", "focus-left"),
            ("Mod+S", "focus-down"),
            ("Mod+D", "focus-right"),
        ]
        .map(|(c, a)| (c.to_owned(), a.to_owned()))
        .into();
        assert_eq!(
            labels(&keys(&wasd, None, "Super").unwrap().0),
            ["Super", "W", "A", "S", "D"],
            "rebound, the figure follows"
        );
        assert!(
            keys(&ijkl[..2], None, "Super").is_none(),
            "a way without a key: no figure"
        );
    }

    #[test]
    fn the_space_is_the_persons_grid_with_the_tiles_at_hand() {
        let kinds = |shapes: &[Shape], kind| shapes.iter().filter(|s| s.kind == kind).count();
        let grid = Space {
            grid: (3, 3),
            at: 4,
            tiles: vec![
                [0.0, 0.0, 0.5, 1.0],
                [0.5, 0.0, 0.5, 0.5],
                [0.5, 0.5, 0.5, 0.5],
            ],
            zoom: Some(0.5),
        };
        let (shapes, size, _) = space(&grid, Figure::Space);
        assert_eq!(
            (
                kinds(&shapes, ShapeKind::Cell),
                kinds(&shapes, ShapeKind::Here),
                kinds(&shapes, ShapeKind::Tile),
                kinds(&shapes, ShapeKind::Frame)
            ),
            (8, 1, 3, 0)
        );
        assert!(
            size.0 <= FIGURE_W
                && shapes.iter().all(|s| s.at.0 >= 0
                    && s.at.1 >= 0
                    && s.at.0 + s.size.0 <= size.0
                    && s.at.1 + s.size.1 <= size.1)
        );
        let here = shapes.iter().find(|s| s.kind == ShapeKind::Here).unwrap();
        for tile in shapes.iter().filter(|s| s.kind == ShapeKind::Tile) {
            assert!(
                tile.at.0 >= here.at.0 && tile.at.0 + tile.size.0 <= here.at.0 + here.size.0,
                "the tiles in the cell at hand"
            );
        }
        let empty = Space {
            tiles: Vec::new(),
            ..grid.clone()
        };
        assert_eq!(
            kinds(&space(&empty, Figure::Space).0, ShapeKind::Tile),
            2,
            "an empty cell shows how it splits"
        );
        let (seen, seen_size, _) = space(&grid, Figure::Overview);
        let frame = seen.iter().find(|s| s.kind == ShapeKind::Frame).unwrap();
        assert!(
            frame.size.0 < seen_size.0 && frame.size.0 > here.size.0,
            "the overview sees the cell and around it: {frame:?}"
        );
        let (whole, whole_size, _) = space(&grid, Figure::Whole);
        assert_eq!(
            whole
                .iter()
                .find(|s| s.kind == ShapeKind::Frame)
                .unwrap()
                .size,
            whole_size,
            "the whole grid framed"
        );
        let wide = Space {
            grid: (1, 9),
            ..empty
        };
        assert!(
            space(&wide, Figure::Space).1.0 <= FIGURE_W,
            "nine across fit"
        );
    }

    #[test]
    fn the_grids_are_a_row_a_display_the_one_shown_lit() {
        let grid = |number, shown, used: &[usize]| GridBox {
            number,
            shape: (3, 3),
            used: (0..9).map(|i| used.contains(&i)).collect(),
            shown,
        };
        let one = [Shelf {
            name: "eDP-1".into(),
            grids: vec![grid(1, true, &[4]), grid(2, false, &[0, 4])],
        }];
        let kinds = |shapes: &[Shape], kind| shapes.iter().filter(|s| s.kind == kind).count();
        let (shapes, words, size, _) = grids(&one, Figure::Grids);
        assert_eq!(
            (
                kinds(&shapes, ShapeKind::Cell),
                kinds(&shapes, ShapeKind::Tile),
                kinds(&shapes, ShapeKind::Here),
                kinds(&shapes, ShapeKind::Frame)
            ),
            (15, 3, 1, 1)
        );
        assert_eq!(
            words.iter().map(|(_, w)| w.as_str()).collect::<Vec<_>>(),
            ["1", "2"],
            "one display, no names"
        );
        assert!(
            shapes.iter().all(|s| s.at.0 >= 0
                && s.at.1 >= 0
                && s.at.0 + s.size.0 <= size.0
                && s.at.1 + s.size.1 <= size.1),
            "{size:?} {shapes:?}"
        );
        let (shapes, words, _, _) = grids(&one, Figure::Displays);
        assert_eq!(
            kinds(&shapes, ShapeKind::Frame),
            2,
            "another display beside"
        );
        assert_eq!(words.len(), 4, "named rows: {words:?}");
        let two = [
            one[0].clone(),
            Shelf {
                name: "DP-1".into(),
                grids: vec![grid(3, true, &[])],
            },
        ];
        assert_eq!(
            kinds(&grids(&two, Figure::Displays).0, ShapeKind::Frame),
            2,
            "two displays, none made up"
        );
    }

    #[test]
    fn bad_data_is_told() {
        let bad = "[[chapter]]\nid = \"a\"\nko = \"가\"\nen = \"A\"\n[[chapter.step]]\nid = \"s\"\nko = \"가\"\nen = \"\"\naction = \"spin\"\ndone = [\"view:moon\"]\n[skip]\n";
        let problems = parse(bad).unwrap_err();
        assert!(
            problems
                .iter()
                .any(|p| p.contains("no condition view:moon")),
            "{problems:?}"
        );
        assert!(
            problems.iter().any(|p| p.contains("no action spin")),
            "{problems:?}"
        );
        assert!(
            problems
                .iter()
                .any(|p| p.contains("a text in each language")),
            "{problems:?}"
        );
        let half = bad.replace("en = \"\"", "en = \"A\"\ntouch_ko = \"가\"");
        let problems = parse(&half).unwrap_err();
        assert!(
            problems
                .iter()
                .any(|p| p.contains("the finger's way in each language")),
            "{problems:?}"
        );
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
        assert_eq!(walk.step().unwrap().id, "hangul");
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
        assert_eq!(
            (walk.chapter, walk.step().unwrap().id.as_str()),
            (screen + 1, chapters()[screen + 1].steps[0].id.as_str()),
            "on into the next chapter"
        );
        walk.back(&f, t);
        assert_eq!(
            (walk.chapter, walk.step().unwrap().id.as_str()),
            (screen, "home"),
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

    #[test]
    fn progress_is_kept_by_step_and_none_is_a_first_login() {
        let dir = std::env::temp_dir().join(format!("subline-tutorial-{}", std::process::id()));
        let path = dir.join("subline/tutorial.json");
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(Progress::load(&path), None);
        let mut p = Progress {
            offered: true,
            ..Progress::default()
        };
        let space = &chapters()[0];
        p.mark(&space.id, &space.steps[0].id);
        p.mark(&space.id, &space.steps[0].id);
        p.save(&path).unwrap();
        let back = Progress::load(&path).unwrap();
        assert_eq!(back.done.len(), 1);
        assert!(back.offered);
        assert_eq!(back.next_place(), (0, 1));
        assert!(!back.chapter_done(space));
        assert_eq!(back.count(), (1, places().count()));
        std::fs::write(&path, r#"{"done":["space.why","space.directions","space.overview","space.whole","space.back"],"offered":true}"#).unwrap();
        assert!(
            Progress::load(&path).unwrap().chapter_done(space),
            "every step there is"
        );
        std::fs::write(&path, r#"{"done":["space"],"offered":true}"#).unwrap();
        let old = Progress::load(&path).unwrap();
        assert!(
            old.chapter_done(space),
            "a chapter id of before is all its steps"
        );
        assert_eq!(old.next_place(), (1, 0));
        assert!(
            !path.with_extension("json.new").exists(),
            "written beside and moved over"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn how_reads_the_persons_keys_and_gestures() {
        let settings = subline_config::Settings::default();
        let bindings = vec![("Mod+O".to_owned(), "overview".to_owned())];
        let ways = how("overview", &bindings, "Super", &settings);
        assert_eq!(ways[0], "Super+O");
        assert!(
            ways.len() >= 2,
            "the edge and the four fingers too: {ways:?}"
        );
        let off = subline_config::Settings::parse("version = 1\n[shell]\nedges = false\n[gestures.four]\nup = \"none\"\npinch_in = \"none\"\n").0;
        assert_eq!(how("overview", &bindings, "Alt", &off), ["Alt+O"]);
        assert!(how("pick-color", &[], "Super", &settings).is_empty());
        let left = vec![("Mod+J".to_owned(), "focus-left".to_owned())];
        assert_eq!(
            how("focus-left", &left, "Super", &settings),
            ["Super+J"],
            "the fingers go to the cell beside"
        );
        let size = chapters()
            .iter()
            .flat_map(|c| &c.steps)
            .find(|s| s.id == "size")
            .unwrap();
        let keys: Vec<(String, String)> = [
            ("Mod+R", "cycle-split"),
            ("Mod+Equal", "grow-tile"),
            ("Mod+Minus", "shrink-tile"),
        ]
        .map(|(c, a)| (c.to_owned(), a.to_owned()))
        .into();
        let told = super::ways(size, &keys, "Super", &settings, false);
        assert_eq!(told.len(), 3);
        assert!(
            told[0].ends_with(" Super+R") && told[1].ends_with(" Super+Equal"),
            "each with its name: {told:?}"
        );
        let touched = super::ways(size, &keys, "Super", &settings, true);
        assert_eq!(
            (touched[0].as_str(), &touched[1..]),
            (size.touch().expect("the seam"), &told[..]),
            "the finger's way first on a touch display"
        );
        let close = chapters()
            .iter()
            .flat_map(|c| &c.steps)
            .find(|s| s.id == "close")
            .unwrap();
        assert_eq!(
            super::ways(close, &[], "Super", &settings, true),
            [close.touch().unwrap()],
            "with no key bound the finger's way is still told"
        );
        assert!(super::ways(close, &[], "Super", &settings, false).is_empty());
    }
}
