use std::time::{Duration, Instant};

use smithay::{
    backend::renderer::{ImportAll, ImportMem, Renderer},
    desktop::Window,
    reexports::calloop::timer::{TimeoutAction, Timer},
    utils::{Logical, Point, Rectangle, Size},
};
use subline_gesture::{Axis, TouchEvent, VelocityTracker, projected, rubber_band};
use subline_ipc::View;

use crate::{
    motion::{Motion, Slide},
    ipc::ipc_window,
    render::{OVERVIEW_ZOOM, ShellElement},
    state::Subline,
    text::Block,
};

/// A tile thrown up waits this long for its app to close before it comes back: the app may ask
/// to save first, or refuse (6장) [잠정].
const CLOSE_WAIT: Duration = Duration::from_millis(800);
/// How far a tile pulled down gives before it stops following [잠정].
const PULL_DOWN_MM: f64 = 4.0;
/// A tile thrown all the way up is this faint [잠정].
const TOSS_FADE: f64 = 0.5;
/// The row above a tile with its app's icon and window title (7장), and the close button at its
/// right end.
const LABEL_H: i32 = 36;
const LABEL_ICON: i32 = 20;
const LABEL_PAD: i32 = 8;
const TITLE_FONT: f32 = 13.0;
const CLOSE_D: i32 = 24;
const CLOSE_INSET: i32 = (LABEL_H - CLOSE_D) / 2;
/// The least a button takes for a finger, whatever is drawn [잠정].
const TARGET_MM: f64 = 9.0;
const CLOSE_FONT: f32 = 18.0;
/// The workspace list down the left side: a row per workspace, its close button first (7장).
const WS_CLOSE_D: i32 = 32;
const WS_MARGIN: i32 = 8;
const WS_ROW_H: i32 = 44;
const WS_ROW_GAP: i32 = 6;
const WS_PAD: i32 = 6;
const WS_TEXT_GAP: i32 = 10;
const WS_ROW_MIN_W: i32 = 180;
const WS_ROW_MAX_W: i32 = 220;
const WS_FONT: f32 = 16.0;
/// Closing a whole workspace takes a press this long (7장) [잠정].
const LONG_PRESS: Duration = Duration::from_millis(500);
/// How long the hint to hold stays after a short tap [잠정].
const HINT_TIME: Duration = Duration::from_millis(1500);
const WHITE: [u8; 4] = [235, 235, 235, 255];
// Premultiplied.
const BUTTON_BG: [u8; 4] = [24, 24, 26, 220];
const RAISED_BG: [u8; 4] = [66, 67, 72, 240];
const CLOSING: [u8; 4] = [192, 48, 48, 255];
const CURRENT_BG: [u8; 4] = [52, 92, 150, 235];

/// One finger on the overview or home, which belongs to the shell there (7장).
#[derive(Debug, Clone)]
pub struct ShellTouch {
    slot: u32,
    start: Point<f64, Logical>,
    last: Point<f64, Logical>,
    axis: Option<Axis>,
    base: f64,
    velocity: VelocityTracker,
    target: Target,
}

/// What a finger on the overview came down on.
#[derive(Debug, Clone)]
enum Target {
    Empty,
    Tile(Window),
    TileClose(Window),
    /// A workspace's row in the list: a tap goes there.
    Workspace(usize),
    /// The settings row under the list.
    Settings,
    /// A workspace's close button held since `at`, its windows then; `done` once they were asked
    /// to close.
    WorkspaceClose { index: usize, windows: Vec<Window>, at: Instant, done: bool },
}

/// A workspace's row in the list at the left, which stays put while workspaces move.
struct WorkspaceRow {
    index: usize,
    windows: Vec<Window>,
    title: String,
    row: Rectangle<i32, Logical>,
    close: Rectangle<f64, Logical>,
    hit: Rectangle<f64, Logical>,
    current: bool,
}

/// A tile lifted off the ribbon: held by a finger, thrown up, or springing back. `y` is in
/// screen pixels, up negative.
#[derive(Debug)]
struct Toss {
    window: Window,
    y: Slide,
    back_at: Option<Instant>,
}

#[derive(Debug, Default)]
pub struct Overview {
    tossed: Vec<Toss>,
    /// A workspace close button let go too soon keeps its row filled until then, the fill going
    /// back.
    hint: Option<(usize, Instant, Slide)>,
}

