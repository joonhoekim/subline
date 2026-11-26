//! logind for the power policy: PrepareForSleep, PrepareForShutdown and the session's Lock and
//! Unlock heard on threads of their own, and what the policy asks done (the sleep and shutdown
//! delay inhibitors, Suspend, the locked hint) on another; the compositor thread never waits on
//! the bus. The lid is the policy's (a handle-lid-switch inhibitor); the power key is too where
//! `power.key_logind` says (a handle-power-key inhibitor), else it stays as logind is set up for
//! it.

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

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Signal {
    PrepareForSleep(bool),
    PrepareForShutdown(bool),
    Lock,
    Unlock,
    /// The logind session whose Lock and Unlock are heard, by its id.
    Session(Option<String>),
    /// logind turned the suspend down: why.
    SuspendFailed(String),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Command {
    TakeDelay,
    ReleaseDelay,
    /// The shutdown delay inhibitor held or let go: held until the arrangement is saved.
    ShutdownDelay(bool),
    Suspend,
    LockedHint(bool),
    PowerKey(subline_power::KeyLogind),
}

pub fn start(out: channel::Sender<Signal>) -> mpsc::Sender<Command> {
    let (tx, rx) = mpsc::channel();
    let spawned = std::thread::Builder::new().name("logind".into()).spawn(move || {
        let Ok(conn) = Connection::system().inspect_err(|err| tracing::warn!(%err, "logind: no system bus")) else { return };
        let session = Proxy::new(&conn, LOGIN, MANAGER_PATH, MANAGER)
            .and_then(|m| m.call::<_, _, OwnedObjectPath>("GetSessionByPID", &(std::process::id(),)))
            .inspect_err(|err| tracing::warn!(%err, "logind: not in a session; no Lock or Unlock from it"))
            .ok();
        let id = session.as_ref().and_then(|path| Proxy::new(&conn, LOGIN, path.as_str(), SESSION).and_then(|s| s.get_property::<String>("Id")).ok());
        let _ = out.send(Signal::Session(id));
        let told = out.clone();
        listen(&conn, MANAGER_PATH.to_owned(), MANAGER, "PrepareForSleep", out.clone());
        listen(&conn, MANAGER_PATH.to_owned(), MANAGER, "PrepareForShutdown", out.clone());
        if let Some(path) = &session {
            listen(&conn, path.as_str().to_owned(), SESSION, "Lock", out.clone());
            listen(&conn, path.as_str().to_owned(), SESSION, "Unlock", out);
        }
        let lid = inhibit(&conn, "handle-lid-switch", "block");
        let mut delay: Option<OwnedFd> = None;
        let mut shutdown = inhibit(&conn, "shutdown", "delay");
        let mut key: Option<OwnedFd> = None;
        while let Ok(command) = rx.recv() {
            match command {
                Command::PowerKey(mode) => {
                    let handled = Proxy::new(&conn, LOGIN, MANAGER_PATH, MANAGER).and_then(|m| m.get_property::<String>("HandlePowerKey")).ok();
                    let take = mode.takes(handled.as_deref());
                    tracing::info!(?mode, handled, take, "logind: the power key");
                    if !take {
                        key = None;
                    } else if key.is_none() {
                        key = inhibit(&conn, "handle-power-key", "block");
                    }
                }
                Command::TakeDelay if delay.is_none() => delay = inhibit(&conn, "sleep", "delay"),
                Command::TakeDelay => {}
                Command::ReleaseDelay => delay = None,
                Command::ShutdownDelay(true) if shutdown.is_none() => shutdown = inhibit(&conn, "shutdown", "delay"),
                Command::ShutdownDelay(true) => {}
                Command::ShutdownDelay(false) => shutdown = None,
                Command::Suspend => {
                    tracing::info!("logind: suspend");
                    let called = Proxy::new(&conn, LOGIN, MANAGER_PATH, MANAGER).and_then(|m| m.call_method("Suspend", &(false,)));
                    if let Err(err) = called {
                        tracing::warn!(%err, "logind: suspend");
                        let _ = told.send(Signal::SuspendFailed(err.to_string()));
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
        drop((lid, key, shutdown));
    });
    if spawned.is_err() {
        tracing::warn!("logind: no thread");
    }
    tx
}

/// The login screen's: PrepareForSleep only, and no inhibitors.
pub fn watch_sleep(out: channel::Sender<Signal>) {
    let spawned = std::thread::Builder::new()
        .name("logind".into())
        .spawn(move || {
            let Ok(conn) = Connection::system()
                .inspect_err(|err| tracing::warn!(%err, "logind: no system bus"))
            else {
                return;
            };
            listen(
                &conn,
                MANAGER_PATH.to_owned(),
                MANAGER,
                "PrepareForSleep",
                out,
            );
        });
    if spawned.is_err() {
        tracing::warn!("logind: no thread");
    }
}

fn inhibit(conn: &Connection, what: &str, mode: &str) -> Option<OwnedFd> {
    let why = match what {
        "sleep" => "The lock screen shows before sleeping",
        "shutdown" => "The windows' arrangement is saved before the apps close",
        "handle-power-key" => "subline does what the power key's knob says",
        _ => "subline does what the lid's knob says",
    };
    Proxy::new(conn, LOGIN, MANAGER_PATH, MANAGER)
        .and_then(|m| m.call::<_, _, OwnedFd>("Inhibit", &(what, "subline", why, mode)))
        .inspect_err(|err| tracing::warn!(%err, what, "logind: inhibit"))
        .ok()
}

/// `member` of `interface` at `path`, each one sent on as a Signal, on a thread of its own.
fn listen(
    conn: &Connection,
    path: String,
    interface: &'static str,
    member: &'static str,
    out: channel::Sender<Signal>,
) {
    let conn = conn.clone();
    let spawned = std::thread::Builder::new()
        .name(format!("logind-{member}"))
        .spawn(move || {
            let Ok(proxy) = Proxy::new(&conn, LOGIN, path.as_str(), interface) else {
                return;
            };
            let Ok(signals) = proxy
                .receive_signal(member)
                .inspect_err(|err| tracing::warn!(%err, member, "logind: signal"))
            else {
                return;
            };
            for message in signals {
                let signal = match member {
                    "PrepareForSleep" | "PrepareForShutdown" => match message
                        .body()
                        .deserialize::<bool>()
                    {
                        Ok(going) if member == "PrepareForSleep" => Signal::PrepareForSleep(going),
                        Ok(going) => Signal::PrepareForShutdown(going),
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
