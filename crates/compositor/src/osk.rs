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
    input::keyboard::{Keycode, Keysym, ModifiersState},
    utils::{Logical, Point, Rectangle},
};
use subline_gesture::TouchEvent;
use subline_hangul::Automaton;
use subline_osk_layout::{Action, Form, Key, Latch, Layer, Modifiers, code, hit, layout, us_char, us_key};

use crate::{motion::Motion, render::ShellElement, state::Subline, text::Label};

fn layer_of(action: Action) -> Layer {
    if action == Action::Function { Layer::Function } else { Layer::Symbols }
}

const ROW_H: f64 = 50.0;
const ROWS: f64 = 5.0;
const GAP: f64 = 3.0;
/// Extra room between the lowest keys and the bottom-edge zone.
const EDGE_GAP: i32 = 6;
/// Space kept between the cursor and the keyboard when the ribbon shifts up (8장) [잠정].
const MARGIN: i32 = 12;
const FONT: f32 = 20.0;
/// Words on keys (Ctrl, Tab, 한/영) are set smaller than the characters.
const WORD_FONT: f32 = 14.0;
const KEY_TEXT: [u8; 4] = [235, 235, 235, 255];
const PANEL: [f32; 4] = [0.08, 0.09, 0.10, 1.0];
const KEY: [f32; 4] = [0.22, 0.23, 0.26, 1.0];
const KEY_SPECIAL: [f32; 4] = [0.15, 0.16, 0.18, 1.0];
const KEY_LATCHED: [f32; 4] = [0.30, 0.34, 0.44, 1.0];
const KEY_LOCKED: [f32; 4] = [0.24, 0.42, 0.72, 1.0];

/// A finger on the keyboard.
struct Touch {
    slot: u32,
    start: Point<f64, Logical>,
    at: Point<f64, Logical>,
    /// Keys pressed when it landed, released when it lifts (repeating keys).
    held: Vec<u32>,
    /// Already used: a swipe, or a key handled when it landed.
    done: bool,
}

pub struct Osk {
    layer: Layer,
    hangul: bool,
    automaton: Automaton,
    mods: Modifiers,
    /// A hold layer key under a finger (8장): the layer and the finger's slot.
    hold: Option<(Layer, u32)>,
    /// A key went out while the hold layer key was down.
    hold_used: bool,
    /// 123 tapped on its own keeps the symbols up.
    symbols_locked: bool,
    /// The finger on Shift, if any; while it stays, shift lasts for every key, as on a
    /// physical board. Tapped and let go, it lasts one key.
    shift_hold: Option<u32>,
    shift_used: bool,
    /// Called up by hand (control center); stays until put away.
    manual: bool,
    /// Swiped away; stays down until a text input is enabled again.
    dismissed: bool,
    /// Slides in and out sideways, having been called from the right edge.
    from_side: bool,
    target: f64,
    motion: Motion,
    touches: Vec<Touch>,
    labels: HashMap<(String, u32), Option<Label>>,
    solids: Vec<SolidColorBuffer>,
}

