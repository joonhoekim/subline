use serde::{Deserialize, Serialize};

/// What an action is about, for a list of them to be read in parts.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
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
    pub const ALL: [Self; 5] = [
        Self::Shell,
        Self::Focus,
        Self::Windows,
        Self::Tools,
        Self::System,
    ];
}

macro_rules! takes_gesture {
    (gesture) => {
        true
    };
    (keys) => {
        false
    };
}

/// The shell's actions, one row each: the name the settings and IPC write, its group, and
/// whether a three- or four-finger gesture can be bound to it (`gesture`) or keys and edge
/// zones alone (`keys`). The rows are in the order a settings screen lists them.
macro_rules! actions {
    ($($(#[doc = $doc:literal])* $variant:ident = $name:literal, $group:ident, $takes:ident;)*) => {
        #[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
        pub enum Action {
            $($(#[doc = $doc])* #[serde(rename = $name)] $variant,)*
        }

        impl Action {
            pub const ALL: &'static [Action] = &[$(Action::$variant,)*];

            pub const fn name(self) -> &'static str {
                match self {
                    $(Self::$variant => $name,)*
                }
            }

            pub const fn group(self) -> ActionGroup {
                match self {
                    $(Self::$variant => ActionGroup::$group,)*
                }
            }

            /// A three- or four-finger gesture can be bound to it.
            pub const fn gesture(self) -> bool {
                match self {
                    $(Self::$variant => takes_gesture!($takes),)*
                }
            }

            /// What it does where its name does not say, a line of the source each.
            pub const fn about(self) -> &'static str {
                match self {
                    $(Self::$variant => concat!($($doc, "\n",)*),)*
                }
            }
        }
    };
}

actions! {
    FocusLeft = "focus-left", Focus, gesture;
    FocusRight = "focus-right", Focus, gesture;
    FocusUp = "focus-up", Focus, gesture;
    FocusDown = "focus-down", Focus, gesture;
    /// The cell a login opens.
    FocusDefaultCell = "focus-default-cell", Focus, gesture;
    MoveTileLeft = "move-tile-left", Windows, keys;
    MoveTileRight = "move-tile-right", Windows, keys;
    MoveTileUp = "move-tile-up", Windows, keys;
    MoveTileDown = "move-tile-down", Windows, keys;
    /// The keyboard to the display that way, to the window focused last on the grid it shows
    /// (its cell's home if that has none).
    FocusDisplayLeft = "focus-display-left", Focus, gesture;
    FocusDisplayRight = "focus-display-right", Focus, gesture;
    FocusDisplayUp = "focus-display-up", Focus, gesture;
    FocusDisplayDown = "focus-display-down", Focus, gesture;
    /// The focused window to the grid on the display that way, into its current cell.
    MoveWindowToDisplayLeft = "move-window-to-display-left", Windows, keys;
    MoveWindowToDisplayRight = "move-window-to-display-right", Windows, keys;
    MoveWindowToDisplayUp = "move-window-to-display-up", Windows, keys;
    MoveWindowToDisplayDown = "move-window-to-display-down", Windows, keys;
    CycleSplit = "cycle-split", Windows, keys;
    GrowTile = "grow-tile", Windows, keys;
    ShrinkTile = "shrink-tile", Windows, keys;
    /// The current cell's tiles are split the next way: binary splits, or a main tile and the
    /// rest.
    CycleTileMode = "cycle-tile-mode", Windows, keys;
    /// The focused tile fills its cell, or goes back into the split.
    MaximizeTile = "maximize-tile", Windows, gesture;
    /// The focused window covers its whole display, or goes back to its tile.
    ToggleFullscreen = "toggle-fullscreen", Windows, gesture;
    /// The focused window floats above its cell's tiles, or goes back into the split.
    ToggleFloating = "toggle-floating", Windows, keys;
    CloseWindow = "close-window", Windows, keys;
    /// The drawer opened last comes out on the display at hand, or goes away.
    ToggleDrawer = "toggle-drawer", Windows, gesture;
    /// The window of the open drawer that has the keyboard becomes a tile of the cell at hand;
    /// with none, the focused tile goes into the first empty drawer no edge zone opens.
    SendToDrawer = "send-to-drawer", Windows, keys;
    ToggleDock = "toggle-dock", Shell, keys;
    Home = "home", Shell, gesture;
    Overview = "overview", Shell, gesture;
    /// To the whole grid from anywhere, and back to the cell view.
    OverviewWhole = "overview-whole", Shell, keys;
    ControlCenter = "control-center", Shell, gesture;
    Notifications = "notifications", Shell, gesture;
    ToggleKeyboard = "toggle-keyboard", Shell, gesture;
    /// The edge zones by keys: a way (IJKL or an arrow) picks an edge, a second one a third of it
    /// as seen from the middle of the screen. Again, it closes.
    EdgeMode = "edge-mode", Shell, keys;
    /// Capture mode on the display at hand: a region, a window, the display or every display,
    /// a photo or a video.
    Screenshot = "screenshot", Tools, keys;
    /// The window with the keyboard alone, or the display at hand without one.
    ScreenshotWindow = "screenshot-window", Tools, keys;
    /// The colour picker on the display at hand; again, it closes.
    PickColor = "pick-color", Tools, keys;
    /// The tour, from the first chapter not done; up already, it goes away.
    Tutorial = "tutorial", Shell, keys;
    /// `$TERMINAL`, xdg-terminal-exec or the first known terminal installed.
    Terminal = "terminal", Tools, keys;
    /// The same terminal, floating in the cell at hand.
    FloatingTerminal = "floating-terminal", Tools, keys;
    /// As the `restart` request.
    Restart = "restart", System, keys;
    /// The window that last had the keyboard before this one (Alt+Tab), then the one before
    /// while the modifier is held.
    CycleWindows = "cycle-windows", Windows, keys;
    /// The other way round (Alt+Shift+Tab).
    CycleWindowsBack = "cycle-windows-back", Windows, keys;
    /// Locks the session: the shell's own lock screen, or `lock.command`.
    Lock = "lock", System, keys;
    /// Sleeps through logind, locking first as `lock.on_sleep` says.
    Suspend = "suspend", System, keys;
    /// The control center's power menu, for the keyboard: its letters act (lock, sleep at once;
    /// log out, restart, power off held), Esc closes. Again, it closes.
    PowerMenu = "power-menu", Shell, keys;
    /// The clipboard history's panel; again, it closes.
    Clipboard = "clipboard", Shell, keys;
    /// Special characters and emoji to type, by name or group; again, it closes.
    Symbols = "symbols", Shell, keys;
    Hanja = "hanja", Shell, keys;
    /// The next of the input languages; where an input method has the keys, the next layout.
    NextLanguage = "next-language", Shell, keys;
    /// The user's shaders set aside, or back: the screen draws as if none were set. Also the
    /// fixed Ctrl+Alt+Shift+Esc, which nothing takes.
    ToggleShaders = "toggle-shaders", Tools, keys;
    /// Nothing locks by itself (idle, the power key, sleep, the lid) until it is toggled again or
    /// the session is locked by name.
    LockHold = "lock-hold", System, keys;
    /// The screen does not go off by itself nor the machine to sleep while idle, until toggled
    /// again.
    KeepAwake = "keep-awake", System, keys;
}

impl Action {
    pub fn named(name: &str) -> Option<Self> {
        Self::ALL.iter().copied().find(|a| a.name() == name)
    }
}
