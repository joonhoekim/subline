//! 마우스와 터치패드: the knobs of each class, and every mouse by its name with what it has of its
//! own over them (`[[mouse.devices]]`): speed, scrolling, cursor and what its buttons do.

use std::{cell::RefCell, rc::Rc};

use adw::prelude::*;
use gtk::glib;
use subline_config::{
    Kind, Knob, Settings, Value,
    mice::{self, Mouse, MouseButton, Press},
};
use subline_cursor::Listed;
use subline_i18n::tr;
use subline_ipc::{InputDevice, Request, Response};

use crate::{
    cursors,
    edges::{self, pick_action},
    file::Shared,
    ipc::ask_async,
    knobs::{choice_label, touch_spin},
    pages::PageCtx,
    ui::{Choice, Row, Rows, Ui},
    widgets::{self, icon_button},
};

/// What the rows of every mouse need.
#[derive(Clone)]
struct Shelf {
    ui: Ui,
    file: Shared,
    /// Read anew whenever the page comes up.
    themes: Rc<RefCell<Rc<Vec<Listed>>>>,
    /// The mice connected.
    connected: Rc<RefCell<Vec<InputDevice>>>,
}

/// `mice` with the entry of the one called `name` changed, made if there is none.
fn with(mice: &[Mouse], name: &str, change: impl FnOnce(&mut Mouse)) -> Vec<Mouse> {
    let mut mice = mice.to_vec();
    let at = mice
        .iter()
        .position(|m| mice::same_name(&m.name, name))
        .unwrap_or_else(|| {
            mice.push(Mouse::new(name));
            mice.len() - 1
        });
    change(&mut mice[at]);
    mice
}

/// Every mouse to show: those connected, then those the file knows that are not.
fn names(connected: &[InputDevice], mice: &[Mouse]) -> Vec<String> {
    let mut names: Vec<String> = Vec::new();
    let known = connected
        .iter()
        .filter(|d| d.pointer && !d.touchpad)
        .map(|d| &d.name)
        .chain(mice.iter().map(|m| &m.name));
    for name in known {
        if !names.iter().any(|n| mice::same_name(n, name)) {
            names.push(name.clone());
        }
    }
    names
}

/// A mouse's row by its name, whether it is connected and the themes it offers.
fn row_key(name: &str, connected: bool, themes: &Rc<Vec<Listed>>) -> String {
    let offered: Vec<&str> = themes.iter().map(|t| t.name.as_str()).collect();
    format!("{name}\u{1f}{connected}\u{1f}{}", offered.join("/"))
}

fn name_in(key: &str) -> &str {
    key.split('\u{1f}').next().unwrap_or(key)
}

/// The buttons to offer: those the mouse says it has and those given something already; the
/// usual thumb buttons for one that is not connected.
fn buttons_of(device: Option<&InputDevice>, mouse: Option<&Mouse>) -> Vec<MouseButton> {
    MouseButton::ALL
        .into_iter()
        .filter(|b| {
            let has = match device {
                Some(device) => device.buttons.iter().any(|n| n == b.name()),
                None => matches!(
                    b,
                    MouseButton::Middle | MouseButton::Side | MouseButton::Extra
                ),
            };
            has || mouse.is_some_and(|m| m.buttons.contains_key(b))
        })
        .collect()
}

fn button_title(button: MouseButton) -> String {
    match button {
        MouseButton::Right => tr!("mouse-button-right"),
        MouseButton::Middle => tr!("mouse-button-middle"),
        MouseButton::Side => tr!("mouse-button-side"),
        MouseButton::Extra => tr!("mouse-button-extra"),
        MouseButton::Forward => tr!("mouse-button-forward"),
        MouseButton::Back => tr!("mouse-button-back"),
        MouseButton::Task => tr!("mouse-button-task"),
    }
}

fn press_title(press: Option<&Press>) -> String {
    match press {
        None => tr!("mouse-press-own"),
        Some(Press::Click(button)) => tr!(
            "mouse-press-click",
            button = button.map_or_else(|| tr!("mouse-button-left"), button_title)
        ),
        Some(Press::Bound(bound)) => edges::label(&bound.to_string(), &[]),
    }
}

/// How many things a mouse has of its own, for the closed row.
fn own_count(mouse: Option<&Mouse>) -> usize {
    mouse.map_or(0, |m| {
        m.values.len() + usize::from(m.cursor.is_some()) + m.buttons.len()
    })
}

/// Puts what the settings say into a row.
type Show = Box<dyn Fn(&Settings)>;

