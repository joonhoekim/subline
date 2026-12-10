//! Every display: where it sits among the others, which is the space the pointer moves in, and
//! where its own view lies in the space of windows. Views lie far apart there, so the cells laid
//! out around one display never reach another.
//!
//! Grids belong to displays: each display shows one of its own, by number, with a shell of its
//! own, its `Desk`. The display at hand (the keyboard's, or the one being laid out) is named by
//! `Displays.at`; code that is not told which display reads that one's.

use std::time::Duration;

use smithay::{
    backend::renderer::element::utils::{Relocate, RelocateRenderElement, RescaleRenderElement},
    desktop::Window,
    output::Output,
    reexports::{
        calloop::timer::{TimeoutAction, Timer},
        wayland_server::backend::GlobalId,
    },
    utils::{Logical, Physical, Point, Rectangle},
};
use subline_ipc::View;

use crate::{
    bsp::Dir,
    grids::MAX_GRIDS,
    motion::{Camera, Motion},
    render::OutputElement,
    state::Subline,
    tile::TileLayout,
};

/// Further apart than any grid of cells reaches.
pub const VIEW_STRIDE: i32 = 1 << 20;

pub struct Display {
    pub output: Output,
    /// The panel the touchscreen lies on (eDP, DSI, LVDS).
    pub builtin: bool,
    /// The view's place in the space: the first display's is the origin.
    slot: i32,
    pub global: Option<GlobalId>,
    /// Where it wants to be in the arrangement; without a place, right of the others.
    pub place: Option<Point<i32, Logical>>,
    /// The number of the grid it shows.
    grid: usize,
    pub desk: Box<Desk>,
}

/// A display showing another's picture, fitted whole: it has no place, grids or shell of its
/// own, so the pointer and windows never reach it.
pub struct Mirror {
    pub output: Output,
    /// The display it shows.
    pub source: Output,
    /// Its own scale, kept for when it stops mirroring: its output has the source's meanwhile,
    /// as the source's picture is drawn at that.
    pub scale: f64,
}

/// Where the view last rested: how far along its row (px), the row, the cell, and the grid's
/// size then.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Rest {
    pub along: i32,
    pub row: usize,
    pub cell: usize,
    pub grid: (usize, usize),
}

/// A display's own shell: its view, zoom, top bar, dock, overview, panel and their touches.
/// Everything else of the shell and of input is one for all displays.
pub struct Desk {
    pub shell: crate::shell::Shell,
    /// Home drawn into a texture at this display's size.
    pub home_baked: crate::home::HomeBaked,
    pub scene: crate::scene::Scenery,
    pub last_rest: Option<Rest>,
    pub highlight: crate::focus::Highlight,
    pub tiles: crate::tiles::Tiles,
    pub dock: crate::dock::Dock,
    pub top_bar: crate::top_bar::TopBar,
    pub empty: crate::empty::Empty,
    pub wallpaper: crate::wallpaper::Wallpaper,
    /// The view was the cell view when its grid was last laid out: fullscreen windows covered it.
    pub fullscreen_laid: bool,
    pub moves: crate::moves::Moves,
}

impl Default for Desk {
    fn default() -> Self {
        Self {
            shell: Default::default(),
            home_baked: Default::default(),
            scene: Default::default(),
            last_rest: None,
            highlight: Default::default(),
            tiles: Default::default(),
            dock: Default::default(),
            top_bar: Default::default(),
            empty: Default::default(),
            wallpaper: Default::default(),
            fullscreen_laid: false,
            moves: Default::default(),
        }
    }
}

/// The id of the head an output was made for (`Head::id`).
pub struct DisplayId(pub String);

/// What a monitor is known by when it comes back: its EDID, and where an MST hub has it.
pub fn display_key(output: &Output) -> String {
    if let Some(DisplayId(id)) = output.user_data().get::<DisplayId>() {
        return id.clone();
    }
    let p = output.physical_properties();
    format!("{}|{}|{}", p.make, p.model, p.serial_number)
}

/// The first is the main display: the built-in panel, or else the first connected.
#[derive(Default)]
pub struct Displays {
    pub list: Vec<Display>,
    /// The display at hand; None only while there is no display.
    at: Option<Output>,
    /// The shell while no display is plugged in, which the first to come takes.
    spare: Box<Desk>,
    /// The grid shown while no display is plugged in, which the first to come shows.
    unplugged_grid: usize,
    /// Windows were told their display's scale while there were several displays.
    pub several: bool,
    pub keyboard: Option<Output>,
    /// Where the on-screen keyboard is.
    pub osk: Option<Output>,
    pub mirrors: Vec<Mirror>,
    /// One display's overview is being followed by the others.
    pub overview_following: bool,
}

impl Displays {
    /// Where display `output` is in the list, if it has a place of its own.
    pub fn index(&self, output: &Output) -> Option<usize> {
        self.list.iter().position(|s| &s.output == output)
    }

    pub fn get(&self, output: &Output) -> Option<&Display> {
        self.list.iter().find(|s| &s.output == output)
    }

    /// The display at hand's shell.
    pub fn desk(&self) -> &Desk {
        match self.at.as_ref().and_then(|o| self.get(o)) {
            Some(d) => &d.desk,
            None => &self.spare,
        }
    }

    pub fn desk_mut(&mut self) -> &mut Desk {
        match self
            .at
            .as_ref()
            .and_then(|o| self.list.iter().position(|d| &d.output == o))
        {
            Some(i) => &mut self.list[i].desk,
            None => &mut self.spare,
        }
    }

    /// Every display's shell; with no display, the one there is.
    pub fn desks(&self) -> impl Iterator<Item = &Desk> {
        let spare = self.list.is_empty().then_some(&*self.spare);
        self.list.iter().map(|d| &*d.desk).chain(spare)
    }

    pub fn desks_mut(&mut self) -> impl Iterator<Item = &mut Desk> {
        let spare = self.list.is_empty().then_some(&mut *self.spare);
        self.list.iter_mut().map(|d| &mut *d.desk).chain(spare)
    }

    /// Every display with a place of its own, for going through them while the state changes.
    pub fn outputs(&self) -> Vec<Output> {
        self.list.iter().map(|s| s.output.clone()).collect()
    }

    pub fn mirror(&self, output: &Output) -> Option<&Mirror> {
        self.mirrors.iter().find(|m| &m.output == output)
    }

    /// A display shown, with a place of its own or as a mirror.
    pub fn named(&self, name: &str) -> Option<Output> {
        self.list
            .iter()
            .map(|s| &s.output)
            .chain(self.mirrors.iter().map(|m| &m.output))
            .find(|o| o.name() == name)
            .cloned()
    }
}

