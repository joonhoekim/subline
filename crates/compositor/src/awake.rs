//! What keeps the machine from sleeping by itself, named for the person: windows and apps that
//! keep the screen on, and those that hold only the sleep off.

use smithay::{reexports::wayland_server::Resource, wayland::compositor::get_parent};
use subline_i18n::tr;

use crate::state::Subline;

/// How much of a program's own text is kept [characters]; a row shows what fits of it.
const KEPT: usize = 160;
/// How much of it is looked at for that: it may be megabytes of nothing to see.
const READ: usize = 8 * KEPT;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Keeper {
    pub name: String,
    /// In its own words; empty where it gave none.
    pub why: String,
    /// The screen stays on for it too.
    pub screen: bool,
}

/// A program's text as one line of what can be seen: no control characters, nothing that turns
/// the direction of the text around it, and an end.
pub fn clean(text: &str) -> String {
    let hidden = |c: char| {
        matches!(c, '\u{61c}' | '\u{200b}' | '\u{200e}' | '\u{200f}' | '\u{202a}'..='\u{202e}'
            | '\u{2060}'..='\u{2069}' | '\u{feff}')
    };
    let mut out = String::new();
    let mut count = 0;
    let mut gap = false;
    for c in text.chars().take(READ).filter(|c| !hidden(*c)) {
        if c.is_whitespace() || c.is_control() {
            gap = !out.is_empty();
            continue;
        }
        if count >= KEPT {
            out.push('…');
            break;
        }
        if std::mem::take(&mut gap) {
            out.push(' ');
            count += 1;
        }
        out.push(c);
        count += 1;
    }
    out
}

impl Subline {
    /// Whether something but the switch (`power.keep_awake`) keeps the machine from sleeping by
    /// itself.
    pub fn kept_awake(&self) -> bool {
        self.power.inhibitors.iter().any(|s| s.is_alive())
            || self.portal.inhibits.idle()
            || self.sleep_held()
    }

    /// Whether something holds only the sleep off, behind the lock too.
    pub fn sleep_held(&self) -> bool {
        // A sleeping machine cannot ring: idle sleep waits while a timer runs.
        self.portal.inhibits.suspend()
            || self.providers.idle_locks.held
            || self.countdowns.model.running()
    }

    /// Who they are: those that keep the screen on first.
    pub fn keepers(&mut self) -> Vec<Keeper> {
        let mut keepers = Vec::new();
        let surfaces: Vec<_> = self.power.inhibitors.iter().cloned().collect();
        for mut surface in surfaces.into_iter().filter(|s| s.is_alive()) {
            while let Some(parent) = get_parent(&surface) {
                surface = parent;
            }
            let window = self.window_for_surface(&surface);
            let app_id = window.as_ref().and_then(crate::state::window_app_id);
            let why = window.as_ref().and_then(crate::state::window_title);
            keepers.push(Keeper {
                name: self.keeper_name(app_id.as_deref().unwrap_or_default()),
                why: clean(&why.unwrap_or_default()),
                screen: true,
            });
        }
        // Surfaces are kept in no order: by name, a row stays where it was.
        keepers.sort_by(|a, b| (&a.name, &a.why).cmp(&(&b.name, &b.why)));
        for inhibit in self.portal.inhibits.awake() {
            keepers.push(Keeper {
                name: self.keeper_name(&inhibit.app_id),
                why: clean(&inhibit.reason),
                screen: inhibit.idle(),
            });
        }
        for lock in self.providers.idle_locks.by.clone() {
            keepers.push(Keeper {
                name: named(lock.who),
                why: lock.why,
                screen: false,
            });
        }
        if self.providers.idle_locks.held && self.providers.idle_locks.by.is_empty() {
            keepers.push(Keeper {
                name: named(String::new()),
                why: String::new(),
                screen: false,
            });
        }
        if self.countdowns.model.running() {
            keepers.push(Keeper {
                name: tr!("timer-app"),
                why: tr!("control-keep-awake-timer"),
                screen: false,
            });
        }
        keepers.sort_by_key(|k| !k.screen);
        let mut seen: Vec<Keeper> = Vec::new();
        for keeper in keepers {
            if !seen.contains(&keeper) {
                seen.push(keeper);
            }
        }
        seen
    }

    /// The app's name as home shows it, else its id's last part.
    fn keeper_name(&mut self, app_id: &str) -> String {
        let home = &mut self.home;
        let name = match home.find(app_id).and_then(|i| home.app(i)) {
            Some(app) => app.name.clone(),
            None => app_id.rsplit('.').next().unwrap_or(app_id).to_owned(),
        };
        named(clean(&name))
    }
}

fn named(name: String) -> String {
    if name.is_empty() {
        tr!("control-keep-awake-unnamed")
    } else {
        name
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_programs_text_is_one_line_with_an_end() {
        assert_eq!(clean("  a\n\tb\u{7}c\u{1b}[31m "), "a b c [31m");
        assert_eq!(clean("a\u{202e}b\u{2066}c\u{200b}\u{61c}"), "abc");
        assert_eq!(clean("\n\u{0}"), "");
        assert_eq!(clean("백업 👩‍💻"), "백업 👩‍💻");
        let long = clean(&"가".repeat(5000));
        assert_eq!(long.chars().count(), KEPT + 1);
        assert!(long.ends_with('…'));
    }
}
