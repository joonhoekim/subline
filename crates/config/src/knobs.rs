//! The settings table: every knob with its kind, default, range, unit and words.

use std::collections::BTreeSet;

use subline_gesture::{Config, Edge, EdgeZone, PadConfig, Zone};
use subline_i18n::tr;

use crate::*;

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
    /// Lines of text a second, a line taken as 20 logical pixels.
    LinesPerSecond,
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
            Unit::LinesPerSecond => tr!("unit-lines-per-second"),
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

pub(crate) const fn number(
    key: &'static str,
    title: fn() -> String,
    default: f64,
    min: f64,
    max: f64,
    unit: Unit,
    about: fn() -> String,
) -> Knob {
    Knob {
        key,
        title,
        kind: Kind::Number { min, max },
        default: Value::Number(default),
        unit,
        about,
    }
}

pub(crate) const fn flag(
    key: &'static str,
    title: fn() -> String,
    default: bool,
    about: fn() -> String,
) -> Knob {
    Knob {
        key,
        title,
        kind: Kind::Bool,
        default: Value::Bool(default),
        unit: Unit::Plain,
        about,
    }
}

pub(crate) const fn choice(
    key: &'static str,
    title: fn() -> String,
    choices: &'static [&'static str],
    default: &'static str,
    about: fn() -> String,
) -> Knob {
    Knob {
        key,
        title,
        kind: Kind::Choice(choices),
        default: Value::Choice(default),
        unit: Unit::Plain,
        about,
    }
}

pub(crate) const fn gesture(
    key: &'static str,
    title: fn() -> String,
    default: &'static str,
    about: fn() -> String,
) -> Knob {
    choice(key, title, GESTURE_ACTIONS, default, about)
}