/// `SUBLINE_BUILTIN_CONNECTOR` names one more connector that stands for the panel: a virtual
/// card's (vkms) in the DRM check, which has no panel connectors.
pub fn is_builtin(connector_name: &str) -> bool {
    static EXTRA: std::sync::OnceLock<Option<String>> = std::sync::OnceLock::new();
    let extra = EXTRA.get_or_init(|| {
        std::env::var("SUBLINE_BUILTIN_CONNECTOR")
            .ok()
            .filter(|s| !s.is_empty())
    });
    ["eDP", "DSI", "LVDS"]
        .iter()
        .any(|p| connector_name.starts_with(p))
        || extra.as_deref() == Some(connector_name)
}

/// A guess for a monitor's scale from its density, until the user picks one: 1 per 110 ppi in
/// quarters, between 1 and 3.
pub fn guess_scale(width_px: i32, width_mm: i32) -> f64 {
    if width_mm <= 0 || width_px <= 0 {
        return 1.0;
    }
    let ppi = width_px as f64 / (width_mm as f64 / 25.4);
    ((ppi / 110.0) * 4.0).round().clamp(4.0, 12.0) / 4.0
}

/// A display's size in mm as it reports it; one that does not (headless) is taken to be
/// the Y705's panel, which the recorded traces are measured on.
pub fn size_mm(output: &Output) -> (f64, f64) {
    let size = output.physical_properties().size;
    if size.w > 0 && size.h > 0 {
        (size.w as f64, size.h as f64)
    } else {
        subline_gesture::Config::default().screen_mm
    }
}

/// Panels whose driver reports a size they do not have: (mode, reported, real), in px and mm.
const SIZE_QUIRKS: &[((i32, i32), (i32, i32), (i32, i32))] = &[
    // The Y705's panel through the nt36523 driver patch.
    ((1904, 3040), (168, 268), (118, 190)),
];

/// A connector's size in mm, as reported unless it is known to be wrong.
pub fn real_size_mm(mode: (i32, i32), reported: (i32, i32)) -> (i32, i32) {
    SIZE_QUIRKS
        .iter()
        .find(|(m, r, _)| *m == mode && *r == reported)
        .map_or(reported, |(_, _, real)| *real)
}

/// The point of `rects` nearest `p`.
fn clamp_to(
    rects: &[Rectangle<i32, Logical>],
    p: Point<f64, Logical>,
) -> Option<Point<f64, Logical>> {
    rects
        .iter()
        .map(|r| {
            let (x0, y0) = (r.loc.x as f64, r.loc.y as f64);
            Point::from((
                p.x.clamp(x0, x0 + r.size.w as f64 - 1.0),
                p.y.clamp(y0, y0 + r.size.h as f64 - 1.0),
            ))
        })
        .min_by(|a: &Point<f64, Logical>, b| {
            let d = |q: &Point<f64, Logical>| (q.x - p.x).powi(2) + (q.y - p.y).powi(2);
            d(a).total_cmp(&d(b))
        })
}

impl Subline {
    pub fn main_output(&self) -> Option<&Output> {
        self.displays.list.first().map(|s| &s.output)
    }

    pub fn is_main(&self, output: &Output) -> bool {
        self.main_output() == Some(output)
    }

    /// The display whose shell is at hand.
    pub fn current_index(&self) -> Option<usize> {
        self.displays.index(self.displays.at.as_ref()?)
    }

    pub fn desk(&self) -> &Desk {
        self.displays.desk()
    }

    /// The shell of the display `pos` is on, else the one at hand: what the pointer is over.
    pub fn desk_at(&self, pos: Point<f64, Logical>) -> &Desk {
        match self.output_at(pos).and_then(|o| self.displays.index(&o)) {
            Some(i) => &self.displays.list[i].desk,
            None => self.desk(),
        }
    }

    pub fn desk_mut(&mut self) -> &mut Desk {
        self.displays.desk_mut()
    }

    pub fn current_output(&self) -> Option<&Output> {
        self.current_index().map(|i| &self.displays.list[i].output)
    }

    /// The display the keyboard is on, which banners and the volume come up on.
    pub fn keyboard_index(&self) -> Option<usize> {
        self.displays
            .keyboard
            .as_ref()
            .and_then(|k| self.displays.index(k))
            .or(self.current_index())
    }

    /// The display a touchscreen's touches land on: an internal one on the built-in display,
    /// an external (USB) one on the display `[touch] output` names (connector or EDID), else on
    /// the first that is not built in; without either, the main display. None when its display
    /// is connected but not shown with a place of its own (off, or mirroring): the touches go
    /// nowhere.
    pub fn touch_display_of(&self, device: &smithay::reexports::input::Device) -> Option<usize> {
        let usb = self
            .input
            .touchscreens
            .iter()
            .find(|(d, _)| d == device)
            .is_some_and(|(_, usb)| *usb);
        self.touch_display_on(usb)
    }

    pub fn touch_display_on(&self, usb: bool) -> Option<usize> {
        if self.displays.list.is_empty() {
            return None;
        }
        let wanted = self.settings.touch_output.as_str();
        let named = (!wanted.is_empty())
            .then(|| {
                self.displays.list.iter().position(|s| {
                    s.output.name() == wanted || display_key(&s.output).contains(wanted)
                })
            })
            .flatten();
        let builtin = self.displays.list.iter().position(|s| s.builtin);
        let external = self.displays.list.iter().position(|s| !s.builtin);
        let heads = &self.outputs.heads;
        match usb {
            true if named.is_none()
                && !wanted.is_empty()
                && heads
                    .iter()
                    .any(|h| h.name == wanted || h.id().contains(wanted)) =>
            {
                None
            }
            true => Some(named.or(external).unwrap_or(0)),
            false if builtin.is_none() && heads.iter().any(|h| h.builtin) => None,
            false => Some(builtin.unwrap_or(0)),
        }
    }

    /// Displays a touchscreen lies on. Without libinput (headless) touch comes from the
    /// window or a trace, and lands on the main display.
    pub fn touch_displays(&self) -> Vec<usize> {
        if !self.caps.libinput {
            return if self.displays.list.is_empty() {
                Vec::new()
            } else {
                vec![0]
            };
        }
        let mut displays: Vec<usize> = self
            .input
            .touchscreens
            .iter()
            .filter_map(|(_, usb)| self.touch_display_on(*usb))
            .collect();
        displays.sort_unstable();
        displays.dedup();
        displays
    }

    pub fn on_touch_display(&self) -> bool {
        self.current_index()
            .is_some_and(|i| self.touch_displays().contains(&i))
    }

    /// The view of display `i`'s shell.
    pub fn view_of_display(&self, i: usize) -> View {
        self.displays.list[i].desk.shell.view
    }

