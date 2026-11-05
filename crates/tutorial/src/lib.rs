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
pub const PASSED: Duration = Duration::from_millis(800);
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
    /// The action it teaches, by its name in the action table.
    pub action: Option<String>,
    pub done: Vec<Cond>,
    /// Read and "Next": nothing to do.
    pub read: bool,
    pub needs: Vec<Need>,
    /// Draws the direction keys beside its words.
    pub keys: bool,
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
    Capture,
    Picker,
    /// More windows than when the step began.
    MoreWindows,
    Changed(Fact),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Fact {
    Focused,
    Workspace,
    Width,
    Maximized,
    Hangul,
    /// The window that had the focus is in another workspace or cell.
    Place,
}

/// What a step needs to mean anything; without it, it is passed over.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Need {
    Touch,
    Keyboard,
    Grid,
    Ribbon,
    Displays,
    Recorder,
}

impl Cond {
    pub fn parse(text: &str) -> Option<Cond> {
        Some(match text.split_once(':') {
            Some(("view", v @ ("home" | "overview" | "ribbon"))) => Cond::View(v.into()),
            Some(("view", v @ ("!home" | "!overview" | "!ribbon"))) => Cond::NotView(v[1..].into()),
            Some(("panel", p @ ("control-center" | "notifications"))) => Cond::Panel(p.into()),
            Some(("more", "windows")) => Cond::MoreWindows,
            Some(("changed", fact)) => Cond::Changed(match fact {
                "focused" => Fact::Focused,
                "workspace" => Fact::Workspace,
                "width" => Fact::Width,
                "maximized" => Fact::Maximized,
                "hangul" => Fact::Hangul,
                "place" => Fact::Place,
                _ => return None,
            }),
            None => match text {
                "whole" => Cond::Whole,
                "detail" => Cond::Detail,
                "osk" => Cond::Osk,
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
            Cond::Capture => now.capture,
            Cond::Picker => now.picker,
            Cond::MoreWindows => now.windows > then.windows,
            Cond::Changed(Fact::Focused) => now.focused.is_some() && now.focused != then.focused,
            Cond::Changed(Fact::Workspace) => now.workspace != then.workspace,
            Cond::Changed(Fact::Width) => now.focused == then.focused && now.width != then.width,
            Cond::Changed(Fact::Maximized) => now.maximized != then.maximized,
            Cond::Changed(Fact::Hangul) => now.hangul != then.hangul,
            Cond::Changed(Fact::Place) => now.focused.is_some() && now.focused == then.focused && now.place != then.place,
        }
    }
}

impl Need {
    fn parse(text: &str) -> Option<Need> {
        Some(match text {
            "touch" => Need::Touch,
            "keyboard" => Need::Keyboard,
            "grid" => Need::Grid,
            "ribbon" => Need::Ribbon,
            "displays" => Need::Displays,
            "recorder" => Need::Recorder,
            _ => return None,
        })
    }

    fn met(self, facts: &Facts) -> bool {
        match self {
            Need::Touch => facts.touch,
            Need::Keyboard => facts.keyboard,
            Need::Grid => facts.grid,
            Need::Ribbon => !facts.grid,
            Need::Displays => facts.displays > 1,
            Need::Recorder => facts.recorder,
        }
    }
}

/// The shell as the tour reads it, made by the compositor from what its IPC state shows.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Facts {
    /// "ribbon", "home" or "overview".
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
    /// The grid at hand and its active workspace (in grid mode its cell).
    pub workspace: (usize, usize),
    /// Where the focused window lies: its grid and workspace.
    pub place: Option<(usize, usize)>,
    /// The focused column's width, as IPC names it.
    pub width: Option<String>,
    pub maximized: bool,
    pub grid: bool,
    pub touch: bool,
    pub keyboard: bool,
    pub displays: usize,
    pub recorder: bool,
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
    action: Option<String>,
    #[serde(default)]
    done: Vec<String>,
    #[serde(default)]
    read: bool,
    #[serde(default)]
    needs: Vec<String>,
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
            let mut needs = Vec::new();
            for n in &s.needs {
                match Need::parse(n) {
                    Some(need) => needs.push(need),
                    None => problems.push(format!("{}.{}: no need {n}", c.id, s.id)),
                }
            }
            if s.done.is_empty() != s.read {
                problems.push(format!("{}.{}: a step is read or has something to do, one of the two", c.id, s.id));
            }
            if let Some(action) = &s.action
                && subline_config::Action::get(action).is_none()
            {
                problems.push(format!("{}.{}: no action {action}", c.id, s.id));
            }
            if s.ko.trim().is_empty() || s.en.trim().is_empty() {
                problems.push(format!("{}.{}: a text in each language", c.id, s.id));
            }
            let keys = match s.figure.as_deref() {
                None => false,
                Some("keys") => true,
                Some(f) => {
                    problems.push(format!("{}.{}: no figure {f}", c.id, s.id));
                    false
                }
            };
            steps.push(Step { id: s.id, ko: s.ko, en: s.en, action: s.action, done, read: s.read, needs, keys });
        }
        chapters.push(Chapter { id: c.id, ko: c.ko, en: c.en, steps });
    }
    if problems.is_empty() { Ok((chapters, data.skip)) } else { Err(problems) }
}