pub(crate) const fn text(
    key: &'static str,
    title: fn() -> String,
    default: &'static str,
    about: fn() -> String,
) -> Knob {
    Knob {
        key,
        title,
        kind: Kind::Text,
        default: Value::Text(default),
        unit: Unit::Plain,
        about,
    }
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

pub(crate) const fn color(
    key: &'static str,
    title: fn() -> String,
    default: [u8; 3],
    about: fn() -> String,
) -> Knob {
    Knob {
        key,
        title,
        kind: Kind::Color,
        default: Value::Color(default),
        unit: Unit::Plain,
        about,
    }
}

/// Knobs each look keeps a value of its own of, as `[look.<name>] <tune>`: the knob reads the
/// value of the look `appearance.look` names, and the knob's own key (`[panel] system_style`)
/// is the value of every look without one.
pub const PER_LOOK: [(&str, &str); 3] = [
    ("panel.system_style", "system"),
    ("lock.style", "lock"),
    ("keyboard.skin", "keyboard"),
];

/// A value turned in a look.
#[derive(Debug, Clone, PartialEq)]
pub enum Turned {
    Number(f64),
    Word(String),
}

/// The named accent colours, libadwaita's, in its order; `appearance.accent` picks one or `custom`.
pub(crate) static ACCENTS: &[(&str, [u8; 3])] = &[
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
pub(crate) const CLASS_SOUNDS: [&str; 9] = [
    "pack",
    "none",
    "letter",
    "space",
    "enter",
    "backspace",
    "modifier",
    "layer",
    "other",
];

const RECOGNIZER: Config = Config::DEFAULT;

const fn splits(edge: Edge) -> (f64, f64) {
    RECOGNIZER.zones.0[edge as usize]
}

#[rustfmt::skip]
pub static KNOBS: &[Knob] = &[
    number("gesture.edge_mm", || tr!("setting-gesture-edge-mm"), RECOGNIZER.edge_mm, 2.0, 8.0, Unit::Mm, || tr!("setting-gesture-edge-mm-about")),
    number("gesture.decision_window_ms", || tr!("setting-gesture-decision-window-ms"), RECOGNIZER.decision_window_us as f64 / 1000.0, 20.0, 200.0, Unit::Ms, || tr!("setting-gesture-decision-window-ms-about")),
    number("gesture.move_threshold_mm", || tr!("setting-gesture-move-threshold-mm"), RECOGNIZER.move_threshold_mm, 1.0, 10.0, Unit::Mm, || tr!("setting-gesture-move-threshold-mm-about")),
    number("gesture.pinch_mm", || tr!("setting-gesture-pinch-mm"), RECOGNIZER.pinch_threshold_mm, 1.0, 10.0, Unit::Mm, || tr!("setting-gesture-pinch-mm-about")),
    number("gesture.spring_omega", || tr!("setting-gesture-spring-omega"), RECOGNIZER.spring_omega, 8.0, 40.0, Unit::PerSecond, || tr!("setting-gesture-spring-omega-about")),
    number("gesture.spring_damping", || tr!("setting-gesture-spring-damping"), 1.0, 0.5, 1.0, Unit::Plain, || tr!("setting-gesture-spring-damping-about")),
    number("gesture.zoom_settle_px", || tr!("setting-gesture-zoom-settle-px"), 1.5, 0.25, 8.0, Unit::Pixels, || tr!("setting-gesture-zoom-settle-px-about")),
    number("gesture.zoom_quicken_px", || tr!("setting-gesture-zoom-quicken-px"), 24.0, 0.0, 200.0, Unit::Pixels, || tr!("setting-gesture-zoom-quicken-px-about")),
    number("gesture.zoom_quicken", || tr!("setting-gesture-zoom-quicken"), 3.0, 1.0, 8.0, Unit::Times, || tr!("setting-gesture-zoom-quicken-about")),
    number("gesture.projection_decel_s", || tr!("setting-gesture-projection-decel-s"), RECOGNIZER.projection_decel_s, 0.1, 1.0, Unit::Seconds, || tr!("setting-gesture-projection-decel-s-about")),
    number("gesture.commit_fraction", || tr!("setting-gesture-commit-fraction"), RECOGNIZER.commit_fraction, 0.2, 0.8, Unit::Fraction, || tr!("setting-gesture-commit-fraction-about")),
    number("gesture.commit_mm", || tr!("setting-gesture-commit-mm"), RECOGNIZER.commit_mm, 10.0, 150.0, Unit::Mm, || tr!("setting-gesture-commit-mm-about")),
    number("gesture.menu_grow", || tr!("setting-gesture-menu-grow"), 0.85, 0.5, 1.0, Unit::Fraction, || tr!("setting-gesture-menu-grow-about")),
    number("gesture.switcher_grow", || tr!("setting-gesture-switcher-grow"), 0.94, 0.5, 1.0, Unit::Fraction, || tr!("setting-gesture-switcher-grow-about")),
    number("gesture.window_grow", || tr!("setting-gesture-window-grow"), 0.94, 0.5, 1.0, Unit::Fraction, || tr!("setting-gesture-window-grow-about")),
    number("gesture.dock_mm", || tr!("setting-gesture-dock-mm"), RECOGNIZER.dock_threshold_mm, 10.0, 60.0, Unit::Mm, || tr!("setting-gesture-dock-mm-about")),
    flag("gesture.bottom_overview", || tr!("setting-gesture-bottom-overview"), RECOGNIZER.bottom_overview, || tr!("setting-gesture-bottom-overview-about")),
    number("gesture.home_mm", || tr!("setting-gesture-home-mm"), RECOGNIZER.home_mm, 20.0, 100.0, Unit::Mm, || tr!("setting-gesture-home-mm-about")),
    number("gesture.flick_mm_s", || tr!("setting-gesture-flick-mm-s"), RECOGNIZER.edge_flick_mm_s, 100.0, 1000.0, Unit::MmPerSecond, || tr!("setting-gesture-flick-mm-s-about")),
    text("edges.top.left", || tr!("setting-edges-top-left"), "overview", || tr!("setting-edges-zone-about")),
    text("edges.top.center", || tr!("setting-edges-top-center"), "notifications", || tr!("setting-edges-zone-about")),
    text("edges.top.right", || tr!("setting-edges-top-right"), "control-center", || tr!("setting-edges-zone-about")),
    text("edges.bottom.left", || tr!("setting-edges-bottom-left"), "home", || tr!("setting-edges-zone-about")),
    text("edges.bottom.center", || tr!("setting-edges-bottom-center"), "home", || tr!("setting-edges-zone-about")),
    text("edges.bottom.right", || tr!("setting-edges-bottom-right"), "home", || tr!("setting-edges-zone-about")),
    text("edges.left.top", || tr!("setting-edges-left-top"), "none", || tr!("setting-edges-zone-about")),
    text("edges.left.center", || tr!("setting-edges-left-center"), "none", || tr!("setting-edges-zone-about")),
    text("edges.left.bottom", || tr!("setting-edges-left-bottom"), "none", || tr!("setting-edges-zone-about")),
    text("edges.right.top", || tr!("setting-edges-right-top"), "none", || tr!("setting-edges-zone-about")),
    text("edges.right.center", || tr!("setting-edges-right-center"), "none", || tr!("setting-edges-zone-about")),
    text("edges.right.bottom", || tr!("setting-edges-right-bottom"), "toggle-keyboard", || tr!("setting-edges-zone-about")),
    number("edges.top.left_end", || tr!("setting-edges-top-left-end"), splits(Edge::Top).0, 0.0, 1.0, Unit::Fraction, || tr!("setting-edges-top-left-end-about")),
    number("edges.top.right_start", || tr!("setting-edges-top-right-start"), splits(Edge::Top).1, 0.0, 1.0, Unit::Fraction, || tr!("setting-edges-top-right-start-about")),
    number("edges.bottom.left_end", || tr!("setting-edges-bottom-left-end"), splits(Edge::Bottom).0, 0.0, 1.0, Unit::Fraction, || tr!("setting-edges-bottom-left-end-about")),
    number("edges.bottom.right_start", || tr!("setting-edges-bottom-right-start"), splits(Edge::Bottom).1, 0.0, 1.0, Unit::Fraction, || tr!("setting-edges-bottom-right-start-about")),
    number("edges.left.top_end", || tr!("setting-edges-left-top-end"), splits(Edge::Left).0, 0.0, 1.0, Unit::Fraction, || tr!("setting-edges-left-top-end-about")),
    number("edges.left.bottom_start", || tr!("setting-edges-left-bottom-start"), splits(Edge::Left).1, 0.0, 1.0, Unit::Fraction, || tr!("setting-edges-left-bottom-start-about")),
    number("edges.right.top_end", || tr!("setting-edges-right-top-end"), splits(Edge::Right).0, 0.0, 1.0, Unit::Fraction, || tr!("setting-edges-right-top-end-about")),
    number("edges.right.bottom_start", || tr!("setting-edges-right-bottom-start"), splits(Edge::Right).1, 0.0, 1.0, Unit::Fraction, || tr!("setting-edges-right-bottom-start-about")),
    number("gesture.keyboard_mm", || tr!("setting-gesture-keyboard-mm"), RECOGNIZER.keyboard_mm, 4.0, 30.0, Unit::Mm, || tr!("setting-gesture-keyboard-mm-about")),
    gesture("gestures.three.left", || tr!("setting-gestures-three-left"), "focus-right", || tr!("setting-gestures-three-left-about")),
    gesture("gestures.three.right", || tr!("setting-gestures-three-right"), "focus-left", || tr!("setting-gestures-three-right-about")),
    gesture("gestures.three.up", || tr!("setting-gestures-three-up"), "focus-down", || tr!("setting-gestures-three-up-about")),
    gesture("gestures.three.down", || tr!("setting-gestures-three-down"), "focus-up", || tr!("setting-gestures-three-down-about")),
    gesture("gestures.three.pinch_in", || tr!("setting-gestures-three-pinch-in"), "none", || tr!("setting-gestures-three-pinch-in-about")),
    gesture("gestures.three.pinch_out", || tr!("setting-gestures-three-pinch-out"), "none", || tr!("setting-gestures-three-pinch-out-about")),
    gesture("gestures.four.left", || tr!("setting-gestures-four-left"), "focus-right", || tr!("setting-gestures-four-left-about")),
    gesture("gestures.four.right", || tr!("setting-gestures-four-right"), "focus-left", || tr!("setting-gestures-four-right-about")),
    gesture("gestures.four.up", || tr!("setting-gestures-four-up"), "overview", || tr!("setting-gestures-four-up-about")),
    gesture("gestures.four.down", || tr!("setting-gestures-four-down"), "focus-up", || tr!("setting-gestures-four-down-about")),
    gesture("gestures.four.pinch_in", || tr!("setting-gestures-four-pinch-in"), "overview", || tr!("setting-gestures-four-pinch-in-about")),
    gesture("gestures.four.pinch_out", || tr!("setting-gestures-four-pinch-out"), "maximize-tile", || tr!("setting-gestures-four-pinch-out-about")),
    flag("haptics.enabled", || tr!("setting-haptics-enabled"), true, || tr!("setting-haptics-enabled-about")),
    flag("haptics.keys", || tr!("setting-haptics-keys"), true, || tr!("setting-haptics-keys-about")),
    flag("keyboard.sound", || tr!("setting-keyboard-sound"), false, || tr!("setting-keyboard-sound-about")),
    number("keyboard.sound_volume", || tr!("setting-keyboard-sound-volume"), 0.6, 0.0, 1.0, Unit::Fraction, || tr!("setting-keyboard-sound-volume-about")),
    text("keyboard.sound_pack", || tr!("setting-keyboard-sound-pack"), "soft", || tr!("setting-keyboard-sound-pack-about")),
    choice("keyboard.sound_letter", || tr!("setting-keyboard-sound-letter"), &CLASS_SOUNDS, "pack", || tr!("setting-keyboard-sound-class-about")),
    number("keyboard.sound_letter_volume", || tr!("setting-keyboard-sound-letter-volume"), 1.0, 0.0, 1.0, Unit::Fraction, || tr!("setting-keyboard-sound-class-volume-about")),
    choice("keyboard.sound_space", || tr!("setting-keyboard-sound-space"), &CLASS_SOUNDS, "pack", || tr!("setting-keyboard-sound-class-about")),
    number("keyboard.sound_space_volume", || tr!("setting-keyboard-sound-space-volume"), 1.0, 0.0, 1.0, Unit::Fraction, || tr!("setting-keyboard-sound-class-volume-about")),
    choice("keyboard.sound_enter", || tr!("setting-keyboard-sound-enter"), &CLASS_SOUNDS, "pack", || tr!("setting-keyboard-sound-class-about")),
    number("keyboard.sound_enter_volume", || tr!("setting-keyboard-sound-enter-volume"), 1.0, 0.0, 1.0, Unit::Fraction, || tr!("setting-keyboard-sound-class-volume-about")),
    choice("keyboard.sound_backspace", || tr!("setting-keyboard-sound-backspace"), &CLASS_SOUNDS, "pack", || tr!("setting-keyboard-sound-class-about")),
    number("keyboard.sound_backspace_volume", || tr!("setting-keyboard-sound-backspace-volume"), 1.0, 0.0, 1.0, Unit::Fraction, || tr!("setting-keyboard-sound-class-volume-about")),
    choice("keyboard.sound_modifier", || tr!("setting-keyboard-sound-modifier"), &CLASS_SOUNDS, "pack", || tr!("setting-keyboard-sound-class-about")),
    number("keyboard.sound_modifier_volume", || tr!("setting-keyboard-sound-modifier-volume"), 1.0, 0.0, 1.0, Unit::Fraction, || tr!("setting-keyboard-sound-class-volume-about")),
    choice("keyboard.sound_layer", || tr!("setting-keyboard-sound-layer"), &CLASS_SOUNDS, "pack", || tr!("setting-keyboard-sound-class-about")),
    number("keyboard.sound_layer_volume", || tr!("setting-keyboard-sound-layer-volume"), 1.0, 0.0, 1.0, Unit::Fraction, || tr!("setting-keyboard-sound-class-volume-about")),
    choice("keyboard.sound_other", || tr!("setting-keyboard-sound-other"), &CLASS_SOUNDS, "pack", || tr!("setting-keyboard-sound-class-about")),
    number("keyboard.sound_other_volume", || tr!("setting-keyboard-sound-other-volume"), 1.0, 0.0, 1.0, Unit::Fraction, || tr!("setting-keyboard-sound-class-volume-about")),
    number("haptics.strength", || tr!("setting-haptics-strength"), 1.0, 0.0, 1.0, Unit::Fraction, || tr!("setting-haptics-strength-about")),
    number("haptics.key_strength", || tr!("setting-haptics-key-strength"), 0.56, 0.0, 1.0, Unit::Fraction, || tr!("setting-haptics-key-strength-about")),
    flag("sound.volume_feedback", || tr!("setting-sound-volume-feedback"), true, || tr!("setting-sound-volume-feedback-about")),
    choice("display.auto_rotate", || tr!("setting-display-auto-rotate"), &["tablet", "always", "never"], "tablet", || tr!("setting-display-auto-rotate-about")),
    choice("display.rotation_animation", || tr!("setting-display-rotation-animation"), &["none", "turn"], "none", || tr!("setting-display-rotation-animation-about")),
    flag("shaders.on", || tr!("setting-shaders-on"), true, || tr!("setting-shaders-on-about")),
    flag("display.shader_lock", || tr!("setting-display-shader-lock"), false, || tr!("setting-display-shader-lock-about")),
    flag("display.vrr", || tr!("setting-display-vrr"), false, || tr!("setting-display-vrr-about")),
    flag("display.vrr_pen", || tr!("setting-display-vrr-pen"), false, || tr!("setting-display-vrr-pen-about")),
    flag("display.late_latch", || tr!("setting-display-late-latch"), true, || tr!("setting-display-late-latch-about")),
    flag("display.late_frame_callbacks", || tr!("setting-display-late-frame-callbacks"), false, || tr!("setting-display-late-frame-callbacks-about")),
    flag("display.sharp_scaling", || tr!("setting-display-sharp-scaling"), true, || tr!("setting-display-sharp-scaling-about")),
    number("display.scale", || tr!("setting-display-scale"), 2.0, 0.5, 3.0, Unit::Times, || tr!("setting-display-scale-about")),
    choice("mouse.accel_profile", || tr!("setting-mouse-accel-profile"), &["adaptive", "flat"], "adaptive", || tr!("setting-mouse-accel-profile-about")),
    number("mouse.speed", || tr!("setting-mouse-speed"), 0.0, -1.0, 1.0, Unit::Plain, || tr!("setting-mouse-speed-about")),
    flag("mouse.natural_scroll", || tr!("setting-mouse-natural-scroll"), false, || tr!("setting-mouse-natural-scroll-about")),
    flag("mouse.left_handed", || tr!("setting-mouse-left-handed"), false, || tr!("setting-mouse-left-handed-about")),
    number("mouse.scroll_factor", || tr!("setting-mouse-scroll-factor"), 1.0, 0.1, 5.0, Unit::Times, || tr!("setting-mouse-scroll-factor-about")),
    flag("mouse.middle_pan", || tr!("setting-mouse-middle-pan"), false, || tr!("setting-mouse-middle-pan-about")),
    choice("touchpad.accel_profile", || tr!("setting-touchpad-accel-profile"), &["adaptive", "flat"], "adaptive", || tr!("setting-touchpad-accel-profile-about")),
    number("touchpad.speed", || tr!("setting-touchpad-speed"), 0.0, -1.0, 1.0, Unit::Plain, || tr!("setting-touchpad-speed-about")),
    flag("touchpad.natural_scroll", || tr!("setting-touchpad-natural-scroll"), true, || tr!("setting-touchpad-natural-scroll-about")),
    flag("touchpad.left_handed", || tr!("setting-touchpad-left-handed"), false, || tr!("setting-touchpad-left-handed-about")),
    number("touchpad.scroll_factor", || tr!("setting-touchpad-scroll-factor"), 1.0, 0.1, 5.0, Unit::Times, || tr!("setting-touchpad-scroll-factor-about")),
    flag("touchpad.tap", || tr!("setting-touchpad-tap"), true, || tr!("setting-touchpad-tap-about")),
    number("touchpad.gesture_distance", || tr!("setting-touchpad-gesture-distance"), PadConfig::DEFAULT.distance, 100.0, 2000.0, Unit::Plain, || tr!("setting-touchpad-gesture-distance-about")),
    flag("touchpad.tap_drag", || tr!("setting-touchpad-tap-drag"), true, || tr!("setting-touchpad-tap-drag-about")),
    choice("touchpad.click_method", || tr!("setting-touchpad-click-method"), &["default", "button_areas", "clickfinger"], "default", || tr!("setting-touchpad-click-method-about")),
    flag("touchpad.disable_while_typing", || tr!("setting-touchpad-disable-while-typing"), true, || tr!("setting-touchpad-disable-while-typing-about")),
    choice("touchpad.scroll_method", || tr!("setting-touchpad-scroll-method"), &["two_finger", "edge"], "two_finger", || tr!("setting-touchpad-scroll-method-about")),
    flag("touchpad.edge_continue", || tr!("setting-touchpad-edge-continue"), false, || tr!("setting-touchpad-edge-continue-about")),
    number("touchpad.edge_continue_lines_s", || tr!("setting-touchpad-edge-continue-lines-s"), 2.0, 0.5, 20.0, Unit::LinesPerSecond, || tr!("setting-touchpad-edge-continue-lines-s-about")),
    number("touchpad.edge_continue_zone_mm", || tr!("setting-touchpad-edge-continue-zone-mm"), 4.0, 1.0, 15.0, Unit::Mm, || tr!("setting-touchpad-edge-continue-zone-mm-about")),
    number("touchpad.edge_continue_wait_ms", || tr!("setting-touchpad-edge-continue-wait-ms"), 250.0, 50.0, 1500.0, Unit::Ms, || tr!("setting-touchpad-edge-continue-wait-ms-about")),
    number("touchpad.edge_continue_hold_mm", || tr!("setting-touchpad-edge-continue-hold-mm"), 1.5, 0.6, 5.0, Unit::Mm, || tr!("setting-touchpad-edge-continue-hold-mm-about")),
    number("pen.pressure", || tr!("setting-pen-pressure"), 0.0, -1.0, 1.0, Unit::Plain, || tr!("setting-pen-pressure-about")),
    choice("pen.button", || tr!("setting-pen-button"), PEN_BUTTONS, "right", || tr!("setting-pen-button-about")),
    choice("pen.button2", || tr!("setting-pen-button2"), PEN_BUTTONS, "middle", || tr!("setting-pen-button-about")),
    flag("pen.hide_cursor", || tr!("setting-pen-hide-cursor"), false, || tr!("setting-pen-hide-cursor-about")),
    number("display.idle_off_min", || tr!("setting-display-idle-off-min"), 5.0, 0.0, 60.0, Unit::Minutes, || tr!("setting-display-idle-off-min-about")),
    number("display.dim_after", || tr!("setting-display-dim-after"), 30.0, 0.0, 120.0, Unit::Seconds, || tr!("setting-display-dim-after-about")),
    flag("display.auto_brightness", || tr!("setting-display-auto-brightness"), false, || tr!("setting-display-auto-brightness-about")),
    flag("night.enabled", || tr!("setting-night-enabled"), false, || tr!("setting-night-enabled-about")),
    choice("night.schedule", || tr!("setting-night-schedule"), NightSchedule::NAMES, NightSchedule::Always.name(), || tr!("setting-night-schedule-about")),
    text("night.from", || tr!("setting-night-from"), "20:00", || tr!("setting-night-from-about")),
    text("night.to", || tr!("setting-night-to"), "07:00", || tr!("setting-night-to-about")),
    number("night.temperature", || tr!("setting-night-temperature"), 3500.0, 1500.0, 6500.0, Unit::Kelvin, || tr!("setting-night-temperature-about")),
    number("color.fade", || tr!("setting-color-fade"), 3.0, 0.0, 60.0, Unit::Seconds, || tr!("setting-color-fade-about")),
    flag("white_point.enabled", || tr!("setting-white-point-enabled"), false, || tr!("setting-white-point-enabled-about")),
    number("white_point.level", || tr!("setting-white-point-level"), 0.8, 0.1, 1.0, Unit::Fraction, || tr!("setting-white-point-level-about")),
    flag("color.grayscale", || tr!("setting-color-grayscale"), false, || tr!("setting-color-grayscale-about")),
    flag("color.invert", || tr!("setting-color-invert"), false, || tr!("setting-color-invert-about")),
    flag("lock.enabled", || tr!("setting-lock-enabled"), true, || tr!("setting-lock-enabled-about")),
    number("lock.after_off", || tr!("setting-lock-after-off"), 5.0, 0.0, 120.0, Unit::Seconds, || tr!("setting-lock-after-off-about")),
    flag("lock.power_menu", || tr!("setting-lock-power-menu"), true, || tr!("setting-lock-power-menu-about")),
    flag("lock.on_sleep", || tr!("setting-lock-on-sleep"), true, || tr!("setting-lock-on-sleep-about")),
    text("lock.style", || tr!("setting-lock-style"), "e", || tr!("setting-lock-style-about")),
    flag("lock.notification_summary", || tr!("setting-lock-notification-summary"), false, || tr!("setting-lock-notification-summary-about")),
    flag("lock.titles", || tr!("setting-lock-titles"), true, || tr!("setting-lock-titles-about")),
    flag("lock.blur", || tr!("setting-lock-blur"), false, || tr!("setting-lock-blur-about")),
    text("lock.command", || tr!("setting-lock-command"), "", || tr!("setting-lock-command-about")),
    number("lock.idle_off", || tr!("setting-lock-idle-off"), 30.0, 0.0, 120.0, Unit::Seconds, || tr!("setting-lock-idle-off-about")),
    number("lock.panel_idle", || tr!("setting-lock-panel-idle"), 0.0, 0.0, 300.0, Unit::Seconds, || tr!("setting-lock-panel-idle-about")),
    number("lock.retry", || tr!("setting-lock-retry"), 5.0, 0.0, 20.0, Unit::Count, || tr!("setting-lock-retry-about")),
    number("lock.retry_wait", || tr!("setting-lock-retry-wait"), 30.0, 0.0, 300.0, Unit::Seconds, || tr!("setting-lock-retry-wait-about")),
    flag("lock.hold", || tr!("setting-lock-hold"), false, || tr!("setting-lock-hold-about")),
    flag("lock.hold_ends_on_lock", || tr!("setting-lock-hold-ends-on-lock"), false, || tr!("setting-lock-hold-ends-on-lock-about")),
    flag("power.keep_awake", || tr!("setting-power-keep-awake"), false, || tr!("setting-power-keep-awake-about")),
    number("power.suspend_idle_min_battery", || tr!("setting-power-suspend-idle-min-battery"), 15.0, 0.0, 240.0, Unit::Minutes, || tr!("setting-power-suspend-idle-min-battery-about")),
    number("power.suspend_idle_min_ac", || tr!("setting-power-suspend-idle-min-ac"), 0.0, 0.0, 240.0, Unit::Minutes, || tr!("setting-power-suspend-idle-min-ac-about")),
    choice("power.profile_ac", || tr!("setting-power-profile-ac"), &["keep", "power-saver", "balanced", "performance"], "keep", || tr!("setting-power-profile-ac-about")),
    choice("power.profile_battery", || tr!("setting-power-profile-battery"), &["keep", "power-saver", "balanced", "performance"], "keep", || tr!("setting-power-profile-battery-about")),
    number("power.critical_percent", || tr!("setting-power-critical-percent"), 0.03, 0.0, 0.2, Unit::Fraction, || tr!("setting-power-critical-percent-about")),
    choice("power.critical_action", || tr!("setting-power-critical-action"), &["suspend", "poweroff", "nothing"], "suspend", || tr!("setting-power-critical-action-about")),
    choice("power.touch_wake", || tr!("setting-power-touch-wake"), &["double-tap", "tap", "off"], "double-tap", || tr!("setting-power-touch-wake-about")),
    number("power.saver_auto", || tr!("setting-power-saver-auto"), 0.2, 0.0, 0.5, Unit::Fraction, || tr!("setting-power-saver-auto-about")),
    flag("power.saver_monitor", || tr!("setting-power-saver-monitor"), true, || tr!("setting-power-saver-monitor-about")),
    flag("power.saver_motion", || tr!("setting-power-saver-motion"), true, || tr!("setting-power-saver-motion-about")),
    flag("power.saver_haptics", || tr!("setting-power-saver-haptics"), true, || tr!("setting-power-saver-haptics-about")),
    choice("power.lid", || tr!("setting-power-lid"), &["suspend", "off", "nothing"], "suspend", || tr!("setting-power-lid-about")),
    choice("power.key", || tr!("setting-power-key"), &["off-lock", "off", "suspend"], "off-lock", || tr!("setting-power-key-about")),
    choice("power.key_logind", || tr!("setting-power-key-logind"), &["auto", "take", "leave"], "auto", || tr!("setting-power-key-logind-about")),
    number("grid.rows", || tr!("setting-grid-rows"), 3.0, 1.0, 9.0, Unit::Count, || tr!("setting-grid-rows-about")),
    number("grid.columns", || tr!("setting-grid-columns"), 3.0, 1.0, 9.0, Unit::Count, || tr!("setting-grid-columns-about")),
    flag("grid.send_follows", || tr!("setting-grid-send-follows"), false, || tr!("setting-grid-send-follows-about")),
    choice("grid.start", || tr!("setting-grid-start"), &["default", "last"], "default", || tr!("setting-grid-start-about")),
    choice("tiles.mode", || tr!("setting-tiles-mode"), subline_layout::TileMode::NAMES, subline_layout::TileMode::Bsp.name(), || tr!("setting-tiles-mode-about")),
    choice("tiles.main_side", || tr!("setting-tiles-main-side"), subline_layout::MainSide::NAMES, subline_layout::MainSide::First.name(), || tr!("setting-tiles-main-side-about")),
    number("tiles.main_share", || tr!("setting-tiles-main-share"), 0.667, 0.167, 0.833, Unit::Fraction, || tr!("setting-tiles-main-share-about")),
    choice("tiles.main_new", || tr!("setting-tiles-main-new"), subline_layout::MainNew::NAMES, subline_layout::MainNew::Rest.name(), || tr!("setting-tiles-main-new-about")),
    number("tiles.gap_mm", || tr!("setting-tiles-gap-mm"), 0.0, 0.0, 10.0, Unit::Mm, || tr!("setting-tiles-gap-mm-about")),
    number("tiles.edge_gap_mm", || tr!("setting-tiles-edge-gap-mm"), 0.0, 0.0, 10.0, Unit::Mm, || tr!("setting-tiles-edge-gap-mm-about")),
    flag("overview.fit", || tr!("setting-overview-fit"), false, || tr!("setting-overview-fit-about")),
    number("overview.zoom", || tr!("setting-overview-zoom"), 0.5, 0.2, 0.99, Unit::Times, || tr!("setting-overview-zoom-about")),
    flag("overview.whole_fit", || tr!("setting-overview-whole-fit"), true, || tr!("setting-overview-whole-fit-about")),
    number("overview.whole_zoom", || tr!("setting-overview-whole-zoom"), 0.25, 0.1, 0.9, Unit::Times, || tr!("setting-overview-whole-zoom-about")),
    choice("overview.follow", || tr!("setting-overview-follow"), &["center", "reveal"], "center", || tr!("setting-overview-follow-about")),
    flag("overview.whole_follow", || tr!("setting-overview-whole-follow"), true, || tr!("setting-overview-whole-follow-about")),
    number("overview.gap", || tr!("setting-overview-gap"), 0.02, 0.0, 0.1, Unit::ShorterSide, || tr!("setting-overview-gap-about")),
    flag("overview.all_displays", || tr!("setting-overview-all-displays"), true, || tr!("setting-overview-all-displays-about")),
    flag("overview.esc", || tr!("setting-overview-esc"), true, || tr!("setting-overview-esc-about")),
    flag("overview.list", || tr!("setting-overview-list"), false, || tr!("setting-overview-list-about")),
    flag("overview.labels", || tr!("setting-overview-labels"), true, || tr!("setting-overview-labels-about")),
    number("overview.label_size", || tr!("setting-overview-label-size"), 1.0, 0.75, 1.5, Unit::Times, || tr!("setting-overview-label-size-about")),
    choice("overview.empty_style", || tr!("setting-overview-empty-style"), EmptyStyle::NAMES, EmptyStyle::Translucent.name(), || tr!("setting-overview-empty-style-about")),
    choice("overview.lifted_style", || tr!("setting-overview-lifted-style"), LiftedStyle::NAMES, LiftedStyle::Follow.name(), || tr!("setting-overview-lifted-style-about")),
    number("overview.frost_blur", || tr!("setting-overview-frost-blur"), 3.0, 1.0, 10.0, Unit::Plain, || tr!("setting-overview-frost-blur-about")),
    number("overview.frost_dark", || tr!("setting-overview-frost-dark"), 0.12, 0.0, 0.8, Unit::Fraction, || tr!("setting-overview-frost-dark-about")),
    number("overview.frost_light", || tr!("setting-overview-frost-light"), 0.16, 0.0, 0.5, Unit::Fraction, || tr!("setting-overview-frost-light-about")),
    choice("overview.labels_at", || tr!("setting-overview-labels-at"), &["top", "bottom"], "top", || tr!("setting-overview-labels-at-about")),
    flag("moves.map", || tr!("setting-moves-map"), true, || tr!("setting-moves-map-about")),
    number("moves.map_ms", || tr!("setting-moves-map-ms"), 300.0, 200.0, 3000.0, Unit::Ms, || tr!("setting-moves-map-ms-about")),
    flag("moves.grid_fade", || tr!("setting-moves-grid-fade"), true, || tr!("setting-moves-grid-fade-about")),
    flag("moves.edge_glow", || tr!("setting-moves-edge-glow"), true, || tr!("setting-moves-edge-glow-about")),
    flag("moves.carry", || tr!("setting-moves-carry"), true, || tr!("setting-moves-carry-about")),
    choice("moves.easing", || tr!("setting-moves-easing"), &["spring", "glide", "smooth", "snappy", "overshoot", "expo_out", "quint_out", "back_out", "elastic_out", "bounce_out", "custom"], "spring", || tr!("setting-moves-easing-about")),
    number("moves.duration_ms", || tr!("setting-moves-duration-ms"), 240.0, 80.0, 10000.0, Unit::Ms, || tr!("setting-moves-duration-ms-about")),
    text("moves.curve", || tr!("setting-moves-curve"), "0.3, 0, 0.2, 1", || tr!("setting-moves-curve-about")),
    number("moves.zoom", || tr!("setting-moves-zoom"), 0.1, 0.0, 0.5, Unit::Fraction, || tr!("setting-moves-zoom-about")),
    choice("background.fit", || tr!("setting-background-fit"), BackgroundFit::NAMES, BackgroundFit::Fill.name(), || tr!("setting-background-fit-about")),
    choice("empty.content", || tr!("setting-empty-content"), &["home", "none", "cover"], "none", || tr!("setting-empty-content-about")),
    flag("empty.follow_physical", || tr!("setting-empty-follow-physical"), false, || tr!("setting-empty-follow-physical-about")),
    flag("session.restore", || tr!("setting-session-restore"), true, || tr!("setting-session-restore-about")),
    number("session.reopen_wait", || tr!("setting-session-reopen-wait"), 3.0, 0.0, 30.0, Unit::Seconds, || tr!("setting-session-reopen-wait-about")),
    flag("launch.raise", || tr!("setting-launch-raise"), true, || tr!("setting-launch-raise-about")),
    text("launch.terminal", || tr!("setting-launch-terminal"), "", || tr!("setting-launch-terminal-about")),
    flag("home.frequent", || tr!("setting-home-frequent"), true, || tr!("setting-home-frequent-about")),
    flag("home.search_one_key", || tr!("setting-home-search-one-key"), true, || tr!("setting-home-search-one-key-about")),
    flag("home.categorize", || tr!("setting-home-categorize"), true, || tr!("setting-home-categorize-about")),
    choice("home.style", || tr!("setting-home-style"), &["full", "window"], "full", || tr!("setting-home-style-about")),
    number("home.window_width", || tr!("setting-home-window-width"), 0.6, 0.3, 1.0, Unit::Fraction, || tr!("setting-home-window-width-about")),
    number("home.window_height", || tr!("setting-home-window-height"), 0.7, 0.3, 1.0, Unit::Fraction, || tr!("setting-home-window-height-about")),
    number("home.label_shadow", || tr!("setting-home-label-shadow"), 0.7, 0.0, 1.0, Unit::Fraction, || tr!("setting-home-label-shadow-about")),
    number("home.scrim", || tr!("setting-home-scrim"), 0.2, 0.0, 0.8, Unit::Fraction, || tr!("setting-home-scrim-about")),
    flag("hints.handle", || tr!("setting-hints-handle"), true, || tr!("setting-hints-handle-about")),
    flag("hints.keyboard", || tr!("setting-hints-keyboard"), true, || tr!("setting-hints-keyboard-about")),
    flag("shell.top_bar", || tr!("setting-shell-top-bar"), true, || tr!("setting-shell-top-bar-about")),
    flag("shell.dock", || tr!("setting-shell-dock"), true, || tr!("setting-shell-dock-about")),
    flag("shell.osk", || tr!("setting-shell-osk"), true, || tr!("setting-shell-osk-about")),
    flag("shell.edges", || tr!("setting-shell-edges"), RECOGNIZER.edges, || tr!("setting-shell-edges-about")),
    flag("tutorial.offer", || tr!("setting-tutorial-offer"), true, || tr!("setting-tutorial-offer-about")),
    flag("dnd.edge_dwell", || tr!("setting-dnd-edge-dwell"), false, || tr!("setting-dnd-edge-dwell-about")),
    flag("notifications.server", || tr!("setting-notifications-server"), true, || tr!("setting-notifications-server-about")),
    choice("notifications.time_format", || tr!("setting-notifications-time-format"), &["absolute", "relative"], "absolute", || tr!("setting-notifications-time-format-about")),
    flag("top_bar.window_icons", || tr!("setting-top-bar-window-icons"), true, || tr!("setting-top-bar-window-icons-about")),
    flag("top_bar.clipboard", || tr!("setting-top-bar-clipboard"), true, || tr!("setting-top-bar-clipboard-about")),
    flag("top_bar.ongoing", || tr!("setting-top-bar-ongoing"), true, || tr!("setting-top-bar-ongoing-about")),
    flag("top_bar.monitor", || tr!("setting-top-bar-monitor"), true, || tr!("setting-top-bar-monitor-about")),
    text("top_bar.monitor_items", || tr!("setting-top-bar-monitor-items"), "cpu ram disk net gpu", || tr!("setting-top-bar-monitor-items-about")),
    text("top_bar.marks", || tr!("setting-top-bar-marks"), "quiet lock_held awake mic saver hotspot vpn volume", || tr!("setting-top-bar-marks-about")),
    choice("top_bar.monitor_frame", || tr!("setting-top-bar-monitor-frame"), &["none", "each", "group"], "group", || tr!("setting-top-bar-monitor-frame-about")),
    choice("top_bar.ssh", || tr!("setting-top-bar-ssh"), SshMark::NAMES, SshMark::Always.name(), || tr!("setting-top-bar-ssh-about")),
    choice("top_bar.grid_map", || tr!("setting-top-bar-grid-map"), &["all", "current"], "all", || tr!("setting-top-bar-grid-map-about")),
    flag("attention.raise", || tr!("setting-attention-raise"), false, || tr!("setting-attention-raise-about")),
    flag("attention.swipe", || tr!("setting-attention-swipe"), false, || tr!("setting-attention-swipe-about")),
    flag("notifications.find_by_pid", || tr!("setting-notifications-find-by-pid"), false, || tr!("setting-notifications-find-by-pid-about")),
    flag("panel.calendar_tab", || tr!("setting-panel-calendar-tab"), true, || tr!("setting-panel-calendar-tab-about")),
    flag("panel.timer_tab", || tr!("setting-panel-timer-tab"), true, || tr!("setting-panel-timer-tab-about")),
    flag("panel.system_tab", || tr!("setting-panel-system-tab"), true, || tr!("setting-panel-system-tab-about")),
    flag("panel.media_tab", || tr!("setting-panel-media-tab"), true, || tr!("setting-panel-media-tab-about")),
    flag("panel.tray_tab", || tr!("setting-panel-tray-tab"), true, || tr!("setting-panel-tray-tab-about")),
    choice("control_center.layout", || tr!("setting-control-center-layout"), &["tiles", "icons"], "icons", || tr!("setting-control-center-layout-about")),
    flag("control_center.pages", || tr!("setting-control-center-pages"), false, || tr!("setting-control-center-pages-about")),
    number("control_center.page_rows", || tr!("setting-control-center-page-rows"), 3.0, 1.0, 8.0, Unit::Count, || tr!("setting-control-center-page-rows-about")),
    flag("control_center.show_unavailable", || tr!("setting-control-center-show-unavailable"), false, || tr!("setting-control-center-show-unavailable-about")),
    choice("panel.system_style", || tr!("setting-panel-system-style"), &["follow", "list", "cards", "dots"], "follow", || tr!("setting-panel-system-style-about")),
    choice("monitor.sensors", || tr!("setting-monitor-sensors"), Sensors::NAMES, Sensors::Auto.name(), || tr!("setting-monitor-sensors-about")),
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
    choice("keyboard.show", || tr!("setting-keyboard-show"), KeyboardShow::NAMES, KeyboardShow::Auto.name(), || tr!("setting-keyboard-show-about")),
    choice("keyboard.adjust", || tr!("setting-keyboard-adjust"), KeyboardAdjust::NAMES, KeyboardAdjust::Resize.name(), || tr!("setting-keyboard-adjust-about")),
    flag("keyboard.preview", || tr!("setting-keyboard-preview"), false, || tr!("setting-keyboard-preview-about")),
    flag("keyboard.long_press", || tr!("setting-keyboard-long-press"), true, || tr!("setting-keyboard-long-press-about")),
    flag("keyboard.hold_modifiers", || tr!("setting-keyboard-hold-modifiers"), false, || tr!("setting-keyboard-hold-modifiers-about")),
    choice("keyboard.input_method", || tr!("setting-keyboard-input-method"), Composer::NAMES, Composer::Auto.name(), || tr!("setting-keyboard-input-method-about")),
    choice("keyboard.style_portrait", || tr!("setting-keyboard-style-portrait"), &["mobile", "full", "wide"], "wide", || tr!("setting-keyboard-style-portrait-about")),
    choice("keyboard.style_landscape", || tr!("setting-keyboard-style-landscape"), &["mobile", "full", "wide"], "wide", || tr!("setting-keyboard-style-landscape-about")),
    number("keyboard.height_portrait", || tr!("setting-keyboard-height-portrait"), 1.0, 0.7, 1.4, Unit::Times, || tr!("setting-keyboard-height-portrait-about")),
    number("keyboard.height_landscape", || tr!("setting-keyboard-height-landscape"), 1.0, 0.7, 1.4, Unit::Times, || tr!("setting-keyboard-height-landscape-about")),
    number("keyboard.split_width", || tr!("setting-keyboard-split-width"), 0.36, 0.28, 0.45, Unit::Fraction, || tr!("setting-keyboard-split-width-about")),
    text("keyboard.skin", || tr!("setting-keyboard-skin"), "", || tr!("setting-keyboard-skin-about")),
    text("keyboard.osk_layout", || tr!("setting-keyboard-osk-layout"), "", || tr!("setting-keyboard-osk-layout-about")),
    text("keyboard.boards", || tr!("setting-keyboard-boards"), "", || tr!("setting-keyboard-boards-about")),
    text("keyboard.languages", || tr!("setting-keyboard-languages"), "", || tr!("setting-keyboard-languages-about")),
    choice("keyboard.right_alt_language", || tr!("setting-keyboard-right-alt-language"), RightAltLanguage::NAMES, RightAltLanguage::Auto.name(), || tr!("setting-keyboard-right-alt-language-about")),
    flag("keyboard.learn", || tr!("setting-keyboard-learn"), true, || tr!("setting-keyboard-learn-about")),
    text("keyboard.xkb_options", || tr!("setting-keyboard-xkb-options"), "", || tr!("setting-keyboard-xkb-options-about")),
    flag("keyboard.rctrl_hanja", || tr!("setting-keyboard-rctrl-hanja"), false, || tr!("setting-keyboard-rctrl-hanja-about")),
    number("keyboard.repeat_delay_ms", || tr!("setting-keyboard-repeat-delay-ms"), 500.0, 150.0, 2000.0, Unit::Ms, || tr!("setting-keyboard-repeat-delay-ms-about")),
    number("keyboard.repeat_rate", || tr!("setting-keyboard-repeat-rate"), 30.0, 5.0, 60.0, Unit::RepeatsPerSecond, || tr!("setting-keyboard-repeat-rate-about")),
    number("clipboard.history", || tr!("setting-clipboard-history"), 50.0, 0.0, 500.0, Unit::Count, || tr!("setting-clipboard-history-about")),
    flag("clipboard.keep", || tr!("setting-clipboard-keep"), true, || tr!("setting-clipboard-keep-about")),
    flag("capture.save", || tr!("setting-capture-save"), false, || tr!("setting-capture-save-about")),
    flag("capture.shader", || tr!("setting-capture-shader"), false, || tr!("setting-capture-shader-about")),
    number("capture.shade", || tr!("setting-capture-shade"), 0.5, 0.0, 0.9, Unit::Fraction, || tr!("setting-capture-shade-about")),
    choice("capture.video_format", || tr!("setting-capture-video-format"), &["mp4", "mkv", "webm"], "mp4", || tr!("setting-capture-video-format-about")),
    choice("capture.video_quality", || tr!("setting-capture-video-quality"), &["high", "normal", "small"], "normal", || tr!("setting-capture-video-quality-about")),
    number("capture.video_fps", || tr!("setting-capture-video-fps"), 0.0, 0.0, 120.0, Unit::PerSecond, || tr!("setting-capture-video-fps-about")),
    choice("capture.video_audio", || tr!("setting-capture-video-audio"), &["none", "system", "microphone"], "none", || tr!("setting-capture-video-audio-about")),
    choice("picker.result", || tr!("setting-picker-result"), &["copy", "copy-all", "show"], "copy", || tr!("setting-picker-result-about")),
    choice("picker.format", || tr!("setting-picker-format"), &["hex", "rgb", "hsl", "hsv"], "hex", || tr!("setting-picker-format-about")),
    number("clipboard.max_kb", || tr!("setting-clipboard-max-kb"), 1024.0, 16.0, 16384.0, Unit::Plain, || tr!("setting-clipboard-max-kb-about")),
    text("clipboard.ignore", || tr!("setting-clipboard-ignore"), "", || tr!("setting-clipboard-ignore-about")),
    choice("keys.mod", || tr!("setting-keys-mod"), ModKey::NAMES, ModKey::Super.name(), || tr!("setting-keys-mod-about")),
    choice("appearance.language", || tr!("setting-appearance-language"), &["auto", "en", "ko"], "auto", || tr!("setting-appearance-language-about")),
    choice("appearance.accent", || tr!("setting-appearance-accent"), &["blue", "teal", "green", "yellow", "orange", "red", "pink", "purple", "slate", "custom"], "blue", || tr!("setting-appearance-accent-about")),
    color("appearance.accent_color", || tr!("setting-appearance-accent-color"), [0x35, 0x84, 0xe4], || tr!("setting-appearance-accent-color-about")),
    text("appearance.look", || tr!("setting-appearance-look"), "dots", || tr!("setting-appearance-look-about", names = subline_look::BUILT_IN.join(", "))),
    text("appearance.fonts.sans", || tr!("setting-appearance-fonts-sans"), "", || tr!("setting-appearance-fonts-sans-about")),
    text("appearance.fonts.serif", || tr!("setting-appearance-fonts-serif"), "", || tr!("setting-appearance-fonts-serif-about")),
    text("appearance.fonts.mono", || tr!("setting-appearance-fonts-mono"), "", || tr!("setting-appearance-fonts-mono-about")),
    flag("appearance.dark", || tr!("setting-appearance-dark"), true, || tr!("setting-appearance-dark-about")),
    flag("appearance.sync_apps", || tr!("setting-appearance-sync-apps"), true, || tr!("setting-appearance-sync-apps-about")),
    number("appearance.text_scale", || tr!("setting-appearance-text-scale"), 1.0, 0.8, 1.6, Unit::Times, || tr!("setting-appearance-text-scale-about")),
    text("appearance.cursor_theme", || tr!("setting-appearance-cursor-theme"), "", || tr!("setting-appearance-cursor-theme-about")),
    number("appearance.cursor_size", || tr!("setting-appearance-cursor-size"), 24.0, 16.0, 96.0, Unit::Pixels, || tr!("setting-appearance-cursor-size-about")),
    choice("appearance.motion", || tr!("setting-appearance-motion"), MotionLevel::NAMES, MotionLevel::Full.name(), || tr!("setting-appearance-motion-about")),
    choice("dock.backdrop", || tr!("setting-dock-backdrop"), &["light", "outline"], "light", || tr!("setting-dock-backdrop-about")),
    flag("focus.highlight", || tr!("setting-focus-highlight"), true, || tr!("setting-focus-highlight-about")),
    flag("focus.border", || tr!("setting-focus-border"), true, || tr!("setting-focus-border-about")),
    choice("focus.border_color", || tr!("setting-focus-border-color"), BorderColor::NAMES, BorderColor::Accent.name(), || tr!("setting-focus-border-color-about")),
    color("focus.border_custom", || tr!("setting-focus-border-custom"), [0x35, 0x84, 0xe4], || tr!("setting-focus-border-custom-about")),
    number("focus.border_width", || tr!("setting-focus-border-width"), 3.0, 1.0, 8.0, Unit::Pixels, || tr!("setting-focus-border-width-about")),
    number("focus.border_radius", || tr!("setting-focus-border-radius"), 10.0, 0.0, 24.0, Unit::Pixels, || tr!("setting-focus-border-radius-about")),
    choice("focus.border_side", || tr!("setting-focus-border-side"), BorderSide::NAMES, BorderSide::Inside.name(), || tr!("setting-focus-border-side-about")),
    flag("focus.unfocused", || tr!("setting-focus-unfocused"), false, || tr!("setting-focus-unfocused-about")),
    color("focus.unfocused_color", || tr!("setting-focus-unfocused-color"), [0x5e, 0x5c, 0x64], || tr!("setting-focus-unfocused-color-about")),
    flag("focus.glow", || tr!("setting-focus-glow"), false, || tr!("setting-focus-glow-about")),
    number("focus.glow_size", || tr!("setting-focus-glow-size"), 12.0, 1.0, 40.0, Unit::Pixels, || tr!("setting-focus-glow-size-about")),
    flag("focus.dim", || tr!("setting-focus-dim"), false, || tr!("setting-focus-dim-about")),
    number("focus.dim_strength", || tr!("setting-focus-dim-strength"), 0.15, 0.05, 0.6, Unit::Fraction, || tr!("setting-focus-dim-strength-about")),
    number("focus.away", || tr!("setting-focus-away"), 0.0, 0.0, 1.0, Unit::Fraction, || tr!("setting-focus-away-about")),
    flag("pip.snap", || tr!("setting-pip-snap"), true, || tr!("setting-pip-snap-about")),
    number("pip.margin", || tr!("setting-pip-margin"), 5.0, 0.0, 40.0, Unit::Pixels, || tr!("setting-pip-margin-about")),
    number("pip.tab_mm", || tr!("setting-pip-tab-mm"), 4.0, 2.0, 15.0, Unit::Mm, || tr!("setting-pip-tab-mm-about")),
    flag("pip.stash_pause", || tr!("setting-pip-stash-pause"), true, || tr!("setting-pip-stash-pause-about")),
    choice("drawer.place", || tr!("setting-drawer-place"), &["edge", "center"], "edge", || tr!("setting-drawer-place-about")),
    choice("drawer.side", || tr!("setting-drawer-side"), &["top", "right", "left", "bottom"], "top", || tr!("setting-drawer-side-about")),
    number("drawer.ratio", || tr!("setting-drawer-ratio"), 0.5, 0.2, 1.0, Unit::Fraction, || tr!("setting-drawer-ratio-about")),
    number("drawer.min_mm", || tr!("setting-drawer-min-mm"), 90.0, 30.0, 300.0, Unit::Mm, || tr!("setting-drawer-min-mm-about")),
    choice("drawer.drop_effect", || tr!("setting-drawer-drop-effect"), DrawerDrop::NAMES, DrawerDrop::Shrink.name(), || tr!("setting-drawer-drop-effect-about")),
    number("drawer.gap_mm", || tr!("setting-drawer-gap-mm"), 2.0, 0.0, 10.0, Unit::Mm, || tr!("setting-drawer-gap-mm-about")),
];

impl Knob {
    pub fn get(key: &str) -> Option<&'static Knob> {
        KNOBS.iter().find(|k| k.key == key)
    }
}

/// The `[edges]` knobs of an edge: what each of its zones does, and where the first ends and
/// the last starts.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct EdgeKnobs {
    pub zones: [&'static str; 3],
    pub bounds: [&'static str; 2],
}

impl EdgeKnobs {
    pub fn of(edge: Edge) -> Self {
        let name = |zone| EdgeZone { edge, zone }.name();
        let key = |key: String| {
            Knob::get(&key)
                .map(|k| k.key)
                .expect("every_key_the_code_builds_is_a_knob holds every edge's")
        };
        Self {
            zones: Zone::ALL.map(|zone| key(format!("edges.{}", name(zone)))),
            bounds: [
                key(format!("edges.{}_end", name(Zone::First))),
                key(format!("edges.{}_start", name(Zone::Last))),
            ],
        }
    }
}