impl Subline {
    pub fn shell_touch(&mut self, t_us: u64, event: TouchEvent) {
        match event {
            TouchEvent::Down { slot, x, y } if self.shell_touch.is_none() => {
                let Some(pos) = self.denormalized(x, y) else { return };
                let window = self.recognizer.config.velocity_window_us;
                let target = self.overview_target(pos);
                if let Target::WorkspaceClose { at, .. } = target {
                    let _ = self.loop_handle.insert_source(Timer::from_duration(LONG_PRESS), move |_, _, state| {
                        state.workspace_close_held(at);
                        TimeoutAction::Drop
                    });
                }
                self.shell_touch =
                    Some(ShellTouch { slot, start: pos, last: pos, axis: None, base: 0.0, velocity: VelocityTracker::new(window), target });
            }
            TouchEvent::Motion { slot, x, y } => {
                let Some(pos) = self.denormalized(x, y) else { return };
                let Some(mut touch) = self.shell_touch.take().filter(|t| t.slot == slot) else { return };
                touch.last = pos;
                let d = pos - touch.start;
                let home = self.shell.view == View::Home;
                if touch.axis.is_none() && d.x.hypot(d.y) > self.mm(self.recognizer.config.move_threshold_mm) {
                    let axis = if d.x.abs() >= d.y.abs() { Axis::Horizontal } else { Axis::Vertical };
                    touch.axis = Some(axis);
                    touch.target = match touch.target {
                        Target::Tile(w) | Target::TileClose(w) if axis == Axis::Vertical => Target::Tile(w),
                        _ => Target::Empty,
                    };
                    if home {
                        touch.base = self.home_drag_begin();
                    } else if let Target::Tile(window) = &touch.target {
                        self.toss_hold(window, 0.0);
                    } else {
                        let motion = self.motion_mut(axis);
                        touch.base = motion.value(Instant::now());
                        *motion = Motion::Drag { offset: touch.base };
                    }
                }
                // Home scrolls up and down; sideways it stays put.
                if home {
                    if touch.axis == Some(Axis::Vertical) {
                        touch.velocity.push(t_us, d.y);
                        self.home_drag(touch.base, d.y);
                    }
                } else if let (Some(_), Target::Tile(window)) = (touch.axis, &touch.target) {
                    // Up the tile follows the finger; down it gives a little and comes back.
                    touch.velocity.push(t_us, d.y);
                    let y = if d.y < 0.0 { d.y } else { rubber_band(d.y, self.mm(PULL_DOWN_MM)) };
                    self.toss_hold(window, y);
                    self.request_redraw();
                } else if let Some(axis) = touch.axis {
                    let along = along(axis, d) / self.pan_zoom(axis, Instant::now());
                    touch.velocity.push(t_us, along);
                    if let Motion::Drag { offset } = self.motion_mut(axis) {
                        *offset = touch.base + along;
                    }
                    self.relayout();
                }
                self.shell_touch = Some(touch);
            }
            TouchEvent::Up { slot } => {
                let Some(touch) = self.shell_touch.take().filter(|t| t.slot == slot) else { return };
                match (&touch.axis, &touch.target) {
                    (None, _) => self.shell_tap(touch.last, touch.target),
                    (Some(Axis::Vertical), _) if self.shell.view == View::Home => self.home_drag_end(touch.velocity.velocity()),
                    (Some(_), _) if self.shell.view == View::Home => {}
                    (Some(_), Target::Tile(window)) => self.toss_release(window, touch.velocity.velocity()),
                    (Some(axis), _) => self.shell_pan_end(*axis, &touch),
                }
            }
            TouchEvent::Cancel => {
                if let Some(ShellTouch { target: Target::Tile(window), axis: Some(_), .. }) = self.shell_touch.take() {
                    self.toss_release(&window, 0.0);
                }
            }
            _ => {}
        }
    }

    fn overview_target(&self, pos: Point<f64, Logical>) -> Target {
        if self.shell.view != View::Overview {
            return Target::Empty;
        }
        if self.settings_row().is_some_and(|r| r.to_f64().contains(pos)) {
            return Target::Settings;
        }
        for row in self.workspace_rows() {
            if !row.windows.is_empty() && row.hit.contains(pos) {
                return Target::WorkspaceClose { index: row.index, windows: row.windows, at: Instant::now(), done: false };
            }
            if row.row.to_f64().contains(pos) {
                return Target::Workspace(row.index);
            }
        }
        let tiles = self.overview_tiles();
        if let Some((window, _)) = tiles.iter().find(|(_, r)| self.tile_close(*r).1.contains(pos)) {
            return Target::TileClose(window.clone());
        }
        match tiles.into_iter().find(|(_, r)| r.contains(pos)) {
            Some((window, _)) => Target::Tile(window),
            None => Target::Empty,
        }
    }

