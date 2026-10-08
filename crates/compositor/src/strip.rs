use std::{
    fs,
    time::{Duration, Instant},
};

use smithay::{
    desktop::Window,
    backend::renderer::{
        ImportAll, ImportMem, Renderer,
        element::{
            Kind,
            solid::{SolidColorBuffer, SolidColorRenderElement},
        },
    },
    utils::{Logical, Point, Rectangle},
};

use crate::{
    ipc::ipc_window,
    render::ShellElement,
    shell::{PanelKind, TopZone},
    state::Subline,
    text::{Label, Text},
};

/// Height of the strip, which reserves this much at the top while shown (5장).
pub const STRIP_H: i32 = 32;
const PAD: i32 = 16;
const FONT: f32 = 15.0;
const WHITE: [u8; 4] = [235, 235, 235, 255];
const DIM: [u8; 4] = [170, 170, 170, 255];
const STRIP_BG: [f32; 4] = [0.0, 0.0, 0.0, 1.0];
// Premultiplied alpha.
const PANEL_BG: [u8; 4] = [33, 36, 41, 247];
const PANEL_RADIUS: i32 = 20;
const PILL_OFF: [u8; 4] = [56, 59, 66, 255];
const PILL_ON: [u8; 4] = [53, 132, 228, 255];
const TRACK: [u8; 4] = [70, 72, 78, 255];
const KNOB: [u8; 4] = [235, 235, 235, 255];
/// Control center: GNOME's quick settings in shape, dropping from the top right (5장).
const CC_W: i32 = 360;
const CC_MARGIN: i32 = 8;
const PILL_H: i32 = 48;
const PILL_GAP: i32 = 10;
const HEADER_H: i32 = 28;
const SLIDER_H: i32 = 36;
const KNOB_D: i32 = 20;
const TOGGLES: [&str; 6] = ["Wi-Fi", "블루투스", "회전 잠금", "키보드", "방해 금지", "절전"];
const ROTATION_LOCK_TOGGLE: usize = 2;
const KEYBOARD_TOGGLE: usize = 3;
const SLIDERS: [&str; 2] = ["밝기", "음량"];

struct ControlCenterLayout {
    header: Point<i32, Logical>,
    pills: Vec<Rectangle<i32, Logical>>,
    /// Label position and track for each slider.
    sliders: Vec<(Point<i32, Logical>, Rectangle<i32, Logical>)>,
}

fn control_center_layout(panel: Rectangle<i32, Logical>) -> ControlCenterLayout {
    let inner_x = panel.loc.x + PAD;
    let inner_w = panel.size.w - 2 * PAD;
    let pill_w = (inner_w - PILL_GAP) / 2;
    let pills_y = panel.loc.y + PAD + HEADER_H + PILL_GAP;
    let pills = (0..TOGGLES.len() as i32)
        .map(|i| Rectangle::new((inner_x + (i % 2) * (pill_w + PILL_GAP), pills_y + (i / 2) * (PILL_H + PILL_GAP)).into(), (pill_w, PILL_H).into()))
        .collect();
    let sliders_y = pills_y + 3 * (PILL_H + PILL_GAP) + PILL_GAP / 2;
    let sliders = (0..SLIDERS.len() as i32)
        .map(|i| {
            let y = sliders_y + i * SLIDER_H;
            let track = Rectangle::new((inner_x + 56, y + SLIDER_H / 2 - 3).into(), (inner_w - 56 - KNOB_D / 2, 6).into());
            ((inner_x, y).into(), track)
        })
        .collect();
    ControlCenterLayout { header: (inner_x, panel.loc.y + PAD).into(), pills, sliders }
}

