//! 화면 셰이더: the shaders the screen goes through, in order (`[shaders] chain`), each with its
//! knobs as sliders (`[shaders.values."<name>"]`); the shaders in the shaders folder to add;
//! presets, a list with its values written in at once; and the lock screen's switch. Which
//! shaders do not run, and which draw every frame, the compositor tells (IPC `Shaders`), when it
//! answers.

use std::{
    cell::RefCell,
    collections::{BTreeMap, BTreeSet, HashMap, HashSet},
    rc::{Rc, Weak},
    time::Duration,
};

use adw::prelude::*;
use gtk::{gio, glib};
use subline_config::{
    Settings,
    shaders::{self, Knob},
};
use subline_i18n::tr;
use subline_ipc::{Request, Response};

use crate::{file::File, ipc, pages::PageCtx, ui::Ui, widgets::icon_button};

/// The compositor reads the settings file within a second of its change.
const ASK_AFTER: Duration = Duration::from_millis(1500);
/// How far in a folder's rows sit, per folder.
const INDENT: i32 = 24;

#[derive(Debug, Clone, PartialEq)]
struct Shader {
    name: String,
    about: String,
    knobs: Vec<Knob>,
    /// Its file could not be read.
    missing: bool,
}

impl Shader {
    fn read(name: &str) -> Self {
        match std::fs::read_to_string(shaders::path(name)) {
            Ok(source) => Shader {
                name: name.to_owned(),
                about: shaders::about(&source),
                knobs: shaders::knobs(&source),
                missing: false,
            },
            Err(_) => Shader {
                name: name.to_owned(),
                about: String::new(),
                knobs: Vec::new(),
                missing: true,
            },
        }
    }
}

#[derive(Debug, Clone, PartialEq, Default)]
struct Model {
    chain: Vec<Shader>,
    available: Vec<Shader>,
    presets: Vec<(String, Vec<String>)>,
}

/// The shaders to add as their folders hold them: a folder's own shaders, then its folders.
#[derive(Default)]
struct Folder<'a> {
    shaders: Vec<&'a Shader>,
    folders: BTreeMap<&'a str, Folder<'a>>,
}

impl<'a> Folder<'a> {
    fn of(shaders: &'a [Shader]) -> Self {
        let mut root = Folder::default();
        for shader in shaders {
            let mut at = &mut root;
            let mut parts: Vec<&str> = shader.name.split('/').collect();
            parts.pop();
            for part in parts {
                at = at.folders.entry(part).or_default();
            }
            at.shaders.push(shader);
        }
        root
    }

    fn count(&self) -> usize {
        self.shaders.len() + self.folders.values().map(Folder::count).sum::<usize>()
    }

    /// How many of its shaders, in all its folders, are in `chain`.
    fn applied(&self, chain: &[String]) -> usize {
        self.shaders
            .iter()
            .filter(|s| chain.contains(&s.name))
            .count()
            + self
                .folders
                .values()
                .map(|f| f.applied(chain))
                .sum::<usize>()
    }
}

impl Model {
    fn read(settings: &Settings) -> Self {
        let chain = settings.screen_shaders();
        Model {
            available: shaders::available()
                .iter()
                .map(|n| Shader::read(n))
                .collect(),
            chain: chain.iter().map(|n| Shader::read(n)).collect(),
            presets: settings
                .shader_presets
                .iter()
                .map(|(n, p)| (n.clone(), p.chain.clone()))
                .collect(),
        }
    }
}

/// The chain with shader `i` moved by `by` places, or taken out (`None`).
fn moved(chain: &[String], i: usize, by: Option<isize>) -> Vec<String> {
    let mut chain = chain.to_vec();
    match by {
        None => {
            chain.remove(i);
        }
        Some(by) => {
            let to = i.saturating_add_signed(by).min(chain.len() - 1);
            let name = chain.remove(i);
            chain.insert(to, name);
        }
    }
    chain
}

/// A knob's value on its slider's steps.
fn snapped(knob: &Knob, v: f64) -> f64 {
    let v = knob.min + ((v - knob.min) / knob.step).round() * knob.step;
    v.clamp(knob.min, knob.max)
}

fn digits(knob: &Knob) -> usize {
    if knob.whole {
        0
    } else {
        ((-knob.step.log10()).ceil().max(0.0) as usize).min(6)
    }
}