    fn shell_tap(&mut self, pos: Point<f64, Logical>, target: Target) {
        match target {
            Target::TileClose(window) => {
                window.toplevel().unwrap().send_close();
                return;
            }
            Target::Tile(window) => {
                self.ribbon.focus_window(&window);
            }
            Target::WorkspaceClose { index, at, done, .. } => {
                if !done {
                    let now = Instant::now();
                    let mut fill = Slide::at(hold_fraction(at, now));
                    fill.go(0.0, 0.0, now, self.recognizer.config.spring_omega);
                    self.overview.hint = Some((index, now + HINT_TIME, fill));
                    self.wake_at(now + HINT_TIME);
                }
                return;
            }
            Target::Settings => {
                self.set_view(View::Ribbon);
                self.relayout();
                self.open_settings();
                return;
            }
            Target::Workspace(index) => {
                if self.ribbon.focus_workspace_at(index) {
                    self.relayout();
                }
                return;
            }
            Target::Empty => {}
        }
        if self.shell.view == View::Home {
            if let Some(app) = self.home_app_at(pos) {
                self.home_launch(app);
                return;
            }
            if self.home_search_tap(pos) {
                return;
            }
        }
        // A tap beside the apps goes back to work.
        self.set_view(View::Ribbon);
        self.relayout();
    }

    /// A pan can carry over several columns or workspaces: the overview is for going far (7장).
    fn shell_pan_end(&mut self, axis: Axis, touch: &ShellTouch) {
        let config = &self.recognizer.config;
        let (decel, omega, fraction) = (config.projection_decel_s, config.spring_omega, config.commit_fraction);
        let along_now = along(axis, touch.last - touch.start) / self.pan_zoom(axis, Instant::now());
        let velocity = touch.velocity.velocity();
        let mut remaining = projected(along_now, velocity, decel);
        let towards = if remaining < 0.0 { 1 } else { -1 };
        loop {
            let step = match axis {
                Axis::Horizontal => match self.ribbon.neighbor_column_width(towards) {
                    Some(width) => width.pixels(self.extent(axis) as i32) as f64,
                    None => break,
                },
                Axis::Vertical if self.ribbon.has_neighbor_workspace(towards) => self.extent(axis),
                Axis::Vertical => break,
            };
            if remaining.abs() < step * fraction {
                break;
            }
            match axis {
                Axis::Horizontal => self.ribbon.focus_column(towards),
                Axis::Vertical => self.ribbon.focus_workspace(towards),
            };
            remaining -= step * -(towards as f64);
        }
        self.motion_mut(axis).release(velocity, Instant::now(), omega);
        self.relayout();
    }

    /// The press that began at `at` on a workspace's close button is still there: its windows
    /// are asked to close (7장).
    fn workspace_close_held(&mut self, at: Instant) {
        let Some(ShellTouch { target: Target::WorkspaceClose { windows, at: since, done, .. }, axis: None, .. }) = &mut self.shell_touch
        else {
            return;
        };
        if *since != at || *done {
            return;
        }
        *done = true;
        for window in windows.iter() {
            window.toplevel().unwrap().send_close();
        }
        self.overview.hint = None;
        self.haptic("tick");
        self.request_redraw();
    }

    fn toss_hold(&mut self, window: &Window, y: f64) {
        let tossed = &mut self.overview.tossed;
        if !tossed.iter().any(|t| &t.window == window) {
            tossed.push(Toss { window: window.clone(), y: Slide::at(0.0), back_at: None });
        }
        if let Some(toss) = tossed.iter_mut().find(|t| &t.window == window) {
            toss.y.hold(y);
            toss.back_at = None;
        }
    }

