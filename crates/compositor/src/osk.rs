//! The built-in on-screen keyboard (8장): drawn by the compositor, which is also the input method.

use std::{collections::HashMap, time::Instant};

use smithay::{
    backend::{
        input::{InputTime, KeyState},
        renderer::{
            ImportAll, ImportMem, Renderer,
            element::{
                Kind,
                solid::{SolidColorBuffer, SolidColorRenderElement},
            },
        },
    },
    input::keyboard::{FilterResult, Keycode},
    utils::{Logical, Point, Rectangle, SERIAL_COUNTER},
};
use subline_gesture::TouchEvent;
use subline_hangul::Automaton;
use subline_osk_layout::{Action, Form, Key, Layer, hit, layout};

use crate::{motion::Motion, render::ShellElement, state::Subline, text::Label};

const ROW_H: f64 = 54.0;
const GAP: f64 = 3.0;
/// Extra room between the lowest keys and the bottom-edge zone.
const EDGE_GAP: i32 = 6;
/// Space kept between the cursor and the keyboard when the ribbon shifts up (8장) [잠정].
const MARGIN: i32 = 12;
const FONT: f32 = 20.0;
const KEY_TEXT: [u8; 4] = [235, 235, 235, 255];
const PANEL: [f32; 4] = [0.08, 0.09, 0.10, 1.0];
const KEY: [f32; 4] = [0.22, 0.23, 0.26, 1.0];
const KEY_SPECIAL: [f32; 4] = [0.15, 0.16, 0.18, 1.0];
// evdev codes; xkb adds 8.
const KEY_BACKSPACE: u32 = 14;
const KEY_ENTER: u32 = 28;

pub struct Osk {
    layer: Layer,
    hangul: bool,
    automaton: Automaton,
    /// Called up by hand (control center); stays until put away.
    manual: bool,
    /// Swiped away; stays down until a text input is enabled again.
    dismissed: bool,
    /// Slides in and out sideways, having been called from the right edge.
    from_side: bool,
    target: f64,
    motion: Motion,
    touches: Vec<(u32, Option<Action>, Point<f64, Logical>)>,
    labels: HashMap<String, Option<Label>>,
    solids: Vec<SolidColorBuffer>,
}

impl Default for Osk {
    fn default() -> Self {
        Self {
            layer: Layer::Hangul,
            hangul: true,
            automaton: Automaton::new(),
            manual: false,
            dismissed: false,
            from_side: false,
            target: 0.0,
            motion: Motion::Still,
            touches: Vec::new(),
            labels: HashMap::new(),
            solids: Vec::new(),
        }
    }
}

impl Osk {
    /// 0 hidden, 1 fully up.
    pub fn reveal(&self, now: Instant) -> f64 {
        (self.target + self.motion.value(now)).clamp(0.0, 1.0)
    }

    pub fn is_moving(&self) -> bool {
        self.motion.is_moving()
    }

    pub fn tick(&mut self, now: Instant) -> bool {
        self.motion.tick(now, 0.001)
    }

    pub fn is_up(&self) -> bool {
        self.target > 0.5
    }
}

impl Subline {
    /// The key area. It stops short of the bottom-edge zone, which stays the shell's (2장, 4장).
    fn osk_form(&self) -> Option<(Form, Rectangle<i32, Logical>)> {
        let view = self.space.outputs().next().and_then(|o| self.space.output_geometry(o))?;
        let form = if view.size.w > view.size.h { Form::Split } else { Form::Full };
        let config = &self.recognizer.config;
        let edge = (config.edge_mm * view.size.h as f64 / config.screen_mm.1).ceil() as i32 + EDGE_GAP;
        let h = (ROW_H * 4.0).min(view.size.h as f64 * 0.45) as i32;
        let y = view.loc.y + view.size.h - edge - h;
        Some((form, Rectangle::new((view.loc.x, y).into(), (view.size.w, h).into())))
    }

    /// The panel drawn behind the keys, down to the screen's bottom edge.
    fn osk_panel(&self, keys: Rectangle<i32, Logical>) -> Rectangle<i32, Logical> {
        let view = self.space.outputs().next().and_then(|o| self.space.output_geometry(o)).unwrap_or(keys);
        let bottom = view.loc.y + view.size.h + (keys.loc.y - self.osk_form().map_or(keys.loc.y, |f| f.1.loc.y));
        Rectangle::new(keys.loc, (keys.size.w, bottom - keys.loc.y).into())
    }

    /// Where the keyboard is drawn now, sliding up from below as it appears.
    pub fn osk_rect(&self) -> Option<(Form, Rectangle<i32, Logical>)> {
        let reveal = self.osk.reveal(Instant::now());
        if reveal <= 0.0 {
            return None;
        }
        let (form, mut rect) = self.osk_form()?;
        let view = self.space.outputs().next().and_then(|o| self.space.output_geometry(o))?;
        // It comes from where it was called: the right edge, or below.
        if self.osk.from_side {
            rect.loc.x += ((1.0 - reveal) * view.size.w as f64).round() as i32;
        } else {
            let travel = view.loc.y + view.size.h - rect.loc.y;
            rect.loc.y += ((1.0 - reveal) * travel as f64).round() as i32;
        }
        Some((form, rect))
    }

