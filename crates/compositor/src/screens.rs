//! Every display: where it sits among the others, which is the space the pointer moves in, and
//! where its own view lies in the space of windows. Views lie far apart there, so the cells laid
//! out around one display never reach another.
//!
//! Grids belong to displays: each display shows one of its own with a shell of its own. The
//! display at hand (the keyboard's, or the one being laid out or drawn) has its shell in
//! `Subline`'s fields; the others keep theirs in a `Desk` until they are at hand.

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
    motion::Motion,
    render::{Camera, OutputElement},
    ribbon::{Mode, Ribbon},
    state::Subline,
};

/// Further apart than any grid of cells reaches.
pub const VIEW_STRIDE: i32 = 1 << 20;

/// Grids are called by number, 1 to 9.
pub const MAX_GRIDS: usize = 9;

/// Whose a grid is. A number no grid has yet has no home.
#[derive(Debug, Default, Clone)]
pub struct Owned {
    /// The display it is on, while one is plugged in.
    pub display: Option<Output>,
    /// The EDID of the display it belongs to, which it goes back to when that comes back.
    pub home: Option<String>,
}

pub struct Screen {
    pub output: Output,
    /// The panel the touchscreen lies on (eDP, DSI, LVDS).
    pub builtin: bool,
    /// The view's place in the space: the first display's is the origin.
    slot: i32,
    pub global: Option<GlobalId>,
    /// Where it wants to be in the arrangement; without a place, right of the others.
    pub place: Option<Point<i32, Logical>>,
    /// Its shell while another display's is at hand.
    desk: Option<Box<Desk>>,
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

/// A display's own shell: the grid it shows, the zoom, its strip, dock and overview.
pub struct Desk {
    grid: usize,
    view: View,
    whole: bool,
    dock_shown: bool,
    panel: crate::shell::Panel,
    home: crate::home::Textures<crate::home::BakeKey>,
    camera: Camera,
    overview: crate::overview::Overview,
    motion: (Motion, Motion),
    settled: Option<(i32, usize, usize, Mode)>,
    cells: Vec<(Window, Rectangle<i32, Logical>)>,
    grid_cells: Vec<Rectangle<i32, Logical>>,
    highlight: crate::focus::Highlight,
    tiles: crate::tiles::Tiles,
    dock: crate::dock::Dock,
    strip: crate::strip::Strip,
    empty: crate::empty::Empty,
    wallpaper: crate::wallpaper::Wallpaper,
    /// Something of it was still moving when it was put away.
    animating: bool,
}

impl Desk {
    fn new(grid: usize) -> Self {
        Self {
            grid,
            view: View::Home,
            whole: false,
            dock_shown: false,
            panel: Default::default(),
            home: Default::default(),
            camera: Camera::default(),
            overview: Default::default(),
            motion: (Motion::Still, Motion::Still),
            settled: None,
            cells: Vec::new(),
            grid_cells: Vec::new(),
            highlight: Default::default(),
            tiles: Default::default(),
            dock: Default::default(),
            strip: Default::default(),
            empty: Default::default(),
            wallpaper: Default::default(),
            animating: false,
        }
    }
}

/// What a monitor is known by when it comes back: its EDID.
pub fn screen_key(output: &Output) -> String {
    let p = output.physical_properties();
    format!("{}|{}|{}", p.make, p.model, p.serial_number)
}

/// The first is the main display: the built-in panel, or else the first connected.
#[derive(Default)]
pub struct Screens {
    pub list: Vec<Screen>,
    /// Each grid's display, by number.
    pub owned: Vec<Owned>,
    /// The grid each display showed when it went, by its EDID.
    pub remembered: Vec<(String, usize)>,
    /// Windows were told their display's scale while there were several displays.
    pub several: bool,
    pub keyboard: Option<Output>,
    /// Where the on-screen keyboard is.
    pub osk: Option<Output>,
    pub mirrors: Vec<Mirror>,
    /// A mirror's picture is being drawn: the frame is not the source's own.
    pub mirroring: bool,
}

impl Screens {
    pub fn find(&self, output: &Output) -> Option<&Screen> {
        self.list.iter().find(|s| &s.output == output)
    }

    pub fn mirror(&self, output: &Output) -> Option<&Mirror> {
        self.mirrors.iter().find(|m| &m.output == output)
    }

