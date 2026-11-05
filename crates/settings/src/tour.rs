//! 둘러보기: the tour's chapters, those done checked, each started from here or opened to its
//! steps (those of the workspace mode set), each of those started alone; the tour itself runs on
//! the shell (`subline-tutorial`, the compositor's card).

use adw::{PreferencesPage, prelude::*};
use subline_i18n::tr;
use subline_ipc::{Request, TutorialCommand};
use subline_tutorial::{Progress, chapters};

use crate::{ipc, pages::PageCtx, ui::Ui};

fn start(ui: &Ui, chapter: Option<String>) {
    let ui = ui.clone();
    glib::spawn_future_local(async move {
        if let Err(err) = ipc::ask_async(Request::Tutorial(TutorialCommand::Start(chapter))).await {
            ui.toast(&tr!("tour-failed", err = err));
        }
    });
}

/// Going on from the first chapter not done; the chapters; the knob.
pub fn page(ctx: &mut PageCtx) -> PreferencesPage {
    let page = PreferencesPage::new();
    let progress = Progress::load(&Progress::path()).unwrap_or_default();
    let grid = ctx.file.settings().choice("workspaces.mode") == "grid";

    let top = adw::PreferencesGroup::new();
    top.set_description(Some(&tr!("tour-about")));
    let row = adw::ActionRow::new();
    row.set_title(&tr!("tour-go-on"));
    let (c, st) = progress.next_place(grid);
    let (done, all) = progress.count(grid);
    row.set_subtitle(&format!("{} · {} ({done}/{all})", chapters()[c].title(), chapters()[c].steps[st].text().chars().take(40).collect::<String>()));
    let button = gtk::Button::with_label(&tr!("tour-start"));
    button.add_css_class("suggested-action");
    button.set_valign(gtk::Align::Center);
    row.add_suffix(&button);
    row.set_activatable_widget(Some(&button));
    {
        let ui = ctx.ui.clone();
        button.connect_clicked(move |_| start(&ui, None));
    }
    top.add(&row);
    page.add(&top);

    let list = adw::PreferencesGroup::new();
    list.set_title(&tr!("tour-chapters"));
    for (i, chapter) in chapters().iter().enumerate() {
        let row = adw::ExpanderRow::new();
        row.set_title(&format!("{}. {}", i + 1, chapter.title()));
        if progress.chapter_done(chapter, grid) {
            row.add_prefix(&gtk::Image::from_icon_name("object-select-symbolic"));
        }
        let button = gtk::Button::with_label(&tr!("tour-start"));
        button.set_valign(gtk::Align::Center);
        row.add_suffix(&button);
        let (ui, id) = (ctx.ui.clone(), chapter.id.clone());
        button.connect_clicked(move |_| start(&ui, Some(id.clone())));
        // Each step alone, to look at or go on from.
        for (n, step) in chapter.steps.iter().filter(|s| s.applies(grid)).enumerate() {
            let line = adw::ActionRow::new();
            line.set_title(&format!("{}.{} {}", i + 1, n + 1, step.text()));
            if step.read {
                line.set_subtitle(&tr!("tour-read"));
            }
            if progress.has(&chapter.id, &step.id) {
                line.add_prefix(&gtk::Image::from_icon_name("object-select-symbolic"));
            }
            let button = gtk::Button::with_label(&tr!("tour-from-here"));
            button.set_valign(gtk::Align::Center);
            line.add_suffix(&button);
            line.set_activatable_widget(Some(&button));
            let (ui, id) = (ctx.ui.clone(), format!("{}.{}", chapter.id, step.id));
            button.connect_clicked(move |_| start(&ui, Some(id.clone())));
            row.add_row(&line);
        }
        list.add(&row);
    }
    page.add(&list);
    ctx.add_groups(&page);
    page
}