impl Default for Osk {
    fn default() -> Self {
        Self {
            layer: Layer::Hangul,
            hangul: true,
            automaton: Automaton::new(),
            mods: Modifiers::default(),
            hold: None,
            hold_used: false,
            symbols_locked: false,
            shift_hold: None,
            shift_used: false,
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

    fn shifted(&self) -> bool {
        matches!(self.layer, Layer::HangulShift | Layer::LatinShift)
    }

    fn set_shift(&mut self, on: bool) {
        self.layer = match (self.layer, on) {
            (Layer::Hangul, true) => Layer::HangulShift,
            (Layer::Latin, true) => Layer::LatinShift,
            (Layer::HangulShift, false) => Layer::Hangul,
            (Layer::LatinShift, false) => Layer::Latin,
            (other, _) => other,
        };
    }

    /// A key went out: a held Shift stays, a tapped one is used up.
    fn shift_spent(&mut self) {
        if self.shift_hold.is_some() {
            self.shift_used = true;
        } else {
            self.set_shift(false);
        }
    }

    fn base_layer(&self) -> Layer {
        if self.hangul { Layer::Hangul } else { Layer::Latin }
    }

    /// The layer the keys show now: a held layer key wins, then the symbols lock.
    fn shown_layer(&self) -> Layer {
        match self.hold {
            Some((layer, _)) => layer,
            None if self.symbols_locked => Layer::Symbols,
            None => self.layer,
        }
    }
}

impl Subline {
    /// The key area. It stops short of the bottom-edge zone, which stays the shell's (2장, 4장).
    fn osk_form(&self) -> Option<(Form, Rectangle<i32, Logical>)> {
        let view = self.space.outputs().next().and_then(|o| self.space.output_geometry(o))?;
        let form = if view.size.w > view.size.h { Form::Split } else { Form::Full };
        let config = &self.recognizer.config;
        let edge = (config.edge_mm * view.size.h as f64 / config.screen_mm.1).ceil() as i32 + EDGE_GAP;
        let h = (ROW_H * ROWS).min(view.size.h as f64 * 0.45) as i32;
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
        layout(form, self.osk.shown_layer(), (rect.size.w as f64, rect.size.h as f64))
    }

    /// How far the ribbon rises so a cursor of `cursor_bottom` (logical y) clears the keyboard (8장).
    pub fn osk_shift(&self, cursor_bottom: i32) -> f64 {
        let Some((_, full)) = self.osk_form() else { return 0.0 };
        let reveal = self.osk.reveal(Instant::now());
        let limit = full.loc.y - MARGIN;
        (cursor_bottom - limit).max(0) as f64 * reveal
    }

    fn osk_aim(&mut self) {
        let wanted = (self.typing() && !self.osk.dismissed) || self.osk.manual;
        let target = if wanted { 1.0 } else { 0.0 };
        if target != self.osk.target {
            let now = Instant::now();
            let omega = self.recognizer.config.spring_omega;
            let delta = self.osk.target - target;
            self.osk.motion.shift(delta, now, omega);
            self.osk.target = target;
            if !wanted {
                self.osk_release_held();
            }
        }
    }

    fn osk_release_held(&mut self) {
        let held: Vec<u32> = self.osk.touches.iter_mut().flat_map(|t| std::mem::take(&mut t.held)).collect();
        for code in held.into_iter().rev() {
            self.osk_send(code, KeyState::Released);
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
            self.compose_flush();
        }
        self.text_inputs.set_focus(surface);
        self.osk_aim();
    }

    /// Something to type into came or went: the keyboard follows, unless put away by hand.
    pub fn osk_wake(&mut self) {
        self.osk.dismissed = false;
        self.osk_aim();
        self.relayout();
    }

    /// Brings the keyboard up wherever it was put away.
    pub fn osk_show(&mut self) {
        self.osk.dismissed = false;
        self.osk.manual = true;
        self.osk_aim();
        self.relayout();
    }

    pub fn osk_hangul(&self) -> bool {
        self.osk.hangul
    }

    /// Finishes the syllable being composed where it was typed: before focus moves, and before a
    /// click or tap that may move the cursor.
    pub fn compose_flush(&mut self) {
        let rest = self.osk.automaton.flush();
        if !rest.is_empty() {
            self.type_text(&rest, "");
        }
    }

    /// A physical key on its way to the app (8장): the OSK's Hangul state and automaton serve the
    /// physical keyboard too, by key position. Returns whether the key was taken.
    pub fn compose_key(&mut self, evdev: u32, mods: &ModifiersState, sym: Keysym) -> bool {
        if sym == Keysym::Hangul {
            self.compose_flush();
            let osk = &mut self.osk;
            osk.hangul = !osk.hangul;
            osk.layer = osk.base_layer();
            osk.symbols_locked = false;
            return true;
        }
        const MODIFIERS: [u32; 9] = [29, 42, 54, 56, 58, 97, 100, 125, 126];
        if MODIFIERS.contains(&evdev) || !self.typing() {
            return false;
        }
        let letter = us_char(evdev, mods.shift).filter(|c| c.is_ascii_alphabetic());
        match letter {
            Some(c) if self.composing() && !(mods.ctrl || mods.alt || mods.logo) => {
                let step = self.osk.automaton.key(c);
                let mut commit = step.commit;
                if !step.consumed {
                    commit.push(c);
                }
                self.type_text(&commit, &step.preedit);
                true
            }
            _ if evdev == code::BACKSPACE && !self.osk.automaton.is_empty() && !(mods.ctrl || mods.alt) => {
                let preedit = self.osk.automaton.backspace().preedit;
                self.type_text("", &preedit);
                true
            }
            _ => {
                self.compose_flush();
                false
            }
        }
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
                if self.osk_rect().filter(|_| self.osk.is_up()).is_none_or(|(_, rect)| !rect.to_f64().contains(pos)) {
                    return false;
                }
                self.osk.touches.push(Touch { slot, start: pos, at: pos, held: Vec::new(), done: false });
                self.osk_land(slot);
                true
            }
            TouchEvent::Motion { slot, .. } | TouchEvent::Up { slot } => self.osk.touches.iter().any(|t| t.slot == slot),
            TouchEvent::Frame | TouchEvent::Cancel => !self.osk.touches.is_empty(),
        }
    }