    /// Where the on-screen keyboard comes up: on the touch display whose grid holds what is
    /// typed into (a shell field is the keyboard's display's). Called up by hand, it is on the
    /// keyboard's display if that is a touch display, else the first one; with no touch display
    /// at all, the keyboard's display.
    pub fn osk_display(&self) -> Option<usize> {
        if let Some(pad) = self.input_pad_display() {
            return Some(pad);
        }
        let touch = self.touch_displays();
        let keyboard = self.keyboard_index();
        let typed = match self.field.is_some() || self.lock.locked() {
            true => keyboard,
            false => self
                .text_inputs
                .focus()
                .and_then(|s| self.window_for_surface(s))
                .and_then(|w| {
                    self.drawer_display(&w).or_else(|| {
                        self.grid_of_window(&w)
                            .and_then(|g| self.display_of_grid(g))
                    })
                }),
        };
        if let Some(i) = typed.filter(|i| touch.contains(i)) {
            return Some(i);
        }
        if !self.osk.manual() && !self.lock.locked() {
            return None;
        }
        match touch.first() {
            None => keyboard,
            Some(&first) => Some(keyboard.filter(|k| touch.contains(k)).unwrap_or(first)),
        }
    }

    /// The display the keyboard was last called up on, which it also goes away on.
    pub fn osk_shown(&self) -> Option<usize> {
        self.displays.index(self.displays.osk.as_ref()?)
    }

    pub fn osk_view(&self) -> Option<Rectangle<i32, Logical>> {
        self.space
            .output_geometry(&self.displays.list.get(self.osk_shown()?)?.output)
    }

    pub fn on_osk_display(&self) -> bool {
        self.current_index().is_some() && self.current_index() == self.osk_shown()
    }

    pub fn grid_of_display(&self, i: usize) -> usize {
        self.displays.list[i].grid
    }

    pub fn display_of_grid(&self, grid: usize) -> Option<usize> {
        self.displays.list.iter().position(|s| s.grid == grid)
    }

    /// The number of the grid the display at hand shows.
    pub fn grid_at_hand(&self) -> usize {
        self.current_index()
            .map_or(self.displays.unplugged_grid, |i| self.displays.list[i].grid)
    }

    /// The layout of the grid the display at hand shows.
    pub fn layout(&self) -> &TileLayout {
        self.grids.get(self.grid_at_hand())
    }

    pub fn layout_mut(&mut self) -> &mut TileLayout {
        let grid = self.grid_at_hand();
        self.grids.get_mut(grid)
    }

    pub fn grid_of_window(&self, window: &Window) -> Option<usize> {
        self.grids.grid_of_window(window)
    }

    pub fn all_windows(&self) -> impl Iterator<Item = &Window> {
        self.grids.windows()
    }

    /// Display `i`'s shell at hand.
    fn switch_to(&mut self, i: usize) {
        let Some(current) = self.current_index() else {
            return;
        };
        if current == i || i >= self.displays.list.len() {
            return;
        }
        self.displays.at = Some(self.displays.list[i].output.clone());
    }

    /// Runs `f` with display `i`'s shell at hand, then puts the one that was back.
    pub fn with_display_at<T>(&mut self, i: usize, f: impl FnOnce(&mut Self) -> T) -> T {
        let back = self
            .current_index()
            .map(|c| self.displays.list[c].output.clone());
        self.switch_to(i);
        let out = f(self);
        if let Some(b) = back.and_then(|back| self.displays.index(&back)) {
            self.switch_to(b);
        }
        out
    }

    /// Runs `f` with display `output`'s shell at hand, then puts the one that was back; None
    /// when it has no place of its own (gone, or a mirror).
    pub fn with_display<T>(
        &mut self,
        output: &Output,
        f: impl FnOnce(&mut Self) -> T,
    ) -> Option<T> {
        let i = self.displays.index(output)?;
        Some(self.with_display_at(i, f))
    }

    /// Whether any display's shell still moves.
    pub fn displays_animating(&self) -> bool {
        (0..self.displays.list.len()).any(|i| self.display_animating(i))
    }

    /// Display `i`'s own motion: its cells, its camera, its surfaces.
    pub fn display_animating(&self, i: usize) -> bool {
        let desk = &self.displays.list[i].desk;
        desk.scene.motion.0.is_moving()
            || desk.scene.motion.1.is_moving()
            || desk.scene.camera.is_moving()
            || self.surfaces_display_animating(i)
    }

    /// Moves every display's shell along to `now`; whether any display's cell view was moving.
    pub fn displays_tick(&mut self, now: std::time::Instant) -> bool {
        let mut moving = false;
        let mut rested = Vec::new();
        for i in 0..self.displays.list.len() {
            if let Some(here) = self.here(i) {
                let was = self.display_tick(&here, now);
                let (x, y) = &self.displays.list[i].desk.scene.motion;
                if was && !x.is_moving() && !y.is_moving() {
                    rested.push(i);
                }
                moving |= was;
            }
        }
        for i in rested {
            let layout = self.grids.get(self.grid_of_display(i));
            if self.displays.list[i].desk.shell.view == View::Cell && layout.active_is_empty() {
                self.with_display_at(i, |s| s.shell_changed());
            }
        }
        moving
    }

    /// Whether what `output` shows is on its way: the camera or the cells moving by themselves or
    /// under a finger.
    pub fn view_moving(&self, output: &Output) -> bool {
        self.displays.get(output).is_some_and(|d| {
            let (x, y) = &d.desk.scene.motion;
            d.desk.scene.camera.is_moving()
                || d.desk.scene.camera.is_held()
                || x.is_moving()
                || y.is_moving()
        })
    }

    /// How the camera lands on a display `size` big: the pixel knobs over half its longer side.
    fn camera_landing(&self, size: smithay::utils::Size<i32, Logical>) -> crate::motion::Landing {
        let edge = (size.w.max(size.h) as f64 / 2.0).max(1.0);
        let s = &self.settings;
        crate::motion::Landing {
            within: s.number("gesture.zoom_settle_px") / edge,
            quicken: s.number("gesture.zoom_quicken_px") / edge,
            by: s.number("gesture.zoom_quicken"),
        }
    }

    /// Display `here`'s own motion; whether its cell view was moving.
    fn display_tick(&mut self, here: &crate::surfaces::Here, now: std::time::Instant) -> bool {
        self.move_dip(here, now);
        let landing = self.camera_landing(here.viewport.size);
        self.displays.list[here.display]
            .desk
            .scene
            .camera
            .tick(now, landing);
        self.surfaces_display_tick(here, now);
        let motion = &mut self.displays.list[here.display].desk.scene.motion;
        let moving = motion.0.is_moving() || motion.1.is_moving();
        motion.0.tick(now, crate::motion::SETTLED_PX);
        motion.1.tick(now, crate::motion::SETTLED_PX);
        moving
    }

