//! iio-sensor-proxy's accelerometer for automatic rotation: claimed only while the screen is on
//! and rotation is not locked, so the sensor (on this tablet a DSP streaming samples) can rest.
//! Each claim reads the orientation at once; then `AccelerometerOrientation` is sent on as it
//! changes. The bus is met on threads of its own.

use std::{collections::HashMap, sync::mpsc};

use smithay::reexports::calloop::channel;
use zbus::{
    blocking::{Connection, Proxy},
    zvariant::OwnedValue,
};

use crate::rotation::Rotation;

const NAME: &str = "net.hadess.SensorProxy";
const PATH: &str = "/net/hadess/SensorProxy";

pub use super::light::Command;

pub fn start(out: channel::Sender<Rotation>) -> mpsc::Sender<Command> {
    let (tx, rx) = mpsc::channel();
    let spawned = std::thread::Builder::new().name("accel".into()).spawn(move || {
        let Ok(conn) = Connection::system().inspect_err(|err| tracing::warn!(%err, "accelerometer: no system bus")) else { return };
        let Ok(proxy) = Proxy::new(&conn, NAME, PATH, NAME) else { return };
        let mut listening = false;
        let mut claimed = false;
        while let Ok(command) = rx.recv() {
            match command {
                Command::Claim if !claimed => {
                    if !proxy.get_property::<bool>("HasAccelerometer").unwrap_or(false) {
                        tracing::info!("accelerometer: none (iio-sensor-proxy); auto-rotate is off");
                        continue;
                    }
                    if !listening {
                        listening = true;
                        listen(&conn, out.clone());
                    }
                    match proxy.call_method("ClaimAccelerometer", &()) {
                        Ok(_) => {
                            claimed = true;
                            tracing::debug!("accelerometer: claimed");
                            if let Some(rotation) = proxy.get_property::<String>("AccelerometerOrientation").ok().and_then(|o| Rotation::from_sensor(&o)) {
                                let _ = out.send(rotation);
                            }
                        }
                        Err(err) => tracing::warn!(%err, "accelerometer: not claimed"),
                    }
                }
                Command::Release if claimed => {
                    claimed = false;
                    tracing::debug!("accelerometer: released");
                    if let Err(err) = proxy.call_method("ReleaseAccelerometer", &()) {
                        tracing::debug!(%err, "accelerometer: release");
                    }
                }
                _ => {}
            }
        }
    });
    if spawned.is_err() {
        tracing::warn!("accelerometer: no thread");
    }
    tx
}

/// Each orientation the proxy tells, sent on.
fn listen(conn: &Connection, out: channel::Sender<Rotation>) {
    let conn = conn.clone();
    let spawned = std::thread::Builder::new().name("accel-orientation".into()).spawn(move || {
        let Ok(props) = Proxy::new(&conn, NAME, PATH, "org.freedesktop.DBus.Properties") else { return };
        let Ok(signals) = props.receive_signal("PropertiesChanged").inspect_err(|err| tracing::warn!(%err, "accelerometer: signal")) else { return };
        for message in signals {
            let Ok((_, changed, _)) = message.body().deserialize::<(String, HashMap<String, OwnedValue>, Vec<String>)>() else { continue };
            let Some(rotation) = changed.get("AccelerometerOrientation").and_then(|v| String::try_from(v.clone()).ok()).and_then(|o| Rotation::from_sensor(&o)) else { continue };
            if out.send(rotation).is_err() {
                return;
            }
        }
    });
    if spawned.is_err() {
        tracing::warn!("accelerometer: no listening thread");
    }
}
