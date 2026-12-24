use std::{collections::BTreeMap, sync::OnceLock, time::Duration};

use serde::Deserialize;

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
    /// The current cell's tiles are split another way.
    Mode,
    Language,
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
                "mode" => Fact::Mode,
                "language" => Fact::Language,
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
            Cond::Changed(Fact::Mode) => now.cell == then.cell && now.mode != then.mode,
            Cond::Changed(Fact::Language) => now.language != then.language,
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
    /// The input language, by its id.
    pub language: String,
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
    /// How the current cell's tiles are split, by name.
    pub mode: String,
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

#[derive(Debug)]
struct Tour {
    chapters: Vec<Chapter>,
    skip: BTreeMap<String, String>,
}

/// Every problem in `text` as the tour's data, or the chapters and the actions passed over.
fn parse(text: &str) -> Result<Tour, Vec<String>> {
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
        Ok(Tour {
            chapters,
            skip: data.skip,
        })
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
        parse(include_str!("../steps.toml"))
            .unwrap_or_else(|problems| panic!("steps.toml: {}", problems.join("; ")))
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

#[cfg(test)]
mod tests {
    use super::*;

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
}