    /// The camera draws back by `moves.zoom` while display `here`'s cells move on the cell view,
    /// as far as they are from rest; with a finger on them it follows at once.
    fn move_dip(&mut self, here: &crate::surfaces::Here, now: std::time::Instant) {
        let omega = self.recognizer.config.spring_omega;
        let depth = self.settings.number("moves.zoom");
        let on = depth > 0.0 && !crate::motion::reduced();
        let desk = &mut *self.displays.list[here.display].desk;
        let (x, y) = &desk.scene.motion;
        let size = here.viewport.size.to_f64();
        let remaining =
            (x.value(now).abs() / size.w.max(1.0)).max(y.value(now).abs() / size.h.max(1.0));
        let to = if on && desk.shell.view == View::Cell {
            crate::motion::dip(depth, remaining)
        } else {
            1.0
        };
        let held = matches!(x, Motion::Drag { .. }) || matches!(y, Motion::Drag { .. });
        desk.scene.camera.dip_to(to, held && to < 1.0, now, omega);
        let dipping = to < 1.0;
        if dipping && !desk.moves.dipping {
            desk.moves.dips += 1;
        }
        desk.moves.dipping = dipping;
    }

    /// Display `i`'s panel.
    pub fn panel_of_display(&self, i: usize) -> &crate::panel::Panel {
        &self.displays.list[i].desk.shell.panel
    }

    /// Every display's panel.
    pub fn panels(&self) -> impl Iterator<Item = &crate::panel::Panel> {
        self.displays.desks().map(|d| &d.shell.panel)
    }

    pub fn panels_mut(&mut self) -> impl Iterator<Item = &mut crate::panel::Panel> {
        self.displays.desks_mut().map(|d| &mut d.shell.panel)
    }

    /// Display `i`'s grids, by number.
    pub fn grids_of_display(&self, i: usize) -> Vec<usize> {
        (0..self.grids.len())
            .filter(|&g| self.owner_of_grid(g) == Some(i))
            .collect()
    }

    /// The display a grid belongs to.
    pub fn owner_of_grid(&self, grid: usize) -> Option<usize> {
        self.displays.index(self.grids.owner(grid)?)
    }

    pub fn grid_exists(&self, grid: usize) -> bool {
        self.grids.exists(grid)
    }

    pub fn grid_count(&self) -> usize {
        self.grids.numbers().count()
    }

    /// An empty layout for grid `grid`, at its size and on the cell a login opens.
    pub fn blank_layout(&self, grid: usize) -> TileLayout {
        let mut layout = TileLayout::default();
        layout.set_policy(crate::settings::tile_policy(&self.settings));
        let (rows, columns) = self.settings.grid_size(grid);
        layout.set_grid(rows, columns);
        let start = crate::settings::default_cell(layout.grid());
        layout.go_to_cell(start);
        layout
    }

    /// A number no grid has and no display stands on, the lowest first.
    fn grid_unused(&mut self) -> usize {
        match (0..self.grids.len())
            .find(|&g| !self.grid_exists(g) && self.display_of_grid(g).is_none())
        {
            Some(g) => g,
            None => self.grids.push(self.blank_layout(self.grids.len())),
        }
    }

    /// Whether grid `grid` is there, made on display `i` if it can be.
    pub fn grid_or_make(&mut self, grid: usize, i: usize) -> bool {
        if !self.grid_exists(grid) {
            if grid >= MAX_GRIDS || self.display_of_grid(grid).is_some() {
                return false;
            }
            self.make_grid(grid, i);
        }
        true
    }

    /// Grid `grid`, which none has, on display `i`.
    fn make_grid(&mut self, grid: usize, i: usize) {
        let output = self.displays.list[i].output.clone();
        self.grids.make(
            grid,
            self.blank_layout(grid),
            display_key(&output),
            Some(output),
        );
        tracing::debug!(grid, display = i, "grid made");
    }

    /// Grids with no window that no display shows go, as Hyprland's empty workspaces do; a
    /// tile kept for a window to come keeps its grid.
    pub fn grids_prune(&mut self) {
        for grid in 0..self.grids.len() {
            let unused = self.grid_exists(grid)
                && self.grids.get(grid).tiles().next().is_none()
                && self.display_of_grid(grid).is_none();
            if unused {
                tracing::debug!(grid, "grid dropped");
                self.grids.drop_grid(grid, self.blank_layout(grid));
            }
        }
    }

    /// Every grid on the display it belongs to and every display showing one of its own. A grid
    /// goes back to its home display when that is plugged in; one whose display went goes to
    /// the keyboard's (or the main) display. A display left without the grid it showed shows
    /// the one it showed last, else its first, else a new one; `want` are displays told which
    /// of theirs to show.
    pub fn grids_settle(&mut self, want: &[(usize, usize)]) {
        let fallback = self
            .keyboard_index()
            .or((!self.displays.list.is_empty()).then_some(0));
        for g in 0..self.grids.len() {
            let Some(home) = self.grids.home(g).map(str::to_owned) else {
                continue;
            };
            let current = self.owner_of_grid(g);
            let at_home = |i: &usize| display_key(&self.displays.list[*i].output) == home;
            let owner = current
                .filter(at_home)
                .or_else(|| (0..self.displays.list.len()).find(at_home))
                .or(current)
                .or(fallback);
            self.grids
                .set_owner(g, owner.map(|i| self.displays.list[i].output.clone()));
        }
        let mut shows = Vec::new();
        for i in 0..self.displays.list.len() {
            let shown = self.grid_of_display(i);
            let wanted = want
                .iter()
                .find(|(d, g)| *d == i && self.owner_of_grid(*g) == Some(i))
                .map(|(_, g)| *g);
            let change = match wanted {
                Some(g) => (g != shown).then_some(Some(g)),
                None if self.grid_exists(shown) && self.owner_of_grid(shown) == Some(i) => None,
                None => {
                    let key = display_key(&self.displays.list[i].output);
                    let last = self.grids.remembered(&key);
                    let own = self.grids_of_display(i);
                    Some(last.filter(|g| own.contains(g)).or(own.first().copied()))
                }
            };
            if let Some(change) = change {
                shows.push((i, change));
            }
        }
        // Each display that changes steps off first, so none takes a grid another still shows.
        for &(i, _) in &shows {
            let park = self.grid_unused();
            self.with_display_at(i, |s| s.take_grid(park));
        }
        for (i, grid) in shows {
            let grid = grid.unwrap_or_else(|| {
                let parked = (0..self.grids.len()).find(|&g| {
                    !self.grid_exists(g) && self.display_of_grid(g).is_none_or(|s| s == i)
                });
                let g = parked.unwrap_or_else(|| self.grid_unused());
                self.make_grid(g, i);
                g
            });
            self.with_display_at(i, |s| s.take_grid(grid));
        }
        self.grids_prune();
        self.relayout();
        self.verify_invariants();
    }

