//! What the shell stacks on a display, in one table: the order it is drawn in, the order fingers
//! go to it, and the order it moves by itself. Each place is a `SurfaceId`; what a place does is
//! a `match` here, its work in the surface's own module.
//!
//! A surface is told which display it is on: `Here` is that display this frame or event, `Cx`
//! adds what of the rest of the shell it may read, `Draw` the tools it draws with. It changes
//! its own state and asks for everything else through `Cx::fx`, done once it returns.

use std::{cell::RefCell, time::Instant};

use smithay::{
    output::Output,
    utils::{Logical, Point, Rectangle},
    wayland::shell::wlr_layer::Layer,
};
use subline_gesture::TouchEvent;
use subline_ipc::View;

use crate::{
    displays::Desk,
    geom::inside,
    perf::Laps,
    render::ShellElement,
    state::{Insets, Subline},
    tile::TileLayout,
};

/// A display as its surfaces see it, worked out once for a frame or an event.
#[derive(Debug, Clone)]
pub struct Here {
    pub output: Output,
    pub display: usize,
    pub viewport: Rectangle<i32, Logical>,
    pub insets: Insets,
    px_per_mm: f64,
    /// The bottom edge's band, in logical px: what is drawn in it is not touched.
    pub band: i32,
    /// The time every motion in the frame is read at.
    pub frame: Instant,
    /// The main display, the keyboard's, one a touchscreen lies on, the one the on-screen
    /// keyboard is up on.
    pub main: bool,
    pub keyboard: bool,
    pub touch: bool,
    pub osk: bool,
    /// The input pad is up on it: the top bar, its panels, the pad and its keyboard are all it shows.
    pub pad: bool,
    /// The grid it shows.
    pub grid: usize,
    /// Drawn as another display's mirror: the frame is not its own.
    pub mirror: bool,
}

impl Here {
    /// Logical px for `mm` on this display.
    pub fn mm(&self, mm: f64) -> f64 {
        mm * self.px_per_mm
    }

    /// The point at `x`, `y` across the viewport, 0..1 each way.
    pub fn at(&self, x: f64, y: f64) -> smithay::utils::Point<f64, Logical> {
        crate::geom::across(self.viewport, x, y)
    }

    /// The viewport less the insets: where windows go.
    pub fn work_area(&self) -> Rectangle<i32, Logical> {
        inside(self.insets, self.viewport)
    }
}

/// What a surface may read besides its own state, and what it asks the shell to do.
pub struct Cx<'a> {
    here: &'a Here,
    pub layout: &'a TileLayout,
    pub settings: &'a subline_config::Settings,
    pub config: &'a subline_gesture::Config,
    pub loop_handle: &'a smithay::reexports::calloop::LoopHandle<'static, crate::state::State>,
    /// What a layout kept for this frame is checked against; a redraw asked for moves it on.
    pub stamp: Stamp,
    /// Asked for while the surface ran, done in order once it returns.
    pub fx: Vec<Fx>,
}

impl std::ops::Deref for Cx<'_> {
    type Target = Here;

    fn deref(&self) -> &Here {
        self.here
    }
}

impl Cx<'_> {
    pub fn redraw(&mut self) {
        self.stamp.1 += 1;
        self.fx.push(Fx::Redraw);
    }
}

