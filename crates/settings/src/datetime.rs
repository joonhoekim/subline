//! 날짜와 시간: the clock, network time and the time zone, from systemd's timedated on the
//! system bus. Changes ask polkit, which may show its password dialog.

use std::{
    cell::RefCell,
    collections::HashMap,
    path::{Path, PathBuf},
    rc::Rc,
    time::Duration,
};

use adw::prelude::*;
use gtk::glib;
use subline_i18n::tr;

use crate::{
    bus,
    pages::PageCtx,
    system::{self, System, SystemPage},
    ui::Choice,
    widgets,
};

const TIMEDATE: &str = "org.freedesktop.timedate1";
const TIMEDATE_PATH: &str = "/org/freedesktop/timedate1";

/// Korean names for the zones people here look for most.
const KOREAN: &[(&str, &str)] = &[
    ("Asia/Seoul", "서울 한국 대한민국"),
    ("Asia/Pyongyang", "평양 북한"),
    ("Asia/Tokyo", "도쿄 일본"),
    ("Asia/Shanghai", "상하이 베이징 중국"),
    ("Asia/Hong_Kong", "홍콩"),
    ("Asia/Taipei", "타이베이 대만"),
    ("Asia/Singapore", "싱가포르"),
    ("Asia/Bangkok", "방콕 태국"),
    ("Asia/Ho_Chi_Minh", "호찌민 베트남"),
    ("Asia/Manila", "마닐라 필리핀"),
    ("Asia/Jakarta", "자카르타 인도네시아"),
    ("Asia/Kolkata", "콜카타 뭄바이 델리 인도"),
    ("Asia/Dubai", "두바이 아랍에미리트"),
    ("Europe/London", "런던 영국"),
    ("Europe/Paris", "파리 프랑스"),
    ("Europe/Berlin", "베를린 독일"),
    ("Europe/Madrid", "마드리드 스페인"),
    ("Europe/Rome", "로마 이탈리아"),
    ("Europe/Moscow", "모스크바 러시아"),
    ("America/New_York", "뉴욕 미국 동부"),
    ("America/Chicago", "시카고 미국 중부"),
    ("America/Denver", "덴버 미국 산악"),
    ("America/Los_Angeles", "로스앤젤레스 샌프란시스코 미국 서부"),
    ("America/Toronto", "토론토 캐나다"),
    ("America/Vancouver", "밴쿠버 캐나다"),
    ("America/Sao_Paulo", "상파울루 브라질"),
    ("America/Mexico_City", "멕시코시티 멕시코"),
    ("Australia/Sydney", "시드니 호주"),
    ("Pacific/Auckland", "오클랜드 뉴질랜드"),
    ("Pacific/Honolulu", "호놀룰루 하와이 미국"),
    ("Etc/UTC", "협정 세계시"),
];

#[derive(Debug, Clone, PartialEq)]
pub struct Zone {
    pub id: String,
    /// "Los Angeles"
    pub city: String,
    /// "United States, Pacific"
    pub place: String,
    /// More words it is found by: Korean names.
    pub words: String,
}

/// The zones timedated offers, with countries from tzdata's zone.tab (code, coordinates,
/// zone, comment) and iso3166.tab (code, name).
pub fn zones(ids: &[String], zone_tab: &str, iso3166: &str) -> Vec<Zone> {
    let countries: HashMap<&str, &str> = iso3166
        .lines()
        .filter(|l| !l.starts_with('#'))
        .filter_map(|l| l.split_once('\t'))
        .map(|(c, n)| (c, n.trim()))
        .collect();
    let mut places: HashMap<&str, String> = HashMap::new();
    for line in zone_tab.lines().filter(|l| !l.starts_with('#')) {
        let cols: Vec<&str> = line.split('\t').collect();
        if cols.len() < 3 {
            continue;
        }
        let country = cols[0]
            .split(',')
            .map(|c| countries.get(c).copied().unwrap_or(c))
            .collect::<Vec<_>>()
            .join(", ");
        let place = match cols.get(3).map(|c| c.trim()).filter(|c| !c.is_empty()) {
            Some(comment) => format!("{country}, {comment}"),
            None => country,
        };
        places.insert(cols[2], place);
    }
    ids.iter()
        .map(|id| {
            let city = id.rsplit('/').next().unwrap_or(id).replace('_', " ");
            let place = places
                .get(id.as_str())
                .cloned()
                .unwrap_or_else(|| id.split('/').next().unwrap_or_default().to_owned());
            let words = KOREAN
                .iter()
                .find(|(z, _)| z == id)
                .map(|(_, w)| w.to_string())
                .unwrap_or_default();
            Zone {
                id: id.clone(),
                city,
                place,
                words,
            }
        })
        .collect()
}

