use smithay::{
    backend::input::{Event, InputBackend, InputTime, KeyState, KeyboardKeyEvent},
    input::keyboard::{FilterResult, Keycode, Keysym, ModifiersState},
    reexports::calloop::timer::{TimeoutAction, Timer},
    utils::SERIAL_COUNTER,
};
use std::time::Duration;

use subline_ipc::View;

use crate::{
    action::{Action, Bound, ModKey, lookup},
    state::Subline,
};

pub struct Keys {
    /// Pressed keys the shell took, whose release must not reach an app.
    pub suppressed: Vec<u32>,
    /// Pressed keys the input method's grab took, whose release goes there too.
    pub grabbed: Vec<u32>,
    /// A key the shell itself takes (a shell field, Hangul composition), repeated while held;
    /// apps repeat their own keys.
    pub repeat: Option<KeyRepeat>,
    pub mod_key: ModKey,
    pub bindings: Vec<crate::action::Binding>,
    /// The xkb layout, variant and options the keymap was last made with.
    xkb: [&'static str; 3],
}

impl Default for Keys {
    fn default() -> Self {
        Self { suppressed: Vec::new(), grabbed: Vec::new(), repeat: None, mod_key: ModKey::Super, bindings: crate::action::bindings(&[]).0, xkb: XKB_START }
    }
}

impl Keys {
    /// The grab went away with keys held in it: their releases go to the app, which may have
    /// had the presses given back (fcitx5 gives back no release for a modifier when it lets go).
    pub fn grab_lost(&mut self) {
        self.grabbed.clear();
    }

    /// The session went to another VT, which may keep the releases of the keys held: one left
    /// suppressed would swallow the release of the next press an app gets.
    pub fn lost(&mut self) {
        self.suppressed.clear();
        self.grabbed.clear();
        self.repeat = None;
    }
}

/// Who takes the keys no shortcut took, decided for each key in one place (`text_owner`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TextOwner {
    /// A shell field (home search, the greeter's password): every key, composed by the built-in
    /// Hangul automaton, for the input method cannot reach the shell.
    Field,
    /// The input-method-v2 client, active and holding the keyboard grab.
    External,
    /// The built-in Hangul composition (physical keys by position, and the OSK), into the
    /// app's text input; keys it does not compose go on to the app.
    Builtin,
    /// No one composes: the outside input method owns text input but is not taking keys now.
    App,
}

#[derive(Debug, Clone, Copy)]
pub struct KeyRepeat {
    code: u32,
    mods: ModifiersState,
    sym: Keysym,
    started: u64,
}

/// The keymap the seat's keyboard starts with: `keyboard.xkb_*`'s defaults.
pub const XKB_START: [&str; 3] = ["", "", "korean:ralt_hangul"];

fn repeats(sym: Keysym) -> bool {
    !matches!(sym, Keysym::Return | Keysym::KP_Enter | Keysym::Escape | Keysym::Tab | Keysym::ISO_Left_Tab | Keysym::Hangul)
}

impl Subline {
    /// `woke`: the screen was off; the key that turned it on goes nowhere.
    pub(super) fn on_key<I: InputBackend>(&mut self, event: I::KeyboardKeyEvent, woke: bool) {
        let pressed = event.state() == KeyState::Pressed;
        if self.device_key(event.key_code().raw().saturating_sub(8), pressed) {
            return;
        }
        if woke || self.power.display_off {
            return;
        }
        self.key_input(event.key_code(), event.state(), event.time(), true);
    }

    /// A new keymap from `keyboard.xkb_*` when they changed; one xkb cannot make leaves the old.
    pub fn keyboard_layout_apply(&mut self) {
        let s = &self.settings;
        let xkb = [s.text("keyboard.xkb_layout"), s.text("keyboard.xkb_variant"), s.text("keyboard.xkb_options")];
        if xkb == self.keys.xkb {
            return;
        }
        let [layout, variant, options] = xkb;
        let config = smithay::input::keyboard::XkbConfig { layout, variant, options: (!options.is_empty()).then(|| options.to_owned()), ..Default::default() };
        let keyboard = self.keyboard();
        match keyboard.set_xkb_config(self, config) {
            Ok(()) => {
                tracing::info!(layout, variant, options, "keymap");
                self.osk_follow_keymap(layout, variant, options);
                self.keys.xkb = xkb;
            }
            Err(err) => tracing::warn!(layout, variant, options, ?err, "keymap: xkb could not make it; the one before stays"),
        }
    }

