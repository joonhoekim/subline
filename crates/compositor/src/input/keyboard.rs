use smithay::{
    backend::input::{Event, InputBackend, InputTime, KeyState, KeyboardKeyEvent},
    input::keyboard::{FilterResult, Keycode, Keysym, ModifiersState},
    reexports::calloop::timer::{TimeoutAction, Timer},
    utils::SERIAL_COUNTER,
};
use std::time::Duration;
use subline_config::{EdgeZone, ModKey};

use subline_ipc::View;
use subline_osk_layout::code;

use crate::{
    action::{Action, Bound, lookup},
    edge_mode::EdgeModeKey,
    hanja::HanjaKey,
    languages::{Press as KeyPress, accent, is_language_key},
    protocols::text_input::Content,
    state::Subline,
};

pub struct Keys {
    /// Pressed keys the shell took, whose release must not reach an app.
    pub suppressed: Vec<u32>,
    /// Pressed keys the input method's grab took, whose release goes there too.
    pub grabbed: Vec<u32>,
    /// A key the shell itself takes (a shell field, a language's method), repeated while held;
    /// apps repeat their own keys.
    pub repeat: Option<KeyRepeat>,
    /// A volume or brightness key held, and when, repeating its step until let go.
    pub device_repeat: Option<(super::device_keys::DeviceKey, u64)>,
    pub mod_key: ModKey,
    pub bindings: Vec<crate::action::Binding>,
    pub field_told: FieldTold,
    /// A click, a tap or Tab went to the app, which may yet enable its text input for it.
    pub enable_due: bool,
}

impl Default for Keys {
    fn default() -> Self {
        Self {
            suppressed: Vec::new(),
            grabbed: Vec::new(),
            repeat: None,
            device_repeat: None,
            mod_key: ModKey::Super,
            bindings: crate::action::bindings(&[]).0,
            field_told: FieldTold::Known,
            enable_due: false,
        }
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
    /// A shell field (home search, the greeter's password): every key, composed by the language's
    /// method, for the outside one cannot reach the shell.
    Field,
    /// The input-method-v2 client, active and holding the keyboard grab.
    External,
    /// The language's own method (physical keys and the OSK), into the
    /// app's text input; keys it does not compose go on to the app.
    Builtin,
    /// No one composes: the outside input method owns text input but is not taking keys now, or
    /// may not have them yet (`FieldTold`).
    App,
}

/// After a click, a tap or Tab went to the app it is not known what is typed into now, a password
/// perhaps, until the app tells.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum FieldTold {
    #[default]
    Known,
    /// Since that press, by number.
    Awaited(u64),
}

/// An app may have nothing to tell, and then the keys of this long are typed without a method:
/// shorter than anyone goes on typing after a click.
const FIELD_TOLD_WITHIN: Duration = Duration::from_millis(50);

#[derive(Debug, Clone, Copy)]
pub struct KeyRepeat {
    code: u32,
    mods: ModifiersState,
    sym: Keysym,
    started: u64,
}