/// tzdata: `$TZDIR` first, then where Debian and NixOS keep it; the first that has `zone.tab`.
pub fn zoneinfo_dir(tzdir: Option<&str>, has: impl Fn(&Path) -> bool) -> Option<PathBuf> {
    tzdir
        .filter(|d| !d.is_empty())
        .into_iter()
        .chain(["/usr/share/zoneinfo", "/etc/zoneinfo"])
        .map(PathBuf::from)
        .find(|d| has(&d.join("zone.tab")))
}

/// The zones whose names have every word of the query, cities that begin with it first.
pub fn search(zones: &[Zone], query: &str) -> Vec<usize> {
    let words = widgets::words(query);
    let mut found: Vec<(bool, usize)> = zones
        .iter()
        .enumerate()
        .filter(|(_, z)| widgets::has_words(&words, &[&z.id, &z.city, &z.place, &z.words]))
        .map(|(i, z)| {
            let first = words.first().is_some_and(|w| {
                z.city.to_lowercase().starts_with(w.as_str())
                    || z.words.split(' ').any(|k| k.starts_with(w.as_str()))
            });
            (!first, i)
        })
        .collect();
    found.sort();
    found.into_iter().map(|(_, i)| i).collect()
}

/// "UTC+09:00", "UTC−03:30".
pub fn offset_text(seconds: i64) -> String {
    let sign = if seconds < 0 { '−' } else { '+' };
    let s = seconds.abs();
    format!("UTC{sign}{:02}:{:02}", s / 3600, s % 3600 / 60)
}

fn zone_now(id: &str) -> Option<glib::DateTime> {
    glib::DateTime::now(&glib::TimeZone::from_identifier(Some(id))?).ok()
}

struct Page {
    sys: System,
    clock: adw::ActionRow,
    ntp: adw::SwitchRow,
    manual: adw::ActionRow,
    zone: adw::ActionRow,
    timezone: RefCell<String>,
    zones: RefCell<Option<Rc<Vec<Zone>>>>,
}

pub fn page(ctx: &mut PageCtx) -> adw::PreferencesPage {
    system::page(ctx.ui, build)
}

fn build(sys: System) -> Rc<Page> {
    let page = sys.page.clone();
    let group = adw::PreferencesGroup::new();
    let clock = adw::ActionRow::new();
    clock.add_css_class("property");
    clock.set_title(&tr!("datetime-now"));
    group.add(&clock);
    let ntp = adw::SwitchRow::new();
    ntp.set_title(&tr!("datetime-automatic"));
    group.add(&ntp);
    let manual = widgets::nav_row(&tr!("datetime-set"));
    group.add(&manual);
    let zone = widgets::nav_row(&tr!("datetime-zone"));
    group.add(&zone);
    page.add(&group);

    let this = Rc::new(Page {
        sys,
        clock,
        ntp,
        manual,
        zone,
        timezone: RefCell::new("UTC".into()),
        zones: RefCell::default(),
    });
    {
        let weak = Rc::downgrade(&this);
        this.ntp.connect_active_notify(move |row| {
            let Some(this) = weak.upgrade() else { return };
            if !this.sys.filling() {
                this.set_ntp(row.is_active());
            }
        });
    }
    {
        let weak = Rc::downgrade(&this);
        this.zone.connect_activated(move |_| {
            if let Some(this) = weak.upgrade() {
                this.pick_zone();
            }
        });
    }
    {
        let weak = Rc::downgrade(&this);
        this.manual.connect_activated(move |_| {
            if let Some(this) = weak.upgrade() {
                this.set_clock();
            }
        });
    }
    {
        let weak = Rc::downgrade(&this);
        glib::timeout_add_local(Duration::from_secs(1), move || {
            let Some(this) = weak.upgrade() else {
                return glib::ControlFlow::Break;
            };
            if this.sys.page.is_mapped() {
                this.tick();
            }
            glib::ControlFlow::Continue
        });
    }
    this
}

