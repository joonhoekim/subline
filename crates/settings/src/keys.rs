//! Key bindings: the user's own entries of `[keys.bind]`, the bindings in effect as the running
//! compositor reports them, and a dialog that records a key combination and picks an action.

use std::{
    cell::{Cell, RefCell},
    rc::Rc,
    time::Duration,
};

use adw::prelude::*;
use gtk::{gdk, glib};
use subline_config::{ACTIONS, Action, Combo, Settings, edit_binding, same_combo};
use subline_i18n::tr;
use subline_ipc::{Request, Response};

use crate::{file::Shared, ipc, knobs, pages::PageCtx, ui::Ui, widgets};

/// What a binding does, as the dialog picks it.
#[derive(Debug, Clone, PartialEq)]
pub enum BindAction {
    Named(&'static str),
    Spawn(String),
    Workspace(u32),
    Grid(u32),
    SendToGrid(u32),
    /// "none": the built-in binding for the keys is turned off.
    Unbind,
}

/// Entries of the dialog's action list after the named actions.
const SPAWN_AT: usize = ACTIONS.len();
const WORKSPACE_AT: usize = ACTIONS.len() + 1;
const GRID_AT: usize = ACTIONS.len() + 2;
const SEND_AT: usize = ACTIONS.len() + 3;
const UNBIND_AT: usize = ACTIONS.len() + 4;

impl BindAction {
    pub fn parse(action: &str) -> Option<BindAction> {
        let action = action.trim();
        if action == "none" {
            return Some(BindAction::Unbind);
        }
        if let Some(command) = action.strip_prefix("spawn:") {
            return Some(BindAction::Spawn(command.trim().to_owned()));
        }
        if let Some(n) = action.strip_prefix("workspace:") {
            return n.trim().parse().ok().filter(|&n| n >= 1).map(BindAction::Workspace);
        }
        if let Some(n) = action.strip_prefix("grid:") {
            return n.trim().parse().ok().filter(|&n| n >= 1).map(BindAction::Grid);
        }
        if let Some(n) = action.strip_prefix("send-to-grid:") {
            return n.trim().parse().ok().filter(|&n| n >= 1).map(BindAction::SendToGrid);
        }
        Action::get(action).map(|a| BindAction::Named(a.name))
    }

    /// As written in the file.
    pub fn text(&self) -> String {
        match self {
            BindAction::Named(name) => (*name).to_owned(),
            BindAction::Spawn(command) => format!("spawn:{command}"),
            BindAction::Workspace(n) => format!("workspace:{n}"),
            BindAction::Grid(n) => format!("grid:{n}"),
            BindAction::SendToGrid(n) => format!("send-to-grid:{n}"),
            BindAction::Unbind => "none".to_owned(),
        }
    }

    pub fn label(&self) -> String {
        match self {
            BindAction::Named(name) => Action::get(name).map_or_else(|| (*name).to_owned(), |a| a.label()),
            BindAction::Spawn(command) => tr!("keys-spawn", command = command.as_str()),
            BindAction::Workspace(n) => tr!("keys-workspace", n = *n),
            BindAction::Grid(n) => tr!("keys-grid", n = *n),
            BindAction::SendToGrid(n) => tr!("keys-send-to-grid", n = *n),
            BindAction::Unbind => tr!("value-off"),
        }
    }

    pub fn valid(&self) -> bool {
        !matches!(self, BindAction::Spawn(command) if command.is_empty())
    }

