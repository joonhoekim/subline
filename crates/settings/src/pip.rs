//! 화면 속 화면: the windows that float in a corner, the browsers' by rules of the shell's own
//! and the rest by `[pip] rules`, each an app_id and a title glob, added and taken out here.

use std::{cell::RefCell, rc::Rc};

use adw::{PreferencesPage, prelude::*};
use subline_config::pip::{Rule, builtin};
use subline_i18n::tr;

use crate::{file::Shared, pages::PageCtx, ui::Rows, widgets::icon_button};

/// A rule as a line: what each field matches, `*` for a field left out.
pub fn describe(rule: &Rule) -> (String, String) {
    let field = |f: &Option<String>| match f.as_deref() {
        None => "*".to_owned(),
        Some("") => tr!("pip-empty"),
        Some(s) => s.to_owned(),
    };
    (field(&rule.app_id), field(&rule.title))
}

/// The rule typed in the two fields: an empty field is left out, `""` stands for the empty text.
pub fn typed(app_id: &str, title: &str) -> Option<Rule> {
    let field = |s: &str| match s.trim() {
        "" => None,
        "\"\"" => Some(String::new()),
        s => Some(s.to_owned()),
    };
    let rule = Rule {
        app_id: field(app_id),
        title: field(title),
    };
    (rule.app_id.is_some() || rule.title.is_some()).then_some(rule)
}

/// `rules` with `rule` added at the end, once.
pub fn added(rules: &[Rule], rule: Rule) -> Vec<Rule> {
    let mut rules = rules.to_vec();
    if !rules.contains(&rule) {
        rules.push(rule);
    }
    rules
}

fn key(rule: &Rule) -> String {
    format!("{:?}\u{1f}{:?}", rule.app_id, rule.title)
}

fn line(rule: &Rule) -> String {
    let (app_id, title) = describe(rule);
    tr!("pip-rule", app_id = app_id, title = title)
}

/// The rules of the shell's own, the page's knobs, the rules of one's own, a new rule.
pub fn page(ctx: &mut PageCtx) -> PreferencesPage {
    let page = PreferencesPage::new();
    let [shell, mine, new] = groups(ctx.file);
    page.add(&shell);
    ctx.add_groups(&page);
    page.add(&mine);
    page.add(&new);
    page
}

fn groups(file: &Shared) -> [adw::PreferencesGroup; 3] {
    let shell = adw::PreferencesGroup::new();
    shell.set_title(&tr!("pip-builtins"));
    shell.set_description(Some(&tr!("pip-about")));
    for rule in builtin() {
        let row = adw::ActionRow::new();
        row.set_title(&line(&rule));
        row.set_subtitle(&tr!("pip-builtin"));
        shell.add(&row);
    }

    let rows: Rows = Rows::new(&tr!("pip-mine"), &tr!("pip-none")).ordered();
    rows.group.set_description(Some(&tr!("pip-mine-about")));
    let mine = rows.group.clone();
    let rules: Rc<RefCell<Vec<Rule>>> = Rc::default();
    let rows = Rc::new(rows);
    {
        let (rules, rows, file) = (rules.clone(), rows.clone(), file.clone());
        file.clone().listen(move |settings| {
            rules.replace(settings.pip_rules.clone());
            let list = settings.pip_rules.clone();
            let keys: Vec<String> = list.iter().map(key).collect();
            let make = |k: &str| {
                let rule = list
                    .iter()
                    .find(|r| key(r) == k)
                    .cloned()
                    .unwrap_or_default();
                let row = adw::ActionRow::new();
                row.set_title(&line(&rule));
                let remove = icon_button("list-remove-symbolic", &tr!("pip-remove"));
                let (rules, file) = (rules.clone(), file.clone());
                remove.connect_clicked(move |_| {
                    let left: Vec<Rule> = rules
                        .borrow()
                        .iter()
                        .filter(|r| **r != rule)
                        .cloned()
                        .collect();
                    file.change(move |text| subline_config::pip::edit(text, &left));
                });
                row.add_suffix(&remove);
                row
            };
            rows.show(&keys, make, |_, _| {});
        });
    }

    let app_id = adw::EntryRow::new();
    app_id.set_title(&tr!("pip-app-id"));
    let title = adw::EntryRow::new();
    title.set_title(&tr!("pip-window-title"));
    let add = icon_button("list-add-symbolic", &tr!("pip-add"));
    add.set_valign(gtk::Align::Center);
    title.add_suffix(&add);
    {
        let (app_id, title, file) = (app_id.clone(), title.clone(), file.clone());
        add.connect_clicked(move |_| {
            let Some(rule) = typed(&app_id.text(), &title.text()) else {
                return;
            };
            let all = added(&rules.borrow(), rule);
            file.change(move |text| subline_config::pip::edit(text, &all));
            app_id.set_text("");
            title.set_text("");
        });
    }
    let new = adw::PreferencesGroup::new();
    new.set_title(&tr!("pip-new"));
    new.set_description(Some(&tr!("pip-new-about")));
    new.add(&app_id);
    new.add(&title);
    [shell, mine, new]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_is_typed_is_a_rule() {
        assert_eq!(typed(" mpv ", ""), Some(Rule::new(Some("mpv"), None)));
        assert_eq!(
            typed("\"\"", "Mini*"),
            Some(Rule::new(Some(""), Some("Mini*")))
        );
        assert_eq!(typed("", "  "), None, "nothing typed is no rule");
        let one = added(&[], Rule::new(Some("mpv"), None));
        assert_eq!(added(&one, Rule::new(Some("mpv"), None)), one, "not twice");
    }

    #[test]
    fn a_rule_reads_as_a_line() {
        subline_i18n::with_lang(subline_i18n::Lang::En, || {
            assert_eq!(
                describe(&Rule::new(Some(""), Some("PIP 모드"))),
                (tr!("pip-empty"), "PIP 모드".to_owned())
            );
            assert_eq!(describe(&Rule::new(None, Some("x"))).0, "*");
        });
    }
}
