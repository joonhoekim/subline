//! Key bindings: the user's own entries of `[keys.bind]`, the bindings in effect as the running
//! compositor reports them, and a dialog that records a key combination and picks an action.

use std::{
    cell::{Cell, RefCell},
    rc::Rc,
    time::Duration,
};

use adw::prelude::*;
use gtk::{gdk, glib};
use subline_config::{
    Action, ActionGroup, Combo, EdgeKnobs, Knob, Label, ModKey, Settings,
    bind::{Bound, Opens},
    edit_binding, same_combo,
};
use subline_i18n::tr;
use subline_ipc::{CellAt, Request, Response};

use crate::{
    file::Shared,
    ipc, knobs,
    pages::PageCtx,
    ui::{Choice, Ui},
    widgets,
};

/// A part of the bindings, each under its heading on the page and in the dialog's action list.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Part {
    Of(ActionGroup),
    /// Apps, commands and drawers.
    Open,
    Other,
}

impl Part {
    const ALL: [Part; 7] = [
        Part::Of(ActionGroup::Shell),
        Part::Of(ActionGroup::Focus),
        Part::Of(ActionGroup::Windows),
        Part::Open,
        Part::Of(ActionGroup::Tools),
        Part::Of(ActionGroup::System),
        Part::Other,
    ];

    fn title(self) -> String {
        match self {
            Part::Of(group) => group.label(),
            Part::Open => tr!("edge-group-open"),
            Part::Other => tr!("keys-part-other"),
        }
    }

    /// The part of an action as the settings write it; one not understood is with the others.
    fn of(action: &str) -> Part {
        Bound::parse(action).map_or(Part::Other, |b| Entry::of(&b).part())
    }
}

/// What an entry of the dialog's action list asks for besides itself.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Takes {
    Nothing,
    Command,
    Number,
    /// A cell's x and y.
    Place,
}

/// An entry of the dialog's action list: a named action, or one that takes a command or a
/// number.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Entry {
    Action(Action),
    Spawn,
    TerminalRun,
    Files,
    Browser,
    Drawer,
    Cell,
    Grid,
    SendToGrid,
    Unbind,
}

impl Entry {
    const UNNAMED: [Entry; 9] = [
        Entry::Spawn,
        Entry::TerminalRun,
        Entry::Files,
        Entry::Browser,
        Entry::Drawer,
        Entry::Cell,
        Entry::Grid,
        Entry::SendToGrid,
        Entry::Unbind,
    ];

    /// Every entry in the order a list shows them: part by part, the named actions first.
    fn all() -> Vec<Entry> {
        let entries: Vec<Entry> = Action::ALL
            .iter()
            .map(|a| Entry::Action(*a))
            .chain(Self::UNNAMED)
            .collect();
        Part::ALL
            .iter()
            .flat_map(|part| entries.iter().copied().filter(move |e| e.part() == *part))
            .collect()
    }

    fn of(bound: &Bound) -> Entry {
        match bound {
            Bound::Action(action) => Entry::Action(*action),
            Bound::Spawn(_) | Bound::Open(Opens::Spawn(_)) => Entry::Spawn,
            Bound::Cell(_) => Entry::Cell,
            Bound::Grid(_) => Entry::Grid,
            Bound::SendToGrid(_) => Entry::SendToGrid,
            Bound::Drawer(_) | Bound::DrawerAt(_) => Entry::Drawer,
            Bound::Open(Opens::Files) => Entry::Files,
            Bound::Open(Opens::Browser) => Entry::Browser,
            Bound::Open(Opens::Terminal(_) | Opens::Nothing) => Entry::TerminalRun,
            Bound::Unbind => Entry::Unbind,
        }
    }

    fn part(self) -> Part {
        match self {
            Entry::Action(action) => Part::Of(action.group()),
            Entry::Spawn | Entry::TerminalRun | Entry::Files | Entry::Browser | Entry::Drawer => {
                Part::Open
            }
            Entry::Cell | Entry::Grid => Part::Of(ActionGroup::Focus),
            Entry::SendToGrid => Part::Of(ActionGroup::Windows),
            Entry::Unbind => Part::Other,
        }
    }

    fn label(self) -> String {
        match self {
            Entry::Action(action) => action.label(),
            Entry::Spawn => tr!("keys-action-spawn"),
            Entry::TerminalRun => tr!("keys-action-terminal-run"),
            Entry::Files => tr!("keys-open-files"),
            Entry::Browser => tr!("keys-open-browser"),
            Entry::Drawer => tr!("keys-action-drawer"),
            Entry::Cell => tr!("keys-action-cell"),
            Entry::Grid => tr!("keys-action-grid"),
            Entry::SendToGrid => tr!("keys-action-send-to-grid"),
            Entry::Unbind => tr!("keys-action-unbind"),
        }
    }

    /// The word the settings file begins it with, for a search to find it by.
    fn name(self) -> &'static str {
        match self {
            Entry::Action(action) => action.name(),
            Entry::Spawn => "spawn",
            Entry::TerminalRun => "terminal",
            Entry::Files => "files",
            Entry::Browser => "browser",
            Entry::Drawer => "drawer",
            Entry::Cell => "cell",
            Entry::Grid => "grid",
            Entry::SendToGrid => "send-to-grid",
            Entry::Unbind => "none",
        }
    }

    fn takes(self) -> Takes {
        match self {
            Entry::Spawn | Entry::TerminalRun | Entry::Drawer => Takes::Command,
            Entry::Cell => Takes::Place,
            Entry::Grid | Entry::SendToGrid => Takes::Number,
            Entry::Action(_) | Entry::Files | Entry::Browser | Entry::Unbind => Takes::Nothing,
        }
    }
}

/// The highest number the dialog takes for a grid.
const PLACES: usize = 20;

/// The farthest a cell is from the middle one, either way.
const REACH: i32 = (subline_config::MAX_GRID_SIDE / 2) as i32;