    fn osk_action_at(&self, pos: Point<f64, Logical>) -> Option<Action> {
        let (form, rect) = self.osk_rect()?;
        let local = pos - rect.loc.to_f64();
        hit(&self.osk_keys(form, rect), local.x, local.y).map(|k| k.action)
    }

    /// Repeating keys, modifiers and layer keys act when the finger lands; everything else waits
    /// for the lift (8장).
    fn osk_land(&mut self, slot: u32) {
        let Some(t) = self.osk.touches.iter().find(|t| t.slot == slot) else { return };
        let action = self.osk_action_at(t.at);
        // TODO(P6): the setting that turns key haptics off.
        if action.is_some() {
            self.haptic("key");
        }
        if action == Some(Action::Shift) {
            let osk = &mut self.osk;
            if osk.shifted() && osk.shift_hold.is_none() {
                osk.set_shift(false);
            } else {
                osk.set_shift(true);
                osk.shift_hold = Some(slot);
                osk.shift_used = false;
            }
            self.osk.touches.iter_mut().find(|t| t.slot == slot).unwrap().done = true;
            return;
        }
        if let Some(Action::Mod(_) | Action::Symbols | Action::Function) = action {
            match action {
                Some(Action::Mod(m)) => self.osk.mods.tap(m),
                Some(Action::Symbols) => self.osk.hold = Some((Layer::Symbols, slot)),
                _ => self.osk.hold = Some((Layer::Function, slot)),
            }
            if matches!(action, Some(Action::Symbols | Action::Function)) {
                self.osk.hold_used = false;
            }
            self.osk.touches.iter_mut().find(|t| t.slot == slot).unwrap().done = true;
            return;
        }
        self.osk.hold_used = true;
        let code = match action {
            Some(Action::Key(code)) => code,
            Some(Action::Backspace) if self.osk.automaton.is_empty() => code::BACKSPACE,
            Some(Action::Backspace) => {
                let preedit = self.osk.automaton.backspace().preedit;
                self.type_text("", &preedit);
                self.osk.touches.iter_mut().find(|t| t.slot == slot).unwrap().done = true;
                return;
            }
            _ => return,
        };
        self.compose_flush();
        let mut held: Vec<u32> = self.osk.mods.active().map(|m| m.evdev()).collect();
        if self.osk.shifted() {
            held.push(code::LEFTSHIFT);
        }
        held.push(code);
        self.osk.mods.used();
        self.osk.shift_spent();
        for &c in &held {
            self.osk_send(c, KeyState::Pressed);
        }
        let t = self.osk.touches.iter_mut().find(|t| t.slot == slot).unwrap();
        t.held = held;
        t.done = true;
    }

