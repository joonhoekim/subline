//! How knob rows follow other settings: rows another setting decides for or leaves unused,
//! rows that mean something only in one state, and the workspace rows that change with the mode.

use subline_config::{Knob, Settings};
use subline_i18n::tr;

fn not_stacked() -> String {
    tr!("rule-not-stacked")
}

fn no_osk() -> String {
    tr!("rule-no-osk")
}

fn grid_only() -> String {
    tr!("rule-grid-only")
}

fn no_highlight() -> String {
    tr!("rule-no-highlight")
}

/// Knobs other settings decide for or leave unused: (knob, when, what the row says then).
const RULED: &[(&str, fn(&Settings) -> bool, fn() -> String)] = &[
    ("keyboard.auto_show", |s| s.flag("keyboard.follow_physical"), || tr!("rule-osk-follows")),
    ("empty.content", |s| s.flag("empty.follow_physical"), || tr!("rule-empty-follows")),
    ("workspaces.count", stacked, not_stacked),
    ("workspaces.start", stacked, not_stacked),
    ("strip.ribbon_icons", |s| !s.flag("shell.strip"), || tr!("rule-no-strip")),
    ("notifications.time_format", |s| !s.flag("notifications.server"), || tr!("rule-no-notifications")),
    ("input_pad.ask", |s| s.flag("input_pad.auto"), || tr!("rule-input-pad-auto")),
    ("overview.frost_blur", |s| s.choice("overview.empty_style") != "frosted" && s.choice("overview.lifted_style") != "frosted", || tr!("rule-not-frosted")),
    ("overview.frost_dark", |s| s.choice("overview.empty_style") != "frosted" && s.choice("overview.lifted_style") != "frosted", || tr!("rule-not-frosted")),
    ("overview.frost_light", |s| s.choice("overview.empty_style") != "frosted" && s.choice("overview.lifted_style") != "frosted", || tr!("rule-not-frosted")),
    ("strip.grid_map", |s| !s.flag("shell.strip"), || tr!("rule-no-strip")),
    ("strip.clipboard", |s| !s.flag("shell.strip"), || tr!("rule-no-strip")),
    ("strip.clipboard", |s| s.number("clipboard.history") < 1.0, || tr!("rule-no-clipboard")),
    ("strip.monitor", |s| !s.flag("shell.strip"), || tr!("rule-no-strip")),
    ("strip.monitor_items", |s| !s.flag("shell.strip"), || tr!("rule-no-strip")),
    ("strip.monitor_items", |s| !s.flag("strip.monitor"), || tr!("rule-no-monitor")),
    ("strip.grid_map", |s| !grid(s), || tr!("rule-not-grid")),
    ("keyboard.auto_show", |s| !s.flag("shell.osk"), no_osk),
    ("keyboard.preview", |s| !s.flag("shell.osk"), no_osk),
    ("keyboard.long_press", |s| !s.flag("shell.osk"), no_osk),
    ("focus.border", |s| !s.flag("focus.highlight"), no_highlight),
    ("focus.border_color", |s| !s.flag("focus.highlight") || !s.flag("focus.border"), || tr!("rule-no-border")),
    ("focus.border_width", |s| !s.flag("focus.highlight") || !s.flag("focus.border"), || tr!("rule-no-border")),
    ("focus.border_radius", |s| !s.flag("focus.highlight") || !s.flag("focus.border"), || tr!("rule-no-border")),
    ("focus.dim", |s| !s.flag("focus.highlight"), no_highlight),
    ("focus.dim_strength", |s| !s.flag("focus.highlight") || !s.flag("focus.dim"), || tr!("rule-no-dim")),
    ("touchpad.tap_drag", |s| !s.flag("touchpad.tap"), || tr!("rule-no-tap")),
    ("moves.map", |s| !grid(s), grid_only),
    ("moves.map_ms", |s| !grid(s), grid_only),
    ("moves.map_ms", |s| !s.flag("moves.map"), || tr!("rule-no-map")),
    ("moves.grid_fade", |s| !grid(s), grid_only),
    ("moves.carry", |s| !grid(s), grid_only),
    ("moves.easing", |s| !grid(s), grid_only),
    ("moves.duration_ms", |s| !grid(s), grid_only),
    ("moves.duration_ms", |s| s.choice("moves.easing") == "spring", || tr!("rule-spring")),
    ("moves.zoom", |s| !grid(s), grid_only),
    ("tiles.overflow", |s| !grid(s), grid_only),
    ("tiles.min_width", |s| !grid(s), grid_only),
    ("tiles.min_height", |s| !grid(s), grid_only),
    ("overview.labels_at", |s| !s.flag("overview.labels"), || tr!("rule-no-labels")),
];

/// Knobs that mean something only while other knobs are set so: (knob, when it is shown).
const SHOWN: &[(&str, fn(&Settings) -> bool)] = &[
    ("appearance.accent_color", |s| s.choice("appearance.accent") == "custom"),
    ("overview.whole_fit", |s| !s.flag("overview.fit")),
    ("overview.whole_zoom", |s| !s.flag("overview.fit") && !s.flag("overview.whole_fit")),
    ("focus.border_custom", |s| s.choice("focus.border_color") == "custom"),
    ("moves.curve", |s| s.choice("moves.easing") == "custom"),
    ("workspaces.columns", grid),
    ("workspaces.default", |s| s.choice("workspaces.mode") == "fixed"),
];

/// What a row says in grid mode, where the count is of rows: (knob, title, subtitle).
const IN_GRID: &[(&str, fn() -> String, fn() -> String)] = &[
    ("workspaces.count", || tr!("rule-grid-rows"), || tr!("rule-grid-rows-about")),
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
        title: in_grid.map_or_else(|| knob.title(), |r| (r.1)()),
        subtitle: ruled.map(|r| (r.2)()).or(in_grid.map(|r| (r.2)())).unwrap_or_else(|| knob.about()),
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
        let grid = subline_i18n::with_lang(subline_i18n::Lang::Ko, || look(count, &parse("grid")));
        assert_eq!((grid.title.as_str(), grid.sensitive), ("줄 수", true));
        let grid = subline_i18n::with_lang(subline_i18n::Lang::En, || look(count, &parse("grid")));
        assert_eq!(grid.title, "Rows");
        let stacked = look(count, &parse("dynamic"));
        assert_eq!((stacked.title, stacked.subtitle, stacked.sensitive), (count.title(), not_stacked(), false));
        let fixed = look(count, &parse("fixed"));
        assert_eq!((fixed.title, fixed.subtitle, fixed.visible), (count.title(), count.about(), None));
        assert_eq!(look(knob("workspaces.default"), &parse("fixed")).visible, Some(true));
        assert_eq!(look(knob("workspaces.columns"), &parse("fixed")).visible, Some(false));
        assert_eq!(steps(count, 1.0, &parse("grid")), Some((None, 2.0, true)));
        assert_eq!(steps(count, 1.0, &parse("fixed")), Some((None, 1.0, false)));
    }
}
