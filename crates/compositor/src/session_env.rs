//! A `--drm` session tells the user's systemd and D-Bus where its display is, as a session
//! manager would. Under uwsm that is left to `uwsm finalize`; `--no-session-env` leaves it all
//! to whatever started subline.

use std::{ffi::OsStr, process::Command};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Manager {
    /// subline is the session: it exports the environment, stops stale portals and starts the
    /// autostart target.
    Own,
    /// Started by uwsm (`wayland-wm@….service`), which does the rest once told the display.
    Uwsm,
    /// `--no-session-env`: nothing outside this process.
    Skip,
}

pub fn manager(skip: bool) -> Manager {
    let cgroup = std::fs::read_to_string("/proc/self/cgroup").unwrap_or_default();
    detect(skip, std::env::vars_os().map(|(k, _)| k), &cgroup)
}

fn detect(skip: bool, vars: impl IntoIterator<Item = std::ffi::OsString>, cgroup: &str) -> Manager {
    if skip {
        Manager::Skip
    } else if cgroup.contains("/wayland-wm@")
        || vars
            .into_iter()
            .any(|k| k.to_string_lossy().starts_with("UWSM_"))
    {
        Manager::Uwsm
    } else {
        Manager::Own
    }
}

/// What a `--drm` session puts in its own environment, before any thread runs (the log's is
/// the first): a session of its own, so D-Bus-activated services (the portal above all, which
/// GTK apps wait on at startup) find this display, not the desktop that ran before; and the X
/// display xwayland-satellite is to serve, which `start` starts. That display, if there is one.
///
/// # Safety
/// As `std::env::set_var`: while nothing else runs.
pub unsafe fn export() -> Option<String> {
    let x11 = crate::xwayland::display();
    unsafe {
        std::env::set_var("XDG_CURRENT_DESKTOP", "subline");
        std::env::set_var(RECONNECT, "1");
        if let Some(x) = &x11 {
            std::env::set_var("DISPLAY", x);
        }
    }
    x11
}

/// `socket` is the Wayland display. Starts xwayland-satellite on `x11` too, which goes along.
pub fn start(manager: Manager, socket: &OsStr, x11: Option<&str>) {
    let mut env = vec![
        format!("WAYLAND_DISPLAY={}", socket.to_string_lossy()),
        "XDG_CURRENT_DESKTOP=subline".into(),
        "XDG_SESSION_DESKTOP=subline".into(),
        format!("{RECONNECT}=1"),
    ];
    if let Some(x) = x11.filter(|x| crate::xwayland::start(x)) {
        env.push(format!("DISPLAY={x}"));
    }
    tracing::info!(?manager, "session environment");
    match manager {
        Manager::Skip => {}
        Manager::Uwsm => {
            // Exports WAYLAND_DISPLAY and DISPLAY to systemd and D-Bus, then tells the unit it is up.
            let names: Vec<&str> = env
                .iter()
                .filter_map(|e| e.split_once('=').map(|(k, _)| k))
                .collect();
            let status = Command::new("uwsm").arg("finalize").args(names).status();
            if !status.as_ref().is_ok_and(|s| s.success()) {
                tracing::warn!(?status, "uwsm finalize failed");
            }
        }
        Manager::Own => {
            let status = Command::new("dbus-update-activation-environment")
                .arg("--systemd")
                .args(&env)
                .status();
            if !status.as_ref().is_ok_and(|s| s.success()) {
                tracing::warn!(?status, "could not update the D-Bus activation environment");
            }
            // Portals already running serve another display; stopped, they start again on demand.
            // One that lost the display in an in-place restart may have failed its way past its
            // start limit, which would refuse the demand.
            let portals = [
                "xdg-desktop-portal.service",
                "xdg-desktop-portal-gtk.service",
                "xdg-desktop-portal-gnome.service",
            ];
            let _ = Command::new("systemctl")
                .args(["--user", "stop"])
                .args(portals)
                .status();
            let _ = Command::new("systemctl")
                .args(["--user", "reset-failed"])
                .args(portals)
                .stderr(std::process::Stdio::null())
                .status();
            // The desktop entries in autostart (systemd's generator honors OnlyShowIn/NotShowIn
            // against XDG_CURRENT_DESKTOP, set just above): the polkit agent among them. Their
            // target refuses a start of its own; the session's target wants it. After an in-place
            // restart the autostart programs lost their display: stopped first, the targets they
            // belong to go too (StopWhenUnneeded) and start them again. A restart job would not.
            let again = crate::restart::restarted().is_some();
            std::thread::spawn(move || {
                if again {
                    let _ = Command::new("systemctl")
                        .args(["--user", "stop", TARGET])
                        .status();
                }
                let status = Command::new("systemctl")
                    .args(["--user", "start", "--no-block", TARGET])
                    .status();
                if !status.as_ref().is_ok_and(|s| s.success()) {
                    tracing::warn!(
                        ?status,
                        "{TARGET} not started: no graphical-session.target, no autostart"
                    );
                }
            });
        }
    }
}

const TARGET: &str = "subline-session.target";
/// Qt apps connect again when the compositor restarts instead of ending: the display's socket
/// stays, and the restore waits for the windows of a process that came back.
const RECONNECT: &str = "QT_WAYLAND_RECONNECT";

/// A restart waits this long for the session's services to stop, the last frame still shown.
const RESTART_STOP_WAIT: std::time::Duration = std::time::Duration::from_secs(5);

/// The session is over, or restarts: graphical-session.target and what is part of it stop
/// while their display is still there, so none is left half alive on a display that went.
/// A restart goes on past `RESTART_STOP_WAIT`; the image after it stops what is left.
pub fn stop(manager: Manager, restarts: bool) {
    if manager != Manager::Own {
        return;
    }
    let mut stop = Command::new("systemctl");
    stop.args(["--user", "stop", TARGET]);
    if !restarts {
        let _ = stop.status();
        return;
    }
    let Ok(mut stop) = stop.spawn() else {
        return;
    };
    let deadline = std::time::Instant::now() + RESTART_STOP_WAIT;
    while matches!(stop.try_wait(), Ok(None)) {
        if std::time::Instant::now() > deadline {
            tracing::warn!("restart: {TARGET} still stops; going on");
            return;
        }
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn vars(names: &[&str]) -> Vec<std::ffi::OsString> {
        names.iter().map(Into::into).collect()
    }

    #[test]
    fn who_sets_up_the_session() {
        let plain = "0::/user.slice/user-1000.slice/session-3.scope\n";
        assert_eq!(detect(false, vars(&["HOME", "PATH"]), plain), Manager::Own);
        let uwsm = "0::/user.slice/user-1000.slice/user@1000.service/session.slice/wayland-wm@subline.desktop.service\n";
        assert_eq!(detect(false, vars(&["HOME"]), uwsm), Manager::Uwsm);
        assert_eq!(
            detect(false, vars(&["UWSM_WAIT_VARNAMES"]), plain),
            Manager::Uwsm
        );
        assert_eq!(
            detect(true, vars(&["UWSM_WAIT_VARNAMES"]), uwsm),
            Manager::Skip
        );
    }
}
