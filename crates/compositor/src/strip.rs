use std::{
    fs,
    time::{Duration, Instant},
};

use smithay::{
    desktop::Window,
    reexports::calloop::{
        LoopHandle,
        timer::{TimeoutAction, Timer},
    },
    backend::renderer::{
        ImportAll, ImportMem, Renderer,
        element::{
            Kind,
            solid::{SolidColorBuffer, SolidColorRenderElement},
        },
    },
    utils::{Logical, Point, Rectangle},
};
use subline_ipc::{Action, View};

use crate::{
    ipc::ipc_window,
    render::ShellElement,
    ribbon::Mode,
    shell::{PanelKind, TopZone},
    state::Subline,
};

pub const STRIP_H: i32 = 32;
const PAD: i32 = 16;
const FONT: f32 = 15.0;
const WHITE: [u8; 4] = [235, 235, 235, 255];
const STRIP_BG: [f32; 4] = [0.0, 0.0, 0.0, 1.0];
// Premultiplied alpha.
const PANEL_BG: [u8; 4] = [33, 36, 41, 247];
const PANEL_RADIUS: i32 = 20;
/// 0..1.
fn brightness() -> Option<f64> {
    let dir = fs::read_dir("/sys/class/backlight").ok()?.filter_map(Result::ok).next()?.path();
    let read = |name: &str| fs::read_to_string(dir.join(name)).ok()?.trim().parse::<f64>().ok();
    Some(read("brightness")? / read("max_brightness")?.max(1.0))
}
const ICON: i32 = 20;
const ICON_GAP: i32 = 8;
const SHOWN_BG: [f32; 4] = [0.20, 0.21, 0.24, 1.0];
const FOCUS_BAR: [f32; 4] = [0.80, 0.80, 0.80, 1.0];
const DOT: [f32; 4] = [0.75, 0.75, 0.75, 1.0];
const HOME_D: i32 = 16;
const HOME_RING: i32 = 2;
const HOME_RING_COLOR: [u8; 4] = [191, 191, 191, 255];
const HOME_HOLE: [u8; 4] = [0, 0, 0, 255];
/// Past the last of the left's targets, what still counts as a click on it.
const CLICK_PAD: f64 = 5.0;
const DESK_BOX: i32 = 20;
const DESK_GAP: i32 = 4;
const DESK_BOXES: usize = 9;
const DESK_FONT: f32 = 12.0;
const DESK_CURRENT: [u8; 4] = [210, 210, 210, 255];
const DESK_IDLE: [u8; 4] = [60, 62, 68, 255];
const CELL_USED: [u8; 4] = [120, 122, 128, 255];
/// A grid cell's square in the strip at most, and between squares.
const CELL_MAX: i32 = 7;
const CELL_GAP: i32 = 2;
const DESK_TEXT_CURRENT: [u8; 4] = [20, 20, 20, 255];
const COUNT_BG: [u8; 4] = [53, 132, 228, 255];
/// The badge with the number of the grid the display shows.
const GRID_BG: [u8; 4] = [78, 82, 94, 255];

