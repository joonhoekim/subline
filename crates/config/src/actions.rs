//! The shell actions keys and gestures call by name, and what a gesture can be bound to.


use subline_i18n::tr;


/// A shell action keys and gestures call by name, the name the settings and IPC write.
#[derive(Debug)]
pub struct Action {
    pub name: &'static str,
    label: fn() -> String,
    /// A three- or four-finger gesture can be bound to it.
    pub gesture: bool,
    pub group: ActionGroup,
}

/// What an action is about, for a list of them to be read in parts.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ActionGroup {
    /// Going to a cell or a display.
    Focus,
    /// The focused window and its tile.
    Windows,
    /// The shell's own screens.
    Shell,
    Tools,
    System,
}

impl ActionGroup {
    pub const ALL: [Self; 5] = [Self::Shell, Self::Focus, Self::Windows, Self::Tools, Self::System];

    /// A word or two for a settings screen.
    pub fn label(self) -> String {
        match self {
            Self::Focus => tr!("action-group-focus"),
            Self::Windows => tr!("action-group-windows"),
            Self::Shell => tr!("action-group-shell"),
            Self::Tools => tr!("action-group-tools"),
            Self::System => tr!("action-group-system"),
        }
    }
}

pub(crate) const fn action(name: &'static str, label: fn() -> String, gesture: bool, group: ActionGroup) -> Action {
    Action { name, label, gesture, group }
}

pub(crate) const ACTION_LIST: [Action; 45] = [
    action("focus-left", || tr!("action-focus-left"), true, ActionGroup::Focus),
    action("focus-right", || tr!("action-focus-right"), true, ActionGroup::Focus),
    action("focus-up", || tr!("action-focus-up"), true, ActionGroup::Focus),
    action("focus-down", || tr!("action-focus-down"), true, ActionGroup::Focus),
    action("focus-default-cell", || tr!("action-focus-default-cell"), true, ActionGroup::Focus),
    action("move-tile-left", || tr!("action-move-tile-left"), false, ActionGroup::Windows),
    action("move-tile-right", || tr!("action-move-tile-right"), false, ActionGroup::Windows),
    action("move-tile-up", || tr!("action-move-tile-up"), false, ActionGroup::Windows),
    action("move-tile-down", || tr!("action-move-tile-down"), false, ActionGroup::Windows),
    action("focus-display-left", || tr!("action-focus-display-left"), true, ActionGroup::Focus),
    action("focus-display-right", || tr!("action-focus-display-right"), true, ActionGroup::Focus),
    action("focus-display-up", || tr!("action-focus-display-up"), true, ActionGroup::Focus),
    action("focus-display-down", || tr!("action-focus-display-down"), true, ActionGroup::Focus),
    action("move-window-to-display-left", || tr!("action-move-window-to-display-left"), false, ActionGroup::Windows),
    action("move-window-to-display-right", || tr!("action-move-window-to-display-right"), false, ActionGroup::Windows),
    action("move-window-to-display-up", || tr!("action-move-window-to-display-up"), false, ActionGroup::Windows),
    action("move-window-to-display-down", || tr!("action-move-window-to-display-down"), false, ActionGroup::Windows),
    action("cycle-split", || tr!("action-cycle-split"), false, ActionGroup::Windows),
    action("grow-tile", || tr!("action-grow-tile"), false, ActionGroup::Windows),
    action("shrink-tile", || tr!("action-shrink-tile"), false, ActionGroup::Windows),
    action("maximize-tile", || tr!("action-maximize-tile"), true, ActionGroup::Windows),
    action("toggle-fullscreen", || tr!("action-toggle-fullscreen"), true, ActionGroup::Windows),
    action("close-window", || tr!("action-close-window"), false, ActionGroup::Windows),
    action("toggle-dock", || tr!("action-toggle-dock"), false, ActionGroup::Shell),
    action("home", || tr!("action-home"), true, ActionGroup::Shell),
    action("overview", || tr!("action-overview"), true, ActionGroup::Shell),
    action("overview-whole", || tr!("action-overview-whole"), false, ActionGroup::Shell),
    action("control-center", || tr!("action-control-center"), true, ActionGroup::Shell),
    action("notifications", || tr!("action-notifications"), true, ActionGroup::Shell),
    action("toggle-keyboard", || tr!("action-toggle-keyboard"), true, ActionGroup::Shell),
    action("screenshot", || tr!("action-screenshot"), false, ActionGroup::Tools),
    action("screenshot-window", || tr!("action-screenshot-window"), false, ActionGroup::Tools),
    action("pick-color", || tr!("action-pick-color"), false, ActionGroup::Tools),
    action("tutorial", || tr!("action-tutorial"), false, ActionGroup::Shell),
    action("terminal", || tr!("action-terminal"), false, ActionGroup::Tools),
    action("restart", || tr!("action-restart"), false, ActionGroup::System),
    action("cycle-windows", || tr!("action-cycle-windows"), false, ActionGroup::Windows),
    action("cycle-windows-back", || tr!("action-cycle-windows-back"), false, ActionGroup::Windows),
    action("lock", || tr!("action-lock"), false, ActionGroup::System),
    action("suspend", || tr!("action-suspend"), false, ActionGroup::System),
    action("power-menu", || tr!("action-power-menu"), false, ActionGroup::Shell),
    action("clipboard", || tr!("action-clipboard"), false, ActionGroup::Shell),
    action("toggle-shaders", || tr!("action-toggle-shaders"), false, ActionGroup::Tools),
    action("lock-hold", || tr!("action-lock-hold"), false, ActionGroup::System),
    action("keep-awake", || tr!("action-keep-awake"), false, ActionGroup::System),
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