/// What is opened, in words; a command stands for itself.
fn opens_label(opens: &Opens) -> String {
    match opens {
        Opens::Nothing => String::new(),
        Opens::Terminal(command) if command.is_empty() => tr!("keys-open-terminal"),
        Opens::Terminal(command) => tr!("keys-open-terminal-run", command = command.as_str()),
        Opens::Files => tr!("keys-open-files"),
        Opens::Browser => tr!("keys-open-browser"),
        Opens::Spawn(command) => command.clone(),
    }
}

pub fn in_drawer(what: &str) -> String {
    tr!("keys-in-drawer", what = what)
}

fn label(bound: &Bound) -> String {
    match bound {
        Bound::Action(action) => action.label(),
        Bound::Spawn(command) => tr!("keys-spawn", command = command.as_str()),
        Bound::Cell(at) => tr!("keys-cell", at = at.to_string()),
        Bound::Grid(n) => tr!("keys-grid", n = *n),
        Bound::SendToGrid(n) => tr!("keys-send-to-grid", n = *n),
        Bound::Open(opens) => opens_label(opens),
        Bound::Drawer(Opens::Nothing) => tr!("keys-drawer"),
        Bound::Drawer(opens) => in_drawer(&opens_label(opens)),
        Bound::DrawerAt(zone) => tr!(
            "keys-drawer-at",
            zone = Knob::get(EdgeKnobs::of(zone.edge).zones[zone.zone as usize])
                .map_or_else(|| zone.name().to_owned(), |k| k.title())
        ),
        Bound::Unbind => tr!("value-off"),
    }
}

/// What the dialog's command row holds for it: for a drawer, what is written after `drawer:`.
fn command_text(bound: &Bound) -> String {
    match bound {
        Bound::Spawn(command) | Bound::Open(Opens::Terminal(command) | Opens::Spawn(command)) => {
            command.clone()
        }
        Bound::Drawer(opens) => opens.to_string(),
        Bound::DrawerAt(zone) => zone.name().to_owned(),
        Bound::Action(_)
        | Bound::Cell(_)
        | Bound::Grid(_)
        | Bound::SendToGrid(_)
        | Bound::Open(Opens::Nothing | Opens::Files | Opens::Browser)
        | Bound::Unbind => String::new(),
    }
}

/// What `entry` of the dialog's action list binds with `command` in the command row, `number`
/// in the number row and `at` in the cell's rows; none while the command is missing or not
/// understood.
fn picked(entry: Entry, command: &str, number: usize, at: CellAt) -> Option<Bound> {
    let command = command.trim();
    let needed = || (!command.is_empty()).then(|| command.to_owned());
    match entry {
        Entry::Action(action) => Some(Bound::Action(action)),
        Entry::Spawn => needed().map(Bound::Spawn),
        Entry::Cell => Some(Bound::Cell(at)),
        Entry::Grid => Some(Bound::Grid(number)),
        Entry::SendToGrid => Some(Bound::SendToGrid(number)),
        Entry::Drawer if command.is_empty() => Some(Bound::Drawer(Opens::Nothing)),
        Entry::Drawer => Bound::parse(&format!("drawer:{command}")),
        Entry::Files => Some(Bound::Open(Opens::Files)),
        Entry::Browser => Some(Bound::Open(Opens::Browser)),
        Entry::TerminalRun => needed().map(|c| Bound::Open(Opens::Terminal(c))),
        Entry::Unbind => Some(Bound::Unbind),
    }
}

/// Where a binding stands in its part: as the action list has it, the lower number first.
fn place(action: &str, entries: &[Entry]) -> (usize, usize) {
    let Some(bound) = Bound::parse(action) else {
        return (entries.len(), 0);
    };
    let at = entries.iter().position(|e| *e == Entry::of(&bound));
    let number = match bound {
        Bound::Grid(n) | Bound::SendToGrid(n) => n,
        // Row by row from the top left.
        Bound::Cell(cell) => ((REACH - cell.y) * (2 * REACH + 1) + cell.x + REACH).max(0) as usize,
        _ => 0,
    };
    (at.unwrap_or(entries.len()), number)
}

/// What a search finds an action and its keys by: what it does in words and as written, its
/// part, and each of its keys as written and with the Mod key's own name.
fn fields(combos: &[&str], action: &str, mod_name: &str) -> Vec<String> {
    let mut fields = vec![
        action_label(action),
        action.to_owned(),
        Part::of(action).title(),
    ];
    for combo in combos {
        let named: Vec<&str> = combo
            .split('+')
            .map(|key| if key == "Mod" { mod_name } else { key })
            .collect();
        fields.push((*combo).to_owned());
        fields.push(named.join("+"));
    }
    fields
}

/// The actions a part lists, each with the keys bound to it in `bindings` (combination, then
/// action): every named action of the part, bound or not, and whatever else is bound, in the
/// action list's order.
fn listed<'a>(
    part: Part,
    bindings: &'a [(String, String)],
    entries: &[Entry],
) -> Vec<(&'a str, Vec<&'a str>)> {
    let named = Action::ALL
        .iter()
        .filter(|a| Part::Of(a.group()) == part)
        .map(|a| a.name());
    let bound = bindings
        .iter()
        .map(|(_, action)| action.as_str())
        .filter(|action| Part::of(action) == part);
    let mut actions: Vec<&str> = Vec::new();
    for action in named.chain(bound) {
        if !actions.contains(&action) {
            actions.push(action);
        }
    }
    actions.sort_by_key(|action| place(action, entries));
    actions
        .into_iter()
        .map(|action| {
            let combos = bindings
                .iter()
                .filter(|(_, a)| a == action)
                .map(|(combo, _)| combo.as_str())
                .collect();
            (action, combos)
        })
        .collect()
}

pub fn action_label(action: &str) -> String {
    Bound::parse(action).map_or_else(
        || tr!("keys-unknown-action", action = action),
        |c| label(&c),
    )
}

/// A key name as bindings write it: letters upper case ("J"), xkb's lower-case names with a
/// capital ("Comma"), the rest as they are ("Return", "KP_Add").
pub fn key_text(name: &str) -> String {
    let mut chars = name.chars();
    match chars.next() {
        Some(first) if name.chars().all(|c| c.is_ascii_lowercase()) => {
            first.to_ascii_uppercase().to_string() + chars.as_str()
        }
        _ => name.to_owned(),
    }
}

