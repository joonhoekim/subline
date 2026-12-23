use smithay::{
    backend::input::AxisSource,
    reexports::input::{
        AccelProfile, ClickMethod, Device, DeviceCapability, ScrollMethod, event::switch::Switch,
    },
};
use subline_config::{
    Settings,
    mice::{MouseButton, MouseKnobs},
};

use crate::state::Subline;

const KEY_A: u32 = 30;

impl Subline {
    pub fn input_device_added(&mut self, device: Device) {
        self.input.devices.push(device.clone());
        if device.has_capability(DeviceCapability::Touch) {
            // Safety: libinput's udev context is the one the device came from.
            let usb = unsafe { device.udev_device() }
                .is_some_and(|d| d.property_value("ID_BUS").is_some_and(|b| b == "usb"));
            self.input.touchscreens.push((device.clone(), usb));
        }
        self.tablet_added(&device);
        if device.has_capability(DeviceCapability::Switch)
            && device.switch_has_switch(Switch::TabletMode) == Ok(true)
            && !std::mem::replace(&mut self.input.switches.tablet_switch, true)
        {
            self.rotation_follow_changed();
        }
        self.input_device_configure(device);
        self.keyboards_changed();
        self.edge_continue_configure();
    }

    pub fn input_device_removed(&mut self, device: &Device) {
        self.tablet_removed(device);
        self.input.devices.retain(|d| d != device);
        self.input.touchscreens.retain(|(d, _)| d != device);
        self.keyboards_changed();
        self.edge_continue_configure();
    }

    /// The tablet's buttons (power, volume, the headset jack) are keyboards to libinput too; a
    /// keyboard to type on has letters. A remapper's (kanata, keyd) uinput keyboard is always
    /// there, whether a keyboard is or not: the one it grabs still counts.
    fn keyboards_changed(&mut self) {
        self.input.keyboard_plugged = self.input.devices.iter().any(|d| {
            d.has_capability(DeviceCapability::Keyboard)
                && d.keyboard_has_key(KEY_A) == Ok(true)
                && !is_remapper(&d.name())
        });
        self.keyboard_attached_update();
    }

    /// A convertible in tablet mode has its keyboard folded away: as good as none.
    pub fn keyboard_attached_update(&mut self) {
        let attached = self.input.keyboard_plugged && !self.input.switches.tablet_mode;
        if attached != self.input.keyboard_attached {
            tracing::info!(
                attached,
                tablet_mode = self.input.switches.tablet_mode,
                "physical keyboard"
            );
            self.input.keyboard_attached = attached;
            self.osk_keyboard_changed();
        }
    }

    pub fn inputs_state(&self) -> Vec<subline_ipc::InputDevice> {
        self.input
            .devices
            .iter()
            .map(|d| {
                let touch = d.has_capability(DeviceCapability::Touch);
                let pointer = d.has_capability(DeviceCapability::Pointer);
                let touchpad = pointer && is_touchpad(d);
                let buttons = MouseButton::ALL
                    .into_iter()
                    .filter(|b| pointer && !touchpad && d.pointer_has_button(b.code()) == Ok(true))
                    .map(|b| b.name().to_owned())
                    .collect();
                subline_ipc::InputDevice {
                    name: d.name().into_owned(),
                    touch,
                    keyboard: d.has_capability(DeviceCapability::Keyboard)
                        && d.keyboard_has_key(KEY_A) == Ok(true),
                    pointer,
                    display: touch
                        .then(|| self.touch_display_of(d))
                        .flatten()
                        .map(|i| self.displays.list[i].output.name()),
                    contacts: self.input.edge_continue.reads(d),
                    touchpad,
                    buttons,
                }
            })
            .collect()
    }

    /// A mouse and a touchpad each take their class's knobs, a mouse those of its own over them; a
    /// touchscreen takes none.
    pub fn input_device_configure(&self, mut device: Device) {
        if !device.has_capability(DeviceCapability::Pointer) {
            return;
        }
        let touchpad = is_touchpad(&device);
        let config = if touchpad {
            PointerConfig::of_touchpad(&self.settings)
        } else {
            PointerConfig::of_mouse(&self.settings.mouse_knobs(&device.name()))
        };
        tracing::debug!(name = %device.name(), touchpad, ?config, "pointer device");
        if device.config_accel_is_available() {
            let _ = device.config_accel_set_profile(if config.flat {
                AccelProfile::Flat
            } else {
                AccelProfile::Adaptive
            });
            let _ = device.config_accel_set_speed(config.speed);
        }
        if device.config_scroll_has_natural_scroll() {
            let _ = device.config_scroll_set_natural_scroll_enabled(config.natural_scroll);
        }
        if device.config_left_handed_is_available() {
            let _ = device.config_left_handed_set(config.left_handed);
        }
        let Some(pad) = config.touchpad else { return };
        let _ = device.config_tap_set_enabled(pad.tap);
        let _ = device.config_tap_set_drag_enabled(pad.tap_drag);
        let click = match pad.click {
            Click::Default => device.config_click_default_method(),
            Click::Areas => Some(ClickMethod::ButtonAreas),
            Click::Fingers => Some(ClickMethod::Clickfinger),
        };
        if let Some(click) = click.filter(|c| device.config_click_methods().contains(c)) {
            let _ = device.config_click_set_method(click);
        }
        if device.config_dwt_is_available() {
            let _ = device.config_dwt_set_enabled(pad.disable_while_typing);
        }
        let scroll = if pad.edge_scroll {
            ScrollMethod::Edge
        } else {
            ScrollMethod::TwoFinger
        };
        if device.config_scroll_methods().contains(&scroll) {
            let _ = device.config_scroll_set_method(scroll);
        }
    }
}

