use smithay::{
    backend::input::{
        AbsolutePositionEvent, Axis, AxisSource, ButtonState, Event, InputBackend, InputEvent, InputTime, KeyState,
        KeyboardKeyEvent, PointerAxisEvent, PointerMotionEvent, PointerButtonEvent, TouchEvent as _, TouchSlot,
    },
    input::{
        keyboard::{FilterResult, Keycode, Keysym, ModifiersState},
        pointer::{AxisFrame, ButtonEvent, MotionEvent, RelativeMotionEvent},
        touch::{DownEvent, MotionEvent as TouchMotionEvent, UpEvent},
    },
    reexports::calloop::timer::{TimeoutAction, Timer},
    utils::{Logical, Point, SERIAL_COUNTER},
    wayland::pointer_constraints::{PointerConstraint, with_pointer_constraint},
};
use std::time::Duration;

use subline_gesture::{Output, TouchEvent};
use subline_ipc::View;

use crate::{
    action::{Bound, ModKey, lookup},
    state::Subline,
};

const BTN_LEFT: u32 = 0x110;
const KEY_MUTE: u32 = 113;
const KEY_VOLUMEDOWN: u32 = 114;
const KEY_VOLUMEUP: u32 = 115;
const KEY_POWER: u32 = 116;
/// The pointer acting as a finger, apart from the touchscreen's slots.
const POINTER_SLOT: u32 = u32::MAX;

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
}

impl Default for Keys {
    fn default() -> Self {
        Self { suppressed: Vec::new(), grabbed: Vec::new(), repeat: None, mod_key: ModKey::Super, bindings: crate::action::bindings("default", &[]).0 }
    }
}

