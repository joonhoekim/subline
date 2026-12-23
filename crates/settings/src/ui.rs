//! What the settings pages share: the window for dialogs, toasts, choices, the change kept or reverted, and lists of rows kept by key.

use std::{
    cell::{Cell, RefCell},
    collections::HashMap,
    rc::Rc,
};

use adw::prelude::*;
use gtk::glib;
use subline_i18n::tr;

/// How long a change waits to be kept before it goes back.
pub const KEEP_SECONDS: u32 = 15;

#[derive(Clone)]
pub struct Ui {
    pub window: adw::ApplicationWindow,
    pub toasts: adw::ToastOverlay,
    pub bus: Option<zbus::Connection>,
}

impl Ui {
    pub fn toast(&self, text: &str) -> adw::Toast {
        let toast = adw::Toast::new(text);
        toast.set_use_markup(false);
        self.toasts.add_toast(toast.clone());
        toast
    }

    /// Tells of a failure on stderr and in a toast: "{what}: {err}".
    pub fn report(&self, what: &str, err: impl std::fmt::Display) {
        eprintln!("subline-settings: {what}: {err}");
        self.toast(&format!("{what}: {err}"));
    }

    /// A toast with a button that takes back what it reports.
    pub fn toast_undo(&self, text: &str, undo: impl Fn() + 'static) {
        let toast = adw::Toast::new(text);
        toast.set_use_markup(false);
        toast.set_button_label(Some(&tr!("ui-undo")));
        toast.connect_button_clicked(move |_| undo());
        self.toasts.add_toast(toast);
    }

    /// A dialog drawn inside the window: a separate one would be a window of its own on the
    /// cell view.
    pub fn dialog(&self, heading: &str, body: &str) -> adw::AlertDialog {
        adw::AlertDialog::new(Some(heading), Some(body))
    }

    pub fn present(&self, dialog: &impl IsA<adw::Dialog>) {
        dialog.present(Some(&self.window));
    }

    /// Asks whether to keep what was just applied: `finish(true, _)` once kept, `finish(false,
    /// settled)` when put back, unanswered after `KEEP_SECONDS` or closed. Until `finish` is
    /// called, and after a put back until it calls `settled`, quitting runs `back` there and
    /// then (the main loop runs no more, so a way back not yet sent would be lost).
    pub fn keep_or_revert(
        &self,
        heading: &str,
        back: impl Fn() + 'static,
        finish: impl Fn(bool, Rc<dyn Fn()>) + 'static,
    ) {
        let body = |n: u32| tr!("displays-keep-body", n = n);
        let dialog = self.dialog(heading, &body(KEEP_SECONDS));
        dialog.add_responses(&[
            ("revert", &tr!("displays-revert")),
            ("keep", &tr!("displays-keep")),
        ]);
        dialog.set_response_appearance("keep", adw::ResponseAppearance::Suggested);
        dialog.set_default_response(Some("keep"));
        dialog.set_close_response("revert");
        let done = Rc::new(Cell::new(false));
        let quitting = self.window.application().map(|app| {
            let id = app.connect_shutdown(move |_| back());
            (app, id)
        });
        let quitting = RefCell::new(quitting);
        let settled: Rc<dyn Fn()> = Rc::new(move || {
            if let Some((app, id)) = quitting.take() {
                app.disconnect(id);
            }
        });
        let finish = {
            let done = done.clone();
            Rc::new(move |keep: bool| {
                if done.replace(true) {
                    return;
                }
                if keep {
                    settled();
                }
                finish(keep, settled.clone());
            })
        };
        {
            let finish = finish.clone();
            dialog.connect_response(None, move |_, response| finish(response == "keep"));
        }
        let left = Cell::new(KEEP_SECONDS);
        let weak = dialog.downgrade();
        glib::timeout_add_seconds_local(1, move || {
            if done.get() {
                return glib::ControlFlow::Break;
            }
            let n = left.get().saturating_sub(1);
            left.set(n);
            let Some(dialog) = weak.upgrade() else {
                finish(false);
                return glib::ControlFlow::Break;
            };
            if n == 0 {
                finish(false);
                dialog.force_close();
                return glib::ControlFlow::Break;
            }
            dialog.set_body(&body(n));
            glib::ControlFlow::Continue
        });
        self.present(&dialog);
    }

