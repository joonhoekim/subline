//! Settings: every knob with its description, unit, range and default in one table,
//! read from TOML (`~/.config/subline/config.toml`). A value that is missing, of the wrong
//! type or out of range falls back to its default with a warning; nothing in a settings file
//! can stop the shell.

use std::collections::{BTreeMap, BTreeSet};

use subline_i18n::tr;

pub mod commands;
pub mod displays;
pub mod file;
mod i18n;
pub mod lock_style;
pub mod look_file;
pub mod osk_shape;
pub mod osk_skin;
pub mod pip;
pub mod shaders;
pub mod sound_pack;

/// The settings format's version; files from later versions are read for the keys known here.
pub const VERSION: i64 = 1;

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Value {
    Number(f64),
    Bool(bool),
    Choice(&'static str),
    /// sRGB, written `"#rrggbb"`.
    Color([u8; 3]),
    /// Free text, trimmed; kept once for the life of the process (`intern`).
    Text(&'static str),
}

#[derive(Debug, Clone, Copy)]
pub enum Kind {
    Number { min: f64, max: f64 },
    Bool,
    Choice(&'static [&'static str]),
    Color,
    Text,
}

#[derive(Debug)]
pub struct Knob {
    /// `section.name`, as written in the file.
    pub key: &'static str,
    title: fn() -> String,
    pub kind: Kind,
    pub default: Value,
    pub unit: Unit,
    about: fn() -> String,
}

impl Knob {
    /// A few words for a settings screen.
    pub fn title(&self) -> String {
        (self.title)()
    }

    /// What it does, for people and for agents editing the file.
    pub fn about(&self) -> String {
        (self.about)()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Unit {
    Plain,
    Mm,
    Ms,
    PerSecond,
    MmPerSecond,
    /// A fraction of the screen's height.
    ScreenHeight,
    /// A fraction of the screen's shorter side.
    ShorterSide,
    Times,
    Seconds,
    Minutes,
    Count,
    Ordinal,
    Fraction,
    RepeatsPerSecond,
    Kelvin,
    Pixels,
}

impl Unit {
    /// As written after a number; empty for none.
    pub fn text(self) -> String {
        match self {
            Unit::Plain => String::new(),
            Unit::Mm => "mm".to_owned(),
            Unit::Ms => "ms".to_owned(),
            Unit::PerSecond => "1/s".to_owned(),
            Unit::MmPerSecond => "mm/s".to_owned(),
            Unit::ScreenHeight => tr!("unit-screen-height"),
            Unit::ShorterSide => tr!("unit-shorter-side"),
            Unit::Times => tr!("unit-times"),
            Unit::Seconds => tr!("unit-seconds"),
            Unit::Minutes => tr!("unit-minutes"),
            Unit::Count => tr!("unit-count"),
            Unit::Ordinal => tr!("unit-ordinal"),
            Unit::Fraction => tr!("unit-fraction"),
            Unit::RepeatsPerSecond => tr!("unit-repeats-per-second"),
            Unit::Kelvin => "K".to_owned(),
            Unit::Pixels => "px".to_owned(),
        }
    }
}

const fn number(key: &'static str, title: fn() -> String, default: f64, min: f64, max: f64, unit: Unit, about: fn() -> String) -> Knob {
    Knob { key, title, kind: Kind::Number { min, max }, default: Value::Number(default), unit, about }
}

const fn flag(key: &'static str, title: fn() -> String, default: bool, about: fn() -> String) -> Knob {
    Knob { key, title, kind: Kind::Bool, default: Value::Bool(default), unit: Unit::Plain, about }
}

/// A shell action keys and gestures call by name, the name the settings and IPC write.
#[derive(Debug)]
pub struct Action {
    pub name: &'static str,
    label: fn() -> String,
    /// A three- or four-finger gesture can be bound to it.
    pub gesture: bool,
}

const fn action(name: &'static str, label: fn() -> String, gesture: bool) -> Action {
    Action { name, label, gesture }
}

const ACTION_LIST: [Action; 39] = [
    action("focus-column-left", || tr!("action-focus-column-left"), true),
    action("focus-column-right", || tr!("action-focus-column-right"), true),
    action("focus-workspace-up", || tr!("action-focus-workspace-up"), true),
    action("focus-workspace-down", || tr!("action-focus-workspace-down"), true),
    action("focus-default-workspace", || tr!("action-focus-default-workspace"), true),
    action("move-column-left", || tr!("action-move-column-left"), false),
    action("move-column-right", || tr!("action-move-column-right"), false),
    action("move-column-to-workspace-up", || tr!("action-move-column-to-workspace-up"), false),
    action("move-column-to-workspace-down", || tr!("action-move-column-to-workspace-down"), false),
    action("move-window-to-display-left", || tr!("action-move-window-to-display-left"), false),
    action("move-window-to-display-right", || tr!("action-move-window-to-display-right"), false),
    action("move-window-to-display-up", || tr!("action-move-window-to-display-up"), false),
    action("move-window-to-display-down", || tr!("action-move-window-to-display-down"), false),
    action("cycle-column-width", || tr!("action-cycle-column-width"), false),
    action("widen-column", || tr!("action-widen-column"), false),
    action("narrow-column", || tr!("action-narrow-column"), false),
    action("maximize-tile", || tr!("action-maximize-tile"), true),
    action("toggle-fullscreen", || tr!("action-toggle-fullscreen"), true),
    action("close-window", || tr!("action-close-window"), false),
    action("toggle-dock", || tr!("action-toggle-dock"), false),
    action("home", || tr!("action-home"), true),
    action("overview", || tr!("action-overview"), true),
    action("overview-whole", || tr!("action-overview-whole"), false),
    action("control-center", || tr!("action-control-center"), true),
    action("notifications", || tr!("action-notifications"), true),
    action("toggle-keyboard", || tr!("action-toggle-keyboard"), true),
    action("screenshot", || tr!("action-screenshot"), false),
    action("screenshot-window", || tr!("action-screenshot-window"), false),
    action("pick-color", || tr!("action-pick-color"), false),
    action("tutorial", || tr!("action-tutorial"), false),
    action("terminal", || tr!("action-terminal"), false),
    action("restart", || tr!("action-restart"), false),
    action("cycle-windows", || tr!("action-cycle-windows"), false),
    action("cycle-windows-back", || tr!("action-cycle-windows-back"), false),
    action("lock", || tr!("action-lock"), false),
    action("suspend", || tr!("action-suspend"), false),
    action("power-menu", || tr!("action-power-menu"), false),
    action("clipboard", || tr!("action-clipboard"), false),
    action("toggle-shaders", || tr!("action-toggle-shaders"), false),
];

/// Every action, in the order a settings screen lists them.
pub static ACTIONS: &[Action] = &ACTION_LIST;

impl Action {
    pub fn get(name: &str) -> Option<&'static Action> {
        ACTIONS.iter().find(|a| a.name == name)
    }

    /// A few words for a settings screen.
    pub fn label(&self) -> String {
        (self.label)()
    }
}

const GESTURE_COUNT: usize = {
    let (mut i, mut n) = (0, 1);
    while i < ACTION_LIST.len() {
        if ACTION_LIST[i].gesture {
            n += 1;
        }
        i += 1;
    }
    n
};

const GESTURE_LIST: [&str; GESTURE_COUNT] = {
    let mut list = ["none"; GESTURE_COUNT];
    let (mut i, mut n) = (0, 1);
    while i < ACTION_LIST.len() {
        if ACTION_LIST[i].gesture {
            list[n] = ACTION_LIST[i].name;
            n += 1;
        }
        i += 1;
    }
    list
};

/// What a three- or four-finger gesture can be bound to: "none", then the actions that take a
/// gesture.
pub static GESTURE_ACTIONS: &[&str] = &GESTURE_LIST;

/// What a pen button does where the pen is the pointer: that mouse button, or nothing.
pub static PEN_BUTTONS: &[&str] = &["right", "middle", "none"];

const fn gesture(key: &'static str, title: fn() -> String, default: &'static str, about: fn() -> String) -> Knob {
    Knob { key, title, kind: Kind::Choice(GESTURE_ACTIONS), default: Value::Choice(default), unit: Unit::Plain, about }
}

const fn text(key: &'static str, title: fn() -> String, default: &'static str, about: fn() -> String) -> Knob {
    Knob { key, title, kind: Kind::Text, default: Value::Text(default), unit: Unit::Plain, about }
}

/// The one copy of `text` for the life of the process: settings values are `Copy`, and a file
/// holds few texts that change seldom.
pub fn intern(text: &str) -> &'static str {
    static TEXTS: std::sync::Mutex<BTreeSet<&'static str>> = std::sync::Mutex::new(BTreeSet::new());
    let mut texts = TEXTS.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(t) = texts.get(text) {
        return t;
    }
    let t: &'static str = Box::leak(text.to_owned().into_boxed_str());
    texts.insert(t);
    t
}

const fn color(key: &'static str, title: fn() -> String, default: [u8; 3], about: fn() -> String) -> Knob {
    Knob { key, title, kind: Kind::Color, default: Value::Color(default), unit: Unit::Plain, about }
}

/// Knobs each look keeps a value of its own of, as `[look.<name>] <tune>`: the knob reads the
/// value of the look `appearance.look` names, and the knob's own key (`[panel] system_style`)
/// is the value of every look without one.
pub const PER_LOOK: [(&str, &str); 3] = [("panel.system_style", "system"), ("lock.style", "lock"), ("keyboard.skin", "keyboard")];

/// A value turned in a look.
#[derive(Debug, Clone, PartialEq)]
pub enum Turned {
    Number(f64),
    Word(String),
}

/// The named accent colours, libadwaita's, in its order; `appearance.accent` picks one or `custom`.
pub static ACCENTS: &[(&str, [u8; 3])] = &[
    ("blue", [0x35, 0x84, 0xe4]),
    ("teal", [0x21, 0x90, 0xa4]),
    ("green", [0x3a, 0x94, 0x4a]),
    ("yellow", [0xc8, 0x88, 0x00]),
    ("orange", [0xed, 0x5b, 0x00]),
    ("red", [0xe6, 0x2d, 0x42]),
    ("pink", [0xd5, 0x61, 0x99]),
    ("purple", [0x91, 0x41, 0xac]),
    ("slate", [0x6f, 0x83, 0x96]),
];

/// Every knob subline reads.
/// What a class of keys sounds like: as the pack says, silent, or as another class.
const CLASS_SOUNDS: [&str; 9] = ["pack", "none", "letter", "space", "enter", "backspace", "modifier", "layer", "other"];

pub static KNOBS: &[Knob] = &[
    number("gesture.edge_mm", || tr!("setting-gesture-edge-mm"), 3.5, 2.0, 8.0, Unit::Mm, || tr!("setting-gesture-edge-mm-about")),
    number("gesture.decision_window_ms", || tr!("setting-gesture-decision-window-ms"), 60.0, 20.0, 200.0, Unit::Ms, || tr!("setting-gesture-decision-window-ms-about")),
    number("gesture.move_threshold_mm", || tr!("setting-gesture-move-threshold-mm"), 3.0, 1.0, 10.0, Unit::Mm, || tr!("setting-gesture-move-threshold-mm-about")),
    number("gesture.pinch_mm", || tr!("setting-gesture-pinch-mm"), 3.0, 1.0, 10.0, Unit::Mm, || tr!("setting-gesture-pinch-mm-about")),
    number("gesture.spring_omega", || tr!("setting-gesture-spring-omega"), 20.0, 8.0, 40.0, Unit::PerSecond, || tr!("setting-gesture-spring-omega-about")),
    number("gesture.spring_damping", || tr!("setting-gesture-spring-damping"), 1.0, 0.5, 1.0, Unit::Plain, || tr!("setting-gesture-spring-damping-about")),
    number("gesture.zoom_settle_px", || tr!("setting-gesture-zoom-settle-px"), 1.5, 0.25, 8.0, Unit::Pixels, || tr!("setting-gesture-zoom-settle-px-about")),
    number("gesture.zoom_quicken_px", || tr!("setting-gesture-zoom-quicken-px"), 24.0, 0.0, 200.0, Unit::Pixels, || tr!("setting-gesture-zoom-quicken-px-about")),
    number("gesture.zoom_quicken", || tr!("setting-gesture-zoom-quicken"), 3.0, 1.0, 8.0, Unit::Times, || tr!("setting-gesture-zoom-quicken-about")),
    number("gesture.projection_decel_s", || tr!("setting-gesture-projection-decel-s"), 0.4, 0.1, 1.0, Unit::Seconds, || tr!("setting-gesture-projection-decel-s-about")),
    number("gesture.commit_fraction", || tr!("setting-gesture-commit-fraction"), 0.5, 0.2, 0.8, Unit::Fraction, || tr!("setting-gesture-commit-fraction-about")),
    number("gesture.menu_grow", || tr!("setting-gesture-menu-grow"), 0.85, 0.5, 1.0, Unit::Fraction, || tr!("setting-gesture-menu-grow-about")),
    number("gesture.switcher_grow", || tr!("setting-gesture-switcher-grow"), 0.94, 0.5, 1.0, Unit::Fraction, || tr!("setting-gesture-switcher-grow-about")),
    number("gesture.window_grow", || tr!("setting-gesture-window-grow"), 0.94, 0.5, 1.0, Unit::Fraction, || tr!("setting-gesture-window-grow-about")),
    number("gesture.dock_mm", || tr!("setting-gesture-dock-mm"), 25.0, 10.0, 60.0, Unit::Mm, || tr!("setting-gesture-dock-mm-about")),
    number("gesture.home_mm", || tr!("setting-gesture-home-mm"), 50.0, 20.0, 100.0, Unit::Mm, || tr!("setting-gesture-home-mm-about")),
    number("gesture.flick_mm_s", || tr!("setting-gesture-flick-mm-s"), 300.0, 100.0, 1000.0, Unit::MmPerSecond, || tr!("setting-gesture-flick-mm-s-about")),
    number("gesture.keyboard_edge_from", || tr!("setting-gesture-keyboard-edge-from"), 0.6, 0.2, 0.9, Unit::ScreenHeight, || tr!("setting-gesture-keyboard-edge-from-about")),
    number("gesture.keyboard_mm", || tr!("setting-gesture-keyboard-mm"), 10.0, 4.0, 30.0, Unit::Mm, || tr!("setting-gesture-keyboard-mm-about")),
    gesture("gestures.three.left", || tr!("setting-gestures-three-left"), "focus-column-right", || tr!("setting-gestures-three-left-about")),
    gesture("gestures.three.right", || tr!("setting-gestures-three-right"), "focus-column-left", || tr!("setting-gestures-three-right-about")),
    gesture("gestures.three.up", || tr!("setting-gestures-three-up"), "focus-workspace-down", || tr!("setting-gestures-three-up-about")),
    gesture("gestures.three.down", || tr!("setting-gestures-three-down"), "focus-workspace-up", || tr!("setting-gestures-three-down-about")),
    gesture("gestures.three.pinch_in", || tr!("setting-gestures-three-pinch-in"), "none", || tr!("setting-gestures-three-pinch-in-about")),
    gesture("gestures.three.pinch_out", || tr!("setting-gestures-three-pinch-out"), "none", || tr!("setting-gestures-three-pinch-out-about")),
    gesture("gestures.four.left", || tr!("setting-gestures-four-left"), "focus-column-right", || tr!("setting-gestures-four-left-about")),
    gesture("gestures.four.right", || tr!("setting-gestures-four-right"), "focus-column-left", || tr!("setting-gestures-four-right-about")),
    gesture("gestures.four.up", || tr!("setting-gestures-four-up"), "overview", || tr!("setting-gestures-four-up-about")),
    gesture("gestures.four.down", || tr!("setting-gestures-four-down"), "focus-workspace-up", || tr!("setting-gestures-four-down-about")),
    gesture("gestures.four.pinch_in", || tr!("setting-gestures-four-pinch-in"), "overview", || tr!("setting-gestures-four-pinch-in-about")),
    gesture("gestures.four.pinch_out", || tr!("setting-gestures-four-pinch-out"), "none", || tr!("setting-gestures-four-pinch-out-about")),
    flag("haptics.enabled", || tr!("setting-haptics-enabled"), true, || tr!("setting-haptics-enabled-about")),
    flag("haptics.keys", || tr!("setting-haptics-keys"), true, || tr!("setting-haptics-keys-about")),
    flag("keyboard.sound", || tr!("setting-keyboard-sound"), false, || tr!("setting-keyboard-sound-about")),
    number("keyboard.sound_volume", || tr!("setting-keyboard-sound-volume"), 0.6, 0.0, 1.0, Unit::Fraction, || tr!("setting-keyboard-sound-volume-about")),
    text("keyboard.sound_pack", || tr!("setting-keyboard-sound-pack"), "soft", || tr!("setting-keyboard-sound-pack-about")),
    Knob {
        key: "keyboard.sound_letter",
        title: || tr!("setting-keyboard-sound-letter"),
        kind: Kind::Choice(&CLASS_SOUNDS),
        default: Value::Choice("pack"),
        unit: Unit::Plain,
        about: || tr!("setting-keyboard-sound-class-about"),
    },
    number("keyboard.sound_letter_volume", || tr!("setting-keyboard-sound-letter-volume"), 1.0, 0.0, 1.0, Unit::Fraction, || tr!("setting-keyboard-sound-class-volume-about")),
    Knob {
        key: "keyboard.sound_space",
        title: || tr!("setting-keyboard-sound-space"),
        kind: Kind::Choice(&CLASS_SOUNDS),
        default: Value::Choice("pack"),
        unit: Unit::Plain,
        about: || tr!("setting-keyboard-sound-class-about"),
    },
    number("keyboard.sound_space_volume", || tr!("setting-keyboard-sound-space-volume"), 1.0, 0.0, 1.0, Unit::Fraction, || tr!("setting-keyboard-sound-class-volume-about")),
    Knob {
        key: "keyboard.sound_enter",
        title: || tr!("setting-keyboard-sound-enter"),
        kind: Kind::Choice(&CLASS_SOUNDS),
        default: Value::Choice("pack"),
        unit: Unit::Plain,
        about: || tr!("setting-keyboard-sound-class-about"),
    },
    number("keyboard.sound_enter_volume", || tr!("setting-keyboard-sound-enter-volume"), 1.0, 0.0, 1.0, Unit::Fraction, || tr!("setting-keyboard-sound-class-volume-about")),
    Knob {
        key: "keyboard.sound_backspace",
        title: || tr!("setting-keyboard-sound-backspace"),
        kind: Kind::Choice(&CLASS_SOUNDS),
        default: Value::Choice("pack"),
        unit: Unit::Plain,
        about: || tr!("setting-keyboard-sound-class-about"),
    },
    number("keyboard.sound_backspace_volume", || tr!("setting-keyboard-sound-backspace-volume"), 1.0, 0.0, 1.0, Unit::Fraction, || tr!("setting-keyboard-sound-class-volume-about")),
    Knob {
        key: "keyboard.sound_modifier",
        title: || tr!("setting-keyboard-sound-modifier"),
        kind: Kind::Choice(&CLASS_SOUNDS),
        default: Value::Choice("pack"),
        unit: Unit::Plain,
        about: || tr!("setting-keyboard-sound-class-about"),
    },
    number("keyboard.sound_modifier_volume", || tr!("setting-keyboard-sound-modifier-volume"), 1.0, 0.0, 1.0, Unit::Fraction, || tr!("setting-keyboard-sound-class-volume-about")),
    Knob {
        key: "keyboard.sound_layer",
        title: || tr!("setting-keyboard-sound-layer"),
        kind: Kind::Choice(&CLASS_SOUNDS),
        default: Value::Choice("pack"),
        unit: Unit::Plain,
        about: || tr!("setting-keyboard-sound-class-about"),
    },
    number("keyboard.sound_layer_volume", || tr!("setting-keyboard-sound-layer-volume"), 1.0, 0.0, 1.0, Unit::Fraction, || tr!("setting-keyboard-sound-class-volume-about")),
    Knob {
        key: "keyboard.sound_other",
        title: || tr!("setting-keyboard-sound-other"),
        kind: Kind::Choice(&CLASS_SOUNDS),
        default: Value::Choice("pack"),
        unit: Unit::Plain,
        about: || tr!("setting-keyboard-sound-class-about"),
    },
    number("keyboard.sound_other_volume", || tr!("setting-keyboard-sound-other-volume"), 1.0, 0.0, 1.0, Unit::Fraction, || tr!("setting-keyboard-sound-class-volume-about")),
    number("haptics.key_strength", || tr!("setting-haptics-key-strength"), 0.56, 0.0, 1.0, Unit::Fraction, || tr!("setting-haptics-key-strength-about")),
    flag("sound.volume_feedback", || tr!("setting-sound-volume-feedback"), true, || tr!("setting-sound-volume-feedback-about")),
    Knob {
        key: "display.rotation_animation",
        title: || tr!("setting-display-rotation-animation"),
        kind: Kind::Choice(&["none", "turn"]),
        default: Value::Choice("none"),
        unit: Unit::Plain,
        about: || tr!("setting-display-rotation-animation-about"),
    },
    flag("shaders.on", || tr!("setting-shaders-on"), true, || tr!("setting-shaders-on-about")),
    flag("display.shader_lock", || tr!("setting-display-shader-lock"), false, || tr!("setting-display-shader-lock-about")),
    flag("display.sharp_scaling", || tr!("setting-display-sharp-scaling"), true, || tr!("setting-display-sharp-scaling-about")),
    number("display.scale", || tr!("setting-display-scale"), 2.0, 0.5, 3.0, Unit::Times, || tr!("setting-display-scale-about")),
    Knob {
        key: "mouse.accel_profile",
        title: || tr!("setting-mouse-accel-profile"),
        kind: Kind::Choice(&["adaptive", "flat"]),
        default: Value::Choice("adaptive"),
        unit: Unit::Plain,
        about: || tr!("setting-mouse-accel-profile-about"),
    },
    number("mouse.speed", || tr!("setting-mouse-speed"), 0.0, -1.0, 1.0, Unit::Plain, || tr!("setting-mouse-speed-about")),
    flag("mouse.natural_scroll", || tr!("setting-mouse-natural-scroll"), false, || tr!("setting-mouse-natural-scroll-about")),
    flag("mouse.left_handed", || tr!("setting-mouse-left-handed"), false, || tr!("setting-mouse-left-handed-about")),
    number("mouse.scroll_factor", || tr!("setting-mouse-scroll-factor"), 1.0, 0.1, 5.0, Unit::Times, || tr!("setting-mouse-scroll-factor-about")),
    Knob {
        key: "touchpad.accel_profile",
        title: || tr!("setting-touchpad-accel-profile"),
        kind: Kind::Choice(&["adaptive", "flat"]),
        default: Value::Choice("adaptive"),
        unit: Unit::Plain,
        about: || tr!("setting-touchpad-accel-profile-about"),
    },
    number("touchpad.speed", || tr!("setting-touchpad-speed"), 0.0, -1.0, 1.0, Unit::Plain, || tr!("setting-touchpad-speed-about")),
    flag("touchpad.natural_scroll", || tr!("setting-touchpad-natural-scroll"), false, || tr!("setting-touchpad-natural-scroll-about")),
    flag("touchpad.left_handed", || tr!("setting-touchpad-left-handed"), false, || tr!("setting-touchpad-left-handed-about")),
    number("touchpad.scroll_factor", || tr!("setting-touchpad-scroll-factor"), 1.0, 0.1, 5.0, Unit::Times, || tr!("setting-touchpad-scroll-factor-about")),
    flag("touchpad.tap", || tr!("setting-touchpad-tap"), true, || tr!("setting-touchpad-tap-about")),
    number("touchpad.gesture_distance", || tr!("setting-touchpad-gesture-distance"), 400.0, 100.0, 2000.0, Unit::Plain, || tr!("setting-touchpad-gesture-distance-about")),
    flag("touchpad.tap_drag", || tr!("setting-touchpad-tap-drag"), true, || tr!("setting-touchpad-tap-drag-about")),
    Knob {
        key: "touchpad.click_method",
        title: || tr!("setting-touchpad-click-method"),
        kind: Kind::Choice(&["default", "button_areas", "clickfinger"]),
        default: Value::Choice("default"),
        unit: Unit::Plain,
        about: || tr!("setting-touchpad-click-method-about"),
    },
    flag("touchpad.disable_while_typing", || tr!("setting-touchpad-disable-while-typing"), true, || tr!("setting-touchpad-disable-while-typing-about")),
    Knob {
        key: "touchpad.scroll_method",
        title: || tr!("setting-touchpad-scroll-method"),
        kind: Kind::Choice(&["two_finger", "edge"]),
        default: Value::Choice("two_finger"),
        unit: Unit::Plain,
        about: || tr!("setting-touchpad-scroll-method-about"),
    },
    number("pen.pressure", || tr!("setting-pen-pressure"), 0.0, -1.0, 1.0, Unit::Plain, || tr!("setting-pen-pressure-about")),
    Knob {
        key: "pen.button",
        title: || tr!("setting-pen-button"),
        kind: Kind::Choice(PEN_BUTTONS),
        default: Value::Choice("right"),
        unit: Unit::Plain,
        about: || tr!("setting-pen-button-about"),
    },
    Knob {
        key: "pen.button2",
        title: || tr!("setting-pen-button2"),
        kind: Kind::Choice(PEN_BUTTONS),
        default: Value::Choice("middle"),
        unit: Unit::Plain,
        about: || tr!("setting-pen-button-about"),
    },
    flag("pen.hide_cursor", || tr!("setting-pen-hide-cursor"), true, || tr!("setting-pen-hide-cursor-about")),
    number("display.idle_off_min", || tr!("setting-display-idle-off-min"), 5.0, 0.0, 60.0, Unit::Minutes, || tr!("setting-display-idle-off-min-about")),
    number("display.dim_after", || tr!("setting-display-dim-after"), 30.0, 0.0, 120.0, Unit::Seconds, || tr!("setting-display-dim-after-about")),
    flag("display.auto_brightness", || tr!("setting-display-auto-brightness"), false, || tr!("setting-display-auto-brightness-about")),
    flag("night.enabled", || tr!("setting-night-enabled"), false, || tr!("setting-night-enabled-about")),
    Knob {
        key: "night.schedule",
        title: || tr!("setting-night-schedule"),
        kind: Kind::Choice(&["always", "times"]),
        default: Value::Choice("always"),
        unit: Unit::Plain,
        about: || tr!("setting-night-schedule-about"),
    },
    text("night.from", || tr!("setting-night-from"), "20:00", || tr!("setting-night-from-about")),
    text("night.to", || tr!("setting-night-to"), "07:00", || tr!("setting-night-to-about")),
    number("night.temperature", || tr!("setting-night-temperature"), 3500.0, 1500.0, 6500.0, Unit::Kelvin, || tr!("setting-night-temperature-about")),
    number("color.fade", || tr!("setting-color-fade"), 3.0, 0.0, 60.0, Unit::Seconds, || tr!("setting-color-fade-about")),
    flag("color.grayscale", || tr!("setting-color-grayscale"), false, || tr!("setting-color-grayscale-about")),
    flag("color.invert", || tr!("setting-color-invert"), false, || tr!("setting-color-invert-about")),
    flag("lock.enabled", || tr!("setting-lock-enabled"), true, || tr!("setting-lock-enabled-about")),
    number("lock.after_off", || tr!("setting-lock-after-off"), 5.0, 0.0, 120.0, Unit::Seconds, || tr!("setting-lock-after-off-about")),
    flag("lock.on_sleep", || tr!("setting-lock-on-sleep"), true, || tr!("setting-lock-on-sleep-about")),
    text("lock.style", || tr!("setting-lock-style"), "e", || tr!("setting-lock-style-about")),
    flag("lock.notification_summary", || tr!("setting-lock-notification-summary"), false, || tr!("setting-lock-notification-summary-about")),
    text("lock.command", || tr!("setting-lock-command"), "", || tr!("setting-lock-command-about")),
    number("lock.idle_off", || tr!("setting-lock-idle-off"), 30.0, 0.0, 120.0, Unit::Seconds, || tr!("setting-lock-idle-off-about")),
    number("lock.panel_idle", || tr!("setting-lock-panel-idle"), 0.0, 0.0, 300.0, Unit::Seconds, || tr!("setting-lock-panel-idle-about")),
    number("lock.retry", || tr!("setting-lock-retry"), 5.0, 0.0, 20.0, Unit::Count, || tr!("setting-lock-retry-about")),
    number("lock.retry_wait", || tr!("setting-lock-retry-wait"), 30.0, 0.0, 300.0, Unit::Seconds, || tr!("setting-lock-retry-wait-about")),
    number("power.suspend_idle_min_battery", || tr!("setting-power-suspend-idle-min-battery"), 15.0, 0.0, 240.0, Unit::Minutes, || tr!("setting-power-suspend-idle-min-battery-about")),
    number("power.suspend_idle_min_ac", || tr!("setting-power-suspend-idle-min-ac"), 0.0, 0.0, 240.0, Unit::Minutes, || tr!("setting-power-suspend-idle-min-ac-about")),
    number("power.saver_auto", || tr!("setting-power-saver-auto"), 0.2, 0.0, 0.5, Unit::Fraction, || tr!("setting-power-saver-auto-about")),
    flag("power.saver_monitor", || tr!("setting-power-saver-monitor"), true, || tr!("setting-power-saver-monitor-about")),
    flag("power.saver_motion", || tr!("setting-power-saver-motion"), true, || tr!("setting-power-saver-motion-about")),
    flag("power.saver_haptics", || tr!("setting-power-saver-haptics"), true, || tr!("setting-power-saver-haptics-about")),
    Knob {
        key: "power.lid",
        title: || tr!("setting-power-lid"),
        kind: Kind::Choice(&["suspend", "off", "nothing"]),
        default: Value::Choice("suspend"),
        unit: Unit::Plain,
        about: || tr!("setting-power-lid-about"),
    },
    Knob {
        key: "power.key",
        title: || tr!("setting-power-key"),
        kind: Kind::Choice(&["off-lock", "off", "suspend"]),
        default: Value::Choice("off-lock"),
        unit: Unit::Plain,
        about: || tr!("setting-power-key-about"),
    },
    Knob {
        key: "power.key_logind",
        title: || tr!("setting-power-key-logind"),
        kind: Kind::Choice(&["auto", "take", "leave"]),
        default: Value::Choice("auto"),
        unit: Unit::Plain,
        about: || tr!("setting-power-key-logind-about"),
    },
    Knob {
        key: "workspaces.mode",
        title: || tr!("setting-workspaces-mode"),
        kind: Kind::Choice(&["grid", "fixed", "dynamic"]),
        default: Value::Choice("grid"),
        unit: Unit::Plain,
        about: || tr!("setting-workspaces-mode-about"),
    },
    number("workspaces.count", || tr!("setting-workspaces-count"), 3.0, 1.0, 9.0, Unit::Count, || tr!("setting-workspaces-count-about")),
    number("workspaces.columns", || tr!("setting-workspaces-columns"), 3.0, 1.0, 9.0, Unit::Count, || tr!("setting-workspaces-columns-about")),
    number("workspaces.default", || tr!("setting-workspaces-default"), 2.0, 1.0, 9.0, Unit::Ordinal, || tr!("setting-workspaces-default-about")),
    Knob {
        key: "workspaces.start",
        title: || tr!("setting-workspaces-start"),
        kind: Kind::Choice(&["default", "last"]),
        default: Value::Choice("default"),
        unit: Unit::Plain,
        about: || tr!("setting-workspaces-start-about"),
    },
    flag("overview.fit", || tr!("setting-overview-fit"), false, || tr!("setting-overview-fit-about")),
    number("overview.zoom", || tr!("setting-overview-zoom"), 0.5, 0.2, 0.99, Unit::Times, || tr!("setting-overview-zoom-about")),
    flag("overview.whole_fit", || tr!("setting-overview-whole-fit"), true, || tr!("setting-overview-whole-fit-about")),
    number("overview.whole_zoom", || tr!("setting-overview-whole-zoom"), 0.25, 0.1, 0.9, Unit::Times, || tr!("setting-overview-whole-zoom-about")),
    Knob {
        key: "overview.follow",
        title: || tr!("setting-overview-follow"),
        kind: Kind::Choice(&["center", "reveal"]),
        default: Value::Choice("center"),
        unit: Unit::Plain,
        about: || tr!("setting-overview-follow-about"),
    },
    flag("overview.whole_follow", || tr!("setting-overview-whole-follow"), true, || tr!("setting-overview-whole-follow-about")),
    number("overview.gap", || tr!("setting-overview-gap"), 0.02, 0.0, 0.1, Unit::ShorterSide, || tr!("setting-overview-gap-about")),
    flag("overview.esc", || tr!("setting-overview-esc"), true, || tr!("setting-overview-esc-about")),
    flag("overview.list", || tr!("setting-overview-list"), false, || tr!("setting-overview-list-about")),
    flag("overview.labels", || tr!("setting-overview-labels"), true, || tr!("setting-overview-labels-about")),
    number("overview.label_size", || tr!("setting-overview-label-size"), 1.0, 0.75, 1.5, Unit::Times, || tr!("setting-overview-label-size-about")),
    Knob {
        key: "overview.empty_style",
        title: || tr!("setting-overview-empty-style"),
        kind: Kind::Choice(&["hole", "translucent", "frosted", "cover", "pattern"]),
        default: Value::Choice("translucent"),
        unit: Unit::Plain,
        about: || tr!("setting-overview-empty-style-about"),
    },
    Knob {
        key: "overview.lifted_style",
        title: || tr!("setting-overview-lifted-style"),
        kind: Kind::Choice(&["follow", "hole", "translucent", "frosted"]),
        default: Value::Choice("follow"),
        unit: Unit::Plain,
        about: || tr!("setting-overview-lifted-style-about"),
    },
    number("overview.frost_blur", || tr!("setting-overview-frost-blur"), 3.0, 1.0, 10.0, Unit::Plain, || tr!("setting-overview-frost-blur-about")),
    number("overview.frost_dark", || tr!("setting-overview-frost-dark"), 0.12, 0.0, 0.8, Unit::Fraction, || tr!("setting-overview-frost-dark-about")),
    number("overview.frost_light", || tr!("setting-overview-frost-light"), 0.16, 0.0, 0.5, Unit::Fraction, || tr!("setting-overview-frost-light-about")),
    Knob {
        key: "overview.labels_at",
        title: || tr!("setting-overview-labels-at"),
        kind: Kind::Choice(&["top", "bottom"]),
        default: Value::Choice("top"),
        unit: Unit::Plain,
        about: || tr!("setting-overview-labels-at-about"),
    },
    flag("moves.map", || tr!("setting-moves-map"), true, || tr!("setting-moves-map-about")),
    number("moves.map_ms", || tr!("setting-moves-map-ms"), 300.0, 200.0, 3000.0, Unit::Ms, || tr!("setting-moves-map-ms-about")),
    flag("moves.grid_fade", || tr!("setting-moves-grid-fade"), true, || tr!("setting-moves-grid-fade-about")),
    flag("moves.carry", || tr!("setting-moves-carry"), true, || tr!("setting-moves-carry-about")),
    Knob {
        key: "moves.easing",
        title: || tr!("setting-moves-easing"),
        kind: Kind::Choice(&["spring", "glide", "smooth", "snappy", "overshoot", "expo_out", "quint_out", "back_out", "elastic_out", "bounce_out", "custom"]),
        default: Value::Choice("spring"),
        unit: Unit::Plain,
        about: || tr!("setting-moves-easing-about"),
    },
    number("moves.duration_ms", || tr!("setting-moves-duration-ms"), 240.0, 80.0, 10000.0, Unit::Ms, || tr!("setting-moves-duration-ms-about")),
    text("moves.curve", || tr!("setting-moves-curve"), "0.3, 0, 0.2, 1", || tr!("setting-moves-curve-about")),
    number("moves.zoom", || tr!("setting-moves-zoom"), 0.1, 0.0, 0.5, Unit::Fraction, || tr!("setting-moves-zoom-about")),
    Knob {
        key: "background.fit",
        title: || tr!("setting-background-fit"),
        kind: Kind::Choice(&["fill", "fit", "center"]),
        default: Value::Choice("fill"),
        unit: Unit::Plain,
        about: || tr!("setting-background-fit-about"),
    },
    Knob {
        key: "empty.content",
        title: || tr!("setting-empty-content"),
        kind: Kind::Choice(&["home", "none", "cover"]),
        default: Value::Choice("cover"),
        unit: Unit::Plain,
        about: || tr!("setting-empty-content-about"),
    },
    flag("empty.follow_physical", || tr!("setting-empty-follow-physical"), true, || tr!("setting-empty-follow-physical-about")),
    flag("session.restore", || tr!("setting-session-restore"), true, || tr!("setting-session-restore-about")),
    number("session.reopen_wait", || tr!("setting-session-reopen-wait"), 3.0, 0.0, 30.0, Unit::Seconds, || tr!("setting-session-reopen-wait-about")),
    flag("launch.raise", || tr!("setting-launch-raise"), true, || tr!("setting-launch-raise-about")),
    text("launch.terminal", || tr!("setting-launch-terminal"), "", || tr!("setting-launch-terminal-about")),
    flag("home.frequent", || tr!("setting-home-frequent"), true, || tr!("setting-home-frequent-about")),
    number("home.label_shadow", || tr!("setting-home-label-shadow"), 0.7, 0.0, 1.0, Unit::Fraction, || tr!("setting-home-label-shadow-about")),
    number("home.scrim", || tr!("setting-home-scrim"), 0.2, 0.0, 0.8, Unit::Fraction, || tr!("setting-home-scrim-about")),
    flag("hints.handle", || tr!("setting-hints-handle"), true, || tr!("setting-hints-handle-about")),
    flag("hints.keyboard", || tr!("setting-hints-keyboard"), true, || tr!("setting-hints-keyboard-about")),
    flag("shell.strip", || tr!("setting-shell-strip"), true, || tr!("setting-shell-strip-about")),
    flag("shell.dock", || tr!("setting-shell-dock"), true, || tr!("setting-shell-dock-about")),
    flag("shell.osk", || tr!("setting-shell-osk"), true, || tr!("setting-shell-osk-about")),
    flag("shell.edges", || tr!("setting-shell-edges"), true, || tr!("setting-shell-edges-about")),
    flag("tutorial.offer", || tr!("setting-tutorial-offer"), true, || tr!("setting-tutorial-offer-about")),
    flag("dnd.edge_dwell", || tr!("setting-dnd-edge-dwell"), false, || tr!("setting-dnd-edge-dwell-about")),
    flag("notifications.server", || tr!("setting-notifications-server"), true, || tr!("setting-notifications-server-about")),
    Knob {
        key: "notifications.time_format",
        title: || tr!("setting-notifications-time-format"),
        kind: Kind::Choice(&["absolute", "relative"]),
        default: Value::Choice("absolute"),
        unit: Unit::Plain,
        about: || tr!("setting-notifications-time-format-about"),
    },
    flag("strip.ribbon_icons", || tr!("setting-strip-ribbon-icons"), true, || tr!("setting-strip-ribbon-icons-about")),
    flag("strip.clipboard", || tr!("setting-strip-clipboard"), true, || tr!("setting-strip-clipboard-about")),
    flag("strip.monitor", || tr!("setting-strip-monitor"), true, || tr!("setting-strip-monitor-about")),
    text("strip.monitor_items", || tr!("setting-strip-monitor-items"), "cpu ram disk net gpu", || tr!("setting-strip-monitor-items-about")),
    Knob {
        key: "strip.grid_map",
        title: || tr!("setting-strip-grid-map"),
        kind: Kind::Choice(&["all", "current"]),
        default: Value::Choice("all"),
        unit: Unit::Plain,
        about: || tr!("setting-strip-grid-map-about"),
    },
    flag("attention.raise", || tr!("setting-attention-raise"), false, || tr!("setting-attention-raise-about")),
    flag("attention.swipe", || tr!("setting-attention-swipe"), false, || tr!("setting-attention-swipe-about")),
    flag("notifications.find_by_pid", || tr!("setting-notifications-find-by-pid"), false, || tr!("setting-notifications-find-by-pid-about")),
    flag("panel.calendar_tab", || tr!("setting-panel-calendar-tab"), true, || tr!("setting-panel-calendar-tab-about")),
    flag("panel.system_tab", || tr!("setting-panel-system-tab"), true, || tr!("setting-panel-system-tab-about")),
    flag("panel.media_tab", || tr!("setting-panel-media-tab"), true, || tr!("setting-panel-media-tab-about")),
    flag("panel.tray_tab", || tr!("setting-panel-tray-tab"), true, || tr!("setting-panel-tray-tab-about")),
    Knob {
        key: "control_center.layout",
        title: || tr!("setting-control-center-layout"),
        kind: Kind::Choice(&["tiles", "icons"]),
        default: Value::Choice("icons"),
        unit: Unit::Plain,
        about: || tr!("setting-control-center-layout-about"),
    },
    Knob {
        key: "panel.system_style",
        title: || tr!("setting-panel-system-style"),
        kind: Kind::Choice(&["follow", "list", "cards", "graphs", "dots"]),
        default: Value::Choice("follow"),
        unit: Unit::Plain,
        about: || tr!("setting-panel-system-style-about"),
    },
    Knob {
        key: "monitor.sensors",
        title: || tr!("setting-monitor-sensors"),
        kind: Kind::Choice(&["auto", "none"]),
        default: Value::Choice("auto"),
        unit: Unit::Plain,
        about: || tr!("setting-monitor-sensors-about"),
    },
    flag("input_pad.auto", || tr!("setting-input-pad-auto"), false, || tr!("setting-input-pad-auto-about")),
    flag("input_pad.ask", || tr!("setting-input-pad-ask"), false, || tr!("setting-input-pad-ask-about")),
    number("input_pad.keys_share", || tr!("setting-input-pad-keys-share"), 0.5, 0.3, 0.7, Unit::Fraction, || tr!("setting-input-pad-keys-share-about")),
    number("input_pad.speed", || tr!("setting-input-pad-speed"), 9.0, 2.0, 30.0, Unit::Plain, || tr!("setting-input-pad-speed-about")),
    number("input_pad.scroll", || tr!("setting-input-pad-scroll"), 6.0, 1.0, 30.0, Unit::Plain, || tr!("setting-input-pad-scroll-about")),
    number("input_pad.swipe_share", || tr!("setting-input-pad-swipe-share"), 0.75, 0.1, 2.0, Unit::Times, || tr!("setting-input-pad-swipe-share-about")),
    number("input_pad.gesture_mm", || tr!("setting-input-pad-gesture-mm"), 3.0, 1.0, 10.0, Unit::Mm, || tr!("setting-input-pad-gesture-mm-about")),
    number("input_pad.scroll_mm", || tr!("setting-input-pad-scroll-mm"), 1.5, 0.5, 6.0, Unit::Mm, || tr!("setting-input-pad-scroll-mm-about")),
    number("input_pad.tap_ms", || tr!("setting-input-pad-tap-ms"), 220.0, 80.0, 500.0, Unit::Ms, || tr!("setting-input-pad-tap-ms-about")),
    number("input_pad.tap_mm", || tr!("setting-input-pad-tap-mm"), 2.0, 0.5, 6.0, Unit::Mm, || tr!("setting-input-pad-tap-mm-about")),
    number("input_pad.drag_ms", || tr!("setting-input-pad-drag-ms"), 180.0, 0.0, 500.0, Unit::Ms, || tr!("setting-input-pad-drag-ms-about")),
    Knob {
        key: "keyboard.show",
        title: || tr!("setting-keyboard-show"),
        kind: Kind::Choice(&["auto", "typing", "manual"]),
        default: Value::Choice("auto"),
        unit: Unit::Plain,
        about: || tr!("setting-keyboard-show-about"),
    },
    Knob {
        key: "keyboard.adjust",
        title: || tr!("setting-keyboard-adjust"),
        kind: Kind::Choice(&["resize", "pan"]),
        default: Value::Choice("resize"),
        unit: Unit::Plain,
        about: || tr!("setting-keyboard-adjust-about"),
    },
    flag("keyboard.preview", || tr!("setting-keyboard-preview"), false, || tr!("setting-keyboard-preview-about")),
    flag("keyboard.long_press", || tr!("setting-keyboard-long-press"), true, || tr!("setting-keyboard-long-press-about")),
    Knob {
        key: "keyboard.input_method",
        title: || tr!("setting-keyboard-input-method"),
        kind: Kind::Choice(&["auto", "builtin", "external"]),
        default: Value::Choice("auto"),
        unit: Unit::Plain,
        about: || tr!("setting-keyboard-input-method-about"),
    },
    Knob {
        key: "keyboard.style_portrait",
        title: || tr!("setting-keyboard-style-portrait"),
        kind: Kind::Choice(&["mobile", "full"]),
        default: Value::Choice("mobile"),
        unit: Unit::Plain,
        about: || tr!("setting-keyboard-style-portrait-about"),
    },
    Knob {
        key: "keyboard.style_landscape",
        title: || tr!("setting-keyboard-style-landscape"),
        kind: Kind::Choice(&["mobile", "full"]),
        default: Value::Choice("mobile"),
        unit: Unit::Plain,
        about: || tr!("setting-keyboard-style-landscape-about"),
    },
    number("keyboard.height_portrait", || tr!("setting-keyboard-height-portrait"), 1.0, 0.7, 1.4, Unit::Times, || tr!("setting-keyboard-height-portrait-about")),
    number("keyboard.height_landscape", || tr!("setting-keyboard-height-landscape"), 1.0, 0.7, 1.4, Unit::Times, || tr!("setting-keyboard-height-landscape-about")),
    number("keyboard.split_width", || tr!("setting-keyboard-split-width"), 0.36, 0.28, 0.45, Unit::Fraction, || tr!("setting-keyboard-split-width-about")),
    text("keyboard.skin", || tr!("setting-keyboard-skin"), "", || tr!("setting-keyboard-skin-about")),
    text("keyboard.osk_layout", || tr!("setting-keyboard-osk-layout"), "", || tr!("setting-keyboard-osk-layout-about")),
    text("keyboard.xkb_layout", || tr!("setting-keyboard-xkb-layout"), "", || tr!("setting-keyboard-xkb-layout-about")),
    text("keyboard.xkb_variant", || tr!("setting-keyboard-xkb-variant"), "", || tr!("setting-keyboard-xkb-variant-about")),
    text("keyboard.xkb_options", || tr!("setting-keyboard-xkb-options"), "korean:ralt_hangul", || tr!("setting-keyboard-xkb-options-about")),
    number("keyboard.repeat_delay_ms", || tr!("setting-keyboard-repeat-delay-ms"), 500.0, 150.0, 2000.0, Unit::Ms, || tr!("setting-keyboard-repeat-delay-ms-about")),
    number("keyboard.repeat_rate", || tr!("setting-keyboard-repeat-rate"), 30.0, 5.0, 60.0, Unit::RepeatsPerSecond, || tr!("setting-keyboard-repeat-rate-about")),
    number("clipboard.history", || tr!("setting-clipboard-history"), 50.0, 0.0, 500.0, Unit::Count, || tr!("setting-clipboard-history-about")),
    flag("clipboard.keep", || tr!("setting-clipboard-keep"), true, || tr!("setting-clipboard-keep-about")),
    flag("capture.save", || tr!("setting-capture-save"), false, || tr!("setting-capture-save-about")),
    flag("capture.shader", || tr!("setting-capture-shader"), false, || tr!("setting-capture-shader-about")),
    number("capture.shade", || tr!("setting-capture-shade"), 0.5, 0.0, 0.9, Unit::Fraction, || tr!("setting-capture-shade-about")),
    Knob {
        key: "capture.video_format",
        title: || tr!("setting-capture-video-format"),
        kind: Kind::Choice(&["mp4", "mkv", "webm"]),
        default: Value::Choice("mp4"),
        unit: Unit::Plain,
        about: || tr!("setting-capture-video-format-about"),
    },
    Knob {
        key: "capture.video_quality",
        title: || tr!("setting-capture-video-quality"),
        kind: Kind::Choice(&["high", "normal", "small"]),
        default: Value::Choice("normal"),
        unit: Unit::Plain,
        about: || tr!("setting-capture-video-quality-about"),
    },
    number("capture.video_fps", || tr!("setting-capture-video-fps"), 0.0, 0.0, 120.0, Unit::PerSecond, || tr!("setting-capture-video-fps-about")),
    Knob {
        key: "capture.video_audio",
        title: || tr!("setting-capture-video-audio"),
        kind: Kind::Choice(&["none", "system", "microphone"]),
        default: Value::Choice("none"),
        unit: Unit::Plain,
        about: || tr!("setting-capture-video-audio-about"),
    },
    Knob {
        key: "picker.result",
        title: || tr!("setting-picker-result"),
        kind: Kind::Choice(&["copy", "copy-all", "show"]),
        default: Value::Choice("copy"),
        unit: Unit::Plain,
        about: || tr!("setting-picker-result-about"),
    },
    Knob {
        key: "picker.format",
        title: || tr!("setting-picker-format"),
        kind: Kind::Choice(&["hex", "rgb", "hsl", "hsv"]),
        default: Value::Choice("hex"),
        unit: Unit::Plain,
        about: || tr!("setting-picker-format-about"),
    },
    number("clipboard.max_kb", || tr!("setting-clipboard-max-kb"), 1024.0, 16.0, 16384.0, Unit::Plain, || tr!("setting-clipboard-max-kb-about")),
    text("clipboard.ignore", || tr!("setting-clipboard-ignore"), "", || tr!("setting-clipboard-ignore-about")),
    Knob {
        key: "keys.mod",
        title: || tr!("setting-keys-mod"),
        kind: Kind::Choice(&["super", "alt"]),
        default: Value::Choice("super"),
        unit: Unit::Plain,
        about: || tr!("setting-keys-mod-about"),
    },
    Knob {
        key: "appearance.language",
        title: || tr!("setting-appearance-language"),
        kind: Kind::Choice(&["auto", "en", "ko"]),
        default: Value::Choice("auto"),
        unit: Unit::Plain,
        about: || tr!("setting-appearance-language-about"),
    },
    Knob {
        key: "appearance.accent",
        title: || tr!("setting-appearance-accent"),
        kind: Kind::Choice(&["blue", "teal", "green", "yellow", "orange", "red", "pink", "purple", "slate", "custom"]),
        default: Value::Choice("blue"),
        unit: Unit::Plain,
        about: || tr!("setting-appearance-accent-about"),
    },
    color("appearance.accent_color", || tr!("setting-appearance-accent-color"), [0x35, 0x84, 0xe4], || tr!("setting-appearance-accent-color-about")),
    text("appearance.look", || tr!("setting-appearance-look"), "dots", || tr!("setting-appearance-look-about")),
    flag("appearance.dark", || tr!("setting-appearance-dark"), true, || tr!("setting-appearance-dark-about")),
    flag("appearance.sync_apps", || tr!("setting-appearance-sync-apps"), true, || tr!("setting-appearance-sync-apps-about")),
    number("appearance.text_scale", || tr!("setting-appearance-text-scale"), 1.0, 0.8, 1.6, Unit::Times, || tr!("setting-appearance-text-scale-about")),
    number("appearance.cursor_size", || tr!("setting-appearance-cursor-size"), 24.0, 16.0, 96.0, Unit::Pixels, || tr!("setting-appearance-cursor-size-about")),
    flag("appearance.reduce_motion", || tr!("setting-appearance-reduce-motion"), false, || tr!("setting-appearance-reduce-motion-about")),
    Knob {
        key: "dock.backdrop",
        title: || tr!("setting-dock-backdrop"),
        kind: Kind::Choice(&["light", "outline"]),
        default: Value::Choice("light"),
        unit: Unit::Plain,
        about: || tr!("setting-dock-backdrop-about"),
    },
    flag("focus.highlight", || tr!("setting-focus-highlight"), true, || tr!("setting-focus-highlight-about")),
    flag("focus.border", || tr!("setting-focus-border"), true, || tr!("setting-focus-border-about")),
    Knob {
        key: "focus.border_color",
        title: || tr!("setting-focus-border-color"),
        kind: Kind::Choice(&["accent", "custom"]),
        default: Value::Choice("accent"),
        unit: Unit::Plain,
        about: || tr!("setting-focus-border-color-about"),
    },
    color("focus.border_custom", || tr!("setting-focus-border-custom"), [0x35, 0x84, 0xe4], || tr!("setting-focus-border-custom-about")),
    number("focus.border_width", || tr!("setting-focus-border-width"), 3.0, 1.0, 8.0, Unit::Pixels, || tr!("setting-focus-border-width-about")),
    number("focus.border_radius", || tr!("setting-focus-border-radius"), 10.0, 0.0, 24.0, Unit::Pixels, || tr!("setting-focus-border-radius-about")),
    flag("focus.dim", || tr!("setting-focus-dim"), false, || tr!("setting-focus-dim-about")),
    number("focus.dim_strength", || tr!("setting-focus-dim-strength"), 0.15, 0.05, 0.6, Unit::Fraction, || tr!("setting-focus-dim-strength-about")),
    flag("pip.snap", || tr!("setting-pip-snap"), true, || tr!("setting-pip-snap-about")),
    number("pip.margin", || tr!("setting-pip-margin"), 5.0, 0.0, 40.0, Unit::Pixels, || tr!("setting-pip-margin-about")),
    number("pip.tab_mm", || tr!("setting-pip-tab-mm"), 4.0, 2.0, 15.0, Unit::Mm, || tr!("setting-pip-tab-mm-about")),
    flag("pip.stash_pause", || tr!("setting-pip-stash-pause"), true, || tr!("setting-pip-stash-pause-about")),
];

/// Knobs that were split or renamed: a file that still sets the old key gives its value to each
/// new one the file does not set itself. The settings app's next write moves it there for good.
pub static RENAMED: &[(&str, &[&str])] = &[
    ("pointer.speed", &["mouse.speed", "touchpad.speed"]),
    ("pointer.natural_scroll", &["mouse.natural_scroll", "touchpad.natural_scroll"]),
];

/// Knobs that are gone with nothing in their place: a file that still sets one is not at fault.
const REMOVED: &[&str] = &["keys.preset"];

impl Settings {
    /// The accent colour: the named one picked, or the custom one.
    pub fn accent(&self) -> [u8; 3] {
        match self.choice("appearance.accent") {
            "custom" => self.color("appearance.accent_color"),
            name => ACCENTS.iter().find(|(n, _)| *n == name).map_or(ACCENTS[0].1, |(_, c)| *c),
        }
    }

    /// The named accent closest to the accent, for what knows only the named ones.
    pub fn accent_name(&self) -> &'static str {
        let accent = self.accent();
        let distance = |c: &[u8; 3]| (0..3).map(|i| (c[i] as i32 - accent[i] as i32).pow(2)).sum::<i32>();
        ACCENTS.iter().min_by_key(|(_, c)| distance(c)).map_or("blue", |(n, _)| n)
    }

    pub fn focus_border_color(&self) -> [u8; 3] {
        match self.choice("focus.border_color") {
            "custom" => self.color("focus.border_custom"),
            _ => self.accent(),
        }
    }
}