pub struct StripLayout {
    /// Home's circle, filled while home is shown.
    pub home: Rectangle<i32, Logical>,
    pub workspaces: Vec<(Rectangle<i32, Logical>, bool)>,
    /// In grid mode the workspaces are the grid's cells drawn small in their places, without
    /// numbers: whether each has windows.
    pub cells: Option<Vec<bool>>,
    pub icons: Vec<StripIcon>,
    /// Columns cut off at either end.
    pub more: (bool, bool),
    /// Keeps its place while the panel comes out over it, so nothing moves under the finger.
    pub count: Option<(Rectangle<i32, Logical>, usize)>,
    /// Which grid the display shows, beside its cells, while there is more than one.
    pub grid: Option<(Rectangle<i32, Logical>, usize)>,
    pub status: Rectangle<i32, Logical>,
    /// Zone boundaries: left of the first is home, right of the second control center.
    pub bounds: (f64, f64),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StripTarget {
    Home,
    Grid,
    Cells,
}

pub struct StripIcon {
    pub rect: Rectangle<i32, Logical>,
    pub window: Window,
    pub shown: bool,
    pub focused: bool,
}

#[derive(Default)]
pub struct Strip {
    solids: Vec<SolidColorBuffer>,
}

const STATUS_EVERY: Duration = Duration::from_secs(5);

/// What the strip and control center show of the system, read on a timer, not while drawing.
#[derive(Default)]
pub struct Status {
    battery: Option<u8>,
    wifi: bool,
    brightness: Option<f64>,
    /// Set from the shell: the backlight is still getting there.
    brightness_set: Option<Instant>,
}

impl Status {
    fn read(&mut self) {
        self.battery = fs::read_dir("/sys/class/power_supply").ok().and_then(|dir| {
            dir.filter_map(Result::ok)
                .filter(|e| fs::read_to_string(e.path().join("type")).is_ok_and(|t| t.trim() == "Battery"))
                .find_map(|e| fs::read_to_string(e.path().join("capacity")).ok()?.trim().parse().ok())
        });
        self.wifi = fs::read_dir("/sys/class/net").ok().is_some_and(|dir| {
            dir.filter_map(Result::ok).any(|e| {
                e.file_name().to_string_lossy().starts_with("wl")
                    && fs::read_to_string(e.path().join("operstate")).is_ok_and(|s| s.trim() == "up")
            })
        });
        if self.brightness_set.is_none_or(|t| t.elapsed() >= STATUS_EVERY) {
            self.brightness_set = None;
            self.brightness = brightness();
        }
    }

    fn shown(&self) -> (Option<u8>, bool, Option<f64>) {
        (self.battery, self.wifi, self.brightness)
    }
}

pub fn clock() -> String {
    // Safety: localtime_r only writes the tm we pass it.
    unsafe {
        let now = libc::time(std::ptr::null_mut());
        let mut tm = std::mem::zeroed::<libc::tm>();
        libc::localtime_r(&now, &mut tm);
        format!("{:02}:{:02}", tm.tm_hour, tm.tm_min)
    }
}

impl Subline {
    // TODO: the hidden setting, where nothing is reserved and a top-edge pull peeks the strip.
    pub fn strip_reserve(&self) -> i32 {
        STRIP_H
    }