    /// A display that came: the built-in panel goes first, the rest to the right in the order
    /// they came. It takes back its grids and shows the one it showed; a display new to the
    /// grids shows a new one, the lowest number free (the first display grid 1).
    pub fn add_display(&mut self, output: Output, builtin: bool, global: Option<GlobalId>) {
        let slot = (0..)
            .find(|n| !self.displays.list.iter().any(|s| s.slot == *n))
            .unwrap();
        self.space.map_output(&output, (slot * VIEW_STRIDE, 0));
        let (grid, mut desk) = match self.displays.list.is_empty() {
            true => {
                self.displays.keyboard = Some(output.clone());
                self.displays.at = Some(output.clone());
                (
                    self.displays.unplugged_grid,
                    std::mem::take(&mut self.displays.spare),
                )
            }
            false => (self.grid_unused(), Box::default()),
        };
        desk.scene.camera = Camera::new(self.overview_zoom());
        tracing::info!(name = output.name(), builtin, slot, "display added");
        let display = Display {
            output,
            builtin,
            slot,
            global,
            place: None,
            grid,
            desk,
        };
        let i = if builtin {
            self.displays.list.insert(0, display);
            0
        } else {
            self.displays.list.push(display);
            self.displays.list.len() - 1
        };
        self.grids_settle(&[]);
        self.with_display_at(i, |s| s.shell_changed());
        self.relayout();
        self.verify_invariants();
        self.input_pad_display_came(builtin);
    }

    /// A display that went. Its grids go, as they are, to the display with the keyboard (or the
    /// main one) and come back when it does. Turned off (or made a mirror) with the keyboard on
    /// it, the grid it showed stays in sight on the display taking it, and the keyboard goes
    /// along. A pointer that was on it comes back to the nearest
    /// place that is still shown, and the keyboard to the panel. A drag under way is cancelled.
    pub fn remove_display(&mut self, output: &Output, turned_off: bool) {
        let Some(i) = self.displays.index(output) else {
            return;
        };
        self.dnd_cancel();
        let focused = turned_off && self.keyboard_index() == Some(i);
        if self.current_index() == Some(i) && self.displays.list.len() > 1 {
            let to = if i == 0 { 1 } else { 0 };
            self.switch_to(to);
            self.displays.keyboard = Some(self.displays.list[to].output.clone());
        }
        let pointer = self.pointer_global();
        let grid = self.grid_of_display(i);
        let display = self.displays.list.remove(i);
        if display.builtin {
            self.rotation.turning = false;
        }
        if self.displays.list.is_empty() {
            self.displays.unplugged_grid = grid;
            self.displays.at = None;
            self.displays.spare = display.desk;
        }
        self.grids.remember(display_key(output), grid);
        self.space.unmap_output(output);
        tracing::info!(name = output.name(), grid, "display removed");
        self.grids_settle(&[]);
        if focused && let Some(to) = self.owner_of_grid(grid) {
            let key = display_key(&self.displays.list[to].output);
            let shown = self.grid_of_display(to);
            self.grids.remember(key, shown);
            self.grids_settle(&[(to, grid)]);
            self.focus_display(to);
        }
        if let Some(pointer) = pointer {
            self.pointer_warp(pointer);
        }
        self.input_pad_display_went();
        // Clients binding it just now must not find it gone: hidden first, removed later.
        if let Some(global) = display.global {
            self.display_handle
                .disable_global::<Subline>(global.clone());
            let _ = self.loop_handle.insert_source(
                Timer::from_duration(Duration::from_secs(10)),
                move |_, _, state| {
                    state
                        .display_handle
                        .remove_global::<Subline>(global.clone());
                    TimeoutAction::Drop
                },
            );
        }
        self.verify_invariants();
    }

    /// A display that shows `source`'s picture from now on.
    pub fn add_mirror(&mut self, output: Output, source: Output) {
        tracing::info!(
            name = output.name(),
            source = source.name(),
            "display mirrors"
        );
        let scale = output.current_scale().fractional_scale();
        self.displays.mirrors.retain(|m| m.output != output);
        self.displays.mirrors.push(Mirror {
            output,
            source,
            scale,
        });
        self.mirrors_follow();
        self.request_redraw();
    }

    /// A display that stops mirroring, its own scale back.
    pub fn remove_mirror(&mut self, output: &Output) -> Option<Mirror> {
        let i = self
            .displays
            .mirrors
            .iter()
            .position(|m| &m.output == output)?;
        let mirror = self.displays.mirrors.remove(i);
        mirror.output.change_current_state(
            None,
            None,
            Some(smithay::output::Scale::Fractional(mirror.scale)),
            None,
        );
        tracing::info!(name = output.name(), "display stops mirroring");
        Some(mirror)
    }

    /// A display gone or turned off, whether it had a place or mirrored.
    pub fn remove_output(&mut self, output: &Output, turned_off: bool) {
        self.layers_close(output);
        self.color.forget(output);
        self.protocols.gamma_control.output_removed(output);
        if self.remove_mirror(output).is_none() {
            self.remove_display(output, turned_off);
        }
        self.captures_drop_gone();
        self.image_capture_drop_gone();
    }

    /// Each mirror shows its source at the source's scale; one whose source went shows the main
    /// display.
    pub fn mirrors_follow(&mut self) {
        let main = self.main_output().cloned();
        for m in &mut self.displays.mirrors {
            if !self.displays.list.iter().any(|s| s.output == m.source)
                && let Some(main) = &main
            {
                m.source = main.clone();
            }
            let scale = m.source.current_scale().fractional_scale();
            if (m.output.current_scale().fractional_scale() - scale).abs() > 1e-9 {
                m.output.change_current_state(
                    None,
                    None,
                    Some(smithay::output::Scale::Fractional(scale)),
                    None,
                );
            }
        }
    }

    /// The keyboard goes to display `i`, to the focused window of its grid.
    /// The input pad's display never takes the keyboard: its top bar and panels have it at hand
    /// only for a finger (`input_pad_shell`).
    pub fn focus_display(&mut self, i: usize) {
        if self.input_pad_display() == Some(i) {
            return;
        }
        if i >= self.displays.list.len() || self.current_index() == Some(i) {
            return;
        }
        tracing::debug!(
            display = self.displays.list[i].output.name(),
            "focus display"
        );
        self.home_leave();
        self.switch_to(i);
        self.displays.keyboard = Some(self.displays.list[i].output.clone());
        self.osk_aim();
        self.relayout();
    }

    pub fn focus_output(&mut self, output: &Output) {
        if let Some(i) = self.displays.index(output) {
            self.focus_display(i);
        }
    }

    /// Grid `grid` shown on the display it belongs to, with the keyboard there; one there is
    /// not yet is made on the display at hand. Called from the overview, it shows in the
    /// overview there.
    pub fn show_grid(&mut self, grid: usize) {
        let Some(current) = self.current_index() else {
            return;
        };
        if !self.grid_or_make(grid, current) {
            return;
        }
        // Out of sight under the input pad, it comes to the display the pad serves.
        if let (Some(pad), Some(to)) = (self.input_pad_display(), self.input_pad_target())
            && self.owner_of_grid(grid) == Some(pad)
        {
            self.give_grid(grid, to);
        }
        let Some(owner) = self.owner_of_grid(grid) else {
            return;
        };
        let overview =
            (self.desk().shell.view == View::Overview).then_some(self.desk().shell.whole);
        self.focus_display(owner);
        let from = self.grid_at_hand();
        if grid != from {
            tracing::debug!(grid, "show grid");
            let left = self.moves_leaving();
            self.take_grid(grid);
            if let Some(left) = left {
                self.moves_fade(left, from);
            }
        }
        match overview {
            Some(true) if self.whole_zoom().is_some() => self.set_whole(),
            Some(_) if self.desk().shell.view != View::Overview => self.set_view(View::Overview),
            _ => {}
        }
        self.grids_prune();
        self.relayout();
    }

