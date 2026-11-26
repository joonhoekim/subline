//! What the app remembers between launches, as `name=value` lines under
//! `$XDG_STATE_HOME/subline/settings-app`.

use std::path::PathBuf;

#[derive(Debug, Default, Clone, PartialEq)]
pub struct State {
    /// The id of the page last shown.
    pub page: Option<String>,
}

impl State {
    pub fn parse(text: &str) -> Self {
        let mut state = State::default();
        for line in text.lines() {
            if let Some((name, value)) = line.split_once('=')
                && name.trim() == "page"
                && !value.trim().is_empty()
            {
                state.page = Some(value.trim().to_owned());
            }
        }
        state
    }

    pub fn text(&self) -> String {
        self.page
            .as_ref()
            .map(|p| format!("page={p}\n"))
            .unwrap_or_default()
    }

    pub fn load() -> Self {
        std::fs::read_to_string(path())
            .map(|t| Self::parse(&t))
            .unwrap_or_default()
    }

    pub fn save(&self) {
        let path = path();
        if let Err(err) = subline_config::file::write_atomic(&path, &self.text()) {
            eprintln!("subline-settings: {}: {err}", path.display());
        }
    }
}

fn path() -> PathBuf {
    subline_config::file::state_dir().join("settings-app")
}

#[cfg(test)]
mod tests {
    use super::State;

    #[test]
    fn round_trip_and_junk() {
        let state = State {
            page: Some("keys".into()),
        };
        assert_eq!(State::parse(&state.text()), state);
        assert_eq!(State::parse(""), State::default());
        assert_eq!(
            State::parse("nonsense\nother=1\npage = gesture \n"),
            State {
                page: Some("gesture".into())
            }
        );
        assert_eq!(State::parse("page=\n"), State::default());
        assert_eq!(State::default().text(), "");
    }
}
