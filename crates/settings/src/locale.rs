//! 언어와 지역: the system's language and formats, from systemd's localed. subline's session
//! takes its locale from there (PAM reads /etc/default/locale at login), so it is the one
//! that counts, for every user and the login screen alike, from the next login.

use std::{collections::BTreeMap, process::Command, rc::Rc, time::Duration};

use adw::prelude::*;
use gtk::{gio, glib};
use zbus::Connection;

use crate::{
    bus,
    ui::{Choice, Ui},
};

const LOCALE: &str = "org.freedesktop.locale1";
const LOCALE_PATH: &str = "/org/freedesktop/locale1";
/// What "형식" sets: how dates, numbers, money, units and paper look.
const FORMATS: &[&str] = &["LC_TIME", "LC_NUMERIC", "LC_MONETARY", "LC_MEASUREMENT", "LC_PAPER"];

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
    let korean = KOREAN.iter().find(|(c, _)| *c == lang).map_or("", |(_, w)| w);
    format!("{locale} {} {korean}", title(locale)).to_lowercase()
}

/// `NAME=value` pairs.
pub fn vars(list: &[String]) -> BTreeMap<String, String> {
    list.iter().filter_map(|l| l.split_once('=')).map(|(k, v)| (k.to_owned(), v.to_owned())).collect()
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
        .map(|o| String::from_utf8_lossy(&o.stdout).lines().map(str::trim).filter(|l| !l.is_empty()).map(str::to_owned).collect())
        .unwrap_or_default()
}

struct Page {
    ui: Ui,
    bus: Connection,
    lang: adw::ActionRow,
    formats: adw::ActionRow,
    current: std::cell::RefCell<Vec<String>>,
}

pub fn page(ui: &Ui) -> adw::PreferencesPage {
    let page = adw::PreferencesPage::new();
    let Some(bus) = ui.bus.clone() else {
        let group = adw::PreferencesGroup::new();
        let row = adw::ActionRow::new();
        row.set_title("시스템 버스에 닿지 못했다");
        group.add(&row);
        page.add(&group);
        return page;
    };
    let group = adw::PreferencesGroup::new();
    group.set_title("시스템");
    group.set_description(Some("모든 사용자와 로그인 화면에 적용되고, 다음 로그인부터 보인다."));
    let row = |title: &str| {
        let row = adw::ActionRow::new();
        row.set_title(title);
        row.add_suffix(&gtk::Image::from_icon_name("go-next-symbolic"));
        row.set_activatable(true);
        group.add(&row);
        row
    };
    let lang = row("언어");
    let formats = row("형식");
    page.add(&group);
    let this = Rc::new(Page { ui: ui.clone(), bus: bus.clone(), lang, formats, current: Default::default() });
    {
        let me = this.clone();
        this.lang.connect_activated(move |_| me.clone().pick(false));
    }
    {
        let me = this.clone();
        this.formats.connect_activated(move |_| me.clone().pick(true));
    }
    let me = this.clone();
    bus::watch(&bus, &[LOCALE], &page, Duration::from_millis(200), move || {
        let me = me.clone();
        async move { me.refresh().await }
    });
    page
}

impl Page {
    async fn refresh(&self) {
        let list: Vec<String> = match bus::props(&self.bus, LOCALE, LOCALE_PATH, LOCALE).await {
            Ok(p) => bus::get(&p, "Locale").unwrap_or_default(),
            Err(err) => {
                eprintln!("subline-settings: localed: {err}");
                self.lang.set_subtitle("localed에 닿지 못했다");
                return;
            }
        };
        let v = vars(&list);
        let lang = v.get("LANG").cloned().unwrap_or_else(|| "C".into());
        self.lang.set_subtitle(&glib::markup_escape_text(&format!("{} · {lang}", title(&lang))));
        self.formats.set_subtitle(&glib::markup_escape_text(&match v.get("LC_TIME") {
            Some(f) if *f != lang => format!("{} · {f}", title(f)),
            _ => "언어와 같게".to_owned(),
        }));
        self.current.replace(list);
    }

    fn pick(self: Rc<Self>, formats: bool) {
        glib::spawn_future_local(async move {
            let mut locales = gio::spawn_blocking(installed).await.unwrap_or_default();
            if locales.is_empty() {
                self.ui.toast("설치된 로케일 목록을 읽지 못했다");
                return;
            }
            locales.sort_by_key(|l| (title(l) == *l, title(l), l.clone()));
            let current = self.current.borrow().clone();
            let v = vars(&current);
            let lang = v.get("LANG").cloned();
            let chosen = if formats { v.get("LC_TIME").cloned().filter(|f| Some(f) != lang.as_ref()) } else { lang.clone() };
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
                        None => row.set_title("언어와 같게"),
                    }
                    if *item == chosen {
                        row.add_suffix(&gtk::Image::from_icon_name("object-select-symbolic"));
                    }
                    row
                })
                .collect();
            let found: Vec<String> = items.iter().map(|i| i.as_deref().map(words).unwrap_or_else(|| "언어와 같게".into())).collect();
            let choice = Choice {
                title: if formats { "형식" } else { "언어" },
                placeholder: "언어나 나라 찾기",
                rows,
                filter: Box::new(move |query| {
                    let q: Vec<String> = query.split_whitespace().map(str::to_lowercase).collect();
                    found.iter().enumerate().filter(|(_, f)| q.iter().all(|w| f.contains(w.as_str()))).map(|(i, _)| i).collect()
                }),
                current: items.iter().position(|i| *i == chosen),
            };
            let Some(item) = self.ui.choose(choice).await.and_then(|i| items.get(i).cloned()) else { return };
            if item == chosen {
                return;
            }
            let list = if formats { with(&current, None, Some(item.as_deref())) } else { with(&current, item.as_deref(), None) };
            if let Err(err) = bus::call_auth(&self.bus, LOCALE, LOCALE_PATH, LOCALE, "SetLocale", &(list, true)).await {
                self.ui.toast(&format!("바꾸지 못했다: {}", bus::error_name(&err)));
            } else {
                self.ui.toast("다음 로그인부터 바뀐다");
            }
            self.refresh().await;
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
        assert_eq!(with(&now, Some("ko_KR.UTF-8"), None), s(&["LANG=ko_KR.UTF-8"]));
        let formats = with(&now, None, Some(Some("ko_KR.UTF-8")));
        assert_eq!(formats, s(&["LANG=en_US.UTF-8", "LC_MEASUREMENT=ko_KR.UTF-8", "LC_MONETARY=ko_KR.UTF-8", "LC_NUMERIC=ko_KR.UTF-8", "LC_PAPER=ko_KR.UTF-8", "LC_TIME=ko_KR.UTF-8"]));
        assert_eq!(with(&formats, None, Some(None)), now);
        assert_eq!(with(&formats, Some("ko_KR.UTF-8"), None), s(&["LANG=ko_KR.UTF-8"]), "formats equal to the language go");
        let other = s(&["LANG=en_US.UTF-8", "LC_COLLATE=C.UTF-8"]);
        assert_eq!(with(&other, Some("de_DE.UTF-8"), None), s(&["LANG=de_DE.UTF-8", "LC_COLLATE=C.UTF-8"]), "others stay");
    }
}
