//! The shell actions keys and gestures call by name, and what a gesture can be bound to.


use subline_i18n::tr;


/// A shell action keys and gestures call by name, the name the settings and IPC write.
#[derive(Debug)]
pub struct Action {
    pub name: &'static str,
    label: fn() -> String,
    /// A three- or four-finger gesture can be bound to it.
    pub gesture: bool,
}

pub(crate) const fn action(name: &'static str, label: fn() -> String, gesture: bool) -> Action {
    Action { name, label, gesture }
}

pub(crate) const ACTION_LIST: [Action; 45] = [
    action("focus-left", || tr!("action-focus-left"), true),
    action("focus-right", || tr!("action-focus-right"), true),
    action("focus-up", || tr!("action-focus-up"), true),
    action("focus-down", || tr!("action-focus-down"), true),
    action("focus-default-cell", || tr!("action-focus-default-cell"), true),
    action("move-tile-left", || tr!("action-move-tile-left"), false),
    action("move-tile-right", || tr!("action-move-tile-right"), false),
    action("move-tile-up", || tr!("action-move-tile-up"), false),
    action("move-tile-down", || tr!("action-move-tile-down"), false),
    action("focus-display-left", || tr!("action-focus-display-left"), true),
    action("focus-display-right", || tr!("action-focus-display-right"), true),
    action("focus-display-up", || tr!("action-focus-display-up"), true),
    action("focus-display-down", || tr!("action-focus-display-down"), true),
    action("move-window-to-display-left", || tr!("action-move-window-to-display-left"), false),
    action("move-window-to-display-right", || tr!("action-move-window-to-display-right"), false),
    action("move-window-to-display-up", || tr!("action-move-window-to-display-up"), false),
    action("move-window-to-display-down", || tr!("action-move-window-to-display-down"), false),
    action("cycle-split", || tr!("action-cycle-split"), false),
    action("grow-tile", || tr!("action-grow-tile"), false),
    action("shrink-tile", || tr!("action-shrink-tile"), false),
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
    action("lock-hold", || tr!("action-lock-hold"), false),
    action("keep-awake", || tr!("action-keep-awake"), false),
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

pub(crate) const GESTURE_COUNT: usize = {
    let (mut i, mut n) = (0, 1);
    while i < ACTION_LIST.len() {
        if ACTION_LIST[i].gesture {
            n += 1;
        }
        i += 1;
    }
    n
};

pub(crate) const GESTURE_LIST: [&str; GESTURE_COUNT] = {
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
pub(crate) static PEN_BUTTONS: &[&str] = &["right", "middle", "none"];

