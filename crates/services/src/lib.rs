//! NetworkManager, BlueZ and PipeWire for the shell and the settings app: what they tell made
//! into the lists both show (Wi-Fi networks, Bluetooth devices, sound devices, a radio's way on
//! or off), and the asking itself (`nm`, `bluez`), which waits for the service.

pub mod audio;
pub mod bluetooth;
pub mod bluez;
pub mod nm;
pub mod radio;
pub mod wifi;

/// A proxy that reads properties when asked: these are made, read once and dropped, and a
/// caching one would subscribe to changes and fetch every property first.
pub fn proxy<'a, P>(
    conn: &zbus::blocking::Connection,
    dest: &'a str,
    path: P,
    iface: &'a str,
) -> zbus::Result<zbus::blocking::Proxy<'a>>
where
    P: TryInto<zbus::zvariant::ObjectPath<'a>>,
    P::Error: Into<zbus::Error>,
{
    zbus::blocking::proxy::Builder::new(conn)
        .destination(dest)?
        .path(path)?
        .interface(iface)?
        .cache_properties(zbus::proxy::CacheProperties::No)
        .build()
}
