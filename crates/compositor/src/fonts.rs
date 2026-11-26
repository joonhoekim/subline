//! The system's fonts: `appearance.fonts.*` written as fontconfig aliases in a file of the shell's
//! own, which every program asks, the shell among them (`text/faces.rs`).

use std::path::PathBuf;

use crate::state::Subline;

const ROLES: [(&str, &str); 3] = [
    ("appearance.fonts.sans", "sans-serif"),
    ("appearance.fonts.serif", "serif"),
    ("appearance.fonts.mono", "monospace"),
];

#[derive(Default)]
pub struct Fonts {
    told: Option<[&'static str; 3]>,
}

/// `$XDG_CONFIG_HOME/fontconfig/conf.d/50-subline.conf`: before the distribution's own aliases
/// (60 and on), which a strong binding wins over anyway.
fn path() -> PathBuf {
    subline_config::file::config_dir()
        .with_file_name("fontconfig")
        .join("conf.d/50-subline.conf")
}

/// The file that makes each named family the first for its role; none when no family is named.
fn conf(names: [&str; 3]) -> Option<String> {
    let escaped = |name: &str| {
        name.replace('&', "&amp;")
            .replace('<', "&lt;")
            .replace('>', "&gt;")
    };
    let aliases: String = ROLES
        .iter()
        .zip(names)
        .filter(|(_, name)| !name.is_empty())
        .map(|((_, role), name)| format!("  <alias binding=\"strong\"><family>{role}</family><prefer><family>{}</family></prefer></alias>\n", escaped(name)))
        .collect();
    (!aliases.is_empty()).then(|| {
        format!(
            "<?xml version=\"1.0\"?>\n<!DOCTYPE fontconfig SYSTEM \"urn:fontconfig:fonts.dtd\">\n<!-- Written by subline from appearance.fonts in its settings: changes here are written over. -->\n<fontconfig>\n{aliases}</fontconfig>\n"
        )
    })
}

impl Subline {
    /// After the settings change: the file says what they say, and the shell's text follows it.
    pub fn fonts_apply(&mut self) {
        let names = ROLES.map(|(key, _)| self.settings.text(key));
        if self.fonts.told.replace(names) == Some(names) {
            return;
        }
        let path = path();
        let (was, now) = (std::fs::read_to_string(&path).ok(), conf(names));
        if was == now {
            return;
        }
        let written = match &now {
            Some(text) => path
                .parent()
                .map_or(Ok(()), std::fs::create_dir_all)
                .and_then(|()| subline_config::file::write_atomic(&path, text)),
            None => std::fs::remove_file(&path),
        };
        if let Err(err) = written {
            tracing::warn!(%err, path = %path.display(), "fontconfig file");
            return;
        }
        self.paint.fonts_changed();
        self.osk.baked.forget();
        self.home.forget_apps();
        self.layouts_changed();
        self.request_redraw();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_family_named_is_the_first_of_its_role_and_none_named_is_no_file() {
        assert_eq!(conf(["", "", ""]), None);
        let text = conf(["", "", "A & B Mono"]).unwrap();
        assert_eq!(text.matches("<alias").count(), 1);
        assert!(
            text.contains(
                "<family>monospace</family><prefer><family>A &amp; B Mono</family></prefer>"
            ),
            "{text}"
        );
        assert_eq!(
            conf(["Sans", "Serif", "Mono"])
                .unwrap()
                .matches("<alias")
                .count(),
            3
        );
    }
}