/// What a surface asks of the shell.
#[derive(Debug)]
pub enum Fx {
    Redraw,
    /// The on-screen keyboard up, for the shell's own field.
    OskShow,
    /// The next of the keyboard layouts, for the shell's password field.
    NextLayout,
    Cue(crate::feedback::Cue),
    /// The dock called up or put away.
    DockShown(bool),
    /// An installed app launched, its card grown from where it was tapped.
    Launch(usize, Option<Rectangle<i32, Logical>>),
    /// An installed app launched for its window to go to a place.
    OpenAt(
        usize,
        crate::layout::Landing<crate::tile::Tile>,
        Rectangle<i32, Logical>,
    ),
    GoToWindow(smithay::desktop::Window),
    /// A drawer, from 0, out on this display or away if it is out here.
    Drawer(usize),
    /// A drawer's window out to a tile.
    DrawerTakeOut(usize),
    /// The dock's pinned apps, written to the settings.
    Pin(Vec<String>),
    /// Redrawn then, as a clock's next second.
    WakeAt(Instant),
    /// A notification's action, or the notification itself, by its key.
    NoteActivate(u32, Option<String>),
    NotesClear,
    /// A window waits for attention no longer.
    AttentionDrop(smithay::desktop::Window),
    /// A screenshot once the panels are out of the picture.
    Screenshot,
    /// The settings app, on the page named.
    OpenSettings(Option<&'static str>),
    Settings(Vec<(&'static str, subline_config::Value)>),
    /// A control center tile tapped, for what its tap does to the shell.
    Tile(crate::control_center::Tile),
    /// A screen shader preset, by name, put on the screen.
    ShaderPreset(String),
    /// power-profiles-daemon's profile picked by hand, by its name.
    PowerProfile(&'static str),
    /// The card that joins a Wi-Fi network: the one in sight by this key, or one that does not
    /// tell its name.
    WifiAsk(Option<String>),
    /// The hotspot's card: whether to turn it on, or its name and password.
    HotspotAsk(crate::control_center::HotspotAsk),
    /// Told to the power policy: the lock, sleep.
    Power(subline_power::Event),
    /// A clipboard history entry chosen, by its place in the history.
    ClipPick(usize),
    ClipClear,
    ClipClose,
    /// The clipboard history's panel, once the one it is asked from goes in.
    ClipOpen,
    /// A symbol chosen in the symbols panel.
    SymbolPick(&'static subline_symbols::Symbol, crate::symbols::After),
    SymbolsClose,
    /// Text on the clipboard, told in a notification when true.
    Copy(String, bool),
    /// A timer or the stopwatch worked, as from the timer tab.
    Countdown(subline_ipc::CountdownCommand),
    /// The screen recording ends.
    RecordingStop,
}

/// `Draw` from `Parts`, beside the surface's own state.
macro_rules! draw {
    ($parts:expr, $renderer:expr, $scale:expr) => {
        $crate::surfaces::Draw {
            renderer: &mut *$renderer,
            paint: &mut *$parts.paint,
            icons: &mut *$parts.icons,
            scale: $scale,
        }
    };
}
pub(crate) use draw;

/// What a surface draws with.
pub struct Draw<'a, R> {
    pub renderer: &'a mut R,
    pub paint: &'a mut crate::text::Paint,
    pub icons: &'a mut crate::icons::Icons,
    pub scale: f64,
}

/// Subline taken apart for one display's surfaces: the display's shell, what they read, and the
/// shared surfaces' own state.
pub struct Parts<'a> {
    pub cx: Cx<'a>,
    pub desk: &'a mut Desk,
    pub paint: &'a mut crate::text::Paint,
    pub icons: &'a mut crate::icons::Icons,
    pub providers: &'a mut crate::providers::Providers,
    pub drag: Option<crate::gesture::Drag>,
    pub osd: &'a mut crate::osd::Osd,
    pub switcher: &'a mut crate::switcher::Switcher,
    pub chooser: &'a mut crate::chooser::Chooser,
    pub capture_mode: &'a mut crate::capture_mode::CaptureMode,
    pub picker: &'a mut crate::picker::Picker,
    pub edge_mode: &'a mut crate::edge_mode::EdgeMode,
    pub tour: &'a mut crate::tour::Tour,
    pub greeter: Option<&'a mut crate::greeter::Greeter>,
    pub home: &'a mut crate::home::Home,
    pub notes: &'a mut crate::notify::Notes,
    pub space: &'a smithay::desktop::Space<smithay::desktop::Window>,
    pub dialogs: &'a [smithay::desktop::Window],
}

impl Subline {
    /// Display `display` as its surfaces see it now.
    pub fn here(&self, display: usize) -> Option<Here> {
        let output = self.displays.list.get(display)?.output.clone();
        let viewport = self.space.output_geometry(&output)?;
        let keyboard = self
            .displays
            .keyboard
            .as_ref()
            .and_then(|k| self.displays.index(k));
        Some(Here {
            display,
            viewport,
            insets: self.insets_of(&output),
            px_per_mm: self.px_per_mm(&output),
            band: self.bottom_band(&output),
            frame: self.frame,
            main: display == 0,
            keyboard: keyboard.is_none_or(|k| k == display),
            touch: self.touch_displays().contains(&display),
            osk: self.osk_shown() == Some(display),
            pad: self.input_pad_display() == Some(display),
            grid: self.grid_of_display(display),
            mirror: false,
            output,
        })
    }

    /// The display at hand as its surfaces see it.
    pub fn here_at_hand(&self) -> Option<Here> {
        self.here(self.current_index()?)
    }

    /// `f` with Subline taken apart for `here`'s surfaces; what they asked for is done after.
    pub fn parts<T>(&mut self, here: &Here, f: impl FnOnce(&mut Parts) -> T) -> T {
        let stamp = self.layout_stamp();
        let Subline {
            displays,
            grids,
            settings,
            recognizer,
            loop_handle,
            paint,
            icons,
            providers,
            gestures,
            osd,
            switcher,
            chooser,
            capture_mode,
            picker,
            edge_mode,
            tour,
            greeter,
            home,
            notes,
            space,
            dialogs,
            ..
        } = self;
        let mut parts = Parts {
            cx: Cx {
                here,
                layout: grids.get(here.grid),
                settings,
                config: &recognizer.config,
                loop_handle,
                stamp,
                fx: Vec::new(),
            },
            desk: &mut displays.list[here.display].desk,
            paint,
            icons,
            providers,
            drag: gestures.drag,
            osd,
            switcher,
            chooser,
            capture_mode,
            picker,
            edge_mode,
            tour,
            greeter: greeter.as_mut(),
            home,
            notes,
            space,
            dialogs,
        };
        let out = f(&mut parts);
        let fx = std::mem::take(&mut parts.cx.fx);
        self.fx(here, fx);
        out
    }

    /// Does what `here`'s surfaces asked for, with that display at hand. A finger's display is
    /// at hand already, and what it asks may move the keyboard to another display for good.
    fn fx(&mut self, here: &Here, mut fx: Vec<Fx>) {
        // A surface's redraw is its display's.
        let before = fx.len();
        fx.retain(|f| !matches!(f, Fx::Redraw));
        if fx.len() != before {
            self.queue_redraw(&here.output);
        }
        if fx.is_empty() {
            return;
        }
        if self.current_index() == Some(here.display) {
            self.fx_do(fx);
        } else {
            self.with_display_at(here.display, |s| s.fx_do(fx));
        }
    }

    fn fx_do(&mut self, fx: Vec<Fx>) {
        for fx in fx {
            match fx {
                Fx::Redraw => self.request_redraw(),
                Fx::OskShow => self.osk_show(),
                Fx::NextLayout => self.languages_next_layout(),
                Fx::Cue(cue) => self.cue(cue),
                Fx::DockShown(shown) => self.desk_mut().shell.dock = shown,
                Fx::Launch(app, from) => {
                    self.app_launch(app, from);
                }
                Fx::OpenAt(app, landing, from) => self.tiles_open(app, landing, from),
                Fx::GoToWindow(window) => self.go_to_window(&window),
                Fx::Drawer(i) => self.drawer_toggle(i),
                Fx::DrawerTakeOut(i) => {
                    self.drawer_take_out(i);
                }
                Fx::Pin(pinned) => self.dock_pin(pinned),
                Fx::WakeAt(at) => self.wake_at(at),
                Fx::NoteActivate(id, key) => self.notes_activate(id, key),
                Fx::NotesClear => self.notes_clear(),
                Fx::AttentionDrop(window) => self.attention_drop(&window),
                Fx::Screenshot => self.capture_mode_toggle(subline_ipc::CaptureKind::Photo),
                Fx::OpenSettings(page) => self.open_settings(page),
                Fx::Settings(changes) => self.settings_set(&changes),
                Fx::Tile(tile) => self.cc_tile_tapped(tile),
                Fx::ShaderPreset(name) => self.shader_preset(&name),
                Fx::PowerProfile(profile) => self.profile_pick(profile),
                Fx::WifiAsk(key) => self.join_open(key),
                Fx::HotspotAsk(ask) => self.hotspot_ask(ask),
                Fx::Power(event) => self.power_event(event),
                Fx::ClipPick(index) => {
                    if let Err(err) = self.clipboard_pick(index) {
                        tracing::warn!(err, "clipboard pick");
                    }
                }
                Fx::ClipClear => self.clipboard_clear(),
                Fx::ClipClose => self.clipboard_close(),
                Fx::ClipOpen => self.clipboard_open(),
                Fx::SymbolPick(symbol, after) => self.symbol_pick(symbol, after),
                Fx::SymbolsClose => self.symbols_close(),
                Fx::Copy(text, tell) => self.picker_copy(text, tell),
                Fx::Countdown(command) => {
                    if let Err(err) = self.countdown_command(command) {
                        tracing::debug!(err, "countdown");
                        self.cue(crate::feedback::Cue::Refused);
                    }
                }
                Fx::RecordingStop => self.screencast_stop(),
            }
        }
    }
}

/// What holds a session alone while it is up.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ModalKind {
    /// The login screen, on the main display.
    Greeter,
    /// The lock: the own lock screen or a lock client's surfaces, on each display.
    Lock,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SurfaceId {
    Cursor,
    /// A client's drag and drop icon, under the cursor and over all else.
    DragIcon,
    Osd,
    /// Alt+Tab's strip of windows.
    Switcher,
    /// The edge zones to pick by keys: over all of the shell but the OSD and the cursor.
    EdgeMode,
    /// The screen sharing picker, over all of the shell but the OSD while it is up.
    Chooser,
    /// Capture mode: over all of the shell but the OSD and the cursor, alone on its display.
    Capture,
    /// The colour picker: as capture mode.
    Picker,
    /// Candidates by the caret of the shell's own field: over the panels that have one.
    FieldCandidates,
    /// The card that joins a Wi-Fi network: over the panel it was asked from, in the room above
    /// the keyboard.
    Join,
    /// layer-shell's overlay layer: over the shell, under the cursor and the OSD.
    Overlay,
    /// The top bar, and the SSH menu under its mark: that takes every finger while it is open,
    /// to close it.
    TopBar,
    /// Under the top bar, so a panel coming out slides from under it.
    Panel,
    Banner,
    Launch,
    /// The tour's card: under the panels, over the windows and the keyboard. It takes its
    /// fingers before the panels: out of their way while one is out.
    Tour,
    /// The grid's map for a moment after a move, and a window carried into the next cell: over
    /// the windows, fullscreen ones too, and what the cells show.
    MoveMap,
    /// Candidates for what is typed: by an app's text cursor, or on the keyboard's strip.
    Candidates,
    Osk,
    /// Under the keyboard on the display it is up on, with only the top bar and its panels over it:
    /// the input pad.
    InputPad,
    /// Over everything but the keyboard and the cursor while it is up, and alone: the greeter
    /// or the lock.
    Modal,
    Dock,
    /// Picture in picture: over every window, fullscreen ones too, under the shell.
    Pip,
    /// Home in an empty drawer: its fingers, and the app menu open there. The rest is drawn
    /// with the drawer.
    DrawerHome,
    /// The bars of the drawers out on the display, and an empty drawer: the shell's.
    DrawerBar,
    /// The drawers themselves: a window each, over the grids' windows, fullscreen ones too.
    Drawer,
    /// Fullscreen windows, while their display rests in the cell view: over the top bar (which
    /// gives way), the handle and top layer surfaces.
    Fullscreen,
    /// The handle and keyboard hints along the edges of a touch display.
    Hints,
    /// layer-shell's top layer: over the windows, home and the overview, under the shell.
    Top,
    Home,
    /// What an empty cell shows.
    Cover,
    Tiles,
    /// The overview's chrome. Its finger is also home's: what the cell view would give an app.
    Overview,
    Windows,
    /// layer-shell's bottom and background layers; a background replaces the wallpaper.
    Bottom,
    Background,
    Wallpaper,
}

pub struct Surface {
    pub id: SurfaceId,
    /// The perf part that ends with it.
    pub lap: Option<&'static str>,
    /// Its place in the order fingers are offered.
    pub claim: Option<u8>,
    /// Its place among the motions each display ticks, and among the shared ones.
    pub display_tick: Option<u8>,
    pub tick: Option<u8>,
}

const fn row(
    id: SurfaceId,
    lap: Option<&'static str>,
    claim: Option<u8>,
    display_tick: Option<u8>,
    tick: Option<u8>,
) -> Surface {
    Surface {
        id,
        lap,
        claim,
        display_tick,
        tick,
    }
}

use SurfaceId::*;

/// Front to back. A finger goes first to the banner, which is drawn under the panel: where the
/// panel covers it the finger is the panel's.
pub const SURFACES: &[Surface] = &[
    row(Cursor, None, None, None, None),
    row(DragIcon, None, None, None, None),
    row(Osd, Some("cursor+osd"), None, None, None),
    row(Switcher, Some("switcher"), None, None, Some(7)),
    row(EdgeMode, None, Some(0), None, Some(14)),
    row(Chooser, None, Some(1), None, Some(5)),
    row(Capture, None, Some(2), None, Some(9)),
    row(Picker, None, Some(3), None, Some(10)),
    row(FieldCandidates, None, Some(4), None, None),
    row(Join, None, Some(5), None, Some(12)),
    row(Overlay, Some("overlay"), Some(10), None, None),
    row(TopBar, Some("top_bar"), Some(6), Some(7), None),
    row(Panel, Some("panel"), Some(9), Some(0), Some(4)),
    row(Banner, None, Some(7), None, None),
    row(Launch, Some("banner+launch"), None, None, Some(3)),
    row(Tour, None, Some(8), None, Some(11)),
    row(MoveMap, Some("moves"), None, Some(6), None),
    row(Candidates, None, Some(11), None, Some(15)),
    row(Osk, Some("osk"), Some(12), None, Some(0)),
    row(InputPad, Some("input pad"), None, None, None),
    row(Modal, Some("modal"), Some(13), None, Some(2)),
    row(Dock, Some("dock"), Some(14), Some(3), None),
    row(Pip, Some("pip"), Some(15), None, Some(6)),
    row(DrawerHome, None, Some(16), None, None),
    row(DrawerBar, None, Some(17), None, None),
    row(Drawer, Some("drawer"), Some(18), None, Some(13)),
    row(Fullscreen, Some("fullscreen"), None, None, None),
    row(Hints, None, None, None, None),
    row(Top, Some("top"), Some(19), None, None),
    row(Home, Some("home"), Some(21), None, Some(1)),
    row(Cover, Some("cover"), None, Some(1), None),
    row(Tiles, None, Some(20), Some(5), None),
    row(Overview, Some("overview"), Some(22), Some(2), None),
    row(Windows, None, Some(23), Some(4), Some(8)),
    row(Bottom, None, None, None, None),
    row(Background, Some("bottom+background"), None, None, None),
    row(Wallpaper, None, None, None, None),
];

fn ranked(rank: impl Fn(&Surface) -> Option<u8>) -> Vec<SurfaceId> {
    let mut ids: Vec<(u8, SurfaceId)> = SURFACES
        .iter()
        .filter_map(|s| Some((rank(s)?, s.id)))
        .collect();
    ids.sort_by_key(|(r, _)| *r);
    ids.into_iter().map(|(_, id)| id).collect()
}

/// Asked for on every finger event; the table does not change.
pub fn claim_order() -> &'static [SurfaceId] {
    static ORDER: std::sync::OnceLock<Vec<SurfaceId>> = std::sync::OnceLock::new();
    ORDER.get_or_init(|| ranked(|s| s.claim))
}

pub fn display_ticks() -> Vec<SurfaceId> {
    ranked(|s| s.display_tick)
}

pub fn ticks() -> Vec<SurfaceId> {
    ranked(|s| s.tick)
}

impl SurfaceId {
    /// While a modal is up only it, the keyboard and the cursor are there; otherwise everything
    /// but it.
    pub fn takes_part(self, modal: bool) -> bool {
        match self {
            Modal => modal,
            Cursor | Osk => true,
            _ => !modal,
        }
    }
}

impl Subline {
    /// A lock holds even over the greeter.
    pub fn modal(&self) -> Option<ModalKind> {
        if self.lock.locked() {
            Some(ModalKind::Lock)
        } else if self.greeter.is_some() {
            Some(ModalKind::Greeter)
        } else {
            None
        }
    }

    /// The first surface that claims the finger gets it; the windows take what is left. A
    /// cancel goes to every surface holding a finger. The display at hand, the one the finger
    /// landed on, is told to the surfaces that take it.
    pub fn surfaces_touch(&mut self, t_us: u64, event: TouchEvent) {
        let modal = self.modal().is_some();
        let here = self.here_at_hand();
        for id in claim_order()
            .iter()
            .copied()
            .filter(|id| id.takes_part(modal))
        {
            if self.surface_claims(here.as_ref(), id, event) {
                self.surface_touch(here.as_ref(), id, t_us, event);
                if event != TouchEvent::Cancel {
                    return;
                }
            }
        }
    }

    /// What a mouse at `pos` on display `here` is over, as a finger landing there would be: the
    /// first surface in the fingers' order that shows there. Asking changes nothing, as asking
    /// `claims` would.
    pub fn shell_surface_at(&mut self, here: &Here, pos: Point<f64, Logical>) -> SurfaceId {
        let modal = self.modal().is_some();
        claim_order()
            .iter()
            .copied()
            .filter(|id| id.takes_part(modal))
            .find(|&id| self.surface_covers(here, id, pos))
            .unwrap_or(Windows)
    }

    fn surface_covers(&mut self, here: &Here, id: SurfaceId, pos: Point<f64, Logical>) -> bool {
        let output = &here.output;
        match id {
            EdgeMode => self.edge_mode.over(output),
            Chooser => self.chooser.up_on(output),
            Capture => self.capture_mode.over(output),
            Picker => self.picker.over(output),
            Join => self.join.up_on(output) && !self.osk_under(pos),
            Tour => self.tour.at(pos) && !self.panel_covers(here, pos),
            Banner => self.banner_covers(here, pos) && !self.panel_covers(here, pos),
            Panel => {
                let keys = self.join.up_on(output)
                    || (self.osk_under(pos) && !self.panel_covers(here, pos));
                !keys
                    && self.displays.list[here.display]
                        .desk
                        .shell
                        .panel
                        .kind
                        .is_some()
            }
            Candidates | FieldCandidates => self.candidates_covers(here, id, pos),
            Osk => self.osk_under(pos) || self.osk.menu.is_open(),
            TopBar => self.ssh_menu_covers(here),
            Dock => self.dock_takes(here, pos),
            Pip => self.pip_at(pos).is_some(),
            DrawerHome => self.drawer_home_covers(pos),
            DrawerBar => self.drawer_at(pos).is_some_and(|(i, part)| {
                part != crate::drawer::Part::Body || self.drawers.slot_is_empty(i)
            }),
            Drawer => self.drawer_at(pos).is_some(),
            Tiles => self.seam_at(pos).is_some(),
            Home => self.displays.list[here.display].desk.shell.view == View::Home,
            Overview => self.displays.list[here.display].desk.shell.view == View::Overview,
            Overlay => self.layer_surface_under(pos, &[Layer::Overlay]).is_some(),
            Top => {
                !self.fullscreen_over(pos) && self.layer_surface_under(pos, &[Layer::Top]).is_some()
            }
            Modal | Windows => true,
            _ => false,
        }
    }

    /// Whether a surface's own (a client's) takes what the mouse does over it rather than the shell.
    pub fn surface_is_clients(&self, id: SurfaceId) -> bool {
        match id {
            Overlay | Top | Pip | Drawer | Windows => true,
            Modal => {
                self.modal() == Some(ModalKind::Lock)
                    && self.lock.holder() == Some(crate::lock::Holder::Client)
            }
            _ => false,
        }
    }

    /// The wheel over surface `id` of display `here`: true if the shell took it (whatever it
    /// does with it, it never goes on to the window under it).
    pub fn surface_wheel(
        &mut self,
        here: &Here,
        id: SurfaceId,
        pos: Point<f64, Logical>,
        delta: Point<f64, Logical>,
    ) -> bool {
        if self.surface_is_clients(id) {
            return false;
        }
        match id {
            Panel => {
                self.panel_scroll(pos, delta);
            }
            DrawerHome => {
                let drawer = self.drawer_launcher_at(pos);
                self.home_wheel(drawer, delta);
            }
            Home => {
                self.home_wheel(None, delta);
            }
            Candidates | FieldCandidates => self.candidates_wheel(delta),
            Dock => self.dock_wheel(here, delta),
            Overview => self.overview_wheel(pos, delta),
            Modal => self.greeter_wheel(here, delta),
            _ => {}
        }
        true
    }

    /// The right button over surface `id` of display `here`: true if the shell took it.
    pub fn surface_secondary(
        &mut self,
        here: &Here,
        id: SurfaceId,
        pos: Point<f64, Logical>,
    ) -> bool {
        if self.surface_is_clients(id) {
            return false;
        }
        match id {
            DrawerHome => {
                self.drawer_home_enter(pos);
                self.home_secondary(pos);
            }
            Home => {
                self.home_to(None);
                self.home_secondary(pos);
            }
            Overview => {
                self.overview_secondary(pos);
            }
            Dock => self.dock_secondary(here, pos),
            Panel => self.panel_secondary(pos),
            _ => {}
        }
        true
    }

    fn surface_claims(&mut self, here: Option<&Here>, id: SurfaceId, event: TouchEvent) -> bool {
        match id {
            EdgeMode => here.is_some_and(|here| self.edge_mode.claims(&here.output, event)),
            Chooser => here.is_some_and(|here| self.chooser.claims(&here.output, event)),
            Capture => here.is_some_and(|here| self.capture_mode.claims(&here.output, event)),
            Picker => here.is_some_and(|here| self.picker.claims(&here.output, event)),
            Join => here.is_some_and(|here| self.join_claims(here, event)),
            Tour => here.is_some_and(|here| {
                self.tour.claims(here, event) && !matches!(event, TouchEvent::Down { x, y, .. } if self.panel_covers(here, here.at(x, y)))
            }),
            Banner => here.is_some_and(|here| {
                self.banner_claims(here, event) && !matches!(event, TouchEvent::Down { x, y, .. } if self.panel_covers(here, here.at(x, y)))
            }),
            // A new finger on the keyboard beside the panel is the keyboard's, not the panel's to
            // go away by; under the card that joins a network every one is.
            Panel => here.is_some_and(|here| {
                let keys = matches!(event, TouchEvent::Down { x, y, .. } if self.join.up_on(&here.output) || (self.osk_under(here.at(x, y)) && !self.panel_covers(here, here.at(x, y))));
                !keys && self.displays.list[here.display].desk.shell.panel.claims(event)
            }),
            Candidates | FieldCandidates => {
                here.is_some_and(|here| self.candidates_claims(here, id, event))
            }
            Osk => self.osk_claims(event),
            TopBar => here.is_some_and(|here| self.ssh_menu_claims(here, event)),
            Dock => here.is_some_and(|here| self.dock_claims(here, event)),
            Pip => self.pip_claims(event),
            DrawerHome => self.drawer_home_claims(event),
            DrawerBar => self.drawer_claims(event, true),
            Drawer => self.drawer_claims(event, false),
            Tiles => self.tiles_claims(event),
            Home => self.home_claims(event),
            Overview => self.desk().shell.view == View::Overview || event == TouchEvent::Cancel && self.shell_touch.is_some(),
            Overlay => self.layer_claims(event, &[Layer::Overlay]),
            Top => self.layer_claims(event, &[Layer::Top]),
            Modal | Windows => true,
            _ => false,
        }
    }

    fn surface_touch(&mut self, here: Option<&Here>, id: SurfaceId, t_us: u64, event: TouchEvent) {
        match (id, here) {
            (EdgeMode, Some(here)) => self.edge_mode_touch(here, event),
            (Chooser, Some(here)) => self.parts(here, |p| p.chooser.touch(&mut p.cx, t_us, event)),
            (Capture, Some(here)) => self.parts(here, |p| p.capture_mode.touch(&mut p.cx, event)),
            (Picker, Some(here)) => self.parts(here, |p| p.picker.touch(&mut p.cx, event)),
            (Join, Some(here)) => self.join_touch(here, event),
            (Tour, Some(here)) => self.parts(here, |p| p.tour.touch(&mut p.cx, p.paint, event)),
            (Banner, Some(here)) => self.banner_touch(here, t_us, event),
            (Panel, Some(here)) => self.panel_touch(here, t_us, event),
            (Candidates | FieldCandidates, Some(here)) => self.candidates_touch(here, t_us, event),
            (Osk, _) => self.osk_touch(t_us, event),
            (TopBar, Some(here)) => self.ssh_menu_touch(here, event),
            (Modal, here) if self.modal() == Some(ModalKind::Lock) => {
                self.lock_touch(here, t_us, event)
            }
            (Modal, Some(here)) => self.greeter_touch(here, t_us, event),
            (Overlay | Top, _) => self.forward_touch(t_us, event),
            (Dock, Some(here)) => self.dock_touch(here, t_us, event),
            (Pip, _) => self.pip_touch(t_us, event),
            (DrawerHome, _) => {
                if let TouchEvent::Down { x, y, .. } = event
                    && let Some(pos) = self.denormalized(x, y)
                {
                    self.drawer_home_enter(pos);
                }
                self.home_touch(t_us, event)
            }
            (DrawerBar, _) => self.drawer_bar_touch(event),
            (Drawer, _) => self.drawer_body_touch(t_us, event),
            (Tiles, _) => self.tiles_touch(t_us, event),
            (Home, _) => {
                if matches!(event, TouchEvent::Down { .. }) && !self.home_touched() {
                    self.home_to(None);
                }
                self.home_touch(t_us, event)
            }
            (Overview, _) => self.shell_touch(t_us, event),
            (Windows, _) => self.forward_touch(t_us, event),
            _ => {}
        }
    }

    /// Display `here`'s surfaces' own motion.
    pub fn surfaces_display_tick(&mut self, here: &Here, now: Instant) {
        for id in display_ticks() {
            let desk = &mut self.displays.list[here.display].desk;
            match id {
                Panel => {
                    desk.shell.panel.tick(now);
                }
                Cover => desk.empty.tick(now),
                Overview => desk.scene.overview.tick(now),
                Dock => self.dock_tick(here, now),
                Windows => desk.highlight.tick(now),
                Tiles => self.tiles_tick(here, now),
                MoveMap => self.moves_tick(here, now),
                TopBar => desk.top_bar.ssh_menu.tick(now),
                _ => {}
            }
        }
    }

    /// The motion the displays share, once a frame.
    pub fn surfaces_tick(&mut self, now: Instant) {
        for id in ticks() {
            match id {
                Osk => {
                    self.osk.tick(now);
                }
                Home => {
                    self.home.tick(now, self.recognizer.config.spring_omega);
                }
                Modal => {
                    if let Some(greeter) = &mut self.greeter {
                        greeter.tick(now);
                    }
                    self.lock_tick(now);
                }
                Launch => self.launch_tick(now),
                Panel => self.pages_tick(now),
                Chooser => self.chooser_tick(now),
                Capture => self.capture_mode_tick(),
                Picker => self.picker_tick(),
                Join => self.join_tick(now),
                EdgeMode => self.edge_mode_tick(now),
                Candidates => self.candidates_tick(now),
                Tour => self.tour_tick(now),
                Pip => self.pip_tick(now),
                Drawer => self.drawers_tick(now),
                Switcher => self.switcher.tick(now),
                Windows => self.window_fades.tick(now),
                _ => {}
            }
        }
    }

    /// Display `i`'s surfaces' own motion.
    pub fn surfaces_display_animating(&self, i: usize) -> bool {
        let desk = &self.displays.list[i].desk;
        SURFACES.iter().any(|s| match s.id {
            Panel => desk.shell.panel.is_moving(),
            Cover => desk.empty.animating(),
            Overview => desk
                .scene
                .overview
                .animating(self.overview_held(i).progress),
            Dock => desk.dock.animating(desk.shell.dock),
            Windows => desk.highlight.animating(),
            Tiles => desk.tiles.animating(),
            MoveMap => desk.moves.animating(),
            TopBar => desk.top_bar.ssh_menu.is_moving(),
            _ => false,
        })
    }

    pub fn surfaces_animating(&self) -> bool {
        SURFACES.iter().any(|s| match s.id {
            Osk => self.osk.is_moving(),
            Home => self.home.is_moving(),
            Modal => self.greeter.as_ref().is_some_and(|g| g.animating()) || self.lock_animating(),
            Launch => self.launch_animating(),
            Panel => self.pages_animating(),
            Osd => self.osd.animating(self.frame),
            Chooser => self.chooser.animating(),
            Join => self.join.animating(),
            Switcher => self.switcher.animating(),
            EdgeMode => self.edge_mode.animating(),
            Windows => self.window_fades.animating(),
            Pip => self.pip.animating(),
            Drawer => self.drawers.animating(),
            Tour => self.tour_animating(),
            Candidates => self.candidates_animating(),
            _ => false,
        })
    }

    /// The display's elements, front first.
    pub fn surfaces_elements<R>(
        &mut self,
        here: &Here,
        renderer: &mut R,
        scale: f64,
        rendition: subline_ipc::Rendition,
        laps: &mut Laps,
    ) -> Vec<ShellElement<R>>
    where
        R: crate::bake::Bake,
    {
        let view = here.viewport;
        let held = self.modal();
        let modal = held.is_some();
        let (keyboard, touch) = (here.keyboard, here.touch);
        let mut elements = Vec::new();
        let leaving = !modal && self.lock_leaving();
        for surface in SURFACES.iter().filter(|s| {
            (s.id.takes_part(modal) || (leaving && s.id == Modal))
                && (!here.pad || matches!(s.id, TopBar | Panel | Osk | InputPad))
        }) {
            match surface.id {
                Cursor if rendition.cursor() => {
                    elements.extend(self.cursor_elements(renderer, scale, view))
                }
                DragIcon => elements.extend(self.dnd_elements(renderer, scale, view)),
                Osd if keyboard => elements.extend(self.parts(here, |p| {
                    p.osd
                        .render(&p.cx, &mut draw!(p, renderer, scale), p.providers)
                })),
                Switcher if keyboard => elements.extend(self.parts(here, |p| {
                    p.switcher
                        .render(&p.cx, &mut draw!(p, renderer, scale), p.home)
                })),
                EdgeMode => elements.extend(self.parts(here, |p| {
                    p.edge_mode.render(&p.cx, &mut draw!(p, renderer, scale))
                })),
                Chooser => elements.extend(self.parts(here, |p| {
                    p.chooser
                        .render(&p.cx, &mut draw!(p, renderer, scale), p.home)
                })),
                Capture => elements.extend(self.parts(here, |p| {
                    p.capture_mode.render(&p.cx, &mut draw!(p, renderer, scale))
                })),
                Picker => elements.extend(self.parts(here, |p| {
                    p.picker.render(&p.cx, &mut draw!(p, renderer, scale))
                })),
                Join => elements.extend(self.join_elements(here, renderer, scale)),
                Tour => elements.extend(self.parts(here, |p| {
                    p.tour.render(&p.cx, &mut draw!(p, renderer, scale))
                })),
                TopBar => {
                    elements.extend(self.ssh_menu_elements(here, renderer, scale));
                    elements.extend(self.top_bar_elements(here, renderer, scale));
                }
                Panel => elements.extend(self.panel_elements(here, renderer, scale)),
                Banner if keyboard => elements.extend(self.banner_elements(here, renderer, scale)),
                MoveMap => {
                    elements.extend(self.parts(here, |p| {
                        let Desk {
                            moves,
                            scene: crate::scene::Scenery { motion, .. },
                            ..
                        } = &*p.desk;
                        let mut draw = draw!(p, renderer, scale);
                        let mut shown = moves.map.render(&p.cx, &mut draw, motion);
                        shown.extend(
                            moves
                                .blocked
                                .iter()
                                .flat_map(|b| b.render(&p.cx, &mut draw)),
                        );
                        shown
                    }));
                    elements.extend(self.carried_elements(here, renderer, scale));
                }
                Candidates | FieldCandidates => {
                    elements.extend(self.candidates_elements(here, surface.id, renderer, scale))
                }
                Osk => {
                    // Down, it will most likely come up first on the first touch display.
                    if here.osk
                        || (self.osk_shown().is_none()
                            && self.touch_displays().first() == Some(&here.display))
                    {
                        self.osk_prepare(&here.output, scale);
                    }
                    if modal || here.osk {
                        elements.extend(self.osk_elements(renderer, scale));
                    } else {
                        self.osk_bake_ahead(&here.output, renderer, scale);
                    }
                }
                InputPad if here.pad => {
                    elements.extend(self.input_pad_elements(here, renderer, scale))
                }
                Modal if held == Some(ModalKind::Lock) => {
                    elements.extend(self.lock_elements(&here.output, renderer, scale))
                }
                Modal if !modal => {
                    elements.extend(self.lock_leaving_elements(&here.output, renderer, scale))
                }
                Modal => elements.extend(self.greeter_elements(here, renderer, scale)),
                Overlay => self.layer_elements(
                    &here.output,
                    renderer,
                    scale,
                    Layer::Overlay,
                    &mut elements,
                ),
                Top => {
                    self.layer_elements(&here.output, renderer, scale, Layer::Top, &mut elements)
                }
                Bottom => {
                    self.layer_elements(&here.output, renderer, scale, Layer::Bottom, &mut elements)
                }
                Background => self.layer_elements(
                    &here.output,
                    renderer,
                    scale,
                    Layer::Background,
                    &mut elements,
                ),
                Dock => elements.extend(self.dock_elements(here, renderer, scale)),
                Pip => elements.extend(self.pip_elements(here, renderer, scale)),
                DrawerHome => {
                    elements.extend(self.home_drawer_menu_elements(here, renderer, scale))
                }
                Drawer => elements.extend(self.drawers_elements(here, renderer, scale)),
                Fullscreen => elements.extend(self.fullscreen_elements(here, renderer, scale)),
                Hints if touch => elements.extend(
                    self.hint_elements(here, scale)
                        .into_iter()
                        .map(ShellElement::Solid),
                ),
                Home => elements.extend(self.home_elements(here, renderer, scale)),
                Cover => elements.extend(self.cover_elements(here, renderer, scale)),
                Tiles => {
                    elements.extend(self.coming_elements(here, renderer, scale, true));
                    elements.extend(self.tiles_elements(here, renderer, scale));
                }
                Overview => elements.extend(self.overview_elements(here, renderer, scale)),
                Windows => {
                    elements.extend(self.coming_elements(here, renderer, scale, false));
                    self.windows_elements(here, renderer, scale, &mut elements, laps);
                }
                Wallpaper => self.wallpaper_elements(here, renderer, scale, &mut elements, laps),
                _ => {}
            }
            if let Some(lap) = surface.lap {
                laps.lap(lap);
            }
        }
        elements
    }
}

/// When a layout was worked out: the frame, and the count of redraw requests and layout changes.
pub type Stamp = (Instant, u64);

/// A surface's layout kept for one frame, for what draws, ticks and hit-tests it in that frame,
/// until something asks for a redraw or says the layout changed. `K` is what else it was worked
/// out for.
pub struct Memo<K, T> {
    slot: RefCell<Option<(Stamp, K, T)>>,
}

impl<K, T> Default for Memo<K, T> {
    fn default() -> Self {
        Self {
            slot: RefCell::new(None),
        }
    }
}

impl<K, T> std::fmt::Debug for Memo<K, T> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Memo")
    }
}

