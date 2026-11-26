use std::{
    env, fs,
    io::{self, BufRead, BufReader, Write},
    os::unix::net::UnixStream,
    path::{Path, PathBuf},
    time::Duration,
};

use serde::{Deserialize, Serialize};

pub const SCHEMA_VERSION: u32 = 1;
pub const SOCKET_ENV: &str = "SUBLINE_SOCKET";

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Request {
    Version,
    State,
    Bindings,
    Action(Action),
    /// Goes to cell `n`, counted from 1, as `cell:<n>` bound to a key does.
    Cell(usize),
    /// Shows grid `n`, counted from 1, on the focused display, as `grid:<n>` does.
    Grid(usize),
    /// Sends the focused window to grid `n`, counted from 1, as `send-to-grid:<n>` does.
    SendToGrid(usize),
    /// The drawer the state lists as `n` comes out on the display at hand or goes away.
    Drawer(usize),
    /// What a key bound to this does (`drawer:terminal`, `terminal:htop`, `grid:2`, an action's
    /// name).
    Perform(String),
    /// What a button of the open drawer's bar does: "take-out", "maximize", "hide" or "close".
    DrawerButton {
        drawer: usize,
        button: String,
    },
    /// The main display, or the one named.
    Screenshot {
        path: PathBuf,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        output: Option<String>,
        /// Headless only: the picture the display shows, as last drawn into its buffer (after
        /// the screen shader, in its own pixels), instead of the frame drawn anew.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        shown: bool,
    },
    /// A picture of `target` written to `path`, or to the pictures folder's Screenshots.
    Shot {
        target: ShotTarget,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        path: Option<PathBuf>,
    },
    Replay {
        path: PathBuf,
    },
    EventStream,
    Perf(PerfCommand),
    PadLog(PadLogCommand),
    /// Grid arrangements kept by name, in `$XDG_CONFIG_HOME/subline/presets`.
    Preset(PresetCommand),
    Outputs,
    /// Headless only: a display plugged in, `size` in pixels, to the right of the others.
    OutputAdd {
        size: [i32; 2],
        #[serde(default, skip_serializing_if = "Option::is_none")]
        scale: Option<f64>,
    },
    /// Headless only: a monitor like display `of` (the same EDID) plugged in, at MST port
    /// path `mst` (as `1-2`) or on a connector of its own.
    OutputAddTwin {
        of: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        mst: Option<String>,
    },
    /// Headless only: a display unplugged; the main one cannot be.
    OutputRemove {
        name: String,
    },
    /// Sets displays up, all at once; what a change leaves out stays as it is. The arrangement
    /// is remembered for the monitors plugged in.
    OutputSet(Vec<OutputChange>),
    /// The touch display as the other display's keyboard and touchpad, or back, as the control
    /// center's tile does.
    InputPad(bool),
    /// The pointer moved by this much, as a mouse moves it.
    PointerMotion {
        dx: f64,
        dy: f64,
    },
    /// The left button (or the right, `secondary`) pressed or let go, as a mouse does.
    PointerButton {
        pressed: bool,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        secondary: bool,
    },
    /// The wheel turned by this much where the pointer is, logical pixels (down and right positive).
    PointerAxis {
        dx: f64,
        dy: f64,
    },
    /// A pen's event, as a tablet's tool tells it: for tests and for measuring the way from the
    /// pen to the screen where no tablet is.
    Pen(PenInput),
    /// A pen tablet plugged in (it is there from the first `Pen` otherwise) or taken away, as an
    /// input daemon that starts over does with its own.
    PenTablet(bool),
    /// One of the system's keys (evdev `code`: the device's power 116 and volume 115, 114, 113,
    /// a keyboard's brightness 225, 224, 243, mic mute 248, media 164, 163, 165, 166, 200, 201)
    /// pressed and let go, as the hardware does.
    DeviceKey {
        code: u32,
    },
    /// A keyboard key (evdev `code`) pressed or let go, as a physical keyboard sends it.
    Key {
        code: u32,
        pressed: bool,
    },
    /// A keyboard key pressed and let go with nothing between: no repeat can come in, however
    /// long the press takes.
    KeyTap {
        code: u32,
    },
    /// An accelerometer reading in iio-sensor-proxy's names (`normal`, `left-up`, `bottom-up`,
    /// `right-up`), taken as the accelerometer's: the built-in panel turns while it follows the
    /// sensor (`auto_rotate` in the state).
    Sensor(String),
    /// The rotation lock put on or taken off, as the control center's tile does; none flips it.
    RotationLock(Option<bool>),
    /// An ambient light reading [lux], taken as iio-sensor-proxy's `LightLevel`: automatic
    /// brightness follows it while it is on.
    Light(f64),
    /// The built-in panel's backlight in its own units: read, or set to exactly this, below the
    /// dimmest the slider and keys go (0 included).
    Backlight(Option<u64>),
    /// A touchpad gesture's event, as libinput tells it: three fingers or more are the shell's,
    /// the rest go to the app under the pointer (pointer-gestures). `time_us` stands for the
    /// event's time, so a test can say how fast the fingers went; the compositor's clock without it.
    Touchpad {
        gesture: PadGesture,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        time_us: Option<u64>,
    },
    /// A two-finger scroll on a touchpad going on by this much, as libinput tells it (logical
    /// pixels, natural scrolling already in the sign); both none is its stop: the fingers lifted.
    PadScroll {
        dx: f64,
        dy: f64,
    },
    /// Headless only: the fingers on a touchpad `size` mm wide and tall, each x and y mm from its
    /// top left corner, as its event node tells them frame by frame; none have lifted. Needs
    /// `touchpad.edge_continue`.
    PadContacts {
        size: [f64; 2],
        at: Vec<[f64; 2]>,
    },
    /// A switch turned, as libinput tells it: the lid closed (on) or opened, tablet mode on or off.
    Switch {
        switch: SwitchKind,
        on: bool,
    },
    /// The screen blanked (false) or lit (true), as the power key and idle do.
    ScreenPower(bool),
    /// Headless only: what the power policy hears from outside, without the outside.
    Power(PowerHook),
    /// The input devices libinput has, each touchscreen with the display its touches land on.
    Inputs,
    /// Home's app icons where they lie on the focused display, while it shows home.
    HomeApps,
    /// The rows of the app menu open on home, by their words, from the display's corner.
    HomeMenu,
    /// Home's buttons ("categories", by the search) from the display's corner, while it shows them.
    HomeButtons,
    /// The settings file was just written: read it now rather than at the next look.
    SettingsWritten,
    /// The rows home's search found besides apps, while it shows them.
    HomeFound,
    /// Asks window `id` to close, as close-window asks the focused one.
    CloseWindow(u64),
    /// Window `id` comes forward, its grid onto the display at hand as a task bar's click does.
    FocusWindow(u64),
    /// The compositor runs its binary again in the same process, the installed file if it was
    /// replaced: the login session stays, windows' apps are opened again by session restore.
    /// Answered before it goes; refused while locked.
    Restart,
    /// As `Restart`, into `binary` instead: an executable file at an absolute path, the
    /// compositor's user's or root's, in a directory of theirs, neither writable by others.
    /// Refused otherwise, and nothing happens. Later restarts run it again.
    RestartInto {
        binary: PathBuf,
    },
    /// Shows the screen sharing picker and answers with what was picked, once it is (no
    /// time limit), or none when it was put away. Only the kinds asked for are offered;
    /// refused while locked or while one is up.
    ChooseShare {
        #[serde(default)]
        displays: bool,
        #[serde(default)]
        windows: bool,
    },
    /// Shows the colour picker on the display at hand and answers with the colour picked, once
    /// it is, or none when it was put away. Nothing goes on the clipboard. Refused while locked
    /// or while a picker, capture mode or the screen sharing picker is up.
    PickColor,
    /// The tour: started (at the chapter or the "chapter.step" named, or the first chapter not
    /// done), past its step, or stopped.
    Tutorial(TutorialCommand),
    /// The shortcuts apps bound through the portal, by app.
    AppShortcuts,
    /// The screen shaders the settings name, in order, and whether each runs.
    Shaders,
    /// Forgets an app's shortcut; its live sessions hear the change.
    AppShortcutRemove {
        app_id: String,
        id: String,
    },
    /// The clipboard history, newest first.
    ClipboardList,
    /// Forgets the clipboard history.
    ClipboardClear,
    /// Puts entry `n` (counted from 0, newest first) on the clipboard, as choosing it in the
    /// panel does.
    ClipboardPick(usize),
    /// Where the compositor's memory is, now.
    Mem,
}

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