    pub fn text_owner(&self) -> TextOwner {
        if self.field.is_some() {
            TextOwner::Field
        } else if !self.input_method_external() {
            TextOwner::Builtin
        } else if self.input_method.grabbing() {
            TextOwner::External
        } else {
            TextOwner::App
        }
    }

    /// The one key path. A release goes where its press went. A press: the system's keys (VT
    /// switch, Ctrl+Alt+Backspace unless locked, Ctrl+Alt+Shift+Esc), Esc during a drag, shortcuts, apps' global
    /// shortcuts, the open panel,
    /// Esc in the overview, the arrows and Enter on home, then who owns text input (`text_owner`): a shell field, a search
    /// typed on home, the input method's grab, the built-in composition; the rest to the app. `compose` is false for the keys the
    /// OSK sends, which composes on its own and never starts a search.
    pub fn key_input(&mut self, keycode: Keycode, key_state: KeyState, time: InputTime, compose: bool) {
        let code = keycode.raw();
        let pressed = key_state == KeyState::Pressed;
        let millis = time.millis();
        let action = self.keyboard().input(
            self,
            keycode,
            key_state,
            SERIAL_COUNTER.next_serial(),
            time,
            |state, mods, keysym| {
                tracing::trace!(code, pressed, sym = ?keysym.modified_sym(), ?mods, "key");
                if !pressed {
                    state.switcher_released(mods);
                    state.app_shortcut_released(code, millis);
                    if state.keys.repeat.is_some_and(|r| r.code == code) {
                        state.keys.repeat = None;
                    }
                    if let Some(i) = state.keys.grabbed.iter().position(|&k| k == code) {
                        state.keys.grabbed.swap_remove(i);
                        state.input_method_key(code, false, mods, millis);
                        return FilterResult::Intercept(None);
                    }
                    let Some(i) = state.keys.suppressed.iter().position(|&k| k == code) else {
                        return FilterResult::Forward;
                    };
                    state.keys.suppressed.swap_remove(i);
                    state.panel_key_up(keysym.modified_sym());
                    return FilterResult::Intercept(None);
                }
                // As with xkb's own repeat, a new key stops the one repeating.
                state.keys.repeat = None;
                let sym = keysym.modified_sym();
                if let raw @ 0x1008fe01..=0x1008fe0c = sym.raw() {
                    state.vt_request = Some((raw - 0x1008fe00) as i32);
                    state.keys.suppressed.push(code);
                    return FilterResult::Intercept(None);
                }
                // The way out of a session on the device, with or without ssh: not past a lock, but
                // out of one whose client died and left the screen black.
                if mods.ctrl && mods.alt && sym == smithay::input::keyboard::Keysym::BackSpace && !state.lock_held() {
                    state.loop_signal.stop();
                    return FilterResult::Intercept(None);
                }
                // The way back from a shader that leaves the screen unreadable, locked or not.
                if mods.ctrl && mods.alt && mods.shift && sym == Keysym::Escape {
                    state.shader_toggle();
                    state.keys.suppressed.push(code);
                    return FilterResult::Intercept(None);
                }
                if sym == Keysym::Escape && state.dnd.is_some() {
                    state.dnd_cancel();
                    state.keys.suppressed.push(code);
                    return FilterResult::Intercept(None);
                }
                let owner = state.keyboard_owner();
                if let crate::keyboard_focus::KeyboardOwner::Lock(_) = owner {
                    state.switcher_cancel();
                    if state.lock.holder == crate::lock::Holder::Client {
                        return FilterResult::Forward;
                    }
                    state.lock_key(code.saturating_sub(8), mods, sym);
                    state.keys.suppressed.push(code);
                    return FilterResult::Intercept(None);
                }
                if state.desk().shell.view == View::Ribbon
                    && let crate::keyboard_focus::KeyboardOwner::Window(Some(s)) | crate::keyboard_focus::KeyboardOwner::Layer(s) | crate::keyboard_focus::KeyboardOwner::Clicked(s) = &owner
                    && state.shortcuts_inhibited(s)
                {
                    return FilterResult::Forward;
                }
                let unshifted = keysym.raw_latin_sym_or_raw_current_sym().unwrap_or(sym);
                let found = lookup(&state.keys.bindings, state.keys.mod_key, mods, unshifted).map(|b| b.bound.clone());
                if state.switcher.is_open() && !matches!(found, Some(Bound::Action(Action::CycleWindows | Action::CycleWindowsBack))) {
                    if !state.switcher_key(sym) {
                        return FilterResult::Forward;
                    }
                    state.keys.suppressed.push(code);
                    return FilterResult::Intercept(None);
                }
                if found.is_none()
                    && mods.alt
                    && !(mods.ctrl || mods.shift || mods.logo)
                    && matches!(sym, Keysym::Return | Keysym::KP_Enter)
                    && state.tour_key()
                {
                    state.keys.suppressed.push(code);
                    return FilterResult::Intercept(None);
                }
                if state.picker.is_open() && found.is_none() {
                    if !state.picker_key(sym, mods.shift) {
                        return FilterResult::Forward;
                    }
                    state.keys.suppressed.push(code);
                    return FilterResult::Intercept(None);
                }
                if state.capture_mode.is_open() && found.is_none() {
                    if !state.capture_mode_key(sym) {
                        return FilterResult::Forward;
                    }
                    state.keys.suppressed.push(code);
                    return FilterResult::Intercept(None);
                }
                if state.chooser.is_open() && found.is_none() {
                    if !state.chooser_key(sym) {
                        return FilterResult::Forward;
                    }
                    state.keys.suppressed.push(code);
                    return FilterResult::Intercept(None);
                }
                if found.is_none() && state.app_shortcut_pressed(code, mods, unshifted, millis) {
                    state.keys.suppressed.push(code);
                    return FilterResult::Intercept(None);
                }
                match found {
                    Some(bound) => {
                        state.keys.suppressed.push(code);
                        FilterResult::Intercept(Some(bound))
                    }
                    None if owner.is_layer() => FilterResult::Forward,
                    None if state.panel_key(sym, *mods) => {
                        state.keys.suppressed.push(code);
                        FilterResult::Intercept(None)
                    }
                    None if sym == Keysym::Escape && !(mods.ctrl || mods.alt || mods.logo || mods.shift) && state.home_escape() => {
                        state.keys.suppressed.push(code);
                        FilterResult::Intercept(None)
                    }
                    None if state.home_key(sym, mods) => {
                        state.keys.suppressed.push(code);
                        state.key_repeat_start(code, mods, sym);
                        FilterResult::Intercept(None)
                    }
                    None if sym == Keysym::Escape
                        && !(mods.ctrl || mods.alt || mods.logo || mods.shift)
                        && state.desk().shell.view == View::Overview
                        && state.settings.flag("overview.esc") =>
                    {
                        state.keys.suppressed.push(code);
                        FilterResult::Intercept(Some(Bound::OverviewBack))
                    }
                    None => {
                        let evdev = code.saturating_sub(8);
                        let owner = state.text_owner();
                        let field = owner == TextOwner::Field || (compose && state.home_type_to_search(evdev, mods, sym));
                        if field {
                            if compose && state.greeter.is_some() && state.osk_shown().is_some() {
                                state.osk_put_away();
                            }
                            state.field_key(evdev, mods, sym);
                        } else if owner == TextOwner::External {
                            state.input_method_key(code, true, mods, millis);
                            state.keys.grabbed.push(code);
                            return FilterResult::Intercept(None);
                        } else if !(owner == TextOwner::Builtin && compose && state.compose_key(evdev, mods, sym)) {
                            return FilterResult::Forward;
                        }
                        state.keys.suppressed.push(code);
                        state.key_repeat_start(code, mods, sym);
                        FilterResult::Intercept(None)
                    }
                }
            },
        );
        if let Some(Some(bound)) = action {
            self.perform_bound(bound);
        }
        self.field_submit_pending();
    }

