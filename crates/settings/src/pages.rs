//! The app's pages in sidebar order, section by section: which knobs each shows, under which
//! group titles, and what else it holds.

use std::collections::HashMap;

use adw::prelude::*;
use subline_i18n::tr;

use crate::{
    about, apps, bluetooth, cursors, datetime, display_page, displays, edges, file::Shared,
    gestures, grid_page, home_page, keyboard, keys, knobs, locale, mice, osk, pinned, pip, power,
    printers, shaders, sound, tour, ui::Ui, users, wifi,
};

/// Knobs under a title. A page built of more than knob rows may show a knob its own way: the
/// built-in display's scale is a row of the 디스플레이 page, applied and confirmed with the rest.
pub struct Group {
    pub title: fn() -> String,
    pub keys: &'static [&'static str],
}

/// Knobs for fine tuning, folded away at the end of their group until asked for; a group of
/// nothing else is one folded row. A group folds two or more or none: a lone row is not worth
/// a fold.
#[rustfmt::skip]
pub const FOLDED: &[&str] = &[
    "gesture.zoom_settle_px",
    "gesture.zoom_quicken_px",
    "gesture.zoom_quicken",
    "gesture.move_threshold_mm", "gesture.pinch_mm", "gesture.decision_window_ms",
    "gesture.spring_omega", "gesture.spring_damping", "gesture.projection_decel_s", "gesture.commit_fraction", "gesture.commit_mm", "gesture.menu_grow", "gesture.switcher_grow", "gesture.window_grow",
    "edges.top.left_end", "edges.top.right_start", "edges.bottom.left_end", "edges.bottom.right_start", "edges.left.top_end", "edges.left.bottom_start", "edges.right.top_end", "edges.right.bottom_start",
    "gesture.dock_mm", "gesture.home_mm", "gesture.flick_mm_s",
    "input_pad.scroll_mm", "input_pad.tap_ms", "input_pad.tap_mm", "input_pad.drag_ms",
    "touchpad.edge_continue_lines_s", "touchpad.edge_continue_zone_mm", "touchpad.edge_continue_wait_ms",
    "touchpad.edge_continue_hold_mm",
    "keyboard.sound_letter", "keyboard.sound_space", "keyboard.sound_enter", "keyboard.sound_backspace", "keyboard.sound_modifier", "keyboard.sound_layer", "keyboard.sound_other",
    "keyboard.sound_letter_volume", "keyboard.sound_space_volume", "keyboard.sound_enter_volume", "keyboard.sound_backspace_volume", "keyboard.sound_modifier_volume", "keyboard.sound_layer_volume", "keyboard.sound_other_volume",
    "display.sharp_scaling", "display.vrr_pen", "display.late_latch", "display.late_frame_callbacks",
    "overview.frost_blur", "overview.frost_dark", "overview.frost_light",
    "pip.margin", "pip.tab_mm",
];

/// What a page is built with.
pub struct PageCtx<'a> {
    pub ui: &'a Ui,
    pub file: &'a Shared,
    pub page: &'static Page,
    /// Every knob row by key, for search to find.
    pub rows: &'a mut HashMap<&'static str, adw::ActionRow>,
}

impl PageCtx<'_> {
    /// A group of the page's knob rows.
    pub fn group(&mut self, group: &Group) -> adw::PreferencesGroup {
        knobs::group(group, self.file, self.rows)
    }

    /// Adds every knob group of the page.
    pub fn add_groups(&mut self, to: &adw::PreferencesPage) {
        for group in self.page.groups {
            to.add(&self.group(group));
        }
    }
}

/// Builds a page's content: its knob groups and whatever else it holds.
pub type Build = fn(&mut PageCtx) -> adw::PreferencesPage;

/// The sidebar's sections, each under its heading.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Section {
    /// The tour, first and under no heading: where a new person begins.
    Start,
    Connect,
    Display,
    Input,
    Workspace,
    Shell,
    System,
}

impl Section {
    pub fn title(self) -> String {
        match self {
            Section::Start => String::new(),
            Section::Connect => tr!("section-connect"),
            Section::Display => tr!("section-display"),
            Section::Input => tr!("section-input"),
            Section::Workspace => tr!("section-workspace"),
            Section::Shell => tr!("section-shell"),
            Section::System => tr!("section-system"),
        }
    }
}

