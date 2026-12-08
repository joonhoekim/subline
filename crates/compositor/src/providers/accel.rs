//! iio-sensor-proxy's accelerometer for automatic rotation: claimed only while the screen is on
//! and rotation is not locked, so the sensor (on this tablet a DSP streaming samples) can rest.
//! `AccelerometerOrientation` is sent on as it changes. What the proxy holds at a claim is its
//! last reading from before it let the sensor go: it is read once the proxy has had time to
//! read again, in case nothing changed for it to tell. The bus is met on threads of its own.

use std::{
    collections::HashMap,
    sync::mpsc,
    time::{Duration, Instant},
};

use smithay::reexports::calloop::channel;
use zbus::{
    blocking::{Connection, Proxy},
    zvariant::OwnedValue,
};

use crate::rotation::Rotation;

const NAME: &str = "net.hadess.SensorProxy";
const PATH: &str = "/net/hadess/SensorProxy";
/// The proxy reads its sensor every 0.7 s from the claim on.
const FRESH_AFTER: Duration = Duration::from_millis(900);

pub use super::light::Command;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Reading {
    /// Whether the proxy has an accelerometer, as it starts and at each claim.
    There(bool),
    Turned(Rotation),
}

pub fn start(out: channel::Sender<Reading>) -> mpsc::Sender<Command> {
    let (tx, rx) = mpsc::channel();
    let spawned = std::thread::Builder::new()
        .name("accel".into())
        .spawn(move || {
            let Ok(conn) = Connection::system()
                .inspect_err(|err| tracing::warn!(%err, "accelerometer: no system bus"))
            else {
                return;
            };
            let Ok(proxy) = Proxy::new(&conn, NAME, PATH, NAME) else {
                return;
            };
            let has = || {
                proxy
                    .get_property::<bool>("HasAccelerometer")
                    .unwrap_or(false)
            };
            let _ = out.send(Reading::There(has()));
            let mut listening = false;
            let mut claimed = false;
            let mut read_at: Option<Instant> = None;
            loop {
                let command = match read_at {
                    None => rx.recv().map_err(|_| mpsc::RecvTimeoutError::Disconnected),
                    Some(at) => rx.recv_timeout(at.saturating_duration_since(Instant::now())),
                };
                let command = match command {
                    Ok(command) => command,
                    Err(mpsc::RecvTimeoutError::Timeout) => {
                        read_at = None;
                        if let Some(rotation) = proxy
                            .get_property::<String>("AccelerometerOrientation")
                            .ok()
                            .and_then(|o| Rotation::from_sensor(&o))
                        {
                            let _ = out.send(Reading::Turned(rotation));
                        }
                        continue;
                    }
                    Err(mpsc::RecvTimeoutError::Disconnected) => break,
                };
                match command {
                    Command::Claim if !claimed => {
                        let has = has();
                        let _ = out.send(Reading::There(has));
                        if !has {
                            tracing::info!(
                                "accelerometer: none (iio-sensor-proxy); auto-rotate is off"
                            );
                            continue;
                        }
                        if !listening {
                            listening = true;
                            listen(&conn, out.clone());
                        }
                        match proxy.call_method("ClaimAccelerometer", &()) {
                            Ok(_) => {
                                claimed = true;
                                read_at = Some(Instant::now() + FRESH_AFTER);
                                tracing::debug!("accelerometer: claimed");
                            }
                            Err(err) => tracing::warn!(%err, "accelerometer: not claimed"),
                        }
                    }
                    Command::Release if claimed => {
                        claimed = false;
                        read_at = None;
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
fn listen(conn: &Connection, out: channel::Sender<Reading>) {
    let conn = conn.clone();
    let spawned = std::thread::Builder::new()
        .name("accel-orientation".into())
        .spawn(move || {
            let Ok(props) = Proxy::new(&conn, NAME, PATH, "org.freedesktop.DBus.Properties") else {
                return;
            };
            let Ok(signals) = props
                .receive_signal("PropertiesChanged")
                .inspect_err(|err| tracing::warn!(%err, "accelerometer: signal"))
            else {
                return;
            };
            for message in signals {
                let Ok((_, changed, _)) =
                    message
                        .body()
                        .deserialize::<(String, HashMap<String, OwnedValue>, Vec<String>)>()
                else {
                    continue;
                };
                let Some(rotation) = changed
                    .get("AccelerometerOrientation")
                    .and_then(|v| String::try_from(v.clone()).ok())
                    .and_then(|o| Rotation::from_sensor(&o))
                else {
                    continue;
                };
                if out.send(Reading::Turned(rotation)).is_err() {
                    return;
                }
            }
        });
    if spawned.is_err() {
        tracing::warn!("accelerometer: no listening thread");
    }
}
