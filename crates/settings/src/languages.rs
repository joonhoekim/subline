//! 입력 언어: `keyboard.languages` as a list to order, trim and add to, each language with its
//! method and layout; and what the conversion engines learned, to forget.

use std::{
    cell::{Cell, RefCell},
    collections::{BTreeMap, BTreeSet, HashMap},
    rc::Rc,
    time::Duration,
};

use adw::prelude::*;
use futures_util::{
    FutureExt,
    future::{LocalBoxFuture, Shared as Awaited},
};
use gtk::{gio, glib};
use subline_config::Settings;
use subline_desktop::xkb::Layout;
use subline_i18n::{Lang, tr};
use subline_languages::{
    Came, EngineMode, Env, Language, Listed, MethodId, Problem, Reads, Written, Xkb,
};

use crate::{
    file::Shared,
    pages::PageCtx,
    removed::Taken,
    ui::{Choice, Row, Rows, Ui},
    widgets::{self, icon_button},
};

mod change;
mod engines;
mod model;

pub use change::KEY;
use change::{Change, Which, which};
use engines::Forgot;
use model::{Engines, List, Offer, Refusal, chosen_layout};

/// A language in the interface's language.
fn name(language: &Language) -> &str {
    match subline_i18n::lang() {
        Lang::En => &language.english,
        Lang::Ko => &language.korean,
    }
}

/// The names and the code a language is found by.
fn found_by(l: &Language) -> String {
    format!("{} {} {} {}", l.name, l.english, l.korean, l.code)
}

/// Those of every language.
pub fn words() -> impl Iterator<Item = String> {
    subline_languages::languages().iter().map(found_by)
}

fn method_label(method: Option<MethodId>) -> String {
    let Some(method) = method else {
        return tr!("languages-method-none");
    };
    match method {
        MethodId::Hangul => tr!("languages-method-hangul"),
        MethodId::Telex => "Telex".to_owned(),
        MethodId::Vni => "VNI".to_owned(),
        MethodId::Engine(EngineMode::Mozc) => tr!("languages-method-mozc"),
        MethodId::Table(_) | MethodId::Engine(EngineMode::Rime(_)) => match method.name() {
            "pinyin" => tr!("languages-method-pinyin"),
            "bopomofo" => tr!("languages-method-bopomofo"),
            "cangjie" => tr!("languages-method-cangjie"),
            "jyutping" => tr!("languages-method-jyutping"),
            "phonetic" => tr!("languages-method-phonetic"),
            "mozhi" => tr!("languages-method-mozhi"),
            "sera" => "SERA".to_owned(),
            "tamil99" => "Tamil99".to_owned(),
            other => other.to_owned(),
        },
    }
}

fn refusal(why: Refusal) -> String {
    match why {
        Refusal::TooMany => tr!("languages-too-many"),
        Refusal::Twice => tr!("languages-twice"),
    }
}

fn problem(problem: &Problem) -> String {
    match problem {
        Problem::Syntax { .. } => tr!("languages-problem-syntax"),
        Problem::Language { .. } => tr!("languages-problem-language"),
        Problem::Method { .. } => tr!("languages-problem-method"),
        Problem::Layout { layout, .. } => {
            tr!("languages-problem-layout", layout = layout.to_string())
        }
        Problem::TooMany { .. } => tr!("languages-too-many"),
    }
}

fn no_engine(why: &str) -> String {
    tr!("languages-no-engine", why = why)
}

struct MethodRow {
    method: Option<MethodId>,
    row: adw::ActionRow,
    check: gtk::CheckButton,
}

struct LanguageRow {
    row: adw::ExpanderRow,
    up: gtk::Button,
    down: gtk::Button,
    remove: gtk::Button,
    methods: Vec<MethodRow>,
    layout: adw::ActionRow,
    note: adw::ActionRow,
}

impl Row for LanguageRow {
    fn row(&self) -> &adw::PreferencesRow {
        self.row.upcast_ref()
    }
}

