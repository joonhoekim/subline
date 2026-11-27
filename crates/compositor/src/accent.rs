//! subline's accent and dark style told to apps: through its own portal backend always, and
//! through gsettings for GTK apps that read it there. `access.rs` tells its keys the same way.

use crate::state::Subline;

#[derive(Default)]
pub struct Accent {
    /// The accent and style last told; telling waits for the session (never the greeter).
    pub told: Option<(&'static str, bool)>,
    pub tell: bool,
}

impl Subline {
    /// Tells apps subline's accent, by its nearest named colour, and dark style, when they changed.
    pub fn accent_tell(&mut self) {
        if !self.accent.tell {
            return;
        }
        let light = crate::look::current().apps == crate::look::Tone::Light;
        let (name, dark) = (
            self.settings.accent_name(),
            self.settings.flag("appearance.dark") && !light,
        );
        self.portal_appearance(dark, self.settings.accent());
        if !self.settings.flag("appearance.sync_apps") || self.accent.told == Some((name, dark)) {
            return;
        }
        self.accent.told = Some((name, dark));
        std::thread::spawn(move || {
            gsettings_set("accent-color", name);
            gsettings_set("color-scheme", if dark { "prefer-dark" } else { "default" });
            // GTK 3 has no color-scheme: only its own Adwaita follows, by name.
            if gsettings_get("gtk-theme").is_some_and(|t| t == "Adwaita" || t == "Adwaita-dark") {
                gsettings_set("gtk-theme", if dark { "Adwaita-dark" } else { "Adwaita" });
            }
        });
    }
}

const SCHEMA: &str = "org.gnome.desktop.interface";

fn gsettings(args: &[&str]) -> std::io::Result<std::process::Output> {
    let program = std::env::var_os("SUBLINE_GSETTINGS").unwrap_or_else(|| "gsettings".into());
    std::process::Command::new(&program)
        .args(args)
        .stderr(std::process::Stdio::null())
        .output()
}

/// A key of GTK's interface settings; none where the schema or the key is missing.
pub fn gsettings_get(key: &str) -> Option<String> {
    match gsettings(&["get", SCHEMA, key]) {
        Ok(out) if out.status.success() => Some(
            String::from_utf8_lossy(&out.stdout)
                .trim()
                .trim_matches('\'')
                .to_owned(),
        ),
        other => {
            tracing::debug!(?other, key, "appearance: no gsettings key");
            None
        }
    }
}

/// Sets it if it is there and differs. Blocks: called off the compositor's thread.
pub fn gsettings_set(key: &str, value: &str) {
    if gsettings_get(key).is_some_and(|current| current != value) {
        match gsettings(&["set", SCHEMA, key, value]) {
            Ok(out) if out.status.success() => {
                tracing::info!(key, value, "appearance told to apps")
            }
            other => tracing::debug!(?other, key, "appearance: not set"),
        }
    }
}

/// Back to the schema's own value, where the key is there.
pub fn gsettings_reset(key: &str) {
    if gsettings_get(key).is_some() {
        match gsettings(&["reset", SCHEMA, key]) {
            Ok(out) if out.status.success() => tracing::info!(key, "appearance handed back"),
            other => tracing::debug!(?other, key, "appearance: not reset"),
        }
    }
}