/// `"#rrggbb"` (the `#` optional).
pub fn parse_color(text: &str) -> Option<[u8; 3]> {
    let hex = text.trim().strip_prefix('#').unwrap_or(text.trim());
    if hex.len() != 6 || !hex.is_ascii() {
        return None;
    }
    let byte = |i: usize| u8::from_str_radix(&hex[i..i + 2], 16).ok();
    Some([byte(0)?, byte(2)?, byte(4)?])
}

pub fn color_text([r, g, b]: [u8; 3]) -> String {
    format!("#{r:02x}{g:02x}{b:02x}")
}

#[derive(Debug, Clone, PartialEq)]
pub struct Settings {
    values: BTreeMap<&'static str, Value>,
    /// Knobs the file gives a usable value, or the shell set.
    given: BTreeSet<&'static str>,
    /// `[keys.bind]`: key combination → action, in file order.
    pub bindings: Vec<(String, String)>,
    /// `[workspaces] names`: the first workspace's name first; empty for none.
    pub workspace_names: Vec<String>,
    /// `[workspaces] names_2` … `names_9`: the cells of grids 2 to 9, as `names` are grid 1's.
    pub grid_names: BTreeMap<usize, Vec<String>>,
    /// `[workspaces] size_1` … `size_9` = `"칸x줄"`: a grid's own (rows, columns) in grid mode;
    /// the others have `count` and `columns`.
    pub grid_sizes: BTreeMap<usize, (usize, usize)>,
    /// `[dock] pinned`: desktop file ids or app_ids, in dock order.
    pub dock_pinned: Vec<String>,
    /// `[home] hidden`: desktop file ids home's grid and search leave out.
    pub home_hidden: Vec<String>,
    /// `[background] image`: a picture file's path; empty for the plain colour.
    pub background_image: String,
    /// `[touch] output`: the display an external (USB) touchscreen lies on, by connector
    /// ("DP-1") or a piece of its EDID ("make|model|serial"); empty for the first monitor.
    pub touch_output: String,
    /// `[display] shader`: a fragment shader file every frame goes through (Hyprland's
    /// screen_shader); empty for none.
    pub display_shader: String,
    /// `[shaders] chain`: the screen shaders, first applied first.
    pub shader_chain: Vec<String>,
    /// `[shaders] marks`: app ID globs; a tile's mark is the first one its app matches, from 1.
    pub shader_marks: Vec<String>,
    /// `[shaders.values."<name>"]`: knobs turned, by shader.
    pub shader_values: BTreeMap<String, Vec<(String, f64)>>,
    /// `[shaders.presets.<name>]`: lists with their values written in at once, by the settings
    /// app or control center's shader tile.
    pub shader_presets: BTreeMap<String, shaders::Preset>,
    /// `[look.<name>]`: what is turned in look `<name>`, by name, as written: the look's own
    /// numbers (the look knows which it has and how far each goes) and the knobs each look has a
    /// value of its own of (`PER_LOOK`).
    pub look_tunes: BTreeMap<String, Vec<(String, Turned)>>,
    /// `[control_center] tiles`: the tiles shown, in order (names from `CONTROL_CENTER_TILES`);
    /// None for all of them but `CONTROL_CENTER_TILES_OFF`.
    pub control_center_tiles: Option<Vec<String>>,
    /// `[pip] rules`: windows that are picture in picture besides the browsers' own.
    pub pip_rules: Vec<pip::Rule>,
    /// `[home] commands`, as written.
    pub commands: Vec<commands::Command>,
    /// The power saver is on: the knobs it covers read as it has them. Not in the file.
    saving: bool,
}

