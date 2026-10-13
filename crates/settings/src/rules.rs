//! How knob rows follow other settings: rows another setting decides for or leaves unused,
//! rows that mean something only in one state, and the workspace rows that change with the mode.

use subline_config::{Knob, Settings};

const NOT_STACKED: &str = "아래로 쌓기에서는 쓰지 않는다. 방식을 '격자'나 '고정'으로 바꾸면 고를 수 있다";
const NO_OSK: &str = "화상 키보드를 끄면 쓰이지 않는다. 화면 페이지 '셸 구성'의 화상 키보드를 켜면 고를 수 있다";
const NO_HIGHLIGHT: &str = "'포커스 강조'를 켜면 고를 수 있다";

/// Knobs other settings decide for or leave unused: (knob, when, what the row says then).
const RULED: &[(&str, fn(&Settings) -> bool, &str)] = &[
    ("keyboard.auto_show", |s| s.flag("keyboard.follow_physical"), "물리 키보드를 따라 자동으로 정해진다. 위의 '물리 키보드 따라가기'를 끄면 직접 고를 수 있다"),
    ("empty.content", |s| s.flag("empty.follow_physical"), "물리 키보드를 따라 자동으로 정해진다: 키보드가 있으면 없음, 없으면 홈. 위의 '물리 키보드 따라가기'를 끄면 직접 고를 수 있다"),
    ("workspaces.count", stacked, NOT_STACKED),
    ("workspaces.start", stacked, NOT_STACKED),
    ("strip.ribbon_icons", |s| !s.flag("shell.strip"), "상단 스트립을 끄면 쓰이지 않는다. '셸 구성'의 상단 스트립을 켜면 고를 수 있다"),
    ("keyboard.auto_show", |s| !s.flag("shell.osk"), NO_OSK),
    ("keyboard.preview", |s| !s.flag("shell.osk"), NO_OSK),
    ("keyboard.long_press", |s| !s.flag("shell.osk"), NO_OSK),
    ("focus.border", |s| !s.flag("focus.highlight"), NO_HIGHLIGHT),
    ("focus.border_color", |s| !s.flag("focus.highlight") || !s.flag("focus.border"), "테두리를 켜면 고를 수 있다"),
    ("focus.dim", |s| !s.flag("focus.highlight"), NO_HIGHLIGHT),
    ("focus.dim_strength", |s| !s.flag("focus.highlight") || !s.flag("focus.dim"), "'다른 창 어둡게'를 켜면 고를 수 있다"),
];

/// Knobs that mean something only while other knobs are set so: (knob, when it is shown).
const SHOWN: &[(&str, fn(&Settings) -> bool)] = &[
    ("appearance.accent_color", |s| s.choice("appearance.accent") == "custom"),
    ("focus.border_custom", |s| s.choice("focus.border_color") == "custom"),
    ("workspaces.columns", grid),
    ("workspaces.default", |s| s.choice("workspaces.mode") == "fixed"),
];

/// What a row says in grid mode, where the count is of rows: (knob, title, subtitle).
const IN_GRID: &[(&str, &str, &str)] = &[
    ("workspaces.count", "줄 수", "격자의 줄 수, 홀수만. 로그인하면 가운데 칸에서 시작한다. 줄이면 없어지는 줄의 창은 가장 가까운 칸으로 간다"),
];

fn stacked(s: &Settings) -> bool {
    s.choice("workspaces.mode") == "dynamic"
}

fn grid(s: &Settings) -> bool {
    s.choice("workspaces.mode") == "grid"
}

/// How a knob's row looks now.
#[derive(Debug, PartialEq)]
pub struct Look {
    pub title: String,
    pub subtitle: String,
    pub sensitive: bool,
    /// `None` for rows that are always shown.
    pub visible: Option<bool>,
}

pub fn look(knob: &Knob, settings: &Settings) -> Look {
    let in_grid = IN_GRID.iter().find(|r| r.0 == knob.key && grid(settings));
    let ruled = RULED.iter().find(|r| r.0 == knob.key && (r.1)(settings));
    Look {
        title: in_grid.map_or_else(|| knob.title(), |r| r.1.to_owned()),
        subtitle: ruled.map(|r| r.2).or(in_grid.map(|r| r.2)).map_or_else(|| knob.about(), str::to_owned),
        sensitive: ruled.is_none(),
        visible: SHOWN.iter().find(|r| r.0 == knob.key).map(|r| (r.1)(settings)),
    }
}

/// How a number knob's field steps: (lowest, highest, step, only on steps), where it differs
/// from the knob's own range. Workspaces in a grid come in odd numbers, and the default one is
/// one of those there are.
pub fn steps(knob: &Knob, min: f64, settings: &Settings) -> Option<(Option<(f64, f64)>, f64, bool)> {
    match knob.key {
        "workspaces.default" => Some((Some((min, settings.number("workspaces.count"))), 1.0, false)),
        "workspaces.count" | "workspaces.columns" => {
            let odd = knob.key == "workspaces.columns" || grid(settings);
            Some((None, if odd { 2.0 } else { 1.0 }, odd))
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn knob(key: &str) -> &'static Knob {
        Knob::get(key).unwrap()
    }

    #[test]
    fn rules_name_knobs() {
        for key in RULED.iter().map(|r| r.0).chain(SHOWN.iter().map(|r| r.0)).chain(IN_GRID.iter().map(|r| r.0)) {
            assert!(Knob::get(key).is_some(), "{key}");
        }
    }

    #[test]
    fn the_workspace_count_by_mode() {
        let parse = |mode: &str| Settings::parse(&format!("[workspaces]\nmode = \"{mode}\"\n")).0;
        let count = knob("workspaces.count");
        let grid = look(count, &parse("grid"));
        assert_eq!((grid.title.as_str(), grid.sensitive), ("줄 수", true));
        let stacked = look(count, &parse("dynamic"));
        assert_eq!((stacked.title, stacked.subtitle.as_str(), stacked.sensitive), (count.title(), NOT_STACKED, false));
        let fixed = look(count, &parse("fixed"));
        assert_eq!((fixed.title, fixed.subtitle, fixed.visible), (count.title(), count.about(), None));
        assert_eq!(look(knob("workspaces.default"), &parse("fixed")).visible, Some(true));
        assert_eq!(look(knob("workspaces.columns"), &parse("fixed")).visible, Some(false));
        assert_eq!(steps(count, 1.0, &parse("grid")), Some((None, 2.0, true)));
        assert_eq!(steps(count, 1.0, &parse("fixed")), Some((None, 1.0, false)));
    }
}