struct Page {
    ui: Ui,
    file: Shared,
    auto: adw::SwitchRow,
    add: gtk::Button,
    rows: Rows<LanguageRow>,
    list: RefCell<List>,
    keys: RefCell<Vec<String>>,
    taken: RefCell<Taken>,
    engines: RefCell<Engines>,
    probe: RefCell<Option<Awaited<LocalBoxFuture<'static, Engines>>>>,
    layouts: RefCell<Rc<Vec<Layout>>>,
    /// Whether a language's letters can be drawn, by its code; none while it is asked.
    fonts: RefCell<BTreeMap<&'static str, Option<bool>>>,
    visit: Cell<u32>,
}

/// One key a row, the same as long as it is the same language whatever its method and layout.
fn row_keys(list: &List) -> Vec<String> {
    let mut seen: HashMap<String, usize> = HashMap::new();
    list.rows
        .iter()
        .enumerate()
        .map(|(i, row)| {
            let what = match row.source() {
                Some(source) => source.language.code.clone(),
                None => format!("?{}", list.entry(i)),
            };
            let n = seen.entry(what.clone()).or_default();
            *n += 1;
            format!("{what}#{n}")
        })
        .collect()
}

fn list_of(settings: &Settings) -> List {
    let env = Env::read(settings.language().map(Lang::code));
    List::read(settings.text(KEY), env)
}

pub fn group(ctx: &mut PageCtx, page: &adw::PreferencesPage) -> adw::PreferencesGroup {
    let rows = Rows::new(&tr!("languages-title"), "").ordered();
    rows.group.set_description(Some(&tr!("languages-about")));
    let add = icon_button("list-add-symbolic", &tr!("languages-add"));
    rows.group.set_header_suffix(Some(&add));
    let auto = adw::SwitchRow::new();
    auto.set_title(&tr!("languages-auto"));
    rows.group.add(&auto);
    ctx.rows.insert(KEY, auto.clone().upcast());
    let group = rows.group.clone();
    let this = Rc::new(Page {
        ui: ctx.ui.clone(),
        file: ctx.file.clone(),
        auto,
        add,
        rows,
        list: RefCell::new(list_of(&ctx.file.settings())),
        keys: RefCell::default(),
        taken: RefCell::default(),
        engines: RefCell::new(Engines::Asking),
        probe: RefCell::default(),
        layouts: RefCell::default(),
        fonts: RefCell::default(),
        visit: Cell::default(),
    });
    {
        let this = this.clone();
        ctx.file.listen(move |settings| {
            this.list.replace(list_of(settings));
            this.render();
        });
    }
    {
        let this = this.clone();
        page.connect_map(move |_| this.visited());
    }
    {
        let page = this.clone();
        this.auto.connect_active_notify(move |auto| {
            if !page.file.updating() {
                page.set_automatic(auto.is_active());
            }
        });
    }
    {
        let page = this.clone();
        this.add.connect_clicked(move |_| {
            let page = page.clone();
            glib::spawn_future_local(async move {
                page.add.set_sensitive(false);
                page.add().await;
                page.add.set_sensitive(true);
            });
        });
    }
    group
}

impl Page {
    /// The machine may have changed since the last visit: its engines, layouts and fonts are asked
    /// again.
    fn visited(self: &Rc<Self>) {
        self.visit.set(self.visit.get() + 1);
        let visit = self.visit.get();
        self.fonts.borrow_mut().clear();
        let probe = engines::probe().boxed_local().shared();
        self.probe.replace(Some(probe.clone()));
        let this = self.clone();
        glib::spawn_future_local(async move {
            let engines = probe.await;
            if this.visit.get() == visit {
                this.engines.replace(engines);
                this.file.quietly(|| this.render());
            }
        });
        let this = self.clone();
        glib::spawn_future_local(async move {
            if let Ok(layouts) = gio::spawn_blocking(subline_desktop::xkb::layouts).await {
                this.layouts.replace(Rc::new(layouts));
                this.file.quietly(|| this.render());
            }
        });
        self.file.quietly(|| self.render());
    }

