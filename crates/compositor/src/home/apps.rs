use std::collections::HashMap;

use smithay::{
    desktop::Window,
    utils::{Logical, Rectangle},
};
use subline_i18n::tr;

use super::Home;
use crate::{
    desktop::{self, Entry},
    state::Subline,
};

pub struct App {
    /// The desktop file id.
    pub id: String,
    id_lower: String,
    wm_class: Option<String>,
    pub name: String,
    lower: String,
    /// The keys that type the name in the session's layouts, kept by `Home`: the grid is
    /// worked out every frame.
    keys: String,
    terms: String,
    pub icon: Option<String>,
    exec: String,
    terminal: bool,
    /// SingleMainWindow: opening it again goes to the window it has.
    single: bool,
    /// Its desktop actions ("New Window"), by name, with their commands.
    pub(super) actions: Vec<(String, String)>,
}

impl Home {
    /// Every app shown without a search under the categories it is written in, in the order
    /// written, then those in none under "other" by name; none when no category has an app shown.
    pub(super) fn groups(&mut self) -> Vec<Group> {
        let from = (self.listed, self.hidden_changes, self.categories_changes);
        if let Some((f, groups)) = &self.groups
            && *f == from
        {
            return groups.clone();
        }
        let shown = self.shown("");
        let apps = self.apps.as_deref().unwrap_or_default();
        let by_id: HashMap<&str, usize> = shown
            .iter()
            .map(|&i| (apps[i].id_lower.as_str(), i))
            .collect();
        let mut placed = vec![false; apps.len()];
        let mut groups: Vec<Group> = Vec::new();
        for (name, ids) in &self.categories {
            let mut members: Vec<usize> = Vec::new();
            for &i in ids.iter().filter_map(|id| by_id.get(id.as_str())) {
                if !members.contains(&i) {
                    members.push(i);
                    placed[i] = true;
                }
            }
            if !members.is_empty() {
                groups.push(Group {
                    name: name.clone(),
                    apps: members,
                });
            }
        }
        let rest: Vec<usize> = shown.iter().copied().filter(|&i| !placed[i]).collect();
        if !groups.is_empty() && !rest.is_empty() {
            groups.push(Group {
                name: tr!("home-category-other"),
                apps: rest,
            });
        }
        self.groups = Some((from, groups.clone()));
        groups
    }

    fn apps(&mut self) -> &[App] {
        let layouts = &self.layouts;
        self.apps.get_or_insert_with(|| {
            let mut apps = load_apps();
            name_keys(&mut apps, layouts);
            apps
        })
    }

    pub fn layouts(&self) -> &crate::typed::Layouts {
        &self.layouts
    }

    /// `home.search_one_key` as it is now.
    pub fn set_one_key(&mut self, one_key: bool) {
        self.layouts.one_key = one_key;
    }

    /// The session's keyboard layouts changed.
    pub fn set_layouts(&mut self, layouts: crate::typed::Layouts) {
        let one_key = self.layouts.one_key;
        self.layouts = layouts;
        self.layouts.one_key = one_key;
        if let Some(apps) = &mut self.apps {
            name_keys(apps, &self.layouts);
        }
    }

    pub fn app(&mut self, index: usize) -> Option<&App> {
        self.apps().get(index)
    }

    /// The name of the app that `command` starts, if it is just one's own.
    pub fn name_of_command(&mut self, command: &str) -> Option<String> {
        self.apps()
            .iter()
            .find(|a| a.exec == command)
            .map(|a| a.name.clone())
    }

    /// The name of the app `app_id` is.
    pub fn name_of_app(&mut self, app_id: &str) -> Option<String> {
        let index = self.find(app_id)?;
        self.app(index).map(|a| a.name.clone())
    }

    /// The app a window's app_id (or a desktop file id) belongs to: by desktop file id, then
    /// StartupWMClass, then the ids' last segments, as icons are found.
    pub fn find(&mut self, app_id: &str) -> Option<usize> {
        if let Some(found) = self.found.get(app_id) {
            return *found;
        }
        let lower = app_id.to_lowercase();
        let last = |id: &str| id.rsplit('.').next().unwrap_or(id).to_owned();
        let found = {
            let apps = self.apps();
            let by = |f: &dyn Fn(&App) -> bool| apps.iter().position(f);
            by(&|a| a.id_lower == lower)
                .or_else(|| by(&|a| a.wm_class.as_deref() == Some(lower.as_str())))
                .or_else(|| by(&|a| last(&a.id_lower) == lower || a.id_lower == last(&lower)))
                .or_else(|| by(&|a| last(&a.id_lower) == last(&lower)))
        };
        self.found.insert(app_id.to_owned(), found);
        found
    }