    fn osk_keys(&self, form: Form, rect: Rectangle<i32, Logical>) -> Vec<Key> {
        layout(form, self.osk.layer, (rect.size.w as f64, rect.size.h as f64))
    }

    /// How far the ribbon rises so a cursor of `cursor_bottom` (logical y) clears the keyboard (8장).
    pub fn osk_shift(&self, cursor_bottom: i32) -> f64 {
        let Some((_, full)) = self.osk_form() else { return 0.0 };
        let reveal = self.osk.reveal(Instant::now());
        let limit = full.loc.y - MARGIN;
        (cursor_bottom - limit).max(0) as f64 * reveal
    }

    fn osk_aim(&mut self) {
        let wanted = (self.text_inputs.active().is_some() && !self.osk.dismissed) || self.osk.manual;
        let target = if wanted { 1.0 } else { 0.0 };
        if target != self.osk.target {
            let now = Instant::now();
            let omega = self.recognizer.config.spring_omega;
            let delta = self.osk.target - target;
            self.osk.motion.shift(delta, now, omega);
            self.osk.target = target;
        }
    }

    /// A text input was enabled or disabled (or went away).
    pub fn text_input_changed(&mut self, was: bool, now: bool) {
        if now && !was {
            self.osk.dismissed = false;
            if !self.osk.is_up() {
                self.osk.from_side = false;
            }
        }
        if !now {
            self.osk.automaton = Automaton::new();
        }
        self.osk_aim();
        self.relayout();
    }

    /// Keyboard focus moved: finish the syllable being composed where it was typed.
    pub fn text_input_focus(&mut self, surface: Option<smithay::reexports::wayland_server::protocol::wl_surface::WlSurface>) {
        if self.text_inputs.focus() != surface.as_ref() {
            let rest = self.osk.automaton.flush();
            if !rest.is_empty() {
                self.text_inputs.send(&rest, "");
            }
        }
        self.text_inputs.set_focus(surface);
        self.osk_aim();
    }

    /// `from_side`: called by the right-edge swipe, so it slides in and out sideways.
    pub fn osk_toggle_manual(&mut self, from_side: bool) {
        self.osk.from_side = from_side;
        self.osk.manual = !(self.osk.manual || self.osk.is_up());
        if !self.osk.manual {
            self.osk.dismissed = true;
        }
        self.osk_aim();
        self.relayout();
    }

    pub fn osk_claims(&mut self, event: TouchEvent) -> bool {
        match event {
            TouchEvent::Down { slot, x, y } => {
                let Some(pos) = self.denormalized(x, y) else { return false };
                let Some((form, rect)) = self.osk_rect().filter(|_| self.osk.is_up()) else { return false };
                if !rect.to_f64().contains(pos) {
                    return false;
                }
                let local = pos - rect.loc.to_f64();
                let action = hit(&self.osk_keys(form, rect), local.x, local.y).map(|k| k.action);
                self.osk.touches.push((slot, action, pos));
                true
            }
            TouchEvent::Motion { slot, .. } | TouchEvent::Up { slot } => self.osk.touches.iter().any(|t| t.0 == slot),
            TouchEvent::Frame | TouchEvent::Cancel => !self.osk.touches.is_empty(),
        }
    }

    pub fn osk_touch(&mut self, event: TouchEvent) {
        match event {
            // Swiping the keyboard down puts it away (8장).
            TouchEvent::Motion { slot, x, y } => {
                let Some(pos) = self.denormalized(x, y) else { return };
                let threshold = 4.0 * self.recognizer.config.move_threshold_mm * self.extent(subline_gesture::Axis::Vertical)
                    / self.recognizer.config.screen_mm.1;
                if let Some(t) = self.osk.touches.iter_mut().find(|t| t.0 == slot)
                    && pos.y - t.2.y > threshold
                {
                    t.1 = None;
                    self.osk.manual = false;
                    self.osk.dismissed = true;
                    self.osk.from_side = false;
                    self.osk_aim();
                    self.relayout();
                }
            }
            TouchEvent::Up { slot } => {
                let Some(i) = self.osk.touches.iter().position(|t| t.0 == slot) else { return };
                let (_, action, _) = self.osk.touches.remove(i);
                if let Some(action) = action {
                    self.osk_press(action);
                }
            }
            TouchEvent::Cancel => self.osk.touches.clear(),
            _ => {}
        }
    }

