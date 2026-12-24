//! The input pad: with another display there, the touch display stands in for its keyboard and
//! touchpad. The pad's own windows stay on their grid, out of sight under it; a grid comes to the
//! other display only when asked for (the row of grids along the pad's top, Mod+N).

mod trackpad;

use std::time::Duration;

use smithay::{
    backend::input::{Axis, AxisSource, ButtonState, InputTime},
    input::pointer::AxisFrame,
    reexports::calloop::timer::{TimeoutAction, Timer},
    utils::{Logical, Point, Rectangle},
};
use subline_gesture::TouchEvent;
use subline_i18n::tr;

use crate::theme::SPACE_M;
use crate::{
    look::{Role, pal, role},
    render::ShellElement,
    state::Subline,
    surfaces::{Here, SurfaceId},
    theme::{FONT_LABEL, FONT_SMALL, RADIUS, ROW, SPACE_L, SPACE_XS},
};
use trackpad::{Config, PadAction, Trackpad};

const BOX: i32 = 28;
const TOGGLE_W: i32 = 140;
const TOGGLE_H: i32 = 32;

#[derive(Default)]
pub struct InputPad {
    /// Asked for: up while another display is there and nothing else holds the input.
    pub on: bool,
    /// The keyboard is up; else the touchpad has the whole pad.
    pub keys: bool,
    trackpad: Trackpad,
    fingers: Vec<(u32, Part)>,
    /// Fingers on the pad's display that its top bar or a panel has.
    shell: Vec<u32>,
    solids: crate::draw::Solids,
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Part {
    Touchpad,
    Keys,
    /// The candidates' strip on the keyboard.
    Candidates,
    Toggle,
    Grid(usize),
    Nothing,
}

/// Where a grid of the row stands: shown on the display the pad serves, on another, or nowhere.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Shown {
    Here,
    Elsewhere,
    Hidden,
}

struct RowGrid {
    grid: usize,
    rect: Rectangle<i32, Logical>,
    badge: Rectangle<i32, Logical>,
    cells: Vec<(Rectangle<i32, Logical>, bool)>,
    shown: Shown,
}

struct PadLayout {
    toggle: Rectangle<i32, Logical>,
    touchpad: Rectangle<i32, Logical>,
    keys: Option<Rectangle<i32, Logical>>,
    grids: Vec<RowGrid>,
}

fn relative(r: Rectangle<i32, Logical>, view: Rectangle<i32, Logical>) -> [i32; 4] {
    [
        r.loc.x - view.loc.x,
        r.loc.y - view.loc.y,
        r.size.w,
        r.size.h,
    ]
}

impl Subline {
    /// The display the pad is up on: the first touch display, while asked for, another display
    /// is there and no lock or greeter holds the input.
    pub fn input_pad_display(&self) -> Option<usize> {
        if !self.input_pad.on || self.modal().is_some() || self.displays.list.len() < 2 {
            return None;
        }
        self.touch_displays().first().copied()
    }

    /// The display the pad serves: the pointer's, else the keyboard's, else the first other one.
    pub fn input_pad_target(&self) -> Option<usize> {
        let pad = self.input_pad_display()?;
        let pointer = self
            .seat
            .get_pointer()
            .and_then(|p| self.output_at(p.current_location()))
            .and_then(|o| self.displays.index(&o));
        [pointer, self.keyboard_index()]
            .into_iter()
            .flatten()
            .find(|&i| i != pad)
            .or_else(|| (0..self.displays.list.len()).find(|&i| i != pad))
    }

    /// Up or down, as the tile or a notification's button asks.
    pub fn input_pad_set(&mut self, on: bool) {
        if self.input_pad.on == on {
            return;
        }
        tracing::info!(on, "input pad");
        self.input_pad_cancel();
        self.input_pad.on = on;
        self.input_pad.keys = true;
        self.input_pad_settle();
    }

