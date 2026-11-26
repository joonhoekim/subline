//! BlueZ followed by its signals on a thread of its own: the adapter's power, its devices and
//! whether one is connected, read again whenever BlueZ says something changed. Nothing polls.

use std::time::Duration;

use smithay::reexports::calloop::channel;
use zbus::{
    MatchRule,
    blocking::{Connection, MessageIterator, fdo::DBusProxy},
    message::Type,
};

use subline_services::bluez::BLUEZ;

use super::{Bluetooth, Update};

pub fn start(out: channel::Sender<Update>) {
    std::thread::Builder::new()
        .name("bluez".into())
        .spawn(move || {
            if let Err(err) = run(&out) {
                tracing::warn!(%err, "bluez");
            }
        })
        .expect("bluez thread");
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

fn run(out: &channel::Sender<Update>) -> zbus::Result<()> {
    // As media: signals and calls on connections of their own.
    let conn = Connection::system()?;
    let calls = Connection::system()?;
    let rules = [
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
        MatchRule::builder()
            .msg_type(Type::Signal)
            .sender("org.freedesktop.DBus")?
            .member("NameOwnerChanged")?
            .arg(0, BLUEZ)?
            .build(),
    ];
    let messages = MessageIterator::from(&conn);
    let matches = DBusProxy::new(&conn)?;
    for rule in rules {
        matches.add_match_rule(rule)?;
    }
    let mut sent = read(&calls);
    out.send(Update::Bluetooth(sent.clone()))
        .map_err(|_| zbus::Error::InvalidReply)?;
    let (tx, rx) = std::sync::mpsc::channel::<()>();
    // Signals come in bursts (a scan, a connection's many properties): one read after each lull.
    std::thread::Builder::new()
        .name("bluez-signals".into())
        .spawn(move || {
            for message in messages {
                if message.is_ok_and(|m| m.message_type() == Type::Signal) && tx.send(()).is_err() {
                    return;
                }
            }
        })
        .expect("bluez signal thread");
    while rx.recv().is_ok() {
        while rx.recv_timeout(Duration::from_millis(50)).is_ok() {}
        let now = read(&calls);
        if now != sent {
            sent = now;
            if out.send(Update::Bluetooth(sent.clone())).is_err() {
                break;
            }
        }
    }
    Ok(())
}
