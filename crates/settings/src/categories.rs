//! 홈의 분류: `[[home.categories]]`, each a name over its apps in order, made, renamed, ordered
//! and taken out here; and filled from the apps' own `Categories=` when asked, into the file.

use std::{cell::RefCell, rc::Rc};

use adw::prelude::*;
use gtk::{gio, glib};
use subline_config::categories::{self, Category, Listed};
use subline_i18n::tr;

use crate::{
    file::Shared,
    installed,
    pinned::moved,
    ui::Ui,
    widgets::{self, icon_button},
};

/// An installed app: its desktop file id without `.desktop`, its `Categories=`, its info.
struct Installed {
    id: String,
    categories: Vec<String>,
    info: gio::AppInfo,
}

fn installed() -> Vec<Installed> {
    installed::list()
        .into_iter()
        .map(|app| {
            let categories = app
                .path
                .as_deref()
                .and_then(|p| std::fs::read_to_string(p).ok())
                .and_then(|t| installed::entry_keys(&t).remove("Categories"));
            let categories = categories
                .map(|c| {
                    c.split(';')
                        .filter(|c| !c.is_empty())
                        .map(str::to_owned)
                        .collect()
                })
                .unwrap_or_default();
            Installed {
                id: app
                    .id
                    .strip_suffix(".desktop")
                    .unwrap_or(&app.id)
                    .to_owned(),
                categories,
                info: app.info,
            }
        })
        .collect()
}

/// A category's place in the list as a key that stays while it is renamed elsewhere or others
/// move: its name, and which of that name it is.
fn keys(list: &[Category]) -> Vec<String> {
    list.iter()
        .enumerate()
        .map(|(i, c)| {
            format!(
                "{}\u{1f}{}",
                c.name,
                list[..i].iter().filter(|o| o.name == c.name).count()
            )
        })
        .collect()
}

/// `list` with category `at`'s apps changed by `f`.
fn with_apps(list: &[Category], at: usize, f: impl FnOnce(&mut Vec<String>)) -> Vec<Category> {
    let mut list = list.to_vec();
    if let Some(c) = list.get_mut(at) {
        f(&mut c.apps);
    }
    list
}

/// A category shown: its expander and the rows inside it now.
struct Shown {
    key: String,
    expander: adw::ExpanderRow,
    up: gtk::Button,
    down: gtk::Button,
    name: adw::EntryRow,
    inside: RefCell<Vec<gtk::Widget>>,
}

struct Categories {
    ui: Ui,
    file: Shared,
    group: adw::PreferencesGroup,
    empty: adw::ActionRow,
    new: adw::EntryRow,
    shown: RefCell<Vec<Rc<Shown>>>,
    list: RefCell<Vec<Category>>,
    hidden: RefCell<Vec<String>>,
    apps: RefCell<Vec<Installed>>,
}

pub fn group(ui: &Ui, file: &Shared, page: &adw::PreferencesPage) -> adw::PreferencesGroup {
    // Right under the knob's group of the same title, so without one of its own.
    let group = adw::PreferencesGroup::new();
    group.set_description(Some(&tr!("categories-about")));
    let fill = gtk::Button::with_label(&tr!("categories-fill"));
    fill.add_css_class("flat");
    fill.set_tooltip_text(Some(&tr!("categories-fill-about")));
    let header = gtk::Box::new(gtk::Orientation::Horizontal, 6);
    header.append(&fill);
    group.set_header_suffix(Some(&header));
    let empty = adw::ActionRow::new();
    empty.set_title(&tr!("categories-none"));
    empty.add_css_class("dim-label");
    group.add(&empty);
    let new = adw::EntryRow::new();
    new.set_title(&tr!("categories-new"));
    new.set_show_apply_button(true);
    group.add(&new);
    let this = Rc::new(Categories {
        ui: ui.clone(),
        file: file.clone(),
        group: group.clone(),
        empty,
        new: new.clone(),
        shown: Default::default(),
        list: Default::default(),
        hidden: Default::default(),
        apps: Default::default(),
    });
    {
        let this = this.clone();
        file.listen(move |settings| {
            this.list.replace(settings.home_categories.clone());
            this.hidden.replace(settings.home_hidden.clone());
            this.render();
        });
    }
    {
        let this = this.clone();
        page.connect_map(move |_| {
            this.apps.replace(installed());
            this.render();
        });
    }
    {
        let this = this.clone();
        fill.connect_clicked(move |_| this.fill());
    }
    {
        let this = this.clone();
        new.connect_apply(move |entry| {
            let name = entry.text().trim().to_owned();
            if name.is_empty() {
                return;
            }
            let mut list = this.list.borrow().clone();
            list.push(Category {
                name,
                apps: Vec::new(),
            });
            this.write(list);
            entry.set_text("");
        });
    }
    group
}

