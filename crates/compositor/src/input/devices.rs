use smithay::reexports::input::{Device, DeviceCapability};

use crate::state::Subline;

const KEY_A: u32 = 30;

impl Subline {
    pub fn input_device_added(&mut self, device: Device) {
        self.input_devices.push(device.clone());
        if device.has_capability(DeviceCapability::Touch) {
            // Safety: libinput's udev context is the one the device came from.
            let usb = unsafe { device.udev_device() }.is_some_and(|d| d.property_value("ID_BUS").is_some_and(|b| b == "usb"));
            self.touchscreens.push((device.clone(), usb));
        }
        self.input_device_configure(device);
        self.keyboards_changed();
    }

    pub fn input_device_removed(&mut self, device: &Device) {
        self.input_devices.retain(|d| d != device);
        self.touchscreens.retain(|(d, _)| d != device);
        self.keyboards_changed();
    }

    /// The tablet's buttons (power, volume, the headset jack) are keyboards to libinput too; a
    /// keyboard to type on has letters. A remapper's (kanata, keyd) uinput keyboard is always
    /// there, whether a keyboard is or not: the one it grabs still counts.
    fn keyboards_changed(&mut self) {
        self.keyboard_plugged = self.input_devices.iter().any(|d| {
            d.has_capability(DeviceCapability::Keyboard) && d.keyboard_has_key(KEY_A) == Ok(true) && !is_remapper(&d.name())
        });
        self.keyboard_attached_update();
    }

    /// A convertible in tablet mode has its keyboard folded away: as good as none.
    pub fn keyboard_attached_update(&mut self) {
        let attached = self.keyboard_plugged && !self.switches.tablet_mode;
        if attached != self.keyboard_attached {
            tracing::info!(attached, tablet_mode = self.switches.tablet_mode, "physical keyboard");
            self.keyboard_attached = attached;
            self.osk_keyboard_changed();
        }
    }

    pub fn inputs_state(&self) -> Vec<subline_ipc::InputDevice> {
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

    pub fn input_device_configure(&self, mut device: Device) {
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