    /// A display shown, with a place of its own or as a mirror.
    pub fn named(&self, name: &str) -> Option<Output> {
        self.list.iter().map(|s| &s.output).chain(self.mirrors.iter().map(|m| &m.output)).find(|o| o.name() == name).cloned()
    }
}

pub fn is_builtin(connector_name: &str) -> bool {
    ["eDP", "DSI", "LVDS"].iter().any(|p| connector_name.starts_with(p))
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

/// A display's size in mm as it reports it; one that does not (nested, headless) is taken to be
/// the Y705's panel, which the recorded traces are measured on.
pub fn size_mm(output: &Output) -> (f64, f64) {
    let size = output.physical_properties().size;
    if size.w > 0 && size.h > 0 { (size.w as f64, size.h as f64) } else { subline_gesture::Config::default().screen_mm }
}

/// Panels whose driver reports a size they do not have: (mode, reported, real), in px and mm.
const SIZE_QUIRKS: &[((i32, i32), (i32, i32), (i32, i32))] = &[
    // The Y705's panel through the nt36523 driver patch.
    ((1904, 3040), (168, 268), (118, 190)),
];

/// A connector's size in mm, as reported unless it is known to be wrong.
pub fn real_size_mm(mode: (i32, i32), reported: (i32, i32)) -> (i32, i32) {
    SIZE_QUIRKS.iter().find(|(m, r, _)| *m == mode && *r == reported).map_or(reported, |(_, _, real)| *real)
}

/// The point of `rects` nearest `p`.
fn clamp_to(rects: &[Rectangle<i32, Logical>], p: Point<f64, Logical>) -> Option<Point<f64, Logical>> {
    rects
        .iter()
        .map(|r| {
            let (x0, y0) = (r.loc.x as f64, r.loc.y as f64);
            Point::from((p.x.clamp(x0, x0 + r.size.w as f64 - 1.0), p.y.clamp(y0, y0 + r.size.h as f64 - 1.0)))
        })
        .min_by(|a: &Point<f64, Logical>, b| {
            let d = |q: &Point<f64, Logical>| (q.x - p.x).powi(2) + (q.y - p.y).powi(2);
            d(a).total_cmp(&d(b))
        })
}

impl Subline {
    pub fn primary_output(&self) -> Option<&Output> {
        self.screens.list.first().map(|s| &s.output)
    }

    pub fn is_primary(&self, output: &Output) -> bool {
        self.primary_output() == Some(output)
    }

    /// The display whose shell is at hand.
    pub fn current_index(&self) -> Option<usize> {
        self.screens.list.iter().position(|s| s.desk.is_none())
    }

    pub fn current_output(&self) -> Option<&Output> {
        self.current_index().map(|i| &self.screens.list[i].output)
    }

    /// The shell at hand is the main display's, or there is no display yet.
    pub fn on_main(&self) -> bool {
        self.current_index().is_none_or(|i| i == 0)
    }

    /// The main display's view: the login screen's, and what sizes are measured in.
    pub fn main_view(&self) -> Option<Rectangle<i32, Logical>> {
        self.space.output_geometry(self.primary_output()?)
    }

    /// The display the keyboard is on, which banners and the volume come up on.
    pub fn keyboard_index(&self) -> Option<usize> {
        self.screens.keyboard.as_ref().and_then(|k| self.screens.list.iter().position(|s| &s.output == k)).or(self.current_index())
    }

    /// The shell at hand is the keyboard's display's.
    pub fn on_keyboard(&self) -> bool {
        self.current_index() == self.keyboard_index()
    }

    /// The display a touchscreen's touches land on: an internal one on the built-in display,
    /// an external (USB) one on the display `[touch] output` names (connector or EDID), else on
    /// the first that is not built in; without either, the main display. None when its display
    /// is connected but not shown with a place of its own (off, or mirroring): the touches go
    /// nowhere.
    pub fn touch_screen_of(&self, device: &smithay::reexports::input::Device) -> Option<usize> {
        if self.screens.list.is_empty() {
            return None;
        }
        let wanted = self.settings.touch_output.as_str();
        let named = (!wanted.is_empty()).then(|| self.screens.list.iter().position(|s| s.output.name() == wanted || screen_key(&s.output).contains(wanted))).flatten();
        let builtin = self.screens.list.iter().position(|s| s.builtin);
        let external = self.screens.list.iter().position(|s| !s.builtin);
        // Safety: libinput's udev context is the one the device came from.
        let usb = unsafe { device.udev_device() }.is_some_and(|d| d.property_value("ID_BUS").is_some_and(|b| b == "usb"));
        let heads = &self.outputs.heads;
        match usb {
            true if named.is_none() && !wanted.is_empty() && heads.iter().any(|h| h.name == wanted || h.id().contains(wanted)) => None,
            true => Some(named.or(external).unwrap_or(0)),
            false if builtin.is_none() && heads.iter().any(|h| h.builtin) => None,
            false => Some(builtin.unwrap_or(0)),
        }
    }

    /// Displays a touchscreen lies on. Without libinput (nested, headless) touch comes from the
    /// window or a trace, and lands on the main display.
    pub fn touch_screens(&self) -> Vec<usize> {
        if !self.libinput {
            return if self.screens.list.is_empty() { Vec::new() } else { vec![0] };
        }
        let mut screens: Vec<usize> = self
            .input_devices
            .iter()
            .filter(|d| d.has_capability(smithay::reexports::input::DeviceCapability::Touch))
            .filter_map(|d| self.touch_screen_of(d))
            .collect();
        screens.sort_unstable();
        screens.dedup();
        screens
    }

    pub fn on_touch_display(&self) -> bool {
        self.current_index().is_some_and(|i| self.touch_screens().contains(&i))
    }

    /// The view of display `i`'s shell.
    pub fn view_of_screen(&self, i: usize) -> View {
        self.screens.list[i].desk.as_ref().map_or(self.shell.view, |d| d.view)
    }

    /// Where the on-screen keyboard comes up: on the touch display whose grid holds what is
    /// typed into (a shell field is the keyboard's display's). Called up by hand, it is on the
    /// keyboard's display if that is a touch display, else the first one; with no touch display
    /// at all, the keyboard's display.
    pub fn osk_screen(&self) -> Option<usize> {
        let touch = self.touch_screens();
        let keyboard = self.keyboard_index();
        let typed = match self.field.is_some() {
            true => keyboard,
            false => self
                .text_inputs
                .focus()
                .and_then(|s| self.window_for_surface(s))
                .and_then(|w| self.grid_of_window(&w))
                .and_then(|g| self.screen_of_grid(g)),
        };
        if let Some(i) = typed.filter(|i| touch.contains(i)) {
            return Some(i);
        }
        if !self.osk.manual {
            return None;
        }
        match touch.first() {
            None => keyboard,
            Some(&first) => Some(keyboard.filter(|k| touch.contains(k)).unwrap_or(first)),
        }
    }

    /// The display the keyboard was last called up on, which it also goes away on.
    fn osk_shown(&self) -> Option<usize> {
        let at = self.screens.osk.as_ref()?;
        self.screens.list.iter().position(|s| &s.output == at)
    }

    pub fn osk_view(&self) -> Option<Rectangle<i32, Logical>> {
        self.space.output_geometry(&self.screens.list.get(self.osk_shown()?)?.output)
    }

    pub fn on_osk_display(&self) -> bool {
        self.current_index().is_some() && self.current_index() == self.osk_shown()
    }

    pub fn grid_of_screen(&self, i: usize) -> usize {
        self.screens.list[i].desk.as_ref().map_or(self.grid, |d| d.grid)
    }

    pub fn screen_of_grid(&self, grid: usize) -> Option<usize> {
        (0..self.screens.list.len()).find(|&i| self.grid_of_screen(i) == grid)
    }

    pub fn grid_ref(&self, grid: usize) -> &Ribbon<Window> {
        if grid == self.grid { &self.ribbon } else { &self.grids[grid] }
    }

    pub fn grid_mut(&mut self, grid: usize) -> &mut Ribbon<Window> {
        if grid == self.grid { &mut self.ribbon } else { &mut self.grids[grid] }
    }

    pub fn grid_of_window(&self, window: &Window) -> Option<usize> {
        (0..self.grids.len()).find(|&g| self.grid_ref(g).windows().any(|w| w == window))
    }

    pub fn all_windows(&self) -> impl Iterator<Item = &Window> {
        std::iter::once(&self.ribbon).chain(self.grids.iter()).flat_map(|r| r.windows())
    }

    /// Display `i`'s shell at hand, the one at hand put away.
    fn switch_to(&mut self, i: usize) {
        let Some(current) = self.current_index() else { return };
        if current == i || i >= self.screens.list.len() {
            return;
        }
        let Some(mut desk) = self.screens.list[i].desk.take() else { return };
        self.swap_desk(&mut desk);
        self.screens.list[current].desk = Some(desk);
    }

    /// Runs `f` with display `i`'s shell at hand, then puts the one that was back.
    pub fn with_screen<T>(&mut self, i: usize, f: impl FnOnce(&mut Self) -> T) -> T {
        let back = self.current_index().map(|c| self.screens.list[c].output.clone());
        self.switch_to(i);
        let out = f(self);
        if let Some(b) = back.and_then(|back| self.screens.list.iter().position(|s| s.output == back)) {
            self.switch_to(b);
        }
        out
    }

    /// Trades the shell at hand for `desk`'s; the grid shown goes with it.
    fn swap_desk(&mut self, desk: &mut Desk) {
        let animating = self.desk_animating();
        std::mem::swap(&mut self.ribbon, &mut self.grids[self.grid]);
        std::mem::swap(&mut self.grid, &mut desk.grid);
        std::mem::swap(&mut self.ribbon, &mut self.grids[self.grid]);
        std::mem::swap(&mut self.shell.view, &mut desk.view);
        std::mem::swap(&mut self.shell.whole, &mut desk.whole);
        std::mem::swap(&mut self.shell.dock, &mut desk.dock_shown);
        std::mem::swap(&mut self.shell.panel, &mut desk.panel);
        std::mem::swap(&mut self.home.baked, &mut desk.home);
        std::mem::swap(&mut self.camera, &mut desk.camera);
        std::mem::swap(&mut self.overview, &mut desk.overview);
        std::mem::swap(&mut self.motion, &mut desk.motion);
        std::mem::swap(&mut self.settled, &mut desk.settled);
        std::mem::swap(&mut self.cells, &mut desk.cells);
        std::mem::swap(&mut self.grid_cells, &mut desk.grid_cells);
        std::mem::swap(&mut self.highlight, &mut desk.highlight);
        std::mem::swap(&mut self.highlight.told, &mut desk.highlight.told);
        std::mem::swap(&mut self.highlight.tell, &mut desk.highlight.tell);
        std::mem::swap(&mut self.tiles, &mut desk.tiles);
        std::mem::swap(&mut self.dock, &mut desk.dock);
        std::mem::swap(&mut self.strip, &mut desk.strip);
        std::mem::swap(&mut self.empty, &mut desk.empty);
        std::mem::swap(&mut self.wallpaper, &mut desk.wallpaper);
        desk.animating = animating;
    }

    /// Whether any display's shell still moves.
    pub fn desks_animating(&self) -> bool {
        self.desk_animating() || self.screens.list.iter().any(|s| s.desk.as_ref().is_some_and(|d| d.animating))
    }

    /// Moves every display's shell along to `now`; whether any display's ribbon was moving.
    pub fn desks_tick(&mut self, now: std::time::Instant) -> bool {
        let mut moving = false;
        for i in 0..self.screens.list.len().max(1) {
            moving |= self.with_screen(i, |s| s.desk_tick(now));
        }
        moving
    }

    /// `f` with each display's shell at hand in turn.
    pub fn on_each_display(&mut self, mut f: impl FnMut(&mut Self)) {
        for i in 0..self.screens.list.len().max(1) {
            self.with_screen(i, &mut f);
        }
    }

    /// Display `i`'s panel.
    pub fn panel_of_screen(&self, i: usize) -> &crate::shell::Panel {
        self.screens.list[i].desk.as_ref().map_or(&self.shell.panel, |d| &d.panel)
    }

    /// Every display's panel, the one at hand's first.
    pub fn panels(&self) -> impl Iterator<Item = &crate::shell::Panel> {
        std::iter::once(&self.shell.panel).chain(self.screens.list.iter().filter_map(|s| s.desk.as_ref().map(|d| &d.panel)))
    }

    pub fn panels_mut(&mut self) -> impl Iterator<Item = &mut crate::shell::Panel> {
        std::iter::once(&mut self.shell.panel).chain(self.screens.list.iter_mut().filter_map(|s| s.desk.as_mut().map(|d| &mut d.panel)))
    }

    /// Display `i`'s grids, by number.
    pub fn grids_of_screen(&self, i: usize) -> Vec<usize> {
        (0..self.grids.len()).filter(|&g| self.owner_of_grid(g) == Some(i)).collect()
    }

    /// The display a grid belongs to.
    pub fn owner_of_grid(&self, grid: usize) -> Option<usize> {
        let display = self.screens.owned.get(grid)?.display.as_ref()?;
        self.screens.list.iter().position(|s| &s.output == display)
    }

    pub fn grid_exists(&self, grid: usize) -> bool {
        self.screens.owned.get(grid).is_some_and(|o| o.home.is_some())
    }

    pub fn grid_count(&self) -> usize {
        (0..self.grids.len()).filter(|&g| self.grid_exists(g)).count()
    }

    pub fn blank_ribbon(&self, grid: usize) -> Ribbon<Window> {
        let mut ribbon = Ribbon::default();
        ribbon.set_mode(self.grid_mode(grid));
        if ribbon.kept() {
            ribbon.focus_workspace_at(self.default_workspace_in(ribbon.mode()));
        }
        ribbon
    }

    /// A number no grid has and no display stands on, the lowest first.
    fn grid_unused(&mut self) -> usize {
        match (0..self.grids.len()).find(|&g| !self.grid_exists(g) && self.screen_of_grid(g).is_none()) {
            Some(g) => g,
            None => {
                self.grids.push(self.blank_ribbon(self.grids.len()));
                self.grids.len() - 1
            }
        }
    }

    /// Grid `grid`, which none has, on display `i`.
    fn make_grid(&mut self, grid: usize, i: usize) {
        while self.grids.len() <= grid {
            self.grids.push(Ribbon::default());
        }
        if self.screens.owned.len() < self.grids.len() {
            self.screens.owned.resize(self.grids.len(), Owned::default());
        }
        *self.grid_mut(grid) = self.blank_ribbon(grid);
        let output = self.screens.list[i].output.clone();
        self.screens.owned[grid] = Owned { home: Some(screen_key(&output)), display: Some(output) };
        tracing::debug!(grid, display = i, "grid made");
    }

    /// Grids with no window that no display shows go, as Hyprland's empty workspaces do; those
    /// the session still brings windows back to wait for them.
    pub fn grids_prune(&mut self) {
        for grid in 0..self.grids.len() {
            let unused = self.grid_exists(grid)
                && self.grid_ref(grid).windows().next().is_none()
                && self.screen_of_grid(grid).is_none()
                && !self.session_awaits(grid);
            if unused {
                tracing::debug!(grid, "grid dropped");
                self.screens.owned[grid] = Owned::default();
                *self.grid_mut(grid) = self.blank_ribbon(grid);
            }
        }
    }

    /// Every grid on the display it belongs to and every display showing one of its own. A grid
    /// goes back to its home display when that is plugged in; one whose display went goes to
    /// the keyboard's (or the main) display. A display left without the grid it showed shows
    /// the one it showed last, else its first, else a new one; `want` are displays told which
    /// of theirs to show.
    pub fn grids_settle(&mut self, want: &[(usize, usize)]) {
        let fallback = self.keyboard_index().or((!self.screens.list.is_empty()).then_some(0));
        for g in 0..self.screens.owned.len() {
            let Some(home) = self.screens.owned[g].home.clone() else { continue };
            let current = self.owner_of_grid(g);
            let at_home = |i: &usize| screen_key(&self.screens.list[*i].output) == home;
            let owner = current.filter(at_home).or_else(|| (0..self.screens.list.len()).find(at_home)).or(current).or(fallback);
            self.screens.owned[g].display = owner.map(|i| self.screens.list[i].output.clone());
        }
        let mut shows = Vec::new();
        for i in 0..self.screens.list.len() {
            let shown = self.grid_of_screen(i);
            let wanted = want.iter().find(|(d, g)| *d == i && self.owner_of_grid(*g) == Some(i)).map(|(_, g)| *g);
            let change = match wanted {
                Some(g) => (g != shown).then_some(Some(g)),
                None if self.grid_exists(shown) && self.owner_of_grid(shown) == Some(i) => None,
                None => {
                    let key = screen_key(&self.screens.list[i].output);
                    let last = self.screens.remembered.iter().find(|(k, _)| *k == key).map(|(_, g)| *g);
                    let own = self.grids_of_screen(i);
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
            self.with_screen(i, |s| s.take_grid(park));
        }
        for (i, grid) in shows {
            let grid = grid.unwrap_or_else(|| {
                let parked = (0..self.grids.len()).find(|&g| !self.grid_exists(g) && self.screen_of_grid(g).is_none_or(|s| s == i));
                let g = parked.unwrap_or_else(|| self.grid_unused());
                self.make_grid(g, i);
                g
            });
            self.with_screen(i, |s| s.take_grid(grid));
        }
        self.grids_prune();
        self.relayout();
    }

    /// A display that came: the built-in panel goes first, the rest to the right in the order
    /// they came. It takes back its grids and shows the one it showed; a display new to the
    /// grids shows a new one, the lowest number free (the first display grid 1).
    pub fn add_screen(&mut self, output: Output, builtin: bool, global: Option<GlobalId>) {
        let slot = (0..).find(|n| !self.screens.list.iter().any(|s| s.slot == *n)).unwrap();
        self.space.map_output(&output, (slot * VIEW_STRIDE, 0));
        let desk = match self.screens.list.is_empty() {
            true => {
                self.screens.keyboard = Some(output.clone());
                None
            }
            false => Some(Box::new(Desk::new(self.grid_unused()))),
        };
        tracing::info!(name = output.name(), builtin, slot, "display added");
        let screen = Screen { output, builtin, slot, global, place: None, desk };
        let i = if builtin {
            self.screens.list.insert(0, screen);
            0
        } else {
            self.screens.list.push(screen);
            self.screens.list.len() - 1
        };
        self.grids_settle(&[]);
        self.with_screen(i, |s| s.shell_changed());
        self.relayout();
    }

    /// A display that went. Its grids go, as they are, to the display with the keyboard (or the
    /// main one) and come back when it does. Turned off (or made a mirror) with the keyboard on
    /// it, the grid it showed stays in sight on the display taking it, and the keyboard goes
    /// along. A pointer that was on it comes back to the nearest
    /// place that is still shown, and the keyboard to the panel.
    pub fn remove_screen(&mut self, output: &Output, turned_off: bool) {
        let Some(i) = self.screens.list.iter().position(|s| &s.output == output) else { return };
        let focused = turned_off && self.keyboard_index() == Some(i);
        if self.current_index() == Some(i) && self.screens.list.len() > 1 {
            let to = if i == 0 { 1 } else { 0 };
            self.switch_to(to);
            self.screens.keyboard = Some(self.screens.list[to].output.clone());
        }
        let pointer = self.pointer_global();
        let grid = self.grid_of_screen(i);
        let screen = self.screens.list.remove(i);
        let key = screen_key(output);
        self.screens.remembered.retain(|(k, _)| *k != key);
        self.screens.remembered.push((key, grid));
        self.space.unmap_output(output);
        tracing::info!(name = output.name(), grid, "display removed");
        self.grids_settle(&[]);
        if focused && let Some(to) = self.owner_of_grid(grid) {
            let key = screen_key(&self.screens.list[to].output);
            let shown = self.grid_of_screen(to);
            self.screens.remembered.retain(|(k, _)| *k != key);
            self.screens.remembered.push((key, shown));
            self.grids_settle(&[(to, grid)]);
            self.focus_display(to);
        }
        if let Some(pointer) = pointer {
            self.pointer_warp(pointer);
        }
        // Clients binding it just now must not find it gone: hidden first, removed later.
        if let Some(global) = screen.global {
            self.display_handle.disable_global::<Subline>(global.clone());
            let _ = self.loop_handle.insert_source(Timer::from_duration(Duration::from_secs(10)), move |_, _, state| {
                state.display_handle.remove_global::<Subline>(global.clone());
                TimeoutAction::Drop
            });
        }
    }

    /// A display that shows `source`'s picture from now on.
    pub fn add_mirror(&mut self, output: Output, source: Output) {
        tracing::info!(name = output.name(), source = source.name(), "display mirrors");
        let scale = output.current_scale().fractional_scale();
        self.screens.mirrors.retain(|m| m.output != output);
        self.screens.mirrors.push(Mirror { output, source, scale });
        self.mirrors_follow();
        self.request_redraw();
    }

    /// A display that stops mirroring, its own scale back.
    pub fn remove_mirror(&mut self, output: &Output) -> Option<Mirror> {
        let i = self.screens.mirrors.iter().position(|m| &m.output == output)?;
        let mirror = self.screens.mirrors.remove(i);
        mirror.output.change_current_state(None, None, Some(smithay::output::Scale::Fractional(mirror.scale)), None);
        tracing::info!(name = output.name(), "display stops mirroring");
        Some(mirror)
    }

    /// A display gone or turned off, whether it had a place or mirrored.
    pub fn remove_output(&mut self, output: &Output, turned_off: bool) {
        if self.remove_mirror(output).is_none() {
            self.remove_screen(output, turned_off);
        }
    }

    /// Each mirror shows its source at the source's scale; one whose source went shows the main
    /// display.
    pub fn mirrors_follow(&mut self) {
        let main = self.primary_output().cloned();
        for m in &mut self.screens.mirrors {
            if !self.screens.list.iter().any(|s| s.output == m.source)
                && let Some(main) = &main
            {
                m.source = main.clone();
            }
            let scale = m.source.current_scale().fractional_scale();
            if (m.output.current_scale().fractional_scale() - scale).abs() > 1e-9 {
                m.output.change_current_state(None, None, Some(smithay::output::Scale::Fractional(scale)), None);
            }
        }
    }

    /// The keyboard goes to display `i`, to the focused window of its grid.
    pub fn focus_display(&mut self, i: usize) {
        if i >= self.screens.list.len() || self.current_index() == Some(i) {
            return;
        }
        tracing::debug!(display = self.screens.list[i].output.name(), "focus display");
        self.switch_to(i);
        self.screens.keyboard = Some(self.screens.list[i].output.clone());
        self.osk_aim();
        self.relayout();
    }

    pub fn focus_output(&mut self, output: &Output) {
        if let Some(i) = self.screens.list.iter().position(|s| &s.output == output) {
            self.focus_display(i);
        }
    }

    /// Grid `grid` shown on the display it belongs to, with the keyboard there; one there is
    /// not yet is made on the display at hand. Called from the overview, it shows in the
    /// overview there.
    pub fn show_grid(&mut self, grid: usize) {
        let Some(current) = self.current_index() else { return };
        if !self.grid_exists(grid) {
            if grid >= MAX_GRIDS || self.screen_of_grid(grid).is_some() {
                return;
            }
            self.make_grid(grid, current);
        }
        let Some(owner) = self.owner_of_grid(grid) else { return };
        let overview = (self.shell.view == View::Overview).then_some(self.shell.whole);
        self.focus_display(owner);
        if grid != self.grid {
            tracing::debug!(grid, "show grid");
            self.take_grid(grid);
        }
        match overview {
            Some(true) if self.whole_zoom().is_some() => self.set_whole(),
            Some(_) if self.shell.view != View::Overview => self.set_view(View::Overview),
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
        (0..MAX_GRIDS).find(|&g| !self.grid_exists(g) && self.screen_of_grid(g).is_none())
    }

    /// Grid `grid` belongs to display `i` from now on and shows there; the display it leaves
    /// shows another of its own. Its home is `i` now: it no longer goes back to where it was.
    pub fn give_grid(&mut self, grid: usize, i: usize) {
        if !self.grid_exists(grid) || i >= self.screens.list.len() || self.owner_of_grid(grid) == Some(i) {
            return;
        }
        tracing::debug!(grid, display = i, "grid given");
        let output = self.screens.list[i].output.clone();
        self.screens.owned[grid] = Owned { home: Some(screen_key(&output)), display: Some(output) };
        self.grids_settle(&[(i, grid)]);
    }

    /// The focused window to grid `grid`, into its current cell as a new window there goes.
    /// When a display shows that grid the keyboard goes along; otherwise it stays here.
    pub fn send_to_grid(&mut self, grid: usize) {
        let Some(window) = self.ribbon.active_window().cloned() else { return };
        if grid == self.grid {
            return;
        }
        self.move_window_to_grid(&window, grid);
        if self.grid_of_window(&window) != Some(grid) {
            return;
        }
        if let Some(i) = self.screen_of_grid(grid) {
            self.focus_display(i);
            self.ribbon.focus_window(&window);
            if self.shell.view == View::Home {
                self.shell.view = View::Ribbon;
            }
            self.shell_changed();
        }
        self.relayout();
    }

    /// `window` of the grid at hand into grid `grid`'s current cell, the grid made on this
    /// display if there is none; the keyboard stays.
    pub fn move_window_to_grid(&mut self, window: &Window, grid: usize) {
        let Some(current) = self.current_index() else { return };
        if grid == self.grid {
            return;
        }
        let width = self.ribbon.workspaces().iter().flat_map(|ws| ws.columns()).find(|c| &c.window == window).map(|c| c.width);
        let Some(width) = width else { return };
        if !self.grid_exists(grid) {
            if grid >= MAX_GRIDS || self.screen_of_grid(grid).is_some() {
                return;
            }
            self.make_grid(grid, current);
        }
        tracing::debug!(grid, "window to grid");
        self.ribbon.remove_window(window);
        self.grids[grid].add_window(window.clone(), width);
        self.grid_shown_changed(grid);
        self.shell_changed();
        self.relayout();
    }

    /// Grid `grid` got a window: the display showing it, if any, leaves the home of an empty
    /// cell it showed.
    pub fn grid_shown_changed(&mut self, grid: usize) {
        let Some(i) = self.screen_of_grid(grid) else { return };
        self.with_screen(i, |s| {
            if s.shell.view == View::Home && !s.ribbon.active_is_empty() {
                s.shell.view = View::Ribbon;
            }
            s.shell_changed();
        });
    }

    /// The display at hand shows `grid` from now on, as it is.
    fn take_grid(&mut self, grid: usize) {
        std::mem::swap(&mut self.ribbon, &mut self.grids[self.grid]);
        self.grid = grid;
        std::mem::swap(&mut self.ribbon, &mut self.grids[self.grid]);
        self.settled = None;
        self.motion = (Motion::Still, Motion::Still);
        self.whole_pan_reset();
        if self.shell.view == View::Home && !self.ribbon.active_is_empty() {
            self.shell.view = View::Ribbon;
        }
        self.shell_changed();
    }

    /// The focused window to the grid of the display `dx`, `dy` from this one.
    pub fn send_to_display(&mut self, dx: i32, dy: i32) {
        if let Some(i) = self.screen_towards(dx, dy) {
            self.send_to_grid(self.grid_of_screen(i));
        }
    }

    /// Goes to `window` wherever it is: its grid on its display.
    pub fn go_to_window(&mut self, window: &Window) {
        let Some(grid) = self.grid_of_window(window) else { return };
        self.show_grid(grid);
        self.ribbon.focus_window(window);
        self.set_view(View::Ribbon);
        self.relayout();
    }

    /// The display at hand's place in the arrangement.
    fn arranged(&self, i: usize) -> Option<Rectangle<i32, Logical>> {
        let s = self.screens.list.get(i)?;
        Some(Rectangle::new(s.output.current_location(), self.space.output_geometry(&s.output)?.size))
    }

    /// The display `dx`, `dy` from the one at hand: of those whose middle lies that way, the
    /// nearest, straight ahead before aside.
    pub fn screen_towards(&self, dx: i32, dy: i32) -> Option<usize> {
        let current = self.current_index()?;
        let middle = |r: Rectangle<i32, Logical>| (r.loc.x as f64 + r.size.w as f64 / 2.0, r.loc.y as f64 + r.size.h as f64 / 2.0);
        let (x0, y0) = middle(self.arranged(current)?);
        (0..self.screens.list.len())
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

    /// Laid out around the view at hand, not another display's.
    pub fn laid_out_here(&self, window: &Window) -> bool {
        let (Some(view), Some(at)) = (self.view(), self.space.element_location(window)) else { return false };
        (at.x - view.loc.x).abs() < VIEW_STRIDE / 2
    }

    /// Places each display where it wants to be, or right of the others, then settles them side
    /// by side without overlap (the main one holding still), and tells clients where each lies.
    pub fn arrange_screens(&mut self) {
        use subline_config::displays::arrange::{Rect, settle};
        let mut wanted = Vec::new();
        let mut shown = Vec::new();
        for screen in &self.screens.list {
            let Some(size) = self.space.output_geometry(&screen.output).map(|g| g.size) else { continue };
            let right = wanted.iter().map(|r: &Rect| r.x + r.w).max().unwrap_or(0);
            let at = screen.place.unwrap_or(Point::from((right, 0)));
            wanted.push(Rect::new(at.x, at.y, size.w, size.h));
            shown.push(screen.output.clone());
        }
        for (output, r) in shown.iter().zip(settle(&wanted)) {
            let at = Point::from((r.x, r.y));
            if output.current_location() != at {
                output.change_current_state(None, None, None, Some(at));
            }
        }
    }

    /// Each display's place in the arrangement and its view in the space.
    fn screen_rects(&self) -> Vec<(Rectangle<i32, Logical>, Rectangle<i32, Logical>)> {
        self.screens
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
        self.screen_rects().into_iter().find(|(_, view)| view.to_f64().contains(pos)).map(|(at, view)| pos - view.loc.to_f64() + at.loc.to_f64())
    }

    /// The point of the space shown at a point of the arrangement, or at the nearest shown one.
    pub fn scene_of(&self, global: Point<f64, Logical>) -> Option<Point<f64, Logical>> {
        let rects = self.screen_rects();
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
        self.screens
            .list
            .iter()
            .find(|s| self.space.output_geometry(&s.output).is_some_and(|g| g.to_f64().contains(pos)))
            .map(|s| s.output.clone())
    }

    /// The elements of whatever display `output` is: its own shell over its grid, or for a
    /// mirror its source's.
    pub fn output_elements<R>(&mut self, renderer: &mut R, output: &Output, scale: f64) -> Vec<OutputElement<R>>
    where
        R: crate::home::Bake,
        R::TextureId: Clone + Send + 'static,
    {
        if let Some(source) = self.screens.mirror(output).map(|m| m.source.clone()) {
            return self.mirror_elements(renderer, output, &source);
        }
        let Some(i) = self.screens.list.iter().position(|s| &s.output == output) else { return Vec::new() };
        let Some(view) = self.space.output_geometry(output) else { return Vec::new() };
        // Drawn where its view lies in the space, moved to the display's own origin.
        let origin = Point::<i32, Logical>::default() - view.loc;
        let offset = origin.to_physical_precise_round(scale);
        self.with_screen(i, |s| s.render_elements(renderer, scale))
            .into_iter()
            .map(|e| RelocateRenderElement::from_element(RescaleRenderElement::from_element(e, Point::default(), 1.0), offset, Relocate::Relative))
            .collect()
    }

    /// `source`'s frame, as it draws it, scaled to fit `output` whole and centred.
    fn mirror_elements<R>(&mut self, renderer: &mut R, output: &Output, source: &Output) -> Vec<OutputElement<R>>
    where
        R: crate::home::Bake,
        R::TextureId: Clone + Send + 'static,
    {
        let Some(i) = self.screens.list.iter().position(|s| &s.output == source) else { return Vec::new() };
        let (Some(view), Some(from), Some(to)) = (self.space.output_geometry(source), source.current_mode(), output.current_mode()) else { return Vec::new() };
        let scale = source.current_scale().fractional_scale();
        let from = source.current_transform().transform_size(from.size);
        let to = output.current_transform().transform_size(to.size);
        let (k, (dx, dy)) = subline_config::displays::arrange::letterbox((from.w as f64, from.h as f64), (to.w as f64, to.h as f64));
        let origin = view.loc.to_physical_precise_round(scale);
        let offset = Point::<i32, Physical>::from((dx.round() as i32, dy.round() as i32)) - origin;
        self.screens.mirroring = true;
        let elements = self.with_screen(i, |s| s.render_elements(renderer, scale));
        self.screens.mirroring = false;
        elements
            .into_iter()
            .map(|e| RelocateRenderElement::from_element(RescaleRenderElement::from_element(e, origin, k), offset, Relocate::Relative))
            .collect()
    }

    pub fn displays_state(&self) -> Vec<subline_ipc::DisplayGrid> {
        let current = self.current_index();
        (0..self.screens.list.len())
            .map(|i| {
                let grid = self.grid_of_screen(i);
                subline_ipc::DisplayGrid {
                    output: self.screens.list[i].output.name(),
                    grid,
                    cell: self.grid_ref(grid).active_workspace(),
                    focused: Some(i) == current,
                }
            })
            .collect()
    }

    pub fn grids_state(&self) -> Vec<subline_ipc::GridState> {
        (0..self.grids.len())
            .filter(|&g| self.grid_exists(g))
            .map(|g| {
                let ribbon = self.grid_ref(g);
                subline_ipc::GridState {
                    number: g + 1,
                    display: self.owner_of_grid(g).map(|i| self.screens.list[i].output.name()),
                    shown: self.screen_of_grid(g).is_some(),
                    active_workspace: ribbon.active_workspace(),
                    windows: ribbon.windows().map(crate::state::window_id).collect(),
                    size: ribbon.grid().map(|(rows, columns)| [rows, columns]),
                }
            })
            .collect()
    }

    pub fn outputs_state(&self) -> subline_ipc::Outputs {
        let pointer = self.pointer_global().unwrap_or_default();
        let pointer_output = self.seat.get_pointer().and_then(|p| self.output_at(p.current_location())).map(|o| o.name());
        subline_ipc::Outputs { outputs: self.heads_info(), pointer: [pointer.x, pointer.y], pointer_output }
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

    #[test]
    fn clamps_to_the_nearest_display() {
        let rects = [Rectangle::new((0, 0).into(), (100, 60).into()), Rectangle::new((100, 0).into(), (200, 120).into())];
        let p = |x: f64, y: f64| Point::<f64, Logical>::from((x, y));
        assert_eq!(clamp_to(&rects, p(50.0, 30.0)), Some(p(50.0, 30.0)));
        assert_eq!(clamp_to(&rects, p(50.0, 100.0)), Some(p(50.0, 59.0)), "below the smaller one");
        assert_eq!(clamp_to(&rects, p(150.0, 100.0)), Some(p(150.0, 100.0)), "the taller one goes further down");
        assert_eq!(clamp_to(&rects, p(400.0, -5.0)), Some(p(299.0, 0.0)));
    }
}