impl SystemPage for Page {
    const SENDERS: &'static [&'static str] = &[TIMEDATE];
    const DELAY: Duration = Duration::from_millis(200);

    fn system(&self) -> &System {
        &self.sys
    }

    async fn refresh(self: Rc<Self>) {
        let props = match bus::props(&self.sys.bus, TIMEDATE, TIMEDATE_PATH, TIMEDATE).await {
            Ok(p) => p,
            Err(err) => {
                eprintln!("subline-settings: timedated: {err}");
                self.clock.set_subtitle(&tr!("datetime-no-service"));
                return;
            }
        };
        let zone: String = bus::get(&props, "Timezone").unwrap_or_else(|| "UTC".into());
        let ntp: bool = bus::get(&props, "NTP").unwrap_or(false);
        let can: bool = bus::get(&props, "CanNTP").unwrap_or(false);
        let synced: bool = bus::get(&props, "NTPSynchronized").unwrap_or(false);
        self.timezone.replace(zone.clone());
        self.tick();
        self.sys.fill(|| {
            if self.ntp.is_active() != ntp {
                self.ntp.set_active(ntp);
            }
        });
        self.ntp.set_sensitive(can);
        self.ntp.set_subtitle(&match (can, ntp, synced) {
            (false, _, _) => tr!("datetime-ntp-missing"),
            (true, true, true) => tr!("datetime-ntp-synced"),
            (true, true, false) => tr!("datetime-ntp-not-yet"),
            (true, false, _) => tr!("datetime-ntp-off"),
        });
        self.manual.set_visible(!ntp);
        let abbreviation = zone_now(&zone)
            .map(|n| {
                format!(
                    "{} · {}",
                    n.format("%Z").map(|s| s.to_string()).unwrap_or_default(),
                    offset_text(n.utc_offset().as_seconds())
                )
            })
            .unwrap_or_default();
        self.zone.set_subtitle(&glib::markup_escape_text(&format!(
            "{zone} ({abbreviation})"
        )));
    }
}

impl Page {
    fn tick(&self) {
        let zone = self.timezone.borrow().clone();
        if let Some(now) = zone_now(&zone) {
            let weekday = match now.day_of_week() {
                1 => tr!("datetime-weekday-1"),
                2 => tr!("datetime-weekday-2"),
                3 => tr!("datetime-weekday-3"),
                4 => tr!("datetime-weekday-4"),
                5 => tr!("datetime-weekday-5"),
                6 => tr!("datetime-weekday-6"),
                _ => tr!("datetime-weekday-7"),
            };
            let month = match now.month() {
                1 => tr!("datetime-month-1"),
                2 => tr!("datetime-month-2"),
                3 => tr!("datetime-month-3"),
                4 => tr!("datetime-month-4"),
                5 => tr!("datetime-month-5"),
                6 => tr!("datetime-month-6"),
                7 => tr!("datetime-month-7"),
                8 => tr!("datetime-month-8"),
                9 => tr!("datetime-month-9"),
                10 => tr!("datetime-month-10"),
                11 => tr!("datetime-month-11"),
                _ => tr!("datetime-month-12"),
            };
            let time = now
                .format("%H:%M:%S")
                .map(|s| s.to_string())
                .unwrap_or_default();
            self.clock.set_subtitle(&tr!(
                "datetime-clock",
                year = now.year(),
                month = month,
                day = now.day_of_month(),
                weekday = weekday,
                time = time
            ));
        }
    }

    fn set_ntp(self: &Rc<Self>, on: bool) {
        let this = self.clone();
        glib::spawn_future_local(async move {
            if let Err(err) = bus::call_auth(
                &this.sys.bus,
                TIMEDATE,
                TIMEDATE_PATH,
                TIMEDATE,
                "SetNTP",
                &(on, true),
            )
            .await
            {
                this.sys
                    .ui
                    .report(&tr!("datetime-ntp-failed"), bus::error_name(&err));
            }
            this.sys.kick();
        });
    }

    async fn all_zones(&self) -> Rc<Vec<Zone>> {
        if let Some(z) = &*self.zones.borrow() {
            return z.clone();
        }
        let ids: Vec<String> =
            match bus::proxy(&self.sys.bus, TIMEDATE, TIMEDATE_PATH, TIMEDATE).await {
                Ok(p) => p.call("ListTimezones", &()).await.unwrap_or_default(),
                Err(_) => Vec::new(),
            };
        let dir = zoneinfo_dir(std::env::var("TZDIR").ok().as_deref(), Path::is_file);
        let read = |name: &str| {
            dir.as_ref()
                .and_then(|d| std::fs::read_to_string(d.join(name)).ok())
                .unwrap_or_default()
        };
        let list = Rc::new(zones(&ids, &read("zone.tab"), &read("iso3166.tab")));
        self.zones.replace(Some(list.clone()));
        list
    }

