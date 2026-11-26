//! 언어와 지역: the system's language and formats, from systemd's localed. subline's session
//! takes its locale from there (PAM reads /etc/default/locale at login), so it is the one
//! that counts, for every user and the login screen alike, from the next login.

use std::{collections::BTreeMap, process::Command, rc::Rc, time::Duration};

use adw::prelude::*;
use gtk::{gio, glib};
use subline_i18n::tr;

use crate::{
    bus,
    pages::PageCtx,
    system::{self, System, SystemPage},
    ui::Choice,
    widgets,
};

const LOCALE: &str = "org.freedesktop.locale1";
const LOCALE_PATH: &str = "/org/freedesktop/locale1";
/// What "형식" sets: how dates, numbers, money, units and paper look.
const FORMATS: &[&str] = &[
    "LC_TIME",
    "LC_NUMERIC",
    "LC_MONETARY",
    "LC_MEASUREMENT",
    "LC_PAPER",
];

/// Languages by their own names.
const LANGUAGES: &[(&str, &str)] = &[
    ("ko", "한국어"),
    ("en", "English"),
    ("ja", "日本語"),
    ("zh", "中文"),
    ("de", "Deutsch"),
    ("fr", "Français"),
    ("es", "Español"),
    ("it", "Italiano"),
    ("pt", "Português"),
    ("ru", "Русский"),
    ("uk", "Українська"),
    ("pl", "Polski"),
    ("nl", "Nederlands"),
    ("sv", "Svenska"),
    ("nb", "Norsk bokmål"),
    ("nn", "Norsk nynorsk"),
    ("da", "Dansk"),
    ("fi", "Suomi"),
    ("cs", "Čeština"),
    ("sk", "Slovenčina"),
    ("hu", "Magyar"),
    ("ro", "Română"),
    ("bg", "Български"),
    ("el", "Ελληνικά"),
    ("tr", "Türkçe"),
    ("he", "עברית"),
    ("ar", "العربية"),
    ("th", "ไทย"),
    ("vi", "Tiếng Việt"),
    ("id", "Bahasa Indonesia"),
    ("ms", "Bahasa Melayu"),
    ("hi", "हिन्दी"),
    ("ca", "Català"),
    ("hr", "Hrvatski"),
    ("sl", "Slovenščina"),
    ("lt", "Lietuvių"),
    ("lv", "Latviešu"),
    ("et", "Eesti"),
    ("is", "Íslenska"),
    ("ga", "Gaeilge"),
    ("eu", "Euskara"),
    ("gl", "Galego"),
];

/// Korean names to find languages by.
const KOREAN: &[(&str, &str)] = &[
    ("ko", "한국어"),
    ("en", "영어"),
    ("ja", "일본어"),
    ("zh", "중국어"),
    ("de", "독일어"),
    ("fr", "프랑스어"),
    ("es", "스페인어"),
    ("it", "이탈리아어"),
    ("pt", "포르투갈어"),
    ("ru", "러시아어"),
    ("vi", "베트남어"),
    ("th", "태국어"),
];

/// "ko_KR.UTF-8" → "한국어 (KR)", "C.UTF-8" → "C.UTF-8".
pub fn title(locale: &str) -> String {
    let base = locale.split(['.', '@']).next().unwrap_or(locale);
    let (lang, territory) = base.split_once('_').unwrap_or((base, ""));
    match LANGUAGES.iter().find(|(c, _)| *c == lang) {
        Some((_, name)) if territory.is_empty() => name.to_string(),
        Some((_, name)) => format!("{name} ({territory})"),
        None => locale.to_owned(),
    }
}

fn words(locale: &str) -> String {
    let lang = locale.split(['_', '.', '@']).next().unwrap_or_default();
    let korean = KOREAN
        .iter()
        .find(|(c, _)| *c == lang)
        .map_or("", |(_, w)| w);
    format!("{locale} {} {korean}", title(locale)).to_lowercase()
}

/// `NAME=value` pairs.
pub fn vars(list: &[String]) -> BTreeMap<String, String> {
    list.iter()
        .filter_map(|l| l.split_once('='))
        .map(|(k, v)| (k.to_owned(), v.to_owned()))
        .collect()
}

