//! The system's battery (power_supply, not a device's such as a keyboard's) and the backlight,
//! the first of each kind.

use std::time::Instant;

use crate::{Availability, Root, Sampler};

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Battery {
    /// 0..100.
    pub percent: f64,
    pub charge: Charge,
    /// Whether a supply (the mains, USB) feeds the machine; None where none says.
    pub plugged: Option<bool>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Charge {
    Charging,
    Discharging,
    Full,
    /// Plugged in but held (a charge limit), or the supply does not say.
    NotCharging,
}

impl Battery {
    /// On the charger, though the battery may run down all the same: held at a charge limit or
    /// out-drawn by the load. Where no supply says, what the battery does tells.
    pub fn on_ac(&self) -> bool {
        self.plugged.unwrap_or(self.charge != Charge::Discharging)
    }

    fn plugged(root: &Root) -> Option<bool> {
        root.entries("/sys/class/power_supply")
            .into_iter()
            .map(|name| format!("/sys/class/power_supply/{name}"))
            .filter(|dir| {
                root.value(format!("{dir}/type"))
                    .is_some_and(|t| t == "Mains" || t == "Wireless" || t.starts_with("USB"))
                    && root
                        .value(format!("{dir}/scope"))
                        .is_none_or(|s| s != "Device")
            })
            .filter_map(|dir| root.number::<u32>(format!("{dir}/online")))
            .map(|online| online != 0)
            .reduce(|a, b| a || b)
    }

    fn dir(root: &Root) -> Option<String> {
        root.entries("/sys/class/power_supply")
            .into_iter()
            .map(|name| format!("/sys/class/power_supply/{name}"))
            .find(|dir| {
                root.value(format!("{dir}/type"))
                    .is_some_and(|t| t == "Battery")
                    && root
                        .value(format!("{dir}/scope"))
                        .is_none_or(|s| s != "Device")
                    && root
                        .value(format!("{dir}/present"))
                        .is_none_or(|p| p != "0")
            })
    }
}

impl Sampler for Battery {
    fn probe(root: &Root) -> Availability {
        Self::dir(root).is_some().into()
    }

    fn sample(root: &Root, _prev: Option<&Self>, _at: Instant) -> Option<Self> {
        let dir = Self::dir(root)?;
        let charge = match root.value(format!("{dir}/status")).as_deref() {
            Some("Charging") => Charge::Charging,
            Some("Discharging") => Charge::Discharging,
            Some("Full") => Charge::Full,
            _ => Charge::NotCharging,
        };
        Some(Battery {
            percent: root.number(format!("{dir}/capacity"))?,
            charge,
            plugged: Self::plugged(root),
        })
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Backlight {
    pub name: String,
    pub brightness: u64,
    pub max: u64,
}

impl Backlight {
    /// 0..1 of its range.
    pub fn fraction(&self) -> f64 {
        self.brightness as f64 / self.max.max(1) as f64
    }

    /// The first backlight's name and its brightness for 0..1 of the range.
    pub fn value_for(root: &Root, fraction: f64) -> Option<(String, u64)> {
        let name = root.entries("/sys/class/backlight").into_iter().next()?;
        let max: u64 = root.number(format!("/sys/class/backlight/{name}/max_brightness"))?;
        let value = (fraction.clamp(0.0, 1.0) * max as f64).round() as u64;
        Some((name, value))
    }
}

impl Sampler for Backlight {
    fn probe(root: &Root) -> Availability {
        (!root.entries("/sys/class/backlight").is_empty()).into()
    }

    fn sample(root: &Root, _prev: Option<&Self>, _at: Instant) -> Option<Self> {
        let name = root.entries("/sys/class/backlight").into_iter().next()?;
        let dir = format!("/sys/class/backlight/{name}");
        Some(Backlight {
            brightness: root.number(format!("{dir}/brightness"))?,
            max: root.number(format!("{dir}/max_brightness"))?,
            name,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fixture::Tree;

    #[test]
    fn the_battery_among_supplies() {
        let tree = Tree::new();
        tree.file("/sys/class/power_supply/AC/type", "Mains\n")
            .file(
                "/sys/class/power_supply/hid-aa:bb:cc:dd:ee:ff-battery/type",
                "Battery\n",
            )
            .file(
                "/sys/class/power_supply/hid-aa:bb:cc:dd:ee:ff-battery/scope",
                "Device\n",
            )
            .file(
                "/sys/class/power_supply/hid-aa:bb:cc:dd:ee:ff-battery/capacity",
                "40\n",
            )
            .file("/sys/class/power_supply/hidpp_battery_0/type", "Battery\n")
            .file("/sys/class/power_supply/hidpp_battery_0/present", "0\n")
            .file("/sys/class/power_supply/qcom-battmgr-bat/type", "Battery\n")
            .file("/sys/class/power_supply/qcom-battmgr-bat/capacity", "73\n")
            .file(
                "/sys/class/power_supply/qcom-battmgr-bat/status",
                "Discharging\n",
            );
        let root = tree.root();
        assert_eq!(Battery::probe(&root), Availability::Available);
        assert_eq!(
            Battery::sample(&root, None, Instant::now()),
            Some(Battery {
                percent: 73.0,
                charge: Charge::Discharging,
                plugged: None
            })
        );
        tree.file(
            "/sys/class/power_supply/qcom-battmgr-bat/status",
            "Not charging\n",
        );
        assert_eq!(
            Battery::sample(&root, None, Instant::now()).unwrap().charge,
            Charge::NotCharging
        );
    }

    #[test]
    fn on_the_charger_is_what_the_supplies_say() {
        let tree = Tree::new();
        tree.file("/sys/class/power_supply/BAT0/type", "Battery\n")
            .file("/sys/class/power_supply/BAT0/capacity", "79\n")
            .file("/sys/class/power_supply/BAT0/status", "Discharging\n");
        let on_ac = || {
            Battery::sample(&tree.root(), None, Instant::now())
                .unwrap()
                .on_ac()
        };
        assert!(!on_ac(), "no supply: as the battery does");
        tree.file("/sys/class/power_supply/ADP1/type", "Mains\n")
            .file("/sys/class/power_supply/ADP1/online", "1\n");
        assert!(on_ac(), "running down with the charger in");
        tree.file("/sys/class/power_supply/ADP1/online", "0\n")
            .file("/sys/class/power_supply/mouse/type", "USB\n")
            .file("/sys/class/power_supply/mouse/scope", "Device\n")
            .file("/sys/class/power_supply/mouse/online", "1\n");
        assert!(!on_ac(), "a device's own does not count");
        tree.file("/sys/class/power_supply/usb/type", "USB\n")
            .file("/sys/class/power_supply/usb/online", "1\n");
        assert!(on_ac(), "one of them is enough");
        tree.file("/sys/class/power_supply/ADP1/online", "0\n")
            .file("/sys/class/power_supply/usb/online", "0\n")
            .file("/sys/class/power_supply/BAT0/status", "Not charging\n");
        assert!(!on_ac());
    }

    #[test]
    fn no_battery() {
        let tree = Tree::new();
        tree.file("/sys/class/power_supply/AC/type", "Mains\n")
            .file(
                "/sys/class/power_supply/hid-aa:bb:cc:dd:ee:ff-battery/type",
                "Battery\n",
            )
            .file(
                "/sys/class/power_supply/hid-aa:bb:cc:dd:ee:ff-battery/scope",
                "Device\n",
            )
            .file(
                "/sys/class/power_supply/hid-aa:bb:cc:dd:ee:ff-battery/capacity",
                "40\n",
            );
        assert_eq!(Battery::probe(&tree.root()), Availability::Unavailable);
        assert_eq!(Battery::sample(&tree.root(), None, Instant::now()), None);
    }

    #[test]
    fn backlight() {
        let tree = Tree::new();
        tree.file(
            "/sys/class/backlight/aw99706-backlight/brightness",
            "1024\n",
        )
        .file(
            "/sys/class/backlight/aw99706-backlight/max_brightness",
            "4095\n",
        );
        let root = tree.root();
        let b = Backlight::sample(&root, None, Instant::now()).unwrap();
        assert_eq!(b.name, "aw99706-backlight");
        assert!((b.fraction() - 1024.0 / 4095.0).abs() < 1e-9);
        assert_eq!(
            Backlight::value_for(&root, 0.5),
            Some(("aw99706-backlight".to_owned(), 2048))
        );
        assert_eq!(
            Backlight::probe(&Tree::new().root()),
            Availability::Unavailable
        );
    }
}