/// What the power saver does to a knob while its own knob says so.
const SAVER: [(&str, &str, Value); 3] = [("strip.monitor", "power.saver_monitor", Value::Bool(false)), ("appearance.reduce_motion", "power.saver_motion", Value::Bool(true)), ("haptics.enabled", "power.saver_haptics", Value::Bool(false))];

/// Control center's tiles by their names in `[control_center] tiles`, in their order when it is
/// not given.
pub const CONTROL_CENTER_TILES: [&str; 14] = ["wifi", "bluetooth", "airplane", "rotation_lock", "keyboard", "do_not_disturb", "power_saver", "dark_style", "night_light", "screen_shader", "microphone", "recording", "lock", "input_pad"];

/// The tiles shown only where `[control_center] tiles` names them.
pub const CONTROL_CENTER_TILES_OFF: [&str; 2] = ["lock", "input_pad"];

/// The tiles shown when `[control_center] tiles` is not given, in their order.
pub fn control_center_tiles_default() -> impl Iterator<Item = &'static str> {
    CONTROL_CENTER_TILES.into_iter().filter(|t| !CONTROL_CENTER_TILES_OFF.contains(t))
}

impl Default for Settings {
    fn default() -> Self {
        Self { values: KNOBS.iter().map(|k| (k.key, k.default)).collect(), given: BTreeSet::new(), bindings: Vec::new(), workspace_names: Vec::new(), grid_names: BTreeMap::new(), grid_sizes: BTreeMap::new(), dock_pinned: Vec::new(), home_hidden: Vec::new(), background_image: String::new(), touch_output: String::new(), display_shader: String::new(), shader_chain: Vec::new(), shader_marks: Vec::new(), shader_values: BTreeMap::new(), shader_presets: BTreeMap::new(), look_tunes: BTreeMap::new(), control_center_tiles: None, pip_rules: Vec::new(), commands: Vec::new(), saving: false }
    }
}

