//! Looks of one's own on the appearance page, under the look's choice: a way to make one of the
//! look picked now, and, where the one picked is one's own, what is most changed in it, why it
//! does not read when it does not, its file and a way to delete it. Every change is an edit of
//! the look file's text, as the settings' own are.

use std::{cell::RefCell, rc::Rc};

use adw::prelude::*;
use gtk::{gio, glib};
use subline_config::{
    Settings, Value,
    look_file::{self, FOLDER, Put},
};
use subline_i18n::tr;
use subline_look::{
    COLORS, Look,
    file::{CHOICES, Choice, hex, parse, to_text},
};

use crate::{
    file::{File, Shared},
    knobs::{choice_label, look_title},
    ui::Ui,
    widgets::{self, icon_button},
};

/// The colours that make most of a look, in the open; the others are folded.
const MAIN: [&str; 6] = ["text", "accent", "lit", "panel", "card", "ground"];

/// Look `name` as it is edited now, else as its file reads.
pub fn read(file: &File, name: &str) -> Result<Look, String> {
    match own(file, name) {
        Some(own) => {
            FOLDER.read(&own.path)?;
            parse(&own.text())
        }
        None => look_file::named(name),
    }
}

/// One's own look `name`'s file, when it is the one open here.
fn own(file: &File, name: &str) -> Option<Shared> {
    let own = file.beside.borrow().clone()?;
    (Some(&own.path) == FOLDER.path(name).as_ref()).then_some(own)
}

/// Sets number `tune` in one's own look `name`, and takes it out of the settings; false when
/// that is not open here or cannot be written, and the settings are to keep it.
pub fn set_number(file: &Shared, name: &str, tune: &'static str, value: f64) -> bool {
    own(file, name).is_some_and(|own| set_number_in(file, &own, name, tune, value))
}

fn set_number_in(file: &Shared, own: &Shared, name: &str, tune: &'static str, value: f64) -> bool {
    if !own.can_write() {
        return false;
    }
    put(own, format!("glass.{tune}"), Put::Number(value));
    if file.settings().look_number(name, tune).is_none() {
        return true;
    }
    // What the settings have goes only once the look's file has the new one.
    if !own.flush() {
        own.reload();
        return false;
    }
    let name = name.to_owned();
    file.change(move |text| subline_config::edit_look_tune(text, &name, tune, None));
    true
}

fn put(own: &Shared, key: String, put: Put) {
    own.change(move |text| look_file::edit(text, &key, &put));
}

fn color_title(name: &str) -> String {
    match name {
        "text" => tr!("look-color-text"),
        "dim" => tr!("look-color-dim"),
        "muted" => tr!("look-color-muted"),
        "faint" => tr!("look-color-faint"),
        "dim_cool" => tr!("look-color-dim-cool"),
        "faint_cool" => tr!("look-color-faint-cool"),
        "accent" => tr!("look-color-accent"),
        "amber" => tr!("look-color-amber"),
        "red" => tr!("look-color-red"),
        "panel" => tr!("look-color-panel"),
        "osd" => tr!("look-color-osd"),
        "card" => tr!("look-color-card"),
        "raised" => tr!("look-color-raised"),
        "field" => tr!("look-color-field"),
        "track" => tr!("look-color-track"),
        "hole" => tr!("look-color-hole"),
        "edge" => tr!("look-color-edge"),
        "lit" => tr!("look-color-lit"),
        "unlit" => tr!("look-color-unlit"),
        "ground" => tr!("look-color-ground"),
        "icon" => tr!("look-color-icon"),
        "scrim" => tr!("look-color-scrim"),
        other => other.to_owned(),
    }
}

fn choice_title(key: &str) -> String {
    match key {
        "parts.numbers" => tr!("look-numbers"),
        "parts.meter" => tr!("look-meter"),
        "parts.toggle" => tr!("look-toggle"),
        "parts.card" => tr!("look-card"),
        "parts.edge" => tr!("look-edge"),
        "parts.corners" => tr!("look-corners"),
        "parts.font" => tr!("look-font"),
        "follow.system" => tr!("look-system"),
        "follow.apps" => tr!("look-apps"),
        "glass.material" => tr!("look-glass"),
        other => other.to_owned(),
    }
}