pub fn value_text(knob: &Knob, v: f64) -> String {
    format!("{v:.*}", digits(knob))
}

struct KnobRow {
    row: adw::ActionRow,
    shader: String,
    knob: Knob,
    scale: gtk::Scale,
    reset: gtk::Button,
}

struct Head {
    shader: Shader,
    set_subtitle: Box<dyn Fn(&str)>,
    frames: gtk::Label,
}

/// A shader's row among those to add, and its mark for drawing every frame.
struct Mark {
    row: adw::ActionRow,
    frames: gtk::Label,
}

struct PresetRow {
    name: String,
    on: gtk::Image,
}

#[derive(Default)]
struct Shown {
    model: Model,
    rows: Vec<(adw::PreferencesGroup, gtk::Widget)>,
    /// The rows of the shaders to add, made again as the search changes.
    available: Vec<gtk::Widget>,
    marks: HashMap<String, Mark>,
    heads: Vec<Head>,
    knobs: Vec<KnobRow>,
    presets: Vec<PresetRow>,
    errors: HashMap<String, String>,
    animated: HashSet<String>,
    ask: Option<glib::SourceId>,
}

struct Page {
    ui: Ui,
    file: Weak<File>,
    chain: adw::PreferencesGroup,
    available: adw::PreferencesGroup,
    presets: adw::PreferencesGroup,
    save: adw::EntryRow,
    shown: RefCell<Shown>,
    /// The folders opened, by path, kept while the rows are made again.
    open: RefCell<BTreeSet<String>>,
    /// What the shaders to add are searched by; while there is any, every folder is open.
    query: RefCell<String>,
    /// The shader whose button was pressed last: its row stays where it is in the view while
    /// the rows are made anew or change height.
    pressed: RefCell<Option<String>>,
}

pub fn page(ctx: &mut PageCtx) -> adw::PreferencesPage {
    let page = adw::PreferencesPage::new();
    for group in ctx.page.groups {
        let g = ctx.group(group);
        g.set_description(Some(&tr!("shaders-about")));
        g.add(&folder_row(ctx.ui));
        page.add(&g);
    }
    let presets = adw::PreferencesGroup::new();
    presets.set_title(&tr!("shaders-presets"));
    presets.set_description(Some(&tr!("shaders-presets-about")));
    let save = adw::EntryRow::new();
    save.set_title(&tr!("shaders-preset-save"));
    save.set_show_apply_button(true);
    presets.add(&save);
    let chain = adw::PreferencesGroup::new();
    chain.set_title(&tr!("shaders-chain"));
    chain.set_description(Some(&tr!("shaders-chain-about")));
    let available = adw::PreferencesGroup::new();
    available.set_title(&tr!("shaders-available"));
    let search = gtk::SearchEntry::new();
    search.set_placeholder_text(Some(&tr!("shaders-search")));
    search.set_valign(gtk::Align::Center);
    available.set_header_suffix(Some(&search));
    search.set_key_capture_widget(Some(&page));
    page.add(&chain);
    page.add(&available);
    page.add(&presets);
    let this = Rc::new(Page {
        ui: ctx.ui.clone(),
        file: Rc::downgrade(ctx.file),
        chain,
        available,
        presets,
        save: save.clone(),
        shown: RefCell::default(),
        open: RefCell::default(),
        query: RefCell::default(),
        pressed: RefCell::default(),
    });
    {
        let this = Rc::downgrade(&this);
        search.connect_search_changed(move |entry| {
            let Some(this) = this.upgrade() else { return };
            this.query.replace(entry.text().trim().to_lowercase());
            let mut shown = this.shown.borrow_mut();
            this.fill_available(&mut shown);
        });
    }
    {
        let file = Rc::downgrade(ctx.file);
        save.connect_apply(move |entry| {
            let name = entry.text().trim().to_owned();
            let Some(file) = file.upgrade() else { return };
            if name.is_empty() {
                return;
            }
            entry.set_text("");
            file.change(move |text| shaders::save_preset(text, &name));
        });
    }
    {
        let this = this.clone();
        ctx.file.listen(move |settings| this.show(settings));
    }
    this.ask_soon(Duration::ZERO);
    page
}