/// The name `[[mouse.devices]]` knows `device` by; a touchpad has none there.
pub(super) fn mouse_name<D: smithay::backend::input::Device + 'static>(device: &D) -> String {
    let touchpad = (device as &dyn std::any::Any)
        .downcast_ref::<Device>()
        .is_some_and(is_touchpad);
    if touchpad {
        String::new()
    } else {
        device.name()
    }
}

fn is_touchpad(device: &Device) -> bool {
    device.config_tap_finger_count() > 0
}

/// What a touchpad press clicks.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Click {
    /// The touchpad's own way.
    Default,
    /// By where it lands: the bottom right is the right button.
    Areas,
    /// By how many fingers are down.
    Fingers,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TouchpadConfig {
    pub tap: bool,
    pub tap_drag: bool,
    pub click: Click,
    pub disable_while_typing: bool,
    pub edge_scroll: bool,
}

/// A pointer device's set-up from the settings: a mouse's own where it has them, else its class's.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PointerConfig {
    pub flat: bool,
    pub speed: f64,
    pub natural_scroll: bool,
    pub left_handed: bool,
    /// A touchpad's own knobs; none for a mouse (or a trackball, a trackpoint).
    pub touchpad: Option<TouchpadConfig>,
}

impl PointerConfig {
    pub fn of_mouse(s: &MouseKnobs) -> Self {
        Self {
            flat: s.choice("mouse.accel_profile") == "flat",
            speed: s.number("mouse.speed"),
            natural_scroll: s.flag("mouse.natural_scroll"),
            left_handed: s.flag("mouse.left_handed"),
            touchpad: None,
        }
    }

    pub fn of_touchpad(s: &Settings) -> Self {
        let click = match s.choice("touchpad.click_method") {
            "button_areas" => Click::Areas,
            "clickfinger" => Click::Fingers,
            _ => Click::Default,
        };
        Self {
            flat: s.choice("touchpad.accel_profile") == "flat",
            speed: s.number("touchpad.speed"),
            natural_scroll: s.flag("touchpad.natural_scroll"),
            left_handed: s.flag("touchpad.left_handed"),
            touchpad: Some(TouchpadConfig {
                tap: s.flag("touchpad.tap"),
                tap_drag: s.flag("touchpad.tap_drag"),
                click,
                disable_while_typing: s.flag("touchpad.disable_while_typing"),
                edge_scroll: s.choice("touchpad.scroll_method") == "edge",
            }),
        }
    }
}

/// How far a scroll goes, times what the device says: a finger's is the touchpad's, a wheel's
/// (and a trackpoint's) the mouse's.
pub fn scroll_factor(s: &Settings, source: AxisSource) -> f64 {
    match source {
        AxisSource::Finger => s.number("touchpad.scroll_factor"),
        _ => s.number("mouse.scroll_factor"),
    }
}

/// As `scroll_factor`, for the mouse called `mouse`, which may have its own.
pub fn scroll_factor_of(s: &Settings, source: AxisSource, mouse: &str) -> f64 {
    match source {
        AxisSource::Finger => scroll_factor(s, source),
        _ => s.mouse_knobs(mouse).number("mouse.scroll_factor"),
    }
}

/// A remapper's uinput keyboard, by the name it gives it. Not by sysfs: panels' touchscreens and
/// Bluetooth keyboards (uhid) sit under /devices/virtual too.
fn is_remapper(name: &str) -> bool {
    let name = name.to_ascii_lowercase();
    ["kanata", "keyd virtual"]
        .iter()
        .any(|n| name.starts_with(n))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_class_takes_its_own_knobs() {
        let (s, _) = Settings::parse(
            "version = 1\n[mouse]\nspeed = 0.5\naccel_profile = \"flat\"\n[touchpad]\nnatural_scroll = true\nclick_method = \"clickfinger\"\nscroll_method = \"edge\"\nscroll_factor = 2.0\n",
        );
        let mouse = PointerConfig::of_mouse(&s.mouse_knobs("a mouse"));
        assert_eq!(
            (
                mouse.flat,
                mouse.speed,
                mouse.natural_scroll,
                mouse.touchpad
            ),
            (true, 0.5, false, None)
        );
        let pad = PointerConfig::of_touchpad(&s);
        assert_eq!(
            (pad.flat, pad.speed, pad.natural_scroll),
            (false, 0.0, true)
        );
        let pad = pad.touchpad.unwrap();
        assert_eq!(
            (
                pad.tap,
                pad.tap_drag,
                pad.click,
                pad.disable_while_typing,
                pad.edge_scroll
            ),
            (true, true, Click::Fingers, true, true)
        );
        assert_eq!(
            (
                scroll_factor(&s, AxisSource::Finger),
                scroll_factor(&s, AxisSource::Wheel)
            ),
            (2.0, 1.0)
        );
    }

    #[test]
    fn remappers_by_name() {
        assert!(super::is_remapper("kanata"));
        assert!(super::is_remapper("keyd virtual keyboard"));
        assert!(!super::is_remapper("BT5.0Keyboard"));
        assert!(!super::is_remapper("keyboard"));
    }
}