fn word_title(key: &str, word: &str) -> String {
    match (key, word) {
        ("parts.numbers", "shell") => tr!("look-numbers-shell"),
        ("parts.numbers", "dots") => tr!("look-numbers-dots"),
        ("parts.numbers", "segment") => tr!("look-numbers-segment"),
        ("parts.meter", "bar") => tr!("look-meter-bar"),
        ("parts.meter", "dots") => tr!("look-meter-dots"),
        ("parts.toggle", "fill") => tr!("look-toggle-fill"),
        ("parts.toggle", "dot") => tr!("look-toggle-dot"),
        ("parts.card", "fill") => tr!("look-card-fill"),
        ("parts.card", "outline") => tr!("look-card-outline"),
        ("parts.edge", "1") => "1 px".to_owned(),
        ("parts.edge", "2") => "2 px".to_owned(),
        ("parts.corners", "round") => tr!("look-corners-round"),
        ("parts.corners", "square") => tr!("look-corners-square"),
        ("parts.font", "shell") => tr!("look-font-shell"),
        ("parts.font", "mono") => tr!("look-font-mono"),
        ("follow.system", word) => choice_label("panel.system_style", word),
        ("follow.apps", "dark") => tr!("look-apps-dark"),
        ("follow.apps", "light") => tr!("look-apps-light"),
        ("glass.material", "none") => tr!("look-glass-none"),
        ("glass.material", "frosted") => tr!("look-glass-frosted"),
        ("glass.material", "liquid") => tr!("look-glass-liquid"),
        (_, other) => other.to_owned(),
    }
}

/// What a new look's file says beside each of its keys.
fn about(key: &str) -> String {
    match key.split_once('.') {
        Some(("colors", name)) => color_title(name),
        Some(("glass", "fallback")) => tr!("look-glass-fallback"),
        Some(("glass", name)) if name != "material" => crate::tunes::title(name),
        Some(_) => choice_title(key),
        None => tr!("look-surfaces"),
    }
}

/// Look `name` as a file of its own called `title`, with the numbers the settings turn in it
/// written in: a built-in one written out, one's own as it is.
fn copy(file: &File, name: &str, title: &str) -> Result<String, String> {
    let settings = file.settings();
    let look = read(file, name)?;
    let numbers = settings.look_numbers(name);
    let tuned = look.tuned(numbers.iter().map(|(n, v)| (n.as_str(), *v)));
    if subline_look::built_in(name).is_some() {
        return Ok(to_text(&tuned, title, &about));
    }
    let text = match own(file, name) {
        Some(own) => own.text(),
        None => FOLDER.read(&FOLDER.path(name).ok_or("not a look's name")?)?,
    };
    let text = look_file::edit(&text, "name", &Put::Text(title.to_owned()))?;
    tuned
        .tunes()
        .iter()
        .filter(|t| numbers.iter().any(|(n, _)| n == t.name))
        .try_fold(text, |text, t| {
            let key = format!("glass.{}", t.name);
            look_file::edit(&text, &key, &Put::Number(t.value.into()))
        })
}

/// `text`, the settings', with look `name` picked, or the one picked by default.
fn choose(text: &str, name: Option<&str>) -> Result<String, String> {
    let name = name.map(|n| Value::Text(subline_config::intern(n)));
    subline_config::edit(text, "appearance.look", name)
}

/// Changes the settings and writes them now; false, and the settings as they are on disk, when
/// `name` is not picked by then or they could not be written.
fn change_now(
    file: &Shared,
    edit: impl Fn(&str) -> Result<String, String> + 'static,
    picked: impl Fn(&str) -> bool,
) -> bool {
    file.change(edit);
    let done = file.flush() && picked(file.settings().text("appearance.look"));
    if !done {
        file.reload();
    }
    done
}

/// Picks the look just written to `path` as `name`, with what look `from` has in the settings;
/// when the settings cannot be changed the file goes again.
fn pick_made(file: &Shared, path: &std::path::Path, from: &str, name: &str) {
    let numbers: Vec<&str> = subline_look::built_in("glass")
        .map(|l| l.tunes().iter().map(|t| t.name).collect())
        .unwrap_or_default();
    let (from, to) = (from.to_owned(), name.to_owned());
    let edit = move |text: &str| {
        choose(
            &look_file::copy_values(text, &from, &to, &numbers)?,
            Some(&to),
        )
    };
    if !change_now(file, edit, |now| now == name) {
        let _ = std::fs::remove_file(path);
    }
}

