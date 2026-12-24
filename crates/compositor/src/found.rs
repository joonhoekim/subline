//! What home's search finds besides apps, each shown as a row: the answer to arithmetic, open
//! windows, settings; after `>`, the palette of one's own commands and the shell's actions.

use smithay::{desktop::Window, reexports::calloop::channel};
use subline_config::Label;
use subline_i18n::tr;
use subline_ipc::{Action, ActionGroup, SettingsEntry};

use crate::{
    state::Subline,
    typed::{Layouts, keys_in},
};

const WINDOWS: usize = 5;
const SETTINGS: usize = 4;
/// Actions with no sense on home: home itself, and Alt+Tab's, which go by the held modifier.
const NOT_IN_PALETTE: [Action; 3] = [Action::Home, Action::CycleWindows, Action::CycleWindowsBack];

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
    /// `mine`: one of `[home] commands`, else the text typed after `>`.
    Run {
        command: String,
        terminal: bool,
        mine: bool,
    },
    /// A shell action, done as its key would.
    Action(Action),
    Window(u64),
    Setting {
        page: String,
        key: Option<String>,
    },
}

impl FoundKind {
    /// Shown over the apps, before anything else; the rest follow them under titles.
    pub fn first(&self) -> bool {
        matches!(self, FoundKind::Answer(_))
    }