    /// Up past a third of the tile, or flicked up, asks the app to close (7장); anything else
    /// springs back.
    fn toss_release(&mut self, window: &Window, velocity: f64) {
        let now = Instant::now();
        let omega = self.recognizer.config.spring_omega;
        let flick = velocity < 0.0 && self.mm_per_s(velocity) > self.recognizer.config.edge_flick_mm_s;
        let (Some(view), Some(rect)) = (self.view(), self.tile_rect(window)) else { return };
        let Some(toss) = self.overview.tossed.iter_mut().find(|t| &t.window == window) else { return };
        let y = toss.y.value(now);
        if y < 0.0 && (y < -rect.size.h / 3.0 || flick) {
            // Off the top of the screen, from where the tile is now.
            let gone = view.loc.y as f64 - (rect.loc.y + rect.size.h);
            toss.y.go(gone, velocity.min(0.0), now, omega);
            toss.back_at = Some(now + CLOSE_WAIT);
            self.wake_at(now + CLOSE_WAIT);
            window.toplevel().unwrap().send_close();
            self.haptic("tick");
        } else {
            toss.y.go(0.0, velocity, now, omega);
        }
        self.request_redraw();
    }

    /// The vertical offset and opacity of a tile lifted off the ribbon.
    pub fn toss_offset(&self, window: &Window, now: Instant) -> (f64, f32) {
        let Some(toss) = self.overview.tossed.iter().find(|t| &t.window == window) else { return (0.0, 1.0) };
        let y = toss.y.value(now);
        let h = self.tile_rect(window).map_or(1.0, |r| r.size.h.max(1.0));
        (y, (1.0 - TOSS_FADE * (-y / h).clamp(0.0, 1.0)) as f32)
    }

    pub fn overview_tick(&mut self, now: Instant) {
        let omega = self.recognizer.config.spring_omega;
        let held = match &self.shell_touch {
            Some(ShellTouch { target: Target::Tile(w), axis: Some(_), .. }) => Some(w.clone()),
            _ => None,
        };
        let windows: Vec<Window> = self.ribbon.windows().cloned().collect();
        if self.overview.hint.as_ref().is_some_and(|(_, until, _)| *until <= now) {
            self.overview.hint = None;
        }
        self.overview.tossed.retain_mut(|toss| {
            if !windows.contains(&toss.window) {
                return false;
            }
            if toss.back_at.is_some_and(|at| at <= now) {
                toss.back_at = None;
                toss.y.go(0.0, 0.0, now, omega);
            }
            let settled = toss.y.settled(now, crate::motion::SETTLED_PX);
            held.as_ref() == Some(&toss.window) || toss.back_at.is_some() || !(settled && toss.y.target == 0.0)
        });
    }

    pub fn overview_animating(&self) -> bool {
        self.overview.tossed.iter().any(|t| t.y.motion.is_moving() || t.back_at.is_some())
            || self.workspace_close_progress().is_some_and(|p| p < 1.0)
            || self.overview.hint.as_ref().is_some_and(|(_, _, fill)| fill.motion.is_moving())
    }

    /// How far along the press on a workspace's close button is, 0 to 1, if one is held.
    fn workspace_close_progress(&self) -> Option<f64> {
        match &self.shell_touch {
            Some(ShellTouch { target: Target::WorkspaceClose { done: true, .. }, .. }) => Some(1.0),
            Some(ShellTouch { target: Target::WorkspaceClose { at, .. }, .. }) => Some(hold_fraction(*at, self.frame)),
            _ => None,
        }
    }