/// The space before a row `depth` folders in.
fn indent(depth: i32) -> gtk::Box {
    let space = gtk::Box::new(gtk::Orientation::Horizontal, 0);
    space.set_width_request(INDENT * depth);
    space.set_visible(depth > 0);
    space
}

fn folder_row(ui: &Ui) -> adw::ActionRow {
    let row = adw::ActionRow::new();
    row.set_title(&tr!("shaders-folder"));
    row.set_subtitle(&glib::markup_escape_text(&shaders::dir().to_string_lossy()));
    let open = icon_button("folder-open-symbolic", &tr!("shaders-folder-open"));
    row.add_suffix(&open);
    row.set_activatable_widget(Some(&open));
    let ui = ui.clone();
    open.connect_clicked(move |_| {
        let dir = shaders::dir();
        if let Err(err) = std::fs::create_dir_all(&dir) {
            ui.report(&tr!("shaders-folder"), err);
            return;
        }
        gtk::FileLauncher::new(Some(&gio::File::for_path(&dir))).launch(
            Some(&ui.window),
            None::<&gio::Cancellable>,
            |_| {},
        );
    });
    row
}

impl Page {
    fn show(self: &Rc<Self>, settings: &Settings) {
        let model = Model::read(settings);
        if self.shown.borrow().model != model || self.shown.borrow().rows.is_empty() {
            self.hold_still(|| self.build(model));
        }
        self.ask_soon(ASK_AFTER);
        let shown = self.shown.borrow();
        for r in &shown.knobs {
            let set = settings
                .shader_values(&r.shader)
                .iter()
                .rev()
                .find(|(n, _)| *n == r.knob.name)
                .map(|(_, v)| *v);
            r.reset.set_visible(set.is_some());
            r.scale
                .set_value(set.unwrap_or(r.knob.default).clamp(r.knob.min, r.knob.max));
        }
        let current = shaders::current_preset(settings);
        for p in &shown.presets {
            p.on.set_visible(current == Some(p.name.as_str()));
        }
    }

    fn build(self: &Rc<Self>, model: Model) {
        let mut shown = self.shown.borrow_mut();
        for (group, row) in shown.rows.drain(..) {
            group.remove(&row);
        }
        shown.heads.clear();
        shown.knobs.clear();
        shown.presets.clear();
        let names: Vec<String> = model.chain.iter().map(|s| s.name.clone()).collect();
        if model.chain.is_empty() {
            let row = adw::ActionRow::new();
            row.set_title(&tr!("shaders-chain-none"));
            self.chain.add(&row);
            shown.rows.push((self.chain.clone(), row.upcast()));
        }
        for (i, shader) in model.chain.iter().enumerate() {
            let (row, head, knobs) = self.chain_row(&names, i, shader);
            self.chain.add(&row);
            shown.rows.push((self.chain.clone(), row));
            shown.heads.push(head);
            shown.knobs.extend(knobs);
        }
        for (name, chain) in &model.presets {
            let (row, on) = self.preset_row(name, chain);
            self.presets.remove(&self.save);
            self.presets.add(&row);
            self.presets.add(&self.save);
            shown.rows.push((self.presets.clone(), row.upcast()));
            shown.presets.push(PresetRow {
                name: name.clone(),
                on,
            });
        }
        shown.model = model;
        self.fill_available(&mut shown);
        let errors = shown.errors.clone();
        for head in &shown.heads {
            (head.set_subtitle)(&subtitle(
                &head.shader,
                errors.get(&head.shader.name).map(String::as_str),
            ));
        }
        shown.mark_frames();
    }

    /// The shaders to add that the search finds, in their folders.
    fn fill_available(self: &Rc<Self>, shown: &mut Shown) {
        for row in shown.available.drain(..) {
            self.available.remove(&row);
        }
        shown.marks.clear();
        let query = self.query.borrow().clone();
        let found: Vec<Shader> = shown
            .model
            .available
            .iter()
            .filter(|s| {
                query.is_empty()
                    || s.name.to_lowercase().contains(&query)
                    || s.about.to_lowercase().contains(&query)
            })
            .cloned()
            .collect();
        if found.is_empty() {
            let row = adw::ActionRow::new();
            if shown.model.available.is_empty() {
                row.set_title(&tr!("shaders-available-none"));
                row.set_subtitle(&tr!("shaders-available-none-about"));
            } else {
                row.set_title(&tr!("shaders-search-none"));
            }
            row.set_subtitle_lines(0);
            shown.available.push(row.upcast());
        }
        let names: Vec<String> = shown.model.chain.iter().map(|s| s.name.clone()).collect();
        let rows = self.folder_rows(&Folder::of(&found), "", 0, &names, &mut shown.marks);
        shown.available.extend(rows);
        for row in &shown.available {
            self.available.add(row);
        }
        shown.mark_frames();
    }