/// The screen sharing picker while it is up.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChooserState {
    /// The display it is on.
    pub output: String,
    pub cards: Vec<ChooserCard>,
    /// The card the keys have picked.
    pub at: usize,
    /// How far up it is, in thousandths: 1000 all the way.
    pub shown: u32,
}

/// Capture mode while it is up.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CaptureState {
    pub output: String,
    pub kind: CaptureKind,
    /// A photo is saved to a file too, not only put on the clipboard.
    pub save: bool,
    /// The rectangle being drawn, x, y, width, height in logical pixels from the display's corner.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rect: Option<[i32; 4]>,
    /// The window a tap would take, lit.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub under: Option<[i32; 4]>,
    pub buttons: Vec<ButtonRect>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum CaptureKind {
    Photo,
    Video,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum TutorialCommand {
    Start(Option<String>),
    Next,
    Stop,
}

/// The tour's card while a tour is under way.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TutorialState {
    pub chapter: String,
    /// None once the chapter is done.
    pub step: Option<String>,
    /// The step is done and shown so a moment.
    pub passed: bool,
    /// Out of the way while capture mode or the colour picker is up.
    #[serde(default)]
    pub hidden: bool,
    /// The step's state is what it waits for, whether or not it has been shown long enough.
    #[serde(default)]
    pub met: bool,
    /// Steps of the chapter done, steps in the chapter (those that apply).
    pub dots: [usize; 2],
    pub text: String,
    /// How the step's action is done: keys and gestures, as bound; words saying none is bound
    /// when `bound` is false.
    pub how: String,
    #[serde(default)]
    pub bound: bool,
    pub rect: [i32; 4],
    /// close, contents, back, next, skip, done.
    pub buttons: Vec<ButtonRect>,
}

/// The colour picker while it is up.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PickerState {
    pub output: String,
    /// Its picture of the display is taken: picking has begun.
    pub ready: bool,
    /// The pixel under the magnifier, x, y in the display's own pixels (upright) from its
    /// corner, and its colour.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub px: Option<[i32; 2]>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub color: Option<[u8; 3]>,
    /// The result shown: each format's value and its copy button, `copied` once pressed.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub rows: Vec<PickerRow>,
    /// close, and while the result is shown its copy buttons by format.
    pub buttons: Vec<ButtonRect>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PickerRow {
    pub format: String,
    pub value: String,
    pub copied: bool,
}

/// A button of the shell's own (capture mode's bar, the colour picker's, the tour's card),
/// where it is on its display.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ButtonRect {
    /// What the surface calls it: capture mode's display, all, photo, video, save, stop, close.
    pub name: String,
    pub rect: [i32; 4],
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChooserCard {
    pub target: ShareTarget,
    pub label: String,
    /// Where it lies, x, y, width, height in logical pixels from the display's corner.
    pub rect: [i32; 4],
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum PadGesture {
    SwipeBegin {
        fingers: u32,
    },
    SwipeUpdate {
        dx: f64,
        dy: f64,
    },
    SwipeEnd {
        cancelled: bool,
    },
    PinchBegin {
        fingers: u32,
    },
    /// `scale` against the begin's spread, `rotation` in degrees clockwise since the last update.
    PinchUpdate {
        dx: f64,
        dy: f64,
        scale: f64,
        rotation: f64,
    },
    PinchEnd {
        cancelled: bool,
    },
    HoldBegin {
        fingers: u32,
    },
    HoldEnd {
        cancelled: bool,
    },
}

/// Headless only: the clock the power policy reads, logind's signals, and the shell's own lock
/// let go or broken, for tests that must not wait, sleep or know a password.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum PowerHook {
    /// The policy's clock moves on this many milliseconds, as if nobody touched anything.
    Advance {
        ms: u64,
    },
    PrepareForSleep(bool),
    PrepareForShutdown(bool),
    /// logind's Lock and Unlock of the session.
    SessionLock,
    SessionUnlock,
    /// On the charger or not.
    Ac(bool),
    /// The shell's own lock lets go, as the right password would.
    Unlock,
    /// The shell's own lock fails, as a panic in it would.
    Break,
}