    pub fn strip_layout(&self, status_w: i32) -> Option<StripLayout> {
        let view = self.view()?;
        let y = view.loc.y + (STRIP_H - ICON) / 2;
        let home = Rectangle::new((view.loc.x + PAD, y).into(), (ICON, ICON).into());
        let status = Rectangle::new((view.loc.x + view.size.w - PAD - status_w, view.loc.y).into(), (status_w, STRIP_H).into());
        // The empty workspace kept at the bottom is not shown, unless it is the current one.
        let active = self.ribbon.active_workspace();
        let count = match self.ribbon.mode() {
            Mode::Fixed(count) => count,
            Mode::Grid { .. } => 0,
            Mode::Dynamic => (self.ribbon.workspaces().len().saturating_sub(1)).max(active + 1).max(1),
        }
        .min(DESK_BOXES);
        let after_home = home.loc.x + home.size.w + 10;
        let badge = (self.grid_count() > 1).then(|| (Rectangle::new((after_home, view.loc.y + (STRIP_H - DESK_BOX) / 2).into(), (DESK_BOX, DESK_BOX).into()), self.grid + 1));
        let desk_x = after_home + badge.map_or(0, |_| DESK_BOX + 6);
        let desk_y = view.loc.y + (STRIP_H - DESK_BOX) / 2;
        let mut workspaces: Vec<_> = (0..count as i32)
            .map(|i| (Rectangle::new((desk_x + i * (DESK_BOX + DESK_GAP), desk_y).into(), (DESK_BOX, DESK_BOX).into()), i as usize == active))
            .collect();
        let cells = self.ribbon.grid().map(|(rows, columns)| {
            let (rows, columns) = (rows as i32, columns as i32);
            let room = STRIP_H - 8;
            let side = ((room - (rows - 1) * CELL_GAP) / rows).min((room - (columns - 1) * CELL_GAP) / columns).clamp(2, CELL_MAX);
            let top = view.loc.y + (STRIP_H - rows * side - (rows - 1) * CELL_GAP) / 2;
            workspaces = (0..rows * columns)
                .map(|i| {
                    let at = (desk_x + (i % columns) * (side + CELL_GAP), top + (i / columns) * (side + CELL_GAP));
                    (Rectangle::new(at.into(), (side, side).into()), i as usize == active)
                })
                .collect();
            self.ribbon.workspaces().iter().map(|ws| !ws.columns().is_empty()).collect()
        });
        let left_end = workspaces.last().map_or(desk_x, |(r, _)| r.loc.x + r.size.w);

        let notes = self.notes.list.len();
        let count_w = if notes > 0 { DESK_BOX.max(8 + 7 * notes.to_string().len() as i32) } else { 0 };
        let count_gap = if count_w > 0 { 2 * ICON_GAP } else { 0 };

        let ws = &self.ribbon.workspaces()[self.ribbon.active_workspace()];
        let columns = if self.settings.flag("strip.ribbon_icons") { ws.columns() } else { &[] };
        let room = (status.loc.x - left_end - 4 * PAD - count_w - count_gap).max(0);
        let fit = ((room + ICON_GAP) / (ICON + ICON_GAP)).max(1) as usize;
        let active = ws.active_column();
        let first = active.saturating_sub(fit / 2).min(columns.len().saturating_sub(fit));
        let shown_cols = &columns[first..columns.len().min(first + fit)];
        let mut x_on_ribbon = -self.ribbon.view_x();
        for c in &columns[..first] {
            x_on_ribbon += c.width.pixels(view.size.w);
        }
        // A cell's tiles are all on screen together.
        let grid = cells.is_some();
        let n = shown_cols.len() as i32;
        let width = n * ICON + (n - 1).max(0) * ICON_GAP;
        let gap = if n > 0 { count_gap } else { 0 };
        let left = view.loc.x + (view.size.w - width - gap - count_w) / 2;
        let count = (count_w > 0).then(|| (Rectangle::new((left + width + gap, desk_y).into(), (count_w, DESK_BOX).into()), notes));
        let icons: Vec<StripIcon> = shown_cols
            .iter()
            .zip(0..)
            .map(|(c, i)| {
                let w = c.width.pixels(view.size.w);
                let shown = grid || x_on_ribbon < view.size.w && x_on_ribbon + w > 0;
                x_on_ribbon += w;
                StripIcon {
                    rect: Rectangle::new((left + i * (ICON + ICON_GAP), y).into(), (ICON, ICON).into()),
                    window: c.window.clone(),
                    shown,
                    focused: first + i as usize == active,
                }
            })
            .collect();
        let center = (view.loc.x + view.size.w / 2) as f64;
        let (from, to) = match (icons.first(), icons.last()) {
            (Some(a), Some(b)) => (a.rect.loc.x as f64, (b.rect.loc.x + ICON) as f64),
            _ => (center, center),
        };
        let (from, to) = match count {
            Some((r, _)) => (from.min(r.loc.x as f64), (r.loc.x + r.size.w) as f64),
            None => (from, to),
        };
        let bounds = ((left_end as f64 + from) / 2.0, (to + status.loc.x as f64) / 2.0);
        let more = (first > 0, first + shown_cols.len() < columns.len());
        Some(StripLayout { home, workspaces, cells, icons, more, count, grid: badge, status, bounds })
    }

    pub fn status_watch(&mut self, handle: &LoopHandle<'static, Subline>) {
        self.status.read();
        let _ = handle.insert_source(Timer::from_duration(STATUS_EVERY), |_, _, state| {
            let was = state.status.shown();
            state.status.read();
            if state.status.shown() != was {
                state.request_redraw();
            }
            TimeoutAction::ToDuration(STATUS_EVERY)
        });
    }

    fn status_text(&self) -> String {
        let status = &self.status;
        format!(
            "{}{}   {}",
            if status.wifi { "Wi-Fi   " } else { "" },
            status.battery.map(|b| format!("{b}%")).unwrap_or_default(),
            clock()
        )
    }

    fn strip_layout_now(&mut self) -> Option<StripLayout> {
        let status = self.status_text();
        let width = self.paint.width(&status, FONT);
        self.strip_layout(width)
    }

    /// `along` is 0..1 across the screen.
    pub fn top_zone_at(&mut self, along: f64) -> TopZone {
        let view = self.view();
        let Some((view, layout)) = view.zip(self.strip_layout_now()) else {
            return TopZone::Right;
        };
        let x = view.loc.x as f64 + along * view.size.w as f64;
        if x < layout.bounds.0 {
            TopZone::Left
        } else if x > layout.bounds.1 {
            TopZone::Right
        } else {
            TopZone::Center { x }
        }
    }