fn repeats(sym: Keysym) -> bool {
    !accent::begins(sym)
        && !matches!(
            sym,
            Keysym::Return
                | Keysym::KP_Enter
                | Keysym::Escape
                | Keysym::Tab
                | Keysym::ISO_Left_Tab
                | Keysym::Hangul
                | Keysym::Zenkaku_Hankaku
                | Keysym::Hangul_Hanja
        )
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

    pub fn text_owner(&self) -> TextOwner {
        if self.field.is_some() {
            TextOwner::Field
        } else if !self.input_method_external() || self.text_input_secret() {
            TextOwner::Builtin
        } else if self.input_method.grabbing() && self.input.keys.field_told == FieldTold::Known {
            TextOwner::External
        } else {
            TextOwner::App
        }
    }

    /// A click, a tap or Tab went to the app: engines and the outside input method hear nothing
    /// until it tells what is typed into, or has had the time to.
    pub fn field_untold(&mut self) {
        self.input.keys.enable_due = true;
        // A terminal has one field.
        if self.text_inputs.focus().is_none()
            || self.text_inputs.content() == Some(Content::Terminal)
        {
            return;
        }
        let since = self.input_now();
        let awaited = FieldTold::Awaited(since);
        let timer = Timer::from_duration(FIELD_TOLD_WITHIN);
        let set = self.loop_handle.insert_source(timer, move |_, _, state| {
            if state.input.keys.field_told == awaited {
                state.input.keys.field_told = FieldTold::Known;
            }
            TimeoutAction::Drop
        });
        if set.is_ok() {
            self.input.keys.field_told = awaited;
        }
    }

    /// The one key path: a release goes where its press went, a press as `key_pressed` sorts
    /// it. `compose` is false for the keys the OSK sends, which composes on its own and never
    /// starts a search.
    pub fn key_input(
        &mut self,
        keycode: Keycode,
        key_state: KeyState,
        time: InputTime,
        compose: bool,
    ) {
        let code = keycode.raw();
        let pressed = key_state == KeyState::Pressed;
        let millis = time.millis();
        let outer = self.osk_event_begin();
        self.languages_key_begin();
        let action = self.keyboard().input(
            self,
            keycode,
            key_state,
            SERIAL_COUNTER.next_serial(),
            time,
            |state, mods, keysym| {
                if !pressed {
                    return state.key_released(code, mods, keysym.modified_sym(), millis);
                }
                // As with xkb's own repeat, a new key stops the one repeating.
                state.input.keys.repeat = None;
                let sym = keysym.modified_sym();
                let unshifted = state.languages.latin_sym(&keysym).unwrap_or(sym);
                match state.key_pressed(code, mods, sym, unshifted, compose, millis) {
                    Press::Forward => FilterResult::Forward,
                    Press::Stop => FilterResult::Intercept(None),
                    Press::Grabbed => {
                        state.input.keys.grabbed.push(code);
                        FilterResult::Intercept(None)
                    }
                    taken => {
                        state.input.keys.suppressed.push(code);
                        match taken {
                            Press::Typed => state.key_repeat_start(code, mods, sym),
                            Press::Bound(bound) => {
                                return FilterResult::Intercept(Some(Then::Bound(bound)));
                            }
                            Press::Zone(zone) => {
                                return FilterResult::Intercept(Some(Then::Zone(zone)));
                            }
                            Press::OverviewBack => {
                                return FilterResult::Intercept(Some(Then::OverviewBack));
                            }
                            Press::Hanja(index) => {
                                return FilterResult::Intercept(Some(Then::Hanja(index)));
                            }
                            _ => {}
                        }
                        FilterResult::Intercept(None)
                    }
                }
            },
        );
        self.languages_key_end(action.is_none());
        if pressed && action.is_none() && code == code::TAB + 8 {
            self.field_untold();
        }
        match action {
            Some(Some(Then::Bound(bound))) => self.perform_bound(bound),
            Some(Some(Then::Zone(zone))) => self.edge_zone_perform(zone),
            Some(Some(Then::Hanja(index))) => self.hanja_pick(index),
            Some(Some(Then::OverviewBack)) => {
                self.set_view(if self.desk().shell.whole && !self.overview_fits() {
                    View::Overview
                } else {
                    View::Cell
                })
            }
            _ => {}
        }
        self.field_submit_pending();
        self.osk_event_end(outer);
    }

    fn key_released(
        &mut self,
        code: u32,
        mods: &ModifiersState,
        sym: Keysym,
        millis: u32,
    ) -> FilterResult<Option<Then>> {
        self.switcher_released(mods);
        self.app_shortcut_released(code, millis);
        if self.input.keys.repeat.is_some_and(|r| r.code == code) {
            self.input.keys.repeat = None;
        }
        if let Some(i) = self.input.keys.grabbed.iter().position(|&k| k == code) {
            self.input.keys.grabbed.swap_remove(i);
            self.input_method_key(code, false, mods, millis);
            return FilterResult::Intercept(None);
        }
        let Some(i) = self.input.keys.suppressed.iter().position(|&k| k == code) else {
            return FilterResult::Forward;
        };
        self.input.keys.suppressed.swap_remove(i);
        self.panel_key_up(sym);
        FilterResult::Intercept(self.edge_mode_released(code).map(Then::Zone))
    }

    /// Who takes a pressed key, in this order: the system's keys, a lock, edge mode, a surface
    /// inhibiting the shell's shortcuts, a sheet open over the shell, the Hanja list, apps' global
    /// shortcuts, the shell's bindings and keys, and last the text input.
    fn key_pressed(
        &mut self,
        code: u32,
        mods: &ModifiersState,
        sym: Keysym,
        unshifted: Keysym,
        compose: bool,
        millis: u32,
    ) -> Press {
        if let Some(press) = self.system_key(mods, sym) {
            return press;
        }
        let owner = self.keyboard_owner();
        if let crate::keyboard_focus::KeyboardOwner::Lock(_) = owner {
            self.switcher_cancel();
            let evdev = code.saturating_sub(8);
            if self.languages.has_layouts() && is_language_key(evdev, sym) {
                self.languages_key();
                return Press::Taken;
            }
            if self.lock.holder() == Some(crate::lock::Holder::Client) {
                return Press::Forward;
            }
            self.lock_key(evdev, mods, sym);
            return Press::Taken;
        }
        let found = lookup(
            &self.input.keys.bindings,
            self.input.keys.mod_key,
            mods,
            unshifted,
        )
        .map(|b| b.bound.clone());
        match self.edge_mode_key(code, unshifted, found.as_ref()) {
            EdgeModeKey::Pass => {}
            EdgeModeKey::Forward => return Press::Forward,
            EdgeModeKey::Taken => return Press::Taken,
            EdgeModeKey::Zone(zone) => return Press::Zone(zone),
        }
        if self.desk().shell.view == View::Cell
            && !self.edge_mode.is_open()
            && let crate::keyboard_focus::KeyboardOwner::Window(Some(s))
            | crate::keyboard_focus::KeyboardOwner::Layer(s)
            | crate::keyboard_focus::KeyboardOwner::Clicked(s) = &owner
            && self.shortcuts_inhibited(s)
        {
            return Press::Forward;
        }
        // Letters the shell's sheets and menus go by are Latin ones, whatever the layout.
        let letter = match (sym.key_char(), unshifted.key_char()) {
            (Some(typed), Some(latin)) if !typed.is_ascii() && latin.is_ascii_alphabetic() => {
                unshifted
            }
            _ => sym,
        };
        if let Some(press) = self.sheet_key(found.as_ref(), mods, letter) {
            return press;
        }
        if found.is_none() {
            match self.hanja_key(code.saturating_sub(8), mods, sym) {
                HanjaKey::Pass => {}
                HanjaKey::Taken => return Press::Taken,
                HanjaKey::Pick(index) => return Press::Hanja(index),
            }
        }
        match found {
            None if self.app_shortcut_pressed(code, mods, unshifted, millis) => Press::Taken,
            Some(bound) => Press::Bound(bound),
            None if owner.is_layer() => Press::Forward,
            None => {
                // What is being composed hears a key before the shell does: the arrows, Enter, Esc.
                let mut from = match compose {
                    true => From::Keyboard,
                    false => From::Composed,
                };
                if compose && self.languages.is_open() {
                    if self.compose(&KeyPress::of_key(code.saturating_sub(8), mods, sym)) {
                        return Press::Typed;
                    }
                    from = From::Composed;
                }
                self.shell_key(mods, letter)
                    .unwrap_or_else(|| self.text_key(code, mods, sym, from, millis))
            }
        }
    }

    /// The keys that work whatever has the keyboard: VT switches, Ctrl+Alt+Backspace out of the
    /// session (not past a lock), Ctrl+Alt+Shift+Esc to turn the screen shaders off, and Esc
    /// during a drag.
    fn system_key(&mut self, mods: &ModifiersState, sym: Keysym) -> Option<Press> {
        if let raw @ 0x1008fe01..=0x1008fe0c = sym.raw() {
            self.vt_request = Some((raw - 0x1008fe00) as i32);
            return Some(Press::Taken);
        }
        // The way out of a session on the device, with or without ssh: not past a lock, but
        // out of one whose client died and left the screen black.
        if mods.ctrl && mods.alt && sym == Keysym::BackSpace && !self.lock_held() {
            self.power_undim();
            self.loop_signal.stop();
            return Some(Press::Stop);
        }
        // The way back from a shader that leaves the screen unreadable, locked or not.
        if mods.ctrl && mods.alt && mods.shift && sym == Keysym::Escape {
            self.shader_toggle();
            return Some(Press::Taken);
        }
        if sym == Keysym::Escape && self.dnd.is_some() {
            self.dnd_cancel();
            return Some(Press::Taken);
        }
        if sym == Keysym::Escape && self.end_floating_grab() {
            return Some(Press::Taken);
        }
        None
    }

    /// A sheet open over the shell takes the keys it knows, and lets the rest through to the
    /// app: the window switcher (but its own cycling keys), the tour's card (Alt+Enter), the
    /// colour picker, capture mode and the screen sharing chooser. A binding goes past them.
    fn sheet_key(
        &mut self,
        found: Option<&Bound>,
        mods: &ModifiersState,
        sym: Keysym,
    ) -> Option<Press> {
        let taken = |took: bool| Some(if took { Press::Taken } else { Press::Forward });
        if self.switcher.is_open()
            && !matches!(
                found,
                Some(Bound::Action(
                    Action::CycleWindows | Action::CycleWindowsBack
                ))
            )
        {
            return taken(self.switcher_key(sym));
        }
        if found.is_some() {
            return None;
        }
        if mods.alt
            && !(mods.ctrl || mods.shift || mods.logo)
            && matches!(sym, Keysym::Return | Keysym::KP_Enter)
            && self.tour_key()
        {
            return Some(Press::Taken);
        }
        if self.picker.is_open() {
            return taken(self.picker_key(sym, mods.shift));
        }
        if self.capture_mode.is_open() {
            return taken(self.capture_mode_key(sym));
        }
        if self.chooser.is_open() {
            return taken(self.chooser_key(sym));
        }
        None
    }

    /// The shell's own keys when no binding has the key: the card that joins a Wi-Fi network's,
    /// the open panel's, Esc putting home or
    /// the overview away, home's arrows and Enter, and an open overview menu's numbers.
    fn shell_key(&mut self, mods: &ModifiersState, sym: Keysym) -> Option<Press> {
        let plain_esc =
            sym == Keysym::Escape && !(mods.ctrl || mods.alt || mods.logo || mods.shift);
        if self.join.is_open() && self.join_key(sym) {
            return Some(Press::Taken);
        }
        if self.panel_key(sym, *mods) || (plain_esc && self.home_escape()) {
            return Some(Press::Taken);
        }
        if self.home_key(sym, mods) {
            return Some(Press::Typed);
        }
        if self.overview_menu_key(mods, sym) || self.ssh_menu_key(mods, sym) {
            return Some(Press::Taken);
        }
        if plain_esc
            && self.desk().shell.view == View::Overview
            && self.settings.flag("overview.esc")
        {
            return Some(Press::OverviewBack);
        }
        None
    }

    /// A key no one else took goes to who owns text input (`text_owner`): a shell field, a
    /// search typed on home, the input method's grab, the shell's own composition; else the app.
    fn text_key(
        &mut self,
        code: u32,
        mods: &ModifiersState,
        sym: Keysym,
        from: From,
        millis: u32,
    ) -> Press {
        let evdev = code.saturating_sub(8);
        let asked = from == From::Composed;
        let field = self.field.is_some() || (!asked && self.home_type_to_search(evdev, mods, sym));
        if self.text_owner() == TextOwner::External {
            self.input_method_key(code, true, mods, millis);
            return Press::Grabbed;
        }
        if field && !asked && self.greeter.is_some() && self.osk_shown().is_some() {
            self.osk_put_away();
        }
        if !asked && self.compose(&KeyPress::of_key(evdev, mods, sym)) {
            return Press::Typed;
        }
        if !field {
            return Press::Forward;
        }
        self.field_key(evdev, mods, sym);
        Press::Typed
    }

    /// A key held that the shell typed, again: whether it still is the shell's.
    fn key_again(&mut self, repeat: &KeyRepeat) -> bool {
        let evdev = repeat.code.saturating_sub(8);
        let open = self.languages.is_open();
        let press = KeyPress::of_key(evdev, &repeat.mods, repeat.sym);
        if (open && self.compose(&press))
            || self.home_key(repeat.sym, &repeat.mods)
            || (!open && self.compose(&press))
        {
            return true;
        }
        if self.field.is_none() {
            return false;
        }
        self.field_key(evdev, &repeat.mods, repeat.sym);
        true
    }

    fn key_repeat_start(&mut self, code: u32, mods: &ModifiersState, sym: Keysym) {
        if !repeats(sym) {
            self.input.keys.repeat = None;
            return;
        }
        let started = self.input_now();
        self.input.keys.repeat = Some(KeyRepeat {
            code,
            mods: *mods,
            sym,
            started,
        });
        let delay = Duration::from_millis(self.settings.number("keyboard.repeat_delay_ms") as u64);
        let every = Duration::from_secs_f64(1.0 / self.settings.number("keyboard.repeat_rate"));
        let _ = self
            .loop_handle
            .insert_source(Timer::from_duration(delay), move |_, _, state| {
                let Some(repeat) = state.input.keys.repeat.filter(|r| r.started == started) else {
                    return TimeoutAction::Drop;
                };
                if !state.key_again(&repeat) {
                    state.input.keys.repeat = None;
                    if repeat.sym == Keysym::BackSpace && state.field.is_none() {
                        state.key_hand_to_app(repeat.code);
                    }
                    return TimeoutAction::Drop;
                }
                state.request_redraw();
                TimeoutAction::ToDuration(every)
            });
    }

    /// A key still held that the shell has nothing more to do with (⌫ with the syllable taken
    /// apart) goes on to the app as pressed now, its release after it: the app's own repeat
    /// keeps on from here.
    fn key_hand_to_app(&mut self, code: u32) {
        let Some(i) = self.input.keys.suppressed.iter().position(|&k| k == code) else {
            return;
        };
        self.input.keys.suppressed.swap_remove(i);
        let time = InputTime::from_micros(self.input_now());
        let keyboard = self.keyboard();
        keyboard.input_forward(
            self,
            Keycode::new(code),
            KeyState::Pressed,
            SERIAL_COUNTER.next_serial(),
            time,
            false,
        );
        self.flush_clients();
    }
}

/// Whether the composition is still to be asked about a key.
#[derive(Clone, Copy, PartialEq, Eq)]
enum From {
    Keyboard,
    /// It was, or the key is one the on-screen keyboard sends once it has asked.
    Composed,
}

/// Where a pressed key went, which decides where its release goes.
enum Press {
    /// To the app.
    Forward,
    /// The shell's: its release is the shell's too.
    Taken,
    /// The shell types it and repeats it while it is held.
    Typed,
    /// A binding's, done once the key has been handled.
    Bound(Bound),
    /// An edge zone picked in edge mode, done once the key has been handled.
    Zone(EdgeZone),
    /// Esc in the overview: one level back towards the cell view, once the key has been handled.
    OverviewBack,
    /// A Hanja chosen, typed once the key has been handled: it may take ⌫ sent to the app.
    Hanja(usize),
    /// The input method's grab, which gets its release too.
    Grabbed,
    /// The session ends; nothing more is done with it.
    Stop,
}

/// What is done once the key has been handled.
enum Then {
    Bound(Bound),
    Zone(EdgeZone),
    OverviewBack,
    Hanja(usize),
}