    fn index(&self) -> usize {
        match self {
            BindAction::Named(name) => ACTIONS.iter().position(|a| a.name == *name).unwrap_or(0),
            BindAction::Spawn(_) => SPAWN_AT,
            BindAction::Workspace(_) => WORKSPACE_AT,
            BindAction::Grid(_) => GRID_AT,
            BindAction::SendToGrid(_) => SEND_AT,
            BindAction::Unbind => UNBIND_AT,
        }
    }
}

pub fn action_label(action: &str) -> String {
    BindAction::parse(action).map_or_else(|| tr!("keys-unknown-action", action = action), |c| c.label())
}

/// A key name as bindings write it: letters upper case ("J"), xkb's lower-case names with a
/// capital ("Comma"), the rest as they are ("Return", "KP_Add").
pub fn key_text(name: &str) -> String {
    let mut chars = name.chars();
    match chars.next() {
        Some(first) if name.chars().all(|c| c.is_ascii_lowercase()) => first.to_ascii_uppercase().to_string() + chars.as_str(),
        _ => name.to_owned(),
    }
}

/// The combination for a key pressed with modifiers, where `mod_key` ("super" or "alt") is
/// the Mod key. With Alt as Mod, Super is not a modifier of bindings, as in the compositor.
pub fn captured(mod_key: &str, logo: bool, alt: bool, ctrl: bool, shift: bool, key: &str) -> Combo {
    let (main, alt) = if mod_key == "alt" { (alt, false) } else { (logo, alt) };
    Combo { main, shift, ctrl, alt, key: key_text(key) }
}

/// A typed or recorded combination made ready for the file, or why it cannot be bound.
pub fn check(text: &str, known_key: impl Fn(&str) -> bool) -> Result<String, String> {
    if text.trim().is_empty() {
        return Err(tr!("keys-check-empty"));
    }
    let mut combo = Combo::parse(text).ok_or_else(|| tr!("keys-check-modifiers"))?;
    combo.key = key_text(&combo.key);
    if !combo.main {
        return Err(tr!("keys-check-mod"));
    }
    if !known_key(&combo.key) {
        return Err(tr!("keys-check-unknown"));
    }
    Ok(combo.text())
}

const MODIFIER_KEYS: &[&str] = &[
    "Shift_L", "Shift_R", "Control_L", "Control_R", "Alt_L", "Alt_R", "Super_L", "Super_R", "Meta_L", "Meta_R", "Hyper_L",
    "Hyper_R", "ISO_Level3_Shift", "ISO_Level5_Shift", "Caps_Lock", "Num_Lock",
];

fn known_key(name: &str) -> bool {
    [name.to_owned(), name.to_lowercase(), key_text(&name.to_lowercase())]
        .iter()
        .any(|n| gdk::Key::from_name(n).is_some_and(|k| k != gdk::Key::VoidSymbol))
}

fn keycap(text: &str) -> gtk::Label {
    let label = gtk::Label::new(Some(text));
    label.add_css_class("keycap");
    label.set_valign(gtk::Align::Center);
    label
}

/// The bindings the compositor uses now, or why they could not be read.
async fn in_effect() -> Result<Vec<(String, String)>, String> {
    match ipc::ask_async(Request::Bindings).await? {
        Response::Bindings(list) => Ok(list.into_iter().map(|b| (b.combo, b.action)).collect()),
        other => Err(ipc::unexpected(other)),
    }
}

/// The shortcuts apps bound through the portal, or why they could not be read.
async fn app_shortcuts() -> Result<Vec<subline_ipc::AppShortcut>, String> {
    match ipc::ask_async(Request::AppShortcuts).await? {
        Response::AppShortcuts(list) => Ok(list),
        other => Err(ipc::unexpected(other)),
    }
}

/// Where a dialog's binding came from, which decides what saving does to the old keys.
#[derive(Clone)]
enum Origin {
    New,
    /// An entry of the user's: changing its keys moves the entry.
    Mine(String),
    /// A built-in binding: changing its keys turns the old ones off.
    BuiltIn(String),
}

struct Keys {
    ui: Ui,
    file: Shared,
    page: adw::PreferencesPage,
    mine: adw::PreferencesGroup,
    mine_rows: RefCell<Vec<gtk::Widget>>,
    effect: adw::PreferencesGroup,
    effect_rows: RefCell<Vec<gtk::Widget>>,
    effect_list: RefCell<Vec<(String, String)>>,
    apps: adw::PreferencesGroup,
    apps_rows: RefCell<Vec<gtk::Widget>>,
    refreshing: Cell<bool>,
    later: RefCell<Option<glib::SourceId>>,
}

pub fn page(ctx: &mut PageCtx) -> adw::PreferencesPage {
    let (ui, file) = (ctx.ui, ctx.file);
    let page = adw::PreferencesPage::new();
    ctx.add_groups(&page);
    let mine = adw::PreferencesGroup::new();
    mine.set_title(&tr!("keys-mine"));
    let add = gtk::Button::new();
    add.set_child(Some(&adw::ButtonContent::builder().icon_name("list-add-symbolic").label(tr!("keys-add-button")).build()));
    add.add_css_class("flat");
    add.add_css_class("touch");
    mine.set_header_suffix(Some(&add));
    page.add(&mine);
    let effect = adw::PreferencesGroup::new();
    effect.set_title(&tr!("keys-in-effect"));
    page.add(&effect);
    let apps = adw::PreferencesGroup::new();
    apps.set_title(&tr!("keys-apps"));
    page.add(&apps);
    let this = Rc::new(Keys {
        ui: ui.clone(),
        file: file.clone(),
        page: page.clone(),
        mine,
        mine_rows: RefCell::default(),
        effect,
        effect_rows: RefCell::default(),
        effect_list: RefCell::default(),
        apps,
        apps_rows: RefCell::default(),
        refreshing: Cell::new(false),
        later: RefCell::default(),
    });
    {
        let this = this.clone();
        add.connect_clicked(move |_| this.edit(Origin::New, None));
    }
    {
        let this = Rc::downgrade(&this);
        file.listen(move |settings| {
            let Some(this) = this.upgrade() else { return };
            this.render_mine(settings);
            this.refresh_later();
        });
    }
    {
        let this = this.clone();
        page.connect_map(move |_| this.refresh());
    }
    page
}

impl Keys {
    fn mod_name(settings: &Settings) -> String {
        knobs::choice_label("keys.mod", settings.choice("keys.mod")).split(' ').next().unwrap_or("Super").to_owned()
    }