pub struct Page {
    /// For `--page` and the remembered page.
    pub id: &'static str,
    pub section: Section,
    pub title: fn() -> String,
    pub icon: &'static str,
    /// More words a search finds the page by.
    pub words: fn() -> String,
    pub groups: &'static [Group],
    pub build: Build,
}

pub static PAGES: &[Page] = &[
    Page {
        id: "tour",
        section: Section::Start,
        title: || tr!("page-tour"),
        icon: "help-browser-symbolic",
        words: || tr!("page-tour-words"),
        groups: &[Group {
            title: String::new,
            keys: &["tutorial.offer"],
        }],
        build: tour::page,
    },
    Page {
        id: "wifi",
        section: Section::Connect,
        title: || tr!("page-wifi"),
        icon: "network-wireless-symbolic",
        words: || tr!("page-wifi-words"),
        groups: &[],
        build: wifi::page,
    },
    Page {
        id: "bluetooth",
        section: Section::Connect,
        title: || tr!("page-bluetooth"),
        icon: "bluetooth-symbolic",
        words: || tr!("page-bluetooth-words"),
        groups: &[],
        build: bluetooth::page,
    },
    Page {
        id: "printers",
        section: Section::Connect,
        title: || tr!("page-printers"),
        icon: "printer-symbolic",
        words: || tr!("page-printers-words"),
        groups: &[],
        build: printers::page,
    },
    Page {
        id: "displays",
        section: Section::Display,
        title: || tr!("page-displays"),
        icon: "video-joined-displays-symbolic",
        words: || tr!("page-displays-words"),
        groups: &[
            Group {
                title: || tr!("display-brightness"),
                keys: &[
                    "display.auto_brightness",
                    "white_point.enabled",
                    "white_point.level",
                ],
            },
            Group {
                title: || tr!("display-night"),
                keys: &[
                    "night.enabled",
                    "night.schedule",
                    "night.from",
                    "night.to",
                    "night.temperature",
                    "color.fade",
                ],
            },
            Group {
                title: || tr!("displays-builtin"),
                keys: &["display.scale", "display.vrr"],
            },
            Group {
                title: || tr!("display-rotation"),
                keys: &["display.auto_rotate", "display.rotation_animation"],
            },
            Group {
                title: String::new,
                keys: &[
                    "display.sharp_scaling",
                    "display.vrr_pen",
                    "display.late_latch",
                    "display.late_frame_callbacks",
                ],
            },
        ],
        build: displays::page,
    },
    Page {
        id: "shaders",
        section: Section::Display,
        title: || tr!("page-shaders"),
        icon: "applications-graphics-symbolic",
        words: || tr!("page-shaders-words"),
        groups: &[Group {
            title: String::new,
            keys: &["shaders.on", "display.shader_lock"],
        }],
        build: shaders::page,
    },
    Page {
        id: "sound",
        section: Section::Display,
        title: || tr!("page-sound"),
        icon: "audio-volume-high-symbolic",
        words: || tr!("page-sound-words"),
        groups: &[
            Group {
                title: || tr!("sound-feedback"),
                keys: &["sound.volume_feedback"],
            },
            Group {
                title: || tr!("sound-vibration"),
                keys: &["haptics.enabled", "haptics.strength"],
            },
        ],
        build: sound::page,
    },
    Page {
        id: "power",
        section: Section::Display,
        title: || tr!("page-power"),
        icon: "battery-symbolic",
        words: || tr!("page-power-words"),
        groups: &[
            Group {
                title: || tr!("power-mode-by-source"),
                keys: &["power.profile_ac", "power.profile_battery"],
            },
            Group {
                title: || tr!("power-screen-off"),
                keys: &["display.idle_off_min", "display.dim_after"],
            },
            Group {
                title: || tr!("power-sleep"),
                keys: &[
                    "power.suspend_idle_min_battery",
                    "power.suspend_idle_min_ac",
                    "power.lid",
                    "power.key",
                    "power.touch_wake",
                    "power.keep_awake",
                    "power.key_logind",
                ],
            },
            Group {
                title: || tr!("power-critical"),
                keys: &["power.critical_percent", "power.critical_action"],
            },
            Group {
                title: || tr!("power-saver-mode"),
                keys: &[
                    "power.saver_auto",
                    "power.saver_monitor",
                    "power.saver_motion",
                    "power.saver_haptics",
                ],
            },
        ],
        build: power::page,
    },
    Page {
        id: "keyboard",
        section: Section::Input,
        title: || tr!("page-keyboard"),
        icon: "input-keyboard-symbolic",
        words: || tr!("page-keyboard-words"),
        groups: &[
            Group {
                title: || tr!("languages-title"),
                keys: &["keyboard.languages"],
            },
            Group {
                title: || tr!("keyboard-layout"),
                keys: &[
                    "keyboard.right_alt_language",
                    "keyboard.xkb_options",
                    "keyboard.rctrl_hanja",
                ],
            },
            Group {
                title: || tr!("languages-learned"),
                keys: &["keyboard.learn"],
            },
            Group {
                title: || tr!("keyboard-input-method"),
                keys: &["keyboard.input_method"],
            },
            Group {
                title: || tr!("keyboard-repeat"),
                keys: &["keyboard.repeat_delay_ms", "keyboard.repeat_rate"],
            },
            Group {
                title: || tr!("keyboard-clipboard"),
                keys: &[
                    "clipboard.history",
                    "clipboard.keep",
                    "clipboard.ignore",
                    "clipboard.max_kb",
                ],
            },
        ],
        build: keyboard::page,
    },
    Page {
        id: "osk",
        section: Section::Input,
        title: || tr!("page-osk"),
        icon: "input-keyboard-symbolic",
        words: || tr!("page-osk-words"),
        groups: &[
            Group {
                title: || tr!("osk-when"),
                keys: &[
                    "keyboard.show",
                    "keyboard.adjust",
                    "keyboard.preview",
                    "keyboard.long_press",
                    "keyboard.hold_modifiers",
                ],
            },
            Group {
                title: || tr!("osk-board"),
                keys: &[
                    "keyboard.style_portrait",
                    "keyboard.style_landscape",
                    "keyboard.osk_layout",
                    "keyboard.boards",
                    "keyboard.height_portrait",
                    "keyboard.height_landscape",
                    "keyboard.split_width",
                ],
            },
            Group {
                title: || tr!("osk-haptics"),
                keys: &["haptics.keys", "haptics.key_strength"],
            },
            Group {
                title: || tr!("osk-sound"),
                keys: &[
                    "keyboard.sound",
                    "keyboard.sound_volume",
                    "keyboard.sound_pack",
                    "keyboard.sound_letter",
                    "keyboard.sound_space",
                    "keyboard.sound_enter",
                    "keyboard.sound_backspace",
                    "keyboard.sound_modifier",
                    "keyboard.sound_layer",
                    "keyboard.sound_other",
                    "keyboard.sound_letter_volume",
                    "keyboard.sound_space_volume",
                    "keyboard.sound_enter_volume",
                    "keyboard.sound_backspace_volume",
                    "keyboard.sound_modifier_volume",
                    "keyboard.sound_layer_volume",
                    "keyboard.sound_other_volume",
                ],
            },
            Group {
                title: || tr!("osk-skin"),
                keys: &["keyboard.skin"],
            },
        ],
        build: osk::page,
    },
    Page {
        id: "input_pad",
        section: Section::Input,
        title: || tr!("page-input-pad"),
        icon: "input-touchpad-symbolic",
        words: || tr!("page-input-pad-words"),
        groups: &[
            Group {
                title: || tr!("input-pad-when"),
                keys: &["input_pad.auto", "input_pad.ask"],
            },
            Group {
                title: || tr!("input-pad-layout"),
                keys: &["input_pad.keys_share"],
            },
            Group {
                title: || tr!("input-pad-touchpad"),
                keys: &[
                    "input_pad.speed",
                    "input_pad.scroll",
                    "input_pad.scroll_mm",
                    "input_pad.tap_ms",
                    "input_pad.tap_mm",
                    "input_pad.drag_ms",
                ],
            },
            Group {
                title: || tr!("input-pad-gestures"),
                keys: &["input_pad.swipe_share", "input_pad.gesture_mm"],
            },
        ],
        build: knobs::page,
    },
    Page {
        id: "mouse",
        section: Section::Input,
        title: || tr!("page-mouse"),
        icon: "input-mouse-symbolic",
        words: || tr!("page-mouse-words"),
        groups: &[
            Group {
                title: || tr!("keyboard-mouse"),
                keys: &[
                    "mouse.speed",
                    "mouse.accel_profile",
                    "mouse.natural_scroll",
                    "mouse.scroll_factor",
                    "mouse.left_handed",
                ],
            },
            Group {
                title: || tr!("keyboard-touchpad"),
                keys: &[
                    "touchpad.speed",
                    "touchpad.accel_profile",
                    "touchpad.natural_scroll",
                    "touchpad.scroll_method",
                    "touchpad.scroll_factor",
                    "touchpad.tap",
                    "touchpad.tap_drag",
                    "touchpad.click_method",
                    "touchpad.disable_while_typing",
                    "touchpad.left_handed",
                ],
            },
            Group {
                title: || tr!("mouse-edge-continue"),
                keys: &[
                    "touchpad.edge_continue",
                    "touchpad.edge_continue_lines_s",
                    "touchpad.edge_continue_zone_mm",
                    "touchpad.edge_continue_wait_ms",
                    "touchpad.edge_continue_hold_mm",
                ],
            },
        ],
        build: mice::page,
    },
    Page {
        id: "cursor",
        section: Section::Input,
        title: || tr!("page-cursor"),
        icon: "find-location-symbolic",
        words: || tr!("page-cursor-words"),
        groups: &[Group {
            title: || tr!("cursor-themes"),
            keys: &["appearance.cursor_theme"],
        }],
        build: cursors::page,
    },
    Page {
        id: "pen",
        section: Section::Input,
        title: || tr!("page-pen"),
        icon: "document-edit-symbolic",
        words: || tr!("page-pen-words"),
        groups: &[Group {
            title: String::new,
            keys: &[
                "pen.pressure",
                "pen.button",
                "pen.button2",
                "pen.hide_cursor",
            ],
        }],
        build: knobs::page,
    },
    Page {
        id: "keys",
        section: Section::Input,
        title: || tr!("page-keys"),
        icon: "preferences-desktop-keyboard-shortcuts-symbolic",
        words: || tr!("page-keys-words"),
        groups: &[Group {
            title: String::new,
            keys: &["keys.mod"],
        }],
        build: keys::page,
    },
    Page {
        id: "gesture",
        section: Section::Input,
        title: || tr!("page-gesture"),
        icon: "input-tablet-symbolic",
        words: || tr!("page-gesture-words"),
        groups: &[
            Group {
                title: || tr!("gesture-table"),
                keys: &[
                    "gestures.three.left",
                    "gestures.three.right",
                    "gestures.three.up",
                    "gestures.three.down",
                    "gestures.three.pinch_in",
                    "gestures.three.pinch_out",
                    "gestures.four.left",
                    "gestures.four.right",
                    "gestures.four.up",
                    "gestures.four.down",
                    "gestures.four.pinch_in",
                    "gestures.four.pinch_out",
                ],
            },
            Group {
                title: || tr!("gesture-touchpad"),
                keys: &["touchpad.gesture_distance"],
            },
            Group {
                title: || tr!("gesture-drag"),
                keys: &["dnd.edge_dwell"],
            },
            Group {
                title: || tr!("gesture-recognition"),
                keys: &[
                    "gesture.move_threshold_mm",
                    "gesture.pinch_mm",
                    "gesture.decision_window_ms",
                ],
            },
            Group {
                title: || tr!("gesture-motion"),
                keys: &[
                    "gesture.spring_omega",
                    "gesture.spring_damping",
                    "gesture.projection_decel_s",
                    "gesture.commit_fraction",
                    "gesture.commit_mm",
                    "gesture.menu_grow",
                    "gesture.switcher_grow",
                    "gesture.window_grow",
                    "gesture.zoom_settle_px",
                    "gesture.zoom_quicken_px",
                    "gesture.zoom_quicken",
                ],
            },
        ],
        build: gestures::page,
    },
    Page {
        id: "edges",
        section: Section::Input,
        title: || tr!("page-edges"),
        icon: "sidebar-show-symbolic",
        words: || tr!("page-edges-words"),
        groups: &[
            Group {
                title: || tr!("gesture-edge-actions"),
                keys: &[
                    "edges.top.left",
                    "edges.top.center",
                    "edges.top.right",
                    "edges.bottom.left",
                    "edges.bottom.center",
                    "edges.bottom.right",
                    "edges.left.top",
                    "edges.left.center",
                    "edges.left.bottom",
                    "edges.right.top",
                    "edges.right.center",
                    "edges.right.bottom",
                ],
            },
            Group {
                title: || tr!("gesture-edge-zones"),
                keys: &[
                    "gesture.edge_mm",
                    "edges.top.left_end",
                    "edges.top.right_start",
                    "edges.bottom.left_end",
                    "edges.bottom.right_start",
                    "edges.left.top_end",
                    "edges.left.bottom_start",
                    "edges.right.top_end",
                    "edges.right.bottom_start",
                ],
            },
            Group {
                title: || tr!("gesture-bottom-edge"),
                keys: &[
                    "gesture.bottom_overview",
                    "gesture.dock_mm",
                    "gesture.home_mm",
                    "gesture.flick_mm_s",
                ],
            },
            Group {
                title: || tr!("gesture-keyboard-edge"),
                keys: &["gesture.keyboard_mm"],
            },
            Group {
                title: || tr!("display-hints"),
                keys: &["hints.handle", "hints.keyboard"],
            },
        ],
        build: edges::page,
    },
    Page {
        id: "grid",
        section: Section::Workspace,
        title: || tr!("page-grid"),
        icon: "view-grid-symbolic",
        words: || tr!("page-grid-words"),
        groups: &[Group {
            title: String::new,
            keys: &["grid.rows", "grid.columns", "grid.send_follows"],
        }],
        build: grid_page::grid,
    },
    Page {
        id: "cell",
        section: Section::Workspace,
        title: || tr!("page-cell"),
        icon: "view-paged-symbolic",
        words: || tr!("page-cell-words"),
        groups: &[
            Group {
                title: || tr!("display-empty"),
                keys: &["empty.follow_physical", "empty.content"],
            },
            Group {
                title: || tr!("cell-start"),
                keys: &["grid.start"],
            },
            Group {
                title: || tr!("grid-page-moves"),
                keys: &[
                    "moves.map",
                    "moves.map_ms",
                    "moves.grid_fade",
                    "moves.edge_glow",
                    "moves.carry",
                    "moves.easing",
                    "moves.duration_ms",
                    "moves.curve",
                    "moves.zoom",
                ],
            },
        ],
        build: knobs::page,
    },
    Page {
        id: "layout",
        section: Section::Workspace,
        title: || tr!("page-layout"),
        icon: "view-dual-symbolic",
        words: || tr!("page-layout-words"),
        groups: &[
            Group {
                title: || tr!("layout-split"),
                keys: &[
                    "tiles.mode",
                    "tiles.main_side",
                    "tiles.main_share",
                    "tiles.main_new",
                ],
            },
            Group {
                title: || tr!("layout-gaps"),
                keys: &["tiles.gap_mm", "tiles.edge_gap_mm"],
            },
        ],
        build: knobs::page,
    },
    Page {
        id: "focus",
        section: Section::Workspace,
        title: || tr!("page-focus"),
        icon: "focus-windows-symbolic",
        words: || tr!("page-focus-words"),
        groups: &[Group {
            title: String::new,
            keys: &[
                "focus.highlight",
                "focus.border",
                "focus.border_color",
                "focus.border_custom",
                "focus.border_width",
                "focus.border_radius",
                "focus.border_side",
                "focus.unfocused",
                "focus.unfocused_color",
                "focus.glow",
                "focus.glow_size",
                "focus.dim",
                "focus.dim_strength",
                "focus.away",
            ],
        }],
        build: knobs::page,
    },
    Page {
        id: "overview",
        section: Section::Workspace,
        title: || tr!("page-overview"),
        icon: "view-restore-symbolic",
        words: || tr!("page-overview-words"),
        groups: &[
            Group {
                title: || tr!("overview-size"),
                keys: &[
                    "overview.fit",
                    "overview.zoom",
                    "overview.whole_fit",
                    "overview.whole_zoom",
                    "overview.gap",
                ],
            },
            Group {
                title: || tr!("overview-following"),
                keys: &["overview.follow", "overview.whole_follow"],
            },
            Group {
                title: || tr!("overview-opening"),
                keys: &["overview.all_displays", "overview.esc"],
            },
            Group {
                title: || tr!("overview-list"),
                keys: &[
                    "overview.list",
                    "overview.labels",
                    "overview.label_size",
                    "overview.labels_at",
                ],
            },
            Group {
                title: || tr!("overview-places"),
                keys: &[
                    "overview.empty_style",
                    "overview.lifted_style",
                    "overview.frost_blur",
                    "overview.frost_dark",
                    "overview.frost_light",
                ],
            },
        ],
        build: knobs::page,
    },
    Page {
        id: "home",
        section: Section::Workspace,
        title: || tr!("page-home"),
        icon: "go-home-symbolic",
        words: || tr!("page-home-words"),
        groups: &[
            Group {
                title: String::new,
                keys: &["home.frequent", "home.search_one_key"],
            },
            Group {
                title: || tr!("apps-categories"),
                keys: &["home.categorize"],
            },
            Group {
                title: || tr!("apps-home-window"),
                keys: &["home.style", "home.window_width", "home.window_height"],
            },
        ],
        build: home_page::page,
    },
    Page {
        id: "pip",
        section: Section::Workspace,
        title: || tr!("pip-title"),
        icon: "view-pin-symbolic",
        words: || tr!("page-pip-words"),
        groups: &[Group {
            title: String::new,
            keys: &["pip.snap", "pip.stash_pause", "pip.margin", "pip.tab_mm"],
        }],
        build: pip::page,
    },
    Page {
        id: "drawer",
        section: Section::Workspace,
        title: || tr!("page-drawer"),
        icon: "sidebar-show-right-symbolic",
        words: || tr!("page-drawer-words"),
        groups: &[Group {
            title: String::new,
            keys: &[
                "drawer.place",
                "drawer.side",
                "drawer.ratio",
                "drawer.min_mm",
                "drawer.gap_mm",
                "drawer.drop_effect",
            ],
        }],
        build: knobs::page,
    },
    Page {
        id: "look",
        section: Section::Shell,
        title: || tr!("page-look"),
        icon: "preferences-desktop-appearance-symbolic",
        words: || tr!("page-look-words"),
        groups: &[
            Group {
                title: || tr!("display-look"),
                keys: &[
                    "appearance.look",
                    "appearance.dark",
                    "appearance.accent",
                    "appearance.accent_color",
                    "appearance.sync_apps",
                ],
            },
            Group {
                title: || tr!("display-fonts"),
                keys: &[
                    "appearance.fonts.sans",
                    "appearance.fonts.serif",
                    "appearance.fonts.mono",
                ],
            },
            Group {
                title: || tr!("display-background"),
                keys: &["background.fit", "home.scrim", "home.label_shadow"],
            },
        ],
        build: display_page::page,
    },
    Page {
        id: "top_bar",
        section: Section::Shell,
        title: || tr!("page-top-bar"),
        icon: "focus-top-bar-symbolic",
        words: || tr!("page-top-bar-words"),
        groups: &[
            Group {
                title: String::new,
                keys: &[
                    "top_bar.window_icons",
                    "top_bar.grid_map",
                    "top_bar.clipboard",
                    "top_bar.ongoing",
                    "top_bar.marks",
                    "top_bar.ssh",
                ],
            },
            Group {
                title: || tr!("top-bar-monitor"),
                keys: &[
                    "top_bar.monitor",
                    "top_bar.monitor_frame",
                    "top_bar.monitor_items",
                ],
            },
        ],
        build: knobs::page,
    },
    Page {
        id: "panel",
        section: Section::Shell,
        title: || tr!("page-panel"),
        icon: "x-office-calendar-symbolic",
        words: || tr!("page-panel-words"),
        groups: &[
            Group {
                title: || tr!("panel-tabs"),
                keys: &[
                    "panel.calendar_tab",
                    "panel.timer_tab",
                    "panel.system_tab",
                    "panel.media_tab",
                    "panel.tray_tab",
                ],
            },
            Group {
                title: || tr!("panel-system"),
                keys: &["panel.system_style", "monitor.sensors"],
            },
        ],
        build: knobs::page,
    },
    Page {
        id: "control_center",
        section: Section::Shell,
        title: || tr!("page-control-center"),
        icon: "input-dialpad-symbolic",
        words: || tr!("page-control-center-words"),
        groups: &[Group {
            title: String::new,
            keys: &[
                "control_center.layout",
                "control_center.show_unavailable",
                "control_center.pages",
                "control_center.page_rows",
            ],
        }],
        build: display_page::page,
    },
    Page {
        id: "dock",
        section: Section::Shell,
        title: || tr!("page-dock"),
        icon: "go-bottom-symbolic",
        words: || tr!("page-dock-words"),
        groups: &[Group {
            title: String::new,
            keys: &["dock.backdrop"],
        }],
        build: pinned::page,
    },
    Page {
        id: "notifications",
        section: Section::Shell,
        title: || tr!("page-notifications"),
        icon: "preferences-system-notifications-symbolic",
        words: || tr!("page-notifications-words"),
        groups: &[
            Group {
                title: String::new,
                keys: &[
                    "notifications.server",
                    "notifications.time_format",
                    "notifications.find_by_pid",
                ],
            },
            Group {
                title: || tr!("panel-attention"),
                keys: &["attention.raise", "attention.swipe"],
            },
        ],
        build: knobs::page,
    },
    Page {
        id: "lock",
        section: Section::Shell,
        title: || tr!("power-lock"),
        icon: "system-lock-screen-symbolic",
        words: || tr!("page-lock-words"),
        groups: &[
            Group {
                title: String::new,
                keys: &["lock.enabled", "lock.after_off", "lock.on_sleep"],
            },
            Group {
                title: || tr!("lock-screen"),
                keys: &[
                    "lock.style",
                    "lock.notification_summary",
                    "lock.titles",
                    "lock.blur",
                    "lock.power_menu",
                    "lock.idle_off",
                    "lock.panel_idle",
                ],
            },
            Group {
                title: || tr!("lock-tries"),
                keys: &["lock.retry", "lock.retry_wait"],
            },
            Group {
                title: || tr!("lock-hold"),
                keys: &["lock.hold", "lock.hold_ends_on_lock"],
            },
            Group {
                title: || tr!("lock-client"),
                keys: &["lock.command"],
            },
        ],
        build: knobs::page,
    },
    Page {
        id: "capture",
        section: Section::Shell,
        title: || tr!("page-capture"),
        icon: "applets-screenshooter-symbolic",
        words: || tr!("page-capture-words"),
        groups: &[
            Group {
                title: || tr!("capture-photo"),
                keys: &["capture.save", "capture.shader"],
            },
            Group {
                title: || tr!("capture-video"),
                keys: &[
                    "capture.video_format",
                    "capture.video_quality",
                    "capture.video_fps",
                    "capture.video_audio",
                ],
            },
            Group {
                title: || tr!("capture-mode"),
                keys: &["capture.shade"],
            },
            Group {
                title: || tr!("capture-picker"),
                keys: &["picker.result", "picker.format"],
            },
        ],
        build: knobs::page,
    },
    Page {
        id: "shell",
        section: Section::Shell,
        title: || tr!("display-shell"),
        icon: "application-x-addon-symbolic",
        words: || tr!("page-shell-words"),
        groups: &[Group {
            title: String::new,
            keys: &["shell.top_bar", "shell.dock", "shell.osk", "shell.edges"],
        }],
        build: knobs::page,
    },
    Page {
        id: "apps",
        section: Section::System,
        title: || tr!("page-apps"),
        icon: "view-app-grid-symbolic",
        words: || tr!("page-apps-words"),
        groups: &[
            Group {
                title: || tr!("apps-launch"),
                keys: &["launch.terminal", "launch.raise"],
            },
            Group {
                title: || tr!("grid-page-login"),
                keys: &["session.restore", "session.reopen_wait"],
            },
        ],
        build: apps::page,
    },
    Page {
        id: "access",
        section: Section::System,
        title: || tr!("page-access"),
        icon: "preferences-desktop-accessibility-symbolic",
        words: || tr!("page-access-words"),
        groups: &[
            Group {
                title: || tr!("access-size"),
                keys: &["appearance.text_scale", "appearance.cursor_size"],
            },
            Group {
                title: || tr!("access-motion"),
                keys: &["appearance.motion"],
            },
            Group {
                title: || tr!("access-filters"),
                keys: &["color.grayscale", "color.invert"],
            },
        ],
        build: knobs::page,
    },
    Page {
        id: "users",
        section: Section::System,
        title: || tr!("page-users"),
        icon: "system-users-symbolic",
        words: || tr!("page-users-words"),
        groups: &[],
        build: users::page,
    },
    Page {
        id: "datetime",
        section: Section::System,
        title: || tr!("page-datetime"),
        icon: "preferences-system-time-symbolic",
        words: || tr!("page-datetime-words"),
        groups: &[],
        build: datetime::page,
    },
    Page {
        id: "language",
        section: Section::System,
        title: || tr!("page-language"),
        icon: "preferences-desktop-locale-symbolic",
        words: || tr!("page-language-words"),
        groups: &[Group {
            title: || tr!("language-subline"),
            keys: &["appearance.language"],
        }],
        build: locale::page,
    },
    Page {
        id: "about",
        section: Section::System,
        title: || tr!("page-about"),
        icon: "help-about-symbolic",
        words: || tr!("page-about-words"),
        groups: &[],
        build: about::page,
    },
];

