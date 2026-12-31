//! What a finger or a key on the keyboard does: landing on a key, its repeat and long press, popups, and typing.

use super::*;
use crate::languages::{Languages, Press};
use smithay::input::keyboard::Keysym;

/// Whether a key only changes what the others do: Ctrl, Shift, Alt, Caps Lock, Super. By what the
/// layout makes of it, and by its place (evdev) where it makes nothing.
pub fn is_modifier(evdev: u32, sym: Keysym) -> bool {
    match sym {
        Keysym::NoSymbol => matches!(evdev, 29 | 42 | 54 | 56 | 58 | 97 | 100 | 125 | 126),
        sym => sym.is_modifier_key(),
    }
}

impl Subline {
    /// What the keyboard keeps of display `output`'s bottom, from its top down, while windows make
    /// room by resizing (`keyboard.adjust`): only while it is up there for an app, not for a
    /// shell field nor behind the lock.
    pub fn osk_room_of(&self, output: &smithay::output::Output) -> i32 {
        if self
            .settings
            .chosen::<subline_config::KeyboardAdjust>("keyboard.adjust")
            != subline_config::KeyboardAdjust::Resize
            || !self.osk.is_up()
            || self.lock.locked()
            || self.field.as_ref().is_some_and(|f| !f.purpose.in_panel())
        {
            return 0;
        }
        let Some(i) = self.osk_shown() else { return 0 };
        if &self.displays.list[i].output != output {
            return 0;
        }
        let (Some(view), Some(top)) = (self.space.output_geometry(output), self.osk_top()) else {
            return 0;
        };
        (view.loc.y + view.size.h - top).max(0)
    }

    /// Whether `pos` is on the keyboard, up.
    pub fn osk_under(&self, pos: Point<f64, Logical>) -> bool {
        self.osk.is_up()
            && self
                .osk_rect()
                .is_some_and(|(_, rect)| rect.to_f64().contains(pos))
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
        let outer = self.osk_event_begin();
        let claimed = self.osk_claimed(event);
        self.osk_event_end(outer);
        claimed
    }

    fn osk_claimed(&mut self, event: TouchEvent) -> bool {
        match event {
            TouchEvent::Down { slot, x, y } => {
                let Some(pos) = self.denormalized(x, y) else {
                    return false;
                };
                let window_us = self.recognizer.config.velocity_window_us;
                // An open menu takes every touch: its rows, or a tap anywhere to close it.
                if self.osk.menu.is_open() {
                    let now = Instant::now();
                    self.osk.touches.push(Touch {
                        track: TouchTrack::new(slot, pos, window_us),
                        since: now,
                        held: Vec::new(),
                        done: true,
                        swiped: false,
                        away: None,
                        popup: None,
                        flick: None,
                        menu: Some(false),
                    });
                    self.osk_menu_touch(pos);
                    return true;
                }
                if !self.osk_under(pos) {
                    return false;
                }
                self.osk.touches.push(Touch {
                    track: TouchTrack::new(slot, pos, window_us),
                    since: Instant::now(),
                    held: Vec::new(),
                    done: false,
                    swiped: false,
                    away: None,
                    popup: None,
                    flick: None,
                    menu: None,
                });
                if self.osk.cursor.is_some() {
                    self.osk_cursor_select(slot);
                } else {
                    self.osk_land(slot);
                }
                true
            }
            TouchEvent::Motion { slot, .. } | TouchEvent::Up { slot } => {
                self.osk.touches.iter().any(|t| t.track.slot == slot)
            }
            TouchEvent::Frame | TouchEvent::Cancel => !self.osk.touches.is_empty(),
        }
    }

    pub(super) fn osk_key_at(&self, pos: Point<f64, Logical>) -> Option<Key> {
        let (form, rect) = self.osk_rect()?;
        let area = self.osk_key_area(rect);
        let local = pos - area.loc.to_f64();
        hit(&self.osk_keys(form, area), local.x, local.y).cloned()
    }

