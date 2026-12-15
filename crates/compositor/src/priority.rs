//! The main thread ahead of the programs of its own session. A build in a terminal is in the
//! session's cgroup and would share the CPU with it evenly, and input and frames come late.

use zbus::blocking::{Connection, Proxy};

/// The furthest RealtimeKit goes as it comes. Not real time, which it only gives with a limit of
/// CPU time past which the kernel kills the process.
const NICE: i32 = -15;

/// Asks RealtimeKit, on a thread of its own. The kernel starts the children and the later threads
/// at the usual priority again (RealtimeKit sets SCHED_RESET_ON_FORK).
pub fn raise() {
    let main = u64::from(std::process::id());
    let spawned = std::thread::Builder::new()
        .name("priority".into())
        .spawn(move || {
            let raised = Connection::system().and_then(|conn| {
                Proxy::new(
                    &conn,
                    "org.freedesktop.RealtimeKit1",
                    "/org/freedesktop/RealtimeKit1",
                    "org.freedesktop.RealtimeKit1",
                )
                .and_then(|kit| kit.call_method("MakeThreadHighPriority", &(main, NICE)))
                .map(drop)
            });
            match raised {
                Ok(()) => tracing::info!(nice = NICE, "priority raised"),
                Err(err) => tracing::warn!(%err, "priority: RealtimeKit did not raise it"),
            }
        });
    if spawned.is_err() {
        tracing::warn!("priority: no thread");
    }
}