/// The power policy as it stands.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct PowerState {
    /// `on`, `dim` or `off`.
    pub screen: String,
    /// `unlocked`, `locking` or `locked`.
    pub lock: String,
    /// `awake`, `preparing` or `asleep`.
    pub sleep: String,
    /// What fills the lock: `own`, `client`, `waiting` (black until `lock.command`'s client
    /// locks), `standing-in` (its client died), `broken` (black, the own lock failed).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub holder: Option<String>,
    /// The own lock's unlock flow: `locked`, `typing`, `checking`, `wrong`, `waiting`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub unlock: Option<String>,
    /// Characters typed into the password.
    #[serde(default)]
    pub typed: usize,
    /// Wrong passwords in a row.
    #[serde(default)]
    pub tries: u32,
    /// The style the own lock is drawn in: `a`–`e`, or a style file's name.
    #[serde(default)]
    pub style: String,
    /// What the own lock screen wrote in its last frame, while it is up.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub texts: Vec<String>,
    /// How much of what fills the lock shows, in thousandths: over its black while it comes,
    /// over the session while it goes once unlocked.
    #[serde(default)]
    pub lock_shown: u32,
    /// logind's delay inhibitor for sleep is held (asked for, headless).
    #[serde(default)]
    pub sleep_delay: bool,
    /// Times the shell asked logind to sleep.
    #[serde(default)]
    pub suspends: u32,
    /// The last of `reboot` and `power-off` the shell asked logind for (the power menu).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub system: Option<String>,
    /// The logind session whose Lock and Unlock the shell hears (`loginctl unlock-session` it).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub session: Option<String>,
    /// Apps holding the portal's inhibit, each as "app-id: idle, suspend" (the flags held).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub inhibitors: Vec<String>,
    /// The session does not lock by itself until this is turned off (`lock-hold`).
    #[serde(default)]
    pub lock_hold: bool,
    /// The screen stays on and the machine awake by itself until this is turned off
    /// (`keep-awake`).
    #[serde(default)]
    pub keep_awake: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum SwitchKind {
    Lid,
    TabletMode,
}

/// Frame timing: recording costs nothing until `on`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum PerfCommand {
    On,
    Off,
    Status,
    Reset,
    /// Writes the kept frames as JSON lines.
    Dump {
        path: PathBuf,
    },
    Overlay(bool),
}

/// The record of scrolls going on at a touchpad's edge (`touchpad.edge_continue`): keeping costs
/// nothing until `on`, which starts anew.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum PadLogCommand {
    On,
    Off,
    Status,
    /// Writes the kept events as JSON lines: the fingers' every frame, the fingers' own scroll,
    /// each rest judged, each scroll sent on, what ended it and how the app heard the stop.
    Dump {
        path: PathBuf,
    },
}

/// Grids are counted from 1; none is the grid at hand.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum PresetCommand {
    /// The grid's arrangement under `name`, or else the next number; answered with the name.
    Save {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        name: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        grid: Option<usize>,
    },
    /// Its apps started again in their places: in `grid`, else the grid at hand if it is empty,
    /// else a new grid; answered with the grid's number.
    Load {
        name: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        grid: Option<usize>,
    },
    List,
    Remove {
        name: String,
    },
    Rename {
        from: String,
        to: String,
    },
}

pub type Reply = Result<Response, String>;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Response {
    Version {
        schema: u32,
        compositor: String,
        /// The Wayland globals served, by interface name.
        #[serde(default)]
        protocols: Vec<String>,
    },
    State(ShellState),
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
    /// The backlight now, the dimmest the slider and keys reach, and its range's top, in its own
    /// units.
    Backlight {
        value: u64,
        dimmest: u64,
        max: u64,
    },
}

/// What a picture is of.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ShotTarget {
    /// The display named, or the one at hand.
    Display(Option<String>),
    /// Every display (mirrors aside) as they lie, at the largest scale among them.
    All,
    /// The window by its id, or the one with the keyboard.
    Window(Option<u64>),
    /// Part of the display named: x, y, width, height in logical pixels from its corner.
    Region { output: String, rect: [i32; 4] },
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

fn on() -> bool {
    true
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct ModeInfo {
    pub size: [i32; 2],
    pub refresh_mhz: i32,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub preferred: bool,
}

/// A display's set-up to change, by connector name.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct OutputChange {
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub enabled: Option<bool>,
    /// `WxH` or `WxH@Hz`: of that size, the nearest refresh (else the highest).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mode: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scale: Option<f64>,
    /// normal, 90, 180, 270, flipped, flipped-90, flipped-180, flipped-270.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub transform: Option<String>,
    /// Top left in the arrangement; the displays then settle side by side without overlap.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub position: Option<[i32; 2]>,
    /// The display to show instead of a place of its own, by name; empty to stop mirroring.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mirror: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PadLogStatus {
    pub on: bool,
    /// Events kept for `dump` (at most the last 60000).
    pub kept: usize,
    /// The scrolls that went on since `on` (at most the last 50).
    pub trials: Vec<PadTrial>,
}

/// One scroll that went on at a touchpad's edge. Speeds are logical pixels a second.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PadTrial {
    /// When it began, on the clock input events carry.
    pub at_ms: u64,
    /// From the finger nearest the edge to it as they rested.
    pub to_edge_mm: f64,
    /// The speed it went on at.
    pub speed: f64,
    pub ran_ms: u64,
    pub sent_px: f64,
    /// What ended it (lifted, moved, more-fingers, libinput-stop, taken); none while it goes.
    pub end: Option<String>,
    /// How far a finger was from where it rested when it ended.
    pub moved_mm: f64,
    /// How long after its last scroll the app heard the stop, and how far the app was scrolled
    /// in the 200 ms before the stop: what an app would throw the content on by.
    pub stop_after_ms: Option<u64>,
    pub late_px: f64,
}

/// What a pen does, for `Request::Pen`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum PenKind {
    /// Comes into range.
    In,
    /// Leaves it.
    Out,
    Motion,
    /// The tip touches.
    Down,
    Up,
    /// A button of the pen (evdev code: 0x14b the first, 0x14c the second) pressed or let go.
    Button {
        code: u32,
        pressed: bool,
    },
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PenInput {
    pub kind: PenKind,
    /// Where, 0..1 of the built-in display as it is mounted (a touch trace's coordinates).
    pub at: [f64; 2],
    #[serde(default)]
    pub pressure: f64,
    /// Degrees from upright along the tablet's x and y.
    #[serde(default)]
    pub tilt: [f64; 2],
    /// The pen's other end.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub eraser: bool,
    /// The event's time on the monotonic clock, as the kernel stamps a device's; now without it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub time_us: Option<u64>,
}

