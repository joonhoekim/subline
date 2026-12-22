//! BlueZ followed by its signals on a thread of its own: the adapter's power, its devices and
//! whether one is connected, read again whenever BlueZ says something changed. Nothing polls.

use smithay::reexports::calloop::channel;
use zbus::{MatchRule, blocking::Connection, message::Type};

use subline_services::bluez::BLUEZ;

use super::{Bluetooth, Update, follow::Followed};

pub fn start(out: channel::Sender<Update>) {
    Followed {
        name: "bluez",
        service: BLUEZ,
        rules,
        read,
    }
    .start(move |bluetooth| out.send(Update::Bluetooth(bluetooth)).is_ok());
}

fn rules() -> zbus::Result<Vec<MatchRule<'static>>> {
    Ok(vec![
        MatchRule::builder()
            .msg_type(Type::Signal)
            .sender(BLUEZ)?
            .interface("org.freedesktop.DBus.ObjectManager")?
            .build(),
        MatchRule::builder()
            .msg_type(Type::Signal)
            .sender(BLUEZ)?
            .interface("org.freedesktop.DBus.Properties")?
            .member("PropertiesChanged")?
            .build(),
    ])
}

fn read(conn: &Connection) -> Bluetooth {
    let objects = subline_services::bluez::objects(conn).unwrap_or_default();
    let (adapter, devices) = subline_services::bluetooth::read(&objects);
    let Some(adapter) = adapter else {
        return Bluetooth::default();
    };
    let on = adapter.powered;
    Bluetooth {
        on: Some(on),
        connected: on && devices.iter().any(|d| d.connected),
        devices,
        adapter: Some(adapter.path),
    }
}