    fn render(self: &Rc<Self>) {
        self.ask_fonts();
        let list = self.list.borrow();
        self.auto.set_active(list.automatic);
        self.auto.set_subtitle(&match list.automatic {
            true => tr!("languages-auto-on"),
            false => tr!("languages-auto-off"),
        });
        let keys = row_keys(&list);
        self.keys.replace(keys.clone());
        let find = |key: &str| keys.iter().position(|k| k == key).unwrap_or(0);
        self.rows.show(
            &keys,
            |key| self.make(key, &list.rows[find(key)]),
            |key, row| self.update(row, &list, find(key)),
        );
    }

    /// Asks after the fonts of languages new to the list, off the main thread.
    fn ask_fonts(self: &Rc<Self>) {
        let list = self.list.borrow();
        let mut fonts = self.fonts.borrow_mut();
        let new: Vec<&'static Language> = list
            .rows
            .iter()
            .filter_map(|r| Some(r.source()?.language))
            .filter(|l| !fonts.contains_key(l.code.as_str()))
            .collect();
        if new.is_empty() {
            return;
        }
        fonts.extend(new.iter().map(|l| (l.code.as_str(), None)));
        let (this, visit) = (self.clone(), self.visit.get());
        glib::spawn_future_local(async move {
            let asked = gio::spawn_blocking(move || {
                let new: BTreeSet<(&str, &str)> = new
                    .iter()
                    .map(|l| (l.code.as_str(), l.sample.as_str()))
                    .collect();
                new.into_iter()
                    .map(|(code, sample)| (code, Some(subline_desktop::fonts::drawable(sample))))
                    .collect::<Vec<_>>()
            });
            let Ok(found) = asked.await else { return };
            if this.visit.get() == visit {
                this.fonts.borrow_mut().extend(found);
                this.file.quietly(|| this.render());
            }
        });
    }

    fn layout_name(&self, xkb: &Xkb) -> String {
        layout_name(&self.layouts.borrow(), xkb)
    }

    fn make(self: &Rc<Self>, key: &str, listed: &Listed) -> LanguageRow {
        let row = adw::ExpanderRow::new();
        row.set_use_markup(false);
        let (up, down, remove) = (
            icon_button("go-up-symbolic", &tr!("languages-up")),
            icon_button("go-down-symbolic", &tr!("languages-down")),
            icon_button("user-trash-symbolic", &tr!("languages-remove")),
        );
        row.add_suffix(&remove);
        for (button, up) in [(&up, true), (&down, false)] {
            let (this, key) = (self.clone(), key.to_owned());
            button.connect_clicked(move |_| {
                if let Some(row) = this.which(&key) {
                    this.change(Change::Move { row, up });
                }
            });
        }
        {
            let (this, key) = (self.clone(), key.to_owned());
            remove.connect_clicked(move |_| this.remove(&key));
        }
        let language = listed.source().map(|s| s.language);
        let methods: Vec<MethodRow> = language
            .filter(|l| !l.methods.is_empty())
            .map(|l| {
                let all = l.methods.iter().copied().map(Some).chain([None]);
                all.map(|method| MethodRow {
                    method,
                    row: adw::ActionRow::new(),
                    check: gtk::CheckButton::new(),
                })
                .collect()
            })
            .unwrap_or_default();
        for other in methods.iter().skip(1) {
            other.check.set_group(Some(&methods[0].check));
        }
        for one in &methods {
            one.row.set_title(&method_label(one.method));
            one.row.set_use_markup(false);
            one.check.set_valign(gtk::Align::Center);
            one.row.add_prefix(&one.check);
            one.row.set_activatable_widget(Some(&one.check));
            row.add_row(&one.row);
            let (this, key, method) = (self.clone(), key.to_owned(), one.method);
            one.check.connect_toggled(move |check| {
                if check.is_active() && !this.file.updating() {
                    this.set_method(&key, method);
                }
            });
        }
        let layout = widgets::nav_row(&tr!("languages-layout"));
        layout.set_use_markup(false);
        layout.set_visible(language.is_some());
        row.add_row(&layout);
        {
            let (this, key) = (self.clone(), key.to_owned());
            layout.connect_activated(move |_| {
                glib::spawn_future_local(this.clone().change_layout(key.clone()));
            });
        }
        let place = adw::ActionRow::new();
        place.set_title(&tr!("languages-place"));
        place.add_suffix(&up);
        place.add_suffix(&down);
        row.add_row(&place);
        let note = adw::ActionRow::new();
        note.set_use_markup(false);
        note.add_css_class("dim-label");
        row.add_row(&note);
        LanguageRow {
            row,
            up,
            down,
            remove,
            methods,
            layout,
            note,
        }
    }

