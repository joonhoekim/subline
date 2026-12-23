use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use crate::{ClipboardEntry, ControlHit, MemStatus, PadLogStatus, PerfStatus, ShellState};

/// What the screen sharing picker picked.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ShareTarget {
    /// A display, by connector.
    Display(String),
    /// A window, by its ext-foreign-toplevel-list identifier.
    Window(String),
}

/// A screen shader the settings name: running, or why not.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ShaderState {
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    /// It reads the time with its knobs as they are, so the display draws every frame.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub animated: bool,
}

/// A shortcut an app bound, and the keys it has (none: asked for, but not given any).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AppShortcut {
    pub app_id: String,
    pub id: String,
    pub description: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub trigger: Option<String>,
    /// The app has a session that hears it now.
    #[serde(default)]
    pub live: bool,
}

pub type Reply = Result<Response, String>;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
// A reply lives from the request to its serialization; boxing `State` would allocate on every poll.
#[allow(clippy::large_enum_variant)]
pub enum Response {
    Version {
        schema: u32,
        compositor: String,
        /// The Wayland globals served, by interface name.
        #[serde(default)]
        protocols: Vec<String>,
    },
    State(ShellState),
    Layout(crate::Arrangement),
    Bindings(Vec<KeyBinding>),
    Handled,
    Perf(PerfStatus),
    PadLog(PadLogStatus),
    /// Preset names, or the one saved; the grid a preset went to.
    Presets(Vec<String>),
    Outputs(Outputs),
    Inputs(Vec<InputDevice>),
    HomeApps(Vec<HomeApp>),
    HomeMenu(Vec<ControlHit>),
    HomeButtons(Vec<ControlHit>),
    HomeFound(Vec<HomeRow>),
    Chosen(Option<ShareTarget>),
    /// The colour picked, red, green, blue.
    Color(Option<[u8; 3]>),
    AppShortcuts(Vec<AppShortcut>),
    Shaders(Vec<ShaderState>),
    Clipboard(Vec<ClipboardEntry>),
    /// A picture written, and its size in pixels.
    Shot {
        path: PathBuf,
        size: [u32; 2],
    },
    Mem(MemStatus),
    /// The timer started, by its id.
    Timer(u32),
    /// The id the window opened will have: its waiting tile's until it comes.
    Opened(u64),
    /// The backlight now, the dimmest the slider and keys reach, and its range's top, in its own
    /// units.
    Backlight {
        value: u64,
        dimmest: u64,
        max: u64,
    },
    /// The keyboard's backlight and its highest step.
    KeyboardBacklight {
        value: u32,
        max: u32,
    },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct InputDevice {
    pub name: String,
    pub touch: bool,
    /// A keyboard to type on: it has letters.
    pub keyboard: bool,
    pub pointer: bool,
    /// Where a touchscreen's touches land, by connector; none while that display is not shown.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub display: Option<String>,
    /// A touchpad while `touchpad.edge_continue` is on: whether its fingers' places can be read,
    /// without which no scroll goes on at its edge.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub contacts: Option<bool>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub touchpad: bool,
    /// The buttons of a mouse that `mouse.devices` can give something else to do, by the names
    /// it has for them.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub buttons: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HomeApp {
    /// The desktop file id.
    pub id: String,
    pub name: String,
    /// The icon, x, y, width, height in logical pixels from the display's corner; only icons
    /// wholly in sight are listed.
    pub rect: [i32; 4],
    /// Picked with the arrow keys, or first in a search: what Enter opens.
    #[serde(default)]
    pub chosen: bool,
    /// In the row of frequent apps over every app.
    #[serde(default)]
    pub frequent: bool,
}

/// A row home's search found besides apps.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HomeRow {
    pub title: String,
    pub note: String,
    /// x, y, width, height in logical pixels from the display's corner.
    pub rect: [i32; 4],
    pub chosen: bool,
}

/// One thing the settings app's search finds, as `subline-settings --search-index` lists it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SettingsEntry {
    /// The page's id, for `--page`.
    pub page: String,
    /// The knob found, for `--key`; none for the page itself.
    pub key: Option<String>,
    pub title: String,
    /// Where it is: "Gestures › Bottom Edge".
    pub place: String,
    /// Its page's icon name.
    pub icon: String,
    /// What it is found by, lowercased, one field a line.
    pub words: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Outputs {
    /// The main display first.
    pub outputs: Vec<OutputInfo>,
    /// Where the pointer is in the arrangement, logical pixels.
    pub pointer: [f64; 2],
    pub pointer_output: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct OutputInfo {
    /// The connector, e.g. DSI-1, DP-1.
    pub name: String,
    pub make: String,
    pub model: String,
    pub serial: String,
    /// The panel the touchscreen lies on.
    pub builtin: bool,
    /// The main display.
    pub primary: bool,
    /// The mode in pixels and its refresh in mHz.
    pub mode: [i32; 2],
    pub refresh_mhz: i32,
    pub scale: f64,
    pub transform: String,
    /// Where it lies in the arrangement and how big it is there: x, y, width, height.
    pub logical: [i32; 4],
    /// Off, it is plugged in but shows nothing; mode and scale are what it would have.
    #[serde(default = "on")]
    pub enabled: bool,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub modes: Vec<ModeInfo>,
    /// Width and height in millimetres, 0 if unknown.
    #[serde(default)]
    pub size_mm: [i32; 2],
    /// Variable refresh: on or off where the display can, nothing where it cannot.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub vrr: Option<bool>,
    /// The display it shows, by name: a mirror has no place of its own and lies where that
    /// display does.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mirror: Option<String>,
}

pub(crate) fn on() -> bool {
    true
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct ModeInfo {
    pub size: [i32; 2],
    pub refresh_mhz: i32,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub preferred: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct KeyBinding {
    /// As written in the settings, with `Mod` for the Mod key.
    pub combo: String,
    /// An action name, `spawn:<command>`, `cell:<n>`, `grid:<n>` or `send-to-grid:<n>`.
    pub action: String,
}