/// The list to give SetLocale, which replaces all of it: LANG set to `lang`, and the formats
/// set to `formats` or, for `Some(None)`, left to follow LANG.
pub fn with(current: &[String], lang: Option<&str>, formats: Option<Option<&str>>) -> Vec<String> {
    let mut v = vars(current);
    if let Some(lang) = lang {
        v.insert("LANG".into(), lang.into());
    }
    match formats {
        Some(Some(f)) => FORMATS.iter().for_each(|k| {
            v.insert(k.to_string(), f.into());
        }),
        Some(None) => FORMATS.iter().for_each(|k| {
            v.remove(*k);
        }),
        None => {}
    }
    if let Some(lang) = v.get("LANG").cloned() {
        v.retain(|k, value| k == "LANG" || *value != lang);
    }
    v.into_iter().map(|(k, v)| format!("{k}={v}")).collect()
}

/// The locales installed, as `localectl list-locales` lists them.
fn installed() -> Vec<String> {
    Command::new("localectl")
        .arg("list-locales")
        .output()
        .ok()
        .filter(|o| o.status.success())
        .map(|o| {
            String::from_utf8_lossy(&o.stdout)
                .lines()
                .map(str::trim)
                .filter(|l| !l.is_empty())
                .map(str::to_owned)
                .collect()
        })
        .unwrap_or_default()
}

struct Page {
    sys: System,
    lang: adw::ActionRow,
    formats: adw::ActionRow,
    current: std::cell::RefCell<Vec<String>>,
}

pub fn page(ctx: &mut PageCtx) -> adw::PreferencesPage {
    let page = system::page(ctx.ui, build);
    ctx.add_groups(&page);
    page
}

fn build(sys: System) -> Rc<Page> {
    let page = sys.page.clone();
    let group = adw::PreferencesGroup::new();
    group.set_title(&tr!("language-system"));
    group.set_description(Some(&tr!("language-system-about")));
    let row = |title: String| {
        let row = widgets::nav_row(&title);
        group.add(&row);
        row
    };
    let lang = row(tr!("language-language"));
    let formats = row(tr!("language-formats"));
    page.add(&group);
    let this = Rc::new(Page {
        sys,
        lang,
        formats,
        current: Default::default(),
    });
    {
        let weak = Rc::downgrade(&this);
        this.lang.connect_activated(move |_| {
            if let Some(this) = weak.upgrade() {
                this.pick(false);
            }
        });
    }
    {
        let weak = Rc::downgrade(&this);
        this.formats.connect_activated(move |_| {
            if let Some(this) = weak.upgrade() {
                this.pick(true);
            }
        });
    }
    this
}

impl SystemPage for Page {
    const SENDERS: &'static [&'static str] = &[LOCALE];
    const DELAY: Duration = Duration::from_millis(200);

    fn system(&self) -> &System {
        &self.sys
    }

    async fn refresh(self: Rc<Self>) {
        let list: Vec<String> = match bus::props(&self.sys.bus, LOCALE, LOCALE_PATH, LOCALE).await {
            Ok(p) => bus::get(&p, "Locale").unwrap_or_default(),
            Err(err) => {
                eprintln!("subline-settings: localed: {err}");
                self.lang.set_subtitle(&tr!("language-no-service"));
                return;
            }
        };
        let v = vars(&list);
        let lang = v.get("LANG").cloned().unwrap_or_else(|| "C".into());
        self.lang.set_subtitle(&glib::markup_escape_text(&format!(
            "{} · {lang}",
            title(&lang)
        )));
        self.formats
            .set_subtitle(&glib::markup_escape_text(&match v.get("LC_TIME") {
                Some(f) if *f != lang => format!("{} · {f}", title(f)),
                _ => tr!("language-same"),
            }));
        self.current.replace(list);
    }
}

