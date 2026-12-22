//! logind's locks on idling (`systemd-inhibit --what=idle`): whether any program holds one, and
//! which. logind tells when one is taken or let go.

use smithay::reexports::calloop::channel;
use zbus::{MatchRule, blocking::Connection, message::Type, zvariant::OwnedValue};

use super::{Update, follow::Followed};

const LOGIN: &str = "org.freedesktop.login1";
const MANAGER_PATH: &str = "/org/freedesktop/login1";
const MANAGER: &str = "org.freedesktop.login1.Manager";
const PROPERTIES: &str = "org.freedesktop.DBus.Properties";

/// A lock as its program describes it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct IdleLock {
    pub who: String,
    pub why: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct IdleLocks {
    /// Whoever holds it, also where logind does not say who.
    pub held: bool,
    /// The oldest first, one that is there twice only once.
    pub by: Vec<IdleLock>,
}

impl IdleLocks {
    /// "who: why" of each, as a line of text may show it.
    pub fn names(&self) -> Vec<String> {
        self.by
            .iter()
            .map(|l| {
                let who = crate::awake::clean(&l.who);
                format!("{who}: {}", crate::awake::clean(&l.why))
            })
            .collect()
    }
}

/// An inhibitor as `ListInhibitors` tells it: what, who, why, the mode, the user and the process.
type Inhibitor = (String, String, String, String, u32, u32);

pub fn start(out: channel::Sender<Update>) {
    Followed {
        name: "idle-locks",
        service: LOGIN,
        rules,
        read,
    }
    .start(move |locks| out.send(Update::IdleLocks(locks)).is_ok());
}

fn rules() -> zbus::Result<Vec<MatchRule<'static>>> {
    Ok(vec![
        MatchRule::builder()
            .msg_type(Type::Signal)
            .sender(LOGIN)?
            .path(MANAGER_PATH)?
            .interface(PROPERTIES)?
            .member("PropertiesChanged")?
            .arg(0, MANAGER)?
            .build(),
    ])
}

fn read(conn: &Connection) -> IdleLocks {
    // The second only since systemd 257: a lock its own user's requests pass over, idling not.
    let held = ["BlockInhibited", "BlockWeakInhibited"]
        .into_iter()
        .any(|property| {
            conn.call_method(
                Some(LOGIN),
                MANAGER_PATH,
                Some(PROPERTIES),
                "Get",
                &(MANAGER, property),
            )
            .and_then(|reply| reply.body().deserialize::<OwnedValue>())
            .inspect_err(|err| tracing::debug!(%err, property, "idle locks"))
            .is_ok_and(|what| what.downcast_ref::<&str>().is_ok_and(on_idling))
        });
    if !held {
        return IdleLocks::default();
    }
    let list = conn
        .call_method(
            Some(LOGIN),
            MANAGER_PATH,
            Some(MANAGER),
            "ListInhibitors",
            &(),
        )
        .and_then(|reply| reply.body().deserialize::<Vec<Inhibitor>>())
        .inspect_err(|err| tracing::warn!(%err, "idle locks: who holds them"))
        .unwrap_or_default();
    IdleLocks {
        held,
        by: holding(list),
    }
}

/// Whether `what`, as logind joins it ("sleep:idle"), has idling in it.
fn on_idling(what: &str) -> bool {
    what.split(':').any(|w| w == "idle")
}

fn holding(list: Vec<Inhibitor>) -> Vec<IdleLock> {
    let mut by: Vec<IdleLock> = Vec::new();
    for (what, who, why, mode, _, _) in list {
        let lock = IdleLock { who, why };
        if on_idling(&what) && mode != "delay" && !by.contains(&lock) {
            by.push(lock);
        }
    }
    by
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_locks_that_block_idling_count_and_twins_once() {
        let one = |what: &str, who: &str, mode: &str| {
            (what.into(), who.into(), "why".into(), mode.into(), 1000, 1)
        };
        let by = holding(vec![
            one("sleep", "NetworkManager", "delay"),
            one("sleep:idle", "backup", "block"),
            one("handle-lid-switch", "subline", "block"),
            one("idle", "browser", "block-weak"),
            one("idle", "browser", "block"),
            one("idle", "waits", "delay"),
        ]);
        let who: Vec<&str> = by.iter().map(|l| l.who.as_str()).collect();
        assert_eq!(who, ["backup", "browser"]);
    }
}