impl Categories {
    fn write(self: &Rc<Self>, list: Vec<Category>) {
        self.file.change(move |text| categories::edit(text, &list));
    }

    fn at(&self, key: &str) -> Option<usize> {
        keys(&self.list.borrow()).iter().position(|k| k == key)
    }

    fn app(&self, id: &str) -> Option<gio::AppInfo> {
        self.apps
            .borrow()
            .iter()
            .find(|a| a.id.eq_ignore_ascii_case(id))
            .map(|a| a.info.clone())
    }

    fn render(self: &Rc<Self>) {
        let list = self.list.borrow().clone();
        let keys = keys(&list);
        let current: Vec<String> = self.shown.borrow().iter().map(|s| s.key.clone()).collect();
        if current != keys {
            let old: Vec<Rc<Shown>> = self.shown.borrow_mut().drain(..).collect();
            for s in &old {
                self.group.remove(&s.expander);
            }
            let mut shown = Vec::new();
            for key in &keys {
                let s = old
                    .iter()
                    .find(|s| &s.key == key)
                    .cloned()
                    .unwrap_or_else(|| self.make(key));
                self.group.add(&s.expander);
                shown.push(s);
            }
            self.group.remove(&self.new);
            self.group.add(&self.new);
            self.shown.replace(shown);
        }
        self.empty.set_visible(list.is_empty());
        let last = list.len().saturating_sub(1);
        for (i, (s, category)) in self.shown.borrow().iter().zip(&list).enumerate() {
            s.expander
                .set_title(&glib::markup_escape_text(&category.name));
            s.expander
                .set_subtitle(&tr!("categories-count", count = category.apps.len()));
            s.up.set_sensitive(i > 0);
            s.down.set_sensitive(i < last);
            if !widgets::is_editing(&s.name) {
                s.name.set_text(&category.name);
            }
            self.fill_inside(s, category);
        }
    }

    fn make(self: &Rc<Self>, key: &str) -> Rc<Shown> {
        let expander = adw::ExpanderRow::new();
        let (up, down, remove) = (
            icon_button("go-up-symbolic", &tr!("categories-up")),
            icon_button("go-down-symbolic", &tr!("categories-down")),
            icon_button("user-trash-symbolic", &tr!("categories-remove")),
        );
        // An expander's suffixes go from its end inward.
        for b in [&remove, &down, &up] {
            expander.add_suffix(b);
        }
        let name = adw::EntryRow::new();
        name.set_title(&tr!("categories-name"));
        name.set_show_apply_button(true);
        expander.add_row(&name);
        let s = Rc::new(Shown {
            key: key.to_owned(),
            expander,
            up: up.clone(),
            down: down.clone(),
            name: name.clone(),
            inside: Default::default(),
        });
        for (b, up) in [(&up, true), (&down, false)] {
            let (this, key) = (self.clone(), key.to_owned());
            b.connect_clicked(move |_| {
                let Some(at) = this.at(&key) else { return };
                let mut list = this.list.borrow().clone();
                if let Some(j) =
                    if up { at.checked_sub(1) } else { Some(at + 1) }.filter(|&j| j < list.len())
                {
                    list.swap(at, j);
                    this.write(list);
                }
            });
        }
        {
            let (this, key) = (self.clone(), key.to_owned());
            remove.connect_clicked(move |_| {
                let Some(at) = this.at(&key) else { return };
                let before = this.list.borrow().clone();
                let mut list = before.clone();
                let gone = list.remove(at);
                this.write(list);
                let undo = this.clone();
                this.ui.toast_undo(
                    &tr!("categories-removed", name = gone.name.as_str()),
                    move || undo.write(before.clone()),
                );
            });
        }
        {
            let (this, key) = (self.clone(), key.to_owned());
            name.connect_apply(move |entry| {
                let text = entry.text().trim().to_owned();
                let Some(at) = this.at(&key) else { return };
                if text.is_empty() {
                    return;
                }
                let mut list = this.list.borrow().clone();
                list[at].name = text;
                this.write(list);
            });
        }
        s
    }