    fn pick_zone(self: Rc<Self>) {
        glib::spawn_future_local(async move {
            let zones = self.all_zones().await;
            if zones.is_empty() {
                self.sys.ui.toast(&tr!("datetime-zones-failed"));
                return;
            }
            let current = self.timezone.borrow().clone();
            let rows = zones
                .iter()
                .map(|z| {
                    let row = adw::ActionRow::new();
                    row.set_use_markup(false);
                    row.set_title(&z.city);
                    row.set_subtitle(&z.place);
                    if let Some(now) = zone_now(&z.id) {
                        let label = gtk::Label::new(Some(&format!(
                            "{} {}",
                            now.format("%H:%M")
                                .map(|s| s.to_string())
                                .unwrap_or_default(),
                            offset_text(now.utc_offset().as_seconds())
                        )));
                        label.add_css_class("dim-label");
                        label.add_css_class("numeric");
                        row.add_suffix(&label);
                    }
                    if z.id == current {
                        row.add_suffix(&gtk::Image::from_icon_name("object-select-symbolic"));
                    }
                    row
                })
                .collect();
            let all = zones.clone();
            let choice = Choice {
                title: tr!("datetime-zone"),
                placeholder: tr!("datetime-zone-search"),
                rows,
                filter: Box::new(move |query| search(&all, query)),
                current: zones.iter().position(|z| z.id == current),
                sections: Vec::new(),
                found_only_from: None,
            };
            if let Some(z) = self.sys.ui.choose(choice).await.and_then(|i| zones.get(i))
                && z.id != current
            {
                self.set_zone(z.id.clone());
            }
        });
    }

    fn set_zone(self: &Rc<Self>, zone: String) {
        let this = self.clone();
        glib::spawn_future_local(async move {
            if let Err(err) = bus::call_auth(
                &this.sys.bus,
                TIMEDATE,
                TIMEDATE_PATH,
                TIMEDATE,
                "SetTimezone",
                &(zone.as_str(), true),
            )
            .await
            {
                this.sys
                    .ui
                    .report(&tr!("datetime-zone-failed"), bus::error_name(&err));
            }
            this.sys.kick();
        });
    }

