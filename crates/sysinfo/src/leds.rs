//! The LEDs under /sys/class/leds that light the way: a torch, or a camera's flash lit low, and the
//! keyboard's backlight.

use std::fs;

use crate::Root;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Torch {
    /// Its name in /sys/class/leds, "device:color:function".
    pub name: String,
    pub max: u32,
}

/// The first LED whose function is a torch or a flash (the kernel's `LED_FUNCTION_TORCH`,
/// `LED_FUNCTION_FLASH`). A camera's privacy LED tells that the camera is on and is never one.
pub fn torch(root: &Root) -> Option<Torch> {
    let mut names: Vec<String> = fs::read_dir(root.path("/sys/class/leds"))
        .ok()?
        .flatten()
        .filter_map(|e| e.file_name().into_string().ok())
        .collect();
    names.sort();
    names.into_iter().find_map(|name| {
        let function = name.rsplit(':').next()?;
        if !(function == "torch" || function.starts_with("flash")) {
            return None;
        }
        let max = fs::read_to_string(root.path(format!("/sys/class/leds/{name}/max_brightness")))
            .ok()?
            .trim()
            .parse()
            .ok()
            .filter(|m| *m > 0)?;
        Some(Torch { name, max })
    })
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KeyboardBacklight {
    /// Its name in /sys/class/leds.
    pub name: String,
    pub level: u32,
    /// Its highest level, at least 1: many have only a few.
    pub max: u32,
}

/// The first keyboard backlight (the kernel's `LED_FUNCTION_KBD_BACKLIGHT`; a second LED of the
/// same name ends in `_1`). A keyboard that comes off takes its LED along.
pub fn keyboard_backlight(root: &Root) -> Option<KeyboardBacklight> {
    root.entries("/sys/class/leds")
        .into_iter()
        .filter(|name| {
            name.rsplit(':')
                .next()
                .is_some_and(|function| function.starts_with("kbd_backlight"))
        })
        .find_map(|name| {
            let dir = format!("/sys/class/leds/{name}");
            let max: u32 = root.number(format!("{dir}/max_brightness"))?;
            let level: u32 = root.number(format!("{dir}/brightness"))?;
            (max > 0).then(|| KeyboardBacklight {
                name,
                level: level.min(max),
                max,
            })
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_keyboards_backlight_comes_and_goes_with_it() {
        let tree = crate::fixture::Tree::new();
        assert_eq!(keyboard_backlight(&tree.root()), None, "no LEDs at all");
        for (name, level, max) in [
            ("OVTI5693_00::privacy_led", "1", "1"),
            ("dead::kbd_backlight", "0", "0"),
            ("input3::capslock", "1", "1"),
        ] {
            let led = format!("sys/class/leds/{name}");
            tree.file(&format!("{led}/brightness"), level)
                .file(&format!("{led}/max_brightness"), max);
        }
        assert_eq!(
            keyboard_backlight(&tree.root()),
            None,
            "other LEDs, and one that cannot light"
        );
        let led = "sys/class/leds/surface::kbd_backlight_1";
        tree.file(&format!("{led}/brightness"), "2\n")
            .file(&format!("{led}/max_brightness"), "3\n");
        let found = Some(KeyboardBacklight {
            name: "surface::kbd_backlight_1".into(),
            level: 2,
            max: 3,
        });
        assert_eq!(keyboard_backlight(&tree.root()), found);
        fs::remove_dir_all(tree.root().path(led)).unwrap();
        assert_eq!(keyboard_backlight(&tree.root()), None, "taken off");
    }

    #[test]
    fn a_torch_is_found_and_a_privacy_led_never() {
        let dir = std::env::temp_dir().join(format!("sysinfo-leds-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        for (name, max) in [
            ("OVTI5693_00::privacy_led", "1"),
            ("surface::kbd_backlight", "3"),
            ("white:flash", "0"),
            ("white:torch", "255"),
        ] {
            let led = dir.join("sys/class/leds").join(name);
            fs::create_dir_all(&led).unwrap();
            fs::write(led.join("max_brightness"), max).unwrap();
        }
        let root = Root::new(&dir);
        assert_eq!(
            torch(&root),
            Some(Torch {
                name: "white:torch".into(),
                max: 255
            }),
            "a flash that cannot light is passed over"
        );
        fs::remove_dir_all(dir.join("sys/class/leds/white:torch")).unwrap();
        assert_eq!(torch(&root), None);
        let _ = fs::remove_dir_all(&dir);
    }
}