    fn update(&self, row: &LanguageRow, list: &List, i: usize) {
        row.up.set_sensitive(i > 0);
        row.down.set_sensitive(i + 1 < list.rows.len());
        row.remove.set_sensitive(list.can_go(i));
        let listed = &list.rows[i];
        let Some(source) = listed.source() else {
            row.row.set_title(list.entry(i));
            row.row.set_subtitle(&match &listed.came {
                Came::Refused(why) => problem(why),
                Came::Twice | Came::Used { .. } | Came::ByItself(_) => tr!("languages-twice"),
            });
            row.row.set_expanded(false);
            row.row.set_enable_expansion(false);
            return;
        };
        let language = source.language;
        let engines = self.engines.borrow();
        let mut says: Vec<String> = Vec::new();
        let mut notes: Vec<String> = Vec::new();
        // Its own name would be boxes.
        let drawn = self.fonts.borrow().get(language.code.as_str()) != Some(&Some(false));
        let title = if drawn {
            &language.name
        } else {
            name(language)
        };
        if name(language) != title {
            says.push(name(language).to_owned());
        }
        if source.method != language.method {
            says.push(method_label(source.method));
        }
        if model::names_layout(listed) {
            says.push(self.layout_name(&source.layout));
        }
        let chosen = match &listed.came {
            Came::ByItself(_) => {
                says.push(tr!("languages-by-itself"));
                None
            }
            Came::Used { layout, .. } => match layout {
                Written::Chosen => Some(source.layout.clone()),
                Written::Missing(layout) => {
                    says.push(tr!("languages-problem-layout", layout = layout.to_string()));
                    None
                }
                Written::Nothing => None,
            },
            Came::Twice | Came::Refused(_) => None,
        };
        if source.method.and_then(|m| engines.why_not(m)).is_some() {
            says.push(tr!("languages-engine-missing"));
        }
        if !drawn {
            says.push(tr!("languages-no-font", font = model::font(language)));
        }
        if list.needs(i) {
            notes.push(tr!("languages-needed"));
        }
        if !language.reviewed {
            notes.push(tr!("languages-unreviewed"));
        }
        row.row.set_title(title);
        row.row.set_subtitle(&says.join(" · "));
        for one in &row.methods {
            let is = one.method == source.method;
            one.check.set_active(is);
            let why = match one.method.and_then(|m| engines.why_not(m)) {
                Some(why) => Some(no_engine(&why)),
                None if is => None,
                None => list
                    .with(Some(i), language.entry(one.method, chosen.as_ref()))
                    .err()
                    .map(refusal),
            };
            one.row.set_sensitive(is || why.is_none());
            one.row.set_subtitle(&why.unwrap_or_default());
        }
        row.layout.set_subtitle(&self.layout_name(&source.layout));
        row.note.set_title(&notes.join("\n"));
        row.note.set_visible(!notes.is_empty());
    }

    fn at(&self, key: &str) -> Option<usize> {
        self.keys.borrow().iter().position(|k| k == key)
    }

    fn which(&self, key: &str) -> Option<Which> {
        Some(which(&self.list.borrow(), self.at(key)?))
    }

