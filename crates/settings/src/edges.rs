//! The edges page: what a swipe in from each of the twelve edge zones does, picked from a list
//! in parts with a search over all of it, then the page's knobs.

use std::rc::Rc;

use adw::prelude::*;
use gtk::glib;
use subline_config::{ACTIONS, ActionGroup, Kind, Knob, Value, bind::Bound};
use subline_i18n::tr;

use crate::{
    file::Shared,
    installed,
    pages::{Group, PageCtx},
    ui::{Choice, Ui},
    widgets,
};

/// The actions whose pull follows the finger from an edge; the rest are done once.
const FOLLOW: [&str; 5] = ["overview", "notifications", "control-center", "home", "toggle-keyboard"];

/// The command an installed app starts with, its field codes left out.
fn command_of(app: &gtk::gio::AppInfo) -> Option<String> {
    let line = app.commandline()?;
    let words: Vec<&str> = line.to_str()?.split_whitespace().filter(|word| !word.starts_with('%')).collect();
    (!words.is_empty()).then(|| words.join(" "))
}

/// What a zone bound to `value` is said to do.
fn label(value: &str, apps: &[installed::App]) -> String {
    match Bound::parse(value) {
        Some(Bound::Unbind) => tr!("choice-none"),
        Some(Bound::Spawn(command)) => match apps.iter().find(|a| command_of(&a.info).as_deref() == Some(command.as_str())) {
            Some(app) => tr!("edge-app", name = app.info.display_name().to_string()),
            None => tr!("edge-run", command = command),
        },
        _ => crate::keys::action_label(value),
    }
}

/// What a row of the list stands for.
enum Pick {
    Value(String),
    /// On to the list of apps.
    App,
    /// On to a command typed in.
    Command,
}

/// The list a zone's action is picked from: nothing, opening something, the shell's actions in
/// their groups, and, for a search only, every installed app.
fn picks(apps: &[installed::App]) -> (Vec<Pick>, Choice) {
    let mut picks = Vec::new();
    let (mut rows, mut sections, mut texts) = (Vec::new(), Vec::new(), Vec::new());
    let mut add = |pick: Pick, title: String, subtitle: Option<String>, section: String, icon: Option<gtk::Widget>| {
        let row = adw::ActionRow::new();
        row.set_use_markup(false);
        row.set_title(&title);
        if let Some(subtitle) = &subtitle {
            row.set_subtitle(subtitle);
        }
        if let Some(icon) = icon {
            row.add_prefix(&icon);
        }
        if matches!(pick, Pick::App | Pick::Command) {
            row.add_suffix(&gtk::Image::from_icon_name("go-next-symbolic"));
        }
        texts.push(format!("{title} {section} {}", match &pick {
            Pick::Value(value) => value.as_str(),
            _ => "",
        }));
        picks.push(pick);
        rows.push(row);
        sections.push(section);
    };
    add(Pick::Value("none".into()), tr!("choice-none"), Some(tr!("edge-none-about")), String::new(), None);
    let open = tr!("edge-group-open");
    add(Pick::App, tr!("edge-pick-app"), None, open.clone(), None);
    add(Pick::Command, tr!("edge-pick-command"), None, open, None);
    for group in ActionGroup::ALL {
        for action in ACTIONS.iter().filter(|a| a.group == group) {
            let follows = FOLLOW.contains(&action.name).then(|| tr!("edge-follows"));
            add(Pick::Value(action.name.to_owned()), action.label(), follows, group.label(), None);
        }
    }
    let browsed = 3 + ACTIONS.len();
    for app in apps {
        let Some(command) = command_of(&app.info) else { continue };
        let icon = widgets::app_icon(app.info.icon().as_ref(), None);
        add(Pick::Value(format!("spawn:{command}")), tr!("edge-app", name = app.info.display_name().to_string()), None, tr!("edge-group-apps"), Some(icon.upcast()));
    }
    debug_assert!(picks.len() >= browsed && matches!(picks.get(browsed - 1), Some(Pick::Value(v)) if !v.starts_with("spawn:")));
    let choice = Choice {
        title: String::new(),
        placeholder: tr!("edge-find"),
        rows,
        filter: widgets::fuzzy_filter(texts),
        current: None,
        sections,
        found_only_from: Some(browsed),
    };
    (picks, choice)
}

/// A command typed in, or none when put away.
async fn ask_command(ui: &Ui, was: &str) -> Option<String> {
    let dialog = ui.dialog(&tr!("edge-pick-command"), &tr!("edge-command-about"));
    let entry = gtk::Entry::new();
    entry.set_text(was);
    entry.set_activates_default(true);
    dialog.set_extra_child(Some(&entry));
    dialog.add_responses(&[("cancel", &tr!("ui-cancel")), ("set", &tr!("edge-command-set"))]);
    dialog.set_response_appearance("set", adw::ResponseAppearance::Suggested);
    dialog.set_default_response(Some("set"));
    dialog.set_close_response("cancel");
    let answer = dialog.choose_future(Some(&ui.window)).await;
    let command = entry.text().trim().to_owned();
    (answer == "set" && !command.is_empty()).then_some(command)
}