impl Settings {
    /// Reads a settings file; anything it cannot use is left at its default and reported.
    pub fn parse(text: &str) -> (Self, Vec<String>) {
        let mut settings = Self::default();
        let mut warnings = Vec::new();
        let mut renamed: Vec<(&[&str], toml::Value)> = Vec::new();
        let table: toml::Table = match text.parse() {
            Ok(table) => table,
            Err(err) => return (settings, vec![tr!("warning-unreadable", error = err.to_string())]),
        };
        for (section, entries) in &table {
            if section == "version" {
                match entries.as_integer() {
                    Some(v) if v > VERSION => warnings.push(tr!("warning-newer-version", version = v, known = VERSION)),
                    Some(_) => {}
                    None => warnings.push(tr!("warning-version-not-integer")),
                }
                continue;
            }
            let Some(entries) = entries.as_table() else {
                warnings.push(tr!("config-section-not-table", section = section.as_str()));
                continue;
            };
            for (name, value) in entries {
                let key = format!("{section}.{name}");
                if key == "shaders.chain" {
                    settings.shader_chain = shaders::read_chain(value, &key, &mut warnings);
                    continue;
                }
                if key == "shaders.marks" {
                    settings.shader_marks = shaders::read_chain(value, &key, &mut warnings);
                    continue;
                }
                if key == "shaders.values" {
                    settings.shader_values = shaders::read_values(value, &key, &mut warnings);
                    continue;
                }
                if key == "shaders.presets" {
                    settings.shader_presets = shaders::read_presets(value, &key, &mut warnings);
                    continue;
                }
                if section == "look" {
                    match value.as_table() {
                        Some(tunes) => {
                            let mut turned = Vec::new();
                            for (tune, value) in tunes {
                                match (value.as_float().or(value.as_integer().map(|i| i as f64)), value.as_str()) {
                                    (Some(v), _) => turned.push((tune.clone(), Turned::Number(v))),
                                    (_, Some(w)) => turned.push((tune.clone(), Turned::Word(w.trim().to_owned()))),
                                    _ => warnings.push(tr!("warning-bad-value", key = format!("{key}.{tune}"), reason = tr!("value-not-number"))),
                                }
                            }
                            settings.look_tunes.insert(name.clone(), turned);
                        }
                        None => warnings.push(tr!("config-section-not-table", section = key.as_str())),
                    }
                    continue;
                }
                if key == "keys.bind" {
                    match value.as_table() {
                        Some(binds) => {
                            for (combo, action) in binds {
                                match action.as_str() {
                                    Some(action) => settings.bindings.push((combo.clone(), action.to_owned())),
                                    None => warnings.push(tr!("warning-binding-not-string", combo = combo.as_str())),
                                }
                            }
                        }
                        None => warnings.push(tr!("config-section-not-table", section = "keys.bind")),
                    }
                    continue;
                }
                if key == "workspaces.names" {
                    match value.as_array() {
                        Some(names) => settings.workspace_names = names.iter().map(|n| n.as_str().unwrap_or("").trim().to_owned()).collect(),
                        None => warnings.push(tr!("warning-not-string-list", key = "workspaces.names")),
                    }
                    continue;
                }
                if let Some(n) = key.strip_prefix("workspaces.names_").and_then(|n| n.parse::<usize>().ok()).filter(|n| (2..=9).contains(n)) {
                    match value.as_array() {
                        Some(names) => {
                            settings.grid_names.insert(n, names.iter().map(|n| n.as_str().unwrap_or("").trim().to_owned()).collect());
                        }
                        None => warnings.push(tr!("warning-not-string-list", key = key.as_str())),
                    }
                    continue;
                }
                if let Some(n) = key.strip_prefix("workspaces.size_").and_then(|n| n.parse::<usize>().ok()).filter(|n| (1..=9).contains(n)) {
                    match value.as_str().and_then(parse_grid_size) {
                        Some((rows, columns)) => {
                            let odd = |n: usize| n | 1;
                            if (odd(rows), odd(columns)) != (rows, columns) {
                                warnings.push(tr!("warning-grid-size-odd", key = key.as_str(), size = grid_size_text((odd(rows), odd(columns)))));
                            }
                            settings.grid_sizes.insert(n, (odd(rows), odd(columns)));
                        }
                        None => warnings.push(tr!("warning-grid-size-form", key = key.as_str())),
                    }
                    continue;
                }
                if key == "dock.pinned" {
                    match value.as_array() {
                        Some(apps) => {
                            for app in apps {
                                match app.as_str().map(str::trim) {
                                    Some(id) if !id.is_empty() && !settings.dock_pinned.iter().any(|p| p == id) => settings.dock_pinned.push(id.to_owned()),
                                    Some(_) => {}
                                    None => warnings.push(tr!("warning-pinned-app-not-string")),
                                }
                            }
                        }
                        None => warnings.push(tr!("warning-not-string-list", key = "dock.pinned")),
                    }
                    continue;
                }
                if key == "home.hidden" {
                    match value.as_array() {
                        Some(apps) => {
                            for app in apps {
                                match app.as_str().map(str::trim) {
                                    Some(id) if !id.is_empty() && !settings.home_hidden.iter().any(|h| h == id) => settings.home_hidden.push(id.to_owned()),
                                    Some(_) => {}
                                    None => warnings.push(tr!("warning-not-string-list", key = "home.hidden")),
                                }
                            }
                        }
                        None => warnings.push(tr!("warning-not-string-list", key = "home.hidden")),
                    }
                    continue;
                }
                if key == "control_center.tiles" {
                    match value.as_array() {
                        Some(names) => {
                            let mut tiles: Vec<String> = Vec::new();
                            for name in names {
                                match name.as_str().map(str::trim) {
                                    Some(n) if CONTROL_CENTER_TILES.contains(&n) => {
                                        if !tiles.iter().any(|t| t == n) {
                                            tiles.push(n.to_owned());
                                        }
                                    }
                                    Some(n) => warnings.push(tr!("warning-unknown-tile", name = n)),
                                    None => warnings.push(tr!("warning-not-string-list", key = "control_center.tiles")),
                                }
                            }
                            settings.control_center_tiles = Some(tiles);
                        }
                        None => warnings.push(tr!("warning-not-string-list", key = "control_center.tiles")),
                    }
                    continue;
                }
                if key == "pip.rules" {
                    settings.pip_rules = pip::read(value, &mut warnings);
                    continue;
                }
                if key == "home.commands" {
                    settings.commands = commands::read(value, &mut warnings);
                    continue;
                }
                if key == "touch.output" {
                    match value.as_str() {
                        Some(output) => settings.touch_output = output.trim().to_owned(),
                        None => warnings.push(tr!("warning-not-string", key = "touch.output")),
                    }
                    continue;
                }
                if key == "display.shader" {
                    match value.as_str() {
                        Some(path) => settings.display_shader = path.trim().to_owned(),
                        None => warnings.push(tr!("warning-not-path", key = "display.shader")),
                    }
                    continue;
                }
                if key == "background.image" {
                    match value.as_str() {
                        Some(path) => settings.background_image = path.trim().to_owned(),
                        None => warnings.push(tr!("warning-not-path", key = "background.image")),
                    }
                    continue;
                }
                if let Some((_, new)) = RENAMED.iter().find(|(old, _)| *old == key) {
                    warnings.push(tr!("warning-renamed", key = key.as_str(), new = new.join(", ")));
                    renamed.push((*new, value.clone()));
                    continue;
                }
                if !REMOVED.contains(&key.as_str()) {
                    settings.read_knob(key, value, &mut warnings);
                }
            }
        }
        for (keys, value) in renamed {
            for key in keys.iter().filter(|k| !settings.given.contains(*k)) {
                let knob = Knob::get(key).expect("renamed to knobs");
                match read(knob, &value) {
                    Ok(v) => {
                        settings.values.insert(knob.key, v);
                    }
                    Err(why) => warnings.push(tr!("warning-bad-value", key = *key, reason = why)),
                }
            }
        }
        let look = settings.text("appearance.look");
        for (key, tune) in PER_LOOK {
            let Some(turned) = settings.look_tune(look, tune) else { continue };
            let value = match turned {
                Turned::Number(n) => toml::Value::Float(*n),
                Turned::Word(w) => toml::Value::String(w.clone()),
            };
            let knob = Knob::get(key).expect("PER_LOOK names knobs");
            match read(knob, &value) {
                Ok(v) => {
                    settings.values.insert(knob.key, v);
                    settings.given.insert(knob.key);
                }
                Err(why) => warnings.push(tr!("warning-bad-value", key = format!("look.{look}.{tune}"), reason = why)),
            }
        }
        if settings.choice("workspaces.mode") == "grid" {
            for key in ["workspaces.count", "workspaces.columns"] {
                let n = settings.number(key).round();
                if n % 2.0 == 0.0 {
                    warnings.push(tr!("warning-grid-count-odd", key = key, given = n, read = n + 1.0));
                    settings.values.insert(key, Value::Number(n + 1.0));
                }
            }
        }
        (settings, warnings)
    }