    /// A click on the strip, on this display: on the left home's circle, the grid's number or
    /// its cells, each only where it is; elsewhere what a tap at the top edge there does.
    pub fn strip_click(&mut self, pos: Point<f64, Logical>) -> bool {
        let Some(view) = self.view().map(|v| v.to_f64()) else { return false };
        if !view.contains(pos) || pos.y >= view.loc.y + STRIP_H as f64 {
            return false;
        }
        let zone = self.top_zone_at((pos.x - view.loc.x) / view.size.w);
        if zone == TopZone::Left {
            if let Some(target) = self.strip_target_at(pos.x) {
                self.strip_open(target);
            }
            return true;
        }
        // A mouse cannot pull the notifications down: a click beside the windows opens them.
        if let TopZone::Center { x } = zone
            && self.strip_window_at(x).is_none()
        {
            let open = !self.shell.panel.is_open(PanelKind::Notifications);
            self.shell.panel.settle(PanelKind::Notifications, open, Instant::now(), self.recognizer.config.spring_omega);
            self.request_redraw();
            return true;
        }
        self.shell.top_zone = Some(zone);
        self.edge_outcome(subline_gesture::EdgeOutcome::Tap);
        true
    }

    /// Each of the left's targets runs to halfway to the next; the screen's edge is home's.
    pub fn strip_target_at(&mut self, x: f64) -> Option<StripTarget> {
        let view = self.view()?;
        let layout = self.strip_layout_now()?;
        let span = |r: Rectangle<i32, Logical>| (r.loc.x as f64, (r.loc.x + r.size.w) as f64);
        let mut targets = vec![(StripTarget::Home, span(layout.home))];
        if let Some((rect, _)) = layout.grid {
            targets.push((StripTarget::Grid, span(rect)));
        }
        if let (Some((first, _)), Some((last, _))) = (layout.workspaces.first(), layout.workspaces.last()) {
            targets.push((StripTarget::Cells, (first.loc.x as f64, (last.loc.x + last.size.w) as f64)));
        }
        let mut from = view.loc.x as f64;
        for (i, &(target, (_, right))) in targets.iter().enumerate() {
            let to = targets.get(i + 1).map_or(right + CLICK_PAD, |(_, (left, _))| (right + left) / 2.0);
            if (from..to).contains(&x) {
                return Some(target);
            }
            from = to;
        }
        None
    }

    /// The circle goes home, the cells to the overview and the grid's number a step further out
    /// to the whole grid; clicking the one whose view is up leaves it.
    fn strip_open(&mut self, target: StripTarget) {
        let overview = self.shell.view == View::Overview;
        let whole = overview && self.shell.whole;
        match target {
            StripTarget::Home => self.shell_action(Action::Home),
            StripTarget::Grid if whole => self.set_view(View::Ribbon),
            StripTarget::Grid if self.whole_zoom().is_some() => self.set_whole(),
            StripTarget::Grid | StripTarget::Cells if overview && !whole => self.set_view(View::Ribbon),
            StripTarget::Grid | StripTarget::Cells => self.set_view(View::Overview),
        }
        tracing::debug!(?target, ?self.shell, "strip click");
    }

    /// Home's grid is up on this display, not an empty cell's content standing in for it.
    pub fn home_up(&self) -> bool {
        self.shell.view == View::Home && !self.empty_shown()
    }

    /// Within half a gap.
    pub fn strip_window_at(&mut self, x: f64) -> Option<Window> {
        let layout = self.strip_layout_now()?;
        layout
            .icons
            .into_iter()
            .map(|i| (((i.rect.loc.x + ICON / 2) as f64 - x).abs(), i.window))
            .filter(|(d, _)| *d <= (ICON + ICON_GAP) as f64 / 2.0)
            .min_by(|a, b| a.0.total_cmp(&b.0))
            .map(|(_, w)| w)
    }

    pub fn strip_count_at(&mut self, x: f64) -> bool {
        self.strip_layout_now().and_then(|l| l.count).is_some_and(|(r, _)| (r.loc.x as f64..=(r.loc.x + r.size.w) as f64).contains(&x))
    }