    fn key_repeat_start(&mut self, code: u32, mods: &ModifiersState, sym: Keysym) {
        if !repeats(sym) {
            self.keys.repeat = None;
            return;
        }
        let started = self.start_time.elapsed().as_micros() as u64;
        self.keys.repeat = Some(KeyRepeat { code, mods: *mods, sym, started });
        let delay = Duration::from_millis(self.settings.number("keyboard.repeat_delay_ms") as u64);
        let every = Duration::from_secs_f64(1.0 / self.settings.number("keyboard.repeat_rate"));
        let _ = self.loop_handle.insert_source(Timer::from_duration(delay), move |_, _, state| {
            let Some(repeat) = state.keys.repeat.filter(|r| r.started == started) else { return TimeoutAction::Drop };
            let evdev = repeat.code.saturating_sub(8);
            let taken = state.home_key(repeat.sym, &repeat.mods)
                || match state.field.is_some() {
                    true => {
                        state.field_key(evdev, &repeat.mods, repeat.sym);
                        true
                    }
                    false => state.compose_key(evdev, &repeat.mods, repeat.sym),
                };
            if !taken {
                state.keys.repeat = None;
                return TimeoutAction::Drop;
            }
            state.request_redraw();
            TimeoutAction::ToDuration(every)
        });
    }
}
