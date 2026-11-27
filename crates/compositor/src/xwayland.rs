//! X11 apps through xwayland-satellite, which runs Xwayland rootless and turns its windows into
//! ordinary xdg toplevels; subline itself has no X11 window manager.

use std::{path::Path, process::Command};

/// A free X display for xwayland-satellite, if it is installed.
pub fn display() -> Option<String> {
    if !crate::desktop::on_path("xwayland-satellite") {
        return None;
    }
    let n = (0..32).find(|n| {
        !Path::new(&format!("/tmp/.X11-unix/X{n}")).exists()
            && !Path::new(&format!("/tmp/.X{n}-lock")).exists()
    })?;
    Some(format!(":{n}"))
}

/// Starts xwayland-satellite on `display`; false if it could not.
pub fn start(display: &str) -> bool {
    let mut command = Command::new("xwayland-satellite");
    command.arg(display);
    match crate::restart::helper(&mut command) {
        Ok(_) => true,
        Err(err) => {
            tracing::warn!(%err, "xwayland-satellite");
            false
        }
    }
}