    /// The workspace list, centered down the left side. The current row is where a swipe would
    /// land while one is held.
    fn workspace_rows(&self) -> Vec<WorkspaceRow> {
        let Some(view) = self.view() else { return Vec::new() };
        let workspaces = self.ribbon.workspaces();
        let names = &self.settings.workspace_names;
        let titles: Vec<String> = (0..workspaces.len()).map(|i| names.get(i).filter(|n| !n.is_empty()).cloned().unwrap_or_else(|| format!("워크스페이스 {}", i + 1))).collect();
        let text_w = titles.iter().map(|t| text_width(t)).max().unwrap_or(0);
        let width = (WS_PAD + WS_CLOSE_D + WS_TEXT_GAP + text_w + 2 * WS_PAD).clamp(WS_ROW_MIN_W, WS_ROW_MAX_W);
        let n = workspaces.len() as i32;
        let height = n * WS_ROW_H + (n - 1).max(0) * WS_ROW_GAP;
        let top = view.loc.y + crate::strip::STRIP_H + (view.size.h - crate::strip::STRIP_H - height) / 2;
        let landing = self.drag.as_ref().filter(|d| d.axis == Axis::Vertical).map_or(0, |d| d.landing);
        let current = self.ribbon.active_workspace().saturating_add_signed(landing).min(workspaces.len().saturating_sub(1));
        workspaces
            .iter()
            .zip(titles)
            .enumerate()
            .map(|(i, (ws, title))| {
                let y = top + i as i32 * (WS_ROW_H + WS_ROW_GAP);
                let row = Rectangle::new((view.loc.x + WS_MARGIN, y).into(), (width, WS_ROW_H).into());
                let close = Rectangle::new((row.loc.x + WS_PAD, y + (WS_ROW_H - WS_CLOSE_D) / 2).into(), (WS_CLOSE_D, WS_CLOSE_D).into()).to_f64();
                let mut hit = around(close, self.mm(TARGET_MM));
                hit.loc.x = hit.loc.x.max(view.loc.x as f64);
                let windows = ws.columns().iter().map(|c| c.window.clone()).collect();
                WorkspaceRow { index: i, windows, title, row, close, hit, current: i == current }
            })
            .collect()
    }

    /// A row for the settings app under the workspace list (12장), in the overview only.
    fn settings_row(&self) -> Option<Rectangle<i32, Logical>> {
        if self.shell.view != View::Overview {
            return None;
        }
        let last = self.workspace_rows().pop()?.row;
        Some(Rectangle::new((last.loc.x, last.loc.y + WS_ROW_H + 3 * WS_ROW_GAP).into(), last.size))
    }

    /// Each window on screen as the camera shows it (content only, no shadows), front to back.
    fn overview_tiles(&self) -> Vec<(Window, Rectangle<f64, Logical>)> {
        let now = Instant::now();
        self.space
            .elements()
            .rev()
            .filter_map(|w| {
                let mut rect = self.tile_rect(w)?;
                rect.loc.y += self.toss_offset(w, now).0;
                Some((w.clone(), rect))
            })
            .collect()
    }

    /// Where the camera shows `window`'s content, on the ribbon (not lifted off it).
    fn tile_rect(&self, window: &Window) -> Option<Rectangle<f64, Logical>> {
        let view = self.view()?;
        let geometry = self.space.element_geometry(window)?.to_f64();
        let center = view.loc.to_f64() + view.size.to_f64().to_point().downscale(2.0);
        let now = Instant::now();
        let zoom = self.camera.zoom(now);
        let spread = (geometry.loc.y + geometry.size.h / 2.0 - center.y) * (self.row_zoom(now) - zoom);
        Some(Rectangle::new(center + (geometry.loc - center).upscale(zoom) + Point::from((0.0, spread)), geometry.size.upscale(zoom)))
    }

    /// How far apart the camera shows workspaces, per pixel between them on the ribbon. Zoomed
    /// out they move a finger's target further apart than the ribbon's own gap, for the label
    /// rows above the tiles (7장); in step with the zoom, so the way into the overview stays
    /// one motion.
    pub fn row_zoom(&self, now: Instant) -> f64 {
        let zoom = self.camera.zoom(now);
        let spread = ((1.0 - zoom) / (1.0 - OVERVIEW_ZOOM)).max(0.0);
        zoom + spread * self.mm(TARGET_MM) / self.extent(Axis::Vertical)
    }

    /// How far the camera shows the ribbon move per pixel along `axis`.
    fn pan_zoom(&self, axis: Axis, now: Instant) -> f64 {
        match axis {
            Axis::Horizontal => self.camera.zoom(now),
            Axis::Vertical => self.row_zoom(now),
        }
    }

    /// A tile's close button: the circle drawn at the right end of its label row, and what a
    /// finger may touch for it, kept off the window.
    fn tile_close(&self, tile: Rectangle<f64, Logical>) -> (Rectangle<f64, Logical>, Rectangle<f64, Logical>) {
        let d = CLOSE_D as f64;
        let circle = Rectangle::new(
            (tile.loc.x + tile.size.w - CLOSE_INSET as f64 - d, tile.loc.y - LABEL_H as f64 + CLOSE_INSET as f64).into(),
            (d, d).into(),
        );
        let mut hit = around(circle, self.mm(TARGET_MM));
        hit.loc.y = hit.loc.y.min(tile.loc.y - hit.size.h);
        (circle, hit)
    }