/// A look of one's own made of the one picked now and picked in its place, with what that one
/// has in the settings.
fn make(ui: &Ui, file: &Shared) {
    let from = file.settings().text("appearance.look").to_owned();
    let name = look_file::fresh_name();
    let made = copy(file, &from, &tr!("look-new-name", name = look_title(&from)))
        .and_then(|text| look_file::save(&name, &text).map_err(|e| e.to_string()));
    if let Err(err) = made {
        return ui.report(&tr!("look-make-failed"), err);
    }
    if let Some(path) = FOLDER.path(&name) {
        pick_made(file, &path, &from, &name);
    }
}

async fn delete(ui: Ui, file: Shared) {
    let name = file.settings().text("appearance.look").to_owned();
    let Some(path) = FOLDER.path(&name) else {
        return;
    };
    let body = tr!("look-delete-body", path = path.display().to_string());
    let heading = tr!("look-delete-heading", name = look_title(&name));
    if !ui.confirm(&heading, &body, &tr!("look-delete-yes")).await {
        return;
    }
    let back = read(&file, &name).ok().map(|look| look.base);
    let forgotten = name.clone();
    let edit = move |text: &str| choose(&look_file::forget_values(text, &forgotten)?, back);
    // The settings first: the shell never looks for a file that is gone.
    if !change_now(&file, edit, |now| now != name) {
        return;
    }
    if let Err(err) = std::fs::remove_file(&path)
        && err.kind() != std::io::ErrorKind::NotFound
    {
        ui.report(&tr!("look-delete-failed"), err);
    }
    file.show_again();
}

/// A row and how it shows the look as it is.
struct Field {
    show: Box<dyn Fn(&Look)>,
}

struct Editor {
    ui: Ui,
    file: std::rc::Weak<File>,
    make: adw::ActionRow,
    group: adw::PreferencesGroup,
    broken: adw::ActionRow,
    name: adw::EntryRow,
    path: adw::ActionRow,
    remove: adw::ActionRow,
    /// The rows that change it, there while it reads.
    rows: RefCell<Vec<gtk::Widget>>,
    fields: RefCell<Vec<Field>>,
    system: RefCell<Option<adw::ComboRow>>,
}

impl Editor {
    fn own(&self) -> Option<Shared> {
        self.file.upgrade()?.beside.borrow().clone()
    }

    fn put(&self, key: &str, value: Put) {
        if let Some(own) = self.own().filter(|o| !o.updating()) {
            put(&own, key.to_owned(), value);
        }
    }

    /// Look `name` is picked: its file opened if it is one's own, what was open closed.
    fn open(self: &Rc<Self>, file: &Shared, settings: &Settings) {
        let name = settings.text("appearance.look");
        let built_in = subline_look::built_in(name).is_some();
        let path = FOLDER.path(name);
        self.group.set_visible(!built_in);
        self.path.set_visible(path.is_some());
        self.remove.set_visible(path.is_some());
        let open = file.beside.borrow().as_ref().map(|o| o.path.clone());
        if path.is_some() && open == path {
            return;
        }
        if let Some(old) = file.beside.take() {
            old.close();
        }
        let Some(path) = path else {
            self.make.set_sensitive(built_in);
            if !built_in {
                self.show(Err(tr!("look-not-a-name", name = name)));
            }
            return;
        };
        let shown = path.to_string_lossy().into_owned();
        let own = File::open_there(path);
        let writable = own.can_write();
        for row in self.rows.borrow().iter() {
            row.set_sensitive(writable);
        }
        self.path
            .set_subtitle(&glib::markup_escape_text(&match writable {
                true => shown,
                false => tr!("look-file-read-only", path = shown),
            }));
        file.beside.replace(Some(own.clone()));
        {
            let ui = self.ui.clone();
            own.on_error(move |text| {
                ui.toast(text);
            });
        }
        {
            let weak = self.file.clone();
            own.on_disk(move || {
                if let Some(file) = weak.upgrade() {
                    file.show_again();
                }
            });
        }
        let (weak, name) = (Rc::downgrade(self), name.to_owned());
        own.listen(move |_| {
            if let Some(this) = weak.upgrade()
                && let Some(file) = this.file.upgrade()
            {
                this.show(read(&file, &name));
                let called = own_name(&file, &name);
                if !widgets::is_editing(&this.name) && this.name.text() != called {
                    this.name.set_text(&called);
                }
            }
        });
    }