pub fn find(id: &str) -> Option<usize> {
    PAGES.iter().position(|p| p.id == id)
}

#[cfg(test)]
mod tests {
    use super::*;
    use subline_config::KNOBS;

    #[test]
    fn every_knob_is_on_one_page() {
        for knob in KNOBS {
            let n: usize = PAGES
                .iter()
                .flat_map(|p| p.groups)
                .filter(|g| g.keys.contains(&knob.key))
                .count();
            assert_eq!(n, 1, "{} is shown {n} times", knob.key);
        }
        for key in PAGES.iter().flat_map(|p| p.groups).flat_map(|g| g.keys) {
            assert!(subline_config::Knob::get(key).is_some(), "{key} is no knob");
        }
    }

    #[test]
    fn folded_knobs_end_their_groups() {
        for group in PAGES.iter().flat_map(|p| p.groups) {
            let first = group
                .keys
                .iter()
                .position(|k| FOLDED.contains(k))
                .unwrap_or(group.keys.len());
            assert!(
                group.keys[first..].iter().all(|k| FOLDED.contains(k)),
                "{:?}",
                group.keys
            );
            assert_ne!(
                group.keys.len() - first,
                1,
                "{:?} folds one row",
                group.keys
            );
        }
        for key in FOLDED {
            assert!(subline_config::Knob::get(key).is_some(), "{key} is no knob");
        }
    }

    #[test]
    fn each_section_is_one_run() {
        let mut seen = Vec::new();
        for page in PAGES {
            if seen.last() != Some(&page.section) {
                assert!(
                    !seen.contains(&page.section),
                    "{:?} comes twice",
                    page.section
                );
                seen.push(page.section);
            }
        }
    }

    #[test]
    fn the_ids_the_shell_opens_are_pages() {
        for id in [
            "tour",
            "wifi",
            "bluetooth",
            "sound",
            "shaders",
            "osk",
            "keys",
        ] {
            assert!(find(id).is_some(), "{id}");
        }
    }

    #[test]
    fn ids_are_unique() {
        for (i, page) in PAGES.iter().enumerate() {
            assert_eq!(find(page.id), Some(i));
        }
    }
}