/// A summary of the frames kept since the last reset (at most the last 2000).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PerfStatus {
    pub on: bool,
    pub overlay: bool,
    /// Frames recorded since the reset; `kept` of them are summarised.
    pub frames: u64,
    pub kept: usize,
    pub refresh_us: u64,
    /// Presentation gaps up to 8.4 ms, 16.7 ms, 33.4 ms and longer; gaps after idle are left out.
    pub gaps: [u64; 4],
    pub build: Spread,
    pub render: Option<Spread>,
    pub parts: Vec<PartStat>,
    /// Frames whose work (build, render, submit) took longer than one refresh interval.
    pub slow: u64,
    /// The largest part of each slow frame, with how many slow frames it was the largest in.
    pub culprits: Vec<(String, u64)>,
    /// Frames that drew home, a cell cover or the background picture anew.
    pub bakes: Vec<(String, u64)>,
    /// What the shell's caches made anew while building the main display's frames, by kind.
    #[serde(default)]
    pub rasters: Vec<RasterStat>,
    /// Frames (on the device) with an element other than the cursor put on a plane as it is, with
    /// one drawn because its format suits no plane, and with one whose plane failed.
    #[serde(default)]
    pub scanout: [u64; 3],
    /// Each display's frames on their own; the summary above is the main display's.
    #[serde(default)]
    pub outputs: Vec<OutputPerf>,
    /// Frames, on any display, shown a vblank or more later than the one they were drawn for.
    #[serde(default)]
    pub missed: u64,
    /// How long before its vblank the main display begins a resting frame, and the margin in
    /// that, once it has drawn enough to say.
    #[serde(default)]
    pub lead_us: Option<(u64, u64)>,
    /// Input to the screen, once a sample was followed there.
    #[serde(default)]
    pub input: Option<InputPerf>,
}

/// How long input took to be seen, over the samples kept since the reset (at most the last
/// 2000): a pen's sample given to a client, followed until the first frame that
/// client committed afterwards reached the screen. That frame need not hold the sample (the
/// client may have begun it before): the times are what the compositor adds at the least.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct InputPerf {
    /// Samples followed to the screen, and those whose client committed nothing within a second.
    pub samples: u64,
    pub unanswered: u64,
    /// The event's own time (the kernel's) to the compositor reading it.
    pub read: Spread,
    /// Read to its client's socket flushed.
    pub flush: Spread,
    /// Flushed to the client's next commit.
    pub commit: Spread,
    /// That commit to the vblank that showed it.
    pub shown: Spread,
    /// The event's time to that vblank.
    pub total: Spread,
}

/// A kind of picture (labels, shapes, glyphs, figures) or measured text the shell's caches made
/// anew, a miss, over the frames kept.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RasterStat {
    pub kind: String,
    /// Made in one frame.
    pub p50: u32,
    pub p90: u32,
    pub max: u32,
    /// Frames that made any, all made, and those made in slow frames.
    pub frames: u64,
    pub total: u64,
    pub slow: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OutputPerf {
    pub name: String,
    pub frames: u64,
    /// As `PerfStatus::gaps`, between this display's own frames.
    pub gaps: [u64; 4],
    pub render: Option<Spread>,
}

/// Where the compositor's memory is: the process as the kernel sees it, and what the shell
/// keeps of its own.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct MemStatus {
    pub process: ProcessMem,
    /// Pictures the shell drew into textures of its own (home, covers, the keyboard, the
    /// background), by kind.
    pub pictures: Vec<MemRow>,
    /// What the shell rasterized and keeps on the CPU (labels, shapes, icons), by cache; each is
    /// also a texture once a GPU renderer has drawn it.
    pub caches: Vec<MemRow>,
}

