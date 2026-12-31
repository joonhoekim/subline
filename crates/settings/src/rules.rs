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

/// Whether a rule holds for the settings as they are.
type When = fn(&Settings) -> bool;

/// A knob another setting decides for or leaves unused: `when` it does, the row says `says`.
struct Ruled {
    key: &'static str,
    when: When,
    says: fn() -> String,
}

const RULED: &[Ruled] = &[
    Ruled {
        key: "empty.content",
        when: |s| s.flag("empty.follow_physical"),
        says: || tr!("rule-empty-follows"),
    },
    Ruled {
        key: "top_bar.window_icons",
        when: |s| !s.flag("shell.top_bar"),
        says: || tr!("rule-no-top-bar"),
    },
    Ruled {
        key: "notifications.time_format",
        when: |s| !s.flag("notifications.server"),
        says: || tr!("rule-no-notifications"),
    },
    Ruled {
        key: "input_pad.ask",
        when: |s| s.flag("input_pad.auto"),
        says: || tr!("rule-input-pad-auto"),
    },
    Ruled {
        key: "overview.frost_blur",
        when: unfrosted,
        says: || tr!("rule-not-frosted"),
    },
    Ruled {
        key: "overview.frost_dark",
        when: unfrosted,
        says: || tr!("rule-not-frosted"),
    },
    Ruled {
        key: "overview.frost_light",
        when: unfrosted,
        says: || tr!("rule-not-frosted"),
    },
    Ruled {
        key: "top_bar.grid_map",
        when: |s| !s.flag("shell.top_bar"),
        says: || tr!("rule-no-top-bar"),
    },
    Ruled {
        key: "top_bar.clipboard",
        when: |s| !s.flag("shell.top_bar"),
        says: || tr!("rule-no-top-bar"),
    },
    Ruled {
        key: "top_bar.clipboard",
        when: |s| s.number("clipboard.history") < 1.0,
        says: || tr!("rule-no-clipboard"),
    },
    Ruled {
        key: "top_bar.monitor",
        when: |s| !s.flag("shell.top_bar"),
        says: || tr!("rule-no-top-bar"),
    },
    Ruled {
        key: "control_center.page_rows",
        when: |s| !s.flag("control_center.pages"),
        says: || tr!("rule-no-pages"),
    },
    Ruled {
        key: "top_bar.marks",
        when: |s| !s.flag("shell.top_bar"),
        says: || tr!("rule-no-top-bar"),
    },
    Ruled {
        key: "top_bar.ssh",
        when: |s| !s.flag("shell.top_bar"),
        says: || tr!("rule-no-top-bar"),
    },
    Ruled {
        key: "top_bar.monitor_frame",
        when: |s| !s.flag("shell.top_bar"),
        says: || tr!("rule-no-top-bar"),
    },
    Ruled {
        key: "top_bar.monitor_frame",
        when: |s| !s.flag("top_bar.monitor"),
        says: || tr!("rule-no-monitor"),
    },
    Ruled {
        key: "top_bar.monitor_items",
        when: |s| !s.flag("shell.top_bar"),
        says: || tr!("rule-no-top-bar"),
    },
    Ruled {
        key: "top_bar.monitor_items",
        when: |s| !s.flag("top_bar.monitor"),
        says: || tr!("rule-no-monitor"),
    },
    Ruled {
        key: "keyboard.show",
        when: |s| !s.flag("shell.osk"),
        says: no_osk,
    },
    Ruled {
        key: "keyboard.adjust",
        when: |s| !s.flag("shell.osk"),
        says: no_osk,
    },
    Ruled {
        key: "keyboard.preview",
        when: |s| !s.flag("shell.osk"),
        says: no_osk,
    },
    Ruled {
        key: "keyboard.long_press",
        when: |s| !s.flag("shell.osk"),
        says: no_osk,
    },
    Ruled {
        key: "keyboard.hold_modifiers",
        when: |s| !s.flag("shell.osk"),
        says: no_osk,
    },
    Ruled {
        key: "focus.border",
        when: |s| !s.flag("focus.highlight"),
        says: no_highlight,
    },
    Ruled {
        key: "focus.border_color",
        when: |s| !s.flag("focus.highlight") || !s.flag("focus.border"),
        says: || tr!("rule-no-border"),
    },
    Ruled {
        key: "focus.border_width",
        when: |s| !s.flag("focus.highlight") || !s.flag("focus.border"),
        says: || tr!("rule-no-border"),
    },
    Ruled {
        key: "focus.border_radius",
        when: |s| !s.flag("focus.highlight") || !s.flag("focus.border"),
        says: || tr!("rule-no-border"),
    },
    Ruled {
        key: "focus.border_side",
        when: |s| !s.flag("focus.highlight") || !s.flag("focus.border"),
        says: || tr!("rule-no-border"),
    },
    Ruled {
        key: "focus.unfocused",
        when: |s| !s.flag("focus.highlight") || !s.flag("focus.border"),
        says: || tr!("rule-no-border"),
    },
    Ruled {
        key: "focus.unfocused_color",
        when: |s| {
            !s.flag("focus.highlight") || !s.flag("focus.border") || !s.flag("focus.unfocused")
        },
        says: || tr!("rule-no-unfocused"),
    },
    Ruled {
        key: "focus.glow",
        when: |s| !s.flag("focus.highlight") || !s.flag("focus.border"),
        says: || tr!("rule-no-border"),
    },
    Ruled {
        key: "focus.glow_size",
        when: |s| !s.flag("focus.highlight") || !s.flag("focus.border") || !s.flag("focus.glow"),
        says: || tr!("rule-no-glow"),
    },
    Ruled {
        key: "focus.dim",
        when: |s| !s.flag("focus.highlight"),
        says: no_highlight,
    },
    Ruled {
        key: "focus.dim_strength",
        when: |s| !s.flag("focus.highlight") || !s.flag("focus.dim"),
        says: || tr!("rule-no-dim"),
    },
    Ruled {
        key: "focus.away",
        when: |s| !s.flag("focus.highlight"),
        says: no_highlight,
    },
    Ruled {
        key: "touchpad.tap_drag",
        when: |s| !s.flag("touchpad.tap"),
        says: || tr!("rule-no-tap"),
    },
    Ruled {
        key: "touchpad.edge_continue_lines_s",
        when: edge_continue_off,
        says: no_edge_continue,
    },
    Ruled {
        key: "touchpad.edge_continue_zone_mm",
        when: edge_continue_off,
        says: no_edge_continue,
    },
    Ruled {
        key: "touchpad.edge_continue_wait_ms",
        when: edge_continue_off,
        says: no_edge_continue,
    },
    Ruled {
        key: "touchpad.edge_continue_hold_mm",
        when: edge_continue_off,
        says: no_edge_continue,
    },
    Ruled {
        key: "moves.map_ms",
        when: |s| !s.flag("moves.map"),
        says: || tr!("rule-no-map"),
    },
    Ruled {
        key: "moves.duration_ms",
        when: |s| s.choice("moves.easing") == "spring",
        says: || tr!("rule-spring"),
    },
    Ruled {
        key: "overview.labels_at",
        when: |s| !s.flag("overview.labels"),
        says: || tr!("rule-no-labels"),
    },
    Ruled {
        key: "display.late_frame_callbacks",
        when: |s| !s.flag("display.late_latch"),
        says: || tr!("rule-no-late-latch"),
    },
    Ruled {
        key: "lock.after_off",
        when: |s| !s.flag("lock.enabled"),
        says: || tr!("rule-no-lock"),
    },
    Ruled {
        key: "lock.on_sleep",
        when: |s| !s.flag("lock.enabled"),
        says: || tr!("rule-no-lock"),
    },
    Ruled {
        key: "haptics.strength",
        when: |s| !s.flag("haptics.enabled"),
        says: || tr!("rule-no-haptics"),
    },
    Ruled {
        key: "haptics.keys",
        when: |s| !s.flag("haptics.enabled"),
        says: || tr!("rule-no-haptics-elsewhere"),
    },
    Ruled {
        key: "haptics.key_strength",
        when: |s| !s.flag("haptics.enabled"),
        says: || tr!("rule-no-haptics-elsewhere"),
    },
    Ruled {
        key: "haptics.key_strength",
        when: |s| !s.flag("haptics.keys"),
        says: || tr!("rule-no-key-haptics"),
    },
    Ruled {
        key: "overview.label_size",
        when: |s| !s.flag("overview.labels"),
        says: || tr!("rule-no-labels"),
    },
];

/// Knobs that mean something only while other knobs are set so: (knob, when it is shown).
const SHOWN: &[(&str, When)] = &[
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
    let ruled = RULED
        .iter()
        .find(|r| r.key == knob.key && (r.when)(settings));
    Look {
        title: knob.title(),
        subtitle: ruled.map(|r| (r.says)()).unwrap_or_else(|| knob.about()),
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
        for key in RULED.iter().map(|r| r.key).chain(SHOWN.iter().map(|r| r.0)) {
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