    pub fn osk_touch(&mut self, event: TouchEvent) {
        match event {
            TouchEvent::Motion { slot, x, y } => {
                let Some(pos) = self.denormalized(x, y) else { return };
                let threshold = 4.0 * self.recognizer.config.move_threshold_mm * self.extent(subline_gesture::Axis::Vertical)
                    / self.recognizer.config.screen_mm.1;
                let Some(t) = self.osk.touches.iter_mut().find(|t| t.slot == slot) else { return };
                t.at = pos;
                let (dx, dy) = (pos.x - t.start.x, pos.y - t.start.y);
                // Sideways a finger also slides to the neighboring key, so it must go further.
                let right = dx > 1.5 * threshold && dx > dy.abs();
                if t.done && t.held.is_empty() || !(dy > threshold || right) {
                    return;
                }
                t.done = true;
                let held = std::mem::take(&mut t.held);
                for code in held.into_iter().rev() {
                    self.osk_send(code, KeyState::Released);
                }
                self.osk_dismiss(right);
            }
            TouchEvent::Up { slot } => {
                let Some(i) = self.osk.touches.iter().position(|t| t.slot == slot) else { return };
                let t = self.osk.touches.remove(i);
                if self.osk.shift_hold == Some(slot) {
                    self.osk.shift_hold = None;
                    if self.osk.shift_used {
                        self.osk.set_shift(false);
                    }
                }
                if let Some((layer, s)) = self.osk.hold
                    && s == slot
                {
                    self.osk.hold = None;
                    if layer == Layer::Symbols && !self.osk.hold_used {
                        self.osk.symbols_locked = !self.osk.symbols_locked;
                    }
                }
                for &code in t.held.iter().rev() {
                    self.osk_send(code, KeyState::Released);
                }
                if !t.done
                    && let Some(action) = self.osk_action_at(t.at)
                {
                    self.osk_press(action);
                }
            }
            TouchEvent::Cancel => {
                self.osk_release_held();
                self.osk.touches.clear();
                self.osk.hold = None;
                self.osk.shift_hold = None;
            }
            _ => {}
        }
    }

    /// Swiping the keyboard down puts it away downward; swiping it right pushes it back into
    /// the right edge it is called from (8장).
    fn osk_dismiss(&mut self, right: bool) {
        let osk = &mut self.osk;
        osk.manual = false;
        osk.dismissed = true;
        osk.from_side = right;
        self.osk_aim();
        self.relayout();
    }