impl<K: PartialEq, T: Clone> Memo<K, T> {
    pub fn get(&self, stamp: Stamp, key: &K) -> Option<T> {
        match &*self.slot.borrow() {
            Some((s, k, value)) if *s == stamp && k == key => Some(value.clone()),
            _ => None,
        }
    }

    pub fn put(&self, stamp: Stamp, key: K, value: T) -> T {
        *self.slot.borrow_mut() = Some((stamp, key, value.clone()));
        value
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_orders_are_todays() {
        let stack: Vec<SurfaceId> = SURFACES.iter().map(|s| s.id).collect();
        assert_eq!(
            stack,
            [
                Cursor,
                DragIcon,
                Osd,
                Switcher,
                EdgeMode,
                Chooser,
                Capture,
                Picker,
                FieldCandidates,
                Join,
                Overlay,
                TopBar,
                Panel,
                Banner,
                Launch,
                Tour,
                MoveMap,
                Candidates,
                Osk,
                InputPad,
                Modal,
                Dock,
                Pip,
                DrawerHome,
                DrawerBar,
                Drawer,
                Fullscreen,
                Hints,
                Top,
                Home,
                Cover,
                Tiles,
                Overview,
                Windows,
                Bottom,
                Background,
                Wallpaper
            ]
        );
        assert_eq!(
            claim_order(),
            [
                EdgeMode,
                Chooser,
                Capture,
                Picker,
                FieldCandidates,
                Join,
                TopBar,
                Banner,
                Tour,
                Panel,
                Overlay,
                Candidates,
                Osk,
                Modal,
                Dock,
                Pip,
                DrawerHome,
                DrawerBar,
                Drawer,
                Top,
                Tiles,
                Home,
                Overview,
                Windows
            ]
        );
        let modal: Vec<SurfaceId> = claim_order()
            .iter()
            .copied()
            .filter(|id| id.takes_part(true))
            .collect();
        assert_eq!(
            modal,
            [Osk, Modal],
            "the keyboard, then the greeter or the lock"
        );
        assert_eq!(
            display_ticks(),
            [
                Panel, Cover, Overview, Dock, Windows, Tiles, MoveMap, TopBar
            ]
        );
        assert_eq!(
            ticks(),
            [
                Osk, Home, Modal, Launch, Panel, Chooser, Pip, Switcher, Windows, Capture, Picker,
                Tour, Join, Drawer, EdgeMode, Candidates
            ]
        );
        let drawn_in_modal: Vec<SurfaceId> =
            stack.into_iter().filter(|id| id.takes_part(true)).collect();
        assert_eq!(drawn_in_modal, [Cursor, Osk, Modal]);
    }

    #[test]
    fn a_memo_holds_for_its_frame_and_key() {
        let memo: Memo<i32, u8> = Memo::default();
        let now = Instant::now();
        assert_eq!(memo.get((now, 0), &1), None);
        memo.put((now, 0), 1, 7);
        assert_eq!(memo.get((now, 0), &1), Some(7));
        assert_eq!(memo.get((now, 1), &1), None, "a redraw asked for since");
        assert_eq!(memo.get((now, 0), &2), None, "for something else");
        assert_eq!(
            memo.get((now + std::time::Duration::from_millis(16), 0), &1),
            None,
            "the next frame"
        );
    }

    #[test]
    fn every_rank_is_used_once() {
        for rank in [
            |s: &Surface| s.claim,
            |s: &Surface| s.display_tick,
            |s: &Surface| s.tick,
        ] {
            let mut ranks: Vec<u8> = SURFACES.iter().filter_map(rank).collect();
            ranks.sort();
            assert_eq!(ranks, (0..ranks.len() as u8).collect::<Vec<_>>());
        }
    }
}