    /// Runs `change`, then scrolls the row pressed last back to where it was in the view, once
    /// the rows are laid out again; nothing while it is out of sight.
    fn hold_still(&self, change: impl FnOnce()) {
        let row = |s: &Self| {
            Some(
                s.shown
                    .borrow()
                    .marks
                    .get(s.pressed.borrow().as_ref()?)?
                    .row
                    .clone(),
            )
        };
        let before = row(self).and_then(|r| {
            let scrolled = r.ancestor(gtk::ScrolledWindow::static_type())?;
            let y = r
                .compute_point(&scrolled, &gtk::graphene::Point::zero())?
                .y();
            (y >= 0.0 && y < scrolled.height() as f32).then_some(y)
        });
        change();
        let (Some(y), Some(row)) = (before, row(self)) else {
            return;
        };
        let Some(scrolled) = row
            .ancestor(gtk::ScrolledWindow::static_type())
            .and_downcast::<gtk::ScrolledWindow>()
        else {
            return;
        };
        let Some(clock) = scrolled.frame_clock() else {
            return;
        };
        let id = Rc::new(RefCell::new(None::<glib::SignalHandlerId>));
        let once = id.clone();
        let handler = clock.connect_layout(move |clock| {
            if let Some(at) = row.compute_point(&scrolled, &gtk::graphene::Point::zero()) {
                let v = scrolled.vadjustment();
                v.set_value(v.value() + f64::from(at.y() - y));
            }
            if let Some(id) = once.take() {
                clock.disconnect(id);
            }
        });
        id.replace(Some(handler));
    }

    /// `folder`'s shaders, then a row for each of its folders that opens on theirs; `depth`
    /// folders in, each row a step further right.
    fn folder_rows(
        self: &Rc<Self>,
        folder: &Folder,
        path: &str,
        depth: i32,
        names: &[String],
        marks: &mut HashMap<String, Mark>,
    ) -> Vec<gtk::Widget> {
        let mut rows: Vec<gtk::Widget> = Vec::new();
        for shader in &folder.shaders {
            let mark = self.available_row(shader, depth, names);
            rows.push(mark.row.clone().upcast());
            marks.insert(shader.name.clone(), mark);
        }
        let searching = !self.query.borrow().is_empty();
        for (name, inner) in &folder.folders {
            let path = if path.is_empty() {
                (*name).to_owned()
            } else {
                format!("{path}/{name}")
            };
            let row = adw::ExpanderRow::new();
            row.set_title(&glib::markup_escape_text(name));
            row.set_subtitle(&match inner.applied(names) {
                0 => tr!("shaders-folder-count", count = inner.count()),
                applied => tr!(
                    "shaders-folder-count-applied",
                    count = inner.count(),
                    applied = applied
                ),
            });
            row.add_prefix(&indent(depth));
            row.add_prefix(&gtk::Image::from_icon_name("folder-symbolic"));
            for child in self.folder_rows(inner, &path, depth + 1, names, marks) {
                row.add_row(&child);
            }
            row.set_expanded(searching || self.open.borrow().contains(&path));
            let this = Rc::downgrade(self);
            row.connect_expanded_notify(move |row| {
                let Some(this) = this.upgrade() else { return };
                if !this.query.borrow().is_empty() {
                    return;
                }
                let mut open = this.open.borrow_mut();
                if row.is_expanded() {
                    open.insert(path.clone());
                } else {
                    open.remove(&path);
                }
            });
            rows.push(row.upcast());
        }
        rows
    }