    /// Asks before something that cannot be taken back; true when `verb` was chosen.
    pub async fn confirm(&self, heading: &str, body: &str, verb: &str) -> bool {
        let dialog = self.dialog(heading, body);
        dialog.add_responses(&[("cancel", &tr!("ui-cancel")), ("yes", verb)]);
        dialog.set_response_appearance("yes", adw::ResponseAppearance::Destructive);
        dialog.set_close_response("cancel");
        dialog.choose_future(Some(&self.window)).await == "yes"
    }
}

/// A long list to choose one of, with a search field over it.
pub struct Choice {
    pub title: String,
    pub placeholder: String,
    pub rows: Vec<adw::ActionRow>,
    /// The rows a query shows, in no particular order.
    pub filter: crate::widgets::ListFilter,
    /// The row to scroll to, else the first.
    pub current: Option<usize>,
    /// Each row's part of the list, named over its first row; empty for a list in one part.
    pub sections: Vec<String>,
    /// The rows from here on show only when a query finds them.
    pub found_only_from: Option<usize>,
}

impl Ui {
    /// Shows the list; the index of the row tapped, or `None` when closed.
    pub async fn choose(&self, choice: Choice) -> Option<usize> {
        let dialog = adw::Dialog::new();
        dialog.set_title(&choice.title);
        dialog.set_content_width(520);
        dialog.set_content_height(640);
        let entry = gtk::SearchEntry::new();
        entry.set_placeholder_text(Some(&choice.placeholder));
        entry.set_hexpand(true);
        let list = gtk::ListBox::new();
        list.add_css_class("boxed-list");
        list.set_selection_mode(gtk::SelectionMode::None);
        list.set_valign(gtk::Align::Start);
        let browsed = choice.found_only_from.unwrap_or(choice.rows.len());
        for (i, row) in choice.rows.iter().enumerate() {
            row.set_activatable(true);
            row.set_visible(i < browsed);
            list.append(row);
        }
        if !choice.sections.is_empty() {
            let sections = choice.sections;
            list.set_header_func(move |row, before| {
                let of = |r: &gtk::ListBoxRow| {
                    usize::try_from(r.index())
                        .ok()
                        .and_then(|i| sections.get(i))
                        .cloned()
                        .unwrap_or_default()
                };
                let name = of(row);
                let header =
                    (!name.is_empty() && before.is_none_or(|b| of(b) != name)).then(|| {
                        let label = gtk::Label::builder()
                            .label(&name)
                            .xalign(0.0)
                            .margin_start(12)
                            .margin_top(14)
                            .margin_bottom(6)
                            .build();
                        label.add_css_class("heading");
                        label.add_css_class("dim-label");
                        label
                    });
                row.set_header(header.as_ref());
            });
        }
        let rows = std::rc::Rc::new(choice.rows);
        {
            let (rows, list) = (rows.clone(), list.clone());
            let filter = choice.filter;
            entry.connect_search_changed(move |entry| {
                let query = entry.text();
                if query.trim().is_empty() {
                    rows.iter()
                        .enumerate()
                        .for_each(|(i, r)| r.set_visible(i < browsed));
                } else {
                    rows.iter().for_each(|r| r.set_visible(false));
                    for i in filter(&query) {
                        if let Some(r) = rows.get(i) {
                            r.set_visible(true);
                        }
                    }
                }
                list.invalidate_headers();
            });
        }
        let (tx, rx) = async_channel::bounded::<Option<usize>>(1);
        {
            let (tx, dialog) = (tx.clone(), dialog.clone());
            list.connect_row_activated(move |_, row| {
                let _ = tx.try_send(usize::try_from(row.index()).ok());
                dialog.close();
            });
        }
        dialog.connect_closed(move |_| {
            let _ = tx.try_send(None);
        });
        let clamp = adw::Clamp::new();
        clamp.set_child(Some(&list));
        clamp.set_margin_top(12);
        clamp.set_margin_bottom(12);
        clamp.set_margin_start(12);
        clamp.set_margin_end(12);
        let scroll = gtk::ScrolledWindow::builder()
            .hscrollbar_policy(gtk::PolicyType::Never)
            .child(&clamp)
            .vexpand(true)
            .build();
        let view = adw::ToolbarView::new();
        view.add_top_bar(&adw::HeaderBar::new());
        let bar = gtk::Box::new(gtk::Orientation::Horizontal, 0);
        bar.set_margin_start(12);
        bar.set_margin_end(12);
        bar.set_margin_bottom(6);
        bar.append(&entry);
        view.add_top_bar(&bar);
        view.set_content(Some(&scroll));
        dialog.set_child(Some(&view));
        self.present(&dialog);
        // Focusing the row, not the search, keeps the on-screen keyboard down.
        if let Some(row) = rows.get(choice.current.unwrap_or(0)).cloned() {
            gtk::glib::idle_add_local_once(move || {
                row.grab_focus();
            });
        }
        rx.recv().await.ok().flatten()
    }
}