    /// A knob's value, or a table of knobs under `key` (`[gestures] three.left = ...`).
    fn read_knob(&mut self, key: String, value: &toml::Value, warnings: &mut Vec<String>) {
        let Some(knob) = KNOBS.iter().find(|k| k.key == key) else {
            let prefix = format!("{key}.");
            match value.as_table() {
                Some(table) if KNOBS.iter().any(|k| k.key.starts_with(&prefix)) => {
                    for (name, value) in table {
                        self.read_knob(format!("{prefix}{name}"), value, warnings);
                    }
                }
                _ if key == "workspaces.grids" => warnings.push(tr!("warning-grids-gone")),
                _ => warnings.push(tr!("config-unknown", key = key.as_str())),
            }
            return;
        };
        match read(knob, value) {
            Ok(v) => {
                self.values.insert(knob.key, v);
                self.given.insert(knob.key);
            }
            Err(why) => warnings.push(tr!("warning-bad-value", key = key.as_str(), reason = why)),
        }
    }

    /// The names of grid `grid`'s cells (counted from 0) in order.
    pub fn cell_names(&self, grid: usize) -> &[String] {
        match grid {
            0 => &self.workspace_names,
            g => self.grid_names.get(&(g + 1)).map_or(&[], Vec::as_slice),
        }
    }

    /// Grid `grid`'s (counted from 0) rows and columns in grid mode: its own size, else
    /// `workspaces.count` by `workspaces.columns`.
    pub fn grid_size(&self, grid: usize) -> (usize, usize) {
        self.grid_sizes.get(&(grid + 1)).copied().unwrap_or_else(|| self.default_grid_size())
    }

    pub fn default_grid_size(&self) -> (usize, usize) {
        (self.number("workspaces.count").round() as usize, self.number("workspaces.columns").round() as usize)
    }

    pub fn number(&self, key: &str) -> f64 {
        match self.values.get(key) {
            Some(Value::Number(v)) => *v,
            _ => panic!("no number setting {key}"),
        }
    }

    pub fn flag(&self, key: &str) -> bool {
        match self.saved(key).or_else(|| self.values.get(key)) {
            Some(Value::Bool(v)) => *v,
            _ => panic!("no flag setting {key}"),
        }
    }

    pub fn saving(&self) -> bool {
        self.saving
    }

    pub fn set_saving(&mut self, on: bool) {
        self.saving = on;
    }

    /// The power saver's value for `key`, while it is on and covers it.
    fn saved(&self, key: &str) -> Option<&Value> {
        if !self.saving {
            return None;
        }
        let (_, own, value) = SAVER.iter().find(|(k, ..)| *k == key)?;
        matches!(self.values.get(own), Some(Value::Bool(true))).then_some(value)
    }

    pub fn choice(&self, key: &str) -> &'static str {
        match self.values.get(key) {
            Some(Value::Choice(v)) => v,
            _ => panic!("no choice setting {key}"),
        }
    }

    /// The language chosen over the session's, `None` to follow the session.
    pub fn language(&self) -> Option<subline_i18n::Lang> {
        subline_i18n::Lang::parse(self.choice("appearance.language"))
    }

    pub fn color(&self, key: &str) -> [u8; 3] {
        match self.values.get(key) {
            Some(Value::Color(v)) => *v,
            _ => panic!("no color setting {key}"),
        }
    }

    /// The screen shaders in order: `[shaders] chain`, else `display.shader` alone.
    pub fn screen_shaders(&self) -> Vec<String> {
        if !self.shader_chain.is_empty() {
            return self.shader_chain.clone();
        }
        (!self.display_shader.is_empty()).then(|| self.display_shader.clone()).into_iter().collect()
    }

    /// Which of `[shaders] marks` app `app_id` matches first, from 1; 0 for none.
    pub fn shader_mark(&self, app_id: &str) -> usize {
        self.shader_marks.iter().position(|g| crate::pip::glob(g, app_id)).map_or(0, |i| i + 1)
    }

    /// The knobs turned in shader `name`.
    pub fn shader_values(&self, name: &str) -> &[(String, f64)] {
        self.shader_values.get(name).map_or(&[], Vec::as_slice)
    }

    /// What is turned in look `look`.
    pub fn look_tunes(&self, look: &str) -> &[(String, Turned)] {
        self.look_tunes.get(look).map_or(&[], Vec::as_slice)
    }

    /// The numbers turned in look `look`, by name.
    pub fn look_numbers(&self, look: &str) -> Vec<(String, f64)> {
        self.look_tunes(look)
            .iter()
            .filter_map(|(n, t)| match t {
                Turned::Number(v) => Some((n.clone(), *v)),
                Turned::Word(_) => None,
            })
            .collect()
    }

    /// Tune `tune` of look `look`, if turned.
    pub fn look_tune(&self, look: &str, tune: &str) -> Option<&Turned> {
        self.look_tunes(look).iter().rev().find(|(n, _)| n == tune).map(|(_, v)| v)
    }

    /// Number `tune` of look `look`, if turned.
    pub fn look_number(&self, look: &str, tune: &str) -> Option<f64> {
        match self.look_tune(look, tune)? {
            Turned::Number(v) => Some(*v),
            Turned::Word(_) => None,
        }
    }

    pub fn text(&self, key: &str) -> &'static str {
        match self.values.get(key) {
            Some(Value::Text(v)) => v,
            _ => panic!("no text setting {key}"),
        }
    }
}

fn read(knob: &Knob, value: &toml::Value) -> Result<Value, String> {
    match knob.kind {
        Kind::Number { min, max } => {
            let v = value.as_float().or_else(|| value.as_integer().map(|i| i as f64)).ok_or_else(|| tr!("value-not-number"))?;
            if (min..=max).contains(&v) { Ok(Value::Number(v)) } else { Err(tr!("value-out-of-range", value = v, min = min, max = max)) }
        }
        Kind::Bool => value.as_bool().map(Value::Bool).ok_or_else(|| tr!("value-not-bool")),
        Kind::Choice(choices) => {
            let v = value.as_str().ok_or_else(|| tr!("value-not-string"))?;
            choices.iter().find(|c| **c == v).map(|c| Value::Choice(c)).ok_or_else(|| tr!("value-not-a-choice", value = v, choices = choices.join(", ")))
        }
        Kind::Color => {
            let v = value.as_str().ok_or_else(|| tr!("value-not-color-string"))?;
            parse_color(v).map(Value::Color).ok_or_else(|| tr!("value-not-color", value = v))
        }
        Kind::Text => value.as_str().map(|v| Value::Text(intern(v.trim()))).ok_or_else(|| tr!("value-not-string")),
    }
}

/// The schema as a Markdown table: every knob, what it does, its unit, range and default.
pub fn schema_markdown() -> String {
    let mut out = tr!("schema-head", version = VERSION);
    out.push_str("\n\n");
    out.push_str(&tr!("schema-columns"));
    out.push_str("\n| --- | --- | --- | --- | --- |\n");
    for knob in KNOBS {
        let range = match knob.kind {
            Kind::Number { min, max } => format!("{min}~{max}"),
            Kind::Bool => "true, false".to_owned(),
            Kind::Choice(c) => c.join(", "),
            Kind::Color => "\"#rrggbb\"".to_owned(),
            Kind::Text => tr!("schema-text"),
        };
        let default = match knob.default {
            Value::Number(v) => v.to_string(),
            Value::Bool(v) => v.to_string(),
            Value::Choice(v) => format!("\"{v}\""),
            Value::Color(c) => format!("\"{}\"", color_text(c)),
            Value::Text(t) => format!("\"{t}\""),
        };
        out.push_str(&format!("| `{}` | {} | {} | {range} | {default} |\n", knob.key, knob.about(), knob.unit.text()));
    }
    out
}

/// The schema as JSON, for tools that build on it (the settings app reads `KNOBS` itself).
pub fn schema_json() -> String {
    let knobs: Vec<serde_json::Value> = KNOBS
        .iter()
        .map(|k| {
            let mut v = serde_json::json!({ "key": k.key, "title": k.title(), "about": k.about(), "unit": k.unit.text(), "default": value_json(k.default) });
            match k.kind {
                Kind::Number { min, max } => {
                    v["kind"] = "number".into();
                    v["min"] = min.into();
                    v["max"] = max.into();
                }
                Kind::Bool => v["kind"] = "bool".into(),
                Kind::Choice(c) => {
                    v["kind"] = "choice".into();
                    v["choices"] = c.into();
                }
                Kind::Color => v["kind"] = "color".into(),
                Kind::Text => v["kind"] = "text".into(),
            }
            v
        })
        .collect();
    serde_json::to_string_pretty(&serde_json::json!({ "version": VERSION, "knobs": knobs })).unwrap()
}

fn value_json(value: Value) -> serde_json::Value {
    match value {
        Value::Number(v) => v.into(),
        Value::Bool(v) => v.into(),
        Value::Choice(v) => v.into(),
        Value::Color(c) => color_text(c).into(),
        Value::Text(t) => t.into(),
    }
}

impl Knob {
    pub fn get(key: &str) -> Option<&'static Knob> {
        KNOBS.iter().find(|k| k.key == key)
    }
}

impl Settings {
    /// The value of a knob, whatever its kind.
    pub fn value(&self, key: &str) -> Option<Value> {
        self.values.get(key).copied()
    }

    /// Sets a knob as a change from the shell would; an unknown key or a value of the wrong
    /// kind is ignored.
    pub fn set(&mut self, key: &str, value: Value) {
        if let Some(knob) = Knob::get(key)
            && std::mem::discriminant(&knob.default) == std::mem::discriminant(&value)
        {
            self.values.insert(knob.key, value);
            self.given.insert(knob.key);
        }
    }

    /// Whether the knob has a value of its own rather than its default; some defaults are
    /// worked out from the machine (`display.scale` from the panel's density).
    pub fn is_set(&self, key: &str) -> bool {
        self.given.contains(key)
    }
}

/// `text` with `key` set to `value`, or taken out for `None`; everything else in the file, its
/// comments and order included, stays as it was. A value equal to the default is taken out too,
/// so the file holds only what was changed.
pub fn edit(text: &str, key: &str, value: Option<Value>) -> Result<String, String> {
    let knob = Knob::get(key).ok_or_else(|| tr!("config-unknown", key = key))?;
    if let Some((_, tune)) = PER_LOOK.iter().find(|(k, _)| *k == key) {
        let doc: toml_edit::DocumentMut = text.parse().map_err(|e: toml_edit::TomlError| e.to_string())?;
        let default = Knob::get("appearance.look").expect("a knob").default;
        let look = doc.get("appearance").and_then(|t| t.get("look")).and_then(|l| l.as_str()).map(str::trim).map(str::to_owned);
        let look = look.unwrap_or_else(|| match default {
            Value::Text(t) => t.to_owned(),
            _ => unreachable!("appearance.look is text"),
        });
        let value = value.map(|v| match v {
            Value::Number(n) => Turned::Number(n),
            Value::Bool(b) => Turned::Word(b.to_string()),
            Value::Choice(c) | Value::Text(c) => Turned::Word(c.to_owned()),
            Value::Color(c) => Turned::Word(color_text(c)),
        });
        return edit_look_tune(text, &look, tune, value);
    }
    let text = migrate(text)?;
    let mut doc: toml_edit::DocumentMut = text.parse().map_err(|e: toml_edit::TomlError| e.to_string())?;
    if !doc.contains_key("version") {
        doc["version"] = toml_edit::value(VERSION);
    }
    let mut path: Vec<&str> = key.split('.').collect();
    let section = path.remove(0);
    let (name, within) = path.split_last().expect("knob keys are section.name");
    match value.filter(|v| *v != knob.default) {
        Some(v) => {
            let new: toml_edit::Value = match v {
                Value::Number(n) if n.fract() == 0.0 => (n as i64).into(),
                Value::Number(n) => n.into(),
                Value::Bool(b) => b.into(),
                Value::Choice(c) => c.into(),
                Value::Color(c) => color_text(c).into(),
                Value::Text(t) => t.into(),
            };
            let mut table = section_mut(&mut doc, section)?;
            for part in within {
                if table.get(part).is_none() {
                    let mut dotted = toml_edit::Table::new();
                    dotted.set_dotted(true);
                    table.insert(part, toml_edit::Item::Table(dotted));
                }
                table = table.get_mut(part).and_then(|t| t.as_table_like_mut()).ok_or_else(|| tr!("config-key-not-table", key = format!("{section}.{part}")))?;
            }
            match table.get_mut(name).and_then(|item| item.as_value_mut()) {
                Some(value) => {
                    let decor = value.decor().clone();
                    *value = new;
                    *value.decor_mut() = decor;
                }
                None => {
                    table.insert(name, toml_edit::value(new));
                }
            }
        }
        None => {
            if let Some(table) = doc.get_mut(section).and_then(|t| t.as_table_like_mut()) {
                remove_path(table, &path);
                if table.is_empty() && !doc[section].as_table().is_some_and(|t| t.iter().any(|(_, v)| v.is_table())) {
                    doc.remove(section);
                }
            }
        }
    }
    Ok(doc.to_string())
}

/// `text` with the renamed keys it sets (`RENAMED`) moved to the new ones it does not set, as
/// they read; the rest of the file as it was.
fn migrate(text: &str) -> Result<String, String> {
    let mut doc: toml_edit::DocumentMut = text.parse().map_err(|e: toml_edit::TomlError| e.to_string())?;
    let present = |doc: &toml_edit::DocumentMut, key: &str| {
        let (section, name) = key.split_once('.').expect("section.name");
        doc.get(section).and_then(|t| t.as_table_like()).is_some_and(|t| t.contains_key(name))
    };
    let old: Vec<&(&str, &[&str])> = RENAMED.iter().filter(|(old, _)| present(&doc, old)).collect();
    if old.is_empty() {
        return Ok(text.to_owned());
    }
    let (settings, _) = Settings::parse(text);
    for (key, _) in &old {
        let (section, name) = key.split_once('.').expect("section.name");
        if let Some(table) = doc.get_mut(section).and_then(|t| t.as_table_like_mut()) {
            table.remove(name);
            if table.is_empty() {
                doc.remove(section);
            }
        }
    }
    let mut text = doc.to_string();
    for key in old.iter().flat_map(|(_, new)| new.iter()).filter(|k| !settings.is_set(k)) {
        text = edit(&text, key, settings.value(key))?;
    }
    Ok(text)
}

/// The top-level table `name`, made when it is not there; one written inline stays inline.
pub(crate) fn section_mut<'a>(doc: &'a mut toml_edit::DocumentMut, name: &str) -> Result<&'a mut dyn toml_edit::TableLike, String> {
    if !doc.contains_key(name) {
        doc[name] = toml_edit::table();
    }
    doc[name].as_table_like_mut().ok_or_else(|| tr!("config-section-not-table", section = name))
}

/// Takes out `path` and the tables it leaves empty on the way.
pub(crate) fn remove_path(table: &mut dyn toml_edit::TableLike, path: &[&str]) {
    match path {
        [] => {}
        [name] => {
            table.remove(name);
        }
        [part, rest @ ..] => {
            if let Some(inner) = table.get_mut(part).and_then(|t| t.as_table_like_mut()) {
                remove_path(inner, rest);
                if inner.is_empty() {
                    table.remove(part);
                }
            }
        }
    }
}

/// `text` with the workspace names set, the rest of the file as it was. Trailing empty
/// names are dropped, and with none left the key goes.
pub fn edit_workspace_names(text: &str, names: &[String]) -> Result<String, String> {
    edit_cell_names(text, 0, names)
}