    fn available_row(self: &Rc<Self>, shader: &Shader, depth: i32, names: &[String]) -> Mark {
        let row = adw::ActionRow::new();
        row.add_prefix(&indent(depth));
        row.set_title(&glib::markup_escape_text(
            shader.name.rsplit('/').next().unwrap_or(&shader.name),
        ));
        row.set_subtitle(&glib::markup_escape_text(&shader.about));
        row.set_subtitle_lines(0);
        let frames = frames_tag();
        row.add_suffix(&frames);
        let at = names.iter().position(|n| *n == shader.name);
        let chain = match at {
            Some(i) => {
                let place = gtk::Label::new(Some(&(i + 1).to_string()));
                place.add_css_class("tag");
                place.set_valign(gtk::Align::Center);
                place.set_tooltip_text(Some(&tr!("shaders-applied-at", place = i + 1)));
                row.add_suffix(&place);
                moved(names, i, None)
            }
            None => [names, std::slice::from_ref(&shader.name)].concat(),
        };
        let add = match at {
            Some(_) => icon_button("list-remove-symbolic", &tr!("shaders-remove")),
            None => icon_button("list-add-symbolic", &tr!("shaders-add")),
        };
        row.add_suffix(&add);
        row.set_activatable_widget(Some(&add));
        let (this, name) = (Rc::downgrade(self), shader.name.clone());
        add.connect_clicked(move |_| {
            let Some(this) = this.upgrade() else { return };
            let Some(file) = this.file.upgrade() else {
                return;
            };
            this.pressed.replace(Some(name.clone()));
            let chain = chain.clone();
            file.change(move |text| shaders::edit_chain(text, &chain));
        });
        Mark { row, frames }
    }

    fn chain_row(
        self: &Rc<Self>,
        names: &[String],
        i: usize,
        shader: &Shader,
    ) -> (gtk::Widget, Head, Vec<KnobRow>) {
        let title = glib::markup_escape_text(&format!("{}. {}", i + 1, shader.name));
        let buttons = [
            ("go-up-symbolic", tr!("shaders-up"), Some(-1), i > 0),
            (
                "go-down-symbolic",
                tr!("shaders-down"),
                Some(1),
                i + 1 < names.len(),
            ),
            ("list-remove-symbolic", tr!("shaders-remove"), None, true),
        ]
        .map(|(icon, tip, by, sensitive)| {
            let b = icon_button(icon, &tip);
            b.set_sensitive(sensitive);
            let (file, chain) = (self.file.clone(), moved(names, i, by));
            b.connect_clicked(move |_| {
                let Some(file) = file.upgrade() else { return };
                let chain = chain.clone();
                file.change(move |text| shaders::edit_chain(text, &chain));
            });
            b
        });
        let knobs: Vec<KnobRow> = shader
            .knobs
            .iter()
            .map(|k| self.knob_row(&shader.name, k))
            .collect();
        let frames = frames_tag();
        if knobs.is_empty() {
            let row = adw::ActionRow::new();
            row.set_title(&title);
            row.set_subtitle_lines(0);
            row.add_suffix(&frames);
            for b in &buttons {
                row.add_suffix(b);
            }
            let r = row.clone();
            return (
                row.upcast(),
                Head {
                    shader: shader.clone(),
                    set_subtitle: Box::new(move |s| r.set_subtitle(s)),
                    frames,
                },
                knobs,
            );
        }
        let row = adw::ExpanderRow::new();
        row.set_title(&title);
        row.set_subtitle_lines(0);
        // An expander row puts each suffix before the ones added earlier.
        for b in buttons.iter().rev() {
            row.add_suffix(b);
        }
        row.add_suffix(&frames);
        for k in &knobs {
            row.add_row(&k.row);
        }
        let r = row.clone();
        (
            row.upcast(),
            Head {
                shader: shader.clone(),
                set_subtitle: Box::new(move |s| r.set_subtitle(s)),
                frames,
            },
            knobs,
        )
    }