/// A row and the parts of it that refreshes change.
pub trait Row {
    fn row(&self) -> &adw::PreferencesRow;
}

impl Row for adw::ActionRow {
    fn row(&self) -> &adw::PreferencesRow {
        self.upcast_ref()
    }
}

/// A group's rows, one per key. Rows are kept across refreshes so a row under a finger stays put.
pub struct Rows<R: Row = adw::ActionRow> {
    pub group: adw::PreferencesGroup,
    empty: adw::ActionRow,
    rows: RefCell<Vec<(String, R)>>,
    ordered: bool,
}

impl<R: Row> Rows<R> {
    pub fn new(title: &str, empty: &str) -> Self {
        let group = adw::PreferencesGroup::new();
        group.set_title(title);
        let row = adw::ActionRow::new();
        row.set_title(empty);
        row.add_css_class("dim-label");
        group.add(&row);
        Self {
            group,
            empty: row,
            rows: RefCell::default(),
            ordered: false,
        }
    }

    /// Rows always in the order of the keys given, for a list the user orders.
    pub fn ordered(self) -> Self {
        Self {
            ordered: true,
            ..self
        }
    }

    /// Shows a row for each of `keys`: `make` builds the ones not shown yet, `update` fills in
    /// every one.
    pub fn show(&self, keys: &[String], make: impl Fn(&str) -> R, update: impl Fn(&str, &R)) {
        let mut rows = self.rows.borrow_mut();
        let current: Vec<String> = rows.iter().map(|(k, _)| k.clone()).collect();
        let order = if self.ordered {
            keys.to_vec()
        } else {
            order(&current, keys)
        };
        if order != current {
            let shown: Vec<(String, R)> = rows.drain(..).collect();
            for (_, row) in &shown {
                self.group.remove(row.row());
            }
            let mut old: HashMap<String, R> = shown.into_iter().collect();
            for key in order {
                let row = old.remove(&key).unwrap_or_else(|| make(&key));
                self.group.add(row.row());
                rows.push((key, row));
            }
        }
        for (key, row) in rows.iter() {
            update(key, row);
        }
        self.empty.set_visible(rows.is_empty());
    }
}

/// The order to show `wanted` in: as it comes, unless the same keys are already shown, which
/// then keep their places (a list sorted by signal would otherwise reshuffle under a finger).
pub fn order(current: &[String], wanted: &[String]) -> Vec<String> {
    let mut a: Vec<&String> = current.iter().collect();
    let mut b: Vec<&String> = wanted.iter().collect();
    a.sort();
    b.sort();
    if a == b {
        current.to_vec()
    } else {
        wanted.to_vec()
    }
}

#[cfg(test)]
mod tests {
    use super::order;

    fn keys(s: &[&str]) -> Vec<String> {
        s.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn same_keys_keep_their_places() {
        assert_eq!(
            order(&keys(&["a", "b", "c"]), &keys(&["c", "a", "b"])),
            keys(&["a", "b", "c"])
        );
    }

    #[test]
    fn new_or_gone_keys_take_the_wanted_order() {
        assert_eq!(
            order(&keys(&["a", "b"]), &keys(&["c", "b", "a"])),
            keys(&["c", "b", "a"])
        );
        assert_eq!(
            order(&keys(&["a", "b", "c"]), &keys(&["c", "a"])),
            keys(&["c", "a"])
        );
    }
}