    /// The keyboard and pointer leave the pad's display, the on-screen keyboard follows.
    pub fn input_pad_settle(&mut self) {
        if let (Some(pad), Some(to)) = (self.input_pad_display(), self.input_pad_target()) {
            if self.keyboard_index() == Some(pad) || self.current_index() == Some(pad) {
                self.focus_display(to);
            }
            let pointer = self.seat.get_pointer().map(|p| p.current_location());
            if pointer
                .and_then(|p| self.output_at(p))
                .is_some_and(|o| o == self.displays.list[pad].output)
                && let Some(view) = self.space.output_geometry(&self.displays.list[to].output)
                && let Some(global) = self.global_of(Point::from((
                    view.loc.x as f64 + view.size.w as f64 / 2.0,
                    view.loc.y as f64 + view.size.h as f64 / 2.0,
                )))
            {
                self.pointer_warp(global);
            }
        }
        self.osk_aim();
        self.relayout();
        self.request_redraw();
    }

    /// Another display came: the pad comes up by itself, or asks, as the settings say.
    pub fn input_pad_display_came(&mut self, builtin: bool) {
        if builtin
            || self.input_pad.on
            || self.touch_displays().is_empty()
            || self.displays.list.len() < 2
        {
            return;
        }
        if self.settings.flag("input_pad.auto") {
            self.input_pad_set(true);
        } else if self.settings.flag("input_pad.ask") {
            let actions = vec![("input-pad".to_owned(), tr!("input-pad-ask-yes"))];
            self.notes_post_asking(
                &tr!("input-pad-title"),
                &tr!("input-pad-ask"),
                &tr!("input-pad-ask-body"),
                actions,
                |s, _| s.input_pad_set(true),
            );
        }
    }

    /// A display went: with none left beside it, the pad goes for good.
    pub fn input_pad_display_went(&mut self) {
        if self.input_pad.on && self.displays.list.len() < 2 {
            self.input_pad_set(false);
        } else {
            self.input_pad_settle();
        }
    }

    /// Whether a finger is the pad's: one landing on its display, and every one it has. The
    /// top bar's middle and right keep their pulls, and a panel out on the pad takes the fingers as
    /// anywhere.
    pub fn input_pad_takes(&mut self, event: TouchEvent) -> bool {
        let Some(pad) = self.input_pad_display() else {
            return false;
        };
        match event {
            TouchEvent::Down { .. } => {
                if self.touched_display() != Some(pad) {
                    return false;
                }
                if self.displays.list[pad].desk.shell.panel.kind.is_some() {
                    return false;
                }
                let TouchEvent::Down { x, y, .. } = self.turned_touch(pad, event) else {
                    return true;
                };
                let Some(here) = self.here(pad) else {
                    return true;
                };
                let band = (self.top_bar_reserve() as f64)
                    .max(here.mm(self.recognizer.config.edge_mm))
                    / here.viewport.size.h as f64;
                if self.top_bar_reserve() == 0 || y > band {
                    return true;
                }
                let config = &self.recognizer.config;
                config.action_of(config.zone_at(subline_gesture::Edge::Top, x))
                    == Some(subline_gesture::EdgeAction::Zoom)
            }
            TouchEvent::Motion { slot, .. } | TouchEvent::Up { slot } => {
                self.input_pad.fingers.iter().any(|(s, _)| *s == slot)
            }
            TouchEvent::Frame => !self.input_pad.fingers.is_empty(),
            TouchEvent::Cancel => false,
        }
    }

    /// The display the touchscreen of the finger now landing lies on.
    fn touched_display(&self) -> Option<usize> {
        self.input
            .touch_device
            .as_ref()
            .and_then(|d| self.touch_display_of(d))
            .or_else(|| self.touch_displays().first().copied())
    }

    /// The pad's display when a finger on it is its top bar's or a panel's, not the pad's.
    pub fn input_pad_shell(&mut self, event: TouchEvent) -> Option<usize> {
        let (pad, touched) = (self.input_pad_display(), self.touched_display());
        let shell = &mut self.input_pad.shell;
        match event {
            TouchEvent::Down { slot, .. } => {
                let ours = pad.is_some() && touched == pad;
                if ours {
                    shell.push(slot);
                }
                ours.then_some(pad?)
            }
            TouchEvent::Motion { slot, .. } => shell.contains(&slot).then_some(pad?),
            TouchEvent::Up { slot } => {
                let had = shell.contains(&slot);
                shell.retain(|s| *s != slot);
                had.then_some(pad?)
            }
            TouchEvent::Frame => (!shell.is_empty()).then_some(pad?),
            TouchEvent::Cancel => {
                let had = !shell.is_empty();
                shell.clear();
                had.then_some(pad?)
            }
        }
    }