    /// How much of the overview's own marks show: they come in as the camera pulls back.
    fn overview_alpha(&self) -> f32 {
        let now = self.frame;
        let zoom = self.camera.zoom(now);
        (((1.0 - zoom) / (1.0 - OVERVIEW_ZOOM)).clamp(0.0, 1.0) * self.camera.presence(now)) as f32
    }

    /// How much of the workspaces' numbers show while they move on the ribbon (a swipe, the
    /// strip, a key): they come in over the first 10 mm and go over the last as it settles.
    fn workspace_move_alpha(&self) -> f32 {
        let now = self.frame;
        ((self.motion.1.value(now).abs() / self.mm(10.0)).min(1.0) * self.camera.presence(now)) as f32
    }

    /// The overview's marks over the tiles, front to back.
    pub fn overview_elements<R>(&mut self, renderer: &mut R, scale: f64) -> Vec<ShellElement<R>>
    where
        R: Renderer + ImportAll + ImportMem,
        R::TextureId: Clone + Send + 'static,
    {
        let alpha = self.overview_alpha();
        let shown = alpha.max(self.workspace_move_alpha());
        let Some(view) = self.view() else { return Vec::new() };
        if shown < 0.01 {
            return Vec::new();
        }
        let screen = view.to_f64();
        let mut elements = Vec::new();
        let progress = self.workspace_close_progress();
        let held_index = match &self.shell_touch {
            Some(ShellTouch { target: Target::WorkspaceClose { index, .. }, .. }) => Some(*index),
            _ => None,
        };
        let hint = self.overview.hint.as_ref().map(|(i, _, fill)| (*i, fill.value(self.frame)));
        for row in self.workspace_rows() {
            let held = progress.filter(|_| held_index == Some(row.index));
            let hinted = hint.filter(|(i, _)| *i == row.index).map(|(_, fill)| fill);
            let room = row.row.size.w - (WS_PAD + WS_CLOSE_D + WS_TEXT_GAP) - WS_PAD;
            let title = self.paint.fit(&row.title, WS_FONT, room);
            let block = Block { width: 0, lines: 1, bold: row.current };
            let label = self.paint.block(&title, WS_FONT, WHITE, scale, block);
            let text_at = Point::from((row.row.loc.x + WS_PAD + WS_CLOSE_D + WS_TEXT_GAP, row.row.loc.y + (WS_ROW_H - label.size.h) / 2));
            elements.extend(label.element(renderer, text_at, scale, shown).map(ShellElement::Memory));
            if !row.windows.is_empty() {
                let circle = row.close.to_i32_round();
                let cross = self.paint.label("×", CLOSE_FONT + 4.0, WHITE, scale);
                let loc = circle.loc + Point::from(((circle.size.w - cross.size.w) / 2, (circle.size.h - cross.size.h) / 2));
                elements.extend(cross.element(renderer, loc, scale, shown).map(ShellElement::Memory));
                let disc = self.paint.rounded(circle.size, WS_CLOSE_D / 2, RAISED_BG, scale);
                elements.extend(disc.element(renderer, circle.loc, scale, shown).map(ShellElement::Memory));
            }
            // The row fills from the left as the press holds: wide enough to read past the finger
            // on its button.
            if let Some(p) = held.or(hinted) {
                elements.extend(crate::render::progress_fill(&mut self.paint, renderer, row.row, WS_ROW_H / 2, CLOSING, p, scale, shown));
            }
            let bg = self.paint.rounded(row.row.size, WS_ROW_H / 2, if row.current { CURRENT_BG } else { BUTTON_BG }, scale);
            elements.extend(bg.element(renderer, row.row.loc, scale, shown).map(ShellElement::Memory));
        }
        if alpha < 0.01 {
            return elements;
        }
        if let Some(row) = self.settings_row() {
            let label = self.paint.label("설정", WS_FONT, WHITE, scale);
            let text_at = Point::from((row.loc.x + WS_PAD + WS_CLOSE_D + WS_TEXT_GAP, row.loc.y + (WS_ROW_H - label.size.h) / 2));
            elements.extend(label.element(renderer, text_at, scale, alpha).map(ShellElement::Memory));
            let icon = Rectangle::new((row.loc.x + WS_PAD + (WS_CLOSE_D - 20) / 2, row.loc.y + (WS_ROW_H - 20) / 2).into(), (20, 20).into());
            if let Some(i) = self.icons.named("preferences-system-symbolic", (20.0 * scale).round() as u32).ready() {
                elements.extend(i.element(renderer, icon, scale, alpha).map(ShellElement::Memory));
            }
            let bg = self.paint.rounded(row.size, WS_ROW_H / 2, BUTTON_BG, scale);
            elements.extend(bg.element(renderer, row.loc, scale, alpha).map(ShellElement::Memory));
        }
        let zoom = self.camera.zoom(self.frame);
        for (window, tile) in self.overview_tiles() {
            if !tile.overlaps(screen) {
                continue;
            }
            let fade = alpha * self.toss_offset(&window, self.frame).1;
            let row = Rectangle::new(tile.loc - Point::from((0.0, LABEL_H as f64)), (tile.size.w, LABEL_H as f64).into()).to_i32_round::<i32>();
            let circle = self.tile_close(tile).0.to_i32_round();
            let cross = self.paint.label("×", CLOSE_FONT, WHITE, scale);
            let loc = circle.loc + Point::from(((circle.size.w - cross.size.w) / 2, (circle.size.h - cross.size.h) / 2));
            elements.extend(cross.element(renderer, loc, scale, fade).map(ShellElement::Memory));
            let disc = self.paint.rounded(circle.size, CLOSE_D / 2, RAISED_BG, scale);
            elements.extend(disc.element(renderer, circle.loc, scale, fade).map(ShellElement::Memory));

            // Fitted to the tile as the overview shows it, so the cut holds still while the
            // camera moves.
            let info = ipc_window(&window);
            let title_x = LABEL_PAD + LABEL_ICON + LABEL_PAD / 2;
            let room = (tile.size.w * OVERVIEW_ZOOM / zoom) as i32 - title_x - (LABEL_H - CLOSE_INSET);
            let text = info.title.or(info.app_id.clone()).unwrap_or_default();
            if room > TITLE_FONT as i32 && !text.is_empty() {
                let title = self.paint.fit(&text, TITLE_FONT, room);
                let label = self.paint.label(&title, TITLE_FONT, WHITE, scale);
                let loc = row.loc + Point::from((title_x, (LABEL_H - label.size.h) / 2));
                elements.extend(label.element(renderer, loc, scale, fade).map(ShellElement::Memory));
            }
            let icon = Rectangle::new(row.loc + Point::from((LABEL_PAD, (LABEL_H - LABEL_ICON) / 2)), (LABEL_ICON, LABEL_ICON).into());
            let px = (LABEL_ICON as f64 * scale).round() as u32;
            match info.app_id.as_deref().and_then(|id| self.icons.get(id, px).ready()) {
                Some(i) => elements.extend(i.element(renderer, icon, scale, fade).map(ShellElement::Memory)),
                None => {
                    let color = crate::dock::app_color(info.app_id.as_deref()).map(|c| (c * 255.0) as u8);
                    let tile = self.paint.rounded(icon.size, LABEL_ICON / 4, color, scale);
                    elements.extend(tile.element(renderer, icon.loc, scale, fade).map(ShellElement::Memory));
                }
            }
        }
        elements
    }
}

/// How far along a press that began at `at` is toward closing a workspace, 0 to 1.
fn hold_fraction(at: Instant, now: Instant) -> f64 {
    (now.saturating_duration_since(at).as_secs_f64() / LONG_PRESS.as_secs_f64()).min(1.0)
}

/// `rect` grown evenly to at least `side` square.
fn around(rect: Rectangle<f64, Logical>, side: f64) -> Rectangle<f64, Logical> {
    let size: Size<f64, Logical> = (rect.size.w.max(side), rect.size.h.max(side)).into();
    let center = rect.loc + rect.size.downscale(2.0).to_point();
    Rectangle::new(center - size.downscale(2.0).to_point(), size)
}

fn along(axis: Axis, d: Point<f64, Logical>) -> f64 {
    match axis {
        Axis::Horizontal => d.x,
        Axis::Vertical => d.y,
    }
}

/// The list's width only needs an estimate that holds still: wide for Hangul, narrower for
/// Latin, at the list's font.
fn text_width(text: &str) -> i32 {
    (text.chars().map(|c| if c.is_ascii() { 0.6 } else { 1.0 }).sum::<f64>() * WS_FONT as f64).ceil() as i32
}