impl Keys {
    /// The grab went away with keys held in it: their releases reach no one.
    pub fn grab_lost(&mut self) {
        self.suppressed.append(&mut self.grabbed);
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

fn repeats(sym: Keysym) -> bool {
    !matches!(sym, Keysym::Return | Keysym::KP_Enter | Keysym::Escape | Keysym::Tab | Keysym::ISO_Left_Tab | Keysym::Hangul)
}

impl Subline {
    pub fn input_device_added(&mut self, device: smithay::reexports::input::Device) {
        self.input_devices.push(device.clone());
        if device.has_capability(smithay::reexports::input::DeviceCapability::Touch) {
            // Safety: libinput's udev context is the one the device came from.
            let usb = unsafe { device.udev_device() }.is_some_and(|d| d.property_value("ID_BUS").is_some_and(|b| b == "usb"));
            self.touchscreens.push((device.clone(), usb));
        }
        self.input_device_configure(device);
        self.keyboards_changed();
    }

    pub fn input_device_removed(&mut self, device: &smithay::reexports::input::Device) {
        self.input_devices.retain(|d| d != device);
        self.touchscreens.retain(|(d, _)| d != device);
        self.keyboards_changed();
    }

    /// The tablet's buttons (power, volume, the headset jack) are keyboards to libinput too; a
    /// keyboard to type on has letters. A remapper's (kanata, keyd) uinput keyboard is always
    /// there, whether a keyboard is or not: the one it grabs still counts.
    fn keyboards_changed(&mut self) {
        const KEY_A: u32 = 30;
        let attached = self.input_devices.iter().any(|d| {
            d.has_capability(smithay::reexports::input::DeviceCapability::Keyboard) && d.keyboard_has_key(KEY_A) == Ok(true) && !is_remapper(&d.name())
        });
        if attached != self.keyboard_attached {
            tracing::info!(attached, "physical keyboard");
            self.keyboard_attached = attached;
            self.osk_keyboard_changed();
        }
    }

    pub fn inputs_state(&self) -> Vec<subline_ipc::InputDevice> {
        use smithay::reexports::input::DeviceCapability;
        const KEY_A: u32 = 30;
        self.input_devices
            .iter()
            .map(|d| {
                let touch = d.has_capability(DeviceCapability::Touch);
                subline_ipc::InputDevice {
                    name: d.name().into_owned(),
                    touch,
                    keyboard: d.has_capability(DeviceCapability::Keyboard) && d.keyboard_has_key(KEY_A) == Ok(true),
                    pointer: d.has_capability(DeviceCapability::Pointer),
                    display: touch.then(|| self.touch_display_of(d)).flatten().map(|i| self.displays.list[i].output.name()),
                }
            })
            .collect()
    }

    pub fn input_device_configure(&self, mut device: smithay::reexports::input::Device) {
        let s = &self.settings;
        if device.config_accel_is_available() {
            let _ = device.config_accel_set_speed(s.number("pointer.speed"));
        }
        if device.config_scroll_has_natural_scroll() {
            let _ = device.config_scroll_set_natural_scroll_enabled(s.flag("pointer.natural_scroll"));
        }
        if device.config_tap_finger_count() > 0 {
            let _ = device.config_tap_set_enabled(s.flag("touchpad.tap"));
        }
    }

    pub fn process_input_event<I: InputBackend>(&mut self, event: InputEvent<I>) {
        self.request_redraw();
        self.power_input();
        // With the screen off only keys count: the power key, or any key to wake it.
        if self.power.display_off && !matches!(event, InputEvent::Keyboard { .. }) {
            return;
        }
        match event {
            InputEvent::Keyboard { event } => self.on_key::<I>(event),
            InputEvent::PointerMotionAbsolute { event } => {
                let Some(pos) = self.output_position(&event) else {
                    return;
                };
                self.pointer_moved(pos, event.time());
            }
            InputEvent::PointerMotion { event } => self.pointer_by(event.delta(), event.delta_unaccel(), event.time()),
            InputEvent::PointerButton { event } => self.pointer_button(event.button_code(), event.state(), event.time()),
            InputEvent::PointerAxis { event } => {
                let mut frame = AxisFrame::new(event.time()).source(event.source());
                let mut delta = Point::<f64, Logical>::from((0.0, 0.0));
                for axis in [Axis::Horizontal, Axis::Vertical] {
                    let v120 = event.amount_v120(axis);
                    let amount = event.amount(axis).unwrap_or_else(|| v120.unwrap_or(0.0) * 15.0 / 120.0);
                    if amount != 0.0 {
                        frame = frame.value(axis, amount);
                        match axis {
                            Axis::Horizontal => delta.x = amount,
                            Axis::Vertical => delta.y = amount,
                        }
                        if let Some(v120) = v120 {
                            frame = frame.v120(axis, v120 as i32);
                        }
                    } else if event.source() == AxisSource::Finger && event.amount(axis) == Some(0.0) {
                        frame = frame.stop(axis);
                    }
                }
                self.pointer_axis(frame, delta);
            }
            InputEvent::TouchDown { event } => {
                let (x, y) = self.normalized(&event);
                self.on_backend_touch(event.time().micros(), TouchEvent::Down { slot: slot_id(event.slot()), x, y });
                if let Some(at) = self.denormalized(x, y) {
                    self.shader_press(at);
                }
            }
            InputEvent::TouchMotion { event } => {
                let (x, y) = self.normalized(&event);
                self.on_backend_touch(event.time().micros(), TouchEvent::Motion { slot: slot_id(event.slot()), x, y });
            }
            InputEvent::TouchUp { event } => {
                let slot = slot_id(event.slot());
                if self.caps.nested {
                    self.winit_lifted.push(slot);
                }
                self.on_backend_touch(event.time().micros(), TouchEvent::Up { slot });
            }
            InputEvent::TouchFrame { event } => self.on_touch(event.time().micros(), TouchEvent::Frame),
            InputEvent::TouchCancel { event } => {
                // winit follows every lift with a pointer-leave, which smithay turns into a cancel.
                let slot = slot_id(event.slot());
                if let Some(i) = self.winit_lifted.iter().position(|&s| s == slot) {
                    self.winit_lifted.swap_remove(i);
                } else {
                    self.winit_lifted.clear();
                    self.on_touch(event.time().micros(), TouchEvent::Cancel);
                }
            }
            _ => {}
        }
    }

    fn on_key<I: InputBackend>(&mut self, event: I::KeyboardKeyEvent) {
        let pressed = event.state() == KeyState::Pressed;
        if self.device_key(event.key_code().raw().saturating_sub(8), pressed) {
            return;
        }
        if self.power.display_off {
            if pressed {
                self.set_display(true);
            }
            return;
        }
        self.key_input(event.key_code(), event.state(), event.time(), true);
    }

    /// The device's own buttons (power, volume) are the system's, never an app's: whether `code`
    /// (evdev) is one.
    pub fn device_key(&mut self, code: u32, pressed: bool) -> bool {
        match code {
            KEY_POWER => {
                if pressed {
                    let off = self.power.display_off;
                    self.set_display(off);
                }
            }
            KEY_VOLUMEUP | KEY_VOLUMEDOWN | KEY_MUTE => {
                if pressed && !self.power.display_off {
                    self.volume_key(code);
                }
            }
            _ => return false,
        }
        true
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
    /// switch, Ctrl+Alt+Backspace unless locked), shortcuts, the open panel, Esc in the overview, then who
    /// owns text input (`text_owner`): a shell field, a search typed on home, the input method's
    /// grab, the built-in composition; the rest to the app. `compose` is false for the keys the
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
                let owner = state.keyboard_owner();
                if let crate::keyboard_focus::KeyboardOwner::Lock(_) = owner {
                    return FilterResult::Forward;
                }
                let unshifted = keysym.raw_latin_sym_or_raw_current_sym().unwrap_or(sym);
                match lookup(&state.keys.bindings, state.keys.mod_key, mods, unshifted).map(|b| b.bound.clone()) {
                    Some(bound) => {
                        state.keys.suppressed.push(code);
                        FilterResult::Intercept(Some(bound))
                    }
                    None if owner.is_layer() => FilterResult::Forward,
                    None if state.panel_key(sym, *mods) => {
                        state.keys.suppressed.push(code);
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
            if state.field.is_some() {
                state.field_key(evdev, &repeat.mods, repeat.sym);
            } else if !state.compose_key(evdev, &repeat.mods, repeat.sym) {
                state.keys.repeat = None;
                return TimeoutAction::Drop;
            }
            state.request_redraw();
            TimeoutAction::ToDuration(every)
        });
    }

    /// Moves the pointer across the displays as they are arranged, never off them. While it
    /// stands in for a finger on the shell it stays on the main display. A window that locked
    /// the pointer hears only how it moved; one that confined it keeps it inside.
    pub fn pointer_by(&mut self, delta: Point<f64, Logical>, unaccel: Point<f64, Logical>, time: InputTime) {
        let Some(view) = self.viewport() else { return };
        let pointer = self.seat.get_pointer().unwrap();
        let current = pointer.current_location();
        let pos = if self.shell_pointer {
            let pos = current + delta;
            Point::from((
                pos.x.clamp(view.loc.x as f64, (view.loc.x + view.size.w) as f64 - 1.0),
                pos.y.clamp(view.loc.y as f64, (view.loc.y + view.size.h) as f64 - 1.0),
            ))
        } else {
            let global = self.global_of(current).unwrap_or(current) + delta;
            let Some(pos) = self.scene_of(global) else { return };
            pos
        };
        let focus = if self.shell_pointer { None } else { self.pointer_under(current) };
        pointer.relative_motion(self, focus.clone(), &RelativeMotionEvent { delta, delta_unaccel: unaccel, time });
        if let Some((surface, origin)) = &focus {
            let inside = self.surface_under(pos).is_some_and(|(s, _)| &s == surface);
            let held = with_pointer_constraint(surface, &pointer, |constraint| {
                let Some(constraint) = constraint.filter(|c| c.is_active()) else { return false };
                match &*constraint {
                    PointerConstraint::Locked(_) => true,
                    PointerConstraint::Confined(confine) => !inside || confine.region().is_some_and(|r| !r.contains((pos - *origin).to_i32_round())),
                }
            });
            if held {
                pointer.frame(self);
                return;
            }
        }
        self.pointer_moved(pos, time);
        self.pointer_constraint_activate();
    }

    /// A constraint the window under the pointer asked for takes hold once the pointer is in
    /// its region.
    pub fn pointer_constraint_activate(&mut self) {
        let pointer = self.seat.get_pointer().unwrap();
        let pos = pointer.current_location();
        let Some((surface, origin)) = self.surface_under(pos) else { return };
        if pointer.current_focus().as_ref() != Some(&surface) {
            return;
        }
        with_pointer_constraint(&surface, &pointer, |constraint| {
            let Some(constraint) = constraint.filter(|c| !c.is_active()) else { return };
            if constraint.region().is_none_or(|r| r.contains((pos - origin).to_i32_round())) {
                constraint.activate();
            }
        });
    }

    /// Puts the pointer at a point of the arrangement (or the nearest shown one) without the
    /// cursor showing, as when its display goes away.
    pub fn pointer_warp(&mut self, global: Point<f64, Logical>) {
        let Some(pos) = self.scene_of(global) else { return };
        let pointer = self.seat.get_pointer().unwrap();
        if pointer.current_location() == pos {
            return;
        }
        let under = self.pointer_under(pos);
        let time = InputTime::from_micros(self.start_time.elapsed().as_micros() as u64);
        pointer.motion(self, under, &MotionEvent { location: pos, serial: SERIAL_COUNTER.next_serial(), time });
        pointer.frame(self);
    }

    fn pointer_moved(&mut self, pos: Point<f64, Logical>, time: InputTime) {
        self.cursor.visible = true;
        if self.shell_pointer {
            self.pointer_as_touch(time.micros(), ButtonState::Pressed, pos);
        }
        let pointer = self.seat.get_pointer().unwrap();
        let was = self.output_at(pointer.current_location());
        if let Some(now) = self.output_at(pos)
            && was.as_ref() != Some(&now)
            && !self.shell_pointer
            && !self.touching()
        {
            self.focus_output(&now);
        }
        let under = self.pointer_under(pos);
        pointer.motion(self, under, &MotionEvent { location: pos, serial: SERIAL_COUNTER.next_serial(), time });
        pointer.frame(self);
    }

    fn output_position<E: AbsolutePositionEvent<I>, I: InputBackend>(&self, event: &E) -> Option<Point<f64, Logical>> {
        let output = self.main_output()?;
        let geo = self.space.output_geometry(output)?;
        Some(event.position_transformed(geo.size) + geo.loc.to_f64())
    }

    fn on_backend_touch(&mut self, t_us: u64, event: TouchEvent) {
        self.on_touch(t_us, event);
        if self.caps.nested {
            self.on_touch(t_us, TouchEvent::Frame);
        }
    }

    pub fn forward_touch(&mut self, t_us: u64, event: TouchEvent) {
        let time = InputTime::from_micros(t_us);
        let touch = self.seat.get_touch().unwrap();
        match event {
            TouchEvent::Down { slot, x, y } => {
                let Some(pos) = self.denormalized(x, y) else {
                    return;
                };
                self.compose_flush();
                self.focus_at(pos);
                let under = self.surface_under(pos);
                tracing::debug!(slot, x, y, app = under.is_some(), "touch to app");
                touch.down(
                    self,
                    under,
                    &DownEvent { slot: Some(slot).into(), location: pos, serial: SERIAL_COUNTER.next_serial(), time },
                );
            }
            TouchEvent::Motion { slot, x, y } => {
                let Some(pos) = self.denormalized(x, y) else {
                    return;
                };
                let under = self.surface_under(pos);
                touch.motion(self, under, &TouchMotionEvent { slot: Some(slot).into(), location: pos, time });
            }
            TouchEvent::Up { slot } => {
                touch.up(self, &UpEvent { slot: Some(slot).into(), serial: SERIAL_COUNTER.next_serial(), time });
            }
            TouchEvent::Frame => touch.frame(self),
            TouchEvent::Cancel => touch.cancel(self),
        }
    }

    fn normalized<E: AbsolutePositionEvent<I>, I: InputBackend>(&self, event: &E) -> (f64, f64) {
        let mode = self.main_output().and_then(|o| o.current_mode());
        match mode {
            Some(mode) if self.caps.nested => (event.x() / mode.size.w as f64, event.y() / mode.size.h as f64),
            _ => (event.x_transformed(1), event.y_transformed(1)),
        }
    }

    /// A point of the display at hand, which a touch focused as it went down.
    pub fn denormalized(&self, x: f64, y: f64) -> Option<Point<f64, Logical>> {
        let geo = self.viewport()?;
        Some(geo.loc.to_f64() + Point::from((x * geo.size.w as f64, y * geo.size.h as f64)))
    }

    /// A finger is down. The display it went down on stays at hand until the last lifts: its
    /// moves are points of that display.
    pub fn touching(&self) -> bool {
        self.recognizer.fingers().iter().any(|&slot| slot != POINTER_SLOT)
    }

    fn pointer_as_touch(&mut self, t_us: u64, state: ButtonState, pos: Point<f64, Logical>) {
        let Some(view) = self.viewport() else { return };
        let (x, y) = ((pos.x - view.loc.x as f64) / view.size.w as f64, (pos.y - view.loc.y as f64) / view.size.h as f64);
        let event = match (state, self.shell_pointer) {
            (ButtonState::Pressed, false) => TouchEvent::Down { slot: POINTER_SLOT, x, y },
            (ButtonState::Pressed, true) => TouchEvent::Motion { slot: POINTER_SLOT, x, y },
            (ButtonState::Released, _) => TouchEvent::Up { slot: POINTER_SLOT },
        };
        self.shell_pointer = state == ButtonState::Pressed;
        self.handle_outputs(t_us, vec![Output::Forward(event)]);
    }

    /// A press goes to the display under the pointer first; on its strip it does what a tap at
    /// the top edge there does.
    pub fn pointer_button(&mut self, button: u32, state: ButtonState, time: InputTime) {
        let pointer = self.seat.get_pointer().unwrap();
        let at = pointer.current_location();
        tracing::debug!(?state, ?at, "pointer button");
        let pressed = state == ButtonState::Pressed;
        if pressed {
            self.shader_press(at);
        }
        if pressed && !self.shell_pointer && !self.touching() && let Some(output) = self.output_at(at) {
            self.focus_output(&output);
        }
        let free = self.modal().is_none();
        if pressed && button == BTN_LEFT && !self.shell_pointer && free && self.strip_click(at) {
            return;
        }
        let here = self.viewport().is_some_and(|v| v.to_f64().contains(at));
        let on_layer = self.layer_surface_under(at, self.layers_over(at)).is_some();
        let on_shell = here && !on_layer && (self.desk().shell.view != View::Ribbon || self.desk().shell.panel.kind.is_some() || self.seam_at(at).is_some());
        let shell = pressed && on_shell && free;
        if button == BTN_LEFT && (shell || self.shell_pointer) {
            self.pointer_as_touch(time.micros(), state, at);
            return;
        }
        if pressed && !pointer.is_grabbed() {
            self.compose_flush();
            self.focus_at(at);
            // The button goes where the click lands, whatever the pointer last entered.
            self.pointer_retarget();
        }
        pointer.button(self, &ButtonEvent { button, state, serial: SERIAL_COUNTER.next_serial(), time });
        pointer.frame(self);
    }

    /// The wheel over a panel scrolls it; anywhere else it goes to the app under the pointer.
    pub fn pointer_axis(&mut self, frame: AxisFrame, delta: Point<f64, Logical>) {
        let pointer = self.seat.get_pointer().unwrap();
        let at = pointer.current_location();
        if self.modal().is_none() && self.panel_scroll(at, delta) {
            return;
        }
        if pointer.current_focus() != self.pointer_under(at).map(|(s, _)| s) {
            self.pointer_retarget();
        }
        pointer.axis(self, frame);
        pointer.frame(self);
    }

    /// A press gives the keyboard to what it lands on: a layer surface that takes keys when
    /// clicked, or the window. One on a layer surface never reaches the window under it.
    fn focus_at(&mut self, pos: Point<f64, Logical>) {
        if self.modal().is_some() {
            return;
        }
        let layer = |s: &Self, layers| s.layer_surface_under(pos, layers).and_then(|(surface, _)| s.layer_of(&surface)).map(|(_, l)| l);
        let on_layer = layer(self, crate::layers::ABOVE_WINDOWS).or_else(|| self.window_at(pos).is_none().then(|| layer(self, crate::layers::UNDER_WINDOWS)).flatten());
        let was = self.layer_focus.take();
        if let Some(layer) = on_layer {
            self.layer_focus = layer.can_receive_keyboard_focus().then(|| layer.wl_surface().clone()).or(was);
            self.keyboard_focus_update();
            return;
        }
        if let Some(window) = self.window_at(pos)
            && self.layout_mut().focus_window(&window)
        {
            self.relayout();
        } else if was.is_some() {
            self.keyboard_focus_update();
        }
    }
}

fn slot_id(slot: TouchSlot) -> u32 {
    i32::from(slot).max(0) as u32
}

/// A remapper's uinput keyboard, by the name it gives it. Not by sysfs: panels' touchscreens and
/// Bluetooth keyboards (uhid) sit under /devices/virtual too.
fn is_remapper(name: &str) -> bool {
    let name = name.to_ascii_lowercase();
    ["kanata", "keyd virtual"].iter().any(|n| name.starts_with(n))
}

#[cfg(test)]
mod tests {
    #[test]
    fn remappers_by_name() {
        assert!(super::is_remapper("kanata"));
        assert!(super::is_remapper("keyd virtual keyboard"));
        assert!(!super::is_remapper("BT5.0Keyboard"));
        assert!(!super::is_remapper("keyboard"));
    }
}