    /// Makes the change on the list as it is now, or says why it cannot be. False when nothing
    /// was done.
    fn change(self: &Rc<Self>, change: Change) -> bool {
        let made = change.on(&self.list.borrow());
        match made {
            Ok(Some(_)) => {
                self.file
                    .change(move |text| change.in_file(text, list_of, refusal));
                return true;
            }
            Ok(None) => {}
            Err(why) => {
                self.ui.toast(&refusal(why));
            }
        }
        self.file.quietly(|| self.render());
        false
    }

    fn change_undoable(self: &Rc<Self>, change: Change, undo: Change, toast: &str) {
        if self.change(change) {
            let this = self.clone();
            self.ui.toast_undo(toast, move || {
                this.change(undo.clone());
            });
        }
    }

    fn set_automatic(self: &Rc<Self>, automatic: bool) {
        if automatic {
            let undo = Change::Unautomatic(self.list.borrow().text.clone());
            self.change_undoable(Change::Automatic, undo, &tr!("languages-auto-back"));
        } else {
            self.change(Change::WriteOut);
        }
    }

    fn remove(self: &Rc<Self>, key: &str) {
        let Some(i) = self.at(key) else { return };
        let (remove, undo, name) = {
            let list = self.list.borrow();
            let name = match list.rows[i].source() {
                Some(source) => name(source.language).to_owned(),
                None => list.entry(i).to_owned(),
            };
            let (remove, undo) = change::remove(&list, i, &mut self.taken.borrow_mut());
            (remove, undo, name)
        };
        self.change_undoable(remove, undo, &tr!("languages-removed", name = name));
    }

    fn set_method(self: &Rc<Self>, key: &str, method: Option<MethodId>) {
        let Some(i) = self.at(key) else { return };
        let row = {
            let list = self.list.borrow();
            if list.rows[i].source().is_none_or(|s| s.method == method) {
                return;
            }
            which(&list, i)
        };
        self.change(Change::Method { row, method });
    }

    async fn change_layout(self: Rc<Self>, key: String) {
        let asked = {
            let list = self.list.borrow();
            let Some(i) = self.at(&key) else { return };
            let Some(source) = list.rows[i].source() else {
                return;
            };
            LayoutAsked {
                row: Some(which(&list, i)),
                language: source.language,
                method: source.method,
                now: Some(chosen_layout(&list.rows[i])),
            }
        };
        self.pick_layout(asked).await;
    }

