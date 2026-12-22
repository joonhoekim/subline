//! A service of the system bus followed by its signals: what is read of it is read again whenever
//! it says something changed, or it comes or goes. Nothing polls.

use std::time::{Duration, Instant};

use zbus::{
    MatchRule,
    blocking::{Connection, MessageIterator, fdo::DBusProxy},
    message::Type,
};

/// Signals come in bursts: one read after each lull this long, or once a burst has gone on for
/// `BURST`.
const LULL: Duration = Duration::from_millis(50);
const BURST: Duration = Duration::from_secs(1);

pub(super) struct Followed<T> {
    /// The thread's name.
    pub name: &'static str,
    pub service: &'static str,
    /// The service's signals that say something changed.
    pub rules: fn() -> zbus::Result<Vec<MatchRule<'static>>>,
    pub read: fn(&Connection) -> T,
}

impl<T: Default + PartialEq + Clone + Send + 'static> Followed<T> {
    /// Follows it on a thread of its own: `tell` gets what is read at the start and whenever it
    /// differs, and says whether anyone still hears it. With the bus gone nothing is known of it
    /// any more: it is told as if the service were not there.
    pub fn start(self, tell: impl Fn(T) -> bool + Send + 'static) {
        let name = self.name;
        let spawned = std::thread::Builder::new()
            .name(name.into())
            .spawn(move || {
                if let Err(err) = self.run(tell) {
                    tracing::warn!(%err, "{name}");
                }
            });
        if spawned.is_err() {
            tracing::warn!("{name}: no thread");
        }
    }

    fn run(self, tell: impl Fn(T) -> bool) -> zbus::Result<()> {
        // Signals and calls on connections of their own: a full queue of signals holds no answer up.
        let conn = Connection::system()?;
        let calls = Connection::system()?;
        let owner = MatchRule::builder()
            .msg_type(Type::Signal)
            .sender("org.freedesktop.DBus")?
            .member("NameOwnerChanged")?
            .arg(0, self.service)?
            .build();
        let messages = MessageIterator::from(&conn);
        let matches = DBusProxy::new(&conn)?;
        for rule in (self.rules)()?.into_iter().chain([owner]) {
            matches.add_match_rule(rule)?;
        }
        let mut told = (self.read)(&calls);
        if !tell(told.clone()) {
            return Ok(());
        }
        let (tx, rx) = std::sync::mpsc::channel::<()>();
        std::thread::Builder::new()
            .name(format!("{}-signals", self.name))
            .spawn(move || {
                for message in messages {
                    if message.is_ok_and(|m| m.message_type() == Type::Signal)
                        && tx.send(()).is_err()
                    {
                        return;
                    }
                }
            })?;
        while rx.recv().is_ok() {
            let since = Instant::now();
            while since.elapsed() < BURST && rx.recv_timeout(LULL).is_ok() {}
            let now = (self.read)(&calls);
            if now != told {
                told = now;
                if !tell(told.clone()) {
                    return Ok(());
                }
            }
        }
        tracing::warn!("{}: the bus went away", self.name);
        tell(T::default());
        Ok(())
    }
}
