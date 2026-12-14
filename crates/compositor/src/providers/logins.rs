//! The logins from other machines as logind has them: its sessions whose `Remote` is true and
//! that are not closing, read again whenever logind says a session came, went or changed state.
//! Nothing polls.

use std::{collections::HashMap, time::Duration};

use smithay::reexports::calloop::channel;
use zbus::{
    MatchRule,
    blocking::{Connection, MessageIterator, fdo::DBusProxy},
    message::Type,
    zvariant::{OwnedObjectPath, OwnedValue},
};

use super::Update;

const LOGIN: &str = "org.freedesktop.login1";
const MANAGER_PATH: &str = "/org/freedesktop/login1";
const MANAGER: &str = "org.freedesktop.login1.Manager";
const SESSION: &str = "org.freedesktop.login1.Session";

/// A session logged in from another machine.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Login {
    pub id: String,
    pub user: String,
    /// Where it came from; empty where logind was not told.
    pub host: String,
    /// When it began, seconds since the epoch.
    pub since: i64,
}

pub fn start(out: channel::Sender<Update>) {
    let spawned = std::thread::Builder::new()
        .name("logins".into())
        .spawn(move || {
            if let Err(err) = run(&out) {
                tracing::warn!(%err, "logins");
            }
        });
    if spawned.is_err() {
        tracing::warn!("logins: no thread");
    }
}

type Props = HashMap<String, OwnedValue>;

fn get<T: TryFrom<OwnedValue>>(props: &Props, key: &str) -> Option<T> {
    props.get(key)?.try_clone().ok()?.try_into().ok()
}

fn read(conn: &Connection) -> Vec<Login> {
    let sessions = conn
        .call_method(
            Some(LOGIN),
            MANAGER_PATH,
            Some(MANAGER),
            "ListSessions",
            &(),
        )
        .and_then(|reply| {
            reply
                .body()
                .deserialize::<Vec<(String, u32, String, String, OwnedObjectPath)>>()
        });
    let sessions = match sessions {
        Ok(sessions) => sessions,
        Err(err) => {
            tracing::debug!(%err, "logins: no sessions");
            return Vec::new();
        }
    };
    let mut logins: Vec<Login> = sessions
        .into_iter()
        .filter_map(|(id, _, user, _, path)| {
            let props: Props = conn
                .call_method(
                    Some(LOGIN),
                    path.as_str(),
                    Some("org.freedesktop.DBus.Properties"),
                    "GetAll",
                    &(SESSION,),
                )
                .and_then(|reply| reply.body().deserialize())
                .ok()?;
            let remote = get::<bool>(&props, "Remote")?;
            let closing = get::<String>(&props, "State").as_deref() == Some("closing");
            (remote && !closing).then(|| Login {
                id,
                user: get(&props, "Name").unwrap_or(user),
                host: get(&props, "RemoteHost").unwrap_or_default(),
                since: (get::<u64>(&props, "Timestamp").unwrap_or(0) / 1_000_000) as i64,
            })
        })
        .collect();
    logins.sort_by(|a, b| a.since.cmp(&b.since).then_with(|| a.id.cmp(&b.id)));
    logins
}

fn run(out: &channel::Sender<Update>) -> zbus::Result<()> {
    // As bluez: signals and calls on connections of their own.
    let conn = Connection::system()?;
    let calls = Connection::system()?;
    let rules = [
        MatchRule::builder()
            .msg_type(Type::Signal)
            .sender(LOGIN)?
            .interface(MANAGER)?
            .member("SessionNew")?
            .build(),
        MatchRule::builder()
            .msg_type(Type::Signal)
            .sender(LOGIN)?
            .interface(MANAGER)?
            .member("SessionRemoved")?
            .build(),
        MatchRule::builder()
            .msg_type(Type::Signal)
            .sender(LOGIN)?
            .interface("org.freedesktop.DBus.Properties")?
            .member("PropertiesChanged")?
            .arg(0, SESSION)?
            .build(),
        MatchRule::builder()
            .msg_type(Type::Signal)
            .sender("org.freedesktop.DBus")?
            .member("NameOwnerChanged")?
            .arg(0, LOGIN)?
            .build(),
    ];
    let messages = MessageIterator::from(&conn);
    let matches = DBusProxy::new(&conn)?;
    for rule in rules {
        matches.add_match_rule(rule)?;
    }
    let mut sent = read(&calls);
    out.send(Update::Logins(sent.clone()))
        .map_err(|_| zbus::Error::InvalidReply)?;
    let (tx, rx) = std::sync::mpsc::channel::<()>();
    std::thread::Builder::new()
        .name("logins-signals".into())
        .spawn(move || {
            for message in messages {
                if message.is_ok_and(|m| m.message_type() == Type::Signal) && tx.send(()).is_err() {
                    return;
                }
            }
        })?;
    // A login comes with a burst (the session, its user, their properties): one read after each lull.
    while rx.recv().is_ok() {
        while rx.recv_timeout(Duration::from_millis(50)).is_ok() {}
        let now = read(&calls);
        if now != sent {
            sent = now;
            if out.send(Update::Logins(sent.clone())).is_err() {
                break;
            }
        }
    }
    Ok(())
}
