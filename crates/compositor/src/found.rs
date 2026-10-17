//! What home's search finds besides apps, each shown as a row: the answer to arithmetic, a
//! command to run, open windows, settings.

use smithay::{desktop::Window, reexports::calloop::channel};
use subline_i18n::tr;
use subline_ipc::SettingsEntry;

use crate::state::Subline;

const WINDOWS: usize = 5;
const SETTINGS: usize = 4;

#[derive(Debug, Clone, PartialEq)]
pub struct Found {
    pub kind: FoundKind,
    pub title: String,
    /// Said dimly after the title: what it is, or where.
    pub note: String,
    pub icon: Option<String>,
}

#[derive(Debug, Clone, PartialEq)]
pub enum FoundKind {
    /// Copied when chosen.
    Answer(String),
    Run { command: String, terminal: bool },
    Window(u64),
    Setting { page: String, key: Option<String> },
}

impl FoundKind {
    /// Shown over the apps, before anything else; the rest follow them under titles.
    pub fn first(&self) -> bool {
        matches!(self, FoundKind::Answer(_) | FoundKind::Run { .. })
    }

    /// The title over its kind's rows.
    pub fn heading(&self) -> Option<String> {
        match self {
            FoundKind::Window(_) => Some(tr!("home-found-windows")),
            FoundKind::Setting { .. } => Some(tr!("home-found-settings")),
            _ => None,
        }
    }
}

/// What the rows are found in that is read once: the settings app's search index (a language
/// at a time, by `subline-settings --search-index` on a thread of its own), and whether there is
/// a terminal to run commands in.
#[derive(Default)]
pub struct FoundSources {
    /// The language the index is in, or is being read in.
    lang: Option<subline_i18n::Lang>,
    settings: Vec<SettingsEntry>,
    terminal: Option<bool>,
}

/// A query's words, lowercased: every one has to be found.
fn words(query: &str) -> Vec<String> {
    query.split_whitespace().map(str::to_lowercase).collect()
}

fn has_words(words: &[String], text: &str) -> bool {
    !words.is_empty() && words.iter().all(|w| text.contains(w.as_str()))
}

impl Subline {
    /// The rows home's search shows for `query`: a command alone, else an answer, the windows
    /// and the settings that have every word.
    pub fn home_found(&mut self, query: &str) -> Vec<Found> {
        let query = query.trim();
        if query.is_empty() {
            return Vec::new();
        }
        if let Some(command) = query.strip_prefix('>') {
            let command = command.trim();
            if command.is_empty() {
                return Vec::new();
            }
            let run = |terminal: bool, note: String, icon: &str| Found {
                kind: FoundKind::Run { command: command.to_owned(), terminal },
                title: command.to_owned(),
                note,
                icon: Some(icon.to_owned()),
            };
            let mut found = vec![run(false, tr!("home-run"), "system-run-symbolic")];
            if *self.found_sources.terminal.get_or_insert_with(|| crate::terminal::find().is_some()) {
                found.push(run(true, tr!("home-run-terminal"), "utilities-terminal-symbolic"));
            }
            return found;
        }
        let mut found = Vec::new();
        if let Some(answer) = subline_desktop::calc::answer(query) {
            let note = if self.home.copied(query) { tr!("home-copied") } else { tr!("home-answer") };
            found.push(Found { kind: FoundKind::Answer(answer.clone()), title: format!("= {answer}"), note, icon: Some("accessories-calculator-symbolic".to_owned()) });
        }
        let words = words(query);
        found.extend(self.found_windows(&words));
        self.settings_index_load();
        let settings_icon = self.home.find("subline-settings").and_then(|i| self.home.app(i)).and_then(|a| a.icon.clone());
        found.extend(
            self.found_sources
                .settings
                .iter()
                .filter(|e| has_words(&words, &e.words))
                .take(SETTINGS)
                .map(|e| Found {
                    kind: FoundKind::Setting { page: e.page.clone(), key: e.key.clone() },
                    title: e.title.clone(),
                    note: e.place.clone(),
                    icon: Some(e.icon.clone()).filter(|i| !i.is_empty()).or(settings_icon.clone()),
                }),
        );
        found
    }