fn tour() -> &'static Tour {
    static TOUR: OnceLock<Tour> = OnceLock::new();
    TOUR.get_or_init(|| {
        let (chapters, skip) = parse(include_str!("../steps.toml")).unwrap_or_else(|problems| panic!("steps.toml: {}", problems.join("; ")));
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

    pub fn applies(&self, facts: &Facts) -> bool {
        self.needs.iter().all(|n| n.met(facts))
    }

    pub fn done(&self, then: &Facts, now: &Facts) -> bool {
        !self.read && self.done.iter().all(|c| c.met(then, now))
    }
}

/// Where the tour is.
#[derive(Debug, Clone, PartialEq)]
pub enum Stage {
    /// At a step; the facts and the time when it began.
    Step(usize, Facts, Instant),
    /// The step just done, shown so until then.
    Passed(usize, Instant),
    /// Every step of the chapter done.
    End,
}

/// A tour under way through one chapter.
#[derive(Debug, Clone, PartialEq)]
pub struct Walk {
    pub chapter: usize,
    pub stage: Stage,
}

impl Walk {
    /// At the first step of `chapter` that applies.
    pub fn start(chapter: usize, facts: &Facts, now: Instant) -> Walk {
        Walk::start_at(chapter, 0, facts, now)
    }

    /// At step `step` of `chapter`, or the first after it that applies.
    pub fn start_at(chapter: usize, step: usize, facts: &Facts, now: Instant) -> Walk {
        let mut walk = Walk { chapter, stage: Stage::End };
        walk.to(step, facts, now);
        walk
    }

    pub fn chapter(&self) -> &'static Chapter {
        &chapters()[self.chapter]
    }

    /// The step shown, done or not.
    pub fn step(&self) -> Option<(usize, &'static Step)> {
        let i = match self.stage {
            Stage::Step(i, _, _) | Stage::Passed(i, _) => i,
            Stage::End => return None,
        };
        Some((i, &self.chapter().steps[i]))
    }

    fn to(&mut self, from: usize, facts: &Facts, now: Instant) {
        let steps = &self.chapter().steps;
        self.stage = match (from..steps.len()).find(|&i| steps[i].applies(facts)) {
            Some(i) => Stage::Step(i, facts.clone(), now),
            None => Stage::End,
        };
    }

    /// The shell as it is now: a step done shows so, then gives way to the next. Whether it
    /// moved on.
    pub fn tick(&mut self, facts: &Facts, now: Instant) -> bool {
        match &self.stage {
            Stage::Step(i, then, since) if now.duration_since(*since) >= SHOWN && self.chapter().steps[*i].done(then, facts) => {
                self.stage = Stage::Passed(*i, now);
                true
            }
            Stage::Passed(i, at) if now.duration_since(*at) >= PASSED => {
                let next = i + 1;
                self.to(next, facts, now);
                true
            }
            _ => false,
        }
    }

    /// "Next" on a read step, or past a step skipped.
    pub fn next(&mut self, facts: &Facts, now: Instant) {
        if let Some((i, _)) = self.step() {
            self.to(i + 1, facts, now);
        }
    }

    /// The steps that apply and which of them are behind.
    pub fn dots(&self, facts: &Facts) -> (usize, usize) {
        let steps = &self.chapter().steps;
        let shown: Vec<usize> = (0..steps.len()).filter(|&i| steps[i].applies(facts)).collect();
        let at = match self.step() {
            Some((i, _)) => shown.iter().filter(|&&s| s < i).count(),
            None => shown.len(),
        };
        (at, shown.len())
    }
}