    /// Repeating keys, modifiers and layer keys act when the finger lands; everything else waits
    /// for the lift.
    pub(super) fn osk_land(&mut self, slot: u32) {
        let Some(t) = self.osk.touches.iter().find(|t| t.track.slot == slot) else {
            return;
        };
        let (since, at) = (t.since, t.track.last);
        self.osk_shader_press(at);
        let key = self.osk_key_at(at);
        let action = key.as_ref().map(|k| k.action.clone());
        if let Some(key) = &key {
            let cue = match self.languages_secret() {
                // A password's keys are not told apart by their sound.
                true if matches!(
                    key.action,
                    Action::Type(_) | Action::CycleKana | Action::Space
                ) =>
                {
                    crate::feedback::Cue::Key(Class::Letter, None)
                }
                true => crate::feedback::Cue::Key(class_of(&key.action), None),
                false => crate::feedback::Cue::Key(class_of(&key.action), key_id(key)),
            };
            self.cue_felt(cue, slot != POINTER_SLOT);
        }
        if action == Some(Action::Shift) {
            self.osk.board.shift_tap(slot);
            self.osk.touch(slot).done = true;
            return;
        }
        if let Some(key) = key.filter(|k| !k.flick.is_empty()) {
            self.osk.board.hold_used = true;
            self.osk.touch(slot).flick = Some(Flick { key, picked: 0 });
            return;
        }
        if let Some(Action::Mod(_) | Action::Symbols | Action::Function) = action {
            match action {
                Some(Action::Mod(m)) => {
                    self.osk.board.mods.tap(m);
                    // Latched on the function page, it is for a letter: the letters come back.
                    if self.osk.board.locked == Some(Layer::Function)
                        && self.osk.board.mods.get(m) == Latch::Latched
                    {
                        self.osk.board.locked = None;
                    }
                }
                Some(Action::Symbols) => self.osk.board.hold = Some((Layer::Symbols, slot)),
                _ => self.osk.board.hold = Some((Layer::Function, slot)),
            }
            if matches!(action, Some(Action::Symbols | Action::Function)) {
                self.osk.board.hold_used = false;
            }
            self.osk.touch(slot).done = true;
            return;
        }
        if matches!(
            action,
            Some(Action::Language | Action::Page(None) | Action::Type(_) | Action::Space)
        ) {
            crate::touch::LongPress::arm(
                &self.loop_handle,
                OSK_LONG_PRESS,
                (slot, since),
                |state, _, (slot, since)| state.osk_long_press(slot, since),
            );
        }
        self.osk.board.hold_used = true;
        let code = match action {
            Some(Action::Key(code)) => code,
            Some(Action::Backspace) => code::BACKSPACE,
            _ => return,
        };
        let press = Press {
            shortcut: self.osk.board.mods.any(),
            ..self.languages.press_at(code, self.osk.board.shifted())
        };
        if self.compose(&press) {
            self.osk.touch(slot).done = true;
            if code == code::BACKSPACE {
                self.osk_compose_repeat(slot, since);
            }
            return;
        }
        let mut held: Vec<u32> = self.osk.board.mods.active().map(|m| m.evdev()).collect();
        if self.osk.board.shifted() {
            held.push(code::LEFTSHIFT);
        }
        held.push(code);
        self.osk.board.mods.used();
        self.osk.board.shift_spent();
        for &c in &held {
            self.osk_send(c, KeyState::Pressed);
        }
        let t = self.osk.touch(slot);
        t.held = held;
        t.done = true;
    }

    /// ⌫ held over a syllable being composed: the app cannot repeat what it has not been sent,
    /// so the keyboard takes the syllable apart at the key repeat pace, then keeps deleting.
    pub(super) fn osk_compose_repeat(&mut self, slot: u32, since: Instant) {
        let delay = Duration::from_millis(self.settings.number("keyboard.repeat_delay_ms") as u64);
        let every =
            Duration::from_secs_f64(1.0 / self.settings.number("keyboard.repeat_rate").max(1.0));
        let _ = self
            .loop_handle
            .insert_source(Timer::from_duration(delay), move |_, _, state| {
                if !state
                    .osk
                    .touches
                    .iter()
                    .any(|t| t.track.slot == slot && t.since == since && !t.swiped)
                    || !state.osk.is_up()
                {
                    return TimeoutAction::Drop;
                }
                let press = state.languages.press_at(code::BACKSPACE, false);
                if !state.compose(&press) {
                    state.osk_send(code::BACKSPACE, KeyState::Pressed);
                    state.osk_send(code::BACKSPACE, KeyState::Released);
                }
                state.request_redraw();
                TimeoutAction::ToDuration(every)
            });
    }