    /// The app whose desktop file is `entry`, with or without its ending; none that is only like it.
    pub fn of_entry(&mut self, entry: &str) -> Option<usize> {
        let lower = entry.to_lowercase();
        let apps = self.apps();
        let by = |id: &str| apps.iter().position(|a| a.id_lower == id);
        by(&lower).or_else(|| by(lower.strip_suffix(".desktop")?))
    }

    fn launches(&mut self) -> &mut crate::launches::Launches {
        self.launches
            .get_or_insert_with(crate::launches::Launches::load)
    }

    /// App `index` was opened, for the frequent row.
    pub(super) fn record(&mut self, index: usize) {
        let Some(id) = self.app(index).map(|a| a.id.clone()) else {
            return;
        };
        self.launches().record(&id, crate::launches::now());
        self.opened += 1;
    }

    /// Up to `n` of the apps shown, opened most lately and often.
    pub(super) fn frequent(&mut self, n: usize, drawer: bool) -> Vec<usize> {
        let from = (n, self.opened, self.listed, self.hidden_changes);
        if let Some((f, row)) = &self.frequent[drawer as usize]
            && *f == from
        {
            return row.clone();
        }
        let shown = self.shown("");
        self.launches();
        let apps = self.apps.as_deref().unwrap_or_default();
        let ids = shown.iter().map(|&i| apps[i].id.as_str());
        let top = self
            .launches
            .as_ref()
            .map_or_else(Vec::new, |l| l.top(ids, n, crate::launches::now()));
        let row: Vec<usize> = top
            .into_iter()
            .filter_map(|id| shown.iter().copied().find(|&i| apps[i].id == id))
            .collect();
        self.frequent[drawer as usize] = Some((from, row.clone()));
        row
    }

    /// The apps matching `query` (every one when it is empty): names that start with it first,
    /// then names with it inside, then generic names and keywords, then names the query's keys
    /// type with the other layout on, each by name.
    pub(super) fn shown(&mut self, query: &str) -> Vec<usize> {
        let query = query.trim().to_lowercase();
        let keys = self.layouts.query(&query);
        self.apps();
        if query.starts_with('>') {
            return Vec::new();
        }
        let hidden = &self.hidden;
        let mut found: Vec<(u8, usize)> = self
            .apps
            .as_deref()
            .unwrap_or_default()
            .iter()
            .enumerate()
            .filter(|(_, a)| !hidden.contains(&a.id_lower))
            .filter_map(|(i, a)| {
                let name = &a.lower;
                let rank =
                    if query.is_empty() || name.split_whitespace().any(|w| w.starts_with(&query)) {
                        0
                    } else if name.contains(&query) {
                        1
                    } else if a.terms.contains(&query) {
                        2
                    } else if crate::typed::keys_in(&keys, &a.keys) {
                        3
                    } else {
                        return None;
                    };
                Some((rank, i))
            })
            .collect();
        found.sort();
        found.into_iter().map(|(_, i)| i).collect()
    }
}

fn name_keys(apps: &mut [App], layouts: &crate::typed::Layouts) {
    for app in apps {
        app.keys = layouts.keys(&app.lower);
    }
}

/// A category on home's grid: its name over its apps.
#[derive(Debug, Clone, PartialEq)]
pub struct Group {
    pub name: String,
    pub apps: Vec<usize>,
}

impl Subline {
    /// The launch card grows from `from`, the app's icon where it was tapped.
    /// The id of the tile kept for its window, when one is.
    pub fn app_launch(
        &mut self,
        index: usize,
        from: Option<Rectangle<i32, Logical>>,
    ) -> Option<u64> {
        self.home.record(index);
        if let Some(window) = self.app_raised(index) {
            self.go_to_window(&window);
            return None;
        }
        // Opened again while it loads: to the tile kept for its window, not a second launch.
        let single = self
            .home
            .apps()
            .get(index)
            .filter(|a| a.single)
            .map(|a| a.id.clone());
        if let Some(id) = single.and_then(|app| self.coming_of_app(&app)) {
            self.go_to_coming(id);
            return None;
        }
        let exec = self.home.apps().get(index).map(|a| a.exec.clone())?;
        self.app_run(index, &exec, from)
    }