/// A mouse's row and what fills it in from the settings.
struct Own {
    row: adw::ExpanderRow,
    show: Vec<Show>,
}

impl Row for Rc<Own> {
    fn row(&self) -> &adw::PreferencesRow {
        self.row.upcast_ref()
    }
}

impl Shelf {
    fn edit(&self, name: &str, change: impl FnOnce(&mut Mouse)) {
        let mice = with(&self.file.settings().mice, name, change);
        self.file.change(move |text| mice::edit(text, &mice));
    }

    fn mouse_row(&self, name: &str) -> Rc<Own> {
        let row = adw::ExpanderRow::new();
        row.set_use_markup(false);
        row.set_title(name);
        let mut show: Vec<Show> = Vec::new();
        for key in mice::OWN {
            let knob = Knob::get(key).expect("OWN names knobs");
            let (line, fill) = self.knob_row(name, knob);
            row.add_row(&line);
            show.push(fill);
        }
        let (line, fill) = self.cursor_row(name);
        row.add_row(&line);
        show.push(fill);
        let device = self
            .connected
            .borrow()
            .iter()
            .find(|d| d.name == name)
            .cloned();
        let settings = self.file.settings();
        for button in buttons_of(device.as_ref(), settings.mouse(name)) {
            let (line, fill) = self.button_row(name, button);
            row.add_row(&line);
            show.push(fill);
        }
        {
            let (row, name, here) = (row.clone(), name.to_owned(), device.is_some());
            show.push(Box::new(move |settings| {
                let own = match own_count(settings.mouse(&name)) {
                    0 => tr!("mouse-as-all"),
                    n => tr!("mouse-own-count", count = n),
                };
                row.set_subtitle(&if here {
                    own
                } else {
                    tr!("mouse-not-connected", own = own)
                });
            }));
        }
        Rc::new(Own { row, show })
    }

    /// The button at a row's end that gives a value back to the class's, shown while the mouse
    /// has its own.
    fn give_back(&self, name: &str, change: impl Fn(&mut Mouse) + Clone + 'static) -> gtk::Button {
        let button = icon_button("edit-undo-symbolic", &tr!("mouse-give-back"));
        button.set_valign(gtk::Align::Center);
        let (shelf, name) = (self.clone(), name.to_owned());
        button.connect_clicked(move |_| shelf.edit(&name, change.clone()));
        button
    }

    /// A knob's row: the value the mouse has now, its own once changed here.
    fn knob_row(&self, name: &str, knob: &'static Knob) -> (adw::PreferencesRow, Show) {
        let key = knob.key;
        let back = self.give_back(name, move |m| {
            m.values.remove(key);
        });
        let set = {
            let (shelf, name) = (self.clone(), name.to_owned());
            move |value: Value| {
                if shelf.file.updating() {
                    return;
                }
                shelf.edit(&name, |m| {
                    m.values.insert(key, value);
                });
            }
        };
        let name = name.to_owned();
        let own = {
            let (back, name) = (back.clone(), name.clone());
            move |settings: &Settings| {
                let own = settings
                    .mouse(&name)
                    .is_some_and(|m| m.values.contains_key(key));
                back.set_visible(own);
            }
        };
        match knob.kind {
            Kind::Number { min, max } => {
                let spin = gtk::SpinButton::with_range(min, max, 0.05);
                spin.set_digits(2);
                spin.set_valign(gtk::Align::Center);
                widgets::no_scroll(spin.clone());
                touch_spin(&spin);
                let row = adw::ActionRow::new();
                row.set_title(&knob.title());
                row.add_suffix(&back);
                row.add_suffix(&spin);
                spin.connect_value_changed(move |spin| set(Value::Number(spin.value())));
                let show = Box::new(move |settings: &Settings| {
                    own(settings);
                    spin.set_value(settings.mouse_knobs(&name).number(key));
                });
                (row.upcast(), show)
            }
            Kind::Bool => {
                let row = adw::SwitchRow::new();
                row.set_title(&knob.title());
                row.add_suffix(&back);
                row.connect_active_notify(move |row| set(Value::Bool(row.is_active())));
                let shown = row.clone();
                let show = Box::new(move |settings: &Settings| {
                    own(settings);
                    shown.set_active(settings.mouse_knobs(&name).flag(key));
                });
                (row.upcast(), show)
            }
            Kind::Choice(words) => {
                let labels: Vec<String> = words.iter().map(|w| choice_label(key, w)).collect();
                let row = widgets::combo_row(&knob.title(), &labels, None);
                row.add_suffix(&back);
                row.connect_selected_notify(move |row| {
                    if let Some(word) = words.get(row.selected() as usize) {
                        set(Value::Choice(word));
                    }
                });
                let shown = row.clone();
                let show = Box::new(move |settings: &Settings| {
                    own(settings);
                    let now = settings.mouse_knobs(&name).choice(key);
                    if let Some(at) = words.iter().position(|w| *w == now) {
                        shown.set_selected(at as u32);
                    }
                });
                (row.upcast(), show)
            }
            Kind::Color | Kind::Text => unreachable!("KNOBS has no {key}"),
        }
    }