    /// The key must still be under the finger that landed on it at `since`.
    pub(super) fn osk_long_press(&mut self, slot: u32, since: Instant) {
        let Some((form, rect)) = self.osk_rect() else {
            return;
        };
        let Some(t) = self
            .osk
            .touches
            .iter()
            .find(|t| t.track.slot == slot && t.since == since)
        else {
            return;
        };
        if t.done || t.popup.is_some() {
            return;
        }
        let (Some(landed), Some(now)) = (
            self.osk_key_at(t.track.start),
            self.osk_key_at(t.track.last),
        ) else {
            return;
        };
        if landed.rect != now.rect {
            return;
        }
        if landed.action == Action::Space {
            self.osk_cursor_start(slot, t.track.last);
            return;
        }
        if matches!(landed.action, Action::Language | Action::Page(None)) {
            if self.osk_menu_open(landed.rect, slot != POINTER_SLOT) {
                self.osk.touch(slot).done = true;
                self.osk.touch(slot).menu = Some(true);
            }
            return;
        }
        let width = rect.size.w as f64;
        // Without the short ways a language's own letters still come.
        let shortcuts = self.settings.flag("keyboard.long_press");
        let layer = self.osk.board.shown_layer();
        let cells = self
            .osk_shown_keys(form, self.osk_key_area(rect))
            .alternates(layer, &landed, shortcuts);
        if cells.is_empty() {
            return;
        }
        let popup = popup_rect(landed.rect, cells.len(), width);
        let t = self
            .osk
            .touches
            .iter_mut()
            .find(|t| t.track.slot == slot)
            .unwrap();
        t.popup = Some(Popup {
            cells,
            rect: popup,
            picked: Some(0),
        });
        self.cue_felt(
            crate::feedback::Cue::Key(Class::Letter, None),
            slot != POINTER_SLOT,
        );
        self.request_redraw();
    }

    pub fn osk_touch(&mut self, t_us: u64, event: TouchEvent) {
        let outer = self.osk_event_begin();
        self.osk_touched(t_us, event);
        self.osk_event_end(outer);
    }