    /// The title over its kind's rows.
    pub fn heading(&self) -> Option<String> {
        match self {
            FoundKind::Window(_) => Some(tr!("home-found-windows")),
            FoundKind::Setting { .. } => Some(tr!("home-found-settings")),
            FoundKind::Run { mine: true, .. } => Some(tr!("home-found-mine")),
            FoundKind::Action(_) => Some(tr!("home-found-actions")),
            FoundKind::Run { mine: false, .. } => Some(tr!("home-found-run")),
            FoundKind::Answer(_) => None,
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

/// A word of a query, lowercased, and the keys that type it.
struct Word {
    text: String,
    keys: String,
}

/// A query's words: every one has to be found.
fn words(query: &str, layouts: &Layouts) -> Vec<Word> {
    query
        .split_whitespace()
        .map(|word| Word {
            text: word.to_lowercase(),
            keys: layouts.query(word),
        })
        .collect()
}

/// How a text has a query's words. As written comes before by keys.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Has {
    AsWritten,
    /// Some word only as the keys that type it.
    ByKeys,
}

/// Whether every word is in `text` (lowercased), as it is or as the keys that type it.
fn has_words(words: &[Word], text: &str, layouts: &Layouts) -> Option<Has> {
    let mut text_keys = None;
    let mut has = (!words.is_empty()).then_some(Has::AsWritten)?;
    for word in words {
        if text.contains(word.text.as_str()) {
            continue;
        }
        let text_keys = text_keys.get_or_insert_with(|| layouts.keys(text));
        if !keys_in(&word.keys, text_keys) {
            return None;
        }
        has = Has::ByKeys;
    }
    Some(has)
}

impl Subline {
    /// The rows home's search shows for `query`: a command alone, else an answer, the windows
    /// and the settings that have every word.
    pub fn home_found(&mut self, query: &str) -> Vec<Found> {
        let query = query.trim();
        if query.is_empty() {
            return Vec::new();
        }
        if let Some(rest) = query.strip_prefix('>') {
            return self.palette(rest.trim());
        }
        let mut found = Vec::new();
        if let Some(answer) = subline_desktop::calc::answer(query) {
            let note = if self.home.copied(query) {
                tr!("home-copied")
            } else {
                tr!("home-answer")
            };
            found.push(Found {
                kind: FoundKind::Answer(answer.clone()),
                title: format!("= {answer}"),
                note,
                icon: Some("accessories-calculator-symbolic".to_owned()),
            });
        }
        let words = words(query, self.home.layouts());
        found.extend(self.found_windows(&words));
        self.settings_index_load();
        let settings_icon = self
            .home
            .find("subline-settings")
            .and_then(|i| self.home.app(i))
            .and_then(|a| a.icon.clone());
        let mut settings: Vec<(Has, &SettingsEntry)> = self
            .found_sources
            .settings
            .iter()
            .filter_map(|e| Some((has_words(&words, &e.words, self.home.layouts())?, e)))
            .collect();
        settings.sort_by_key(|(has, _)| *has);
        found.extend(settings.into_iter().take(SETTINGS).map(|(_, e)| {
            Found {
                kind: FoundKind::Setting {
                    page: e.page.clone(),
                    key: e.key.clone(),
                },
                title: e.title.clone(),
                note: e.place.clone(),
                icon: Some(e.icon.clone())
                    .filter(|i| !i.is_empty())
                    .or(settings_icon.clone()),
            }
        }));
        found
    }

    /// One's own commands and the shell's actions with every word of `rest`, all of them for
    /// none; then `rest` itself to run.
    fn palette(&mut self, rest: &str) -> Vec<Found> {
        let words = words(rest, self.home.layouts());
        let keeps = |text: String| {
            words.is_empty()
                || has_words(&words, &text.to_lowercase(), self.home.layouts()).is_some()
        };
        let mut found: Vec<Found> = self
            .settings
            .commands
            .iter()
            .filter(|c| keeps(format!("{}\n{}", c.name, c.run)))
            .map(|c| Found {
                kind: FoundKind::Run {
                    command: c.run.clone(),
                    terminal: c.terminal,
                    mine: true,
                },
                title: c.name.clone(),
                note: c.run.clone(),
                icon: Some(
                    if c.terminal {
                        "utilities-terminal-symbolic"
                    } else {
                        "system-run-symbolic"
                    }
                    .to_owned(),
                ),
            })
            .collect();
        let main = match self.input.keys.mod_key {
            subline_config::ModKey::Super => "Super",
            subline_config::ModKey::Alt => "Alt",
        };
        // The shell's own first; those that move the focused window after.
        let of_window = |a: &Action| matches!(a.group(), ActionGroup::Focus | ActionGroup::Windows);
        let mut actions: Vec<Action> = Action::ALL
            .iter()
            .copied()
            .filter(|a| !NOT_IN_PALETTE.contains(a))
            .collect();
        actions.sort_by_key(of_window);
        for action in actions {
            let label = action.label();
            if !keeps(format!("{label}\n{}", action.name())) {
                continue;
            }
            let key = self
                .input
                .keys
                .bindings
                .iter()
                .find(|b| b.action == action.name())
                .map(|b| b.combo.replace("Mod", main))
                .unwrap_or_default();
            found.push(Found {
                kind: FoundKind::Action(action),
                title: label,
                note: key,
                icon: Some("applications-system-symbolic".to_owned()),
            });
        }
        if rest.is_empty() {
            return found;
        }
        let run = |terminal: bool, note: String, icon: &str| Found {
            kind: FoundKind::Run {
                command: rest.to_owned(),
                terminal,
                mine: false,
            },
            title: rest.to_owned(),
            note,
            icon: Some(icon.to_owned()),
        };
        found.push(run(false, tr!("home-run"), "system-run-symbolic"));
        let chosen = !self.settings.text("launch.terminal").trim().is_empty();
        if chosen
            || *self
                .found_sources
                .terminal
                .get_or_insert_with(|| crate::terminal::find("").is_some())
        {
            found.push(run(
                true,
                tr!("home-run-terminal"),
                "utilities-terminal-symbolic",
            ));
        }
        found
    }

    /// Open windows whose title or app has every word, the most recently used first.
    fn found_windows(&mut self, words: &[Word]) -> Vec<Found> {
        let all: Vec<Window> = self
            .grids
            .windows()
            .filter(|w| crate::state::parent_of(w).is_none())
            .cloned()
            .collect();
        let mut found = Vec::new();
        for window in crate::switcher::by_recent(self.switcher.recent(), &all) {
            let info = crate::ipc::ipc_window(&window);
            let app_id = info.app_id.unwrap_or_default();
            let app = self
                .home
                .find(&app_id)
                .and_then(|i| self.home.app(i))
                .map(|a| (a.name.clone(), a.icon.clone()));
            let (name, icon) = app.unwrap_or_else(|| {
                (
                    app_id.rsplit('.').next().unwrap_or(&app_id).to_owned(),
                    Some(self.icons.name_of(&app_id)),
                )
            });
            let title = info.title.unwrap_or_default();
            let text = format!("{title}\n{name}\n{app_id}").to_lowercase();
            let Some(has) = has_words(words, &text, self.home.layouts()) else {
                continue;
            };
            let title = if title.is_empty() {
                name.clone()
            } else {
                title
            };
            found.push((
                has,
                Found {
                    kind: FoundKind::Window(info.id),
                    title,
                    note: name,
                    icon,
                },
            ));
        }
        found.sort_by_key(|(has, _)| *has);
        found
            .into_iter()
            .take(WINDOWS)
            .map(|(_, found)| found)
            .collect()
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
            let read = std::process::Command::new("subline-settings")
                .args(["--search-index", lang.code()])
                .output();
            let entries = match read {
                Ok(out) if out.status.success() => {
                    serde_json::from_slice(&out.stdout).unwrap_or_default()
                }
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
                self.cue(crate::feedback::Cue::Tick);
                self.request_redraw();
            }
            FoundKind::Run {
                command, terminal, ..
            } => {
                let command = match terminal {
                    true => match crate::terminal::find(self.settings.text("launch.terminal")) {
                        Some(t) => t.command(Some(command)),
                        None => return,
                    },
                    false => command.clone(),
                };
                self.home_drawer_asked();
                self.home_search_end();
                self.launch(&command, None);
            }
            FoundKind::Action(action) => {
                let action = *action;
                match self.home.drawer() {
                    // Its window goes into the drawer.
                    Some(_) if action == Action::Terminal => self.home_drawer_asked(),
                    Some(i) => {
                        self.drawer_close(i);
                        if action == Action::ToggleDrawer {
                            return;
                        }
                    }
                    None => {}
                }
                self.home_search_end();
                self.perform(action);
            }
            FoundKind::Window(id) => {
                let window = self
                    .grids
                    .windows()
                    .find(|w| crate::state::window_id(w) == *id)
                    .cloned();
                match (window, self.home.drawer()) {
                    (Some(window), Some(i)) => self.drawer_pick_window(i, &window),
                    (Some(window), None) => self.go_to_window(&window),
                    (None, _) => {}
                }
            }
            FoundKind::Setting { page, key } => {
                self.home_drawer_asked();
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
        let layouts = Layouts::default();
        let w = words("Wi FI", &layouts);
        assert_eq!(has_words(&w, "wi-fi\nwifi", &layouts), Some(Has::AsWritten));
        assert_eq!(has_words(&w, "wireless", &layouts), None);
        assert_eq!(
            has_words(&[], "anything", &layouts),
            None,
            "no words find nothing"
        );
    }

    #[test]
    fn a_word_typed_with_the_other_layout_on_is_found_after_those_as_written() {
        let layouts = Layouts::default();
        let has = |query: &str, text: &str| has_words(&words(query, &layouts), text, &layouts);
        assert_eq!(has("ㅠㄱㅁㅍㄷ", "brave browser"), Some(Has::ByKeys));
        assert_eq!(has("alffldmltjwo", "밀리의서재"), Some(Has::ByKeys));
        assert_eq!(
            has("ghk", "화면 밝기"),
            Some(Has::ByKeys),
            "part of a syllable"
        );
        assert_eq!(
            has("화면 qkfr", "화면 밝기"),
            Some(Has::ByKeys),
            "one word of two"
        );
        assert_eq!(has("a", "밀리"), None, "one key is too little");
        assert_eq!(has("ㅠㄱㅁㅍㄷ", "firefox"), None);
        assert!(Has::AsWritten < Has::ByKeys);
    }
}
