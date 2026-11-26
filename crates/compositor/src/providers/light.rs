//! iio-sensor-proxy's ambient light for automatic brightness: claimed and let go as the
//! compositor says, its `LightLevel` sent on as it changes. The bus is met on threads of its own.

use std::{collections::HashMap, sync::mpsc};

use smithay::reexports::calloop::channel;
use zbus::{
    blocking::{Connection, Proxy},
    zvariant::OwnedValue,
};

const NAME: &str = "net.hadess.SensorProxy";
const PATH: &str = "/net/hadess/SensorProxy";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Command {
    Claim,
    Release,
}

pub fn start(out: channel::Sender<f64>) -> mpsc::Sender<Command> {
    let (tx, rx) = mpsc::channel();
    let spawned = std::thread::Builder::new().name("light".into()).spawn(move || {
        let Ok(conn) = Connection::system().inspect_err(|err| tracing::warn!(%err, "light: no system bus")) else { return };
        let Ok(proxy) = Proxy::new(&conn, NAME, PATH, NAME) else { return };
        let mut listening = false;
        while let Ok(command) = rx.recv() {
            match command {
                Command::Claim => {
                    if !proxy.get_property::<bool>("HasAmbientLight").unwrap_or(false) {
                        tracing::info!("light: no ambient light sensor (iio-sensor-proxy); automatic brightness does nothing");
                        continue;
                    }
                    if !listening {
                        listening = true;
                        listen(&conn, out.clone());
                    }
                    match proxy.call_method("ClaimLight", &()) {
                        Ok(_) => {
                            tracing::info!("light: claimed");
                            if let Ok(level) = proxy.get_property::<f64>("LightLevel") {
                                let _ = out.send(level);
                            }
                        }
                        Err(err) => tracing::warn!(%err, "light: not claimed"),
                    }
                }
                Command::Release => {
                    if let Err(err) = proxy.call_method("ReleaseLight", &()) {
                        tracing::debug!(%err, "light: release");
                    }
                }
            }
        }
    });
    if spawned.is_err() {
        tracing::warn!("light: no thread");
    }
    tx
}

/// Each `LightLevel` the proxy tells, sent on.
fn listen(conn: &Connection, out: channel::Sender<f64>) {
    let conn = conn.clone();
    let spawned = std::thread::Builder::new()
        .name("light-level".into())
        .spawn(move || {
            let Ok(props) = Proxy::new(&conn, NAME, PATH, "org.freedesktop.DBus.Properties") else {
                return;
            };
            let Ok(signals) = props
                .receive_signal("PropertiesChanged")
                .inspect_err(|err| tracing::warn!(%err, "light: signal"))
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
                let Some(level) = changed
                    .get("LightLevel")
                    .and_then(|v| f64::try_from(v).ok())
                else {
                    continue;
                };
                if out.send(level).is_err() {
                    return;
                }
            }
        });
    if spawned.is_err() {
        tracing::warn!("light: no listening thread");
    }
}