/// `text` with the names of grid `grid`'s cells (counted from 0) set, as `edit_workspace_names`
/// sets grid 1's.
pub fn edit_cell_names(text: &str, grid: usize, names: &[String]) -> Result<String, String> {
    if grid > 8 {
        return Err(tr!("config-no-grid", grid = grid + 1));
    }
    let key = match grid {
        0 => "names".to_owned(),
        g => format!("names_{}", g + 1),
    };
    let mut doc: toml_edit::DocumentMut = text.parse().map_err(|e: toml_edit::TomlError| e.to_string())?;
    if !doc.contains_key("version") {
        doc["version"] = toml_edit::value(VERSION);
    }
    let keep = names.iter().rposition(|n| !n.trim().is_empty()).map_or(0, |i| i + 1);
    if keep == 0 {
        if let Some(table) = doc.get_mut("workspaces").and_then(|t| t.as_table_like_mut()) {
            table.remove(&key);
            if table.is_empty() {
                doc.remove("workspaces");
            }
        }
    } else {
        let array: toml_edit::Array = names[..keep].iter().map(|n| n.trim()).collect();
        section_mut(&mut doc, "workspaces")?.insert(&key, toml_edit::value(array));
    }
    Ok(doc.to_string())
}

/// `"5x3"`: 5 columns and 3 rows, as (rows, columns), each 1 to 9.
pub fn parse_grid_size(text: &str) -> Option<(usize, usize)> {
    let (columns, rows) = text.trim().split_once(['x', 'X', '×'])?;
    let n = |t: &str| t.trim().parse::<usize>().ok().filter(|n| (1..=9).contains(n));
    Some((n(rows)?, n(columns)?))
}

pub fn grid_size_text((rows, columns): (usize, usize)) -> String {
    format!("{columns}x{rows}")
}

/// `text` with grid `grid`'s (counted from 0) own size set, or taken out for none; the rest of
/// the file as it was.
pub fn edit_grid_size(text: &str, grid: usize, size: Option<(usize, usize)>) -> Result<String, String> {
    if grid > 8 {
        return Err(tr!("config-no-grid", grid = grid + 1));
    }
    let key = format!("size_{}", grid + 1);
    let mut doc: toml_edit::DocumentMut = text.parse().map_err(|e: toml_edit::TomlError| e.to_string())?;
    if !doc.contains_key("version") {
        doc["version"] = toml_edit::value(VERSION);
    }
    match size {
        None => {
            if let Some(table) = doc.get_mut("workspaces").and_then(|t| t.as_table_like_mut()) {
                table.remove(&key);
                if table.is_empty() {
                    doc.remove("workspaces");
                }
            }
        }
        Some(size) => {
            section_mut(&mut doc, "workspaces")?.insert(&key, toml_edit::value(grid_size_text(size)));
        }
    }
    Ok(doc.to_string())
}

/// `text` with the dock's pinned apps set, the rest of the file as it was; with none the key goes.
pub fn edit_dock_pinned(text: &str, apps: &[String]) -> Result<String, String> {
    edit_list(text, "dock", "pinned", (!apps.is_empty()).then_some(apps))
}

/// `text` with the apps home leaves out set; with none the key goes.
pub fn edit_home_hidden(text: &str, apps: &[String]) -> Result<String, String> {
    edit_list(text, "home", "hidden", (!apps.is_empty()).then_some(apps))
}

/// `text` with `[control_center] tiles` set to `tiles`, or taken out for every tile in its
/// order.
pub fn edit_control_center_tiles(text: &str, tiles: Option<&[String]>) -> Result<String, String> {
    edit_list(text, "control_center", "tiles", tiles)
}

/// `text` with a list of strings set, or taken out (and its section with it once empty).
fn edit_list(text: &str, section: &str, key: &str, items: Option<&[String]>) -> Result<String, String> {
    let mut doc: toml_edit::DocumentMut = text.parse().map_err(|e: toml_edit::TomlError| e.to_string())?;
    if !doc.contains_key("version") {
        doc["version"] = toml_edit::value(VERSION);
    }
    let Some(items) = items else {
        if let Some(table) = doc.get_mut(section).and_then(|t| t.as_table_like_mut()) {
            table.remove(key);
            if table.is_empty() {
                doc.remove(section);
            }
        }
        return Ok(doc.to_string());
    };
    let array: toml_edit::Array = items.iter().map(String::as_str).collect();
    let table = section_mut(&mut doc, section)?;
    match table.get_mut(key).and_then(|item| item.as_value_mut()) {
        Some(value) => {
            let decor = value.decor().clone();
            *value = array.into();
            *value.decor_mut() = decor;
        }
        None => {
            table.insert(key, toml_edit::value(array));
        }
    }
    Ok(doc.to_string())
}

/// `text` with look `look`'s tune `tune` set, or taken out (and its tables with it once empty).
pub fn edit_look_tune(text: &str, look: &str, tune: &str, value: Option<Turned>) -> Result<String, String> {
    let mut doc: toml_edit::DocumentMut = text.parse().map_err(|e: toml_edit::TomlError| e.to_string())?;
    if !doc.contains_key("version") {
        doc["version"] = toml_edit::value(VERSION);
    }
    let Some(value) = value else {
        if let Some(looks) = doc.get_mut("look").and_then(|t| t.as_table_like_mut()) {
            remove_path(looks, &[look, tune]);
            if looks.is_empty() {
                doc.remove("look");
            }
        }
        return Ok(doc.to_string());
    };
    if !doc.contains_key("look") {
        let mut looks = toml_edit::Table::new();
        looks.set_implicit(true);
        doc["look"] = toml_edit::Item::Table(looks);
    }
    let looks = doc["look"].as_table_like_mut().ok_or_else(|| tr!("config-section-not-table", section = "look"))?;
    if looks.get(look).is_none() {
        looks.insert(look, toml_edit::table());
    }
    let table = looks.get_mut(look).and_then(|t| t.as_table_like_mut()).ok_or_else(|| tr!("config-key-not-table", key = format!("look.{look}")))?;
    let new: toml_edit::Value = match value {
        Turned::Number(v) => {
            let v = (v * 1000.0).round() / 1000.0;
            if v.fract() == 0.0 { (v as i64).into() } else { v.into() }
        }
        Turned::Word(w) => w.into(),
    };
    match table.get_mut(tune).and_then(|item| item.as_value_mut()) {
        Some(old) => {
            let decor = old.decor().clone();
            *old = new;
            *old.decor_mut() = decor;
        }
        None => {
            table.insert(tune, toml_edit::value(new));
        }
    }
    Ok(doc.to_string())
}

/// `text` with the background picture set, the rest of the file as it was; an empty path takes
/// the key out.
pub fn edit_background_image(text: &str, path: &str) -> Result<String, String> {
    let mut doc: toml_edit::DocumentMut = text.parse().map_err(|e: toml_edit::TomlError| e.to_string())?;
    if !doc.contains_key("version") {
        doc["version"] = toml_edit::value(VERSION);
    }
    let path = path.trim();
    if path.is_empty() {
        if let Some(table) = doc.get_mut("background").and_then(|t| t.as_table_like_mut()) {
            table.remove("image");
            if table.is_empty() {
                doc.remove("background");
            }
        }
        return Ok(doc.to_string());
    }
    let background = section_mut(&mut doc, "background")?;
    match background.get_mut("image").and_then(|item| item.as_value_mut()) {
        Some(value) => {
            let decor = value.decor().clone();
            *value = path.into();
            *value.decor_mut() = decor;
        }
        None => {
            background.insert("image", toml_edit::value(path));
        }
    }
    Ok(doc.to_string())
}

/// A key combination as its modifiers and key name ("Mod+Shift+J": `main` and `shift`, "J").
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Combo {
    /// The Mod key (`Mod` or `Super` in the file).
    pub main: bool,
    pub shift: bool,
    pub ctrl: bool,
    pub alt: bool,
    pub key: String,
}

impl Combo {
    /// `None` when a modifier is unknown or the key is missing.
    pub fn parse(text: &str) -> Option<Self> {
        let mut parts: Vec<&str> = text.split('+').map(str::trim).collect();
        let key = parts.pop()?.to_owned();
        let mut combo = Combo { main: false, shift: false, ctrl: false, alt: false, key };
        for part in parts {
            match part.to_ascii_lowercase().as_str() {
                "mod" | "super" => combo.main = true,
                "shift" => combo.shift = true,
                "ctrl" | "control" => combo.ctrl = true,
                "alt" => combo.alt = true,
                _ => return None,
            }
        }
        (!combo.key.is_empty()).then_some(combo)
    }

    /// As written in the file: "Mod+Shift+J".
    pub fn text(&self) -> String {
        let mut out = String::new();
        for (on, name) in [(self.main, "Mod+"), (self.ctrl, "Ctrl+"), (self.alt, "Alt+"), (self.shift, "Shift+")] {
            if on {
                out.push_str(name);
            }
        }
        out + &self.key
    }

    fn same(&self, other: &Combo) -> bool {
        (self.main, self.shift, self.ctrl, self.alt) == (other.main, other.shift, other.ctrl, other.alt) && self.key.eq_ignore_ascii_case(&other.key)
    }
}

/// Whether two key combinations name the same keys.
pub fn same_combo(a: &str, b: &str) -> bool {
    match (Combo::parse(a), Combo::parse(b)) {
        (Some(a), Some(b)) => a.same(&b),
        _ => a.trim().eq_ignore_ascii_case(b.trim()),
    }
}

/// `text` with the `[keys.bind]` entry for `combo` set to `action`, or taken out for `None`;
/// everything else in the file stays as it was. An entry spelled differently for the same keys
/// is the one changed, keeping its place and comment; further ones for the same keys go.
pub fn edit_binding(text: &str, combo: &str, action: Option<&str>) -> Result<String, String> {
    let mut doc: toml_edit::DocumentMut = text.parse().map_err(|e: toml_edit::TomlError| e.to_string())?;
    if !doc.contains_key("version") {
        doc["version"] = toml_edit::value(VERSION);
    }
    let bind = doc.get_mut("keys").and_then(|k| k.get_mut("bind")).and_then(|b| b.as_table_like_mut());
    let mut done = false;
    if let Some(bind) = bind {
        let same: Vec<String> = bind.iter().map(|(k, _)| k.to_owned()).filter(|k| same_combo(k, combo)).collect();
        for (i, key) in same.iter().enumerate() {
            match (i, action) {
                (0, Some(action)) => {
                    if let Some(value) = bind.get_mut(key).and_then(|item| item.as_value_mut()) {
                        let decor = value.decor().clone();
                        *value = action.into();
                        *value.decor_mut() = decor;
                    }
                    done = true;
                }
                _ => {
                    bind.remove(key);
                }
            }
        }
        if bind.is_empty() {
            if let Some(keys) = doc.get_mut("keys").and_then(|k| k.as_table_like_mut()) {
                keys.remove("bind");
                if keys.is_empty() {
                    doc.remove("keys");
                }
            }
        }
    }
    if let (Some(action), false) = (action, done) {
        if !doc.contains_key("keys") {
            let mut keys = toml_edit::Table::new();
            keys.set_implicit(true);
            doc["keys"] = toml_edit::Item::Table(keys);
        }
        let keys = doc["keys"].as_table_like_mut().ok_or_else(|| tr!("config-section-not-table", section = "keys"))?;
        if keys.get("bind").is_none() {
            keys.insert("bind", toml_edit::table());
        }
        let bind = keys.get_mut("bind").and_then(|b| b.as_table_like_mut()).ok_or_else(|| tr!("config-section-not-table", section = "keys.bind"))?;
        bind.insert(combo.trim(), toml_edit::value(action));
    }
    Ok(doc.to_string())
}

/// `text` with every knob at its default (taken out of the file); key bindings, workspace
/// names, pinned and hidden apps and the background picture stay.
pub fn reset_knobs(text: &str) -> Result<String, String> {
    KNOBS.iter().try_fold(text.to_owned(), |text, knob| edit(&text, knob.key, None))
}

#[cfg(test)]
mod tests {
    #[test]
    fn every_key_the_code_reads_is_a_knob() {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
        let mut unknown = Vec::new();
        let mut strays = Vec::new();
        let (mut seen, mut compared) = (0, 0);
        let mut dirs = vec![root.join("compositor/src"), root.join("settings/src")];
        while let Some(dir) = dirs.pop() {
            for entry in std::fs::read_dir(dir).unwrap() {
                let path = entry.unwrap().path();
                if path.is_dir() {
                    dirs.push(path);
                    continue;
                }
                if path.extension().is_none_or(|e| e != "rs") {
                    continue;
                }
                let text = std::fs::read_to_string(&path).unwrap();
                for call in [".number(\"", ".flag(\"", ".choice(\"", ".color(\"", ".is_set(\""] {
                    for (at, _) in text.match_indices(call) {
                        let rest = &text[at + call.len()..];
                        let key = &rest[..rest.find('"').unwrap()];
                        // Desktop entries' keys ("NoDisplay") have no dot.
                        if !key.contains('.') {
                            continue;
                        }
                        seen += 1;
                        let Some(knob) = Knob::get(key) else {
                            unknown.push(format!("{}: {key}", path.display()));
                            continue;
                        };
                        if call != ".choice(\"" {
                            continue;
                        }
                        let Kind::Choice(values) = knob.kind else {
                            unknown.push(format!("{}: {key} is not a choice", path.display()));
                            continue;
                        };
                        let mut check = |lit: &str| {
                            compared += 1;
                            if !values.contains(&lit) {
                                strays.push(format!("{}: {key} {lit:?}", path.display()));
                            }
                        };
                        let after = rest[key.len() + 2..].trim_start();
                        if let Some(cmp) = after.strip_prefix("== \"").or_else(|| after.strip_prefix("!= \"")) {
                            check(&cmp[..cmp.find('"').unwrap()]);
                            continue;
                        }
                        // `match s.choice("k") {` or `match (s.choice("k"), x) {`: the string arms.
                        let line = &text[text[..at].rfind('\n').map_or(0, |n| n + 1)..at];
                        let Some(scrutinee) = line.rfind("match ").map(|m| line[m + 6..].trim_start_matches('(')) else { continue };
                        if !scrutinee.chars().all(|c| c.is_alphanumeric() || "._".contains(c)) {
                            continue;
                        }
                        let open = after.find('{').unwrap();
                        let mut depth = 1;
                        for arm in after[open + 1..].lines().skip(1) {
                            if depth == 1 {
                                let mut pat = arm.trim_start().trim_start_matches('(');
                                while let Some(lit) = pat.strip_prefix('"') {
                                    let end = lit.find('"').unwrap();
                                    check(&lit[..end]);
                                    pat = lit[end + 1..].trim_start().strip_prefix('|').unwrap_or("").trim_start();
                                }
                            }
                            depth += arm.matches('{').count() as i32 - arm.matches('}').count() as i32;
                            if depth <= 0 {
                                break;
                            }
                        }
                    }
                }
            }
        }
        assert!(seen > 50, "the scan found the calls ({seen})");
        assert!(compared > 40, "the scan found the compared values ({compared})");
        assert!(unknown.is_empty(), "not in KNOBS: {unknown:?}");
        assert!(strays.is_empty(), "not among the knob's choices: {strays:?}");
    }

    use super::*;

    #[test]
    fn a_renamed_key_gives_its_value_to_the_new_ones_until_written_there() {
        let text = "version = 1\n[pointer]\nspeed = 0.5\nnatural_scroll = true\n[touchpad]\nspeed = -0.25\n";
        let (s, warnings) = Settings::parse(text);
        assert_eq!((s.number("mouse.speed"), s.number("touchpad.speed")), (0.5, -0.25), "what the file sets itself wins");
        assert!(s.flag("mouse.natural_scroll") && s.flag("touchpad.natural_scroll"));
        assert!(!s.is_set("mouse.speed"));
        assert_eq!(warnings.len(), 2, "{warnings:?}");

        let written = edit(text, "mouse.left_handed", Some(Value::Bool(true))).unwrap();
        assert!(!written.contains("[pointer]"), "{written}");
        let (again, warnings) = Settings::parse(&written);
        assert!(warnings.is_empty(), "{warnings:?}");
        for key in ["mouse.speed", "touchpad.speed", "mouse.natural_scroll", "touchpad.natural_scroll"] {
            assert_eq!(again.value(key), s.value(key), "{key} in {written}");
        }
        assert!(again.flag("mouse.left_handed"));
        assert_eq!(edit(&written, "mouse.left_handed", None).unwrap().matches("speed").count(), 2);
    }

    #[test]
    fn combos_compare_by_keys() {
        assert!(same_combo("Mod+Shift+J", "shift+super+j"));
        assert!(same_combo("Mod+Comma", "Mod+comma"));
        assert!(!same_combo("Mod+J", "Mod+Shift+J"));
        assert!(!same_combo("Mod+J", "Mod+K"));
        assert!(same_combo("Hyper+J", "hyper+j"), "unknown modifiers compare as text");
        assert_eq!(Combo::parse("shift+super+j").unwrap().text(), "Mod+Shift+j");
        assert_eq!(Combo::parse("Mod+Ctrl+Alt+Shift+Left").unwrap().text(), "Mod+Ctrl+Alt+Shift+Left");
        assert!(Combo::parse("Mod+").is_none());
    }