    fn panel_home(&mut self, kind: PanelKind) -> Option<Rectangle<i32, Logical>> {
        let view = self.view()?;
        Some(match kind {
            PanelKind::Notifications => {
                let top = STRIP_H + crate::notify::LIST_PAD / 2;
                let size = self.notes_panel_size(view.size.h - top - crate::notify::LIST_PAD);
                Rectangle::new((view.loc.x + (view.size.w - size.w) / 2, view.loc.y + top).into(), size)
            }
            PanelKind::ControlCenter => {
                let size = self.cc_size();
                let margin = crate::control_center::MARGIN;
                Rectangle::new((view.loc.x + view.size.w - margin - size.w, view.loc.y + STRIP_H + margin / 2).into(), size)
            }
        })
    }

    fn panel_rect(&mut self, kind: PanelKind) -> Option<Rectangle<i32, Logical>> {
        if !self.shell.panel.shown(kind) {
            return None;
        }
        let mut rect = self.panel_home(kind)?;
        let reveal = self.shell.panel.reveal(self.frame);
        let shown = if reveal > 1.0 { 1.0 + subline_gesture::rubber_band(reveal - 1.0, 0.08) } else { reveal };
        rect.loc.y -= ((1.0 - shown) * (rect.loc.y + rect.size.h) as f64).round() as i32;
        Some(rect)
    }

    /// `y` is logical.
    pub fn panel_reveal_at(&mut self, kind: PanelKind, y: f64) -> Option<f64> {
        let home = self.panel_home(kind)?;
        let bottom = (home.loc.y + home.size.h) as f64;
        Some(y / bottom)
    }

    pub fn notifications_rect(&mut self) -> Option<Rectangle<i32, Logical>> {
        self.panel_rect(PanelKind::Notifications)
    }

    pub fn control_center_rect(&mut self) -> Option<Rectangle<i32, Logical>> {
        self.panel_rect(PanelKind::ControlCenter)
    }

    pub fn panel_claims(&mut self, event: subline_gesture::TouchEvent) -> bool {
        use subline_gesture::TouchEvent;
        match event {
            TouchEvent::Down { .. } => self.shell.panel.kind.is_some(),
            TouchEvent::Motion { slot, .. } | TouchEvent::Up { slot } => self.shell.panel.slot.is_some_and(|p| p.0 == slot),
            TouchEvent::Frame | TouchEvent::Cancel => self.shell.panel.slot.is_some(),
        }
    }

    pub fn panel_touch(&mut self, t_us: u64, event: subline_gesture::TouchEvent) {
        use subline_gesture::TouchEvent;
        let (now, omega) = (Instant::now(), self.recognizer.config.spring_omega);
        let Some(kind) = self.shell.panel.kind else { return };
        match event {
            TouchEvent::Down { slot, x, y } => {
                let Some(pos) = self.denormalized(x, y) else { return };
                if self.panel_rect(kind).is_some_and(|r| r.to_f64().contains(pos)) {
                    self.shell.panel.slot = Some((slot, pos, self.shell.panel.reveal(now), false));
                    match kind {
                        PanelKind::Notifications => self.notes_panel_down(slot, pos),
                        PanelKind::ControlCenter => self.cc_down(pos),
                    }
                } else {
                    self.shell.panel.settle(kind, false, now, omega);
                }
            }
            TouchEvent::Motion { x, y, .. } => {
                let (Some(pos), Some((slot, start, from, moved))) = (self.denormalized(x, y), self.shell.panel.slot) else { return };
                if kind == PanelKind::Notifications && self.notes_panel_motion(t_us, pos, moved) {
                    return;
                }
                if kind == PanelKind::ControlCenter && self.cc_motion(pos) {
                    return;
                }
                let threshold = self.mm(self.recognizer.config.move_threshold_mm);
                let dy = pos.y - start.y;
                if moved || dy.abs() > threshold {
                    self.shell.panel.slot = Some((slot, start, from, true));
                    let bottom = self.panel_home(kind).map_or(1.0, |r| (r.loc.y + r.size.h) as f64);
                    self.shell.panel.drag(kind, from + dy / bottom);
                }
            }
            TouchEvent::Up { .. } => {
                let Some((_, start, _, moved)) = self.shell.panel.slot.take() else { return };
                if kind == PanelKind::Notifications && self.notes_panel_up(moved) {
                    return;
                }
                if kind == PanelKind::ControlCenter && self.cc_up(start, !moved) {
                    return;
                }
                if moved {
                    let open = self.shell.panel.reveal(now) > 0.67;
                    self.shell.panel.settle(kind, open, now, omega);
                }
            }
            TouchEvent::Cancel => {
                self.shell.panel.slot = None;
                self.notes_panel_cancel();
            }
            TouchEvent::Frame => {}
        }
    }

