//! BlueZ on the system bus, asked: its objects read, a device connected, disconnected or paired.
//! Every call here waits until the device answers, so it is made on a thread that may wait.

use zbus::{blocking::Connection, fdo::ManagedObjects};

use crate::proxy;

pub const BLUEZ: &str = "org.bluez";
pub const ADAPTER: &str = "org.bluez.Adapter1";
pub const DEVICE: &str = "org.bluez.Device1";

/// Everything BlueZ has: `bluetooth::read` makes the adapter and the devices of it.
pub fn objects(conn: &Connection) -> zbus::Result<ManagedObjects> {
    proxy(conn, BLUEZ, "/", "org.freedesktop.DBus.ObjectManager")?.call("GetManagedObjects", &())
}

pub fn connect(conn: &Connection, device: &str) -> zbus::Result<()> {
    proxy(conn, BLUEZ, device, DEVICE)?
        .call_method("Connect", &())
        .map(drop)
}

pub fn disconnect(conn: &Connection, device: &str) -> zbus::Result<()> {
    proxy(conn, BLUEZ, device, DEVICE)?
        .call_method("Disconnect", &())
        .map(drop)
}

/// What of pairing did not work.
#[derive(Debug)]
pub enum PairError {
    Pair(zbus::Error),
    /// Paired, and it would not connect.
    Connect(zbus::Error),
}

/// Pairs `device`, trusts it and connects it. One paired already is only trusted and
/// connected. `paired` is called once it is paired, before the rest. Untrusted it still
/// connects now, only coming back by itself needs it: that error is given back with success.
pub fn pair(
    conn: &Connection,
    device: &str,
    paired: impl FnOnce(),
) -> Result<Option<zbus::Error>, PairError> {
    let p = proxy(conn, BLUEZ, device, DEVICE).map_err(PairError::Pair)?;
    match p.call_method("Pair", &()) {
        Err(zbus::Error::MethodError(name, _, _))
            if name.as_str() == "org.bluez.Error.AlreadyExists" => {}
        other => drop(other.map_err(PairError::Pair)?),
    }
    paired();
    let untrusted = p.set_property("Trusted", true).err().map(zbus::Error::from);
    p.call_method("Connect", &()).map_err(PairError::Connect)?;
    Ok(untrusted)
}