    fn show(&self, look: Result<Look, String>) {
        let reads = look.is_ok();
        self.make.set_sensitive(reads);
        for row in self.rows.borrow().iter() {
            row.set_visible(reads);
        }
        self.broken.set_visible(!reads);
        match look {
            Ok(look) => {
                for field in self.fields.borrow().iter() {
                    (field.show)(&look);
                }
            }
            Err(why) => self.broken.set_subtitle(&glib::markup_escape_text(&why)),
        }
    }

    fn color(self: &Rc<Self>, name: &'static str) -> adw::ActionRow {
        let row = adw::ActionRow::new();
        row.set_title(&color_title(name));
        let button = gtk::ColorDialogButton::new(Some(
            gtk::ColorDialog::builder()
                .with_alpha(true)
                .title(color_title(name))
                .build(),
        ));
        button.set_valign(gtk::Align::Center);
        row.add_suffix(&button);
        row.set_activatable_widget(Some(&button));
        let shown = button.clone();
        self.fields.borrow_mut().push(Field {
            show: Box::new(move |look| {
                let mut palette = look.palette;
                if let Some(&mut color) = palette.slot(name)
                    && widgets::bytes(&shown.rgba()) != color
                {
                    shown.set_rgba(&widgets::rgba(color));
                }
            }),
        });
        let weak = Rc::downgrade(self);
        button.connect_rgba_notify(move |button| {
            if let Some(this) = weak.upgrade() {
                let color = hex(widgets::bytes(&button.rgba()));
                this.put(&format!("colors.{name}"), Put::Text(color));
            }
        });
        row
    }

    fn choice(self: &Rc<Self>, choice: &'static Choice) -> adw::ComboRow {
        let words = choice.words;
        let labels: Vec<String> = words.iter().map(|w| word_title(choice.key, w)).collect();
        let row = widgets::combo_row(&choice_title(choice.key), &labels, None);
        let shown = row.clone();
        self.fields.borrow_mut().push(Field {
            show: Box::new(move |look| {
                if let Some(i) = words.iter().position(|w| *w == choice.now(look))
                    && shown.selected() != i as u32
                {
                    shown.set_selected(i as u32);
                }
            }),
        });
        let weak = Rc::downgrade(self);
        row.connect_selected_notify(move |row| {
            let (Some(this), Some(word)) = (weak.upgrade(), words.get(row.selected() as usize))
            else {
                return;
            };
            let value = match word.parse().ok().filter(|_| choice.bare) {
                Some(number) => Put::Number(number),
                None => Put::Text((*word).to_owned()),
            };
            this.put(choice.key, value);
        });
        row
    }

    fn fill(self: &Rc<Self>) {
        let add = |row: gtk::Widget| {
            self.group.add(&row);
            self.rows.borrow_mut().push(row);
        };
        let folded = |title: String, about: String| {
            adw::ExpanderRow::builder()
                .title(title)
                .subtitle(about)
                .build()
        };
        add(self.name.clone().upcast());
        for name in MAIN {
            add(self.color(name).upcast());
        }
        let others = folded(tr!("look-colors-more"), tr!("look-colors-more-about"));
        for name in COLORS.iter().filter(|n| !MAIN.contains(n)) {
            others.add_row(&self.color(name));
        }
        add(others.upcast());
        let parts = folded(tr!("look-parts"), tr!("look-parts-about"));
        let mut rest = Vec::new();
        for choice in CHOICES {
            let row = self.choice(choice);
            match choice.key.starts_with("parts.") {
                true => parts.add_row(&row),
                false => {
                    if choice.key == "follow.system" {
                        self.system.replace(Some(row.clone()));
                    }
                    rest.push(row);
                }
            }
        }
        add(parts.upcast());
        for row in rest {
            add(row.upcast());
        }
    }