    pub fn strip_elements<R>(&mut self, renderer: &mut R, scale: f64) -> Vec<ShellElement<R>>
    where
        R: Renderer + ImportAll + ImportMem,
        R::TextureId: Clone + Send + 'static,
    {
        let Some(view) = self.view() else { return Vec::new() };
        let status = self.status_text();
        let status_w = self.paint.label(&status, FONT, WHITE, scale).size.w;
        let Some(layout) = self.strip_layout(status_w) else { return Vec::new() };

        let mut elements = Vec::new();
        let mut solids: Vec<(Rectangle<i32, Logical>, [f32; 4])> = Vec::new();
        for icon in &layout.icons {
            let app_id = ipc_window(&icon.window).app_id;
            let px = (ICON as f64 * scale).round() as u32;
            match app_id.as_deref().and_then(|id| self.icons.get(id, px).ready()) {
                Some(i) => elements.extend(i.element(renderer, icon.rect, scale, 1.0).map(ShellElement::Memory)),
                None => solids.push((icon.rect, crate::dock::app_color(app_id.as_deref()))),
            }
            if icon.focused {
                let bar = Rectangle::new((icon.rect.loc.x, view.loc.y + STRIP_H - 4).into(), (ICON, 2).into());
                solids.push((bar, FOCUS_BAR));
            }
        }
        if let Some((rect, n)) = layout.grid {
            let label = self.paint.block(&n.to_string(), DESK_FONT + 1.0, WHITE, scale, crate::text::Block { width: 0, lines: 1, bold: true });
            let loc = rect.loc + Point::from(((rect.size.w - label.size.w) / 2, (rect.size.h - label.size.h) / 2));
            elements.extend(label.element(renderer, loc, scale, 1.0).map(ShellElement::Memory));
            let shape = self.paint.rounded(rect.size, 5, GRID_BG, scale);
            elements.extend(shape.element(renderer, rect.loc, scale, 1.0).map(ShellElement::Memory));
        }
        for (i, (rect, current)) in layout.workspaces.iter().enumerate().filter(|_| layout.cells.is_none()) {
            let color = if *current { DESK_TEXT_CURRENT } else { WHITE };
            let label = self.paint.label(&(i + 1).to_string(), DESK_FONT, color, scale);
            let loc = rect.loc + Point::from(((rect.size.w - label.size.w) / 2, (rect.size.h - label.size.h) / 2));
            elements.extend(label.element(renderer, loc, scale, 1.0).map(ShellElement::Memory));
        }
        for (i, (rect, current)) in layout.workspaces.iter().enumerate() {
            let used = layout.cells.as_ref().is_some_and(|cells| cells[i]);
            let color = if *current { DESK_CURRENT } else if used { CELL_USED } else { DESK_IDLE };
            let radius = if layout.cells.is_some() { 2 } else { 5 };
            let shape = self.paint.rounded(rect.size, radius, color, scale);
            elements.extend(shape.element(renderer, rect.loc, scale, 1.0).map(ShellElement::Memory));
        }
        let out = if self.shell.panel.shown(PanelKind::Notifications) { self.shell.panel.reveal(self.frame).min(1.0) } else { 0.0 };
        if let Some((rect, n)) = layout.count.filter(|_| out < 1.0) {
            let alpha = (1.0 - out) as f32;
            let label = self.paint.label(&n.to_string(), DESK_FONT, WHITE, scale);
            let loc = rect.loc + Point::from(((rect.size.w - label.size.w) / 2, (rect.size.h - label.size.h) / 2));
            elements.extend(label.element(renderer, loc, scale, alpha).map(ShellElement::Memory));
            let shape = self.paint.rounded(rect.size, rect.size.h / 2, COUNT_BG, scale);
            elements.extend(shape.element(renderer, rect.loc, scale, alpha).map(ShellElement::Memory));
        }
        let shown: Vec<_> = layout.icons.iter().filter(|i| i.shown).map(|i| i.rect).collect();
        if let (Some(a), Some(b)) = (shown.first(), shown.last()) {
            let pad = ICON_GAP / 2;
            solids.push((Rectangle::new((a.loc.x - pad, a.loc.y - pad).into(), (b.loc.x + ICON - a.loc.x + 2 * pad, ICON + 2 * pad).into()), SHOWN_BG));
        }
        for (more, x) in [(layout.more.0, layout.icons.first().map(|i| i.rect.loc.x - ICON_GAP)), (layout.more.1, layout.icons.last().map(|i| i.rect.loc.x + ICON + ICON_GAP - 3))] {
            if let (true, Some(x)) = (more, x) {
                solids.push((Rectangle::new((x, view.loc.y + STRIP_H / 2 - 1).into(), (3, 3).into()), DOT));
            }
        }
        let circle = Rectangle::new(layout.home.loc + Point::from(((ICON - HOME_D) / 2, (ICON - HOME_D) / 2)), (HOME_D, HOME_D).into());
        if !self.home_up() {
            let hole = Rectangle::new(circle.loc + Point::from((HOME_RING, HOME_RING)), (HOME_D - 2 * HOME_RING, HOME_D - 2 * HOME_RING).into());
            let shape = self.paint.rounded(hole.size, hole.size.w / 2, HOME_HOLE, scale);
            elements.extend(shape.element(renderer, hole.loc, scale, 1.0).map(ShellElement::Memory));
        }
        let shape = self.paint.rounded(circle.size, HOME_D / 2, HOME_RING_COLOR, scale);
        elements.extend(shape.element(renderer, circle.loc, scale, 1.0).map(ShellElement::Memory));
        let label = self.paint.label(&status, FONT, WHITE, scale);
        let loc = Point::from((layout.status.loc.x, view.loc.y + (STRIP_H - label.size.h) / 2));
        elements.extend(label.element(renderer, loc, scale, 1.0).map(ShellElement::Memory));
        solids.push((Rectangle::new(view.loc, (view.size.w, STRIP_H).into()), STRIP_BG));
        let strip = &mut self.strip;
        strip.solids.resize_with(solids.len(), || SolidColorBuffer::new((1, 1), [0.0; 4]));
        for ((rect, color), buffer) in solids.into_iter().zip(strip.solids.iter_mut()) {
            buffer.update(rect.size, color);
            elements.push(ShellElement::Solid(SolidColorRenderElement::from_buffer(
                buffer,
                rect.loc.to_physical_precise_round(scale),
                scale,
                1.0,
                Kind::Unspecified,
            )));
        }
        // The strip first, so a panel coming out slides from under it.
        elements.extend(self.panel_elements(renderer, scale));
        elements
    }

