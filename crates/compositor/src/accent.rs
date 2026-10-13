//! subline's accent told to GTK apps through gsettings.

use crate::state::Subline;

#[derive(Default)]
pub struct Accent {
    /// The accent last told; telling waits for the session (never the greeter).
    pub told: Option<&'static str>,
    pub tell: bool,
}

impl Subline {
    /// Tells GTK apps subline's accent, by its nearest named colour, when it changed.
    pub fn accent_tell(&mut self) {
        if !self.accent.tell || !self.settings.flag("appearance.sync_apps") {
            return;
        }
        let name = self.settings.accent_name();
        if self.accent.told == Some(name) {
            return;
        }
        self.accent.told = Some(name);
        std::thread::spawn(move || {
            let program = std::env::var_os("SUBLINE_GSETTINGS").unwrap_or_else(|| "gsettings".into());
            let run = |args: &[&str]| std::process::Command::new(&program).args(args).stderr(std::process::Stdio::null()).output();
            let key = ["org.gnome.desktop.interface", "accent-color"];
            let current = match run(&["get", key[0], key[1]]) {
                Ok(out) if out.status.success() => String::from_utf8_lossy(&out.stdout).trim().trim_matches('\'').to_owned(),
                other => {
                    tracing::debug!(?other, "accent: no accent-color to set");
                    return;
                }
            };
            if current != name {
                match run(&["set", key[0], key[1], name]) {
                    Ok(out) if out.status.success() => tracing::info!(name, "accent told to apps"),
                    other => tracing::debug!(?other, "accent: not set"),
                }
            }
        });
    }
}
