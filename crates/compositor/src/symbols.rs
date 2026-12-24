//! Special characters and emoji, chosen in the symbols panel by name or by group: typed into the
//! app with the keyboard, or put on the clipboard where it takes no text. The ones used lately
//! are kept in `$XDG_STATE_HOME/subline/symbols.json`.

use std::{collections::HashSet, path::PathBuf, rc::Rc, time::Instant};

use subline_i18n::tr;
use subline_ipc::SymbolsState;
use subline_symbols::{Group, Symbol};

use crate::{field::Purpose, panel::PanelKind, state::Subline};

/// The symbols used lately that are kept.
const RECENT: usize = 30;

/// The symbols used lately, latest first, as they are typed.
#[derive(Debug, Default, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
struct Recent(Vec<String>);

fn path() -> PathBuf {
    subline_config::file::state_dir().join("symbols.json")
}

impl Recent {
    fn load() -> Self {
        std::fs::read_to_string(path())
            .ok()
            .and_then(|text| serde_json::from_str(&text).ok())
            .unwrap_or_default()
    }

    fn used(&mut self, text: &str) {
        self.0.retain(|t| t != text);
        self.0.insert(0, text.to_owned());
        self.0.truncate(RECENT);
    }

    /// Kept for next time; a file that cannot be written leaves them in memory only.
    fn save(&self) {
        let path = path();
        let saved = path
            .parent()
            .map_or(Ok(()), std::fs::create_dir_all)
            .and_then(|()| {
                let tmp = path.with_extension("json.tmp");
                std::fs::write(&tmp, serde_json::to_string(&self.0).unwrap_or_default())?;
                std::fs::rename(tmp, &path)
            });
        if let Err(err) = saved {
            tracing::warn!(%err, "symbols: the ones used lately are not saved");
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SectionKind {
    Recent,
    Group(Group),
    /// What the filter finds.
    Found,
}

#[derive(Debug)]
pub struct Section {
    pub kind: SectionKind,
    pub items: Vec<&'static Symbol>,
}

/// What the panel shows.
#[derive(Debug, Default)]
pub struct SymbolFacts {
    pub filter: String,
    pub sections: Vec<Section>,
}

/// Whether the panel stays for another once one is chosen.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum After {
    /// It stays: a finger chose, or Ctrl was held with Enter.
    Stay,
    /// It closes, unless Ctrl is held: the pointer chose, or Enter.
    Close,
}

#[derive(Default)]
pub struct Symbols {
    /// Read when the panel first opens.
    recent: Option<Recent>,
    /// The ones used while the panel is out go first the next time it opens: what is under a
    /// finger does not move.
    facts: Option<Rc<SymbolFacts>>,
    /// The emoji not drawn in colour here, left out.
    missing: Option<HashSet<&'static str>>,
}

impl Symbols {
    fn recent(&mut self) -> &mut Recent {
        self.recent.get_or_insert_with(Recent::load)
    }

    fn facts(&mut self, filter: &str, mut drawn: impl FnMut(&str) -> bool) -> Rc<SymbolFacts> {
        if let Some(facts) = self.facts.as_ref().filter(|f| f.filter == filter) {
            return facts.clone();
        }
        let missing = self.missing.get_or_insert_with(|| {
            let emoji = subline_symbols::all().iter().filter(|s| s.group.emoji());
            emoji.map(|s| s.text).filter(|t| !drawn(t)).collect()
        });
        let seen = |s: &&'static Symbol| !missing.contains(s.text);
        let recent = self.recent.get_or_insert_with(Recent::load);
        let sections = if filter.trim().is_empty() {
            let used = recent.0.iter().filter_map(|t| subline_symbols::find(t));
            std::iter::once(Section {
                kind: SectionKind::Recent,
                items: used.filter(seen).collect(),
            })
            .chain(Group::ALL.iter().map(|&group| Section {
                kind: SectionKind::Group(group),
                items: subline_symbols::of(group).iter().filter(seen).collect(),
            }))
            .filter(|s| !s.items.is_empty())
            .collect()
        } else {
            let mut items = subline_symbols::search(filter, &recent.0);
            items.retain(seen);
            vec![Section {
                kind: SectionKind::Found,
                items,
            }]
        };
        let facts = Rc::new(SymbolFacts {
            filter: filter.to_owned(),
            sections,
        });
        self.facts = Some(facts.clone());
        facts
    }
}

impl Subline {
    pub fn symbol_facts(&mut self) -> Rc<SymbolFacts> {
        let filter = self.panel_filter(Purpose::Symbols).unwrap_or_default();
        let paint = &mut self.paint;
        self.symbols
            .facts(&filter, |emoji| paint.emoji_drawn(emoji))
    }

    pub fn symbols_toggle(&mut self) {
        let open = !self.desk().shell.panel.wants(PanelKind::Symbols);
        let (now, omega) = (Instant::now(), self.recognizer.config.spring_omega);
        let panel = &mut self.desk_mut().shell.panel;
        if open {
            panel.symbols = Default::default();
            self.symbols.facts = None;
        }
        let panel = &mut self.desk_mut().shell.panel;
        panel.settle(PanelKind::Symbols, open, now, omega);
        self.panel_fields_follow();
    }

    pub fn symbols_close(&mut self) {
        self.panel_close(PanelKind::Symbols);
    }

    /// The panel is gone from every display: what drawing it kept goes too.
    pub fn symbols_tick(&mut self) {
        if self.symbols.facts.is_some() && !self.panels().any(|p| p.shown(PanelKind::Symbols)) {
            self.symbols.facts = None;
            self.paint.glyphs_forget();
        }
    }

    pub fn symbol_pick(&mut self, symbol: &'static Symbol, after: After) {
        let held = self.keyboard().modifier_state().ctrl;
        self.symbol_give(symbol.text);
        if !self.text_input_secret() {
            let recent = self.symbols.recent();
            recent.used(symbol.text);
            recent.save();
        }
        if after == After::Close && !held {
            self.symbols_close();
        }
    }

    /// Into the app's text, past the panel's own field; an app that takes none is told to paste.
    fn symbol_give(&mut self, text: &str) {
        if self.lock.locked() {
            return;
        }
        if self.text_inputs.active().is_some() {
            self.text_inputs.send(text, "");
            return;
        }
        self.clipboard_set(text.to_owned());
        self.clipboard_remember(text.to_owned());
        self.notes_post(&tr!("symbols-title"), &tr!("symbols-copied"), text, None);
    }

    pub fn symbols_state(&mut self) -> Option<SymbolsState> {
        let here = self.here_at_hand()?;
        let panel = &self.desk().shell.panel;
        if !panel.is_open(PanelKind::Symbols) || panel.is_moving() {
            return None;
        }
        self.with_panel(&here, false, |panel, cx, kit, paint, _| {
            panel.symbols_report(cx, kit, paint)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_latest_used_goes_first_once() {
        let mut recent = Recent::default();
        for text in ["→", "※", "→"] {
            recent.used(text);
        }
        assert_eq!(recent.0, ["→", "※"]);
        for i in 0..RECENT {
            recent.used(&i.to_string());
        }
        assert_eq!(recent.0.len(), RECENT);
        assert!(!recent.0.contains(&"※".to_owned()));
    }
}