    /// Setting the clock by hand, in the zone shown; only while network time is off.
    fn set_clock(self: Rc<Self>) {
        let zone = self.timezone.borrow().clone();
        let Some(tz) = glib::TimeZone::from_identifier(Some(&zone)) else {
            return;
        };
        let Ok(now) = glib::DateTime::now(&tz) else {
            return;
        };
        let calendar = gtk::Calendar::new();
        calendar.select_day(&now);
        let spin = |max: f64, value: i32| {
            let s = crate::widgets::no_scroll(gtk::SpinButton::with_range(0.0, max, 1.0));
            s.set_value(value as f64);
            s.set_orientation(gtk::Orientation::Vertical);
            s.set_wrap(true);
            crate::knobs::touch_spin(&s);
            s
        };
        let hour = spin(23.0, now.hour());
        let minute = spin(59.0, now.minute());
        let time = gtk::Box::new(gtk::Orientation::Horizontal, 6);
        time.set_halign(gtk::Align::Center);
        time.append(&hour);
        time.append(&gtk::Label::new(Some(":")));
        time.append(&minute);
        let content = gtk::Box::new(gtk::Orientation::Vertical, 12);
        content.append(&calendar);
        content.append(&time);
        let dialog = self.sys.ui.dialog(
            &tr!("page-datetime"),
            &tr!("datetime-set-body", zone = zone.as_str()),
        );
        dialog.set_extra_child(Some(&content));
        dialog.add_responses(&[
            ("cancel", &tr!("ui-cancel")),
            ("set", &tr!("datetime-set-verb")),
        ]);
        dialog.set_response_appearance("set", adw::ResponseAppearance::Suggested);
        dialog.set_close_response("cancel");
        glib::spawn_future_local(async move {
            if dialog.choose_future(Some(&self.sys.ui.window)).await != "set" {
                return;
            }
            let day = calendar.date();
            let Ok(chosen) = glib::DateTime::new(
                &tz,
                day.year(),
                day.month(),
                day.day_of_month(),
                hour.value() as i32,
                minute.value() as i32,
                0.0,
            ) else {
                return;
            };
            let usec = chosen.to_unix() * 1_000_000;
            if let Err(err) = bus::call_auth(
                &self.sys.bus,
                TIMEDATE,
                TIMEDATE_PATH,
                TIMEDATE,
                "SetTime",
                &(usec, false, true),
            )
            .await
            {
                self.sys
                    .ui
                    .report(&tr!("datetime-set-failed"), bus::error_name(&err));
            }
            self.sys.kick();
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ZONE_TAB: &str = "# comment\nKR\t+3733+12658\tAsia/Seoul\nUS\t+340308-1181434\tAmerica/Los_Angeles\tPacific\nUS\t+404251-0740023\tAmerica/New_York\tEastern (most areas)\nJP\t+353916+1394441\tAsia/Tokyo\n";
    const ISO: &str = "# comment\nKR\tKorea (South)\nUS\tUnited States\nJP\tJapan\n";

    #[test]
    fn tzdir_comes_first_then_debian_then_nixos() {
        let only = |dirs: &'static [&'static str]| {
            move |p: &Path| dirs.iter().any(|d| p == Path::new(d).join("zone.tab"))
        };
        let all = only(&[
            "/nix/store/x-tzdata/share/zoneinfo",
            "/usr/share/zoneinfo",
            "/etc/zoneinfo",
        ]);
        assert_eq!(
            zoneinfo_dir(Some("/nix/store/x-tzdata/share/zoneinfo"), &all),
            Some(PathBuf::from("/nix/store/x-tzdata/share/zoneinfo"))
        );
        assert_eq!(
            zoneinfo_dir(Some(""), &all),
            Some(PathBuf::from("/usr/share/zoneinfo"))
        );
        assert_eq!(
            zoneinfo_dir(Some("/nowhere"), only(&["/etc/zoneinfo"])),
            Some(PathBuf::from("/etc/zoneinfo"))
        );
        assert_eq!(zoneinfo_dir(None, only(&[])), None);
    }

    fn list() -> Vec<Zone> {
        let ids: Vec<String> = [
            "America/Los_Angeles",
            "America/New_York",
            "Asia/Seoul",
            "Asia/Tokyo",
            "Etc/UTC",
        ]
        .iter()
        .map(|s| s.to_string())
        .collect();
        zones(&ids, ZONE_TAB, ISO)
    }

    fn found(query: &str) -> Vec<String> {
        let zones = list();
        search(&zones, query)
            .into_iter()
            .map(|i| zones[i].id.clone())
            .collect()
    }

    #[test]
    fn places_from_tzdata() {
        let zones = list();
        assert_eq!(zones[0].city, "Los Angeles");
        assert_eq!(zones[0].place, "United States, Pacific");
        assert_eq!(zones[2].place, "Korea (South)");
        assert_eq!(zones[4].place, "Etc", "not in zone.tab");
    }

    #[test]
    fn finding_zones() {
        assert_eq!(found("seoul"), ["Asia/Seoul"]);
        assert_eq!(found("서울"), ["Asia/Seoul"]);
        assert_eq!(found("한국"), ["Asia/Seoul"]);
        assert_eq!(found("korea"), ["Asia/Seoul"]);
        assert_eq!(
            found("united states"),
            ["America/Los_Angeles", "America/New_York"]
        );
        assert_eq!(found("los ang"), ["America/Los_Angeles"]);
        assert_eq!(found("미국 서부"), ["America/Los_Angeles"]);
        assert_eq!(found("new"), ["America/New_York"]);
        assert!(found("atlantis").is_empty());
    }

    #[test]
    fn a_city_that_begins_with_the_word_comes_first() {
        let ids: Vec<String> = ["America/Atoka", "Asia/Tokyo"]
            .iter()
            .map(|s| s.to_string())
            .collect();
        let zones = zones(&ids, ZONE_TAB, ISO);
        assert_eq!(search(&zones, "tok"), [1, 0]);
        assert_eq!(search(&zones, "japan"), [1]);
    }

    #[test]
    fn offsets() {
        assert_eq!(offset_text(9 * 3600), "UTC+09:00");
        assert_eq!(offset_text(-(3 * 3600 + 1800)), "UTC−03:30");
        assert_eq!(offset_text(0), "UTC+00:00");
    }
}