/// The combination for a key pressed with modifiers, where `mod_key` is the Mod key. With Alt as Mod, Super is not a modifier of bindings, as in the compositor.
pub fn captured(
    mod_key: ModKey,
    logo: bool,
    alt: bool,
    ctrl: bool,
    shift: bool,
    key: &str,
) -> Combo {
    let (main, alt) = match mod_key {
        ModKey::Alt => (alt, false),
        ModKey::Super => (logo, alt),
    };
    Combo {
        main,
        shift,
        ctrl,
        alt,
        key: key_text(key),
    }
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
    "Shift_L",
    "Shift_R",
    "Control_L",
    "Control_R",
    "Alt_L",
    "Alt_R",
    "Super_L",
    "Super_R",
    "Meta_L",
    "Meta_R",
    "Hyper_L",
    "Hyper_R",
    "ISO_Level3_Shift",
    "ISO_Level5_Shift",
    "Caps_Lock",
    "Num_Lock",
];

fn known_key(name: &str) -> bool {
    [
        name.to_owned(),
        name.to_lowercase(),
        key_text(&name.to_lowercase()),
    ]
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

/// A row of the page and what a search finds it by.
struct Listed {
    row: gtk::Widget,
    group: adw::PreferencesGroup,
    /// The folded row of the group it is in, when it is in one.
    fold: Option<adw::ExpanderRow>,
    fields: Vec<String>,
}

impl Listed {
    fn new(row: &adw::ActionRow, group: &adw::PreferencesGroup, fields: Vec<String>) -> Self {
        group.add(row);
        Self {
            row: row.clone().upcast(),
            group: group.clone(),
            fold: None,
            fields,
        }
    }

    fn folded(
        row: &adw::ActionRow,
        group: &adw::PreferencesGroup,
        fold: &adw::ExpanderRow,
        fields: Vec<String>,
    ) -> Self {
        fold.add_row(row);
        Self {
            row: row.clone().upcast(),
            group: group.clone(),
            fold: Some(fold.clone()),
            fields,
        }
    }
}

fn clear(rows: &RefCell<Vec<Listed>>) {
    for listed in rows.borrow_mut().drain(..) {
        match &listed.fold {
            Some(fold) => fold.remove(&listed.row),
            None => listed.group.remove(&listed.row),
        }
    }
}

struct Keys {
    ui: Ui,
    file: Shared,
    page: adw::PreferencesPage,
    search: gtk::SearchEntry,
    mine: adw::PreferencesGroup,
    mine_rows: RefCell<Vec<Listed>>,
    effect: adw::PreferencesGroup,
    /// The bindings in effect, a folded row of `effect` for each part.
    parts: Vec<(Part, adw::ExpanderRow)>,
    searching: Cell<bool>,
    effect_rows: RefCell<Vec<Listed>>,
    effect_list: RefCell<Vec<(String, String)>>,
    apps: adw::PreferencesGroup,
    apps_rows: RefCell<Vec<Listed>>,
    nothing: adw::PreferencesGroup,
    refreshing: Cell<bool>,
    later: RefCell<Option<glib::SourceId>>,
}

pub fn page(ctx: &mut PageCtx) -> adw::PreferencesPage {
    let (ui, file) = (ctx.ui, ctx.file);
    let page = adw::PreferencesPage::new();
    ctx.add_groups(&page);
    let find = adw::PreferencesGroup::new();
    let search = gtk::SearchEntry::new();
    search.set_placeholder_text(Some(&tr!("keys-find")));
    search.set_key_capture_widget(Some(&page));
    find.add(&search);
    page.add(&find);
    let nothing = adw::PreferencesGroup::new();
    let none = adw::ActionRow::new();
    none.set_title(&tr!("keys-nothing-found"));
    none.add_css_class("dim-label");
    nothing.add(&none);
    nothing.set_visible(false);
    page.add(&nothing);
    let mine = adw::PreferencesGroup::new();
    mine.set_title(&tr!("keys-mine"));
    let add = gtk::Button::new();
    add.set_child(Some(
        &adw::ButtonContent::builder()
            .icon_name("list-add-symbolic")
            .label(tr!("keys-add-button"))
            .build(),
    ));
    add.add_css_class("flat");
    add.add_css_class("touch");
    mine.set_header_suffix(Some(&add));
    page.add(&mine);
    let effect = adw::PreferencesGroup::new();
    effect.set_title(&tr!("keys-in-effect"));
    page.add(&effect);
    let parts = Part::ALL
        .iter()
        .map(|part| {
            let fold = adw::ExpanderRow::new();
            fold.set_title(&part.title());
            fold.set_visible(false);
            effect.add(&fold);
            (*part, fold)
        })
        .collect();
    let apps = adw::PreferencesGroup::new();
    apps.set_title(&tr!("keys-apps"));
    page.add(&apps);
    let this = Rc::new(Keys {
        ui: ui.clone(),
        file: file.clone(),
        page: page.clone(),
        search: search.clone(),
        mine,
        mine_rows: RefCell::default(),
        effect,
        parts,
        searching: Cell::new(false),
        effect_rows: RefCell::default(),
        effect_list: RefCell::default(),
        apps,
        apps_rows: RefCell::default(),
        nothing,
        refreshing: Cell::new(false),
        later: RefCell::default(),
    });
    {
        let this = this.clone();
        add.connect_clicked(move |_| this.edit(Origin::New, None));
    }
    {
        let this = Rc::downgrade(&this);
        search.connect_search_changed(move |_| {
            if let Some(this) = this.upgrade() {
                this.show_found();
            }
        });
    }
    search.connect_stop_search(|entry| entry.set_text(""));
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
        knobs::choice_label("keys.mod", settings.choice("keys.mod"))
            .split(' ')
            .next()
            .unwrap_or("Super")
            .to_owned()
    }

    /// Shows the rows the search finds, every row without one, and the groups and folded rows
    /// that have a row to show. A search opens the folded rows it finds something in, and they
    /// fold again when it is over.
    fn show_found(&self) {
        let words = widgets::words(&self.search.text());
        let was_searching = self.searching.replace(!words.is_empty());
        let mut shown: Vec<adw::PreferencesGroup> = Vec::new();
        let mut counts = vec![0usize; self.parts.len()];
        for rows in [&self.mine_rows, &self.effect_rows, &self.apps_rows] {
            for listed in rows.borrow().iter() {
                let fields: Vec<&str> = listed.fields.iter().map(String::as_str).collect();
                let found = words.is_empty() || widgets::has_words(&words, &fields);
                listed.row.set_visible(found);
                if !found {
                    continue;
                }
                if !shown.contains(&listed.group) {
                    shown.push(listed.group.clone());
                }
                let part = self
                    .parts
                    .iter()
                    .position(|(_, fold)| listed.fold.as_ref() == Some(fold));
                if let Some(i) = part {
                    counts[i] += 1;
                }
            }
        }
        for group in [&self.mine, &self.effect, &self.apps] {
            group.set_visible(words.is_empty() || shown.contains(group));
        }
        for ((_, fold), count) in self.parts.iter().zip(counts) {
            fold.set_visible(count > 0);
            fold.set_subtitle(&tr!("keys-count", count = count));
            if !words.is_empty() {
                fold.set_expanded(true);
            } else if was_searching {
                fold.set_expanded(false);
            }
        }
        self.nothing
            .set_visible(!words.is_empty() && shown.is_empty());
    }

    fn render_mine(self: &Rc<Self>, settings: &Settings) {
        clear(&self.mine_rows);
        let key = Self::mod_name(settings);
        self.mine
            .set_description(Some(&if settings.bindings.is_empty() {
                tr!("keys-mine-about-none", key = key.as_str())
            } else {
                tr!("keys-mine-about", key = key.as_str())
            }));
        let mut rows = Vec::new();
        for (combo, action) in &settings.bindings {
            let row = adw::ActionRow::new();
            row.set_title(&glib::markup_escape_text(&action_label(action)));
            if Bound::parse(action) == Some(Bound::Unbind) {
                row.set_subtitle(&tr!("keys-unbound"));
            }
            row.add_suffix(&keycap(combo));
            let remove = widgets::icon_button("user-trash-symbolic", &tr!("keys-remove"));
            row.add_suffix(&remove);
            widgets::navigable(&row);
            {
                let (this, combo, action) = (self.clone(), combo.clone(), action.clone());
                row.connect_activated(move |_| {
                    this.edit(Origin::Mine(combo.clone()), Some(action.clone()))
                });
            }
            {
                let (this, combo, action) = (self.clone(), combo.clone(), action.clone());
                remove.connect_clicked(move |_| this.remove(&Origin::Mine(combo.clone()), &action));
            }
            rows.push(Listed::new(
                &row,
                &self.mine,
                fields(&[combo], action, &key),
            ));
        }
        self.mine_rows.replace(rows);
        self.show_found();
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
            this.show_found();
        });
    }

    fn render_effect(self: &Rc<Self>, result: Result<Vec<(String, String)>, String>) {
        clear(&self.effect_rows);
        let list = match result {
            Ok(list) => list,
            Err(err) => {
                self.effect.set_description(None);
                let row = adw::ActionRow::new();
                row.set_title(&tr!("keys-in-effect-failed"));
                row.set_subtitle(&glib::markup_escape_text(&err));
                row.add_css_class("dim-label");
                self.effect_rows
                    .replace(vec![Listed::new(&row, &self.effect, Vec::new())]);
                self.effect_list.replace(Vec::new());
                return;
            }
        };
        self.effect
            .set_description(Some(&tr!("keys-in-effect-about")));
        let settings = self.file.settings();
        let key = Self::mod_name(&settings);
        let entries = Entry::all();
        let mut rows = Vec::new();
        for (part, fold) in &self.parts {
            for (action, combos) in listed(*part, &list, &entries) {
                let row = adw::ActionRow::new();
                row.set_title(&glib::markup_escape_text(&action_label(action)));
                for combo in &combos {
                    let own = settings.bindings.iter().any(|(c, _)| same_combo(c, combo));
                    let cap = gtk::Button::with_label(combo);
                    cap.add_css_class("flat");
                    cap.add_css_class("keycap");
                    cap.add_css_class("touch");
                    cap.set_valign(gtk::Align::Center);
                    let origin = if own {
                        cap.add_css_class("mine");
                        cap.set_tooltip_text(Some(&tr!("keys-own-tag")));
                        Origin::Mine((*combo).to_owned())
                    } else {
                        Origin::BuiltIn((*combo).to_owned())
                    };
                    let (this, action) = (self.clone(), action.to_owned());
                    cap.connect_clicked(move |_| this.edit(origin.clone(), Some(action.clone())));
                    row.add_suffix(&cap);
                }
                let another = widgets::icon_button("list-add-symbolic", &tr!("keys-add-key"));
                {
                    let (this, action) = (self.clone(), action.to_owned());
                    another.connect_clicked(move |_| this.edit(Origin::New, Some(action.clone())));
                }
                row.add_suffix(&another);
                rows.push(Listed::folded(
                    &row,
                    &self.effect,
                    fold,
                    fields(&combos, action, &key),
                ));
            }
        }
        self.effect_rows.replace(rows);
        self.effect_list.replace(list);
    }

    fn render_apps(self: &Rc<Self>, result: Result<Vec<subline_ipc::AppShortcut>, String>) {
        clear(&self.apps_rows);
        let list = result.unwrap_or_default();
        self.apps.set_description(Some(&if list.is_empty() {
            tr!("keys-apps-none")
        } else {
            tr!("keys-apps-about")
        }));
        let mut rows = Vec::new();
        for s in list {
            let row = adw::ActionRow::new();
            let description = if s.description.is_empty() {
                s.id.clone()
            } else {
                s.description.clone()
            };
            row.set_title(&glib::markup_escape_text(&description));
            let app = if s.app_id.is_empty() {
                tr!("keys-apps-unnamed")
            } else {
                s.app_id.clone()
            };
            row.set_subtitle(&glib::markup_escape_text(&if s.live {
                app.clone()
            } else {
                tr!("keys-apps-not-running", app = app.as_str())
            }));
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
            let found_by = vec![
                description,
                app,
                s.id.clone(),
                s.trigger.clone().unwrap_or_default(),
            ];
            {
                let this = self.clone();
                remove.connect_clicked(move |_| {
                    let (this, request) = (
                        this.clone(),
                        Request::AppShortcutRemove {
                            app_id: s.app_id.clone(),
                            id: s.id.clone(),
                        },
                    );
                    glib::spawn_future_local(async move {
                        if let Err(err) = ipc::ask_async(request).await {
                            this.ui.report(&tr!("keys-apps-remove-failed"), &err);
                        }
                        this.refresh();
                    });
                });
            }
            rows.push(Listed::new(&row, &self.apps, found_by));
        }
        self.apps_rows.replace(rows);
    }

    fn remove(self: &Rc<Self>, origin: &Origin, action: &str) {
        match origin.clone() {
            Origin::Mine(combo) => {
                let c = combo.clone();
                self.file.change(move |text| edit_binding(text, &c, None));
                let (file, action) = (self.file.clone(), action.to_owned());
                self.ui
                    .toast_undo(&tr!("keys-removed", combo = combo.as_str()), move || {
                        let (combo, action) = (combo.clone(), action.clone());
                        file.change(move |text| edit_binding(text, &combo, Some(&action)));
                    });
            }
            Origin::BuiltIn(combo) => {
                let c = combo.clone();
                self.file
                    .change(move |text| edit_binding(text, &c, Some("none")));
                let file = self.file.clone();
                self.ui
                    .toast_undo(&tr!("keys-turned-off", combo = combo.as_str()), move || {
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
        let old_action = action.unwrap_or_default();
        // The dialog's other handlers hold it weakly. This one keeps it until the answer, which
        // comes after the handlers of the dialog's closing have run.
        let (this, kept) = (self.clone(), RefCell::new(Some(editor.clone())));
        editor.dialog.connect_response(None, move |_, response| {
            let Some(editor) = kept.take() else { return };
            match response {
                "save" => {
                    if let (Ok(combo), Some(bound)) =
                        (check(&editor.combo_row.text(), known_key), editor.action())
                    {
                        this.save(&editor.origin, combo, bound.to_string());
                    }
                }
                "remove" => this.remove(&editor.origin, &old_action),
                _ => {}
            }
        });
        editor.dialog.present(Some(&self.ui.window));
    }
}

/// The action bound to `combo` now, when saving would take it over: not when it is the
/// binding being edited (`editing`, its old keys) or it already does `action`.
pub fn conflict<'a>(
    in_effect: &'a [(String, String)],
    combo: &str,
    editing: Option<&str>,
    action: &str,
) -> Option<&'a str> {
    in_effect
        .iter()
        .find(|(c, a)| {
            same_combo(c, combo) && !editing.is_some_and(|o| same_combo(o, c)) && a != action
        })
        .map(|(_, a)| a.as_str())
}

/// The dialog that records a key combination and picks what it does.
struct BindingDialog {
    keys: Rc<Keys>,
    origin: Origin,
    mod_key: ModKey,
    dialog: adw::AlertDialog,
    capture: gtk::ToggleButton,
    shown: gtk::Label,
    combo_row: adw::EntryRow,
    entry: Cell<Entry>,
    action_row: adw::ActionRow,
    action_shown: gtk::Label,
    command_row: adw::EntryRow,
    number_row: adw::SpinRow,
    x_row: adw::SpinRow,
    y_row: adw::SpinRow,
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
        let dialog = adw::AlertDialog::new(
            Some(&heading),
            Some(&tr!("keys-dialog-about", key = Keys::mod_name(&settings))),
        );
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
        let (action_row, action_shown) = widgets::value_row(&tr!("keys-action"));
        widgets::navigable(&action_row);
        list.append(&action_row);
        let command_row = adw::EntryRow::new();
        command_row.set_title(&tr!("keys-command"));
        list.append(&command_row);
        let number_row = adw::SpinRow::with_range(1.0, PLACES as f64, 1.0);
        number_row.set_title(&tr!("keys-number"));
        number_row.set_focus_on_click(false);
        list.append(&number_row);
        let side = |title: String| {
            let row = adw::SpinRow::with_range(-REACH as f64, REACH as f64, 1.0);
            row.set_title(&title);
            row.set_focus_on_click(false);
            list.append(&row);
            row
        };
        let x_row = side(tr!("keys-cell-x"));
        let y_row = side(tr!("keys-cell-y"));
        body.append(&list);
        let status = gtk::Label::new(None);
        status.set_wrap(true);
        status.set_xalign(0.0);
        body.append(&status);
        dialog.set_extra_child(Some(&body));

        let start = action
            .and_then(Bound::parse)
            .unwrap_or(Bound::Spawn(String::new()));
        command_row.set_text(&command_text(&start));
        match &start {
            Bound::Grid(n) | Bound::SendToGrid(n) => number_row.set_value(*n as f64),
            Bound::Cell(at) => {
                x_row.set_value(at.x as f64);
                y_row.set_value(at.y as f64);
            }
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
            mod_key: settings.chosen("keys.mod"),
            dialog,
            capture,
            shown,
            combo_row,
            entry: Cell::new(Entry::of(&start)),
            action_row,
            action_shown,
            command_row,
            number_row,
            x_row,
            y_row,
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
            let weak = Rc::downgrade(self);
            self.action_row.connect_activated(move |_| {
                if let Some(this) = weak.upgrade() {
                    this.capture.set_active(false);
                    glib::spawn_future_local(async move { this.pick_action().await });
                }
            });
        }
        {
            let validate = validate.clone();
            self.command_row.connect_changed(move |_| validate());
        }
        {
            let validate = validate.clone();
            self.number_row.connect_value_notify(move |_| validate());
        }
        for row in [&self.x_row, &self.y_row] {
            let validate = validate.clone();
            row.connect_value_notify(move |_| validate());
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
                    this.hold_shortcuts(this.capture.is_active());
                    this.validate();
                }
            });
        }
        {
            let weak = Rc::downgrade(self);
            self.dialog.connect_closed(move |_| {
                if let Some(this) = weak.upgrade() {
                    this.hold_shortcuts(false);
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

    /// Keeps the compositor from running its bindings on the keys pressed while recording.
    fn hold_shortcuts(&self, hold: bool) {
        let Some(toplevel) = self
            .keys
            .ui
            .window
            .surface()
            .and_then(|s| s.downcast::<gdk::Toplevel>().ok())
        else {
            return;
        };
        if hold {
            toplevel.inhibit_system_shortcuts(None::<&gdk::Event>);
        } else {
            toplevel.restore_system_shortcuts();
        }
    }

    /// Asks which entry of the action list the binding is to do.
    async fn pick_action(&self) {
        let entries = Entry::all();
        let rows = entries
            .iter()
            .map(|entry| {
                let row = adw::ActionRow::new();
                row.set_use_markup(false);
                row.set_title(&entry.label());
                if *entry == self.entry.get() {
                    row.add_suffix(&gtk::Image::from_icon_name("object-select-symbolic"));
                }
                row
            })
            .collect();
        let texts = entries
            .iter()
            .map(|e| format!("{} {} {}", e.label(), e.part().title(), e.name()))
            .collect();
        let choice = Choice {
            title: tr!("keys-action"),
            placeholder: tr!("keys-action-find"),
            rows,
            filter: widgets::fuzzy_filter(texts),
            current: entries.iter().position(|e| *e == self.entry.get()),
            sections: entries.iter().map(|e| e.part().title()).collect(),
            found_only_from: None,
        };
        let Some(entry) = self
            .keys
            .ui
            .choose(choice)
            .await
            .and_then(|i| entries.get(i))
        else {
            return;
        };
        self.entry.set(*entry);
        self.validate();
        if entry.takes() == Takes::Command && self.command_row.text().is_empty() {
            self.command_row.grab_focus();
        }
    }

    /// What the rows pick.
    fn action(&self) -> Option<Bound> {
        picked(
            self.entry.get(),
            &self.command_row.text(),
            self.number_row.value() as usize,
            CellAt::new(self.x_row.value() as i32, self.y_row.value() as i32),
        )
    }

    fn validate(&self) {
        let entry = self.entry.get();
        let picked = self.action();
        let drawer = entry == Entry::Drawer;
        self.action_shown.set_text(&entry.label());
        self.command_row
            .set_visible(entry.takes() == Takes::Command);
        self.command_row.set_title(&if drawer {
            tr!("keys-drawer-opens")
        } else {
            tr!("keys-command")
        });
        self.number_row.set_visible(entry.takes() == Takes::Number);
        self.x_row.set_visible(entry.takes() == Takes::Place);
        self.y_row.set_visible(entry.takes() == Takes::Place);
        let checked = check(&self.combo_row.text(), known_key);
        let text = self.combo_row.text();
        self.shown.set_text(
            &match (self.capture.is_active(), self.partial.borrow().as_ref()) {
                (true, Some(p)) => format!("{p}…"),
                (true, None) => tr!("keys-press"),
                (false, _) if text.trim().is_empty() => tr!("keys-tap-to-record"),
                (false, _) => checked.clone().unwrap_or_else(|_| text.trim().to_owned()),
            },
        );
        let (message, bad) = match &checked {
            Err(why) => (why.clone(), !text.trim().is_empty()),
            Ok(_) if picked.is_none() => (
                if drawer {
                    tr!("keys-drawer-opens-about")
                } else {
                    tr!("keys-command-needed")
                },
                false,
            ),
            Ok(combo) => {
                let editing = match &self.origin {
                    Origin::Mine(c) | Origin::BuiltIn(c) => Some(c.as_str()),
                    Origin::New => None,
                };
                let in_effect = self.keys.effect_list.borrow();
                match conflict(
                    &in_effect,
                    combo,
                    editing,
                    &picked.as_ref().map(Bound::to_string).unwrap_or_default(),
                ) {
                    Some(other) => (
                        tr!(
                            "keys-conflict",
                            combo = combo.as_str(),
                            action = action_label(other)
                        ),
                        true,
                    ),
                    None if drawer && self.command_row.text().trim().is_empty() => {
                        (tr!("keys-drawer-opens-about"), false)
                    }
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
        self.dialog
            .set_response_enabled("save", checked.is_ok() && picked.is_some());
    }

    /// A key pressed while recording: modifiers show as they are held, the first other key
    /// makes the combination.
    fn record(
        &self,
        ctl: &gtk::EventControllerKey,
        keyval: gdk::Key,
        keycode: u32,
        state: gdk::ModifierType,
    ) -> glib::Propagation {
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
        let layout = ctl
            .current_event()
            .and_then(|e| e.downcast::<gdk::KeyEvent>().ok())
            .map_or(0, |e| e.layout());
        let base = ctl
            .widget()
            .and_then(|w| {
                w.display()
                    .translate_key(keycode, gdk::ModifierType::empty(), layout as i32)
            })
            .map_or(keyval, |(k, ..)| k)
            .to_lower();
        let key = base.name().map(|n| n.to_string()).unwrap_or(name);
        let combo = captured(self.mod_key, logo, alt, ctrl, shift, &key);
        self.combo_row.set_text(&combo.text());
        self.capture.set_active(false);
        if matches!(self.entry.get(), Entry::Spawn | Entry::TerminalRun)
            && self.command_row.text().is_empty()
        {
            self.command_row.grab_focus();
        }
        glib::Propagation::Stop
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn actions_are_named_and_listed() {
        subline_i18n::with_lang(subline_i18n::Lang::Ko, || {
            assert_eq!(action_label("spawn:foot"), "실행: foot");
            assert_eq!(action_label("cell:-1,0"), "칸 (-1,0)로");
            assert_eq!(action_label("fly"), "모르는 동작 (fly)");
        });
        subline_i18n::with_lang(subline_i18n::Lang::En, || {
            assert_eq!(action_label("cell:-1,0"), "Go to cell (-1,0)")
        });
        assert_eq!(
            picked(Entry::Spawn, " ", 1, CellAt::MIDDLE),
            None,
            "a command is needed"
        );
        let entries = Entry::all();
        assert_eq!(entries.len(), Action::ALL.len() + Entry::UNNAMED.len());
        for entry in Action::ALL
            .iter()
            .map(|a| Entry::Action(*a))
            .chain(Entry::UNNAMED)
        {
            assert_eq!(
                entries.iter().filter(|e| **e == entry).count(),
                1,
                "{entry:?} is listed once"
            );
        }
        let parts: Vec<Part> = entries.iter().map(|e| e.part()).collect();
        let mut met = parts.clone();
        met.dedup();
        assert_eq!(met, Part::ALL, "each part in one run, in the parts' order");
        subline_i18n::with_lang(subline_i18n::Lang::Ko, || {
            assert_eq!(action_label("screenshot"), "화면 캡처")
        });
        assert_eq!(Entry::of(&Bound::Unbind), Entry::Unbind);
    }

    #[test]
    fn what_is_opened_is_named() {
        subline_i18n::with_lang(subline_i18n::Lang::Ko, || {
            assert_eq!(action_label("drawer"), "서랍");
            assert_eq!(action_label("drawer:terminal"), "터미널 (서랍)");
            assert_eq!(
                action_label("drawer:terminal:htop -d 5"),
                "터미널: htop -d 5 (서랍)"
            );
            assert_eq!(action_label("drawer:files"), "기본 파일 관리자 (서랍)");
            assert_eq!(action_label("drawer:browser"), "기본 웹 브라우저 (서랍)");
            assert_eq!(
                action_label("drawer:spawn:foot -e htop"),
                "foot -e htop (서랍)"
            );
            assert_eq!(action_label("drawer:left.bottom"), "서랍: 좌측 아래");
            assert_eq!(action_label("files"), "기본 파일 관리자");
            assert_eq!(action_label("browser"), "기본 웹 브라우저");
            assert_eq!(action_label("terminal:htop"), "터미널: htop");
            assert_eq!(action_label("drawer:2"), "모르는 동작 (drawer:2)");
        });
        subline_i18n::with_lang(subline_i18n::Lang::En, || {
            assert_eq!(action_label("drawer"), "Drawer");
            assert_eq!(action_label("drawer:terminal"), "Terminal, in a drawer");
            assert_eq!(
                action_label("drawer:terminal:htop"),
                "Terminal: htop, in a drawer"
            );
            assert_eq!(
                action_label("drawer:files"),
                "Default file manager, in a drawer"
            );
            assert_eq!(action_label("drawer:spawn:foot"), "foot, in a drawer");
            assert_eq!(
                action_label("drawer:left.bottom"),
                "Drawer: Left Edge, Bottom"
            );
            assert_eq!(action_label("browser"), "Default web browser");
            assert_eq!(action_label("terminal:htop"), "Terminal: htop");
            assert_eq!(action_label("toggle-drawer"), Action::ToggleDrawer.label());
            assert_eq!(action_label("send-to-drawer"), Action::SendToDrawer.label());
        });
    }

    #[test]
    fn the_dialogs_rows_give_back_what_they_were_filled_from() {
        let written = [
            "focus-left",
            "terminal",
            "toggle-drawer",
            "send-to-drawer",
            "spawn:foot -e htop",
            "cell:1,-1",
            "grid:2",
            "send-to-grid:9",
            "drawer",
            "drawer:terminal",
            "drawer:terminal:htop -d 5",
            "drawer:files",
            "drawer:browser",
            "drawer:spawn:nautilus --new-window",
            "drawer:left.bottom",
            "files",
            "browser",
            "terminal:htop",
            "none",
        ];
        for text in written {
            let bound = Bound::parse(text).unwrap();
            let (number, at) = match bound {
                Bound::Grid(n) | Bound::SendToGrid(n) => (n, CellAt::MIDDLE),
                Bound::Cell(at) => (1, at),
                _ => (1, CellAt::MIDDLE),
            };
            assert_eq!(
                picked(Entry::of(&bound), &command_text(&bound), number, at)
                    .map(|b| b.to_string())
                    .as_deref(),
                Some(text)
            );
        }
        for (text, entry) in [
            ("drawer", Entry::Drawer),
            ("drawer:files", Entry::Drawer),
            ("drawer:right.top", Entry::Drawer),
            ("files", Entry::Files),
            ("browser", Entry::Browser),
            ("terminal:htop", Entry::TerminalRun),
            ("spawn:foot", Entry::Spawn),
            ("toggle-drawer", Entry::Action(Action::ToggleDrawer)),
        ] {
            assert_eq!(Entry::of(&Bound::parse(text).unwrap()), entry, "{text}");
        }
    }

    #[test]
    fn a_drawer_takes_no_command_and_the_others_need_one() {
        assert_eq!(
            picked(Entry::Drawer, "  ", 1, CellAt::MIDDLE),
            Some(Bound::Drawer(Opens::Nothing))
        );
        assert_eq!(
            picked(Entry::Drawer, " terminal ", 1, CellAt::MIDDLE),
            Some(Bound::Drawer(Opens::Terminal(String::new())))
        );
        assert_eq!(
            picked(Entry::Drawer, "spawn: foot", 1, CellAt::MIDDLE),
            Some(Bound::Drawer(Opens::Spawn("foot".into())))
        );
        assert_eq!(
            picked(Entry::Drawer, "top.center", 1, CellAt::MIDDLE),
            Some(Bound::DrawerAt(subline_config::EdgeZone::TOP_CENTER))
        );
        for unknown in ["foot", "2", "spawn:", "terminal:", "middle.left"] {
            assert_eq!(
                picked(Entry::Drawer, unknown, 1, CellAt::MIDDLE),
                None,
                "{unknown}"
            );
        }
        assert_eq!(picked(Entry::TerminalRun, "", 1, CellAt::MIDDLE), None);
        assert_eq!(
            picked(Entry::TerminalRun, " htop ", 1, CellAt::MIDDLE),
            Some(Bound::Open(Opens::Terminal("htop".into())))
        );
        assert_eq!(
            picked(Entry::Files, "left over", 1, CellAt::MIDDLE),
            Some(Bound::Open(Opens::Files))
        );
        assert_eq!(
            picked(Entry::Spawn, " foot ", 1, CellAt::MIDDLE),
            Some(Bound::Spawn("foot".into()))
        );
        assert_eq!(
            picked(Entry::Grid, "", 4, CellAt::MIDDLE),
            Some(Bound::Grid(4))
        );
        assert_eq!(
            picked(Entry::Unbind, "", 1, CellAt::MIDDLE),
            Some(Bound::Unbind)
        );
    }

    #[test]
    fn bindings_are_listed_by_part_and_found_by_words() {
        assert_eq!(Part::of("focus-left"), Part::Of(ActionGroup::Focus));
        assert_eq!(Part::of("cell:1,0"), Part::Of(ActionGroup::Focus));
        assert_eq!(Part::of("send-to-grid:2"), Part::Of(ActionGroup::Windows));
        assert_eq!(Part::of("terminal"), Part::Of(ActionGroup::Tools));
        for opens in ["spawn:foot", "terminal:htop", "files", "drawer:left.bottom"] {
            assert_eq!(Part::of(opens), Part::Open, "{opens}");
        }
        assert_eq!(Part::of("fly"), Part::Other);

        let entries = Entry::all();
        let mut actions = [
            "grid:2",
            "focus-right",
            "cell:0,-1",
            "cell:1,1",
            "focus-left",
        ];
        actions.sort_by_key(|a| place(a, &entries));
        assert_eq!(
            actions,
            [
                "focus-left",
                "focus-right",
                "cell:1,1",
                "cell:0,-1",
                "grid:2"
            ],
            "cells row by row from the top"
        );

        let found = |query: &str, combo: &str, action: &str| {
            let fields = fields(&[combo], action, "Super");
            let fields: Vec<&str> = fields.iter().map(String::as_str).collect();
            widgets::has_words(&widgets::words(query), &fields)
        };
        subline_i18n::with_lang(subline_i18n::Lang::Ko, || {
            assert!(found("캡처", "Mod+Shift+S", "screenshot"), "by its words");
            assert!(
                found("창 타일", "Mod+Shift+J", "move-tile-left"),
                "by its part"
            );
        });
        assert!(found("move-tile", "Mod+Shift+J", "move-tile-left"));
        assert!(found("mod+shift+j", "Mod+Shift+J", "move-tile-left"));
        assert!(found("super+shift", "Mod+Shift+J", "move-tile-left"));
        assert!(found("shift left", "Mod+Shift+J", "move-tile-left"));
        assert!(!found("shift right", "Mod+Shift+J", "move-tile-left"));
    }

    #[test]
    fn an_action_is_listed_once_with_all_its_keys() {
        let bindings: Vec<(String, String)> = [
            ("Mod+J", "focus-left"),
            ("Mod+1", "cell:-1,1"),
            ("Mod+Left", "focus-left"),
            ("Mod+Return", "terminal"),
        ]
        .iter()
        .map(|(c, a)| (c.to_string(), a.to_string()))
        .collect();
        let entries = Entry::all();
        let focus = listed(Part::Of(ActionGroup::Focus), &bindings, &entries);
        assert_eq!(focus[0], ("focus-left", vec!["Mod+J", "Mod+Left"]));
        assert_eq!(
            focus[1],
            ("focus-right", vec![]),
            "one without keys is listed"
        );
        assert_eq!(focus.last(), Some(&("cell:-1,1", vec!["Mod+1"])));
        let named = Action::ALL
            .iter()
            .filter(|a| a.group() == ActionGroup::Focus)
            .count();
        assert_eq!(focus.len(), named + 1);
        assert!(listed(Part::Open, &bindings, &entries).is_empty());
        let found = fields(&focus[0].1, "focus-left", "Super");
        assert!(
            found.contains(&"Super+Left".to_owned()),
            "by any of its keys"
        );
    }

    #[test]
    fn conflicts() {
        let in_effect: Vec<(String, String)> =
            [("Mod+J", "focus-left"), ("Mod+Shift+Q", "close-window")]
                .iter()
                .map(|(c, a)| (c.to_string(), a.to_string()))
                .collect();
        assert_eq!(
            conflict(&in_effect, "Mod+J", None, "home"),
            Some("focus-left")
        );
        assert_eq!(
            conflict(&in_effect, "mod+j", None, "home"),
            Some("focus-left"),
            "compared by keys"
        );
        assert_eq!(
            conflict(&in_effect, "Mod+J", Some("Mod+J"), "home"),
            None,
            "the binding being edited"
        );
        assert_eq!(
            conflict(&in_effect, "Mod+J", Some("Mod+K"), "focus-left"),
            None,
            "already does it"
        );
        assert_eq!(conflict(&in_effect, "Mod+K", None, "home"), None);
    }

    #[test]
    fn recorded_keys() {
        assert_eq!(key_text("j"), "J");
        assert_eq!(key_text("comma"), "Comma");
        assert_eq!(key_text("Return"), "Return");
        assert_eq!(key_text("KP_Add"), "KP_Add");
        assert_eq!(key_text("F5"), "F5");
        assert_eq!(
            captured(ModKey::Super, true, false, false, true, "j").text(),
            "Mod+Shift+J"
        );
        assert_eq!(
            captured(ModKey::Super, true, true, false, false, "Left").text(),
            "Mod+Alt+Left"
        );
        assert_eq!(
            captured(ModKey::Alt, true, true, false, false, "Left").text(),
            "Mod+Left",
            "with Alt as Mod, Super is no modifier"
        );
        assert_eq!(
            captured(ModKey::Alt, false, false, true, false, "q").text(),
            "Ctrl+Q"
        );
    }

    #[test]
    fn checks() {
        let known = |k: &str| {
            ["J", "Return", "Comma"]
                .iter()
                .any(|n| n.eq_ignore_ascii_case(k))
        };
        assert_eq!(check("mod+shift+j", known), Ok("Mod+Shift+J".to_owned()));
        assert_eq!(check("Super+Return", known), Ok("Mod+Return".to_owned()));
        assert!(check("Ctrl+J", known).is_err(), "Mod is needed");
        assert!(check("Hyper+J", known).is_err());
        assert!(check("Mod+Nope", known).is_err());
        assert!(check("", known).is_err());
    }
}