    /// The look's system tab shows only while the settings leave it to the look.
    fn show_system(&self, file: &File, settings: &Settings) {
        let Some(row) = self.system.borrow().clone() else {
            return;
        };
        let left = settings.value("panel.system_style") == Some(Value::Choice("follow"));
        let writable = file.beside.borrow().as_ref().is_some_and(|o| o.can_write());
        row.set_sensitive(left && writable);
        row.set_subtitle(&match left {
            true => String::new(),
            false => tr!("look-system-set"),
        });
    }
}

fn own_name(file: &File, name: &str) -> String {
    own(file, name)
        .and_then(|own| subline_look::file::name(&own.text()))
        .unwrap_or_else(|| name.to_owned())
}

fn launch(ui: &Ui, path: &std::path::Path) {
    let ui2 = ui.clone();
    gtk::FileLauncher::new(Some(&gio::File::for_path(path))).launch(
        Some(&ui.window),
        None::<&gio::Cancellable>,
        move |opened| {
            if let Err(err) = opened
                && !err.matches(gtk::DialogError::Dismissed)
            {
                ui2.report(&tr!("look-open-failed"), err);
            }
        },
    );
}

fn file_row(ui: &Ui, file: &Shared) -> adw::ActionRow {
    let row = adw::ActionRow::new();
    row.set_title(&tr!("look-file"));
    row.set_subtitle_lines(0);
    let edit = icon_button("document-edit-symbolic", &tr!("look-file-open"));
    let folder = icon_button("folder-open-symbolic", &tr!("look-folder-open"));
    row.add_suffix(&edit);
    row.add_suffix(&folder);
    {
        let (ui, weak) = (ui.clone(), Rc::downgrade(file));
        edit.connect_clicked(move |_| {
            if let Some(own) = weak.upgrade().and_then(|f| f.beside.borrow().clone()) {
                own.flush();
                launch(&ui, &own.path);
            }
        });
    }
    let ui = ui.clone();
    folder.connect_clicked(move |_| launch(&ui, &FOLDER.dir()));
    row
}