/// From `/proc/self`, in KiB.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct ProcessMem {
    pub rss_kb: u64,
    pub anon_kb: u64,
    pub file_kb: u64,
    pub shmem_kb: u64,
    /// The most resident at once.
    pub peak_kb: u64,
    /// `[heap]`'s resident part.
    pub heap_kb: u64,
    /// Font files mapped, and how much of them is resident.
    pub font_files: u64,
    pub fonts_kb: u64,
    /// The DRM objects the process holds a handle to (fdinfo `drm-total-*`, `drm-resident-*`),
    /// client buffers it imported among them; none where the driver does not tell.
    pub gpu_total_kb: Option<u64>,
    pub gpu_resident_kb: Option<u64>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MemRow {
    pub name: String,
    pub count: u64,
    pub bytes: u64,
    /// Held by the GPU rather than on the heap.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub gpu: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct Spread {
    pub p50_us: u64,
    pub p90_us: u64,
    pub p99_us: u64,
    pub max_us: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PartStat {
    pub name: String,
    pub total_us: u64,
    pub worst_us: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct KeyBinding {
    /// As written in the settings, with `Mod` for the Mod key.
    pub combo: String,
    /// An action name, `spawn:<command>`, `cell:<n>`, `grid:<n>` or `send-to-grid:<n>`.
    pub action: String,
}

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
    /// The focused tile fills its cell, or goes back into the split.
    MaximizeTile = "maximize-tile", Windows, gesture;
    /// The focused window covers its whole display, or goes back to its tile.
    ToggleFullscreen = "toggle-fullscreen", Windows, gesture;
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

/// The focused surface's text input, as the shell has it: to tell why the keyboard does or does
/// not come up for an app, and why the view is or is not lifted over it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TextInputState {
    /// The window whose surface has the keyboard focus, if it is a window's.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub app_id: Option<String>,
    /// How many text inputs the focused client made.
    pub inputs: u32,
    /// One of them is enabled: the app has a field to type into.
    pub enabled: bool,
    /// The enabled one's cursor, surface-local: x, y, width, height.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cursor: Option<[i32; 4]>,
    /// Its content purpose and hints, as the protocol names them.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub purpose: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub hints: Vec<String>,
    /// How far the view is lifted for its cursor, logical pixels; None while the focused window
    /// is not one laid out on the keyboard's display with a cursor.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lift: Option<i32>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ShellState {
    /// The cells, row by row.
    pub cells: Vec<CellState>,
    /// The current cell.
    pub current_cell: usize,
    /// Rows and columns.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub grid: Option<[usize; 2]>,
    pub focused_window: Option<u64>,
    pub animating: bool,
    pub view: View,
    /// In the overview, zoomed out to the whole grid: a stage beyond the overview, or the
    /// overview itself where it fits the grid.
    #[serde(default)]
    pub whole: bool,
    pub dock: bool,
    /// How much of the dock shows, in thousandths, out or not: below 1000 while cells move under it.
    #[serde(default)]
    pub dock_fade: u32,
    /// How far the dock is up over the cell view, in thousandths: following a pull from the bottom
    /// edge, or springing out or away.
    #[serde(default)]
    pub dock_up: u32,
    pub control_center: bool,
    pub notifications: bool,
    pub osk: bool,
    /// The on-screen keyboard, and the physical one's built-in composition, type Hangul.
    #[serde(default)]
    pub osk_hangul: bool,
    /// Where it types takes only keys (no text-input), so the keyboard shows Latin whatever
    /// `osk_hangul` says.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub osk_latin_only: bool,
    /// How much of the on-screen keyboard is in, in thousandths: following a finger that pulls it
    /// from the right edge or pushes it away, or springing.
    #[serde(default)]
    pub osk_reveal: u32,
    /// The on-screen keyboard's menu, while it is open: its rows by name, where they are.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub osk_menu: Vec<ControlHit>,
    /// In the overview, the grids' buttons ("grid:<n>") and the open grid menu's rows
    /// ("menu:<words>"), from the display's corner.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub overview_hits: Vec<ControlHit>,
    /// What the app with the keyboard focus says through text-input, while a surface has it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text_input: Option<TextInputState>,
    pub notification_list: Vec<Notification>,
    /// The notification on the banner, while it is out.
    pub banner: Option<u32>,
    /// How many times home has been drawn anew, for checking that moving it does not redraw it.
    #[serde(default)]
    pub home_bakes: u64,
    /// What the current place shows while it is an empty one in home: "home", "none" (the
    /// background and the dock) or "cover".
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub empty: Option<String>,
    /// How many times an empty cell's cover has been drawn anew.
    #[serde(default)]
    pub cover_bakes: u64,
    /// How many times the on-screen keyboard's keys or labels have been drawn anew.
    #[serde(default)]
    pub osk_bakes: u64,
    /// How many big rounded shapes (the overview's empty cells) have been rasterized.
    #[serde(default)]
    pub shape_bakes: u64,
    /// The grid the focused display shows, counted from 0; `cells` and
    /// `current_cell` are its.
    #[serde(default)]
    pub grid_index: usize,
    /// The grids there are, by number.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub grids: Vec<GridState>,
    /// Each display, the main one first, with the grid it shows.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub displays: Vec<DisplayGrid>,
    /// The notifications panel's tab on the focused display, kept while it is closed:
    /// "notifications", "calendar", "monitor", "media" or "tray".
    #[serde(default)]
    pub panel_tab: String,
    /// The notifications panel's tabs while it is open on the focused display, by their names
    /// as `panel_tab` gives them; none while it has one tab.
    #[serde(default)]
    pub panel_tabs: Vec<ButtonRect>,
    /// On how many displays the system tab is in sight (and so the monitor is read).
    #[serde(default)]
    pub monitor_watchers: usize,
    /// The media player shown and commanded, by its bus name.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub media_player: Option<String>,
    /// The month the calendar tab on the focused display shows or comes to rest on, "2026-10".
    #[serde(default)]
    pub calendar_month: String,
    /// The day picked there, "2026-10-13".
    #[serde(default)]
    pub calendar_day: String,
    /// How many occurrences the calendar provider read for the days in sight.
    #[serde(default)]
    pub calendar_events: usize,
    /// Where windows go on the focused display, x, y, width, height from its corner: the
    /// display less the top bar and layer surfaces' exclusive zones.
    #[serde(default)]
    pub work_area: [i32; 4],
    /// The session is locked, by the shell's own lock screen or a lock client.
    #[serde(default)]
    pub locked: bool,
    #[serde(default)]
    pub power: PowerState,
    /// Since the last touch, key, pointer move or button: how long the owner has left the
    /// device alone.
    #[serde(default)]
    pub idle_ms: u64,
    /// The screen is blanked.
    #[serde(default)]
    pub screen_off: bool,
    /// The built-in panel keeps its turn whatever the sensor says.
    #[serde(default)]
    pub rotation_lock: bool,
    /// The accelerometer turns the built-in panel now: rotation is not locked and
    /// `display.auto_rotate` lets it (held as a tablet, or always).
    #[serde(default)]
    pub auto_rotate: bool,
    /// Long presses armed whose time has not come: a test holds a finger until there are none.
    #[serde(default)]
    pub long_presses_waiting: u32,
    /// Times the settings file was read with something changed.
    #[serde(default)]
    pub settings_reads: u64,
    /// What the top bar's status glyphs show, left to right: "bluetooth" or "bluetooth-connected",
    /// "wifi-0".."wifi-4", "wifi-connecting" or "wifi-disconnected", "battery-<percent>" with
    /// "-low", "-charging" or "-plugged".
    #[serde(default)]
    pub status: Vec<String>,
    /// The input pad while it is up.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub input_pad: Option<InputPad>,
    /// The top bar's resource readings, each after its name ("cpu 23% 48°", "ram 61%"), before any is left
    /// out for room.
    #[serde(default)]
    pub top_bar_monitor: Vec<String>,
    /// The power saver is on.
    #[serde(default)]
    pub saving: bool,
    /// How many times a status glyph has been drawn anew.
    #[serde(default)]
    pub glyph_bakes: u64,
    /// How many times a figure of the system tab (a gauge, a chart, dots) has been drawn anew.
    #[serde(default)]
    pub figure_bakes: u64,
    /// Alt+Tab's strip while it is up: the windows' ids by when they last had the keyboard, and
    /// which is picked.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub switcher: Option<Switcher>,
    /// What the level shown at the top shows while it is: "volume", "brightness" or "mic".
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub osd: Option<String>,
    /// How much of it shows, in thousandths: coming in, all of it, or fading.
    #[serde(default)]
    pub osd_shown: u32,
    /// Its bar as drawn, in thousandths, on its way to the level after a key.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub osd_level: Option<u32>,
    /// The built-in panel's backlight as the shell has it, in thousandths; none without one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub brightness: Option<u32>,
    /// The screen's colour: night light, the filters, and where each display shows them.
    #[serde(default)]
    pub color: ColorState,
    /// Automatic brightness, while it is on.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub auto_brightness: Option<AutoBrightness>,
    /// Control center on the focused display, while it is out.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub control: Option<ControlState>,
    /// The screen sharing picker, while it is up.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub chooser: Option<ChooserState>,
    /// The card that joins a Wi-Fi network, while it is up.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub join: Option<JoinState>,
    /// The own lock's power menu while locked: its button, and open, "suspend", "restart", "poweroff".
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lock_power: Option<Vec<ControlHit>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub capture: Option<CaptureState>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub picker: Option<PickerState>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tutorial: Option<TutorialState>,
    /// The tray's items and, on the focused display, its tab, while there are items.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tray: Option<TrayState>,
    /// The clipboard history, and its panel on the focused display while it is out.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub clipboard: Option<ClipboardState>,
    /// Windows that asked for attention, by id, newest first.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub attention: Vec<u64>,
    /// Picture in picture windows, the one in front last.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub pip: Vec<PipState>,
    /// The drawers that hold a window or are out, by number.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub drawers: Vec<DrawerState>,
    /// While a window's tile is lifted in the overview, the dock's place to drop it into a drawer,
    /// from the display's corner.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub drawer_drop: Option<[i32; 4]>,
}

/// A drawer: a numbered place that holds one window out of the grids, out over a display's
/// windows from one of its edges or away.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DrawerState {
    /// What the requests call it, from 1: no more than a handle, kept while the session runs.
    pub drawer: usize,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub window: Option<Window>,
    /// Out, or on its way out.
    #[serde(default)]
    pub open: bool,
    /// The display it is out on, or was last: its connector.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub display: Option<String>,
    /// The edge it comes from: "left", "right", "top" or "bottom".
    pub edge: String,
    /// Where it is drawn with its bar and where it rests while out, x, y, width, height from its
    /// display's corner; zeros while it is away.
    pub rect: [i32; 4],
    pub rest: [i32; 4],
    /// The size its window was last asked for.
    pub size: [i32; 2],
    #[serde(default)]
    pub maximized: bool,
    /// Keys go to its window.
    #[serde(default)]
    pub keys: bool,
    /// Away and told to stop drawing.
    #[serde(default)]
    pub paused: bool,
    /// Held by a finger, or springing.
    #[serde(default)]
    pub moving: bool,
    /// An edge zone or a key's binding opens it, so the dock does not list it.
    #[serde(default)]
    pub bound: bool,
    /// The edge zone whose it is.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub zone: Option<String>,
    /// Its icon on the dock of the display at hand, from the display's corner, while the dock
    /// lists it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dock: Option<[i32; 4]>,
    /// The one the keys without a number act on.
    #[serde(default)]
    pub recent: bool,
    /// Its bar's buttons while it is out: take-out, maximize, hide, close.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub buttons: Vec<ButtonRect>,
}