    async fn pick_layout(self: &Rc<Self>, asked: LayoutAsked) {
        let list = self.list.borrow().clone();
        let layouts = self.layouts.borrow().clone();
        let LayoutAsked {
            language, method, ..
        } = asked;
        let now = asked.now.clone();
        let known = layouts.as_ref().clone();
        let found = gio::spawn_blocking(move || {
            let mut offered = vec![None];
            offered.extend(
                subline_languages::layouts_for(&language.code)
                    .into_iter()
                    .map(Some),
            );
            let own = offered.len();
            // A method can be typed on any keyboard that has Latin letters.
            let others = known
                .iter()
                .filter(|_| method.is_some())
                .map(|l| Xkb::new(&l.name, &l.variant))
                .filter(Xkb::latin)
                .map(Some);
            for other in others {
                if !offered[..own].contains(&other) {
                    offered.push(other);
                }
            }
            let offered: Vec<LayoutOffer> = offered
                .into_iter()
                .map(|xkb| {
                    let change = asked.change(xkb.clone());
                    let refused = change.on(&list).err();
                    LayoutOffer {
                        xkb,
                        change,
                        refused,
                    }
                })
                .collect();
            (offered, own)
        });
        let Ok((offered, own)) = found.await else {
            return;
        };
        let title = |xkb: &Option<Xkb>| match xkb {
            Some(xkb) => layout_name(&layouts, xkb),
            None => tr!("languages-layout-default"),
        };
        let rows = offered
            .iter()
            .map(|LayoutOffer { xkb, refused, .. }| {
                let row = adw::ActionRow::new();
                row.set_use_markup(false);
                row.set_title(&title(xkb));
                let mut says: Vec<String> = Vec::new();
                says.push(match (xkb, method.map(MethodId::reads)) {
                    (Some(xkb), _) => xkb.to_string(),
                    (None, Some(Reads::Text)) => tr!("languages-layout-follows"),
                    (None, Some(Reads::Position) | None) => layout_name(&layouts, &language.layout),
                });
                if Some(xkb) == now.as_ref() {
                    row.add_suffix(&gtk::Image::from_icon_name("object-select-symbolic"));
                } else if let Some(why) = refused {
                    row.set_sensitive(false);
                    says.push(refusal(*why));
                }
                row.set_subtitle(&says.join(" · "));
                row
            })
            .collect();
        let texts = offered
            .iter()
            .map(|LayoutOffer { xkb, .. }| {
                let code = xkb.as_ref().map(Xkb::to_string).unwrap_or_default();
                format!("{} {code}", title(xkb))
            })
            .collect();
        let choice = Choice {
            title: tr!("languages-layout-of", name = name(language)),
            placeholder: match method {
                Some(_) => tr!("languages-layout-find-any"),
                None => tr!("languages-layout-find"),
            },
            rows,
            filter: widgets::words_filter(texts),
            current: offered
                .iter()
                .position(|o| Some(&o.xkb) == now.as_ref())
                .or_else(|| offered.iter().position(|o| o.refused.is_none())),
            sections: Vec::new(),
            found_only_from: Some(own),
        };
        let Some(i) = self.ui.choose(choice).await else {
            return;
        };
        if let Some(offer) = offered.into_iter().nth(i)
            && Some(&offer.xkb) != now.as_ref()
        {
            self.change(offer.change);
        }
    }

    async fn add(self: &Rc<Self>) {
        let probe = self.probe.borrow().clone();
        let engines = match probe {
            Some(probe) => probe.await,
            None => Engines::Asking,
        };
        let list = self.list.borrow().clone();
        let there: BTreeSet<&str> = list
            .rows
            .iter()
            .filter_map(|r| Some(r.source()?.language.code.as_str()))
            .collect();
        let of_list = list.clone();
        let found = gio::spawn_blocking(move || {
            subline_languages::languages()
                .iter()
                .map(|l| (l, of_list.offer(l, &engines)))
                .collect::<Vec<_>>()
        });
        let Ok(mut offers) = found.await else { return };
        offers.sort_by_key(|(l, _)| name(l).to_lowercase());
        let rows = offers
            .iter()
            .map(|(language, offer)| {
                let row = adw::ActionRow::new();
                row.set_use_markup(false);
                row.set_title(&language.name);
                let mut says = vec![name(language).to_owned()];
                match offer {
                    Offer::Add { method } => {
                        if *method != language.method {
                            says.push(method_label(*method));
                        }
                        if there.contains(language.code.as_str()) {
                            says.push(tr!("languages-there"));
                        }
                    }
                    Offer::Layout { .. } => says.push(tr!("languages-there-layout")),
                    Offer::TooMany => says.push(tr!("languages-full")),
                    Offer::NoEngine(why) => says.push(no_engine(why)),
                }
                row.set_sensitive(matches!(offer, Offer::Add { .. } | Offer::Layout { .. }));
                if !language.reviewed {
                    says.push(tr!("languages-unreviewed-short"));
                }
                row.set_subtitle(&says.join(" · "));
                row
            })
            .collect();
        let texts = offers.iter().map(|(l, _)| found_by(l)).collect();
        let choice = Choice {
            title: tr!("languages-add"),
            placeholder: tr!("languages-find"),
            rows,
            filter: widgets::words_filter(texts),
            current: offers
                .iter()
                .position(|(_, o)| matches!(o, Offer::Add { .. } | Offer::Layout { .. })),
            sections: Vec::new(),
            found_only_from: None,
        };
        let Some((language, offer)) = self
            .ui
            .choose(choice)
            .await
            .and_then(|i| offers.into_iter().nth(i))
        else {
            return;
        };
        match offer {
            Offer::Add { method } => {
                self.change(Change::Add {
                    language,
                    method,
                    layout: None,
                });
            }
            Offer::Layout { method } => {
                // The list's own dialog has to be gone before another opens over the page.
                glib::timeout_future(Duration::from_millis(300)).await;
                self.pick_layout(LayoutAsked {
                    row: None,
                    language,
                    method,
                    now: None,
                })
                .await;
            }
            Offer::TooMany | Offer::NoEngine(_) => {}
        }
    }
}