    /// The window opening app `index` goes to instead: one of an app that keeps one window.
    pub(super) fn app_raised(&mut self, index: usize) -> Option<Window> {
        let single = self.settings.flag("launch.raise")
            && self.home.apps().get(index).is_some_and(|a| a.single);
        single.then(|| self.app_window(index)).flatten()
    }

    /// `exec`: the app's own command or one of its actions'.
    pub(super) fn app_run(
        &mut self,
        index: usize,
        exec: &str,
        from: Option<Rectangle<i32, Logical>>,
    ) -> Option<u64> {
        let app = self.home.apps().get(index)?;
        let command = if app.terminal {
            let terminal = crate::terminal::find(self.settings.text("launch.terminal"))?;
            terminal.command(Some(exec))
        } else {
            exec.to_owned()
        };
        let card = from.map(|from| crate::launch::Card {
            app: app.id.clone(),
            icon: app.icon.clone(),
            name: app.name.clone(),
            from: Some(from),
        });
        self.launch(&command, card)
    }

    /// The terminal chosen, with a tile kept for its window: the card of its app where it is one
    /// of the apps, of its program's name under the terminal's icon where not.
    pub fn terminal_launch(&mut self) {
        let Some(terminal) = crate::terminal::find(self.settings.text("launch.terminal")) else {
            return;
        };
        let program = terminal.program();
        let program = program.rsplit('/').next().unwrap_or(program).to_owned();
        let index = self.home.find(&program);
        let app = index.and_then(|i| self.home.apps().get(i));
        let card = crate::launch::Card {
            app: app.map_or_else(|| program.clone(), |a| a.id.clone()),
            icon: app
                .and_then(|a| a.icon.clone())
                .or_else(|| Some("utilities-terminal".to_owned())),
            name: app.map_or(program, |a| a.name.clone()),
            from: None,
        };
        self.launch(&terminal.command(None), Some(card));
    }

    /// The app's most recently used window.
    fn app_window(&mut self, index: usize) -> Option<Window> {
        let all: Vec<Window> = self
            .grids
            .windows()
            .filter(|w| crate::state::parent_of(w).is_none())
            .cloned()
            .collect();
        crate::switcher::by_recent(self.switcher.recent(), &all)
            .into_iter()
            .find(|w| {
                crate::state::window_app_id(w).is_some_and(|id| self.home.find(&id) == Some(index))
            })
    }
}

fn load_apps() -> Vec<App> {
    let lang = desktop::lang();
    let mut apps: Vec<App> = desktop::applications()
        .iter()
        .filter_map(|(id, entry)| app(id, entry, &lang))
        .collect();
    apps.sort_by_key(|a| a.name.to_lowercase());
    tracing::info!(apps = apps.len(), "home");
    apps
}

fn app(id: &str, entry: &Entry, lang: &str) -> Option<App> {
    if entry.get("Type") != Some("Application") || entry.flag("NoDisplay") || entry.flag("Hidden") {
        return None;
    }
    // OnlyShowIn is not followed: another desktop's apps are shown, and hidden by hand.
    if entry
        .get("NotShowIn")
        .is_some_and(|v| v.split(';').any(|d| d.eq_ignore_ascii_case("subline")))
    {
        return None;
    }
    let name = entry.localized("Name", lang)?.to_owned();
    let terms = [
        Some(name.as_str()),
        entry.localized("GenericName", lang),
        entry.localized("Keywords", lang),
    ]
    .into_iter()
    .flatten()
    .collect::<Vec<_>>()
    .join(" ")
    .to_lowercase();
    Some(App {
        id: id.to_owned(),
        id_lower: id.to_lowercase(),
        wm_class: entry.get("StartupWMClass").map(str::to_lowercase),
        lower: name.to_lowercase(),
        keys: String::new(),
        terms,
        name,
        icon: entry.get("Icon").map(str::to_owned),
        exec: strip_field_codes(entry.get("Exec")?),
        terminal: entry.flag("Terminal"),
        single: entry.flag("SingleMainWindow"),
        actions: entry
            .actions()
            .into_iter()
            .filter_map(|(_, a)| {
                Some((
                    a.localized("Name", lang)?.to_owned(),
                    strip_field_codes(a.get("Exec")?),
                ))
            })
            .collect(),
    })
}