    fn render_mine(self: &Rc<Self>, settings: &Settings) {
        let mut rows = self.mine_rows.borrow_mut();
        for row in rows.drain(..) {
            self.mine.remove(&row);
        }
        let key = Self::mod_name(settings);
        self.mine.set_description(Some(&if settings.bindings.is_empty() { tr!("keys-mine-about-none", key = key) } else { tr!("keys-mine-about", key = key) }));
        for (combo, action) in &settings.bindings {
            let row = adw::ActionRow::new();
            row.set_title(&glib::markup_escape_text(&action_label(action)));
            if BindAction::parse(action) == Some(BindAction::Unbind) {
                row.set_subtitle(&tr!("keys-unbound"));
            }
            row.add_suffix(&keycap(combo));
            let remove = widgets::icon_button("user-trash-symbolic", &tr!("keys-remove"));
            row.add_suffix(&remove);
            widgets::navigable(&row);
            {
                let (this, combo, action) = (self.clone(), combo.clone(), action.clone());
                row.connect_activated(move |_| this.edit(Origin::Mine(combo.clone()), Some(action.clone())));
            }
            {
                let (this, combo, action) = (self.clone(), combo.clone(), action.clone());
                remove.connect_clicked(move |_| this.remove(&Origin::Mine(combo.clone()), &action));
            }
            self.mine.add(&row);
            rows.push(row.upcast());
        }
    }

    /// Reads the bindings in effect again once the compositor has taken up the file.
    fn refresh_later(self: &Rc<Self>) {
        if let Some(id) = self.later.take() {
            id.remove();
        }
        let this = Rc::downgrade(self);
        let id = glib::timeout_add_local_once(Duration::from_millis(1300), move || {
            if let Some(this) = this.upgrade() {
                this.later.replace(None);
                if this.page.is_mapped() {
                    this.refresh();
                }
            }
        });
        self.later.replace(Some(id));
    }

    fn refresh(self: &Rc<Self>) {
        if self.refreshing.replace(true) {
            return;
        }
        let this = self.clone();
        glib::spawn_future_local(async move {
            let result = in_effect().await;
            let apps = app_shortcuts().await;
            this.refreshing.set(false);
            this.render_effect(result);
            this.render_apps(apps);
        });
    }

    fn render_effect(self: &Rc<Self>, result: Result<Vec<(String, String)>, String>) {
        let mut rows = self.effect_rows.borrow_mut();
        for row in rows.drain(..) {
            self.effect.remove(&row);
        }
        let list = match result {
            Ok(list) => list,
            Err(err) => {
                self.effect.set_description(None);
                let row = adw::ActionRow::new();
                row.set_title(&tr!("keys-in-effect-failed"));
                row.set_subtitle(&glib::markup_escape_text(&err));
                row.add_css_class("dim-label");
                self.effect.add(&row);
                rows.push(row.upcast());
                self.effect_list.replace(Vec::new());
                return;
            }
        };
        self.effect.set_description(Some(&tr!("keys-in-effect-about")));
        let mine = self.file.settings().bindings;
        for (combo, action) in &list {
            let row = adw::ActionRow::new();
            row.set_title(&glib::markup_escape_text(&action_label(action)));
            let own = mine.iter().any(|(c, _)| same_combo(c, combo));
            if own {
                let tag = gtk::Label::new(Some(&tr!("keys-own-tag")));
                tag.add_css_class("tag");
                tag.set_valign(gtk::Align::Center);
                row.add_suffix(&tag);
            }
            row.add_suffix(&keycap(combo));
            widgets::navigable(&row);
            let origin = if own { Origin::Mine(combo.clone()) } else { Origin::BuiltIn(combo.clone()) };
            let (this, action) = (self.clone(), action.clone());
            row.connect_activated(move |_| this.edit(origin.clone(), Some(action.clone())));
            self.effect.add(&row);
            rows.push(row.upcast());
        }
        self.effect_list.replace(list);
    }