    /// A new grid on the display at hand, shown; it goes again once left without a window.
    pub fn show_new_grid(&mut self) {
        if let Some(grid) = self.next_grid() {
            self.show_grid(grid);
        }
    }

    /// The number a new grid gets, while there are fewer than nine.
    pub fn next_grid(&self) -> Option<usize> {
        (0..MAX_GRIDS).find(|&g| !self.grid_exists(g) && self.display_of_grid(g).is_none())
    }

    /// Grid `grid` belongs to display `i` from now on and shows there; the display it leaves
    /// shows another of its own. Its home is `i` now: it no longer goes back to where it was.
    pub fn give_grid(&mut self, grid: usize, i: usize) {
        if !self.grid_exists(grid)
            || i >= self.displays.list.len()
            || self.owner_of_grid(grid) == Some(i)
        {
            return;
        }
        tracing::debug!(grid, display = i, "grid given");
        let output = self.displays.list[i].output.clone();
        self.grids.rehome(grid, display_key(&output), Some(output));
        self.grids_settle(&[(i, grid)]);
    }

    /// Grid `grid` takes number `to`, and a grid that had it takes `grid`'s. Nothing moves: each
    /// display shows what it showed, and the grids' own sizes (`grid.size_N`) trade too.
    pub fn renumber_grid(&mut self, grid: usize, to: usize) -> Result<(), String> {
        if grid >= MAX_GRIDS || to >= MAX_GRIDS {
            return Err(format!("grids are numbered 1 to {MAX_GRIDS}"));
        }
        if !self.grid_exists(grid) {
            return Err(format!("no grid {}", grid + 1));
        }
        if grid == to {
            return Ok(());
        }
        tracing::debug!(grid, to, "grid renumbered");
        self.grids.swap(grid, to);
        let swapped = |g| crate::grids::swapped(g, grid, to);
        for display in &mut self.displays.list {
            display.grid = swapped(display.grid);
        }
        self.displays.unplugged_grid = swapped(self.displays.unplugged_grid);
        let own = |g: usize| self.settings.grid_sizes.get(&(g + 1)).copied();
        let (a, b) = (own(grid), own(to));
        if a != b {
            let written = crate::settings::change(|text| {
                subline_config::edit_grid_size(
                    &subline_config::edit_grid_size(text, grid, b)?,
                    to,
                    a,
                )
            });
            match written {
                Ok(()) => self.settings_load(false),
                Err(err) => tracing::warn!(%err, "grid sizes: not saved"),
            }
        }
        self.relayout();
        self.request_redraw();
        self.session_changed();
        self.verify_invariants();
        Ok(())
    }

    /// The focused window to grid `grid`, into its current cell as a new window there goes.
    /// When a display shows that grid the keyboard goes along; otherwise it stays here unless
    /// `grid.send_follows` brings the grid here after it.
    pub fn send_to_grid(&mut self, grid: usize) {
        let Some(tile) = self.layout().active_tile().cloned() else {
            return;
        };
        if grid == self.grid_at_hand() {
            return;
        }
        self.move_tile_to_grid(&tile, grid);
        if !self.grids.get(grid).tiles().any(|t| *t == tile) {
            return;
        }
        if let Some(i) = self.display_of_grid(grid) {
            self.focus_display(i);
            self.layout_mut().focus_tile(&tile);
            self.home_gives_way();
        } else if self.settings.flag("grid.send_follows") {
            self.show_grid(grid);
            self.layout_mut().focus_tile(&tile);
        }
        self.relayout();
    }

    /// `window` of the grid at hand into grid `grid`'s current cell, the grid made on this
    /// display if there is none; the keyboard stays.
    pub fn move_window_to_grid(&mut self, window: &Window, grid: usize) {
        let Some(current) = self.current_index() else {
            return;
        };
        if grid == self.grid_at_hand() {
            return;
        }
        if self.layout().locate(window).is_none() {
            return;
        }
        if !self.grid_or_make(grid, current) {
            return;
        }
        tracing::debug!(grid, "window to grid");
        self.layout_mut().remove_window(window);
        self.grids.get_mut(grid).add_window(window.clone());
        self.grid_shown_changed(grid);
        self.shell_changed();
        self.relayout();
    }

    /// `tile` of the grid at hand goes to grid `grid`, made if it is not there: a window, or the
    /// place kept for one.
    pub fn move_tile_to_grid(&mut self, tile: &crate::tile::Tile, grid: usize) {
        let id = match tile {
            crate::tile::Tile::Window(window) => return self.move_window_to_grid(window, grid),
            crate::tile::Tile::Coming(id) => *id,
        };
        let Some(current) = self.current_index() else {
            return;
        };
        if grid == self.grid_at_hand()
            || self.layout().locate_tile(tile).is_none()
            || !self.grid_or_make(grid, current)
        {
            return;
        }
        self.layout_mut().remove_coming(id);
        self.grids.get_mut(grid).add_coming(id);
        self.grid_shown_changed(grid);
        self.shell_changed();
        self.relayout();
    }

    /// Grid `grid` got a window: the display showing it, if any, leaves the home of an empty
    /// cell it showed.
    pub fn grid_shown_changed(&mut self, grid: usize) {
        let Some(i) = self.display_of_grid(grid) else {
            return;
        };
        self.with_display_at(i, |s| s.home_gives_way());
    }

    /// The display at hand shows `grid` from now on, as it is.
    fn take_grid(&mut self, grid: usize) {
        self.seams_let_go();
        match self.current_index() {
            Some(i) => self.displays.list[i].grid = grid,
            None => self.displays.unplugged_grid = grid,
        }
        self.desk_mut().last_rest = None;
        self.desk_mut().scene.motion = (Motion::Still, Motion::Still);
        self.overview_reset();
        self.home_gives_way();
    }

    /// The focused window to the grid of the display `dir` from this one.
    pub fn send_to_display(&mut self, dir: Dir) {
        if let Some(i) = self.display_towards(dir) {
            self.send_to_grid(self.grid_of_display(i));
        }
    }

    pub fn focus_display_towards(&mut self, dir: Dir) {
        if let Some(i) = self.display_towards(dir) {
            self.focus_display(i);
        }
    }

    /// Goes to `window` wherever it is: its grid on its display, or its drawer out here.
    pub fn go_to_window(&mut self, window: &Window) {
        if let Some(drawer) = self.drawers.slot_of(window) {
            self.drawer_open(drawer);
            return;
        }
        let Some(grid) = self.grid_of_window(window) else {
            return;
        };
        self.show_grid(grid);
        self.layout_mut().focus_window(window);
        self.set_view(View::Cell);
        self.relayout();
    }