    fn knob_row(&self, shader: &str, knob: &Knob) -> KnobRow {
        let row = adw::ActionRow::new();
        row.set_title(&glib::markup_escape_text(&knob.name));
        let mut about = knob.about.clone();
        if knob.motion {
            about = [about, tr!("shaders-knob-motion")]
                .into_iter()
                .filter(|s| !s.is_empty())
                .collect::<Vec<_>>()
                .join(" · ");
        }
        row.set_subtitle(&glib::markup_escape_text(&about));
        row.set_subtitle_lines(0);
        let reset = icon_button(
            "edit-undo-symbolic",
            &tr!("knob-reset", value = value_text(knob, knob.default)),
        );
        let scale = crate::widgets::no_scroll(gtk::Scale::with_range(
            gtk::Orientation::Horizontal,
            knob.min,
            knob.max,
            knob.step,
        ));
        scale.set_width_request(200);
        scale.set_valign(gtk::Align::Center);
        scale.set_draw_value(true);
        scale.set_value_pos(gtk::PositionType::Left);
        {
            let knob = knob.clone();
            scale.set_format_value_func(move |_, v| value_text(&knob, v));
        }
        row.add_suffix(&reset);
        row.add_suffix(&scale);
        {
            let (file, shader, knob) = (self.file.clone(), shader.to_owned(), knob.clone());
            scale.connect_value_changed(move |scale| {
                let Some(file) = file.upgrade() else { return };
                if file.updating() {
                    return;
                }
                let (shader, name, v) = (
                    shader.clone(),
                    knob.name.clone(),
                    snapped(&knob, scale.value()),
                );
                file.change(move |text| shaders::edit_value(text, &shader, &name, Some(v)));
            });
        }
        {
            let (file, shader, name) = (self.file.clone(), shader.to_owned(), knob.name.clone());
            reset.connect_clicked(move |_| {
                let Some(file) = file.upgrade() else { return };
                let (shader, name) = (shader.clone(), name.clone());
                file.change(move |text| shaders::edit_value(text, &shader, &name, None));
            });
        }
        KnobRow {
            row,
            shader: shader.to_owned(),
            knob: knob.clone(),
            scale,
            reset,
        }
    }

    fn preset_row(self: &Rc<Self>, name: &str, chain: &[String]) -> (adw::ActionRow, gtk::Image) {
        let row = adw::ActionRow::new();
        row.set_title(&glib::markup_escape_text(name));
        row.set_subtitle(&glib::markup_escape_text(&if chain.is_empty() {
            tr!("shaders-chain-none")
        } else {
            chain.join(" → ")
        }));
        row.set_subtitle_lines(0);
        let on = gtk::Image::from_icon_name("object-select-symbolic");
        on.set_tooltip_text(Some(&tr!("shaders-preset-on")));
        let delete = icon_button("user-trash-symbolic", &tr!("shaders-preset-delete"));
        row.add_suffix(&on);
        row.add_suffix(&delete);
        row.set_activatable(true);
        {
            let (file, name) = (self.file.clone(), name.to_owned());
            row.connect_activated(move |_| {
                let Some(file) = file.upgrade() else { return };
                let name = name.clone();
                file.change(move |text| shaders::apply_preset(text, &name));
            });
        }
        {
            let (ui, file, name) = (self.ui.clone(), self.file.clone(), name.to_owned());
            delete.connect_clicked(move |_| {
                let (ui, file, name) = (ui.clone(), file.clone(), name.clone());
                glib::spawn_future_local(async move {
                    if !ui
                        .confirm(
                            &tr!("shaders-preset-delete-ask", name = name.as_str()),
                            "",
                            &tr!("shaders-preset-delete"),
                        )
                        .await
                    {
                        return;
                    }
                    let Some(file) = file.upgrade() else { return };
                    file.change(move |text| shaders::delete_preset(text, &name));
                });
            });
        }
        (row, on)
    }

    /// Asks the compositor which shaders do not run, `after` from now; an ask waiting is put off.
    fn ask_soon(self: &Rc<Self>, after: Duration) {
        let weak = Rc::downgrade(self);
        let id = glib::timeout_add_local_once(after, move || {
            let Some(this) = weak.upgrade() else { return };
            this.shown.borrow_mut().ask = None;
            let weak = Rc::downgrade(&this);
            glib::spawn_future_local(async move {
                let list = match ipc::ask_async(Request::Shaders).await {
                    Ok(Response::Shaders(list)) => list,
                    _ => Vec::new(),
                };
                let animated: HashSet<String> = list
                    .iter()
                    .filter(|s| s.animated)
                    .map(|s| s.name.clone())
                    .collect();
                let errors: HashMap<String, String> = list
                    .into_iter()
                    .filter_map(|s| Some((s.name, s.error?)))
                    .collect();
                let Some(this) = weak.upgrade() else { return };
                this.hold_still(|| {
                    let mut shown = this.shown.borrow_mut();
                    for head in &shown.heads {
                        (head.set_subtitle)(&subtitle(
                            &head.shader,
                            errors.get(&head.shader.name).map(String::as_str),
                        ));
                    }
                    shown.errors = errors;
                    shown.animated = animated;
                    shown.mark_frames();
                });
            });
        });
        if let Some(old) = self.shown.borrow_mut().ask.replace(id) {
            old.remove();
        }
    }
}

