use crate::state::Subline;

const KEY_MUTE: u32 = 113;
const KEY_VOLUMEDOWN: u32 = 114;
const KEY_VOLUMEUP: u32 = 115;
const KEY_POWER: u32 = 116;

impl Subline {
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
}