    fn render_apps(self: &Rc<Self>, result: Result<Vec<subline_ipc::AppShortcut>, String>) {
        let mut rows = self.apps_rows.borrow_mut();
        for row in rows.drain(..) {
            self.apps.remove(&row);
        }
        let list = result.unwrap_or_default();
        self.apps.set_description(Some(&if list.is_empty() { tr!("keys-apps-none") } else { tr!("keys-apps-about") }));
        for s in list {
            let row = adw::ActionRow::new();
            let description = if s.description.is_empty() { s.id.clone() } else { s.description.clone() };
            row.set_title(&glib::markup_escape_text(&description));
            let app = if s.app_id.is_empty() { tr!("keys-apps-unnamed") } else { s.app_id.clone() };
            row.set_subtitle(&glib::markup_escape_text(&if s.live { app } else { tr!("keys-apps-not-running", app = app) }));
            match &s.trigger {
                Some(trigger) => row.add_suffix(&keycap(trigger)),
                None => {
                    let none = gtk::Label::new(Some(&tr!("keys-apps-no-keys")));
                    none.add_css_class("dim-label");
                    row.add_suffix(&none);
                }
            }
            let remove = widgets::icon_button("user-trash-symbolic", &tr!("keys-remove"));
            row.add_suffix(&remove);
            {
                let this = self.clone();
                remove.connect_clicked(move |_| {
                    let (this, request) = (this.clone(), Request::AppShortcutRemove { app_id: s.app_id.clone(), id: s.id.clone() });
                    glib::spawn_future_local(async move {
                        if let Err(err) = ipc::ask_async(request).await {
                            this.ui.report(&tr!("keys-apps-remove-failed"), &err);
                        }
                        this.refresh();
                    });
                });
            }
            self.apps.add(&row);
            rows.push(row.upcast());
        }
    }

    fn remove(self: &Rc<Self>, origin: &Origin, action: &str) {
        match origin.clone() {
            Origin::Mine(combo) => {
                let c = combo.clone();
                self.file.change(move |text| edit_binding(text, &c, None));
                let (file, action) = (self.file.clone(), action.to_owned());
                self.ui.toast_undo(&tr!("keys-removed", combo = combo.as_str()), move || {
                    let (combo, action) = (combo.clone(), action.clone());
                    file.change(move |text| edit_binding(text, &combo, Some(&action)));
                });
            }
            Origin::BuiltIn(combo) => {
                let c = combo.clone();
                self.file.change(move |text| edit_binding(text, &c, Some("none")));
                let file = self.file.clone();
                self.ui.toast_undo(&tr!("keys-turned-off", combo = combo.as_str()), move || {
                    let combo = combo.clone();
                    file.change(move |text| edit_binding(text, &combo, None));
                });
            }
            Origin::New => {}
        }
    }

    fn save(&self, origin: &Origin, combo: String, action: String) {
        let old = match origin {
            Origin::New => None,
            Origin::Mine(old) => Some((old.clone(), None)),
            Origin::BuiltIn(old) => Some((old.clone(), Some("none"))),
        };
        self.file.change(move |text| {
            let text = match &old {
                Some((old, then)) if !same_combo(old, &combo) => edit_binding(text, old, *then)?,
                _ => text.to_owned(),
            };
            edit_binding(&text, &combo, Some(&action))
        });
    }