impl Shown {
    fn mark_frames(&self) {
        for head in &self.heads {
            head.frames
                .set_visible(self.animated.contains(&head.shader.name));
        }
        for (name, mark) in &self.marks {
            mark.frames.set_visible(self.animated.contains(name));
        }
    }
}

/// The mark of a shader that draws the screen every frame, hidden until the compositor says so.
fn frames_tag() -> gtk::Label {
    let tag = gtk::Label::new(Some(&tr!("shaders-every-frame")));
    tag.add_css_class("tag");
    tag.set_valign(gtk::Align::Center);
    tag.set_tooltip_text(Some(&tr!("shaders-every-frame-about")));
    tag.set_visible(false);
    tag
}

/// What a shader in the chain says of itself, and why it does not run.
fn subtitle(shader: &Shader, error: Option<&str>) -> String {
    let mut lines = Vec::new();
    if shader.missing {
        lines.push(tr!(
            "shaders-missing",
            path = shaders::path(&shader.name).to_string_lossy().into_owned()
        ));
    } else if !shader.about.is_empty() {
        lines.push(shader.about.clone());
    }
    if let Some(error) = error {
        lines.push(tr!("shaders-error", error = error));
    }
    glib::markup_escape_text(&lines.join("\n")).to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_shaders_to_add_sit_in_their_folders() {
        let shader = |n: &str| Shader {
            name: n.into(),
            about: String::new(),
            knobs: Vec::new(),
            missing: false,
        };
        let all = [
            shader("top"),
            shader("eyes/paper"),
            shader("ricing/retro/crt"),
            shader("ricing/glow"),
        ];
        let root = Folder::of(&all);
        assert_eq!(
            root.shaders
                .iter()
                .map(|s| s.name.as_str())
                .collect::<Vec<_>>(),
            ["top"]
        );
        assert_eq!(
            root.folders.keys().copied().collect::<Vec<_>>(),
            ["eyes", "ricing"]
        );
        let ricing = &root.folders["ricing"];
        assert_eq!((ricing.count(), ricing.shaders.len()), (2, 1));
        assert_eq!(ricing.folders["retro"].shaders[0].name, "ricing/retro/crt");
        assert_eq!(root.count(), 4);
        let chain = ["ricing/glow".to_owned(), "top".to_owned()];
        assert_eq!(
            (
                root.applied(&chain),
                ricing.applied(&chain),
                root.folders["eyes"].applied(&chain)
            ),
            (2, 1, 0)
        );
    }

    fn knob(min: f64, max: f64, step: f64, whole: bool) -> Knob {
        Knob {
            name: "K".into(),
            default: min,
            min,
            max,
            step,
            whole,
            motion: false,
            about: String::new(),
        }
    }

    #[test]
    fn moving_and_taking_out_of_the_chain() {
        let chain: Vec<String> = ["a", "b", "c"].map(String::from).into();
        assert_eq!(moved(&chain, 1, Some(-1)), ["b", "a", "c"]);
        assert_eq!(moved(&chain, 1, Some(1)), ["a", "c", "b"]);
        assert_eq!(
            moved(&chain, 2, Some(1)),
            ["a", "b", "c"],
            "the last stays last"
        );
        assert_eq!(moved(&chain, 0, Some(-1)), ["a", "b", "c"]);
        assert_eq!(moved(&chain, 1, None), ["a", "c"]);
    }

    #[test]
    fn knob_values_sit_on_their_steps_and_read_as_written() {
        let k = knob(0.0, 0.3, 0.003, false);
        assert!((snapped(&k, 0.1004) - 0.099).abs() < 1e-9);
        assert_eq!(snapped(&k, 9.0), 0.3);
        assert_eq!(value_text(&k, 0.099), "0.099");
        let k = knob(1.0, 16.0, 1.0, true);
        assert_eq!(
            (snapped(&k, 4.4), value_text(&k, 4.0)),
            (4.0, "4".to_owned())
        );
        assert_eq!(value_text(&knob(0.0, 1.0, 0.5, false), 0.5), "0.5");
    }
}
