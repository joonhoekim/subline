use serde::{Deserialize, Serialize};

use crate::{CellAt, ShareTarget};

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
    /// Programs holding logind's lock on idling, each as "who: why" in its own words.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub idle_locks: Vec<String>,
    /// The session does not lock by itself until this is turned off (`lock-hold`).
    #[serde(default)]
    pub lock_hold: bool,
    /// The screen stays on and the machine awake by itself until this is turned off
    /// (`keep-awake`).
    #[serde(default)]
    pub keep_awake: bool,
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
    /// Where the current cell is.
    pub cell: CellAt,
    /// Rows and columns.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub size: Option<[usize; 2]>,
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
    /// The input language typed in, one of `languages`.
    #[serde(default)]
    pub language: String,
    /// The input languages, in order, by id: `ko`, `vi:vni`.
    #[serde(default)]
    pub languages: Vec<String>,
    /// Where it types takes only keys (no text-input), so the on-screen keyboard shows what the
    /// language's layout types.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub osk_latin_only: bool,
    /// How much of the on-screen keyboard is in, in thousandths: following a finger that pulls it
    /// from the right edge or pushes it away, or springing.
    #[serde(default)]
    pub osk_reveal: u32,
    /// The on-screen keyboard's menu, while it is open: its rows by name, where they are.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub osk_menu: Vec<ControlHit>,
    /// The SSH menu on the display at hand, while it is open: its rows by what they read (when, who,
    /// from where), where they are from the display's corner.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub ssh_menu: Vec<ControlHit>,
    /// In the overview, the grids' buttons ("grid:<n>") and the open grid menu's rows
    /// ("menu:<words>"), from the display's corner.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub overview_hits: Vec<ControlHit>,
    /// What the app with the keyboard focus says through text-input, while a surface has it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text_input: Option<TextInputState>,
    pub notification_list: Vec<Notification>,
    /// What is under way, in the order the panel pins it: the recording, the timers (least
    /// left first), the stopwatch, notifications telling their progress.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub ongoing: Vec<Ongoing>,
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
    /// Every layer of the on-screen keyboard is rasterized ahead, in the background after the
    /// first frame, for the display it comes up on.
    #[serde(default)]
    pub osk_prepared: bool,
    /// How many big rounded shapes (the overview's empty cells) have been rasterized.
    #[serde(default)]
    pub shape_bakes: u64,
    /// The number, from 1, of the grid the focused display shows; `cells`, `cell` and `size`
    /// are its.
    #[serde(default)]
    pub grid: usize,
    /// The grids there are, by number.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub grids: Vec<GridState>,
    /// Each display, the main one first, with the grid it shows.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub displays: Vec<DisplayGrid>,
    /// The notification center's tab on the focused display, kept while it is closed:
    /// "notifications", "calendar", "timer", "monitor", "media" or "tray".
    #[serde(default)]
    pub panel_tab: String,
    /// The notification center's tabs while it is open on the focused display, by their names
    /// as `panel_tab` gives them, each as much of it as is in sight where the header scrolls
    /// (one out of sight is left out); none while it has one tab.
    #[serde(default)]
    pub panel_tabs: Vec<ButtonRect>,
    /// The strip of what is under way on the open notification center: each row by its kind
    /// and id ("timer:3", "stopwatch", "recording", "progress:12"), its buttons after it
    /// ("timer:3:pause", "resume", "end", "stop", "action"), and "more".
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub panel_ongoing: Vec<ButtonRect>,
    /// The timer tab's buttons and rows while it shows on the open panel: "set:300" (the time
    /// set, in seconds), "chosen:m" (the line under the figures the arrows step: h, m, s),
    /// "plus:h", "minus:s", "add:5", "sound" and "notify" (":on" after while on), "clear",
    /// "start" (":dim" after while it starts nothing), then the rows and their buttons named as
    /// in `panel_ongoing`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub panel_timer: Vec<ButtonRect>,
    /// The notification center on the focused display while it is out, x, y, width, height from
    /// the display's corner.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub panel_rect: Option<[i32; 4]>,
    /// The top bar's chip of what is under way on the display at hand: what it reads, with
    /// " +N" for the rest ("4:59 +1"), and where it is.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub top_bar_ongoing: Option<ButtonRect>,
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
    /// The card that joins a Wi-Fi network or asks about the hotspot, while it is up.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub join: Option<JoinState>,
    /// The own lock's power menu while locked: its button, and open, "suspend", "restart", "poweroff".
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lock_power: Option<Vec<ControlHit>>,
    /// The own lock's rotation lock button while locked: its rectangle on the display.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lock_rotation: Option<[i32; 4]>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub capture: Option<CaptureState>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub picker: Option<PickerState>,
    /// The edge zones to pick by keys, while they are up.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub edge_mode: Option<EdgeModeState>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tutorial: Option<TutorialState>,
    /// The tray's items and, on the focused display, its tab, while there are items.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tray: Option<TrayState>,
    /// The clipboard history, and its panel on the focused display while it is out.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub clipboard: Option<ClipboardState>,
    /// The symbols panel, while it is out on the focused display, at rest.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub symbols: Option<SymbolsState>,
    /// The Hanja list, while it is open.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hanja: Option<HanjaState>,
    /// How the conversion engine of the input language is, where it has one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub engine: Option<EngineStage>,
    /// A conversion engine's candidates, while there are any.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub candidates: Option<CandidatesState>,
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