    /// The display at hand's place in the arrangement.
    fn arranged(&self, i: usize) -> Option<Rectangle<i32, Logical>> {
        let s = self.displays.list.get(i)?;
        Some(Rectangle::new(
            s.output.current_location(),
            self.space.output_geometry(&s.output)?.size,
        ))
    }

    /// The display `dir` from the one at hand: of those whose middle lies that way, the nearest,
    /// straight ahead before aside.
    pub fn display_towards(&self, dir: Dir) -> Option<usize> {
        let (dx, dy) = dir.delta();
        let current = self.current_index()?;
        let middle = |r: Rectangle<i32, Logical>| {
            (
                r.loc.x as f64 + r.size.w as f64 / 2.0,
                r.loc.y as f64 + r.size.h as f64 / 2.0,
            )
        };
        let (x0, y0) = middle(self.arranged(current)?);
        (0..self.displays.list.len())
            .filter(|&i| i != current)
            .filter_map(|i| {
                let (x, y) = middle(self.arranged(i)?);
                let along = (x - x0) * dx as f64 + (y - y0) * dy as f64;
                let aside = ((x - x0) * dy as f64).abs() + ((y - y0) * dx as f64).abs();
                (along > 0.0).then_some((i, along + 2.0 * aside))
            })
            .min_by(|a, b| a.1.total_cmp(&b.1))
            .map(|(i, _)| i)
    }

    /// The display a window is on.
    pub fn output_of(&self, window: &Window) -> Option<Output> {
        let at = self.space.element_location(window)?;
        self.output_at(at.to_f64())
    }

    /// Places each display where it wants to be, or right of the others, then settles them side
    /// by side without overlap (the main one holding still), and tells clients where each lies.
    pub fn arrange_displays(&mut self) {
        use subline_config::displays::arrange::{Rect, settle};
        let mut wanted = Vec::new();
        let mut shown = Vec::new();
        for display in &self.displays.list {
            let Some(size) = self.space.output_geometry(&display.output).map(|g| g.size) else {
                continue;
            };
            let right = wanted
                .iter()
                .map(|r: &Rect| r.x.saturating_add(r.w))
                .max()
                .unwrap_or(0);
            let at = display.place.unwrap_or(Point::from((right, 0)));
            wanted.push(Rect::new(at.x, at.y, size.w, size.h));
            shown.push(display.output.clone());
        }
        for (output, r) in shown.iter().zip(settle(&wanted)) {
            let at = Point::from((r.x, r.y));
            if output.current_location() != at {
                output.change_current_state(None, None, None, Some(at));
            }
        }
    }

    /// Each display's place in the arrangement and its view in the space.
    pub(crate) fn display_rects(&self) -> Vec<(Rectangle<i32, Logical>, Rectangle<i32, Logical>)> {
        self.displays
            .list
            .iter()
            .filter_map(|s| {
                let view = self.space.output_geometry(&s.output)?;
                Some((Rectangle::new(s.output.current_location(), view.size), view))
            })
            .collect()
    }

    /// Where a point of the space lies in the arrangement, if a display shows it.
    pub fn global_of(&self, pos: Point<f64, Logical>) -> Option<Point<f64, Logical>> {
        self.display_rects()
            .into_iter()
            .find(|(_, view)| view.to_f64().contains(pos))
            .map(|(at, view)| pos - view.loc.to_f64() + at.loc.to_f64())
    }

    /// The point of the space shown at a point of the arrangement, or at the nearest shown one.
    /// The input pad's display is left out: the pointer never goes there.
    pub fn scene_of(&self, global: Point<f64, Logical>) -> Option<Point<f64, Logical>> {
        let pad = self
            .input_pad_display()
            .and_then(|i| self.space.output_geometry(&self.displays.list[i].output));
        let rects: Vec<_> = self
            .display_rects()
            .into_iter()
            .filter(|(_, view)| Some(*view) != pad)
            .collect();
        let global = clamp_to(&rects.iter().map(|(at, _)| *at).collect::<Vec<_>>(), global)?;
        let (at, view) = rects.iter().find(|(at, _)| at.to_f64().contains(global))?;
        Some(global - at.loc.to_f64() + view.loc.to_f64())
    }

    pub fn pointer_global(&self) -> Option<Point<f64, Logical>> {
        let pos = self.seat.get_pointer()?.current_location();
        self.global_of(pos).or_else(|| Some(pos))
    }

    /// The display a point of the space is on.
    pub fn output_at(&self, pos: Point<f64, Logical>) -> Option<Output> {
        self.displays
            .list
            .iter()
            .find(|s| {
                self.space
                    .output_geometry(&s.output)
                    .is_some_and(|g| g.to_f64().contains(pos))
            })
            .map(|s| s.output.clone())
    }

    /// The elements of whatever display `output` is: its own shell over its grid, or for a
    /// mirror its source's.
    pub fn output_elements<R>(
        &mut self,
        renderer: &mut R,
        output: &Output,
        scale: f64,
        rendition: subline_ipc::Rendition,
    ) -> Vec<OutputElement<R>>
    where
        R: crate::bake::Bake,
    {
        if let Some(source) = self.displays.mirror(output).map(|m| m.source.clone()) {
            return self.mirror_elements(renderer, output, &source, rendition);
        }
        let Some(view) = self.space.output_geometry(output) else {
            return Vec::new();
        };
        // Drawn where its view lies in the space, moved to the display's own origin.
        let origin = Point::<i32, Logical>::default() - view.loc;
        let offset = origin.to_physical_precise_round(scale);
        let Some(here) = self.displays.index(output).and_then(|i| self.here(i)) else {
            return Vec::new();
        };
        self.render_elements(&here, renderer, scale, rendition)
            .into_iter()
            .map(|e| {
                RelocateRenderElement::from_element(
                    RescaleRenderElement::from_element(e, Point::default(), 1.0),
                    offset,
                    Relocate::Relative,
                )
            })
            .collect()
    }

    /// `source`'s frame, as it draws it, scaled to fit `output` whole and centred.
    fn mirror_elements<R>(
        &mut self,
        renderer: &mut R,
        output: &Output,
        source: &Output,
        rendition: subline_ipc::Rendition,
    ) -> Vec<OutputElement<R>>
    where
        R: crate::bake::Bake,
    {
        let (Some(view), Some(from), Some(to)) = (
            self.space.output_geometry(source),
            source.current_mode(),
            output.current_mode(),
        ) else {
            return Vec::new();
        };
        let scale = source.current_scale().fractional_scale();
        let from = source.current_transform().transform_size(from.size);
        let to = output.current_transform().transform_size(to.size);
        let (k, (dx, dy)) = subline_config::displays::arrange::letterbox(
            (from.w as f64, from.h as f64),
            (to.w as f64, to.h as f64),
        );
        let origin = view.loc.to_physical_precise_round(scale);
        let offset = Point::<i32, Physical>::from((dx.round() as i32, dy.round() as i32)) - origin;
        let Some(mut here) = self.displays.index(source).and_then(|i| self.here(i)) else {
            return Vec::new();
        };
        here.mirror = true;
        self.render_elements(&here, renderer, scale, rendition)
            .into_iter()
            .map(|e| {
                RelocateRenderElement::from_element(
                    RescaleRenderElement::from_element(e, origin, k),
                    offset,
                    Relocate::Relative,
                )
            })
            .collect()
    }