/// Backlight brightness as a fraction.
fn brightness() -> Option<f64> {
    let dir = fs::read_dir("/sys/class/backlight").ok()?.filter_map(Result::ok).next()?.path();
    let read = |name: &str| fs::read_to_string(dir.join(name)).ok()?.trim().parse::<f64>().ok();
    Some(read("brightness")? / read("max_brightness")?.max(1.0))
}
const ICON: i32 = 20;
const ICON_GAP: i32 = 8;
/// Behind the columns on screen, and under the focused one.
const SHOWN_BG: [f32; 4] = [0.20, 0.21, 0.24, 1.0];
const FOCUS_BAR: [f32; 4] = [0.80, 0.80, 0.80, 1.0];
const DOT: [f32; 4] = [0.75, 0.75, 0.75, 1.0];
const NOTIFICATIONS_W: i32 = 360;
const DESK_BOX: i32 = 20;
const DESK_GAP: i32 = 4;
/// At most this many workspace boxes are drawn [잠정].
const DESK_BOXES: usize = 9;
const DESK_FONT: f32 = 12.0;
const DESK_CURRENT: [u8; 4] = [210, 210, 210, 255];
const DESK_IDLE: [u8; 4] = [60, 62, 68, 255];
const DESK_TEXT_CURRENT: [u8; 4] = [20, 20, 20, 255];

/// Where the strip's groups sit (5장).
pub struct StripLayout {
    /// The apps mark on the left: a 3×3 grid of dots.
    pub apps: Rectangle<i32, Logical>,
    /// Beside it, a numbered box per workspace; true for the current one.
    pub workspaces: Vec<(Rectangle<i32, Logical>, bool)>,
    pub icons: Vec<StripIcon>,
    /// Columns cut off at either end.
    pub more: (bool, bool),
    pub status: Rectangle<i32, Logical>,
    /// Zone boundaries: left of the first is home, right of the second control center.
    pub bounds: (f64, f64),
}

pub struct StripIcon {
    pub rect: Rectangle<i32, Logical>,
    pub window: Window,
    pub shown: bool,
    pub focused: bool,
}

#[derive(Default)]
pub struct Strip {
    text: Text,
    status: Option<Label>,
    /// Control center and notification panel text, by content.
    panel_labels: std::collections::HashMap<String, Option<Label>>,
    /// Their rounded shapes, in drawing order.
    shapes: Vec<Option<Label>>,
    /// Workspace boxes (current, idle) and their numbers.
    desk_boxes: [Option<Label>; 2],
    desk_numbers: std::collections::HashMap<(usize, bool), Option<Label>>,
    solids: Vec<SolidColorBuffer>,
    battery: Option<u8>,
    wifi: bool,
    read_at: Option<Instant>,
}

impl Strip {
    /// The shell's one text rasterizer (font loading is not cheap), shared with the OSK.
    pub fn text_mut(&mut self) -> &mut Text {
        &mut self.text
    }