    fn cursor_row(&self, name: &str) -> (adw::PreferencesRow, Show) {
        // The first is every mouse's; a name the file has that is not listed gets none selected.
        let themes = self.themes.borrow().clone();
        let labels: Vec<String> = std::iter::once(tr!("mouse-cursor-as-all"))
            .chain(themes.iter().map(crate::cursors::title))
            .collect();
        let row = widgets::combo_row(&tr!("mouse-cursor"), &labels, None);
        row.set_use_markup(false);
        let (shelf, own_name, offered) = (self.clone(), name.to_owned(), themes.clone());
        row.connect_selected_notify(move |row| {
            let at = row.selected() as usize;
            if shelf.file.updating() || at > offered.len() {
                return;
            }
            let theme = at
                .checked_sub(1)
                .and_then(|i| offered.get(i))
                .map(|t| t.name.clone());
            shelf.edit(&own_name, |m| m.cursor = theme);
        });
        let (shown, name) = (row.clone(), name.to_owned());
        let show = Box::new(move |settings: &Settings| {
            let own = settings.mouse(&name).and_then(|m| m.cursor.as_deref());
            shown.set_selected(match own {
                None => 0,
                Some(theme) => themes
                    .iter()
                    .position(|t| t.name == theme)
                    .map_or(gtk::INVALID_LIST_POSITION, |i| i as u32 + 1),
            });
            shown.set_subtitle(&match own {
                Some(_) => String::new(),
                None => cursors::title_of(settings.text("appearance.cursor_theme"), &themes),
            });
        });
        (row.upcast(), show)
    }

    fn button_row(&self, name: &str, button: MouseButton) -> (adw::PreferencesRow, Show) {
        let row = adw::ActionRow::new();
        row.set_title(&button_title(button));
        let back = self.give_back(name, move |m| {
            m.buttons.remove(&button);
        });
        let shown = gtk::Label::new(None);
        shown.add_css_class("dim-label");
        shown.set_ellipsize(gtk::pango::EllipsizeMode::End);
        shown.set_max_width_chars(28);
        row.add_suffix(&back);
        row.add_suffix(&shown);
        widgets::navigable(&row);
        {
            let (shelf, name) = (self.clone(), name.to_owned());
            row.connect_activated(move |_| {
                glib::spawn_future_local(shelf.clone().pick(name.clone(), button));
            });
        }
        let name = name.to_owned();
        let show = Box::new(move |settings: &Settings| {
            let press = settings.mouse(&name).and_then(|m| m.buttons.get(&button));
            back.set_visible(press.is_some());
            shown.set_text(&press_title(press));
        });
        (row.upcast(), show)
    }

    /// Asks what `button` is to do: its own click, another's, or an action from its list.
    async fn pick(self, name: String, button: MouseButton) {
        let now = self
            .file
            .settings()
            .mouse(&name)
            .and_then(|m| m.buttons.get(&button).cloned());
        let clicks = [None, Some(MouseButton::Right), Some(MouseButton::Middle)]
            .into_iter()
            .filter(|b| *b != Some(button))
            .map(Press::Click);
        let presses: Vec<Option<Press>> = std::iter::once(None).chain(clicks.map(Some)).collect();
        let mut titles: Vec<String> = presses.iter().map(|p| press_title(p.as_ref())).collect();
        titles.push(tr!("mouse-press-action"));
        let rows: Vec<adw::ActionRow> = titles
            .iter()
            .map(|title| {
                let row = adw::ActionRow::new();
                row.set_title(title);
                row
            })
            .collect();
        if let Some(last) = rows.last() {
            last.add_suffix(&gtk::Image::from_icon_name("go-next-symbolic"));
        }
        let choice = Choice {
            title: button_title(button),
            placeholder: tr!("edge-find"),
            rows,
            filter: widgets::fuzzy_filter(titles),
            current: presses.iter().position(|p| *p == now),
            sections: Vec::new(),
            found_only_from: None,
        };
        let Some(picked) = self.ui.choose(choice).await else {
            return;
        };
        let press = match presses.get(picked) {
            Some(press) => press.clone(),
            None => {
                let bound = match &now {
                    Some(Press::Bound(bound)) => bound.to_string(),
                    Some(Press::Click(_)) | None => String::new(),
                };
                let action = pick_action(&self.ui, button_title(button), &bound).await;
                let Some(press) = action.as_deref().and_then(Press::parse) else {
                    return;
                };
                Some(press)
            }
        };
        self.edit(&name, |m| {
            match press {
                Some(press) => m.buttons.insert(button, press),
                None => m.buttons.remove(&button),
            };
        });
    }
}

