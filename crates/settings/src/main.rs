//! subline-settings: the settings file as screens. Every knob in subline_config's schema gets a
//! row of its kind on its page; a change is written into the file a moment later, keeping the
//! rest of it, and the compositor picks it up within a second. Changes made to the file
//! elsewhere show here as they happen. Key bindings, cell names and the system settings
//! (Wi-Fi, Bluetooth, sound, power, date and time, the user, language, apps and the dock's
//! pinned apps) have pages of their own.

mod about;
mod about_device;
mod apps;
mod autostart;
mod bluetooth;
mod bus;
mod categories;
mod commands;
mod cursors;
mod datetime;
mod display_page;
mod displays;
mod edges;
mod file;
mod gestures;
mod grid_page;
mod hidden;
mod home_page;
mod i18n;
mod installed;
mod ipc;
mod keyboard;
mod keyboard_backlight;
mod keys;
mod knobs;
mod languages;
mod launchers;
mod locale;
mod looks;
mod mice;
mod osk;
mod pages;
mod passwd;
mod pinned;
mod pip;
mod power;
mod presets;
mod printers;
mod removed;
mod rules;
mod search;
mod shaders;
mod sound;
mod state;
mod system;
mod tiles;
mod tour;
mod tunes;
mod ui;
mod users;
mod widgets;
mod wifi;
mod window;

use adw::prelude::*;
use gtk::{gio, glib};

const APP_ID: &str = "io.github.joonhoekim.SublineSettings";

/// The desktop's font with fontconfig's sans after it. Pango's own fallback from the font alone
/// draws Hangul at the subtitles' smaller size with its top pixel row cut off (GTK 4.22, Adwaita
/// Sans falling back to Pretendard); naming the fallback draws it whole.
fn font_css() -> String {
    let name = gtk::Settings::default()
        .and_then(|s| s.gtk_font_name())
        .unwrap_or_default();
    let family = gtk::pango::FontDescription::from_string(&name)
        .family()
        .map(|f| f.replace(['"', '\\'], ""))
        .filter(|f| !f.is_empty());
    match family {
        Some(family) => format!("window {{ font-family: \"{family}\", sans-serif; }}\n"),
        None => "window { font-family: sans-serif; }\n".into(),
    }
}

const CSS: &str = "
.keycap { font-family: monospace; font-weight: bold; padding: 4px 10px; border-radius: 8px;
          background-color: alpha(currentColor, 0.1); }
button.keycap.mine { background-color: alpha(@accent_bg_color, 0.3); }
.keycap-big { font-family: monospace; font-weight: bold; font-size: 1.6em; }
.capture { min-height: 80px; }
.tag { font-size: smaller; font-weight: bold; padding: 2px 8px; border-radius: 999px;
       background-color: alpha(currentColor, 0.12); }
button.touch { min-width: 40px; min-height: 40px; }
spinbutton > button { min-width: 40px; min-height: 40px; }
.navigation-sidebar > row { min-height: 44px; }
.cursor-card { padding: 12px; }
flowboxchild.card:selected { background-color: alpha(@accent_bg_color, 0.25); outline: 2px solid @accent_bg_color; }
row.found { background-color: alpha(@accent_bg_color, 0.25); }
row.expander:checked row.expander:not(:checked) image.expander-row-arrow { color: inherit; opacity: var(--dim-opacity); }
row.expander:checked row.expander:not(:checked) image.expander-row-arrow:dir(ltr) { -gtk-icon-transform: rotate(0.5turn); }
row.expander:checked row.expander:not(:checked) image.expander-row-arrow:dir(rtl) { -gtk-icon-transform: rotate(-0.5turn); }
";

fn usage() -> String {
    let ids: Vec<&str> = pages::PAGES.iter().map(|p| p.id).collect();
    format!(
        "usage: subline-settings [--help] [--version] [--page NAME [--key KEY]] [--search-index [LANG]]\n\n  --page NAME   open on this page ({}), in the window already open if there is one\n  --key KEY     and pick out this setting's row on it\n  --search-index [LANG]\n                print what the search finds, as JSON, in LANG (en, ko) or the session's language\n\nWithout --page it opens on the page shown last.",
        ids.join(", ")
    )
}