impl Page {
    fn pick(self: Rc<Self>, formats: bool) {
        glib::spawn_future_local(async move {
            let mut locales = gio::spawn_blocking(installed).await.unwrap_or_default();
            if locales.is_empty() {
                self.sys.ui.toast(&tr!("language-list-failed"));
                return;
            }
            locales.sort_by_key(|l| (title(l) == *l, title(l), l.clone()));
            let current = self.current.borrow().clone();
            let v = vars(&current);
            let lang = v.get("LANG").cloned();
            let chosen = if formats {
                v.get("LC_TIME")
                    .cloned()
                    .filter(|f| Some(f) != lang.as_ref())
            } else {
                lang.clone()
            };
            let mut items: Vec<Option<String>> = locales.into_iter().map(Some).collect();
            if formats {
                items.insert(0, None);
            }
            let rows = items
                .iter()
                .map(|item| {
                    let row = adw::ActionRow::new();
                    row.set_use_markup(false);
                    match item {
                        Some(l) => {
                            row.set_title(&title(l));
                            row.set_subtitle(l);
                        }
                        None => row.set_title(&tr!("language-same")),
                    }
                    if *item == chosen {
                        row.add_suffix(&gtk::Image::from_icon_name("object-select-symbolic"));
                    }
                    row
                })
                .collect();
            let found: Vec<String> = items
                .iter()
                .map(|i| {
                    i.as_deref()
                        .map(words)
                        .unwrap_or_else(|| tr!("language-same").to_lowercase())
                })
                .collect();
            let choice = Choice {
                title: if formats {
                    tr!("language-formats")
                } else {
                    tr!("language-language")
                },
                placeholder: tr!("language-search"),
                rows,
                filter: widgets::words_filter(found),
                current: items.iter().position(|i| *i == chosen),
                sections: Vec::new(),
                found_only_from: None,
            };
            let Some(item) = self
                .sys
                .ui
                .choose(choice)
                .await
                .and_then(|i| items.get(i).cloned())
            else {
                return;
            };
            if item == chosen {
                return;
            }
            let list = if formats {
                with(&current, None, Some(item.as_deref()))
            } else {
                with(&current, item.as_deref(), None)
            };
            if let Err(err) = bus::call_auth(
                &self.sys.bus,
                LOCALE,
                LOCALE_PATH,
                LOCALE,
                "SetLocale",
                &(list, true),
            )
            .await
            {
                self.sys
                    .ui
                    .report(&tr!("language-failed"), bus::error_name(&err));
            } else {
                self.sys.ui.toast(&tr!("language-next-login"));
            }
            self.sys.kick();
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn s(list: &[&str]) -> Vec<String> {
        list.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn titles() {
        assert_eq!(title("ko_KR.UTF-8"), "한국어 (KR)");
        assert_eq!(title("en_US.UTF-8"), "English (US)");
        assert_eq!(title("C.UTF-8"), "C.UTF-8");
        assert_eq!(title("sr_RS@latin"), "sr_RS@latin");
        assert!(words("ja_JP.UTF-8").contains("일본어"));
    }

    #[test]
    fn locale_lists() {
        let now = s(&["LANG=en_US.UTF-8"]);
        assert_eq!(
            with(&now, Some("ko_KR.UTF-8"), None),
            s(&["LANG=ko_KR.UTF-8"])
        );
        let formats = with(&now, None, Some(Some("ko_KR.UTF-8")));
        assert_eq!(
            formats,
            s(&[
                "LANG=en_US.UTF-8",
                "LC_MEASUREMENT=ko_KR.UTF-8",
                "LC_MONETARY=ko_KR.UTF-8",
                "LC_NUMERIC=ko_KR.UTF-8",
                "LC_PAPER=ko_KR.UTF-8",
                "LC_TIME=ko_KR.UTF-8"
            ])
        );
        assert_eq!(with(&formats, None, Some(None)), now);
        assert_eq!(
            with(&formats, Some("ko_KR.UTF-8"), None),
            s(&["LANG=ko_KR.UTF-8"]),
            "formats equal to the language go"
        );
        let other = s(&["LANG=en_US.UTF-8", "LC_COLLATE=C.UTF-8"]);
        assert_eq!(
            with(&other, Some("de_DE.UTF-8"), None),
            s(&["LANG=de_DE.UTF-8", "LC_COLLATE=C.UTF-8"]),
            "others stay"
        );
    }
}