    pub fn displays_state(&self) -> Vec<subline_ipc::DisplayGrid> {
        let current = self.current_index();
        (0..self.displays.list.len())
            .map(|i| {
                let grid = self.grid_of_display(i);
                let (top_bar_grids, top_bar_more) = self.top_bar_grids(i);
                subline_ipc::DisplayGrid {
                    output: self.displays.list[i].output.name(),
                    grid: grid + 1,
                    cell: subline_ipc::CellAt::of(
                        self.grids.get(grid).current_cell(),
                        self.grids.get(grid).grid(),
                    ),
                    focused: Some(i) == current,
                    view: Some(self.displays.list[i].desk.shell.view),
                    whole: self.displays.list[i].desk.shell.whole,
                    top_bar_grids,
                    top_bar_more,
                    top_bar_monitor: self.displays.list[i]
                        .desk
                        .top_bar
                        .monitor
                        .filter(|_| self.top_bar_reserve() > 0),
                    top_bar_clipboard: self.displays.list[i]
                        .desk
                        .top_bar
                        .clipboard
                        .filter(|_| self.top_bar_reserve() > 0),
                    top_bar_spots: self.displays.list[i]
                        .desk
                        .top_bar
                        .spots
                        .iter()
                        .filter(|_| self.top_bar_reserve() > 0)
                        .map(|(spot, x, w)| (spot.name().to_owned(), *x, *w))
                        .collect(),
                    move_map: self.move_map_state(i),
                    move_maps: self.displays.list[i].desk.moves.map.shows,
                    grid_fades: self.displays.list[i].desk.moves.fades,
                    grid_fade: self.displays.list[i].desk.moves.fade.is_some(),
                    zoom: (self.displays.list[i].desk.scene.camera.zoom(self.frame) * 1000.0)
                        .round() as u32,
                    dips: self.displays.list[i].desk.moves.dips,
                    blocks: self.displays.list[i].desk.moves.blocks,
                    edge_lit: self.displays.list[i]
                        .desk
                        .moves
                        .blocked
                        .as_ref()
                        .map(|b| b.dir.name().to_owned()),
                    settling: self.displays.list[i].desk.tiles.settling(self.frame),
                    appearing: self.window_fades.appearing_state(
                        self.grids.get(grid).windows().chain(
                            self.dialogs
                                .iter()
                                .filter(|d| self.drawn_grid(d) == Some(grid)),
                        ),
                        self.frame,
                    ),
                    closing: self
                        .window_fades
                        .closing_state(&self.displays.list[i].output, self.frame),
                    turning: self
                        .window_fades
                        .morphing_state(self.grids.get(grid).windows(), self.frame),
                    late: self
                        .window_fades
                        .late_state(self.grids.get(grid).windows(), self.frame),
                }
            })
            .collect()
    }

    pub fn grids_state(&self) -> Vec<subline_ipc::GridState> {
        self.grids
            .numbers()
            .map(|g| {
                let layout = self.grids.get(g);
                subline_ipc::GridState {
                    number: g + 1,
                    display: self
                        .owner_of_grid(g)
                        .map(|i| self.displays.list[i].output.name()),
                    shown: self.display_of_grid(g).is_some(),
                    cell: subline_ipc::CellAt::of(layout.current_cell(), layout.grid()),
                    windows: layout.windows().map(crate::state::window_id).collect(),
                    size: Some(layout.grid().into()),
                }
            })
            .collect()
    }

    pub fn outputs_state(&self) -> subline_ipc::Outputs {
        let pointer = self.pointer_global().unwrap_or_default();
        let pointer_output = self
            .seat
            .get_pointer()
            .and_then(|p| self.output_at(p.current_location()))
            .map(|o| o.name());
        subline_ipc::Outputs {
            outputs: self.heads_info(),
            pointer: [pointer.x, pointer.y],
            pointer_output,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scale_from_density() {
        assert_eq!(guess_scale(1920, 527), 1.0, "24-inch 1080p");
        assert_eq!(guess_scale(3840, 597), 1.5, "27-inch 4K");
        assert_eq!(guess_scale(3840, 698), 1.25, "32-inch 4K");
        assert_eq!(guess_scale(2560, 0), 1.0, "no size known");
    }

    fn display(name: &str, desk: Box<Desk>) -> Display {
        let properties = smithay::output::PhysicalProperties {
            size: (0, 0).into(),
            subpixel: smithay::output::Subpixel::Unknown,
            make: String::new(),
            model: String::new(),
            serial_number: String::new(),
        };
        Display {
            output: Output::new(name.into(), properties),
            builtin: false,
            slot: 0,
            global: None,
            place: None,
            grid: 0,
            desk,
        }
    }

    #[test]
    fn the_shell_at_hand_is_the_named_displays() {
        let mut displays = Displays::default();
        displays.desk_mut().shell.dock = true;
        assert_eq!(
            displays.desks().count(),
            1,
            "with no display, the spare shell"
        );
        let first = display("A", std::mem::take(&mut displays.spare));
        displays.at = Some(first.output.clone());
        displays.list.push(first);
        displays.list.push(display("B", Box::default()));
        assert!(
            displays.desk().shell.dock,
            "the first display took the spare shell"
        );
        assert_eq!(
            displays.desks().count(),
            2,
            "the spare is not one of them while there are displays"
        );
        displays.at = Some(displays.list[1].output.clone());
        assert!(!displays.desk().shell.dock);
        displays.desk_mut().shell.dock = true;
        assert!(
            displays.list[1].desk.shell.dock,
            "nothing is swapped: the shell stays with its display"
        );
    }

    #[test]
    fn clamps_to_the_nearest_display() {
        let rects = [
            Rectangle::new((0, 0).into(), (100, 60).into()),
            Rectangle::new((100, 0).into(), (200, 120).into()),
        ];
        let p = |x: f64, y: f64| Point::<f64, Logical>::from((x, y));
        assert_eq!(clamp_to(&rects, p(50.0, 30.0)), Some(p(50.0, 30.0)));
        assert_eq!(
            clamp_to(&rects, p(50.0, 100.0)),
            Some(p(50.0, 59.0)),
            "below the smaller one"
        );
        assert_eq!(
            clamp_to(&rects, p(150.0, 100.0)),
            Some(p(150.0, 100.0)),
            "the taller one goes further down"
        );
        assert_eq!(clamp_to(&rects, p(400.0, -5.0)), Some(p(299.0, 0.0)));
    }
}