    fn osk_press(&mut self, action: Action) {
        let typing = self.typing();
        let composing = self.composing();
        let osk = &mut self.osk;
        let (mut commit, mut preedit) = (String::new(), None);
        let mut key = None;
        if !matches!(action, Action::Shift | Action::Language) {
            osk.hold_used = true;
        }
        match action {
            // With a modifier on, or nothing to type into, a character goes out as its key.
            Action::Char(c) if (osk.mods.any() || !typing) && us_key(c).is_some() => {
                commit = osk.automaton.flush();
                preedit = Some(String::new());
                key = us_key(c);
            }
            Action::Char(c) if composing && osk.hold.is_none() && !osk.symbols_locked && matches!(osk.layer, Layer::Hangul | Layer::HangulShift) => {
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
            Action::Space if osk.mods.any() || !typing => {
                commit = osk.automaton.flush();
                preedit = Some(String::new());
                key = Some((code::SPACE, false));
            }
            Action::Space => {
                commit = osk.automaton.flush() + " ";
                preedit = Some(String::new());
            }
            Action::Backspace | Action::Key(_) | Action::Mod(_) | Action::Symbols | Action::Function | Action::Shift => {}
            Action::Enter => {
                commit = osk.automaton.flush();
                preedit = Some(String::new());
                key = Some((code::ENTER, false));
            }
            Action::Language => {
                commit = osk.automaton.flush();
                preedit = Some(String::new());
                osk.hangul = !osk.hangul;
                osk.layer = osk.base_layer();
                osk.symbols_locked = false;
            }
        }
        if matches!(action, Action::Char(_)) {
            osk.shift_spent();
        }
        if let Some(preedit) = preedit {
            self.type_text(&commit, &preedit);
        }
        if let Some((code, shift)) = key {
            self.osk_tap_key(code, shift);
        }
        self.osk_aim();
    }

    /// One key with the latched and locked modifiers around it.
    fn osk_tap_key(&mut self, code: u32, shift: bool) {
        let mut keys: Vec<u32> = self.osk.mods.active().map(|m| m.evdev()).collect();
        if shift || self.osk.shifted() {
            keys.push(code::LEFTSHIFT);
        }
        keys.push(code);
        self.osk.mods.used();
        self.osk.shift_spent();
        for &c in &keys {
            self.osk_send(c, KeyState::Pressed);
        }
        for &c in keys.iter().rev() {
            self.osk_send(c, KeyState::Released);
        }
    }

    fn osk_send(&mut self, evdev: u32, state: KeyState) {
        tracing::debug!(evdev, ?state, "osk key");
        let time = self.start_time.elapsed().as_micros() as u64;
        self.key_input(Keycode::new(evdev + 8), state, InputTime::from_micros(time), false);
    }

    pub fn osk_elements<R>(&mut self, renderer: &mut R, scale: f64) -> Vec<ShellElement<R>>
    where
        R: Renderer + ImportAll + ImportMem,
        R::TextureId: Clone + Send + 'static,
    {
        let Some((form, rect)) = self.osk_rect() else { return Vec::new() };
        let keys = self.osk_keys(form, rect);
        let mut solids: Vec<(Rectangle<i32, Logical>, [f32; 4])> = Vec::new();
        let mut labels: Vec<(String, f32, Point<i32, Logical>)> = Vec::new();
        for key in &keys {
            let (x, y, w, h) = key.rect;
            let r = Rectangle::new(
                (rect.loc.x + (x + GAP).round() as i32, rect.loc.y + (y + GAP).round() as i32).into(),
                (((w - 2.0 * GAP).round() as i32).max(1), ((h - 2.0 * GAP).round() as i32).max(1)).into(),
            );
            let osk = &self.osk;
            let latch = match key.action {
                Action::Mod(m) => osk.mods.get(m),
                Action::Symbols if osk.symbols_locked => Latch::Locked,
                Action::Symbols | Action::Function if osk.hold.map(|h| h.0) == Some(layer_of(key.action)) => Latch::Latched,
                Action::Shift if osk.shifted() => Latch::Latched,
                _ => Latch::Off,
            };
            let color = match (key.action, latch) {
                (_, Latch::Latched) => KEY_LATCHED,
                (_, Latch::Locked) => KEY_LOCKED,
                (Action::Char(_) | Action::Space, _) => KEY,
                _ => KEY_SPECIAL,
            };
            solids.push((r, color));
            if !key.label.is_empty() {
                // Words like PgUp shrink to fit their key; a glyph is about 0.6 em wide.
                let fit = 0.85 * r.size.w as f32 / (0.6 * key.label.chars().count() as f32);
                let base = if key.label.chars().count() > 1 { WORD_FONT } else { FONT };
                labels.push((key.label.clone(), base.min(fit).floor(), r.loc + Point::from((r.size.w / 2, r.size.h / 2))));
            }
        }
        solids.push((self.osk_panel(rect), PANEL));

        let mut elements = Vec::new();
        for (text, font, center) in labels {
            let slot = self.osk.labels.entry((text.clone(), font as u32)).or_default();
            self.strip.text_mut().label(slot, &text, font, KEY_TEXT, scale);
            let label = slot.as_ref().unwrap();
            let loc = center - Point::from((label.size.w / 2, label.size.h / 2));
            elements.extend(label.element(renderer, loc, scale, 1.0).map(ShellElement::Memory));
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
