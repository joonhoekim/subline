//! How knob rows follow other settings: rows another setting decides for or leaves unused,
//! rows that mean something only in one state.

use subline_config::{BorderColor, EmptyStyle, Knob, LiftedStyle, NightSchedule, Settings};
use subline_i18n::tr;

fn no_osk() -> String {
    tr!("rule-no-osk")
}

fn no_highlight() -> String {
    tr!("rule-no-highlight")
}

fn no_edge_continue() -> String {
    tr!("rule-no-edge-continue")
}

fn edge_continue_off(s: &Settings) -> bool {
    !s.flag("touchpad.edge_continue")
}

/// Knobs other settings decide for or leave unused: (knob, when, what the row says then).
const RULED: &[(&str, fn(&Settings) -> bool, fn() -> String)] = &[
    (
        "empty.content",
        |s| s.flag("empty.follow_physical"),
        || tr!("rule-empty-follows"),
    ),
    (
        "top_bar.window_icons",
        |s| !s.flag("shell.top_bar"),
        || tr!("rule-no-top-bar"),
    ),
    (
        "notifications.time_format",
        |s| !s.flag("notifications.server"),
        || tr!("rule-no-notifications"),
    ),
    (
        "input_pad.ask",
        |s| s.flag("input_pad.auto"),
        || tr!("rule-input-pad-auto"),
    ),
    ("overview.frost_blur", unfrosted, || tr!("rule-not-frosted")),
    ("overview.frost_dark", unfrosted, || tr!("rule-not-frosted")),
    ("overview.frost_light", unfrosted, || {
        tr!("rule-not-frosted")
    }),
    (
        "top_bar.grid_map",
        |s| !s.flag("shell.top_bar"),
        || tr!("rule-no-top-bar"),
    ),
    (
        "top_bar.clipboard",
        |s| !s.flag("shell.top_bar"),
        || tr!("rule-no-top-bar"),
    ),
    (
        "top_bar.clipboard",
        |s| s.number("clipboard.history") < 1.0,
        || tr!("rule-no-clipboard"),
    ),
    (
        "top_bar.monitor",
        |s| !s.flag("shell.top_bar"),
        || tr!("rule-no-top-bar"),
    ),
    (
        "control_center.page_rows",
        |s| !s.flag("control_center.pages"),
        || tr!("rule-no-pages"),
    ),
    (
        "top_bar.marks",
        |s| !s.flag("shell.top_bar"),
        || tr!("rule-no-top-bar"),
    ),
    (
        "top_bar.monitor_frame",
        |s| !s.flag("shell.top_bar"),
        || tr!("rule-no-top-bar"),
    ),
    (
        "top_bar.monitor_frame",
        |s| !s.flag("top_bar.monitor"),
        || tr!("rule-no-monitor"),
    ),
    (
        "top_bar.monitor_items",
        |s| !s.flag("shell.top_bar"),
        || tr!("rule-no-top-bar"),
    ),
    (
        "top_bar.monitor_items",
        |s| !s.flag("top_bar.monitor"),
        || tr!("rule-no-monitor"),
    ),
    ("keyboard.show", |s| !s.flag("shell.osk"), no_osk),
    ("keyboard.adjust", |s| !s.flag("shell.osk"), no_osk),
    ("keyboard.preview", |s| !s.flag("shell.osk"), no_osk),
    ("keyboard.long_press", |s| !s.flag("shell.osk"), no_osk),
    ("focus.border", |s| !s.flag("focus.highlight"), no_highlight),
    (
        "focus.border_color",
        |s| !s.flag("focus.highlight") || !s.flag("focus.border"),
        || tr!("rule-no-border"),
    ),
    (
        "focus.border_width",
        |s| !s.flag("focus.highlight") || !s.flag("focus.border"),
        || tr!("rule-no-border"),
    ),
    (
        "focus.border_radius",
        |s| !s.flag("focus.highlight") || !s.flag("focus.border"),
        || tr!("rule-no-border"),
    ),
    (
        "focus.border_side",
        |s| !s.flag("focus.highlight") || !s.flag("focus.border"),
        || tr!("rule-no-border"),
    ),
    (
        "focus.unfocused",
        |s| !s.flag("focus.highlight") || !s.flag("focus.border"),
        || tr!("rule-no-border"),
    ),
    (
        "focus.unfocused_color",
        |s| !s.flag("focus.highlight") || !s.flag("focus.border") || !s.flag("focus.unfocused"),
        || tr!("rule-no-unfocused"),
    ),
    (
        "focus.glow",
        |s| !s.flag("focus.highlight") || !s.flag("focus.border"),
        || tr!("rule-no-border"),
    ),
    (
        "focus.glow_size",
        |s| !s.flag("focus.highlight") || !s.flag("focus.border") || !s.flag("focus.glow"),
        || tr!("rule-no-glow"),
    ),
    ("focus.dim", |s| !s.flag("focus.highlight"), no_highlight),
    (
        "focus.dim_strength",
        |s| !s.flag("focus.highlight") || !s.flag("focus.dim"),
        || tr!("rule-no-dim"),
    ),
    ("focus.away", |s| !s.flag("focus.highlight"), no_highlight),
    (
        "touchpad.tap_drag",
        |s| !s.flag("touchpad.tap"),
        || tr!("rule-no-tap"),
    ),
    (
        "touchpad.edge_continue_lines_s",
        edge_continue_off,
        no_edge_continue,
    ),
    (
        "touchpad.edge_continue_zone_mm",
        edge_continue_off,
        no_edge_continue,
    ),
    (
        "touchpad.edge_continue_wait_ms",
        edge_continue_off,
        no_edge_continue,
    ),
    (
        "touchpad.edge_continue_hold_mm",
        edge_continue_off,
        no_edge_continue,
    ),
    (
        "moves.map_ms",
        |s| !s.flag("moves.map"),
        || tr!("rule-no-map"),
    ),
    (
        "moves.duration_ms",
        |s| s.choice("moves.easing") == "spring",
        || tr!("rule-spring"),
    ),
    (
        "overview.labels_at",
        |s| !s.flag("overview.labels"),
        || tr!("rule-no-labels"),
    ),
    (
        "display.late_frame_callbacks",
        |s| !s.flag("display.late_latch"),
        || tr!("rule-no-late-latch"),
    ),
    (
        "lock.after_off",
        |s| !s.flag("lock.enabled"),
        || tr!("rule-no-lock"),
    ),
    (
        "lock.on_sleep",
        |s| !s.flag("lock.enabled"),
        || tr!("rule-no-lock"),
    ),
    (
        "haptics.strength",
        |s| !s.flag("haptics.enabled"),
        || tr!("rule-no-haptics"),
    ),
    (
        "haptics.keys",
        |s| !s.flag("haptics.enabled"),
        || tr!("rule-no-haptics-elsewhere"),
    ),
    (
        "haptics.key_strength",
        |s| !s.flag("haptics.enabled"),
        || tr!("rule-no-haptics-elsewhere"),
    ),
    (
        "haptics.key_strength",
        |s| !s.flag("haptics.keys"),
        || tr!("rule-no-key-haptics"),
    ),
    (
        "overview.label_size",
        |s| !s.flag("overview.labels"),
        || tr!("rule-no-labels"),
    ),
];