/// What has been done, kept across sessions: `$XDG_STATE_HOME/subline/tutorial.json`.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Progress {
    /// Chapters done, by id.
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
        Some(serde_json::from_str(&text).unwrap_or_default())
    }

    pub fn save(&self, path: &Path) -> std::io::Result<()> {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        std::fs::write(path, serde_json::to_string_pretty(self).unwrap_or_default())
    }

    pub fn mark(&mut self, chapter: &str) {
        if !self.done.iter().any(|c| c == chapter) {
            self.done.push(chapter.into());
        }
    }

    /// The first chapter not done, or the first.
    pub fn next_chapter(&self) -> usize {
        chapters().iter().position(|c| !self.done.contains(&c.id)).unwrap_or(0)
    }
}

/// The ways `action` is done, as the person's settings bind them: its keys (`bindings` as
/// combo and action, `main` the Mod key's name) and its gestures.
pub fn how(action: &str, bindings: &[(String, String)], main: &str, settings: &subline_config::Settings) -> Vec<String> {
    let mut ways: Vec<String> = Vec::new();
    if let Some((combo, _)) = bindings.iter().find(|(_, a)| a == action) {
        ways.push(combo.split('+').map(|p| if p.eq_ignore_ascii_case("mod") { main } else { p }).collect::<Vec<_>>().join("+"));
    }
    if settings.flag("shell.edges")
        && let Some(edge) = edge(action)
    {
        ways.push(edge);
    }
    for (key, text) in gestures() {
        if settings.choice(key) == action {
            ways.push(text);
        }
    }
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

pub const CAP: i32 = 34;
pub const CAP_GAP: i32 = 4;
const SHIFT_W: i32 = 52;

/// The four ways and the actions that go them, as the figure lays them out.
const WAYS: [(Dir, &str, &str); 4] = [
    (Dir::Up, "focus-workspace-up", "move-column-to-workspace-up"),
    (Dir::Left, "focus-column-left", "move-column-left"),
    (Dir::Down, "focus-workspace-down", "move-column-to-workspace-down"),
    (Dir::Right, "focus-column-right", "move-column-right"),
];

/// The direction keys as `bindings` bind them (the first "Mod+<one key>" of each way), an
/// inverted T, with the key `action` presses lit and Shift before them when it carries the
/// window. None when a way has no such key.
pub fn keys(bindings: &[(String, String)], action: Option<&str>) -> Option<(Vec<Cap>, (i32, i32))> {
    let key_of = |name: &str| {
        bindings.iter().find(|(c, a)| a == name && c.split('+').count() == 2 && c.split('+').next().is_some_and(|m| m.eq_ignore_ascii_case("mod")) && c.split('+').nth(1).is_some_and(|k| k.chars().count() == 1)).map(|(c, _)| c.split('+').nth(1).unwrap_or_default().to_uppercase())
    };
    let labels: Vec<String> = WAYS.iter().map(|(_, go, _)| key_of(go)).collect::<Option<_>>()?;
    let carry = WAYS.iter().any(|(_, _, carry)| Some(*carry) == action);
    let lit = |i: usize| Some(WAYS[i].1) == action || Some(WAYS[i].2) == action;
    let x0 = if carry { SHIFT_W + CAP_GAP } else { 0 };
    let row = CAP + CAP_GAP;
    let mut caps = Vec::new();
    if carry {
        caps.push(Cap { label: "Shift".into(), at: (0, row), size: (SHIFT_W, CAP), arrow: None, lit: true });
    }
    let places = [(x0 + row, 0), (x0, row), (x0 + row, row), (x0 + 2 * row, row)];
    for (i, (dir, _, _)) in WAYS.iter().enumerate() {
        caps.push(Cap { label: labels[i].clone(), at: places[i], size: (CAP, CAP), arrow: Some(*dir), lit: lit(i) });
    }
    Some((caps, (x0 + 3 * CAP + 2 * CAP_GAP, 2 * CAP + CAP_GAP)))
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

fn gestures() -> [(&'static str, String); 12] {
    [
        ("gestures.three.left", tr!("tutorial-gesture-three-left")),
        ("gestures.three.right", tr!("tutorial-gesture-three-right")),
        ("gestures.three.up", tr!("tutorial-gesture-three-up")),
        ("gestures.three.down", tr!("tutorial-gesture-three-down")),
        ("gestures.three.pinch_in", tr!("tutorial-gesture-three-pinch-in")),
        ("gestures.three.pinch_out", tr!("tutorial-gesture-three-pinch-out")),
        ("gestures.four.left", tr!("tutorial-gesture-four-left")),
        ("gestures.four.right", tr!("tutorial-gesture-four-right")),
        ("gestures.four.up", tr!("tutorial-gesture-four-up")),
        ("gestures.four.down", tr!("tutorial-gesture-four-down")),
        ("gestures.four.pinch_in", tr!("tutorial-gesture-four-pinch-in")),
        ("gestures.four.pinch_out", tr!("tutorial-gesture-four-pinch-out")),
    ]
}

/// The card's own words.
pub fn words() -> Words {
    Words {
        next: tr!("tutorial-next"),
        skip: tr!("tutorial-skip"),
        close: tr!("tutorial-close"),
        again: tr!("tutorial-again"),
        chapter_done: tr!("tutorial-chapter-done"),
        all_done: tr!("tutorial-all-done"),
        next_chapter: tr!("tutorial-next-chapter"),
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
    pub close: String,
    pub again: String,
    pub chapter_done: String,
    pub all_done: String,
    pub next_chapter: String,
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
        Facts { view: "ribbon".into(), windows: 1, focused: Some(1), place: Some((0, 0)), displays: 1, ..Facts::default() }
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
        let taught: Vec<&str> = chapters().iter().flat_map(|c| &c.steps).filter_map(|s| s.action.as_deref()).collect();
        for action in subline_config::ACTIONS {
            let skipped = tour().skip.get(action.name).is_some_and(|why| !why.trim().is_empty());
            assert!(taught.contains(&action.name) || skipped, "{} is neither in a step of steps.toml nor in its [skip] with a reason", action.name);
            assert!(!(taught.contains(&action.name) && skipped), "{} is taught and skipped", action.name);
        }
        for name in tour().skip.keys() {
            assert!(subline_config::Action::get(name).is_some(), "[skip] names no action {name}");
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
        assert_eq!(walk.step().unwrap().1.id, "left");
    }

    #[test]
    fn the_direction_keys_are_the_bindings() {
        let ijkl: Vec<(String, String)> = [("Mod+I", "focus-workspace-up"), ("Mod+J", "focus-column-left"), ("Mod+Left", "focus-column-left"), ("Mod+K", "focus-workspace-down"), ("Mod+L", "focus-column-right"), ("Mod+Shift+K", "move-column-to-workspace-down")]
            .map(|(c, a)| (c.to_owned(), a.to_owned()))
            .into();
        let (caps, size) = keys(&ijkl, Some("focus-column-left")).unwrap();
        assert_eq!(caps.iter().map(|c| c.label.as_str()).collect::<Vec<_>>(), ["I", "J", "K", "L"]);
        assert_eq!(caps.iter().filter(|c| c.lit).map(|c| c.label.as_str()).collect::<Vec<_>>(), ["J"]);
        assert_eq!(caps[0].at, (CAP + CAP_GAP, 0), "I above K");
        assert_eq!(size, (3 * CAP + 2 * CAP_GAP, 2 * CAP + CAP_GAP));
        let (carry, _) = keys(&ijkl, Some("move-column-to-workspace-down")).unwrap();
        assert_eq!(carry.iter().filter(|c| c.lit).map(|c| c.label.as_str()).collect::<Vec<_>>(), ["Shift", "K"]);
        let wasd: Vec<(String, String)> = [("Mod+W", "focus-workspace-up"), ("Mod+A", "focus-column-left"), ("Mod+S", "focus-workspace-down"), ("Mod+D", "focus-column-right")].map(|(c, a)| (c.to_owned(), a.to_owned())).into();
        assert_eq!(keys(&wasd, None).unwrap().0.iter().map(|c| c.label.as_str()).collect::<Vec<_>>(), ["W", "A", "S", "D"], "rebound, the figure follows");
        assert!(keys(&ijkl[..2], None).is_none(), "a way without a key: no figure");
    }

    #[test]
    fn bad_data_is_told() {
        let bad = "[[chapter]]\nid = \"a\"\nko = \"가\"\nen = \"A\"\n[[chapter.step]]\nid = \"s\"\nko = \"가\"\nen = \"\"\naction = \"spin\"\ndone = [\"view:moon\"]\n[skip]\n";
        let problems = parse(bad).unwrap_err();
        assert!(problems.iter().any(|p| p.contains("no condition view:moon")), "{problems:?}");
        assert!(problems.iter().any(|p| p.contains("no action spin")), "{problems:?}");
        assert!(problems.iter().any(|p| p.contains("a text in each language")), "{problems:?}");
    }

    #[test]
    fn a_step_is_done_by_what_changed_since_it_began() {
        let then = facts();
        let mut now = then.clone();
        assert!(!Cond::MoreWindows.met(&then, &now));
        now.windows = 3;
        assert!(Cond::MoreWindows.met(&then, &now), "however many there were");
        assert!(!Cond::Changed(Fact::Focused).met(&then, &now));
        now.focused = Some(2);
        assert!(Cond::Changed(Fact::Focused).met(&then, &now));
        assert!(!Cond::Changed(Fact::Place).met(&then, &now), "another window is no move");
        let mut moved = then.clone();
        moved.place = Some((0, 1));
        assert!(Cond::Changed(Fact::Place).met(&then, &moved));
        assert!(Cond::View("ribbon".into()).met(&then, &then));
    }

    #[test]
    fn a_walk_passes_each_step_and_ends() {
        let home = chapter("screen").unwrap();
        let mut f = facts();
        let t = Instant::now();
        let mut walk = Walk::start(home, &f, t);
        assert_eq!(walk.step().unwrap().1.id, "strip");
        assert!(!walk.tick(&f, t + SHOWN), "a read step waits for Next");
        walk.next(&f, t);
        assert_eq!(walk.step().unwrap().1.id, "home");
        assert_eq!(walk.dots(&f), (1, 2));
        f.view = "home".into();
        assert!(!walk.tick(&f, t), "read before it is done");
        let t = t + SHOWN;
        assert!(walk.tick(&f, t));
        assert!(matches!(walk.stage, Stage::Passed(..)));
        assert!(!walk.tick(&f, t + Duration::from_millis(100)), "shown done a moment");
        assert!(walk.tick(&f, t + PASSED));
        assert_eq!(walk.stage, Stage::End);
    }

    #[test]
    fn steps_that_need_what_is_not_there_are_passed_over() {
        let windows = chapter("tiles").unwrap();
        let ribbon = facts();
        let ids = |f: &Facts| chapters()[windows].steps.iter().filter(|s| s.applies(f)).map(|s| s.id.clone()).collect::<Vec<_>>();
        assert!(ids(&ribbon).contains(&"width".to_owned()) && !ids(&ribbon).contains(&"maximize".to_owned()) && !ids(&ribbon).contains(&"split".to_owned()));
        let grid = Facts { grid: true, ..facts() };
        assert!(!ids(&grid).contains(&"width".to_owned()) && ids(&grid).contains(&"maximize".to_owned()));
    }

    #[test]
    fn progress_is_kept_and_none_is_a_first_login() {
        let dir = std::env::temp_dir().join(format!("subline-tutorial-{}", std::process::id()));
        let path = dir.join("subline/tutorial.json");
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(Progress::load(&path), None);
        let mut p = Progress { offered: true, ..Progress::default() };
        p.mark("screen");
        p.mark("screen");
        p.save(&path).unwrap();
        let back = Progress::load(&path).unwrap();
        assert_eq!(back.done, ["screen"]);
        assert!(back.offered);
        assert_eq!(back.next_chapter(), 0, "screen is not the first chapter");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn how_reads_the_persons_keys_and_gestures() {
        let settings = subline_config::Settings::default();
        let bindings = vec![("Mod+O".to_owned(), "overview".to_owned())];
        let ways = how("overview", &bindings, "Super", &settings);
        assert_eq!(ways[0], "Super+O");
        assert!(ways.len() >= 2, "the edge and the four fingers too: {ways:?}");
        let off = subline_config::Settings::parse("version = 1\n[shell]\nedges = false\n[gestures.four]\nup = \"none\"\npinch_in = \"none\"\n").0;
        assert_eq!(how("overview", &bindings, "Alt", &off), ["Alt+O"]);
        assert!(how("pick-color", &[], "Super", &settings).is_empty());
    }
}