    /// The apps inside a category, each to move or take out, and the button that adds one.
    fn fill_inside(self: &Rc<Self>, s: &Rc<Shown>, category: &Category) {
        for widget in s.inside.borrow_mut().drain(..) {
            s.expander.remove(&widget);
        }
        let last = category.apps.len().saturating_sub(1);
        let mut inside = Vec::new();
        for (i, id) in category.apps.iter().enumerate() {
            let row = adw::ActionRow::new();
            row.set_use_markup(false);
            let info = self.app(id);
            row.set_title(
                &info
                    .as_ref()
                    .map_or_else(|| id.clone(), |a| a.display_name().to_string()),
            );
            if info.is_none() && !self.apps.borrow().is_empty() {
                row.set_subtitle(&tr!("pinned-not-installed"));
                row.add_css_class("dim-label");
            }
            row.add_prefix(&widgets::app_icon(
                info.as_ref().and_then(|a| a.icon()).as_ref(),
                None,
            ));
            let (up, down, remove) = (
                icon_button("go-up-symbolic", &tr!("categories-app-up")),
                icon_button("go-down-symbolic", &tr!("categories-app-down")),
                icon_button("list-remove-symbolic", &tr!("categories-app-remove")),
            );
            up.set_sensitive(i > 0);
            down.set_sensitive(i < last);
            for b in [&up, &down, &remove] {
                row.add_suffix(b);
            }
            for (b, up) in [(&up, Some(true)), (&down, Some(false)), (&remove, None)] {
                let (this, key, id) = (self.clone(), s.key.clone(), id.clone());
                b.connect_clicked(move |_| {
                    let Some(at) = this.at(&key) else { return };
                    let list = with_apps(&this.list.borrow(), at, |apps| {
                        let Some(i) = apps.iter().position(|a| *a == id) else {
                            return;
                        };
                        match up {
                            Some(up) => *apps = moved(apps, i, up),
                            None => {
                                apps.remove(i);
                            }
                        }
                    });
                    this.write(list);
                });
            }
            s.expander.add_row(&row);
            inside.push(row.upcast());
        }
        let add = adw::ActionRow::new();
        add.set_title(&tr!("categories-app-add"));
        add.add_prefix(&gtk::Image::from_icon_name("list-add-symbolic"));
        add.set_activatable(true);
        {
            let (this, key) = (self.clone(), s.key.clone());
            add.connect_activated(move |_| this.clone().add_app(&key));
        }
        s.expander.add_row(&add);
        inside.push(add.upcast());
        s.inside.replace(inside);
    }

    fn add_app(self: Rc<Self>, key: &str) {
        let Some(at) = self.at(key) else { return };
        let apps = installed();
        let have = self.list.borrow()[at].apps.clone();
        let offered: Vec<usize> = (0..apps.len())
            .filter(|&i| !have.iter().any(|a| a.eq_ignore_ascii_case(&apps[i].id)))
            .collect();
        let choice = installed::choice(
            tr!("categories-app-choose"),
            offered.iter().map(|&i| &apps[i].info),
        );
        let key = key.to_owned();
        glib::spawn_future_local(async move {
            let Some(&app) = self.ui.choose(choice).await.and_then(|i| offered.get(i)) else {
                return;
            };
            let Some(at) = self.at(&key) else { return };
            let id = apps[app].id.clone();
            let list = with_apps(&self.list.borrow(), at, |a| a.push(id));
            self.write(list);
        });
    }

    /// The apps shown in no category yet put in the categories they name themselves.
    fn fill(self: &Rc<Self>) {
        let apps = installed();
        let hidden = self.hidden.borrow().clone();
        let shown: Vec<&Installed> = apps
            .iter()
            .filter(|a| !hidden.iter().any(|h| h.eq_ignore_ascii_case(&a.id)))
            .collect();
        let names: Vec<String> = shown
            .iter()
            .map(|a| a.info.display_name().to_string())
            .collect();
        let listed: Vec<Listed> = shown
            .iter()
            .zip(&names)
            .map(|(a, name)| Listed {
                id: &a.id,
                name,
                categories: &a.categories,
            })
            .collect();
        let before = self.list.borrow().clone();
        let (list, placed) = categories::fill(&before, &listed, categories::main_name);
        if placed == 0 {
            self.ui.toast(&tr!("categories-filled-none"));
            return;
        }
        self.write(list);
        let this = self.clone();
        self.ui
            .toast_undo(&tr!("categories-filled", count = placed), move || {
                this.write(before.clone())
            });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_categorys_key_tells_apart_two_of_one_name() {
        let c = |n: &str| Category {
            name: n.into(),
            apps: Vec::new(),
        };
        assert_eq!(
            keys(&[c("a"), c("b"), c("a")]),
            ["a\u{1f}0", "b\u{1f}0", "a\u{1f}1"]
        );
    }
}