/// A picture in picture window: where it is drawn and where it comes to rest, x, y, width,
/// height from its display's corner.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PipState {
    pub window: Window,
    /// The display's connector.
    pub display: String,
    pub rect: [i32; 4],
    pub rest: [i32; 4],
    /// "top-left", "top-right", "bottom-left" or "bottom-right".
    pub corner: String,
    /// Put away past the display's edge with a tab showing: "left" or "right".
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stashed: Option<String>,
    /// Put away and told to stop drawing: suspended, sent no frame callbacks.
    #[serde(default)]
    pub paused: bool,
    /// The size the app was last asked for.
    pub size: [i32; 2],
    /// The app's limits, 0 for none.
    pub min: [i32; 2],
    pub max: [i32; 2],
    /// Keys go to it.
    #[serde(default)]
    pub keys: bool,
    /// Held by a finger or the pointer, or springing.
    #[serde(default)]
    pub moving: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ClipboardEntry {
    pub text: String,
    /// The app whose window copied it, if one did.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub app_id: Option<String>,
    /// Since it was copied.
    pub age_ms: u64,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ClipboardState {
    pub count: usize,
    /// The newest entry's first 40 characters.
    #[serde(default)]
    pub top: String,
    /// The panel is out on the focused display, at rest.
    pub open: bool,
    /// What is typed to filter the list.
    #[serde(default)]
    pub filter: String,
    /// The rows the panel shows, while it is open.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub rows: Vec<ClipboardRow>,
    /// "Clear all", while there is something to clear.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub clear: Option<[i32; 4]>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ClipboardRow {
    /// The entry it shows, counted from 0, newest first.
    pub entry: usize,
    /// The first lines as shown.
    pub text: String,
    pub chosen: bool,
    /// x, y, width, height in logical pixels from the display's corner.
    pub rect: [i32; 4],
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct TrayState {
    /// In the order they registered, the passive ones too.
    pub items: Vec<TrayItem>,
    /// 0 the grid, 1 an item's menu, 2 a submenu of it: where the tab rests or is going.
    pub depth: usize,
    /// The menu's head while one is in front.
    #[serde(default)]
    pub title: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub back: Option<[i32; 4]>,
    /// The menu in front, while the tab shows one at rest.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub menu: Vec<TrayRow>,
    /// An item asks for attention: the top bar shows a dot.
    #[serde(default)]
    pub attention: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct TrayItem {
    /// Its bus name and path, as the watcher lists it.
    pub key: String,
    pub id: String,
    pub title: String,
    /// "Active", "Passive" or "NeedsAttention".
    pub status: String,
    /// "name:…" (a path where it was found), "pixels:WxH" or "none".
    pub icon: String,
    /// It has a dbusmenu.
    #[serde(default)]
    pub menu: bool,
    /// Its cell on the focused display, x, y, width, height from its corner, while the grid
    /// shows at rest.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rect: Option<[i32; 4]>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct TrayRow {
    pub id: i32,
    /// "-" for a separator.
    pub label: String,
    pub enabled: bool,
    pub submenu: bool,
    /// "", "check:on", "check:off", "radio:on" or "radio:off".
    #[serde(default)]
    pub toggle: String,
    pub rect: [i32; 4],
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ControlState {
    /// The tiles shown, in order.
    pub tiles: Vec<ControlTile>,
    /// The detail open, by its id in `control_center/detail.rs` ("wifi", "display", "sound", "power" …).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub detail: Option<String>,
    /// What can be pressed in sight, and where (x, y, width, height from the display's corner):
    /// "button:power", "tile:wifi", "slider:volume",
    /// "more:sound", "media:Next", "item:lock", "back", "switch", "row:<name>", "field", "join".
    pub hits: Vec<ControlHit>,
    /// The detail's rows, top to bottom.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub rows: Vec<ControlRow>,
    /// The panel, x, y, width, height from the display's corner.
    pub rect: [i32; 4],
    /// How far the body shown scrolls at most, and where it is.
    pub scroll: [i32; 2],
    /// The page of the tiles shown, how many there are, and how many tiles one holds.
    #[serde(default)]
    pub page: [usize; 3],
}

/// The card that joins a Wi-Fi network, while it is up.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct JoinState {
    /// The display it is on.
    pub output: String,
    /// The network in sight it joins; none for one that does not tell its name.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub network: Option<String>,
    /// "none", "wpa2", "wpa3", "wep", "owe".
    pub security: String,
    /// The name typed, for one that does not tell it.
    pub name: String,
    /// The password typed, as it shows: dots, unless looked at.
    pub password: String,
    /// "name" or "password": the field typed into.
    pub focus: String,
    /// Nothing is missing: it can be joined.
    pub ready: bool,
    /// The card, x, y, width, height from the display's corner.
    pub rect: [i32; 4],
    /// Its parts by name: "cancel", "join", "name", "password", "peek", "kind:wpa2"….
    pub hits: Vec<ControlHit>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ControlTile {
    pub name: String,
    /// None while it cannot be used.
    pub on: Option<bool>,
    /// The line under its name.
    pub text: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ControlHit {
    pub name: String,
    pub rect: [i32; 4],
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ControlRow {
    pub name: String,
    pub text: String,
    /// "section", "item", "note" or "more".
    pub kind: String,
    /// Connected, or the default.
    pub on: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ColorState {
    /// Night light is on now (enabled, and within its times).
    pub night: bool,
    /// Its colour temperature [K].
    pub kelvin: u32,
    /// The matrix shown now, row by row in thousandths: `out[r] = Σ m[r][c]·in[c]`.
    pub matrix: [i32; 9],
    /// The matrix it is fading to.
    pub target: [i32; 9],
    /// How inverted the colours are, in thousandths.
    pub invert: u32,
    /// How bright white is shown now, in thousandths: 1000 with the white point not reduced.
    pub white: u32,
    /// The white level it is fading to.
    pub white_target: u32,
    /// On its way from one look to another.
    pub fading: bool,
    pub displays: Vec<ColorDisplay>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ColorDisplay {
    pub name: String,
    /// Where it shows the matrix: `ctm`, `lut`, `shader` or `none` (headless, which only says).
    pub path: String,
    /// Where it shows the white point's curve: `degamma`, `lut`, `shader` or `none`.
    pub curve: String,
    /// Its CRTC has a colour matrix.
    pub ctm: bool,
    /// Entries of its degamma LUT; 0 without one.
    pub degamma: u32,
    /// Entries per channel of its gamma LUT; 0 without one.
    pub lut: u32,
    /// A client (wlr-gamma-control) holds its ramp.
    pub ramp: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct AutoBrightness {
    /// The last light level heard [lux]; none before the sensor said.
    pub lux: Option<u32>,
    /// Where it takes the backlight, in thousandths.
    pub target: Option<u32>,
    /// The owner's own adjustment on top of the light, in thousandths.
    pub offset: i32,
    /// Times it set the backlight.
    pub sets: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Switcher {
    pub windows: Vec<u64>,
    pub picked: usize,
    /// How much of the strip shows, in thousandths.
    #[serde(default)]
    pub shown: u32,
    /// Where the highlight is on its way to the picked card, in thousandths of a card.
    #[serde(default)]
    pub pick: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GridState {
    /// Counted from 1, as it is called.
    pub number: usize,
    /// The display it belongs to.
    pub display: Option<String>,
    /// Its display shows it.
    pub shown: bool,
    /// Its current cell.
    pub current_cell: usize,
    /// Its windows' ids, cell by cell.
    pub windows: Vec<u64>,
    /// Rows and columns.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub size: Option<[usize; 2]>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DisplayGrid {
    pub output: String,
    /// Counted from 0.
    pub grid: usize,
    /// The grid's current cell.
    pub cell: usize,
    /// The keyboard is on it.
    pub focused: bool,
    /// What its shell shows.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub view: Option<View>,
    /// Its overview is zoomed out to the whole grid.
    #[serde(default)]
    pub whole: bool,
    /// The grids its top bar drew on the left, left to right.
    #[serde(default)]
    pub top_bar_grids: Vec<TopBarGrid>,
    /// The grids of its own the top bar had no room for ("+k").
    #[serde(default)]
    pub top_bar_more: usize,
    /// Where its top bar last drew the resource readings, from the display's left, logical px: x
    /// and width.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub top_bar_monitor: Option<(i32, i32)>,
    /// Where its top bar last drew the clipboard's button, the same way.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub top_bar_clipboard: Option<(i32, i32)>,
    /// What a mouse's click opens among its top bar's status glyphs ("sound", "wifi", "clock"
    /// …): each with its x from the display's left and its width.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub top_bar_spots: Vec<(String, i32, i32)>,
    /// The map of its grid shown for a moment after a move, while it shows.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub move_map: Option<MoveMap>,
    /// Times the move map came up on it.
    #[serde(default)]
    pub move_maps: u64,
    /// Times it faded from one grid into another.
    #[serde(default)]
    pub grid_fades: u64,
    /// The grid it left still fades under the one it shows.
    #[serde(default)]
    pub grid_fade: bool,
    /// Its camera's zoom as drawn, a move's drawing back included, in thousandths.
    #[serde(default)]
    pub zoom: u32,
    /// Times its camera began to draw back for a move between cells.
    #[serde(default)]
    pub dips: u64,
    /// Times a move between cells found no cell beyond.
    #[serde(default)]
    pub blocks: u64,
    /// The edge lit as one did, while it fades: "left", "right", "up" or "down".
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub edge_lit: Option<String>,
    /// Windows put by hand still springing to their place.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub settling: Vec<Settling>,
    /// Windows of its grid fading in as they come.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub appearing: Vec<Appearing>,
    /// What closed windows left on it, each as much as still shows, in thousandths.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub closing: Vec<u32>,
    /// Windows of its grid going fullscreen or back, each as far along as `shown` says.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub turning: Vec<Appearing>,
    /// Windows of its grid late to draw a new size, turned to it with what they drew; `shown` is
    /// how far the new look has come in over the old.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub late: Vec<Appearing>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Appearing {
    pub id: u64,
    /// How much of it shows, in thousandths.
    pub shown: u32,
}

/// A window put by hand on its way to its place.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Settling {
    pub id: u64,
    /// How big it is drawn, a dropped tile still at the size it was held up at, in thousandths.
    pub scale: u32,
    /// How fast it was let go of, screen px per second.
    pub thrown: [i32; 2],
}

/// A display's move map as drawn.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MoveMap {
    /// Counted from 1.
    pub number: usize,
    pub rows: usize,
    pub columns: usize,
    /// Where the lit cell is drawn, column and row from the top left, in thousandths of a cell.
    pub lit: [i32; 2],
    /// x, y, width, height from the display's corner, logical px.
    pub rect: [i32; 4],
    /// How much of it shows, in thousandths.
    pub alpha: u32,
}

/// The touch display standing in for another display's keyboard and touchpad. Rectangles are
/// x, y, width, height from its display's top left, logical px.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct InputPad {
    pub output: String,
    /// The keyboard is up; else the touchpad has the whole pad.
    pub keys: bool,
    pub touchpad: [i32; 4],
    /// The button that shows or hides the keyboard.
    pub toggle: [i32; 4],
    /// The grids along its top, by number from 1, and where each is.
    pub grids: Vec<(usize, [i32; 4])>,
}

/// A grid drawn on the left of a display's top bar.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TopBarGrid {
    /// Counted from 1; 0 for the one shown while it has no number drawn.
    pub number: usize,
    /// From the display's left edge, logical px: its number and cells.
    pub x: i32,
    pub width: i32,
    /// Its cells are drawn, not only its number.
    pub cells: bool,
    /// The grid the display shows.
    pub current: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Notification {
    pub id: u32,
    pub app: String,
    pub summary: String,
    pub body: String,
}

/// What fills the screen; work, starting work and managing work never share it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum View {
    /// The windows at work in their cells.
    Cell,
    Home,
    Overview,
}

/// A grid cell; `tiles` are its tiles in order.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CellState {
    pub tiles: Vec<TileState>,
    pub active_tile: usize,
    /// The focused tile fills the cell.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub maximized: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TileState {
    pub window: Window,
    /// The window's tile within its cell: x, y, width, height in logical pixels.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tile: Option<[i32; 4]>,
    /// It covers its display while its cell shows in the cell view.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub fullscreen: bool,
    /// The tile is kept for a window its app has yet to open: `window` is the app, by the id
    /// that window will have.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub coming: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Window {
    pub id: u64,
    pub app_id: Option<String>,
    pub title: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Event {
    WindowOpened {
        window: Window,
    },
    WindowClosed {
        id: u64,
    },
    FocusChanged {
        cell: usize,
        window: Option<u64>,
    },
    SwipeEnded {
        axis: SwipeAxis,
        committed: bool,
    },
    /// `zone`: where it began, as `top.left` or `right.bottom`.
    EdgeEnded {
        edge: EdgeKind,
        zone: String,
        outcome: EdgeOutcome,
    },
    /// A feedback sound or haptic pattern was due; `on` says whether the settings let it play.
    Feedback {
        kind: FeedbackKind,
        name: String,
        on: bool,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum FeedbackKind {
    Sound,
    Haptic,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum EdgeKind {
    Top,
    Bottom,
    Left,
    Right,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum EdgeOutcome {
    Cancel,
    Tap,
    Dock,
    Home,
    Overview,
    Whole,
    TopBar,
    Notifications,
    ControlCenter,
    Keyboard,
    /// The action the zone is bound to was done.
    Action,
    /// The drawer the zone is bound to came out with the pull.
    Drawer,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum SwipeAxis {
    Horizontal,
    Vertical,
}

/// How long a reply may take before the asker gives up on the compositor.
const REPLY_WITHIN: Duration = Duration::from_secs(10);

pub struct Socket {
    stream: BufReader<UnixStream>,
}

impl Socket {
    pub fn connect() -> io::Result<Self> {
        Self::connect_to(socket_path()?)
    }

    pub fn connect_to(path: impl AsRef<Path>) -> io::Result<Self> {
        Ok(Self {
            stream: BufReader::new(UnixStream::connect(path)?),
        })
    }

    pub fn send(&mut self, request: &Request) -> io::Result<Reply> {
        self.send_within(request, Some(REPLY_WITHIN))
    }

    /// `send`, waiting for the reply as long as it takes (none: for ever): a person's answer.
    pub fn send_within(
        &mut self,
        request: &Request,
        within: Option<Duration>,
    ) -> io::Result<Reply> {
        self.exchange(request, within)
    }

    /// The reply as JSON, to tell a field the compositor sent from one this side would default.
    pub fn send_raw(&mut self, request: &Request) -> io::Result<serde_json::Value> {
        self.exchange(request, Some(REPLY_WITHIN))
    }

    fn exchange<T: for<'de> Deserialize<'de>>(
        &mut self,
        request: &Request,
        within: Option<Duration>,
    ) -> io::Result<T> {
        let mut line = serde_json::to_string(request)?;
        line.push('\n');
        let stream = self.stream.get_mut();
        stream.set_write_timeout(Some(REPLY_WITHIN))?;
        stream.set_read_timeout(within)?;
        stream.write_all(line.as_bytes())?;
        let reply = self.read_line();
        self.stream.get_mut().set_read_timeout(None)?;
        reply
    }

    pub fn read_event(&mut self) -> io::Result<Event> {
        self.read_line()
    }

    fn read_line<T: for<'de> Deserialize<'de>>(&mut self) -> io::Result<T> {
        let mut line = String::new();
        if self.stream.read_line(&mut line)? == 0 {
            return Err(io::ErrorKind::UnexpectedEof.into());
        }
        Ok(serde_json::from_str(&line)?)
    }
}

/// The socket `connect` would use.
pub fn socket_path() -> io::Result<PathBuf> {
    match env::var_os(SOCKET_ENV) {
        Some(path) => Ok(PathBuf::from(path)),
        None => newest_socket(),
    }
}

pub fn socket_dir() -> PathBuf {
    env::var_os("XDG_RUNTIME_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(env::temp_dir)
}

/// A compositor's socket in [`socket_dir`]: `subline.<wayland display>.<pid>.sock`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SocketName {
    pub wayland: String,
    pub pid: u32,
}

impl SocketName {
    pub fn file_name(&self) -> String {
        format!("subline.{}.{}.sock", self.wayland, self.pid)
    }

    pub fn parse(file_name: &str) -> Option<Self> {
        let (wayland, pid) = file_name
            .strip_prefix("subline.")?
            .strip_suffix(".sock")?
            .rsplit_once('.')?;
        Some(Self {
            wayland: wayland.to_owned(),
            pid: pid.parse().ok()?,
        })
    }
}

/// Lets a shell outside the session (e.g. an agent over SSH) find the running compositor.
pub fn newest_socket() -> io::Result<PathBuf> {
    fs::read_dir(socket_dir())?
        .filter_map(Result::ok)
        .filter(|e| SocketName::parse(&e.file_name().to_string_lossy()).is_some())
        .filter(|e| UnixStream::connect(e.path()).is_ok())
        .max_by_key(|e| e.metadata().and_then(|m| m.modified()).ok())
        .map(|e| e.path())
        .ok_or_else(|| {
            io::Error::new(
                io::ErrorKind::NotFound,
                format!("{SOCKET_ENV} unset and no live subline socket"),
            )
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn socket_names_are_read_back() {
        let name = SocketName {
            wayland: "wayland-1".into(),
            pid: 4242,
        };
        assert_eq!(name.file_name(), "subline.wayland-1.4242.sock");
        assert_eq!(SocketName::parse(&name.file_name()), Some(name));
        assert_eq!(
            SocketName::parse(".subline.wayland-1.4242.sock"),
            None,
            "one still being bound"
        );
        assert_eq!(SocketName::parse("subline.wayland-1.sock"), None);
    }

    #[test]
    fn wire_format_is_stable() {
        assert_eq!(
            serde_json::to_string(&Request::Action(Action::FocusLeft)).unwrap(),
            r#"{"action":"focus-left"}"#
        );
        assert_eq!(
            serde_json::to_string(&Request::State).unwrap(),
            r#""state""#
        );
        assert_eq!(
            serde_json::to_string(&Request::Cell(3)).unwrap(),
            r#"{"cell":3}"#
        );
        let set = Request::OutputSet(vec![OutputChange {
            name: "DP-1".into(),
            scale: Some(1.5),
            ..Default::default()
        }]);
        assert_eq!(
            serde_json::to_string(&set).unwrap(),
            r#"{"output-set":[{"name":"DP-1","scale":1.5}]}"#
        );
        let reply: Reply = Ok(Response::Handled);
        assert_eq!(
            serde_json::to_string(&reply).unwrap(),
            r#"{"Ok":"handled"}"#
        );
    }
}
