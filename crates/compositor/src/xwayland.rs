//! X11 apps through xwayland-satellite, which runs Xwayland rootless and turns its windows into
//! ordinary xdg toplevels; subline itself has no X11 window manager.

use std::{os::unix::process::CommandExt, path::Path, process::Command};

/// Starts xwayland-satellite on a free display, if it is installed, and returns that display.
pub fn start() -> Option<String> {
    let installed = std::env::var_os("PATH").is_some_and(|p| std::env::split_paths(&p).any(|d| d.join("xwayland-satellite").is_file()));
    if !installed {
        return None;
    }
    let n = (0..32).find(|n| !Path::new(&format!("/tmp/.X11-unix/X{n}")).exists() && !Path::new(&format!("/tmp/.X{n}-lock")).exists())?;
    let display = format!(":{n}");
    let mut command = Command::new("xwayland-satellite");
    command.arg(&display);
    // Safety: prctl only sets this process's own parent-death signal.
    unsafe {
        command.pre_exec(|| {
            libc::prctl(libc::PR_SET_PDEATHSIG, libc::SIGTERM);
            Ok(())
        });
    }
    match command.spawn() {
        Ok(_) => Some(display),
        Err(err) => {
            tracing::warn!(%err, "xwayland-satellite");
            None
        }
    }
}