    fn osk_press(&mut self, action: Action) {
        let osk = &mut self.osk;
        let (mut commit, mut preedit) = (String::new(), None);
        let mut key = None;
        match action {
            Action::Char(c) if osk.hangul && osk.layer != Layer::Symbols => {
                let step = osk.automaton.key(c);
                commit = step.commit;
                if !step.consumed {
                    commit.push(c);
                }
                preedit = Some(step.preedit);
            }
            Action::Char(c) => {
                commit = osk.automaton.flush();
                commit.push(c);
                preedit = Some(String::new());
            }
            Action::Space => {
                commit = osk.automaton.flush() + " ";
                preedit = Some(String::new());
            }
            Action::Backspace if !osk.automaton.is_empty() => preedit = Some(osk.automaton.backspace().preedit),
            Action::Backspace => key = Some(KEY_BACKSPACE),
            Action::Enter => {
                commit = osk.automaton.flush();
                preedit = Some(String::new());
                key = Some(KEY_ENTER);
            }
            Action::Shift => {
                osk.layer = match osk.layer {
                    Layer::Hangul => Layer::HangulShift,
                    Layer::Latin => Layer::LatinShift,
                    Layer::HangulShift => Layer::Hangul,
                    Layer::LatinShift => Layer::Latin,
                    Layer::Symbols => Layer::Symbols,
                };
            }
            Action::Language => {
                commit = osk.automaton.flush();
                preedit = Some(String::new());
                osk.hangul = !osk.hangul;
                osk.layer = if osk.hangul { Layer::Hangul } else { Layer::Latin };
            }
            Action::Symbols => {
                osk.layer = match osk.layer {
                    Layer::Symbols if osk.hangul => Layer::Hangul,
                    Layer::Symbols => Layer::Latin,
                    _ => Layer::Symbols,
                };
            }
            Action::Hide => {
                osk.manual = false;
                osk.dismissed = true;
            }
        }
        // Shift lasts one key.
        if matches!(action, Action::Char(_)) {
            osk.layer = match osk.layer {
                Layer::HangulShift => Layer::Hangul,
                Layer::LatinShift => Layer::Latin,
                other => other,
            };
        }
        if let Some(preedit) = preedit {
            self.text_inputs.send(&commit, &preedit);
        }
        if let Some(code) = key {
            self.osk_key(code);
        }
        self.osk_aim();
    }

    /// Keys text-input-v3 cannot express without knowing the text (deleting is in bytes).
    fn osk_key(&mut self, evdev: u32) {
        let keyboard = self.keyboard();
        for state in [KeyState::Pressed, KeyState::Released] {
            keyboard.input::<(), _>(self, Keycode::new(evdev + 8), state, SERIAL_COUNTER.next_serial(), InputTime::now(), |_, _, _| {
                FilterResult::Forward
            });
        }
    }

    pub fn osk_elements<R>(&mut self, renderer: &mut R, scale: f64) -> Vec<ShellElement<R>>
    where
        R: Renderer + ImportAll + ImportMem,
        R::TextureId: Clone + Send + 'static,
    {
        let Some((form, rect)) = self.osk_rect() else { return Vec::new() };
        let keys = self.osk_keys(form, rect);
        let mut solids: Vec<(Rectangle<i32, Logical>, [f32; 4])> = Vec::new();
        let mut labels: Vec<(String, Point<i32, Logical>)> = Vec::new();
        for key in &keys {
            let (x, y, w, h) = key.rect;
            let r = Rectangle::new(
                (rect.loc.x + (x + GAP).round() as i32, rect.loc.y + (y + GAP).round() as i32).into(),
                (((w - 2.0 * GAP).round() as i32).max(1), ((h - 2.0 * GAP).round() as i32).max(1)).into(),
            );
            let special = !matches!(key.action, Action::Char(_) | Action::Space);
            solids.push((r, if special { KEY_SPECIAL } else { KEY }));
            if !key.label.is_empty() {
                labels.push((key.label.clone(), r.loc + Point::from((r.size.w / 2, r.size.h / 2))));
            }
        }
        solids.push((self.osk_panel(rect), PANEL));

        let mut elements = Vec::new();
        for (text, center) in labels {
            let slot = self.osk.labels.entry(text.clone()).or_default();
            self.strip.text_mut().label(slot, &text, FONT, KEY_TEXT, scale);
            let label = slot.as_ref().unwrap();
            let loc = center - Point::from((label.size.w / 2, label.size.h / 2));
            elements.extend(label.element(renderer, loc, scale).map(ShellElement::Memory));
        }
        self.osk.solids.resize_with(solids.len(), || SolidColorBuffer::new((1, 1), [0.0; 4]));
        for ((r, color), buffer) in solids.into_iter().zip(self.osk.solids.iter_mut()) {
            buffer.update(r.size, color);
            elements.push(ShellElement::Solid(SolidColorRenderElement::from_buffer(
                buffer,
                r.loc.to_physical_precise_round(scale),
                scale,
                1.0,
                Kind::Unspecified,
            )));
        }
        elements
    }
}