/// Exec without its field codes (%f, %U, ...): home launches with no files.
pub fn strip_field_codes(exec: &str) -> String {
    let mut out = String::new();
    let mut chars = exec.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '%' {
            if let Some('%') = chars.next() {
                out.push('%')
            }
        } else {
            out.push(c);
        }
    }
    out.split_whitespace().collect::<Vec<_>>().join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exec_field_codes() {
        assert_eq!(
            strip_field_codes("gnome-text-editor %U"),
            "gnome-text-editor"
        );
        assert_eq!(strip_field_codes("foo --bar=%% %f baz"), "foo --bar=% baz");
    }

    #[test]
    fn desktop_entries() {
        let entry = Entry::parse(
            "[Desktop Entry]\nType=Application\nName=Text Editor\nName[ko]=텍스트 편집기\nExec=edit %U\nIcon=edit\n",
        );
        let parsed = app("edit", &entry, "ko_KR").unwrap();
        assert_eq!(
            (
                parsed.name.as_str(),
                parsed.exec.as_str(),
                parsed.icon.as_deref()
            ),
            ("텍스트 편집기", "edit", Some("edit"))
        );
        assert_eq!(app("edit", &entry, "en_US").unwrap().name, "Text Editor");
        assert!(
            app(
                "x",
                &Entry::parse(
                    "[Desktop Entry]\nType=Application\nName=B\nExec=b\nNoDisplay=true\n"
                ),
                "en_US"
            )
            .is_none()
        );
        assert!(
            app(
                "x",
                &Entry::parse(
                    "[Desktop Entry]\nType=Application\nName=C\nExec=c\nOnlyShowIn=GNOME;\n"
                ),
                "en_US"
            )
            .is_some(),
            "another desktop's app is shown"
        );
        assert!(
            app(
                "x",
                &Entry::parse(
                    "[Desktop Entry]\nType=Application\nName=D\nExec=d\nNotShowIn=GNOME;subline;\n"
                ),
                "en_US"
            )
            .is_none()
        );
    }

    #[test]
    fn apps_found_by_app_id() {
        let entry = |extra: &str| {
            Entry::parse(&format!(
                "[Desktop Entry]\nType=Application\nName=N\nExec=n\n{extra}"
            ))
        };
        let apps = [
            ("org.gnome.Nautilus", ""),
            ("foot", ""),
            ("chromium", "StartupWMClass=Chromium-browser\n"),
        ];
        let mut home = Home {
            apps: Some(
                apps.iter()
                    .map(|(id, extra)| app(id, &entry(extra), "en_US").unwrap())
                    .collect(),
            ),
            ..Default::default()
        };
        assert_eq!(home.find("org.gnome.Nautilus"), Some(0));
        assert_eq!(home.find("org.gnome.nautilus"), Some(0));
        assert_eq!(home.find("Nautilus"), Some(0), "the last segment");
        assert_eq!(home.find("org.codeberg.dnkl.foot"), Some(1));
        assert_eq!(home.find("chromium-browser"), Some(2), "StartupWMClass");
        assert_eq!(home.find("weston-terminal"), None);
        assert_eq!(
            home.app(0).unwrap().id,
            "org.gnome.Nautilus",
            "the id keeps its case"
        );
        assert!(
            home.set_hidden(&["org.gnome.nautilus".into()])
                && !home.set_hidden(&["org.gnome.Nautilus".into()])
        );
        assert_eq!(home.shown(""), [1, 2], "left out of the grid");
        assert_eq!(
            home.find("org.gnome.Nautilus"),
            Some(0),
            "still found for its windows"
        );
    }

    #[test]
    fn a_name_typed_with_the_other_layout_on_is_found_last() {
        let entry = |name: &str| {
            Entry::parse(&format!(
                "[Desktop Entry]\nType=Application\nName={name}\nExec=n\n"
            ))
        };
        let names = ["Brave", "밀리의서재", "Alfred", "Files"];
        let mut home = Home {
            apps: Some(
                names
                    .iter()
                    .map(|name| app(name, &entry(name), "en_US").unwrap())
                    .collect(),
            ),
            ..Default::default()
        };
        home.set_layouts(Default::default());
        assert_eq!(home.shown("ㅠㄱㅁㅍㄷ"), [0], "brave with Hangul on");
        assert_eq!(
            home.shown("alffldmltjwo"),
            [1],
            "밀리의서재 with Hangul off"
        );
        assert_eq!(home.shown("alf"), [2, 1], "a name as it is comes first");
        assert_eq!(
            home.shown("f"),
            [3, 2],
            "one key is not looked for by its key"
        );
        home.set_one_key(true);
        assert_eq!(home.shown("ㅠ"), [0], "unless the setting has it");
    }
}
