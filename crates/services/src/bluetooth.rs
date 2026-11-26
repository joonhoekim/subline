//! Bluetooth as BlueZ tells it: the adapter, and its devices, paired ones and the ones around.

use std::collections::HashMap;

use zbus::{
    fdo::ManagedObjects,
    zvariant::{OwnedObjectPath, OwnedValue},
};

const ADAPTER: &str = "org.bluez.Adapter1";
const DEVICE: &str = "org.bluez.Device1";
const BATTERY: &str = "org.bluez.Battery1";

type Props = HashMap<String, OwnedValue>;

fn get<T: TryFrom<OwnedValue>>(props: &Props, key: &str) -> Option<T> {
    props.get(key)?.try_clone().ok()?.try_into().ok()
}

#[derive(Clone, Debug, PartialEq)]
pub struct Adapter {
    pub path: String,
    pub powered: bool,
    pub discovering: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Device {
    pub path: String,
    pub alias: String,
    pub named: bool,
    pub icon: String,
    pub paired: bool,
    pub connected: bool,
    pub rssi: Option<i16>,
    /// What it tells of its battery [%].
    pub battery: Option<u8>,
}

/// The adapter to show (hci0, else the first) and its devices.
pub fn read(objects: &ManagedObjects) -> (Option<Adapter>, Vec<Device>) {
    let iface = |path: &OwnedObjectPath, name: &str| -> Option<Props> {
        objects
            .get(path)?
            .iter()
            .find(|(n, _)| n.as_str() == name)
            .map(|(_, p)| {
                p.iter()
                    .filter_map(|(k, v)| Some((k.clone(), v.try_clone().ok()?)))
                    .collect()
            })
    };
    let mut adapters: Vec<Adapter> = objects
        .keys()
        .filter_map(|path| {
            let p = iface(path, ADAPTER)?;
            Some(Adapter {
                path: path.to_string(),
                powered: get(&p, "Powered").unwrap_or(false),
                discovering: get(&p, "Discovering").unwrap_or(false),
            })
        })
        .collect();
    adapters.sort_by_key(|a| (a.path != "/org/bluez/hci0", a.path.clone()));
    let Some(adapter) = adapters.into_iter().next() else {
        return (None, Vec::new());
    };
    let devices = objects
        .keys()
        .filter_map(|path| {
            let p = iface(path, DEVICE)?;
            if get::<OwnedObjectPath>(&p, "Adapter")?.as_str() != adapter.path {
                return None;
            }
            Some(Device {
                path: path.to_string(),
                alias: get(&p, "Alias").unwrap_or_default(),
                named: p.contains_key("Name"),
                icon: icon(&get::<String>(&p, "Icon").unwrap_or_default()).to_owned(),
                paired: get(&p, "Paired").unwrap_or(false),
                connected: get(&p, "Connected").unwrap_or(false),
                rssi: get(&p, "RSSI"),
                battery: iface(path, BATTERY).and_then(|b| get(&b, "Percentage")),
            })
        })
        .collect();
    (Some(adapter), devices)
}

/// A symbolic icon for BlueZ's device icon name (freedesktop names without "-symbolic").
pub fn icon(name: &str) -> &'static str {
    match name {
        "input-keyboard" => "input-keyboard-symbolic",
        "input-mouse" => "input-mouse-symbolic",
        "input-gaming" => "input-gaming-symbolic",
        "input-tablet" => "input-tablet-symbolic",
        "audio-headset" => "audio-headset-symbolic",
        "audio-headphones" => "audio-headphones-symbolic",
        "audio-card" => "audio-speakers-symbolic",
        "phone" => "phone-symbolic",
        "computer" => "computer-symbolic",
        "printer" => "printer-symbolic",
        "video-display" => "video-display-symbolic",
        n if n.starts_with("camera") => "camera-photo-symbolic",
        _ => "bluetooth-symbolic",
    }
}

/// Paired devices by name; others that have a name, strongest first, unseen ones last.
pub fn split(devices: &[Device]) -> (Vec<&Device>, Vec<&Device>) {
    let mut mine: Vec<&Device> = devices.iter().filter(|d| d.paired).collect();
    mine.sort_by(|a, b| a.alias.cmp(&b.alias).then(a.path.cmp(&b.path)));
    let mut others: Vec<&Device> = devices.iter().filter(|d| !d.paired && d.named).collect();
    others.sort_by(|a, b| {
        b.rssi
            .unwrap_or(i16::MIN)
            .cmp(&a.rssi.unwrap_or(i16::MIN))
            .then(a.alias.cmp(&b.alias))
    });
    (mine, others)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn device(path: &str, alias: &str, paired: bool, named: bool, rssi: Option<i16>) -> Device {
        Device {
            path: path.to_owned(),
            alias: alias.to_owned(),
            named,
            icon: String::new(),
            paired,
            connected: false,
            rssi,
            battery: None,
        }
    }

    #[test]
    fn paired_by_name_others_by_signal() {
        let devices = vec![
            device("/a", "키보드", true, true, None),
            device("/b", "마우스", true, true, Some(-40)),
            device("/c", "먼 스피커", false, true, Some(-90)),
            device("/d", "가까운 폰", false, true, Some(-50)),
            device("/e", "D6-5A-55", false, false, Some(-30)),
            device("/f", "어제 본 것", false, true, None),
        ];
        let (mine, others) = split(&devices);
        assert_eq!(
            mine.iter().map(|d| d.path.as_str()).collect::<Vec<_>>(),
            ["/b", "/a"]
        );
        assert_eq!(
            others.iter().map(|d| d.path.as_str()).collect::<Vec<_>>(),
            ["/d", "/c", "/f"]
        );
    }

    #[test]
    fn icons() {
        assert_eq!(icon("input-keyboard"), "input-keyboard-symbolic");
        assert_eq!(icon("camera-video"), "camera-photo-symbolic");
        assert_eq!(icon(""), "bluetooth-symbolic");
    }
}
