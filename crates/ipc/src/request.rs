use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use crate::{Action, PadLogCommand, PerfCommand};

/// Where a window goes. Grid numbers count from 1.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case", deny_unknown_fields)]
pub enum Place {
    /// Floating in the cell at hand, for `open` only.
    Floating,
    /// Grid `grid`'s cell at `cell`, else the cell the grid is on; a grid there is not yet is
    /// made.
    Cell {
        grid: usize,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        cell: Option<crate::CellAt>,
    },
    /// The drawer of edge zone `zone`, as `left.bottom`.
    Drawer { zone: String },
}

impl Request {
    /// What action `action` bound to a key does.
    pub fn action(action: Action) -> Self {
        Self::Perform(action.name().to_owned())
    }

    /// Goes to the cell at `x,y`, as `cell:<x>,<y>` does.
    pub fn cell(x: i32, y: i32) -> Self {
        Self::Perform(format!("cell:{x},{y}"))
    }

    /// Shows grid `n`, counted from 1, on the focused display, as `grid:<n>` does.
    pub fn grid(n: usize) -> Self {
        Self::Perform(format!("grid:{n}"))
    }

    /// Sends the focused window to grid `n`, counted from 1, as `send-to-grid:<n>` does.
    pub fn send_to_grid(n: usize) -> Self {
        Self::Perform(format!("send-to-grid:{n}"))
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Request {
    Version,
    State,
    Bindings,
    /// The drawer the state lists as `n` comes out on the display at hand or goes away: the
    /// dock's drawers have no binding, only this number.
    Drawer(usize),
    /// What a key bound to this does (an action's name, `cell:2`, `grid:2`, `send-to-grid:2`,
    /// `drawer:terminal`, `terminal:htop`).
    Perform(String),
    /// The arrangement of grid `grid`, else of every grid, with its revision.
    Layout {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        grid: Option<usize>,
    },
    /// The grids the document holds laid out as it says, all at once or not at all; answered
    /// with their arrangement then, the windows opened by their tiles' ids.
    Arrange(crate::Arrangement),
    /// What a button of the open drawer's bar does: "take-out", "maximize", "hide" or "close".
    DrawerButton {
        drawer: usize,
        button: String,
    },
    /// The main display, or the one named. As shown, headless reads the picture the display
    /// shows as last drawn into its buffer (after the screen shader, in its own pixels); a
    /// device draws the frame anew through its last stage.
    Screenshot {
        path: PathBuf,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        output: Option<String>,
        rendition: Rendition,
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
    /// The keyboard's backlight in its own steps: read, or set. What is read is as last read
    /// from the keyboard; asking or setting has it read anew for the next time, while the screen
    /// is on and not locked.
    KeyboardBacklight(Option<u32>),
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
    /// Headless only: candidates as an engine would give them, without one.
    Candidates(CandidatesHook),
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
    /// Types in this input language, by its id in the state's `languages` or as
    /// `keyboard.languages` writes it.
    Language(String),
    /// Deletes what the conversion engines learned; answered once it is, or with why it is not
    /// ("busy: …" while another session has it).
    ForgetTyping,
    /// Opens what a binding opens (`terminal`, `terminal:<command>`, `files`, `browser`,
    /// `spawn:<command>`) at `place`, else where its binding would; answered at once with the id
    /// its window will have. Only a grid or drawer target leaves the view and keyboard alone
    /// regardless of `launch.raise`.
    Open {
        opens: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        place: Option<Place>,
    },
    /// Window or waiting tile `id` goes to `place`; no display's view or the keyboard moves.
    MoveWindow {
        id: u64,
        place: Place,
    },
    /// Grid `grid` takes number `to`, counted from 1, as the overview's grid menu does: a grid
    /// that had it takes `grid`'s. No window or display moves.
    RenumberGrid {
        grid: usize,
        to: usize,
    },
    /// Window `id` waits for attention, as one that asked to come forward and could not.
    Attention(u64),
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
    /// The timers and the stopwatch, as the timer tab works them; the state's `ongoing` lists
    /// them.
    Countdown(CountdownCommand),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum CountdownCommand {
    /// A timer from now for this long, up to 99:59:59; answered with its id. What it does when
    /// it ends is on unless said: not what the timer tab offers, so a script does the same
    /// whatever was chosen there.
    Timer {
        ms: u64,
        #[serde(default = "crate::response::on")]
        sound: bool,
        #[serde(default = "crate::response::on")]
        notify: bool,
    },
    /// What the timer tab offers for the next timer it starts.
    Ends {
        sound: bool,
        notify: bool,
    },
    /// Timer `id`, by the id `ongoing` gives it.
    Pause(u32),
    Resume(u32),
    Cancel(u32),
    /// From nothing, or on from where it was paused.
    StopwatchStart,
    StopwatchPause,
    /// Back to nothing.
    StopwatchReset,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum TutorialCommand {
    Start(Option<String>),
    Next,
    Stop,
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

/// Headless only: what a conversion engine would have the shell do.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum CandidatesHook {
    /// The room of the strip over the on-screen keyboard's keys is kept, or not.
    Strip(bool),
    /// `given` is offered (`subline_ime::Candidates`, or null for none) in the shapes of `language`.
    Show {
        given: serde_json::Value,
        language: String,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum SwitchKind {
    Lid,
    TabletMode,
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

/// What a picture of the screen holds.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Rendition {
    /// What went to the screen: through the screen shader, with the perf overlay and the cursor.
    AsShown,
    /// The shell and the windows alone, without the shader or the overlay; the cursor if asked.
    Clean { cursor: bool },
}

impl Rendition {
    pub fn cursor(self) -> bool {
        match self {
            Self::AsShown => true,
            Self::Clean { cursor } => cursor,
        }
    }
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