/// A layout to be picked for a row of the list, or for a language to add.
struct LayoutAsked {
    row: Option<Which>,
    language: &'static Language,
    method: Option<MethodId>,
    /// What the row has: a layout, or none for the default.
    now: Option<Option<Xkb>>,
}

impl LayoutAsked {
    fn change(&self, layout: Option<Xkb>) -> Change {
        match &self.row {
            Some(row) => Change::Layout {
                row: row.clone(),
                layout,
            },
            None => Change::Add {
                language: self.language,
                method: self.method,
                layout,
            },
        }
    }
}

struct LayoutOffer {
    xkb: Option<Xkb>,
    change: Change,
    refused: Option<Refusal>,
}

/// As xkeyboard-config describes it, or as xkb writes it where it is not listed.
fn layout_name(layouts: &[Layout], xkb: &Xkb) -> String {
    layouts
        .iter()
        .find(|l| l.name == xkb.layout && l.variant == xkb.variant)
        .map(|l| l.description.clone())
        .filter(|d| !d.is_empty())
        .unwrap_or_else(|| xkb.to_string())
}

/// The row that forgets what the engines learned.
pub fn forget_row(ui: &Ui) -> adw::ActionRow {
    let row = adw::ActionRow::new();
    row.set_title(&tr!("languages-forget"));
    row.set_subtitle(&tr!("languages-forget-about"));
    let button = gtk::Button::with_label(&tr!("languages-forget-button"));
    button.set_valign(gtk::Align::Center);
    button.add_css_class("destructive-action");
    row.add_suffix(&button);
    row.set_activatable_widget(Some(&button));
    let ui = ui.clone();
    button.connect_clicked(move |button| {
        let (ui, button) = (ui.clone(), button.clone());
        glib::spawn_future_local(async move {
            let (heading, body, verb) = (
                tr!("languages-forget-heading"),
                tr!("languages-forget-body"),
                tr!("languages-forget-verb"),
            );
            if !ui.confirm(&heading, &body, &verb).await {
                return;
            }
            button.set_sensitive(false);
            match engines::forget().await {
                Forgot::All => {
                    ui.toast(&tr!("languages-forgot"));
                }
                Forgot::Busy => {
                    ui.toast(&tr!("languages-forget-busy"));
                }
                Forgot::Failed(why) => ui.report(&tr!("languages-forget-failed"), why),
            }
            button.set_sensitive(true);
        });
    });
    row
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_method_has_words() {
        for lang in Lang::ALL {
            subline_i18n::with_lang(lang, || {
                for language in subline_languages::languages() {
                    for method in &language.methods {
                        let label = method_label(Some(*method));
                        assert_ne!(
                            label,
                            method.name(),
                            "{lang:?} {}: `method_label` has no words for the method",
                            language.code
                        );
                    }
                }
            });
        }
    }

    #[test]
    fn a_rows_key_stays_when_its_method_changes() {
        let env = Env {
            language: None,
            locale: None,
            zone: None,
            layouts: Vec::new(),
            exists: |_| true,
        };
        let keys = |text: &str| row_keys(&List::read(text, env.clone()));
        assert_eq!(keys("vi, ko, en"), keys("vi:vni, ko@de, en"));
        assert_eq!(
            keys("vi, xx, vi:vni, en"),
            ["vi#1", "?xx#1", "vi#2", "en#1"]
        );
    }
}