    fn input_pad_config(&self) -> Config {
        let s = &self.settings;
        Config {
            gain: s.number("input_pad.speed"),
            scroll: s.number("input_pad.scroll"),
            natural: s.flag("touchpad.natural_scroll"),
            tap: s.flag("touchpad.tap"),
            tap_drag: s.flag("touchpad.tap_drag"),
            tap_us: (s.number("input_pad.tap_ms") * 1000.0) as u64,
            tap_mm: s.number("input_pad.tap_mm"),
            drag_us: (s.number("input_pad.drag_ms") * 1000.0) as u64,
            scroll_mm: s.number("input_pad.scroll_mm"),
            gesture_mm: s.number("input_pad.gesture_mm"),
            swipe_share: s.number("input_pad.swipe_share"),
        }
    }

    /// A finger on the pad: the keyboard's, the row's, or the touchpad's. The display it is on
    /// never takes the keyboard or the pointer.
    pub fn input_pad_touch(&mut self, t_us: u64, event: TouchEvent) {
        let Some(pad) = self.input_pad_display() else {
            return;
        };
        let Some(here) = self.here(pad) else { return };
        if matches!(event, TouchEvent::Down { .. }) {
            self.input.touch_device = None;
        }
        let event = self.turned_touch(pad, event);
        let mm = |p: Point<f64, Logical>| {
            (
                (p.x - here.viewport.loc.x as f64) / here.mm(1.0),
                (p.y - here.viewport.loc.y as f64) / here.mm(1.0),
            )
        };
        let part_of = |s: &Self, slot: u32| {
            s.input_pad
                .fingers
                .iter()
                .find(|(f, _)| *f == slot)
                .map(|(_, p)| *p)
        };
        let config = self.input_pad_config();
        let actions = match event {
            TouchEvent::Down { slot, x, y } => {
                let at = here.at(x, y);
                let layout = self.input_pad_layout(&here);
                let part = if self.candidates_claims(&here, SurfaceId::Candidates, event) {
                    self.candidates_touch(&here, t_us, event);
                    Part::Candidates
                } else if layout.keys.is_some_and(|k| k.to_f64().contains(at))
                    && self.with_display_at(pad, |s| s.osk_claims(event))
                {
                    Part::Keys
                } else if layout.toggle.to_f64().contains(at) {
                    Part::Toggle
                } else if let Some(g) = layout.grids.iter().find(|g| g.rect.to_f64().contains(at)) {
                    Part::Grid(g.grid)
                } else if layout.touchpad.to_f64().contains(at) {
                    Part::Touchpad
                } else {
                    Part::Nothing
                };
                if matches!(part, Part::Toggle | Part::Grid(_)) {
                    self.cue(crate::feedback::Cue::Key(
                        subline_config::sound_pack::Class::Layer,
                        None,
                    ));
                }
                self.input_pad.fingers.push((slot, part));
                if part == Part::Touchpad {
                    self.input_pad.trackpad.down(slot, mm(at), t_us)
                } else {
                    Vec::new()
                }
            }
            TouchEvent::Motion { slot, x, y } => match part_of(self, slot) {
                Some(Part::Keys) => {
                    self.with_display_at(pad, |s| s.osk_touch(t_us, event));
                    Vec::new()
                }
                Some(Part::Candidates) => {
                    self.candidates_touch(&here, t_us, event);
                    Vec::new()
                }
                Some(Part::Touchpad) => {
                    self.input_pad
                        .trackpad
                        .motion(slot, mm(here.at(x, y)), t_us, &config)
                }
                _ => Vec::new(),
            },
            TouchEvent::Up { slot } => {
                let part = part_of(self, slot);
                self.input_pad.fingers.retain(|(s, _)| *s != slot);
                match part {
                    Some(Part::Keys) => {
                        self.with_display_at(pad, |s| s.osk_touch(t_us, event));
                        Vec::new()
                    }
                    Some(Part::Candidates) => {
                        self.candidates_touch(&here, t_us, event);
                        Vec::new()
                    }
                    Some(Part::Touchpad) => self.input_pad.trackpad.up(slot, t_us, &config),
                    Some(Part::Toggle) => {
                        self.input_pad.keys = !self.input_pad.keys;
                        self.osk_aim();
                        self.request_redraw();
                        Vec::new()
                    }
                    Some(Part::Grid(grid)) => {
                        self.show_grid(grid);
                        self.request_redraw();
                        Vec::new()
                    }
                    _ => Vec::new(),
                }
            }
            TouchEvent::Frame | TouchEvent::Cancel => Vec::new(),
        };
        self.input_pad_act(actions);
    }