    /// Open windows whose title or app has every word, the most recently used first.
    fn found_windows(&mut self, words: &[String]) -> Vec<Found> {
        let all: Vec<Window> = self.grids.windows().filter(|w| crate::state::parent_of(w).is_none()).cloned().collect();
        let mut found = Vec::new();
        for window in crate::switcher::by_recent(self.switcher.recent(), &all) {
            let info = crate::ipc::ipc_window(&window);
            let app_id = info.app_id.unwrap_or_default();
            let app = self.home.find(&app_id).and_then(|i| self.home.app(i)).map(|a| (a.name.clone(), a.icon.clone()));
            let (name, icon) = app.unwrap_or_else(|| (app_id.rsplit('.').next().unwrap_or(&app_id).to_owned(), Some(self.icons.name_of(&app_id))));
            let title = info.title.unwrap_or_default();
            if !has_words(words, &format!("{title}\n{name}\n{app_id}").to_lowercase()) {
                continue;
            }
            let title = if title.is_empty() { name.clone() } else { title };
            found.push(Found { kind: FoundKind::Window(info.id), title, note: name, icon });
            if found.len() == WINDOWS {
                break;
            }
        }
        found
    }

    /// Reads the index in the words in use, unless it is read or being read.
    fn settings_index_load(&mut self) {
        let lang = subline_i18n::lang();
        if self.found_sources.lang == Some(lang) {
            return;
        }
        self.found_sources.lang = Some(lang);
        self.found_sources.settings.clear();
        if !crate::desktop::on_path("subline-settings") {
            return;
        }
        let (done, source) = channel::channel::<(subline_i18n::Lang, Vec<SettingsEntry>)>();
        let inserted = self.loop_handle.insert_source(source, |event, _, state| {
            if let channel::Event::Msg((lang, entries)) = event
                && state.found_sources.lang == Some(lang)
            {
                tracing::debug!(entries = entries.len(), "home: settings index");
                state.found_sources.settings = entries;
                state.request_redraw();
            }
        });
        if inserted.is_err() {
            return;
        }
        std::thread::spawn(move || {
            let read = std::process::Command::new("subline-settings").args(["--search-index", lang.code()]).output();
            let entries = match read {
                Ok(out) if out.status.success() => serde_json::from_slice(&out.stdout).unwrap_or_default(),
                Ok(out) => {
                    tracing::warn!(status = %out.status, "home: the settings index is not read");
                    Vec::new()
                }
                Err(err) => {
                    tracing::warn!(%err, "home: the settings index is not read");
                    Vec::new()
                }
            };
            let _ = done.send((lang, entries));
        });
    }

    /// Does what a row stands for: copies the answer, runs the command, goes to the window,
    /// opens the settings there.
    pub fn home_found_open(&mut self, found: &Found, query: &str) {
        tracing::info!(kind = ?found.kind, "home found");
        match &found.kind {
            FoundKind::Answer(answer) => {
                self.clipboard_set(answer.clone());
                self.home.copy(query);
                self.haptic("tick");
                self.request_redraw();
            }
            FoundKind::Run { command, terminal } => {
                let command = match terminal {
                    true => match crate::terminal::find() {
                        Some(t) => t.command(Some(command)),
                        None => return,
                    },
                    false => command.clone(),
                };
                self.home_search_end();
                self.launch(&command, None);
            }
            FoundKind::Window(id) => {
                let window = self.grids.windows().find(|w| crate::ipc::ipc_window(w).id == *id).cloned();
                if let Some(window) = window {
                    self.go_to_window(&window);
                }
            }
            FoundKind::Setting { page, key } => {
                self.home_search_end();
                self.open_settings_at(Some(page), key.as_deref());
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_word_is_needed() {
        let w = words("Wi FI");
        assert!(has_words(&w, "wi-fi\nwifi"));
        assert!(!has_words(&w, "wireless"));
        assert!(!has_words(&[], "anything"), "no words find nothing");
    }
}