    fn edit(self: &Rc<Self>, origin: Origin, action: Option<String>) {
        let editor = BindingDialog::new(self, origin, action.as_deref());
        let (this, weak) = (self.clone(), Rc::downgrade(&editor));
        let old_action = action.unwrap_or_default();
        editor.dialog.connect_response(None, move |_, response| {
            let Some(editor) = weak.upgrade() else { return };
            match response {
                "save" => {
                    if let Ok(combo) = check(&editor.combo_row.text(), known_key) {
                        this.save(&editor.origin, combo, editor.action().text());
                    }
                }
                "remove" => this.remove(&editor.origin, &old_action),
                _ => {}
            }
        });
        editor.dialog.present(Some(&self.ui.window));
        // The dialog's handlers hold it weakly; it lives until it is closed.
        let keep = RefCell::new(Some(editor.clone()));
        editor.dialog.connect_closed(move |_| drop(keep.take()));
    }
}

/// The action bound to `combo` now, when saving would take it over: not when it is the
/// binding being edited (`editing`, its old keys) or it already does `action`.
pub fn conflict<'a>(in_effect: &'a [(String, String)], combo: &str, editing: Option<&str>, action: &str) -> Option<&'a str> {
    in_effect.iter().find(|(c, a)| same_combo(c, combo) && !editing.is_some_and(|o| same_combo(o, c)) && a != action).map(|(_, a)| a.as_str())
}

/// The dialog that records a key combination and picks what it does.
struct BindingDialog {
    keys: Rc<Keys>,
    origin: Origin,
    mod_key: &'static str,
    dialog: adw::AlertDialog,
    capture: gtk::ToggleButton,
    shown: gtk::Label,
    combo_row: adw::EntryRow,
    action_row: adw::ComboRow,
    command_row: adw::EntryRow,
    number_row: adw::SpinRow,
    status: gtk::Label,
    /// The modifiers held while recording, before the key comes.
    partial: RefCell<Option<String>>,
}

impl BindingDialog {
    fn new(keys: &Rc<Keys>, origin: Origin, action: Option<&str>) -> Rc<Self> {
        let settings = keys.file.settings();
        let (heading, remove) = match &origin {
            Origin::New => (tr!("keys-add"), None),
            Origin::Mine(_) => (tr!("keys-change"), Some(tr!("keys-remove"))),
            Origin::BuiltIn(_) => (tr!("keys-change"), Some(tr!("keys-turn-off"))),
        };
        let dialog = adw::AlertDialog::new(Some(&heading), Some(&tr!("keys-dialog-about", key = Keys::mod_name(&settings))));
        let body = gtk::Box::new(gtk::Orientation::Vertical, 12);
        let capture = gtk::ToggleButton::new();
        capture.add_css_class("capture");
        let shown = gtk::Label::new(None);
        shown.add_css_class("keycap-big");
        shown.set_wrap(true);
        capture.set_child(Some(&shown));
        body.append(&capture);
        let list = gtk::ListBox::new();
        list.add_css_class("boxed-list");
        list.set_selection_mode(gtk::SelectionMode::None);
        let combo_row = adw::EntryRow::new();
        combo_row.set_title(&tr!("keys-combo"));
        if let Origin::Mine(c) | Origin::BuiltIn(c) = &origin {
            combo_row.set_text(c);
        }
        list.append(&combo_row);
        let mut labels: Vec<String> = ACTIONS.iter().map(|a| a.label()).collect();
        labels.extend([tr!("keys-action-spawn"), tr!("keys-action-workspace"), tr!("keys-action-grid"), tr!("keys-action-send-to-grid"), tr!("keys-action-unbind")]);
        let action_row = widgets::combo_row(&tr!("keys-action"), &labels, None);
        list.append(&action_row);
        let command_row = adw::EntryRow::new();
        command_row.set_title(&tr!("keys-command"));
        list.append(&command_row);
        let number_row = adw::SpinRow::with_range(1.0, 20.0, 1.0);
        number_row.set_title(&tr!("keys-number"));
        number_row.set_focus_on_click(false);
        list.append(&number_row);
        body.append(&list);
        let status = gtk::Label::new(None);
        status.set_wrap(true);
        status.set_xalign(0.0);
        body.append(&status);
        dialog.set_extra_child(Some(&body));

        let start = action.and_then(BindAction::parse).unwrap_or(BindAction::Spawn(String::new()));
        action_row.set_selected(start.index() as u32);
        match &start {
            BindAction::Spawn(command) => command_row.set_text(command),
            BindAction::Workspace(n) | BindAction::Grid(n) | BindAction::SendToGrid(n) => number_row.set_value(*n as f64),
            _ => {}
        }

        dialog.add_response("cancel", &tr!("ui-cancel"));
        if let Some(verb) = remove {
            dialog.add_response("remove", &verb);
            dialog.set_response_appearance("remove", adw::ResponseAppearance::Destructive);
        }
        dialog.add_response("save", &tr!("keys-save"));
        dialog.set_response_appearance("save", adw::ResponseAppearance::Suggested);
        dialog.set_default_response(Some("save"));
        dialog.set_close_response("cancel");

        let new = matches!(origin, Origin::New);
        let this = Rc::new(BindingDialog {
            keys: keys.clone(),
            origin,
            mod_key: settings.choice("keys.mod"),
            dialog,
            capture,
            shown,
            combo_row,
            action_row,
            command_row,
            number_row,
            status,
            partial: RefCell::default(),
        });
        this.connect();
        if new {
            this.capture.set_active(true);
        }
        this.validate();
        this
    }