    /// Every finger on the pad lets go.
    pub fn input_pad_cancel(&mut self) {
        if self.input_pad.fingers.iter().any(|(_, p)| *p == Part::Keys)
            && let Some(pad) = self.input_pad_display()
        {
            self.with_display_at(pad, |s| s.osk_touch(0, TouchEvent::Cancel));
        }
        let strip = |(_, part): &(u32, Part)| *part == Part::Candidates;
        if self.input_pad.fingers.iter().any(strip)
            && let Some(here) = self.input_pad_display().and_then(|pad| self.here(pad))
        {
            self.candidates_touch(&here, 0, TouchEvent::Cancel);
        }
        self.input_pad.fingers.clear();
        let actions = self.input_pad.trackpad.cancel();
        self.input_pad_act(actions);
    }

    fn input_pad_act(&mut self, actions: Vec<PadAction>) {
        let time = InputTime::from_micros(self.input_now());
        for action in actions {
            tracing::trace!(?action, "input pad");
            match action {
                PadAction::Move(dx, dy) => self.pointer_by((dx, dy).into(), (dx, dy).into(), time),
                PadAction::Button(button, pressed) => self.pointer_button(
                    button,
                    if pressed {
                        ButtonState::Pressed
                    } else {
                        ButtonState::Released
                    },
                    time,
                ),
                PadAction::Scroll(dx, dy) => {
                    let mut frame = AxisFrame::new(time).source(AxisSource::Finger);
                    for (axis, amount) in [(Axis::Horizontal, dx), (Axis::Vertical, dy)] {
                        if amount != 0.0 {
                            frame = frame.value(axis, amount);
                        }
                    }
                    self.pointer_axis(frame, (dx, dy).into());
                }
                PadAction::ScrollStop => self.pointer_axis(
                    AxisFrame::new(time)
                        .source(AxisSource::Finger)
                        .stop(Axis::Horizontal)
                        .stop(Axis::Vertical),
                    Point::default(),
                ),
                PadAction::Gesture(gesture) => match self.input_pad_target() {
                    Some(to) => self.with_display_at(to, |s| s.pad_gesture(time, gesture)),
                    None => self.pad_gesture(time, gesture),
                },
            }
        }
        if let Some(until) = self.input_pad.trackpad.deadline() {
            let _ = self.loop_handle.insert_source(
                Timer::from_duration(Duration::from_micros(self.input_pad_config().drag_us)),
                move |_, _, state| {
                    let actions = state.input_pad.trackpad.tick(until);
                    state.input_pad_act(actions);
                    TimeoutAction::Drop
                },
            );
        }
    }

    fn input_pad_layout(&self, here: &Here) -> PadLayout {
        let view = here.viewport;
        let row_y = view.loc.y + self.top_bar_reserve();
        let toggle = Rectangle::new(
            (
                view.loc.x + view.size.w - SPACE_M - TOGGLE_W,
                row_y + (ROW - TOGGLE_H) / 2,
            )
                .into(),
            (TOGGLE_W, TOGGLE_H).into(),
        );
        let keys = self.input_pad.keys.then(|| self.osk_form_in(view).1);
        let bottom = keys.map_or(view.loc.y + view.size.h, |k| k.loc.y);
        let touchpad = Rectangle::new(
            (view.loc.x + SPACE_M, row_y + ROW).into(),
            (view.size.w - 2 * SPACE_M, bottom - SPACE_M - row_y - ROW).into(),
        );
        let target = self.input_pad_target();
        let mut x = view.loc.x + SPACE_M;
        let mut grids = Vec::new();
        for grid in self.grids.numbers() {
            let layout = self.grids.get(grid);
            let badge = Rectangle::new((x, row_y + (ROW - BOX) / 2).into(), (BOX, BOX).into());
            let cells: Vec<_> = crate::top_bar::cells_at(
                x + BOX + SPACE_XS,
                row_y + (ROW - crate::top_bar::TOP_BAR_H) / 2,
                layout.grid(),
            )
            .into_iter()
            .zip(layout.cells().iter().map(|ws| !ws.windows().is_empty()))
            .collect();
            let end = cells
                .iter()
                .map(|(r, _)| r.loc.x + r.size.w)
                .max()
                .unwrap_or(badge.loc.x + BOX);
            if end > toggle.loc.x - SPACE_L {
                break;
            }
            let shown = match self.display_of_grid(grid) {
                Some(d) if Some(d) == target => Shown::Here,
                Some(d) if Some(d) != self.input_pad_display() => Shown::Elsewhere,
                _ => Shown::Hidden,
            };
            grids.push(RowGrid {
                grid,
                rect: Rectangle::new((x, row_y).into(), (end - x, ROW).into()),
                badge,
                cells,
                shown,
            });
            x = end + SPACE_L;
        }
        PadLayout {
            toggle,
            touchpad,
            keys,
            grids,
        }
    }

