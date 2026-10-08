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
        self.page.as_ref().map(|p| format!("page={p}\n")).unwrap_or_default()
    }

    pub fn load() -> Self {
        std::fs::read_to_string(path()).map(|t| Self::parse(&t)).unwrap_or_default()
    }

    pub fn save(&self) {
        let path = path();
        if let Some(dir) = path.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        if let Err(err) = std::fs::write(&path, self.text()) {
            eprintln!("subline-settings: {}: {err}", path.display());
        }
    }
}

fn path() -> PathBuf {
    let base = std::env::var_os("XDG_STATE_HOME").filter(|s| !s.is_empty()).map(PathBuf::from).unwrap_or_else(|| {
        std::env::var_os("HOME").map(PathBuf::from).unwrap_or_default().join(".local/state")
    });
    base.join("subline/settings-app")
}

#[cfg(test)]
mod tests {
    use super::State;

    #[test]
    fn round_trip_and_junk() {
        let state = State { page: Some("keys".into()) };
        assert_eq!(State::parse(&state.text()), state);
        assert_eq!(State::parse(""), State::default());
        assert_eq!(State::parse("nonsense\nother=1\npage = gesture \n"), State { page: Some("gesture".into()) });
        assert_eq!(State::parse("page=\n"), State::default());
        assert_eq!(State::default().text(), "");
    }
}