    fn connect(self: &Rc<Self>) {
        let validate = {
            let weak = Rc::downgrade(self);
            move || {
                if let Some(this) = weak.upgrade() {
                    this.validate();
                }
            }
        };
        {
            let validate = validate.clone();
            self.action_row.connect_selected_notify(move |_| validate());
        }
        {
            let validate = validate.clone();
            self.command_row.connect_changed(move |_| validate());
        }
        {
            let validate = validate.clone();
            self.number_row.connect_value_notify(move |_| validate());
        }
        {
            let validate = validate.clone();
            self.combo_row.connect_changed(move |_| validate());
        }
        {
            let weak = Rc::downgrade(self);
            self.capture.connect_active_notify(move |_| {
                if let Some(this) = weak.upgrade() {
                    this.partial.replace(None);
                    this.validate();
                }
            });
        }
        {
            let capture = self.capture.clone();
            let focus = gtk::EventControllerFocus::new();
            focus.connect_enter(move |_| capture.set_active(false));
            self.combo_row.add_controller(focus);
        }
        let keys = gtk::EventControllerKey::new();
        keys.set_propagation_phase(gtk::PropagationPhase::Capture);
        let weak = Rc::downgrade(self);
        keys.connect_key_pressed(move |ctl, keyval, keycode, state| match weak.upgrade() {
            Some(this) => this.record(ctl, keyval, keycode, state),
            None => glib::Propagation::Proceed,
        });
        self.dialog.add_controller(keys);
    }

    /// What the rows pick.
    fn action(&self) -> BindAction {
        match self.action_row.selected() as usize {
            SPAWN_AT => BindAction::Spawn(self.command_row.text().trim().to_owned()),
            WORKSPACE_AT => BindAction::Workspace(self.number_row.value() as u32),
            GRID_AT => BindAction::Grid(self.number_row.value() as u32),
            SEND_AT => BindAction::SendToGrid(self.number_row.value() as u32),
            UNBIND_AT => BindAction::Unbind,
            i => BindAction::Named(ACTIONS.get(i).unwrap_or(&ACTIONS[0]).name),
        }
    }

    fn validate(&self) {
        let picked = self.action();
        self.command_row.set_visible(matches!(picked, BindAction::Spawn(_)));
        self.number_row.set_visible(matches!(picked, BindAction::Workspace(_) | BindAction::Grid(_) | BindAction::SendToGrid(_)));
        let checked = check(&self.combo_row.text(), known_key);
        let text = self.combo_row.text();
        self.shown.set_text(&match (self.capture.is_active(), self.partial.borrow().as_ref()) {
            (true, Some(p)) => format!("{p}…"),
            (true, None) => tr!("keys-press"),
            (false, _) if text.trim().is_empty() => tr!("keys-tap-to-record"),
            (false, _) => checked.clone().unwrap_or_else(|_| text.trim().to_owned()),
        });
        let (message, bad) = match &checked {
            Err(why) => (why.clone(), !text.trim().is_empty()),
            Ok(_) if !picked.valid() => (tr!("keys-command-needed"), false),
            Ok(combo) => {
                let editing = match &self.origin {
                    Origin::Mine(c) | Origin::BuiltIn(c) => Some(c.as_str()),
                    Origin::New => None,
                };
                let in_effect = self.keys.effect_list.borrow();
                match conflict(&in_effect, combo, editing, &picked.text()) {
                    Some(other) => (tr!("keys-conflict", combo = combo.as_str(), action = action_label(other)), true),
                    None => (String::new(), false),
                }
            }
        };
        self.status.set_text(&message);
        self.status.set_visible(!message.is_empty());
        if bad {
            self.status.remove_css_class("dim-label");
            self.status.add_css_class("warning");
        } else {
            self.status.remove_css_class("warning");
            self.status.add_css_class("dim-label");
        }
        self.dialog.set_response_enabled("save", checked.is_ok() && picked.valid());
    }