    pub fn input_pad_state(&self) -> Option<subline_ipc::InputPad> {
        let pad = self.input_pad_display()?;
        let here = self.here(pad)?;
        let layout = self.input_pad_layout(&here);
        let view = here.viewport;
        Some(subline_ipc::InputPad {
            output: here.output.name(),
            keys: self.input_pad.keys,
            touchpad: relative(layout.touchpad, view),
            toggle: relative(layout.toggle, view),
            grids: layout
                .grids
                .iter()
                .map(|g| (g.grid + 1, relative(g.rect, view)))
                .collect(),
        })
    }

    /// The pad on display `here`, under the keyboard.
    pub fn input_pad_elements<R>(
        &mut self,
        here: &Here,
        renderer: &mut R,
        scale: f64,
    ) -> Vec<ShellElement<R>>
    where
        R: crate::bake::Bake,
    {
        let layout = self.input_pad_layout(here);
        let toggle_text = if self.input_pad.keys {
            tr!("input-pad-hide-keys")
        } else {
            tr!("input-pad-show-keys")
        };
        let paint = &mut self.paint;
        let mut elements = Vec::new();
        for g in &layout.grids {
            let (fg, bg) = match g.shown {
                Shown::Here => (
                    role(Role::TopBarBoxTextCurrent),
                    role(Role::TopBarBoxCurrent),
                ),
                Shown::Elsewhere => (pal().white, pal().raised),
                Shown::Hidden => (pal().dim_cool, pal().card_bg),
            };
            elements.extend(crate::draw::centered(
                paint,
                renderer,
                &(g.grid + 1).to_string(),
                FONT_LABEL,
                fg,
                g.badge,
                scale,
                1.0,
            ));
            elements.extend(paint.rounded(g.badge.size, 6, bg, scale).shell(
                renderer,
                g.badge.loc,
                scale,
                1.0,
            ));
            for (rect, used) in &g.cells {
                let color = if *used {
                    role(Role::TopBarCellUsed)
                } else {
                    role(Role::TopBarBoxIdle)
                };
                elements.extend(
                    paint
                        .rounded(rect.size, 2, color, scale)
                        .shell(renderer, rect.loc, scale, 1.0),
                );
            }
        }
        elements.extend(crate::draw::pill(
            paint,
            renderer,
            &toggle_text,
            FONT_SMALL,
            pal().white,
            pal().raised,
            layout.toggle,
            scale,
            1.0,
        ));
        let t = layout.touchpad;
        if t.size.h > 0 {
            elements.extend(crate::draw::centered(
                paint,
                renderer,
                &tr!("input-pad-touchpad"),
                FONT_LABEL,
                pal().faint,
                t,
                scale,
                1.0,
            ));
            elements.extend(
                paint
                    .rounded(t.size, RADIUS, pal().card_bg, scale)
                    .shell(renderer, t.loc, scale, 1.0),
            );
        }
        elements.push(ShellElement::Solid(self.input_pad.solids.nth(
            0,
            here.viewport,
            crate::look::role_f32(Role::TopBarBg),
            scale,
            1.0,
        )));
        elements
    }
}