fn main() -> glib::ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let after = |flag: &str| args.iter().position(|a| a == flag).map(|i| args.get(i + 1));
    if args.iter().any(|a| a == "--help" || a == "-h") {
        println!("{}", usage());
        return glib::ExitCode::SUCCESS;
    }
    if args.iter().any(|a| a == "--version") {
        println!("subline-settings {}", env!("CARGO_PKG_VERSION"));
        return glib::ExitCode::SUCCESS;
    }
    if let Some(lang) = after("--search-index") {
        subline_i18n::choose(lang.and_then(|l| subline_i18n::Lang::parse(l)));
        println!(
            "{}",
            serde_json::to_string(&search::entries()).unwrap_or_default()
        );
        return glib::ExitCode::SUCCESS;
    }
    let start = match after("--page") {
        None => None,
        Some(name) => match name.and_then(|n| pages::find(&n.to_lowercase())) {
            Some(i) => Some(i),
            None => {
                eprintln!("{}", usage());
                return glib::ExitCode::FAILURE;
            }
        },
    };
    let key: Option<&'static str> = after("--key")
        .flatten()
        .and_then(|k| subline_config::Knob::get(k))
        .map(|k| k.key);

    let context = glib::MainContext::default();
    let bus = context
        .block_on(zbus::Connection::system())
        .inspect_err(|err| eprintln!("subline-settings: system bus: {err}"))
        .ok();
    let app = adw::Application::builder().application_id(APP_ID).build();
    app.connect_startup(|app| {
        let css = gtk::CssProvider::new();
        css.load_from_string(&format!("{CSS}{}", font_css()));
        if let Some(display) = gtk::gdk::Display::default() {
            gtk::style_context_add_provider_for_display(
                &display,
                &css,
                gtk::STYLE_PROVIDER_PRIORITY_APPLICATION,
            );
        }
        let quit = gio::ActionEntry::builder("quit")
            .activate(|app: &adw::Application, _, _| app.quit())
            .build();
        app.add_action_entries([quit]);
        app.set_accels_for_action("app.quit", &["<Ctrl>q"]);
        app.set_accels_for_action("window.close", &["<Ctrl>w"]);
    });
    let window = window::Slot::default();
    {
        let bus = bus.clone();
        let window = window.clone();
        app.connect_activate(move |app| {
            if let Some(w) = app.active_window() {
                w.present();
                return;
            }
            window::Window::build(app, bus.clone(), start, key, &window);
        });
    }
    // Asked for a page while a window is open, the open one goes there: "page" or "page\tkey".
    {
        let window = window.clone();
        let show = gio::ActionEntry::builder("show")
            .parameter_type(Some(glib::VariantTy::STRING))
            .activate(move |app: &adw::Application, _, param| {
                let Some(asked) = param.and_then(|p| p.str()) else {
                    return;
                };
                let (page, key) = asked
                    .split_once('\t')
                    .map_or((asked, None), |(p, k)| (p, Some(k)));
                let Some(page) = pages::find(page) else {
                    return;
                };
                if let Some(w) = window.borrow().as_ref() {
                    w.open(page, key);
                }
                if let Some(w) = app.active_window() {
                    w.present();
                }
            })
            .build();
        app.add_action_entries([show]);
    }
    if let Some(page) = start
        && app.register(None::<&gio::Cancellable>).is_ok()
        && app.is_remote()
    {
        let asked = match key {
            Some(key) => format!("{}\t{key}", pages::PAGES[page].id),
            None => pages::PAGES[page].id.to_owned(),
        };
        app.activate_action("show", Some(&asked.to_variant()));
        return glib::ExitCode::SUCCESS;
    }
    let code = app.run_with_args::<&str>(&[]);
    if let Some(w) = window.borrow().as_ref() {
        w.flush();
    }
    if let Some(bus) = &bus {
        context.block_on(bluetooth::shutdown(bus));
    }
    code
}