    fn osk_touched(&mut self, t_us: u64, event: TouchEvent) {
        match event {
            TouchEvent::Motion { slot, x, y } => {
                let Some(pos) = self.denormalized(x, y) else {
                    return;
                };
                if self.osk.cursor.is_some() {
                    self.osk_cursor_move(slot, pos);
                    return;
                }
                let threshold = self.mm(4.0 * self.recognizer.config.move_threshold_mm);
                let origin = self
                    .osk_rect()
                    .map_or(Point::default(), |(_, r)| self.osk_key_area(r).loc.to_f64());
                let travel = self.osk_travel();
                let pad = self.input_pad_display().is_some();
                let window_us = self.recognizer.config.velocity_window_us;
                let reveal = self.osk.reveal(Instant::now());
                let Some(t) = self.osk.touches.iter_mut().find(|t| t.track.slot == slot) else {
                    return;
                };
                t.track.last = pos;
                if t.menu.is_some() {
                    self.osk_menu_touch(pos);
                    return;
                }
                if let Some(popup) = &mut t.popup {
                    let local = pos - origin;
                    popup.picked = popup_pick(popup, local.x);
                    return;
                }
                if let Some(flick) = &mut t.flick {
                    flick.picked = flick_pick(pos - t.track.start, FLICK * flick.key.rect.3);
                    return;
                }
                if let Some(away) = &mut t.away {
                    let (right, gone) = (
                        away.right,
                        if away.right {
                            (pos.x - away.from.x) / travel.0
                        } else {
                            (pos.y - away.from.y) / travel.1
                        },
                    );
                    let value = (away.reveal - gone).clamp(0.0, away.reveal);
                    away.speed.push(t_us, value);
                    self.osk_hold(value, right);
                    return;
                }
                let (dx, dy) = (pos.x - t.track.start.x, pos.y - t.track.start.y);
                // Sideways a finger also slides to the neighboring key, so it must go further.
                let right = dx > 1.5 * threshold && dx > dy.abs();
                if t.done && t.held.is_empty() || !(dy > threshold || right) {
                    return;
                }
                t.done = true;
                t.swiped = true;
                let held = std::mem::take(&mut t.held);
                if !pad {
                    let mut speed = VelocityTracker::new(window_us);
                    speed.push(t_us, reveal);
                    t.away = Some(Away {
                        right,
                        from: pos,
                        reveal,
                        speed,
                    });
                }
                for code in held.into_iter().rev() {
                    self.osk_send(code, KeyState::Released);
                }
                if pad {
                    self.osk_dismiss(right);
                } else {
                    self.osk_hold(reveal, right);
                }
            }
            TouchEvent::Up { slot } => {
                let Some(i) = self.osk.touches.iter().position(|t| t.track.slot == slot) else {
                    return;
                };
                let t = self.osk.touches.remove(i);
                if self.osk.cursor.as_ref().is_some_and(|c| c.slot == slot) {
                    self.osk.cursor = None;
                    self.request_redraw();
                    return;
                }
                if let Some(opener) = t.menu {
                    self.osk_menu_lift(t.track.last, opener);
                    return;
                }
                self.osk.board.shift_lift(slot);
                if let Some((layer, s)) = self.osk.board.hold
                    && s == slot
                {
                    self.osk.board.hold = None;
                    if layer == Layer::Symbols && !self.osk.board.hold_used {
                        self.osk.board.toggle_symbols();
                    }
                }
                for &code in t.held.iter().rev() {
                    self.osk_send(code, KeyState::Released);
                }
                if let Some(away) = &t.away {
                    let velocity = away.speed.velocity();
                    let config = &self.recognizer.config;
                    let value = self.osk.reveal(Instant::now());
                    if subline_gesture::projected(value, velocity, config.projection_decel_s)
                        <= config.commit_fraction
                    {
                        self.osk_dismiss(away.right);
                    }
                    self.osk_let_go(velocity);
                    return;
                }
                let key = (!t.swiped)
                    .then(|| self.osk_key_at(t.pressed_at()))
                    .flatten();
                let mut preview = None;
                if let Some(popup) = &t.popup {
                    if let Some(i) = popup.picked {
                        preview = Some((
                            popup.cells[i].label.clone(),
                            popup_cell(popup, i),
                            self.osk_color(Role::OskPreviewPicked),
                        ));
                        self.osk_press(&popup.cells[i].action);
                    }
                } else if let Some(flick) = &t.flick {
                    if !t.done
                        && let Some(picked) = flick.key.flick.get(flick.picked)
                    {
                        self.osk_press(&picked.action);
                    }
                } else if !t.done
                    && let Some(key) = &key
                {
                    if matches!(key.action, Action::Type(_))
                        && self.settings.flag("keyboard.preview")
                    {
                        preview = Some((
                            key.label.clone(),
                            preview_rect(key.rect, self.osk_width()),
                            self.osk_color(Role::OskPreview),
                        ));
                    }
                    self.osk_press(&key.action);
                }
                if let Some(key) = key {
                    self.osk.fades.push(Fade {
                        key: key.rect,
                        preview,
                        at: Instant::now(),
                    });
                }
            }
            TouchEvent::Cancel => {
                self.osk_release_held();
                let away = self.osk.touches.iter().any(|t| t.away.is_some());
                self.osk.touches.clear();
                if away {
                    self.osk_let_go(0.0);
                }
                self.osk.board.hold = None;
                self.osk.board.shift_hold = None;
            }
            _ => {}
        }
    }

    /// How far the keyboard goes to be away: to the right, and down.
    pub(super) fn osk_travel(&self) -> (f64, f64) {
        let view = self.osk_view().unwrap_or_default();
        let top = self.osk_form().map_or(view.loc.y, |(_, r)| r.loc.y);
        (
            view.size.w.max(1) as f64,
            (view.loc.y + view.size.h - top).max(1) as f64,
        )
    }

    pub(super) fn osk_width(&self) -> f64 {
        self.osk_form().map_or(0.0, |(_, r)| r.size.w as f64)
    }

    /// Swiping the keyboard down puts it away downward; swiping it right pushes it back into
    /// the right edge it is called from.
    pub(super) fn osk_dismiss(&mut self, right: bool) {
        if self.input_pad_display().is_some() {
            self.input_pad.keys = false;
            self.osk_aim();
            self.request_redraw();
            return;
        }
        let osk = &mut self.osk;
        osk.manual = false;
        osk.dismissed = true;
        osk.from_side = right;
        self.osk_aim();
        self.relayout();
    }

    pub(crate) fn osk_press(&mut self, action: &Action) {
        let outer = self.osk_event_begin();
        self.osk_pressed(action);
        self.osk_event_end(outer);
    }