/// The way to make a look, and the one picked when it is one's own.
pub fn groups(ui: &Ui, file: &Shared) -> [adw::PreferencesGroup; 2] {
    let making = adw::PreferencesGroup::new();
    let make_row = adw::ActionRow::new();
    make_row.set_title(&tr!("look-make"));
    make_row.set_subtitle(&tr!("look-make-about"));
    make_row.set_subtitle_lines(0);
    let button = gtk::Button::with_label(&tr!("look-make-button"));
    button.set_valign(gtk::Align::Center);
    make_row.add_suffix(&button);
    make_row.set_activatable_widget(Some(&button));
    making.add(&make_row);
    {
        let (ui, weak) = (ui.clone(), Rc::downgrade(file));
        button.connect_clicked(move |_| {
            if let Some(file) = weak.upgrade() {
                make(&ui, &file);
            }
        });
    }

    let group = adw::PreferencesGroup::new();
    group.set_title(&tr!("look-own"));
    let broken = adw::ActionRow::new();
    broken.set_title(&tr!("look-broken"));
    broken.set_subtitle_lines(0);
    broken.add_prefix(&gtk::Image::from_icon_name("dialog-warning-symbolic"));
    group.add(&broken);
    let name = adw::EntryRow::builder()
        .title(tr!("look-name"))
        .show_apply_button(true)
        .build();
    let path = file_row(ui, file);
    let remove = adw::ActionRow::new();
    remove.set_title(&tr!("look-delete"));
    remove.set_subtitle(&tr!("look-delete-about"));
    let editor = Rc::new(Editor {
        ui: ui.clone(),
        file: Rc::downgrade(file),
        make: make_row,
        group: group.clone(),
        broken,
        name,
        path: path.clone(),
        remove: remove.clone(),
        rows: RefCell::default(),
        fields: RefCell::default(),
        system: RefCell::default(),
    });
    editor.fill();
    group.add(&path);
    let button = gtk::Button::with_label(&tr!("look-delete-button"));
    button.set_valign(gtk::Align::Center);
    button.add_css_class("destructive-action");
    remove.add_suffix(&button);
    group.add(&remove);
    {
        let (ui, weak) = (ui.clone(), Rc::downgrade(file));
        button.connect_clicked(move |_| {
            if let Some(file) = weak.upgrade() {
                glib::spawn_future_local(delete(ui.clone(), file));
            }
        });
    }
    {
        let weak = Rc::downgrade(&editor);
        editor.name.connect_apply(move |row| {
            if let Some(this) = weak.upgrade() {
                this.put("name", Put::Text(row.text().trim().to_owned()));
            }
        });
    }
    let weak = Rc::downgrade(file);
    file.listen(move |settings| {
        if let Some(file) = weak.upgrade() {
            editor.open(&file, settings);
            editor.show_system(&file, settings);
        }
    });
    [making, group]
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    fn folder(name: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!("subline-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("look")).unwrap();
        dir
    }

    /// Run by the settings file's test, as it needs the main context to itself.
    pub(crate) fn a_number_stays_in_the_settings_until_the_look_has_it() {
        use std::os::unix::fs::PermissionsExt;
        let dir = folder("look-number");
        let (config, look) = (dir.join("config.toml"), dir.join("look/mine.toml"));
        std::fs::write(&config, "version = 1\n[look.mine]\nopacity = 0.2\n").unwrap();
        std::fs::write(&look, "base = \"glass\"\n").unwrap();
        let (file, own) = (File::open(config), File::open_there(look.clone()));
        let mode = |mode| {
            let to = std::fs::Permissions::from_mode(mode);
            std::fs::set_permissions(dir.join("look"), to).unwrap();
        };
        let kept = || file.settings().look_number("mine", "opacity");

        mode(0o555);
        if own.can_write() {
            eprintln!("skipped: permissions do not hold for this user");
        } else {
            assert!(!set_number_in(&file, &own, "mine", "opacity", 0.6));
            assert_eq!(kept(), Some(0.2));
            assert_eq!(own.text(), "base = \"glass\"\n");
        }
        mode(0o755);
        std::fs::remove_file(&look).unwrap();
        assert!(!set_number_in(&file, &own, "mine", "opacity", 0.6));
        assert_eq!(kept(), Some(0.2), "the look's file is gone");
        std::fs::write(&look, "base = \"glass\"\n").unwrap();
        own.reload();
        assert!(set_number_in(&file, &own, "mine", "opacity", 0.6));
        assert_eq!(kept(), None);
        assert!(
            std::fs::read_to_string(&look)
                .unwrap()
                .contains("opacity = 0.6")
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Run by the settings file's test, as the one above.
    pub(crate) fn a_look_not_picked_is_not_left_behind() {
        let dir = folder("look-made");
        let (config, look) = (dir.join("config.toml"), dir.join("look/mine.toml"));
        std::fs::write(&config, "[broken\n").unwrap();
        std::fs::write(&look, "base = \"dots\"\n").unwrap();
        pick_made(&File::open(config.clone()), &look, "dots", "mine");
        assert!(!look.exists());
        assert_eq!(std::fs::read_to_string(&config).unwrap(), "[broken\n");
        std::fs::write(&config, "version = 1\n").unwrap();
        std::fs::write(&look, "base = \"dots\"\n").unwrap();
        pick_made(&File::open(config.clone()), &look, "dots", "mine");
        assert!(look.exists());
        assert!(
            std::fs::read_to_string(&config)
                .unwrap()
                .contains("look = \"mine\"")
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    fn everything_has_words() {
        for name in COLORS {
            assert_ne!(color_title(name), *name, "{name} has words");
        }
        for choice in CHOICES {
            assert_ne!(
                choice_title(choice.key),
                choice.key,
                "{} has words",
                choice.key
            );
            for word in choice.words {
                assert_ne!(
                    word_title(choice.key, word),
                    *word,
                    "{} {word} has words",
                    choice.key
                );
            }
        }
        for name in subline_look::BUILT_IN {
            assert_ne!(look_title(name), name, "look {name} has words");
        }
    }

    #[test]
    fn every_colour_and_word_of_a_look_file_has_words() {
        for lang in subline_i18n::Lang::ALL {
            subline_i18n::with_lang(lang, everything_has_words);
        }
    }

    #[test]
    fn a_built_in_look_written_out_in_words_is_the_look() {
        for lang in subline_i18n::Lang::ALL {
            subline_i18n::with_lang(lang, || {
                for name in subline_look::BUILT_IN {
                    let look = subline_look::built_in(name).unwrap();
                    assert_eq!(parse(&to_text(&look, "mine", &about)), Ok(look), "{name}");
                }
            });
        }
    }
}