    #[test]
    fn binding_edits_keep_the_file() {
        let text = "version = 1\n\n[keys]\nmod = \"alt\"\n\n[keys.bind]\n# my terminal\n\"Mod+Return\" = \"spawn:foot\" # foot\n\"Mod+E\" = \"none\"\n";
        let out = edit_binding(text, "mod+return", Some("spawn:kitty")).unwrap();
        assert!(out.contains("# my terminal\n\"Mod+Return\" = \"spawn:kitty\" # foot\n"), "{out}");
        let out = edit_binding(&out, "Mod+Shift+J", Some("move-column-left")).unwrap();
        let (s, warnings) = Settings::parse(&out);
        assert!(warnings.is_empty(), "{warnings:?}");
        assert_eq!(
            s.bindings,
            [("Mod+Return".to_owned(), "spawn:kitty".to_owned()), ("Mod+E".to_owned(), "none".to_owned()), ("Mod+Shift+J".to_owned(), "move-column-left".to_owned())]
        );
        let out = edit_binding(&out, "Mod+E", None).unwrap();
        let out = edit_binding(&out, "Mod+Return", None).unwrap();
        let out = edit_binding(&out, "Mod+Shift+J", None).unwrap();
        assert_eq!(out, "version = 1\n\n[keys]\nmod = \"alt\"\n");
    }

    #[test]
    fn binding_edits_from_nothing_and_duplicates() {
        let out = edit_binding("", "Mod+Return", Some("spawn:foot")).unwrap();
        assert_eq!(out, "version = 1\n\n[keys.bind]\n\"Mod+Return\" = \"spawn:foot\"\n");
        let out = edit(&out, "keys.mod", Some(Value::Choice("alt"))).unwrap();
        let (s, warnings) = Settings::parse(&out);
        assert!(warnings.is_empty(), "{warnings:?}\n{out}");
        assert_eq!(s.choice("keys.mod"), "alt");
        assert_eq!(s.bindings.len(), 1);
        assert_eq!(edit_binding(&out, "Mod+Return", None).unwrap(), "version = 1\n\n[keys]\nmod = \"alt\"\n");
        let twice = "[keys.bind]\n\"Mod+J\" = \"home\"\n\"mod+j\" = \"overview\"\n";
        let out = edit_binding(twice, "Mod+J", Some("toggle-dock")).unwrap();
        assert_eq!(Settings::parse(&out).0.bindings, [("Mod+J".to_owned(), "toggle-dock".to_owned())]);
        let inline = "[keys]\nbind = { \"Mod+J\" = \"home\" }\n";
        let out = edit_binding(inline, "Mod+K", Some("overview")).unwrap();
        assert_eq!(Settings::parse(&out).0.bindings.len(), 2, "{out}");
    }

    #[test]
    fn reset_keeps_bindings_and_names() {
        let text = "version = 1\n[gesture]\nedge_mm = 5\n[keys]\nmod = \"alt\"\n[keys.bind]\n\"Mod+J\" = \"home\"\n[workspaces]\nnames = [\"메일\"]\n";
        let out = reset_knobs(text).unwrap();
        let (s, _) = Settings::parse(&out);
        assert_eq!(s.number("gesture.edge_mm"), 3.5);
        assert_eq!(s.choice("keys.mod"), "super");
        assert_eq!(s.bindings.len(), 1);
        assert_eq!(s.workspace_names, ["메일"]);
        assert!(!out.contains("gesture"), "{out}");
    }

    #[test]
    fn reads_values_and_falls_back_with_warnings() {
        let text = "version = 1\n[gesture]\nedge_mm = 5\nspring_omega = 99.0\nnope = 1\n[haptics]\nkeys = false\n[display]\nrotation_animation = \"spin\"\n";
        let (s, warnings) = Settings::parse(text);
        assert_eq!(s.number("gesture.edge_mm"), 5.0, "integers are numbers too");
        assert_eq!(s.number("gesture.spring_omega"), 20.0, "out of range: default");
        assert!(!s.flag("haptics.keys"));
        assert_eq!(s.choice("display.rotation_animation"), "none");
        assert_eq!(warnings.len(), 3, "{warnings:?}");
    }

    #[test]
    fn a_grid_count_from_before_only_warns() {
        let (s, warnings) = Settings::parse("version = 1\n[workspaces]\ngrids = 3\ncount = 5\n");
        assert_eq!(s.number("workspaces.count"), 5.0);
        assert_eq!(warnings.len(), 1, "{warnings:?}");
        assert!(warnings[0].contains("workspaces.grids"));
    }

    #[test]
    fn broken_files_and_later_versions() {
        let (s, warnings) = Settings::parse("[gesture\n");
        assert_eq!(s, Settings::default());
        assert_eq!(warnings.len(), 1);
        let (s, warnings) = Settings::parse("version = 2\n[hints]\nhandle = false\n");
        assert!(!s.flag("hints.handle"));
        assert_eq!(warnings.len(), 1);
    }

    #[test]
    fn the_old_preset_key_is_passed_over_quietly() {
        let (_, warnings) = Settings::parse("[keys]\npreset = \"default\"\n");
        assert!(warnings.is_empty(), "{warnings:?}");
    }

    #[test]
    fn key_bindings() {
        let (s, warnings) = Settings::parse("[keys.bind]\n\"Mod+Return\" = \"spawn:foot\"\n\"Mod+E\" = \"none\"\n");
        assert!(warnings.is_empty(), "{warnings:?}");
        assert_eq!(s.bindings, [("Mod+Return".to_owned(), "spawn:foot".to_owned()), ("Mod+E".to_owned(), "none".to_owned())]);
    }

    #[test]
    fn edits_keep_the_rest_of_the_file() {
        let text = "# mine\nversion = 1\n\n[gesture]\n# feels right\nedge_mm = 5\n\n[keys.bind]\n\"Mod+E\" = \"none\"\n";
        let out = edit(text, "gesture.home_mm", Some(Value::Number(60.0))).unwrap();
        assert!(out.contains("# mine") && out.contains("# feels right") && out.contains("home_mm = 60"), "{out}");
        let (s, warnings) = Settings::parse(&out);
        assert!(warnings.is_empty(), "{warnings:?}");
        assert_eq!(s.number("gesture.home_mm"), 60.0);
        assert_eq!(s.bindings.len(), 1);
        let out = edit(&out, "gesture.home_mm", Some(Value::Number(50.0))).unwrap();
        assert!(!out.contains("home_mm"), "the default is taken out: {out}");
        let out = edit("", "haptics.keys", Some(Value::Bool(false))).unwrap();
        assert_eq!(out, "version = 1\n\n[haptics]\nkeys = false\n");
        let out = edit(&out, "haptics.keys", None).unwrap();
        assert_eq!(out, "version = 1\n");
        assert!(schema_json().contains("\"gesture.edge_mm\""));
        let out = edit_workspace_names("version = 1\n", &["메일".into(), "".into(), "코딩".into(), "".into()]).unwrap();
        assert_eq!(Settings::parse(&out).0.workspace_names, ["메일", "", "코딩"]);
        assert_eq!(edit_workspace_names(&out, &[]).unwrap(), "version = 1\n");
    }

    #[test]
    fn edits_keep_inline_tables() {
        let text = "version = 1\ngesture = { edge_mm = 5 }\nworkspaces = { names = [\"메일\"] }\ndock = { pinned = [\"foot\"] }\nbackground = { image = \"/a.png\" }\nkeys = { bind = { \"Mod+E\" = \"none\" } }\n";
        let out = edit(text, "gesture.home_mm", Some(Value::Number(60.0))).unwrap();
        let out = edit_grid_size(&out, 1, Some((3, 5))).unwrap();
        let out = edit_cell_names(&out, 1, &["음악".into()]).unwrap();
        let out = edit_dock_pinned(&out, &["foot".into(), "org.gnome.Calculator".into()]).unwrap();
        let out = edit_background_image(&out, "/b.png").unwrap();
        let out = edit_binding(&out, "Mod+Return", Some("spawn:foot")).unwrap();
        let (s, warnings) = Settings::parse(&out);
        assert!(warnings.is_empty(), "{warnings:?}\n{out}");
        assert_eq!((s.number("gesture.edge_mm"), s.number("gesture.home_mm")), (5.0, 60.0), "{out}");
        assert_eq!(s.workspace_names, ["메일"], "{out}");
        assert_eq!(s.cell_names(1), ["음악"]);
        assert_eq!(s.grid_sizes.get(&2), Some(&(3, 5)));
        assert_eq!(s.dock_pinned, ["foot", "org.gnome.Calculator"]);
        assert!(out.contains("image = \"/b.png\""), "{out}");
        assert_eq!(s.bindings.len(), 2, "{out}");
        assert!(edit("version = 1\ngesture = 5\n", "gesture.home_mm", Some(Value::Number(60.0))).is_err(), "not a table");
    }

    #[test]
    fn other_grids_cell_names() {
        let text = "# mine\nversion = 1\n\n[workspaces]\nnames = [\"메일\"] # first\n";
        let out = edit_cell_names(text, 2, &["음악".into(), "".into(), " 문서 ".into(), "".into()]).unwrap();
        assert!(out.starts_with("# mine\n") && out.contains("names = [\"메일\"] # first"), "{out}");
        let s = Settings::parse(&out).0;
        assert_eq!(s.cell_names(0), ["메일"]);
        assert_eq!(s.cell_names(2), ["음악", "", "문서"]);
        assert!(s.cell_names(1).is_empty());
        assert_eq!(edit_cell_names(&out, 2, &[]).unwrap(), text);
        assert!(edit_cell_names(text, 9, &["x".into()]).is_err());
    }

    #[test]
    fn look_tunes() {
        let (s, warnings) = Settings::parse("[look.glass]\nopacity = 0.3\nblur = 10\nrim = \"bright\"\n[look]\nmine = 1\n");
        assert_eq!(s.look_numbers("glass"), [("opacity".to_owned(), 0.3), ("blur".to_owned(), 10.0)]);
        assert_eq!((s.look_number("glass", "blur"), s.look_tune("glass", "rim"), s.look_tunes("dots")), (Some(10.0), Some(&Turned::Word("bright".into())), &[][..]));
        assert_eq!(warnings.len(), 1, "{warnings:?}");
        let out = edit_look_tune("version = 1\n", "glass", "opacity", Some(Turned::Number(0.30000001))).unwrap();
        assert_eq!(out, "version = 1\n\n[look.glass]\nopacity = 0.3\n");
        let out = edit_look_tune(&out, "glass", "blur", Some(Turned::Number(12.0))).unwrap();
        assert_eq!(Settings::parse(&out).0.look_numbers("glass"), [("opacity".to_owned(), 0.3), ("blur".to_owned(), 12.0)]);
        assert!(out.contains("blur = 12\n"));
        let out = edit_look_tune(&edit_look_tune(&out, "glass", "blur", None).unwrap(), "glass", "opacity", None).unwrap();
        assert_eq!(out, "version = 1\n", "the tables go with their last number");
    }

    #[test]
    fn the_system_tab_and_the_lock_screen_are_each_looks_own() {
        let text = "[appearance]\nlook = \"glass\"\n[panel]\nsystem_style = \"dots\"\n[look.glass]\nsystem = \"cards\"\n[look.paper]\nlock = \"b\"\n";
        let (s, warnings) = Settings::parse(text);
        assert!(warnings.is_empty(), "{warnings:?}");
        assert_eq!((s.choice("panel.system_style"), s.text("lock.style")), ("cards", "e"), "the look's own, and the default where it has none");
        let other = text.replace("look = \"glass\"", "look = \"paper\"");
        let (s, _) = Settings::parse(&other);
        assert_eq!((s.choice("panel.system_style"), s.text("lock.style")), ("dots", "b"), "[panel] system_style is every look's without its own");
        let out = edit(text, "panel.system_style", Some(Value::Choice("follow"))).unwrap();
        assert!(out.contains("[look.glass]\nsystem = \"follow\"\n") && out.contains("system_style = \"dots\""), "written for the look in use, the default too: {out}");
        let out = edit(&out, "lock.style", Some(Value::Text("c"))).unwrap();
        assert_eq!(Settings::parse(&out).0.look_tune("glass", "lock"), Some(&Turned::Word("c".into())));
        let out = edit(&out, "panel.system_style", None).unwrap();
        assert_eq!(Settings::parse(&out).0.choice("panel.system_style"), "dots", "taken back, the look follows the file's");
        assert_eq!(edit("", "lock.style", Some(Value::Text("a"))).map(|t| Settings::parse(&t).0.look_tune("dots", "lock").cloned()), Ok(Some(Turned::Word("a".into()))), "the default look's when none is named");
        let (s, warnings) = Settings::parse("[appearance]\nlook = \"glass\"\n[look.glass]\nsystem = \"pie\"\n");
        assert_eq!((s.choice("panel.system_style"), warnings.len()), ("follow", 1));
    }

    #[test]
    fn control_center_tiles() {
        assert_eq!(Settings::default().control_center_tiles, None);
        let (s, warnings) = Settings::parse("version = 1\n[control_center]\ntiles = [\"lock\", \"wifi\", \"lock\", \"toaster\"]\n");
        assert_eq!(s.control_center_tiles.as_deref(), Some(&["lock".to_owned(), "wifi".to_owned()][..]), "repeats are dropped");
        assert_eq!(warnings.len(), 1, "an unknown tile: {warnings:?}");
        let out = edit_control_center_tiles("version = 1\n", Some(&["airplane".into()])).unwrap();
        assert_eq!(Settings::parse(&out).0.control_center_tiles.as_deref(), Some(&["airplane".to_owned()][..]));
        let out = edit_control_center_tiles(&out, None).unwrap();
        assert!(!out.contains("control_center"), "{out}");
        assert_eq!(Settings::parse(&edit_control_center_tiles("", Some(&[])).unwrap()).0.control_center_tiles.as_deref(), Some(&[][..]), "none shown is a list too");
    }

    #[test]
    fn hidden_apps() {
        let (s, warnings) = Settings::parse("[home]\nhidden = [\"org.gnome.Settings\", \"\", \"org.gnome.Settings\", 3]\n");
        assert_eq!(s.home_hidden, ["org.gnome.Settings"]);
        assert_eq!(warnings.len(), 1, "{warnings:?}");
        assert_eq!(Settings::parse("[home]\nhidden = \"x\"\n").1.len(), 1);
        let out = edit_home_hidden("# mine\nversion = 1\n", &["a".into(), "b".into()]).unwrap();
        assert_eq!(Settings::parse(&out).0.home_hidden, ["a", "b"]);
        assert!(out.starts_with("# mine\n"), "{out}");
        assert_eq!(Settings::parse(&reset_knobs(&out).unwrap()).0.home_hidden, ["a", "b"]);
        let out = edit_home_hidden(&out, &[]).unwrap();
        assert!(!out.contains("home"), "{out}");
    }

    #[test]
    fn pinned_apps() {
        let text = "# mine\nversion = 1\n\n[dock]\n# left to right\npinned = [\"org.gnome.Nautilus\", \" \", \"foot\", \"foot\"] # mine\n\n[workspaces]\nnames = [\"메일\"]\n";
        let (s, warnings) = Settings::parse(text);
        assert!(warnings.is_empty(), "{warnings:?}");
        assert_eq!(s.dock_pinned, ["org.gnome.Nautilus", "foot"], "blanks and repeats are dropped");
        let out = edit_dock_pinned(text, &["foot".into(), "org.gnome.Calculator".into()]).unwrap();
        assert!(out.contains("# mine\n") && out.contains("# left to right\npinned = [\"foot\", \"org.gnome.Calculator\"] # mine\n"), "{out}");
        let (s, _) = Settings::parse(&out);
        assert_eq!(s.dock_pinned, ["foot", "org.gnome.Calculator"]);
        assert_eq!(s.workspace_names, ["메일"]);
        let out = edit_dock_pinned(&out, &[]).unwrap();
        assert!(!out.contains("dock") && out.contains("[workspaces]"), "{out}");
        assert_eq!(edit_dock_pinned("", &["foot".into()]).unwrap(), "version = 1\n\n[dock]\npinned = [\"foot\"]\n");
        assert_eq!(Settings::parse("[dock]\npinned = \"foot\"\n").1.len(), 1);
        assert_eq!(Settings::parse(&reset_knobs("[dock]\npinned = [\"foot\"]\n").unwrap()).0.dock_pinned, ["foot"]);
        assert!(edit_dock_pinned("[dock\n", &[]).is_err(), "a broken file is not written over");
    }