/// Knobs that mean something only while other knobs are set so: (knob, when it is shown).
const SHOWN: &[(&str, fn(&Settings) -> bool)] = &[
    ("appearance.accent_color", |s| {
        s.choice("appearance.accent") == "custom"
    }),
    ("overview.whole_fit", |s| !s.flag("overview.fit")),
    ("overview.whole_zoom", |s| {
        !s.flag("overview.fit") && !s.flag("overview.whole_fit")
    }),
    ("focus.border_custom", |s| {
        s.chosen::<BorderColor>("focus.border_color") == BorderColor::Custom
    }),
    ("moves.curve", |s| s.choice("moves.easing") == "custom"),
    ("night.from", |s| {
        s.chosen::<NightSchedule>("night.schedule") == NightSchedule::Times
    }),
    ("night.to", |s| {
        s.chosen::<NightSchedule>("night.schedule") == NightSchedule::Times
    }),
];

fn unfrosted(s: &Settings) -> bool {
    s.chosen::<EmptyStyle>("overview.empty_style") != EmptyStyle::Frosted
        && s.chosen::<LiftedStyle>("overview.lifted_style") != LiftedStyle::Frosted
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
    let ruled = RULED.iter().find(|r| r.0 == knob.key && (r.1)(settings));
    Look {
        title: knob.title(),
        subtitle: ruled.map(|r| (r.2)()).unwrap_or_else(|| knob.about()),
        sensitive: ruled.is_none(),
        visible: SHOWN
            .iter()
            .find(|r| r.0 == knob.key)
            .map(|r| (r.1)(settings)),
    }
}

/// The step a number knob's field keeps to, where it has one: a grid's rows and columns come
/// in odd numbers.
pub fn steps(knob: &Knob) -> Option<f64> {
    matches!(knob.key, "grid.rows" | "grid.columns").then_some(2.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn knob(key: &str) -> &'static Knob {
        Knob::get(key).unwrap()
    }

    #[test]
    fn rules_name_knobs() {
        for key in RULED.iter().map(|r| r.0).chain(SHOWN.iter().map(|r| r.0)) {
            assert!(Knob::get(key).is_some(), "{key}");
        }
    }

    #[test]
    fn the_rows_and_columns_step_by_odd_numbers() {
        let count = knob("grid.rows");
        let rows =
            subline_i18n::with_lang(subline_i18n::Lang::Ko, || look(count, &Settings::default()));
        assert_eq!((rows.title.as_str(), rows.sensitive), ("줄 수", true));
        assert_eq!(
            subline_i18n::with_lang(subline_i18n::Lang::En, || look(count, &Settings::default()))
                .title,
            "Rows"
        );
        assert_eq!(steps(count), Some(2.0));
        assert_eq!(steps(knob("grid.columns")), Some(2.0));
    }
}
