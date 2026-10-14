//! logind for the power policy: PrepareForSleep and the session's Lock and Unlock heard on
//! threads of their own, and what the policy asks done (the sleep delay inhibitor, Suspend, the
//! locked hint) on another; the compositor thread never waits on the bus. The lid is the
//! policy's (a handle-lid-switch inhibitor); the power key stays as logind is set up for it.

use std::sync::mpsc;

use smithay::reexports::calloop::channel;
use zbus::{
    blocking::{Connection, Proxy},
    zvariant::{OwnedFd, OwnedObjectPath},
};

const LOGIN: &str = "org.freedesktop.login1";
const MANAGER_PATH: &str = "/org/freedesktop/login1";
const MANAGER: &str = "org.freedesktop.login1.Manager";
const SESSION: &str = "org.freedesktop.login1.Session";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Signal {
    PrepareForSleep(bool),
    Lock,
    Unlock,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Command {
    TakeDelay,
    ReleaseDelay,
    Suspend,
    LockedHint(bool),
}

pub fn start(out: channel::Sender<Signal>) -> mpsc::Sender<Command> {
    let (tx, rx) = mpsc::channel();
    let spawned = std::thread::Builder::new().name("logind".into()).spawn(move || {
        let Ok(conn) = Connection::system().inspect_err(|err| tracing::warn!(%err, "logind: no system bus")) else { return };
        let session = Proxy::new(&conn, LOGIN, MANAGER_PATH, MANAGER)
            .and_then(|m| m.call::<_, _, OwnedObjectPath>("GetSessionByPID", &(std::process::id(),)))
            .inspect_err(|err| tracing::warn!(%err, "logind: not in a session; no Lock or Unlock from it"))
            .ok();
        listen(&conn, MANAGER_PATH.to_owned(), MANAGER, "PrepareForSleep", out.clone());
        if let Some(path) = &session {
            listen(&conn, path.as_str().to_owned(), SESSION, "Lock", out.clone());
            listen(&conn, path.as_str().to_owned(), SESSION, "Unlock", out);
        }
        let lid = inhibit(&conn, "handle-lid-switch", "block");
        let mut delay: Option<OwnedFd> = None;
        while let Ok(command) = rx.recv() {
            match command {
                Command::TakeDelay if delay.is_none() => delay = inhibit(&conn, "sleep", "delay"),
                Command::TakeDelay => {}
                Command::ReleaseDelay => delay = None,
                Command::Suspend => {
                    tracing::info!("logind: suspend");
                    let called = Proxy::new(&conn, LOGIN, MANAGER_PATH, MANAGER).and_then(|m| m.call_method("Suspend", &(false,)));
                    if let Err(err) = called {
                        tracing::warn!(%err, "logind: suspend");
                    }
                }
                Command::LockedHint(locked) => {
                    if let Some(path) = &session {
                        let called = Proxy::new(&conn, LOGIN, path.as_str(), SESSION).and_then(|s| s.call_method("SetLockedHint", &(locked,)));
                        if let Err(err) = called {
                            tracing::debug!(%err, "logind: locked hint");
                        }
                    }
                }
            }
        }
        drop(lid);
    });
    if spawned.is_err() {
        tracing::warn!("logind: no thread");
    }
    tx
}

fn inhibit(conn: &Connection, what: &str, mode: &str) -> Option<OwnedFd> {
    let why = match what {
        "sleep" => "The lock screen shows before sleeping",
        _ => "subline does what the lid's knob says",
    };
    Proxy::new(conn, LOGIN, MANAGER_PATH, MANAGER)
        .and_then(|m| m.call::<_, _, OwnedFd>("Inhibit", &(what, "subline", why, mode)))
        .inspect_err(|err| tracing::warn!(%err, what, "logind: inhibit"))
        .ok()
}

/// `member` of `interface` at `path`, each one sent on as a Signal, on a thread of its own.
fn listen(conn: &Connection, path: String, interface: &'static str, member: &'static str, out: channel::Sender<Signal>) {
    let conn = conn.clone();
    let spawned = std::thread::Builder::new().name(format!("logind-{member}")).spawn(move || {
        let Ok(proxy) = Proxy::new(&conn, LOGIN, path.as_str(), interface) else { return };
        let Ok(signals) = proxy.receive_signal(member).inspect_err(|err| tracing::warn!(%err, member, "logind: signal")) else { return };
        for message in signals {
            let signal = match member {
                "PrepareForSleep" => match message.body().deserialize::<bool>() {
                    Ok(going) => Signal::PrepareForSleep(going),
                    Err(_) => continue,
                },
                "Lock" => Signal::Lock,
                _ => Signal::Unlock,
            };
            tracing::info!(?signal, "logind");
            if out.send(signal).is_err() {
                return;
            }
        }
    });
    if spawned.is_err() {
        tracing::warn!(member, "logind: no thread");
    }
}