    #[test]
    fn a_screen_shader_is_a_path_and_off_by_default() {
        let (s, warnings) = Settings::parse("[shaders]\nchain = [\"crt/crt\", \"~/paper.frag\"]\n[shaders.values.\"crt/crt\"]\nCURVE = 0.1\nTAPS = 4\n");
        assert!(warnings.is_empty(), "{warnings:?}");
        assert_eq!(s.screen_shaders(), ["crt/crt", "~/paper.frag"]);
        assert_eq!(s.shader_values("crt/crt"), [("CURVE".to_owned(), 0.1), ("TAPS".to_owned(), 4.0)]);
        let (s, _) = Settings::parse("[shaders]\nmarks = [\"org.telegram*\", \"*youtube*\"]\n");
        assert_eq!((s.shader_mark("org.telegram.desktop"), s.shader_mark("Brave-youtube-app"), s.shader_mark("foot")), (1, 2, 0));
        let (s, _) = Settings::parse("[display]\nshader = \"~/crt.frag\"\n");
        assert_eq!(s.screen_shaders(), ["~/crt.frag"], "display.shader alone when there is no chain");
        assert_eq!(Settings::default().display_shader, "");
        let (s, warnings) = Settings::parse("[display]\nshader = \" ~/crt.frag \"\n");
        assert!(warnings.is_empty(), "{warnings:?}");
        assert_eq!(s.display_shader, "~/crt.frag");
        let (s, warnings) = Settings::parse("[display]\nshader = 1\n");
        assert_eq!((s.display_shader.as_str(), warnings.len()), ("", 1));
    }

    #[test]
    fn background_and_empty_cells() {
        let s = Settings::default();
        assert_eq!((s.background_image.as_str(), s.choice("background.fit")), ("", "fill"));
        assert_eq!(s.choice("empty.content"), "cover");
        assert!(s.flag("empty.follow_physical"));
        let text = "version = 1\n\n[background]\n# mine\nimage = \"/a.png\" # here\nfit = \"center\"\n\n[empty]\ncontent = \"cover\"\n";
        let (s, warnings) = Settings::parse(text);
        assert!(warnings.is_empty(), "{warnings:?}");
        assert_eq!((s.background_image.as_str(), s.choice("background.fit"), s.choice("empty.content")), ("/a.png", "center", "cover"));
        let out = edit_background_image(text, "/b.jpg").unwrap();
        assert!(out.contains("# mine\nimage = \"/b.jpg\" # here\n"), "{out}");
        assert_eq!(Settings::parse(&reset_knobs(&out).unwrap()).0.background_image, "/b.jpg");
        let out = edit(&out, "background.fit", None).unwrap();
        let out = edit_background_image(&out, "").unwrap();
        assert!(!out.contains("background"), "{out}");
        assert_eq!(edit_background_image("", "/c.png").unwrap(), "version = 1\n\n[background]\nimage = \"/c.png\"\n");
        assert_eq!(Settings::parse("[background]\nimage = 3\n").1.len(), 1);
    }

    #[test]
    fn the_system_tab_has_four_styles() {
        assert_eq!(Settings::default().choice("panel.system_style"), "follow", "the look says");
        for style in ["follow", "list", "cards", "graphs", "dots"] {
            let (s, warnings) = Settings::parse(&format!("[panel]\nsystem_style = \"{style}\"\n"));
            assert!(warnings.is_empty(), "{warnings:?}");
            assert_eq!(s.choice("panel.system_style"), style);
        }
        let (s, warnings) = Settings::parse("[panel]\nsystem_style = \"pie\"\n");
        assert_eq!((s.choice("panel.system_style"), warnings.len()), ("follow", 1), "anything else follows the look, with a warning");
    }

    #[test]
    fn gesture_bindings() {
        let s = Settings::default();
        assert_eq!(s.choice("gestures.three.left"), "focus-column-right");
        assert_eq!(s.choice("gestures.four.pinch_in"), "overview");
        assert_eq!(s.choice("gestures.three.pinch_out"), "none");
        let text = "version = 1\n\n[gestures]\n# mine\nthree.up = \"overview\" # up\n\n[gestures.four]\nleft = \"spin\"\npinch_out = \"home\"\n";
        let (s, warnings) = Settings::parse(text);
        assert_eq!(warnings.len(), 1, "{warnings:?}");
        assert_eq!(s.choice("gestures.three.up"), "overview");
        assert_eq!(s.choice("gestures.four.left"), "focus-column-right", "unknown actions fall back");
        assert_eq!(s.choice("gestures.four.pinch_out"), "home");
        assert_eq!(Settings::parse("[gestures]\nfive.left = \"home\"\n").1.len(), 1);

        let out = edit(text, "gestures.three.up", Some(Value::Choice("home"))).unwrap();
        assert!(out.contains("# mine\nthree.up = \"home\" # up\n"), "{out}");
        let out = edit(&out, "gestures.three.pinch_in", Some(Value::Choice("toggle-keyboard"))).unwrap();
        let out = edit(&out, "gestures.four.pinch_out", None).unwrap();
        let (s, _) = Settings::parse(&out);
        assert_eq!(s.choice("gestures.three.up"), "home");
        assert_eq!(s.choice("gestures.three.pinch_in"), "toggle-keyboard");
        assert_eq!(s.choice("gestures.four.pinch_out"), "none");
        assert!(out.contains("[gestures.four]\nleft = \"spin\"\n"), "{out}");
        let out = edit(&out, "gestures.four.left", None).unwrap();
        assert!(!out.contains("four"), "an emptied table goes: {out}");

        let out = edit("", "gestures.four.up", Some(Value::Choice("home"))).unwrap();
        assert_eq!(out, "version = 1\n\n[gestures]\nfour.up = \"home\"\n");
        let out = edit(&out, "gestures.three.down", Some(Value::Choice("notifications"))).unwrap();
        assert_eq!(out, "version = 1\n\n[gestures]\nfour.up = \"home\"\nthree.down = \"notifications\"\n");
        let out = edit(&out, "gestures.four.up", Some(Value::Choice("overview"))).unwrap();
        assert_eq!(out, "version = 1\n\n[gestures]\nthree.down = \"notifications\"\n", "the default is taken out");
        assert_eq!(edit(&out, "gestures.three.down", None).unwrap(), "version = 1\n");
        assert!(schema_json().contains("\"gestures.four.pinch_in\""));
        assert!(schema_markdown().contains("`gestures.three.left`"));
    }

    #[test]
    fn words_in_either_language() {
        use subline_i18n::{Lang, with_lang};
        let screenshot = Action::get("screenshot").unwrap();
        let edge = Knob::get("gesture.edge_mm").unwrap();
        let out_of_range = || Settings::parse("[gesture]\nedge_mm = 9.5\n").1;
        with_lang(Lang::Ko, || {
            assert_eq!(screenshot.label(), "화면 캡처");
            assert_eq!((edge.title(), edge.unit.text()), ("엣지 폭".to_owned(), "mm".to_owned()));
            assert_eq!(out_of_range(), ["gesture.edge_mm: 9.5는 2~8 밖입니다, 기본값을 씁니다"]);
            assert_eq!(Unit::Count.text(), "개");
        });
        with_lang(Lang::En, || {
            assert_eq!(screenshot.label(), "Screen capture");
            assert_eq!(edge.title(), "Edge Width");
            assert_eq!(out_of_range(), ["gesture.edge_mm: 9.5 is outside 2–8, using the default"]);
            assert_eq!(Unit::Count.text(), "");
        });
    }

    #[test]
    fn gestures_take_the_actions_marked_for_them() {
        assert_eq!(GESTURE_ACTIONS[0], "none");
        let marked: Vec<&str> = ACTIONS.iter().filter(|a| a.gesture).map(|a| a.name).collect();
        assert_eq!(GESTURE_ACTIONS[1..], marked);
        assert!(Action::get("screenshot").is_some_and(|a| !a.gesture));
        for (i, a) in ACTIONS.iter().enumerate() {
            assert!(ACTIONS[i + 1..].iter().all(|b| b.name != a.name), "{} twice", a.name);
        }
    }

    #[test]
    fn the_overview_zoom_stays_in_its_range() {
        assert_eq!(Settings::default().number("overview.zoom"), 0.5);
        assert!(Settings::default().flag("overview.esc"), "Esc leaves the overview unless told not to");
        assert!(!Settings::default().flag("overview.list"), "the list is off unless asked for");
        assert!(Settings::default().flag("overview.labels"), "the labels show unless turned off");
        assert_eq!(Settings::default().number("overview.label_size"), 1.0);
        assert!(!Settings::default().flag("overview.fit"), "two stages unless asked for one");
        assert_eq!(Settings::default().number("overview.whole_zoom"), 0.25);
        assert_eq!(Settings::default().number("overview.gap"), 0.02);
        let (s, warnings) = Settings::parse("[overview]\ngap = 0\nfit = false\n");
        assert!(warnings.is_empty(), "{warnings:?}");
        assert_eq!((s.number("overview.gap"), s.flag("overview.fit")), (0.0, false));
        let (s, warnings) = Settings::parse("[overview]\ngap = 0.2\n");
        assert_eq!((s.number("overview.gap"), warnings.len()), (0.02, 1));
        let (s, warnings) = Settings::parse("[overview]\nzoom = 0.3\n");
        assert!(warnings.is_empty(), "{warnings:?}");
        assert_eq!(s.number("overview.zoom"), 0.3);
        let (s, warnings) = Settings::parse("[overview]\nzoom = 0.99\n");
        assert!(warnings.is_empty(), "{warnings:?}");
        assert_eq!(s.number("overview.zoom"), 0.99);
        let (s, warnings) = Settings::parse("[overview]\nzoom = 0.1\n");
        assert_eq!((s.number("overview.zoom"), warnings.len()), (0.5, 1));
    }

    #[test]
    fn workspace_knobs_live_beside_the_names() {
        let s = Settings::default();
        assert_eq!(s.choice("workspaces.mode"), "grid");
        assert_eq!(s.number("workspaces.count"), 3.0);
        assert_eq!(s.number("workspaces.columns"), 3.0);
        assert_eq!(s.number("workspaces.default"), 2.0);
        assert_eq!(s.choice("workspaces.start"), "default");
        let text = "version = 1\n\n[workspaces]\nnames = [\"메일\"]\nmode = \"dynamic\"\ncount = 12\n";
        let (s, warnings) = Settings::parse(text);
        assert_eq!(warnings.len(), 1, "{warnings:?}");
        assert_eq!(s.choice("workspaces.mode"), "dynamic");
        assert_eq!(s.number("workspaces.count"), 3.0);
        assert_eq!(s.workspace_names, ["메일"]);
        let out = edit(text, "workspaces.count", Some(Value::Number(5.0))).unwrap();
        let out = edit(&out, "workspaces.mode", None).unwrap();
        assert!(out.contains("names = [\"메일\"]\ncount = 5\n"), "{out}");
        let out = edit_workspace_names(&out, &[]).unwrap();
        assert_eq!(out, "version = 1\n\n[workspaces]\ncount = 5\n", "the knobs stay without names");
        let out = edit(&out, "workspaces.count", None).unwrap();
        assert_eq!(out, "version = 1\n");
        let (s, warnings) = Settings::parse("[workspaces]\ncount = 4\ncolumns = 8\n");
        assert_eq!((s.number("workspaces.count"), s.number("workspaces.columns"), warnings.len()), (5.0, 9.0, 2), "a grid is odd: even rounds up");
        let (s, warnings) = Settings::parse("[workspaces]\nmode = \"fixed\"\ncount = 4\ncolumns = 2\n");
        assert!(warnings.is_empty(), "{warnings:?}");
        assert_eq!(s.number("workspaces.count"), 4.0, "a fixed count is free");
        let out = reset_knobs("[workspaces]\nnames = [\"메일\"]\nstart = \"last\"\n").unwrap();
        assert_eq!(Settings::parse(&out).0.workspace_names, ["메일"]);
        assert!(!out.contains("start"), "{out}");
    }

    #[test]
    fn grids_have_their_own_sizes() {
        let text = "[workspaces]\ncount = 3\ncolumns = 5\nsize_2 = \"5x3\"\nsize_3 = \"4X1\"\nsize_4 = \"big\"\nsize_5 = \"11x3\"\nsize_6 = 3\n";
        let (s, warnings) = Settings::parse(text);
        assert_eq!(warnings.len(), 4, "{warnings:?}");
        assert_eq!(s.grid_size(0), (3, 5), "grid 1 has the global size");
        assert_eq!(s.grid_size(1), (3, 5));
        assert_eq!(s.grid_size(2), (1, 5), "an even count rounds up");
        assert_eq!(s.grid_size(3), (3, 5), "what cannot be read is the global size");
        assert_eq!(s.grid_size(4), (3, 5));
        assert_eq!(s.grid_size(5), (3, 5));
        assert_eq!(parse_grid_size(" 7 × 9 "), Some((9, 7)));
        assert_eq!(parse_grid_size("0x3"), None);

        let out = edit_grid_size("[workspaces]\nnames = [\"메일\"]\n", 0, Some((5, 3))).unwrap();
        assert_eq!(out, "version = 1\n[workspaces]\nnames = [\"메일\"]\nsize_1 = \"3x5\"\n");
        let (s, warnings) = Settings::parse(&out);
        assert!(warnings.is_empty(), "{warnings:?}");
        assert_eq!((s.grid_size(0), s.grid_size(1)), ((5, 3), (3, 3)));
        let out = edit_grid_size(&out, 0, None).unwrap();
        assert_eq!(out, "version = 1\n[workspaces]\nnames = [\"메일\"]\n");
        assert_eq!(edit_grid_size(&edit_grid_size("", 8, Some((1, 1))).unwrap(), 8, None).unwrap(), "version = 1\n");
        assert!(edit_grid_size("", 9, None).is_err());
    }

    #[test]
    fn set_takes_only_values_of_the_knobs_kind() {
        let mut s = Settings::default();
        s.set("keyboard.preview", Value::Bool(true));
        s.set("keyboard.long_press", Value::Number(1.0));
        s.set("no.such", Value::Bool(true));
        assert!(s.flag("keyboard.preview"));
        assert!(s.flag("keyboard.long_press"));
        assert!(s.is_set("keyboard.preview") && !s.is_set("keyboard.long_press"));
    }

    #[test]
    fn a_knob_is_set_only_by_a_usable_value() {
        let (s, _) = Settings::parse("[display]\nscale = 2.0\n");
        assert!(s.is_set("display.scale"), "even at the default");
        let (s, _) = Settings::parse("[display]\nscale = 9.0\n");
        assert!(!s.is_set("display.scale"));
        let (s, _) = Settings::parse("[display]\nscale = 0.5\n");
        assert_eq!((s.is_set("display.scale"), s.number("display.scale")), (true, 0.5), "below 1 holds more");
        let (s, _) = Settings::parse("[display]\nscale = 0.4\n");
        assert!(!s.is_set("display.scale"));
        assert_ne!(Settings::parse("[display]\nscale = 2.0\n").0, Settings::default(), "a removed value is a change");
        assert!(!Settings::default().is_set("display.scale"));
    }

    #[test]
    fn every_default_is_in_range() {
        let (s, warnings) = Settings::parse("");
        assert!(warnings.is_empty());
        for knob in KNOBS {
            if let (Kind::Number { min, max }, Value::Number(v)) = (knob.kind, knob.default) {
                assert!((min..=max).contains(&v), "{}", knob.key);
            }
        }
        assert!(schema_markdown().contains("`gesture.edge_mm`"));
        let _ = s;
    }

    #[test]
    fn accent_and_focus_colours() {
        let s = Settings::default();
        assert_eq!(s.accent(), [0x35, 0x84, 0xe4]);
        assert_eq!(s.focus_border_color(), s.accent());
        assert!(s.flag("focus.highlight") && s.flag("focus.border") && !s.flag("focus.dim"));
        assert_eq!(s.number("focus.dim_strength"), 0.15);

        let (s, warnings) = Settings::parse("[appearance]\naccent = \"green\"\n");
        assert!(warnings.is_empty());
        assert_eq!((s.accent(), s.accent_name()), ([0x3a, 0x94, 0x4a], "green"));
        assert_eq!(s.focus_border_color(), [0x3a, 0x94, 0x4a], "the border follows the accent");

        let (s, warnings) = Settings::parse("[appearance]\naccent = \"custom\"\naccent_color = \"#E01B24\"\n[focus]\nborder_color = \"custom\"\nborder_custom = \"#00ff00\"\n");
        assert!(warnings.is_empty(), "{warnings:?}");
        assert_eq!((s.accent(), s.accent_name()), ([0xe0, 0x1b, 0x24], "red"), "a custom accent is told as the nearest named one");
        assert_eq!(s.focus_border_color(), [0, 0xff, 0]);

        let (s, warnings) = Settings::parse("[focus]\nborder_custom = \"green\"\ndim_strength = 2\n");
        assert_eq!(warnings.len(), 2);
        assert_eq!(s.color("focus.border_custom"), [0x35, 0x84, 0xe4]);

        let out = edit("", "focus.border_custom", Some(Value::Color([0x12, 0xab, 0xff]))).unwrap();
        assert_eq!(out, "version = 1\n\n[focus]\nborder_custom = \"#12abff\"\n");
        assert_eq!(Settings::parse(&out).0.color("focus.border_custom"), [0x12, 0xab, 0xff]);
        assert!(schema_json().contains("\"color\""));
    }
}