    /// A key pressed while recording: modifiers show as they are held, the first other key
    /// makes the combination.
    fn record(&self, ctl: &gtk::EventControllerKey, keyval: gdk::Key, keycode: u32, state: gdk::ModifierType) -> glib::Propagation {
        if !self.capture.is_active() {
            return glib::Propagation::Proceed;
        }
        let name = keyval.name().map(|n| n.to_string()).unwrap_or_default();
        let logo = state.contains(gdk::ModifierType::SUPER_MASK) || name.starts_with("Super");
        let alt = state.contains(gdk::ModifierType::ALT_MASK) || name.starts_with("Alt");
        let ctrl = state.contains(gdk::ModifierType::CONTROL_MASK) || name.starts_with("Control");
        let shift = state.contains(gdk::ModifierType::SHIFT_MASK) || name.starts_with("Shift");
        if MODIFIER_KEYS.contains(&name.as_str()) {
            let held = captured(self.mod_key, logo, alt, ctrl, shift, "").text();
            self.partial.replace((!held.is_empty()).then_some(held));
            self.validate();
            return glib::Propagation::Stop;
        }
        if keyval == gdk::Key::Escape && !(logo || alt || ctrl || shift) {
            self.capture.set_active(false);
            return glib::Propagation::Stop;
        }
        let layout = ctl.current_event().and_then(|e| e.downcast::<gdk::KeyEvent>().ok()).map_or(0, |e| e.layout());
        let base = ctl
            .widget()
            .and_then(|w| w.display().translate_key(keycode, gdk::ModifierType::empty(), layout as i32))
            .map_or(keyval, |(k, ..)| k)
            .to_lower();
        let key = base.name().map(|n| n.to_string()).unwrap_or(name);
        let combo = captured(self.mod_key, logo, alt, ctrl, shift, &key);
        self.combo_row.set_text(&combo.text());
        self.capture.set_active(false);
        if self.command_row.is_visible() && self.command_row.text().is_empty() {
            self.command_row.grab_focus();
        }
        glib::Propagation::Stop
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every action the compositor takes. A new one fails to compile in `listed` until it is
    /// added there and here.
    const EVERY: [subline_ipc::Action; 39] = {
        use subline_ipc::Action::*;
        [
            FocusColumnLeft,
            FocusColumnRight,
            FocusWorkspaceUp,
            FocusWorkspaceDown,
            FocusDefaultWorkspace,
            CycleColumnWidth,
            WidenColumn,
            NarrowColumn,
            CloseWindow,
            ToggleDock,
            Home,
            Overview,
            OverviewWhole,
            ControlCenter,
            ToggleKeyboard,
            MoveColumnLeft,
            MoveColumnRight,
            MoveColumnToWorkspaceUp,
            MoveColumnToWorkspaceDown,
            Notifications,
            Screenshot,
            ScreenshotWindow,
            Capture,
            ScreenshotRegion,
            MaximizeTile,
            MoveWindowToDisplayLeft,
            MoveWindowToDisplayRight,
            MoveWindowToDisplayUp,
            MoveWindowToDisplayDown,
            Terminal,
            ToggleFullscreen,
            Restart,
            CycleWindows,
            CycleWindowsBack,
            Lock,
            Suspend,
            PowerMenu,
            Clipboard,
            ToggleShaders,
        ]
    };

    fn listed(action: subline_ipc::Action) -> bool {
        use subline_ipc::Action::*;
        match action {
            FocusColumnLeft | FocusColumnRight | FocusWorkspaceUp | FocusWorkspaceDown | FocusDefaultWorkspace | CycleColumnWidth | WidenColumn | NarrowColumn
            | CloseWindow | ToggleDock | Home | Overview | OverviewWhole | ControlCenter | ToggleKeyboard | MoveColumnLeft | MoveColumnRight | MoveColumnToWorkspaceUp
            | MoveColumnToWorkspaceDown | Notifications | Screenshot | MaximizeTile | MoveWindowToDisplayLeft | MoveWindowToDisplayRight
            | MoveWindowToDisplayUp | MoveWindowToDisplayDown | Terminal | ToggleFullscreen | Restart | CycleWindows | CycleWindowsBack | Lock | Suspend | PowerMenu | Clipboard | ToggleShaders | ScreenshotWindow | Capture | ScreenshotRegion => EVERY.contains(&action),
        }
    }

    #[test]
    fn the_action_table_is_the_compositors() {
        for a in ACTIONS {
            let parsed: Result<subline_ipc::Action, _> = serde_json::from_value(serde_json::Value::String(a.name.to_owned()));
            assert!(parsed.is_ok_and(listed), "{} is no action of the compositor's", a.name);
        }
        for action in EVERY {
            let name = serde_json::to_value(action).unwrap();
            assert!(ACTIONS.iter().any(|a| name == a.name), "{name} has no row in the action table");
        }
        subline_i18n::with_lang(subline_i18n::Lang::Ko, || assert_eq!(action_label("screenshot"), "스크린샷 찍기"));
    }

    #[test]
    fn actions_read_and_write() {
        for text in ["close-window", "spawn:foot -e htop", "workspace:3", "grid:2", "send-to-grid:3", "none"] {
            assert_eq!(BindAction::parse(text).unwrap().text(), text);
        }
        assert_eq!(BindAction::parse("workspace:0"), None);
        assert_eq!(BindAction::parse("fly"), None);
        subline_i18n::with_lang(subline_i18n::Lang::Ko, || {
            assert_eq!(action_label("spawn:foot"), "실행: foot");
            assert_eq!(action_label("workspace:2"), "워크스페이스 2로");
            assert_eq!(action_label("fly"), "모르는 동작 (fly)");
        });
        subline_i18n::with_lang(subline_i18n::Lang::En, || assert_eq!(action_label("workspace:2"), "Go to workspace 2"));
        assert!(!BindAction::Spawn(String::new()).valid());
        for (i, a) in ACTIONS.iter().enumerate() {
            assert_eq!(BindAction::Named(a.name).index(), i);
        }
        assert_eq!(BindAction::Unbind.index(), UNBIND_AT);
    }

    #[test]
    fn conflicts() {
        let in_effect: Vec<(String, String)> = [("Mod+J", "focus-column-left"), ("Mod+Shift+Q", "close-window")].iter().map(|(c, a)| (c.to_string(), a.to_string())).collect();
        assert_eq!(conflict(&in_effect, "Mod+J", None, "home"), Some("focus-column-left"));
        assert_eq!(conflict(&in_effect, "mod+j", None, "home"), Some("focus-column-left"), "compared by keys");
        assert_eq!(conflict(&in_effect, "Mod+J", Some("Mod+J"), "home"), None, "the binding being edited");
        assert_eq!(conflict(&in_effect, "Mod+J", Some("Mod+K"), "focus-column-left"), None, "already does it");
        assert_eq!(conflict(&in_effect, "Mod+K", None, "home"), None);
    }

    #[test]
    fn recorded_keys() {
        assert_eq!(key_text("j"), "J");
        assert_eq!(key_text("comma"), "Comma");
        assert_eq!(key_text("Return"), "Return");
        assert_eq!(key_text("KP_Add"), "KP_Add");
        assert_eq!(key_text("F5"), "F5");
        assert_eq!(captured("super", true, false, false, true, "j").text(), "Mod+Shift+J");
        assert_eq!(captured("super", true, true, false, false, "Left").text(), "Mod+Alt+Left");
        assert_eq!(captured("alt", true, true, false, false, "Left").text(), "Mod+Left", "with Alt as Mod, Super is no modifier");
        assert_eq!(captured("alt", false, false, true, false, "q").text(), "Ctrl+Q");
    }

    #[test]
    fn checks() {
        let known = |k: &str| ["J", "Return", "Comma"].iter().any(|n| n.eq_ignore_ascii_case(k));
        assert_eq!(check("mod+shift+j", known), Ok("Mod+Shift+J".to_owned()));
        assert_eq!(check("Super+Return", known), Ok("Mod+Return".to_owned()));
        assert!(check("Ctrl+J", known).is_err(), "Mod is needed");
        assert!(check("Hyper+J", known).is_err());
        assert!(check("Mod+Nope", known).is_err());
        assert!(check("", known).is_err());
    }
}