/// Asks what the zone of `knob` is to do and writes it.
async fn pick(ui: Ui, file: Shared, knob: &'static Knob) {
    let apps = installed::list();
    let now = file.settings().text(knob.key).to_owned();
    let (picks, mut choice) = picks(&apps);
    choice.title = knob.title();
    choice.current = match Bound::parse(&now) {
        Some(Bound::Spawn(_)) if !apps.iter().any(|a| command_of(&a.info).is_some_and(|c| now == format!("spawn:{c}"))) => picks.iter().position(|p| matches!(p, Pick::Command)),
        Some(Bound::Spawn(_)) => picks.iter().position(|p| matches!(p, Pick::App)),
        _ => picks.iter().position(|p| matches!(p, Pick::Value(v) if *v == now)),
    };
    let Some(picked) = ui.choose(choice).await.and_then(|i| picks.get(i)) else { return };
    let value = match picked {
        Pick::Value(value) => Some(value.clone()),
        Pick::App => {
            let listed: Vec<&installed::App> = apps.iter().filter(|a| command_of(&a.info).is_some()).collect();
            let choice = installed::choice(tr!("edge-pick-app"), listed.iter().map(|a| &a.info));
            ui.choose(choice).await.and_then(|i| listed.get(i)).and_then(|a| command_of(&a.info)).map(|c| format!("spawn:{c}"))
        }
        Pick::Command => ask_command(&ui, now.strip_prefix("spawn:").unwrap_or_default()).await.map(|c| format!("spawn:{c}")),
    };
    if let Some(value) = value.filter(|v| *v != now) {
        file.set(knob.key, Some(Value::Text(subline_config::intern(&value))));
    }
}

/// One zone: its name, what it does now, and a tap to pick something else.
fn row(ui: &Ui, file: &Shared, knob: &'static Knob) -> adw::ActionRow {
    let row = adw::ActionRow::new();
    row.set_title(&knob.title());
    row.set_activatable(true);
    let Value::Text(default) = knob.default else { unreachable!("the zones' knobs are text") };
    let reset = widgets::icon_button("edit-undo-symbolic", &tr!("knob-reset", value = label(default, &[])));
    let shown = gtk::Label::new(None);
    shown.add_css_class("dim-label");
    shown.set_ellipsize(gtk::pango::EllipsizeMode::End);
    shown.set_max_width_chars(28);
    row.add_suffix(&reset);
    row.add_suffix(&shown);
    row.add_suffix(&gtk::Image::from_icon_name("go-next-symbolic"));
    {
        let file = file.clone();
        reset.connect_clicked(move |_| file.set(knob.key, None));
    }
    {
        let (ui, file) = (ui.clone(), file.clone());
        row.connect_activated(move |_| {
            glib::spawn_future_local(pick(ui.clone(), file.clone(), knob));
        });
    }
    {
        // The apps are listed once: a name read from the file as it changes costs no scan of them.
        let apps = Rc::new(installed::list());
        file.listen(move |settings| {
            let value = settings.text(knob.key);
            shown.set_text(&label(value, &apps));
            reset.set_visible(Value::Text(value) != knob.default);
        });
    }
    row
}

/// Whether the group is the zones' actions, not knobs set in place.
fn is_zones(group: &Group) -> bool {
    group.keys.iter().all(|key| key.starts_with("edges.") && Knob::get(key).is_some_and(|k| matches!(k.kind, Kind::Text)))
}

pub fn page(ctx: &mut PageCtx) -> adw::PreferencesPage {
    let page = adw::PreferencesPage::new();
    for group in ctx.page.groups {
        if !is_zones(group) {
            let g = ctx.group(group);
            // The boundaries say the same of each edge: once over the group, not under every row.
            let boundaries: Vec<&&str> = group.keys.iter().filter(|key| key.starts_with("edges.")).collect();
            if !boundaries.is_empty() {
                g.set_description(Some(&tr!("gesture-edge-zones-about")));
            }
            for key in boundaries {
                if let Some(row) = ctx.rows.get(*key) {
                    row.set_subtitle("");
                }
            }
            page.add(&g);
            continue;
        }
        let g = adw::PreferencesGroup::new();
        g.set_title(&(group.title)());
        g.set_description(Some(&tr!("gesture-edge-actions-about")));
        for key in group.keys {
            let knob = Knob::get(key).expect("pages name knobs");
            let row = row(ctx.ui, ctx.file, knob);
            g.add(&row);
            ctx.rows.insert(knob.key, row);
        }
        page.add(&g);
    }
    page
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_a_zone_does_is_said_in_words() {
        subline_i18n::with_lang(subline_i18n::Lang::En, || {
            assert_eq!(label("none", &[]), "None");
            assert_eq!(label("overview", &[]), "Overview");
            assert_eq!(label("spawn:thunar ~", &[]), "Run: thunar ~");
        });
    }

    #[test]
    fn the_zones_group_is_told_from_the_knobs() {
        let page = crate::pages::PAGES.iter().find(|p| p.id == "edges").unwrap();
        assert_eq!(page.groups.iter().filter(|g| is_zones(g)).count(), 1);
        assert!(FOLLOW.iter().all(|name| subline_config::Action::get(name).is_some()));
    }
}