pub fn page(ctx: &mut PageCtx) -> adw::PreferencesPage {
    let page = adw::PreferencesPage::new();
    ctx.add_groups(&page);
    let rows: Rows<Rc<Own>> = Rows::new(&tr!("mouse-each"), &tr!("mouse-none")).ordered();
    rows.group.set_description(Some(&tr!("mouse-each-about")));
    page.add(&rows.group);
    let shelf = Shelf {
        ui: ctx.ui.clone(),
        file: ctx.file.clone(),
        themes: Rc::new(RefCell::new(Rc::new(subline_cursor::listed()))),
        connected: Rc::default(),
    };
    let rows = Rc::new(rows);
    let show = {
        let shelf = shelf.clone();
        move |settings: &Settings| {
            let connected = shelf.connected.borrow();
            // A row is made again when its mouse comes or goes: its buttons are the mouse's.
            let themes = shelf.themes.borrow().clone();
            let keys: Vec<String> = names(&connected, &settings.mice)
                .iter()
                .map(|name| row_key(name, connected.iter().any(|d| d.name == *name), &themes))
                .collect();
            drop(connected);
            rows.show(
                &keys,
                |key| shelf.mouse_row(name_in(key)),
                |_, own| own.show.iter().for_each(|show| show(settings)),
            );
        }
    };
    let show = Rc::new(show);
    {
        let show = show.clone();
        ctx.file.listen(move |settings| show(settings));
    }
    // Asked whenever the page comes up: a mouse may have been plugged in since, or a theme added.
    page.connect_map(move |_| {
        shelf.themes.replace(Rc::new(subline_cursor::listed()));
        let (shelf, show) = (shelf.clone(), show.clone());
        glib::spawn_future_local(async move {
            if let Ok(Response::Inputs(inputs)) = ask_async(Request::Inputs).await {
                shelf.connected.replace(inputs);
                let settings = shelf.file.settings();
                shelf.file.quietly(|| show(&settings));
            }
        });
    });
    page
}

#[cfg(test)]
mod tests {
    use super::*;

    fn device(name: &str, touchpad: bool, buttons: &[&str]) -> InputDevice {
        InputDevice {
            name: name.into(),
            touch: false,
            keyboard: false,
            pointer: true,
            display: None,
            contacts: None,
            touchpad,
            buttons: buttons.iter().map(|b| (*b).to_owned()).collect(),
        }
    }

    #[test]
    fn mice_are_listed_once_and_without_touchpads() {
        let connected = [
            device("G Pro", false, &[]),
            device("Touchpad", true, &[]),
            device("G Pro", false, &[]),
        ];
        let mice = [Mouse::new("Old One"), Mouse::new("g pro")];
        assert_eq!(names(&connected, &mice), ["G Pro", "Old One"]);
    }

    #[test]
    fn a_change_makes_the_entry_it_needs() {
        let faster = |m: &mut Mouse| {
            m.values.insert("mouse.speed", Value::Number(0.5));
        };
        let one = with(&[], "G Pro", faster);
        assert_eq!(own_count(one.first()), 1);
        let same = with(&one, "g pro", |m| m.cursor = Some("cat".into()));
        assert_eq!((same.len(), own_count(same.first())), (1, 2));
    }

    #[test]
    fn a_mouses_own_buttons_are_offered() {
        let has = device("a", false, &["right", "side"]);
        assert_eq!(
            buttons_of(Some(&has), None),
            [MouseButton::Right, MouseButton::Side]
        );
        let mut mouse = Mouse::new("a");
        mouse
            .buttons
            .insert(MouseButton::Task, Press::parse("none").unwrap());
        assert!(buttons_of(None, Some(&mouse)).contains(&MouseButton::Task));
    }
}