/// The card that joins a Wi-Fi network or asks about the hotspot, while it is up.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct JoinState {
    /// The display it is on.
    pub output: String,
    /// The network in sight it joins; none for one that does not tell its name.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub network: Option<String>,
    /// What the hotspot asks, where the card is its: "confirm" before it takes Wi-Fi down,
    /// "make" its name and password the first time, "change" them from its detail.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hotspot: Option<String>,
    /// "none", "wpa2", "wpa3", "wep", "owe".
    pub security: String,
    /// The name typed, for one that does not tell it or for the hotspot.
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

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SymbolsState {
    /// What is typed to look for one.
    #[serde(default)]
    pub filter: String,
    /// How many there are to scroll through.
    pub count: usize,
    /// The one chosen, in words, as shown under the list.
    pub name: String,
    /// The groups to jump to, while nothing is looked for.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub groups: Vec<ControlHit>,
    /// The symbols wholly in sight.
    pub cells: Vec<SymbolCell>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SymbolCell {
    pub text: String,
    pub chosen: bool,
    /// x, y, width, height in logical pixels from the display's corner.
    pub rect: [i32; 4],
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HanjaState {
    /// The page shown, from 1, and how many there are.
    pub page: usize,
    pub pages: usize,
    /// What the page has, the first with number 1.
    pub rows: Vec<HanjaRow>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HanjaRow {
    /// What it types: Hanja, or a special character.
    pub text: String,
    /// The meaning and reading of each character; empty for a special character.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub about: String,
    pub chosen: bool,
    /// x, y, width, height in logical pixels from the display's corner.
    pub rect: [i32; 4],
}

/// A conversion engine; but for `Ready`, the language types its layout's letters.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum EngineStage {
    Off,
    Starting,
    Ready,
    /// It is not installed, or was lost too often: until its language is chosen again.
    Missing,
    /// What was learned is being deleted.
    Forgetting,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CandidatesState {
    pub view: CandidatesView,
    /// The list's page, from 1, and how many are known; the strip is one.
    pub page: usize,
    pub pages: usize,
    /// The engine has more than it gave.
    pub more: bool,
    /// Those in sight.
    pub rows: Vec<CandidateRow>,
    /// What the user last asked of the engine for these, still unanswered.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub asked: Option<CandidatesAsked>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum CandidatesView {
    /// By the text cursor.
    List,
    /// Over the on-screen keyboard's keys.
    Strip,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum CandidatesAsked {
    /// The one with this id.
    Pick(i32),
    /// At least so many, from the first.
    More(usize),
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CandidateRow {
    pub id: i32,
    pub text: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub note: String,
    /// The key that picks it, if one does.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub label: String,
    pub focused: bool,
    /// x, y, width, height in logical pixels from the display's corner.
    pub rect: [i32; 4],
}

/// Edge mode, while it is up.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EdgeModeState {
    pub output: String,
    /// The edge picked: "top", "bottom", "left" or "right".
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub edge: Option<String>,
    pub zones: Vec<EdgeModeZone>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EdgeModeZone {
    /// As the settings name it: "top.left".
    pub zone: String,
    /// What it does, in words; none for a zone that does nothing.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub does: Option<String>,
    /// Where it is told of, from the display's corner.
    pub rect: [i32; 4],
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
    /// Where its current cell is.
    pub cell: CellAt,
    /// Its windows' ids, cell by cell.
    pub windows: Vec<u64>,
    /// Rows and columns.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub size: Option<[usize; 2]>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DisplayGrid {
    pub output: String,
    /// The number, from 1, of the grid it shows.
    pub grid: usize,
    /// Where that grid's current cell is.
    pub cell: CellAt,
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
    /// Counted from 1; none for the one shown while it has no number drawn.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub number: Option<usize>,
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

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Ongoing {
    pub kind: OngoingKind,
    /// The timer's or the notification's; 0 for the recording and the stopwatch.
    pub id: u32,
    /// What the row says it is: "Timer 5 min", a notification's summary.
    pub text: String,
    /// Seconds left on a timer, gone on the recording and the stopwatch; percent done of a
    /// notification.
    pub value: u64,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub paused: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum OngoingKind {
    Recording,
    Timer,
    Stopwatch,
    /// A notification with a `value` hint.
    Progress,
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

impl ShellState {
    /// The current cell: `cell` is always one of `cells`.
    pub fn current_cell(&self) -> &CellState {
        let [rows, columns] = self.size.unwrap_or([1, self.cells.len()]);
        &self.cells[self.cell.index((rows, columns)).unwrap_or(0)]
    }

    /// The cell at `at` of the focused display's grid.
    pub fn cell_at(&self, at: CellAt) -> Option<&CellState> {
        let [rows, columns] = self.size.unwrap_or([1, self.cells.len()]);
        self.cells.get(at.index((rows, columns))?)
    }
}

/// A grid cell; `tiles` are its tiles in order.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CellState {
    pub tiles: Vec<TileState>,
    pub active_tile: usize,
    /// The focused tile fills the cell.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub maximized: bool,
    /// How the cell's tiles are split: `bsp` or `main`.
    #[serde(default)]
    pub mode: String,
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
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub floating: bool,
    pub app_id: Option<String>,
    pub title: Option<String>,
}