    fn osk_pressed(&mut self, action: &Action) {
        if *action == Action::Language {
            // Where the letters go out as keys, only what the layout types.
            if self.osk.board.keys_only || self.languages_secret() {
                self.languages_next_layout();
            } else {
                self.osk_language_go(self.languages.next());
            }
            return;
        }
        // The outside input method composes from keys: characters go to it as their keys.
        let external = self.text_owner() == crate::input::TextOwner::External;
        let typing = self.typing() && !external;
        let board = &mut self.osk.board;
        let (shift, held) = (board.shifted(), board.mods.any());
        if *action != Action::Shift {
            board.hold_used = true;
        }
        match action {
            // With a modifier on, or nothing to type into, a character goes out as its key.
            Action::Type(Typed {
                stroke: Some(stroke),
                ..
            }) if held || !typing => {
                // The outside one goes on composing with the key.
                if !external {
                    self.compose_flush();
                }
                self.osk_tap_key(Stroke {
                    shift: stroke.shift || held && shift,
                    ..*stroke
                });
            }
            Action::Type(typed) => {
                let (press, text) = self.osk_typed(typed);
                if !self.compose(&press) {
                    self.type_text(&text, "");
                }
                self.osk.board.shift_spent();
            }
            Action::CycleKana => self.engine_cycle_kana(),
            Action::Space | Action::Enter => {
                let space = *action == Action::Space;
                let code = if space { code::SPACE } else { code::ENTER };
                let press = Press {
                    shortcut: held,
                    ..self.languages.press_at(code, shift)
                };
                if !self.compose(&press) {
                    if space && typing && !held {
                        self.type_text(" ", "");
                    } else {
                        self.osk_tap_key(Stroke {
                            shift,
                            ..Stroke::plain(code)
                        });
                    }
                }
            }
            Action::Page(page) => board.locked = *page,
            Action::Backspace
            | Action::Key(_)
            | Action::Mod(_)
            | Action::Symbols
            | Action::Function
            | Action::Language
            | Action::Shift => {}
        }
        self.osk_aim();
    }

    /// A character key as a press, and the text it types where nothing composes.
    fn osk_typed(&self, typed: &Typed) -> (Press, String) {
        // A board's own letters are what they show, wherever they are; one made from the keymap
        // has the keymap's keys.
        let keymaps = *self.osk.board.letters.id() == BoardId::Keymap;
        match (&typed.gives, typed.stroke) {
            (Gives::Us(c), _) => {
                let Some((code, shift)) = us_key(*c) else {
                    return (Languages::press_of(&c.to_string(), None), c.to_string());
                };
                let there = self
                    .osk
                    .board
                    .letters
                    .keymap()
                    .text(code, usize::from(shift));
                let text = there.map_or_else(|| c.to_string(), str::to_owned);
                (self.languages.press_at(code, shift), text)
            }
            (Gives::Dead(text), Some(stroke)) => (
                self.languages.press_at(stroke.code, stroke.shift),
                text.clone(),
            ),
            (Gives::Text(text) | Gives::Dead(text), stroke) => {
                let at = stroke.filter(|_| keymaps);
                (Languages::press_of(text, at), text.clone())
            }
        }
    }

    /// To language `to`, picked on the keyboard; an outside input method gets the key for it.
    pub(super) fn osk_language_go(&mut self, to: usize) {
        self.languages_go(to);
        if self.text_owner() == crate::input::TextOwner::External {
            self.osk_tap_key(KEY_HANGEUL);
        }
        self.osk_aim();
    }

    pub(super) fn osk_tap_key(&mut self, stroke: Stroke) {
        self.hanja_forget();
        let board = &self.osk.board;
        let mut keys: Vec<u32> = board.mods.active().map(|m| m.evdev()).collect();
        if stroke.shift {
            keys.push(code::LEFTSHIFT);
        }
        if stroke.level3 {
            keys.extend(board.letters.keymap().level3());
        }
        keys.push(stroke.code);
        self.osk.board.mods.used();
        self.osk.board.shift_spent();
        for &c in &keys {
            self.osk_send(c, KeyState::Pressed);
        }
        for &c in keys.iter().rev() {
            self.osk_send(c, KeyState::Released);
        }
    }

    pub(crate) fn osk_send(&mut self, evdev: u32, state: KeyState) {
        self.key_input(
            Keycode::new(evdev + 8),
            state,
            InputTime::from_micros(self.input_now()),
            false,
        );
    }
}
