//! The words for the shell's actions (`subline_ipc::Action`, the one list of them), and what a
//! gesture can be bound to.

use subline_i18n::tr;
pub use subline_ipc::{Action, ActionGroup};

/// A few words for a settings screen.
pub trait Label {
    fn label(&self) -> String;
}

impl Label for ActionGroup {
    fn label(&self) -> String {
        match self {
            Self::Focus => tr!("action-group-focus"),
            Self::Windows => tr!("action-group-windows"),
            Self::Shell => tr!("action-group-shell"),
            Self::Tools => tr!("action-group-tools"),
            Self::System => tr!("action-group-system"),
        }
    }
}

impl Label for Action {
    fn label(&self) -> String {
        match self {
            Action::FocusLeft => tr!("action-focus-left"),
            Action::FocusRight => tr!("action-focus-right"),
            Action::FocusUp => tr!("action-focus-up"),
            Action::FocusDown => tr!("action-focus-down"),
            Action::FocusDefaultCell => tr!("action-focus-default-cell"),
            Action::MoveTileLeft => tr!("action-move-tile-left"),
            Action::MoveTileRight => tr!("action-move-tile-right"),
            Action::MoveTileUp => tr!("action-move-tile-up"),
            Action::MoveTileDown => tr!("action-move-tile-down"),
            Action::FocusDisplayLeft => tr!("action-focus-display-left"),
            Action::FocusDisplayRight => tr!("action-focus-display-right"),
            Action::FocusDisplayUp => tr!("action-focus-display-up"),
            Action::FocusDisplayDown => tr!("action-focus-display-down"),
            Action::MoveWindowToDisplayLeft => tr!("action-move-window-to-display-left"),
            Action::MoveWindowToDisplayRight => tr!("action-move-window-to-display-right"),
            Action::MoveWindowToDisplayUp => tr!("action-move-window-to-display-up"),
            Action::MoveWindowToDisplayDown => tr!("action-move-window-to-display-down"),
            Action::CycleSplit => tr!("action-cycle-split"),
            Action::GrowTile => tr!("action-grow-tile"),
            Action::ShrinkTile => tr!("action-shrink-tile"),
            Action::CycleTileMode => tr!("action-cycle-tile-mode"),
            Action::MaximizeTile => tr!("action-maximize-tile"),
            Action::ToggleFullscreen => tr!("action-toggle-fullscreen"),
            Action::ToggleFloating => tr!("action-toggle-floating"),
            Action::CloseWindow => tr!("action-close-window"),
            Action::ToggleDrawer => tr!("action-toggle-drawer"),
            Action::SendToDrawer => tr!("action-send-to-drawer"),
            Action::ToggleDock => tr!("action-toggle-dock"),
            Action::Home => tr!("action-home"),
            Action::Overview => tr!("action-overview"),
            Action::OverviewWhole => tr!("action-overview-whole"),
            Action::ControlCenter => tr!("action-control-center"),
            Action::Notifications => tr!("action-notifications"),
            Action::ToggleKeyboard => tr!("action-toggle-keyboard"),
            Action::EdgeMode => tr!("action-edge-mode"),
            Action::Screenshot => tr!("action-screenshot"),
            Action::ScreenshotWindow => tr!("action-screenshot-window"),
            Action::PickColor => tr!("action-pick-color"),
            Action::Tutorial => tr!("action-tutorial"),
            Action::Terminal => tr!("action-terminal"),
            Action::FloatingTerminal => tr!("action-floating-terminal"),
            Action::Restart => tr!("action-restart"),
            Action::CycleWindows => tr!("action-cycle-windows"),
            Action::CycleWindowsBack => tr!("action-cycle-windows-back"),
            Action::Lock => tr!("action-lock"),
            Action::Suspend => tr!("action-suspend"),
            Action::PowerMenu => tr!("action-power-menu"),
            Action::Clipboard => tr!("action-clipboard"),
            Action::Symbols => tr!("action-symbols"),
            Action::Hanja => tr!("action-hanja"),
            Action::NextLanguage => tr!("action-next-language"),
            Action::ToggleShaders => tr!("action-toggle-shaders"),
            Action::LockHold => tr!("action-lock-hold"),
            Action::KeepAwake => tr!("action-keep-awake"),
        }
    }
}

const GESTURE_COUNT: usize = {
    let (mut i, mut n) = (0, 1);
    while i < Action::ALL.len() {
        if Action::ALL[i].gesture() {
            n += 1;
        }
        i += 1;
    }
    n
};

const GESTURE_LIST: [&str; GESTURE_COUNT] = {
    let mut list = ["none"; GESTURE_COUNT];
    let (mut i, mut n) = (0, 1);
    while i < Action::ALL.len() {
        if Action::ALL[i].gesture() {
            list[n] = Action::ALL[i].name();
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