    fn refresh(&mut self) {
        if self.read_at.is_some_and(|t| t.elapsed() < Duration::from_secs(5)) {
            return;
        }
        self.read_at = Some(Instant::now());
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
        })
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
    /// Space reserved at the top for the strip.
    // TODO(P6): the hidden setting, where nothing is reserved and a top-edge pull peeks the strip.
    pub fn strip_reserve(&self) -> i32 {
        STRIP_H
    }

    /// The strip's groups for a status label `status_w` wide.
    pub fn strip_layout(&self, status_w: i32) -> Option<StripLayout> {
        let view = self.space.outputs().next().and_then(|o| self.space.output_geometry(o))?;
        let y = view.loc.y + (STRIP_H - ICON) / 2;
        let apps = Rectangle::new((view.loc.x + PAD, y).into(), (ICON, ICON).into());
        let status = Rectangle::new((view.loc.x + view.size.w - PAD - status_w, view.loc.y).into(), (status_w, STRIP_H).into());
        // The empty workspace kept at the bottom (6장) is not shown.
        // The empty workspace kept at the bottom (6장) is not shown, unless it is the current one.
        let active = self.ribbon.active_workspace();
        let count = (self.ribbon.workspaces().len().saturating_sub(1)).max(active + 1).max(1).min(DESK_BOXES);
        let desk_x = apps.loc.x + apps.size.w + 10;
        let desk_y = view.loc.y + (STRIP_H - DESK_BOX) / 2;
        let workspaces: Vec<_> = (0..count as i32)
            .map(|i| (Rectangle::new((desk_x + i * (DESK_BOX + DESK_GAP), desk_y).into(), (DESK_BOX, DESK_BOX).into()), i as usize == active))
            .collect();
        let left_end = workspaces.last().map_or(desk_x, |(r, _)| r.loc.x + r.size.w);

        let ws = &self.ribbon.workspaces()[self.ribbon.active_workspace()];
        let columns = ws.columns();
        let room = (status.loc.x - left_end - 4 * PAD).max(0);
        let fit = ((room + ICON_GAP) / (ICON + ICON_GAP)).max(1) as usize;
        let active = ws.active_column();
        let first = active.saturating_sub(fit / 2).min(columns.len().saturating_sub(fit));
        let shown_cols = &columns[first..columns.len().min(first + fit)];
        let mut x_on_ribbon = -self.ribbon.view_x();
        for c in &columns[..first] {
            x_on_ribbon += c.width.pixels(view.size.w);
        }
        let n = shown_cols.len() as i32;
        let width = n * ICON + (n - 1).max(0) * ICON_GAP;
        let left = view.loc.x + (view.size.w - width) / 2;
        let icons: Vec<StripIcon> = shown_cols
            .iter()
            .zip(0..)
            .map(|(c, i)| {
                let w = c.width.pixels(view.size.w);
                let shown = x_on_ribbon < view.size.w && x_on_ribbon + w > 0;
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
        let bounds = ((left_end as f64 + from) / 2.0, (to + status.loc.x as f64) / 2.0);
        let more = (first > 0, first + shown_cols.len() < columns.len());
        Some(StripLayout { apps, workspaces, icons, more, status, bounds })
    }

    fn status_text(&mut self) -> String {
        let strip = &mut self.strip;
        strip.refresh();
        format!(
            "{}{}   {}",
            if strip.wifi { "Wi-Fi   " } else { "" },
            strip.battery.map(|b| format!("{b}%")).unwrap_or_default(),
            clock()
        )
    }

    fn strip_layout_now(&mut self) -> Option<StripLayout> {
        let status = self.status_text();
        let width = self.strip.text.width(&status, FONT);
        self.strip_layout(width)
    }

    /// The top-edge zone at `along` (0..1 across the screen).
    pub fn top_zone_at(&mut self, along: f64) -> TopZone {
        let view = self.space.outputs().next().and_then(|o| self.space.output_geometry(o));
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

    /// The window whose strip icon is nearest `x`, within half a gap.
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

    /// Where a panel sits fully out.
    fn panel_home(&self, kind: PanelKind) -> Option<Rectangle<i32, Logical>> {
        let view = self.space.outputs().next().and_then(|o| self.space.output_geometry(o))?;
        Some(match kind {
            PanelKind::Notifications => {
                let w = NOTIFICATIONS_W.min(view.size.w - 2 * PAD);
                let h = 2 * PAD + 3 * STRIP_H;
                Rectangle::new((view.loc.x + (view.size.w - w) / 2, view.loc.y + STRIP_H + PAD / 2).into(), (w, h).into())
            }
            PanelKind::ControlCenter => {
                let w = CC_W.min(view.size.w - 2 * CC_MARGIN);
                let h = 2 * PAD + HEADER_H + PILL_GAP + 3 * (PILL_H + PILL_GAP) + PILL_GAP / 2 + SLIDERS.len() as i32 * SLIDER_H;
                let x = view.loc.x + view.size.w - CC_MARGIN - w;
                Rectangle::new((x, view.loc.y + STRIP_H + CC_MARGIN / 2).into(), (w, h).into())
            }
        })
    }

    /// Where a panel is drawn now: slid up under the strip by what is not yet revealed.
    fn panel_rect(&self, kind: PanelKind) -> Option<Rectangle<i32, Logical>> {
        if !self.shell.panel.shown(kind) {
            return None;
        }
        let mut rect = self.panel_home(kind)?;
        let reveal = self.shell.panel.reveal(Instant::now());
        // Past fully out it gives a little and no more, like paper held at its end.
        let shown = if reveal > 1.0 { 1.0 + subline_gesture::rubber_band(reveal - 1.0, 0.08) } else { reveal };
        rect.loc.y -= ((1.0 - shown) * (rect.loc.y + rect.size.h) as f64).round() as i32;
        Some(rect)
    }

    /// The reveal that puts a panel's bottom edge at `y` (logical).
    pub fn panel_reveal_at(&self, kind: PanelKind, y: f64) -> Option<f64> {
        let home = self.panel_home(kind)?;
        let bottom = (home.loc.y + home.size.h) as f64;
        Some(y / bottom)
    }

    pub fn notifications_rect(&self) -> Option<Rectangle<i32, Logical>> {
        self.panel_rect(PanelKind::Notifications)
    }

    pub fn control_center_rect(&self) -> Option<Rectangle<i32, Logical>> {
        self.panel_rect(PanelKind::ControlCenter)
    }

    /// While a panel is out one finger belongs to it: it can push the panel back up, or tap
    /// inside it; a touch outside sends it back.
    pub fn panel_claims(&mut self, event: subline_gesture::TouchEvent) -> bool {
        use subline_gesture::TouchEvent;
        match event {
            TouchEvent::Down { .. } => self.shell.panel.kind.is_some(),
            TouchEvent::Motion { slot, .. } | TouchEvent::Up { slot } => self.panel_slot.is_some_and(|p| p.0 == slot),
            TouchEvent::Frame | TouchEvent::Cancel => self.panel_slot.is_some(),
        }
    }

    pub fn panel_touch(&mut self, event: subline_gesture::TouchEvent) {
        use subline_gesture::TouchEvent;
        let (now, omega) = (Instant::now(), self.recognizer.config.spring_omega);
        let Some(kind) = self.shell.panel.kind else { return };
        match event {
            TouchEvent::Down { slot, x, y } => {
                let Some(pos) = self.denormalized(x, y) else { return };
                if self.panel_rect(kind).is_some_and(|r| r.to_f64().contains(pos)) {
                    self.panel_slot = Some((slot, pos, self.shell.panel.reveal(now), false));
                } else {
                    self.shell.panel.settle(kind, false, now, omega);
                }
            }
            TouchEvent::Motion { x, y, .. } => {
                let (Some(pos), Some((slot, start, from, moved))) = (self.denormalized(x, y), self.panel_slot) else { return };
                let threshold = self.recognizer.config.move_threshold_mm * self.extent(subline_gesture::Axis::Vertical)
                    / self.recognizer.config.screen_mm.1;
                let dy = pos.y - start.y;
                if moved || dy.abs() > threshold {
                    self.panel_slot = Some((slot, start, from, true));
                    let bottom = self.panel_home(kind).map_or(1.0, |r| (r.loc.y + r.size.h) as f64);
                    self.shell.panel.drag(kind, from + dy / bottom);
                }
            }
            TouchEvent::Up { .. } => {
                let Some((_, start, _, moved)) = self.panel_slot.take() else { return };
                if moved {
                    let open = self.shell.panel.reveal(now) > 0.67;
                    self.shell.panel.settle(kind, open, now, omega);
                    return;
                }
                // The keyboard tile calls up the OSK by hand (8장, for a physical keyboard session).
                if kind == PanelKind::ControlCenter
                    && let Some(panel) = self.panel_rect(kind)
                    && control_center_layout(panel).pills[KEYBOARD_TOGGLE].to_f64().contains(start)
                {
                    self.shell.panel.settle(kind, false, now, omega);
                    self.osk_toggle_manual(false);
                }
                if kind == PanelKind::ControlCenter
                    && let Some(panel) = self.panel_rect(kind)
                    && control_center_layout(panel).pills[ROTATION_LOCK_TOGGLE].to_f64().contains(start)
                {
                    self.toggle_rotation_lock();
                }
                // TODO(P5): the other toggles act on Wi-Fi, brightness and the rest.
            }
            TouchEvent::Cancel => self.panel_slot = None,
            TouchEvent::Frame => {}
        }
    }

    pub fn strip_elements<R>(&mut self, renderer: &mut R, scale: f64) -> Vec<ShellElement<R>>
    where
        R: Renderer + ImportAll + ImportMem,
        R::TextureId: Clone + Send + 'static,
    {
        let Some(view) = self.space.outputs().next().and_then(|o| self.space.output_geometry(o)) else {
            return Vec::new();
        };
        let cc = self.control_center_rect();
        let notes_panel = self.notifications_rect();
        let osk_up = self.osk.is_up();
        let rotation_lock = self.rotation_lock;
        let status = self.status_text();
        let strip = &mut self.strip;
        strip.text.label(&mut strip.status, &status, FONT, WHITE, scale);
        let status_w = strip.status.as_ref().unwrap().size.w;
        let Some(layout) = self.strip_layout(status_w) else { return Vec::new() };

        let mut elements = Vec::new();
        let mut solids: Vec<(Rectangle<i32, Logical>, [f32; 4])> = Vec::new();
        for icon in &layout.icons {
            let app_id = ipc_window(&icon.window).app_id;
            let px = (ICON as f64 * scale).round() as u32;
            match app_id.as_deref().and_then(|id| self.icons.get(id, px)) {
                Some(i) => elements.extend(i.element(renderer, icon.rect, scale, 1.0).map(ShellElement::Memory)),
                None => solids.push((icon.rect, crate::dock::app_color(app_id.as_deref()))),
            }
            if icon.focused {
                let bar = Rectangle::new((icon.rect.loc.x, view.loc.y + STRIP_H - 4).into(), (ICON, 2).into());
                solids.push((bar, FOCUS_BAR));
            }
        }
        // Workspace boxes: the number over its box.
        let strip = &mut self.strip;
        for (i, (rect, current)) in layout.workspaces.iter().enumerate() {
            let number = strip.desk_numbers.entry((i, *current)).or_default();
            let color = if *current { DESK_TEXT_CURRENT } else { WHITE };
            strip.text.label(number, &(i + 1).to_string(), DESK_FONT, color, scale);
            let label = number.as_ref().unwrap();
            let loc = rect.loc + Point::from(((rect.size.w - label.size.w) / 2, (rect.size.h - label.size.h) / 2));
            elements.extend(label.element(renderer, loc, scale, 1.0).map(ShellElement::Memory));
        }
        for (rect, current) in &layout.workspaces {
            let slot = &mut strip.desk_boxes[if *current { 0 } else { 1 }];
            crate::text::rounded(slot, rect.size, 5, if *current { DESK_CURRENT } else { DESK_IDLE }, scale);
            elements.extend(slot.as_ref().unwrap().element(renderer, rect.loc, scale, 1.0).map(ShellElement::Memory));
        }
        // The columns on screen share one backdrop.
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
        for row in 0..3 {
            for col in 0..3 {
                let at = layout.apps.loc + Point::from((2 + col * 7, 2 + row * 7));
                solids.push((Rectangle::new(at, (3, 3).into()), DOT));
            }
        }

        let strip = &mut self.strip;
        let mut labels: Vec<(&Label, Point<i32, Logical>)> = Vec::new();
        let center_y = |h: i32| view.loc.y + (STRIP_H - h) / 2;
        let status_label = strip.status.as_ref().unwrap();
        labels.push((status_label, (layout.status.loc.x, center_y(status_label.size.h)).into()));

        // Panels: text and knobs over fills over tracks and pills over the panel.
        // (text, anchor, centered horizontally, centered vertically, color)
        let mut texts: Vec<(String, Point<i32, Logical>, bool, bool, [u8; 4])> = Vec::new();
        let mut shapes: Vec<(Rectangle<i32, Logical>, i32, [u8; 4])> = Vec::new();
        if let Some(panel) = cc {
            let layout = control_center_layout(panel);
            let battery = strip.battery.map(|b| format!("배터리 {b}%")).unwrap_or_default();
            texts.push((battery, layout.header, false, false, WHITE));
            let on = [strip.wifi, false, rotation_lock, osk_up, false, false];
            for ((rect, name), on) in layout.pills.iter().zip(TOGGLES).zip(on) {
                texts.push((name.to_owned(), rect.loc + Point::from((PAD, rect.size.h / 2)), false, true, WHITE));
                shapes.push((*rect, PILL_H / 2, if on { PILL_ON } else { PILL_OFF }));
            }
            // TODO(P5): read and set the volume.
            let values = [brightness().unwrap_or(0.5), 0.6];
            for (((at, track), name), value) in layout.sliders.iter().zip(SLIDERS).zip(values) {
                texts.push((name.to_owned(), *at + Point::from((0, SLIDER_H / 2)), false, true, DIM));
                let fill_w = ((track.size.w as f64 * value).round() as i32).max(track.size.h);
                let knob = Rectangle::new((track.loc.x + fill_w - KNOB_D / 2, track.loc.y + 3 - KNOB_D / 2).into(), (KNOB_D, KNOB_D).into());
                shapes.push((knob, KNOB_D / 2, KNOB));
                shapes.push((Rectangle::new(track.loc, (fill_w, track.size.h).into()), 3, PILL_ON));
                shapes.push((*track, 3, TRACK));
            }
            shapes.push((panel, PANEL_RADIUS, PANEL_BG));
        }
        if let Some(panel) = notes_panel {
            texts.push(("알림 없음".to_owned(), panel.loc + Point::from((panel.size.w / 2, panel.size.h / 2)), true, true, DIM));
            shapes.push((panel, PANEL_RADIUS, PANEL_BG));
        }
        for (text, .., color) in &texts {
            let slot = strip.panel_labels.entry(text.clone()).or_default();
            strip.text.label(slot, text, FONT, *color, scale);
        }
        for (text, at, center_x, center_y, _) in &texts {
            let label = strip.panel_labels[text].as_ref().unwrap();
            let shift = Point::from((if *center_x { label.size.w / 2 } else { 0 }, if *center_y { label.size.h / 2 } else { 0 }));
            labels.push((label, *at - shift));
        }
        strip.shapes.resize_with(shapes.len(), || None);
        let mut shape_elements = Vec::new();
        for ((rect, radius, color), slot) in shapes.into_iter().zip(strip.shapes.iter_mut()) {
            crate::text::rounded(slot, rect.size, radius, color, scale);
            shape_elements.extend(slot.as_ref().unwrap().element(renderer, rect.loc, scale, 1.0).map(ShellElement::Memory));
        }
        solids.push((Rectangle::new(view.loc, (view.size.w, STRIP_H).into()), STRIP_BG));

        // The strip first, so a panel coming out slides from under it; the panels below.
        let (strip_labels, panel_labels) = labels.split_at(1);
        for (label, loc) in strip_labels {
            elements.extend(label.element(renderer, *loc, scale, 1.0).map(ShellElement::Memory));
        }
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
        for (label, loc) in panel_labels {
            elements.extend(label.element(renderer, *loc, scale, 1.0).map(ShellElement::Memory));
        }
        elements.extend(shape_elements);
        elements
    }
}
