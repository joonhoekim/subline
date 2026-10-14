//! subline's accent and dark style told to apps: through its own portal backend always, and
//! through gsettings for GTK apps that read it there.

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
        let (name, dark) = (self.settings.accent_name(), self.settings.flag("appearance.dark"));
        crate::portal::appearance(dark, self.settings.accent());
        if !self.settings.flag("appearance.sync_apps") || self.accent.told == Some((name, dark)) {
            return;
        }
        self.accent.told = Some((name, dark));
        std::thread::spawn(move || {
            let program = std::env::var_os("SUBLINE_GSETTINGS").unwrap_or_else(|| "gsettings".into());
            let run = |args: &[&str]| std::process::Command::new(&program).args(args).stderr(std::process::Stdio::null()).output();
            let schema = "org.gnome.desktop.interface";
            let get = |key: &str| match run(&["get", schema, key]) {
                Ok(out) if out.status.success() => Some(String::from_utf8_lossy(&out.stdout).trim().trim_matches('\'').to_owned()),
                other => {
                    tracing::debug!(?other, key, "appearance: no gsettings key");
                    None
                }
            };
            let set = |key: &str, value: &str| {
                if get(key).is_some_and(|current| current != value) {
                    match run(&["set", schema, key, value]) {
                        Ok(out) if out.status.success() => tracing::info!(key, value, "appearance told to apps"),
                        other => tracing::debug!(?other, key, "appearance: not set"),
                    }
                }
            };
            set("accent-color", name);
            set("color-scheme", if dark { "prefer-dark" } else { "default" });
            // GTK 3 has no color-scheme: only its own Adwaita follows, by name.
            if get("gtk-theme").is_some_and(|t| t == "Adwaita" || t == "Adwaita-dark") {
                set("gtk-theme", if dark { "Adwaita-dark" } else { "Adwaita" });
            }
        });
    }
}