    fn panel_elements<R>(&mut self, renderer: &mut R, scale: f64) -> Vec<ShellElement<R>>
    where
        R: Renderer + ImportAll + ImportMem,
        R::TextureId: Clone + Send + 'static,
    {
        let mut elements = Vec::new();
        let panel = match self.shell.panel.kind {
            Some(PanelKind::ControlCenter) => self.control_center_rect().inspect(|&p| elements.extend(self.cc_elements(renderer, scale, p))),
            Some(PanelKind::Notifications) => self.notifications_rect().inspect(|&p| elements.extend(self.notes_panel_elements(renderer, scale, p))),
            None => None,
        };
        if let Some(panel) = panel {
            elements.extend(self.paint.rounded(panel.size, PANEL_RADIUS, PANEL_BG, scale).element(renderer, panel.loc, scale, 1.0).map(ShellElement::Memory));
        }
        elements
    }

    pub fn strip_battery(&self) -> Option<u8> {
        self.status.battery
    }

    pub fn strip_brightness(&self) -> Option<f64> {
        self.status.brightness
    }

    /// Shown at once; the backlight follows on the system thread.
    pub fn strip_set_brightness(&mut self, value: f64) {
        self.status.brightness = Some(value);
        self.status.brightness_set = Some(Instant::now());
    }
}
