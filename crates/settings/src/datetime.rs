//! 날짜와 시간: the clock, network time and the time zone, from systemd's timedated on the
//! system bus. Changes ask polkit, which may show its password dialog.

use std::{
    cell::{Cell, RefCell},
    collections::HashMap,
    rc::Rc,
    time::Duration,
};

use adw::prelude::*;
use gtk::glib;
use zbus::Connection;

use crate::{bus, ui::Ui};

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
    let countries: HashMap<&str, &str> = iso3166.lines().filter(|l| !l.starts_with('#')).filter_map(|l| l.split_once('\t')).map(|(c, n)| (c, n.trim())).collect();
    let mut places: HashMap<&str, String> = HashMap::new();
    for line in zone_tab.lines().filter(|l| !l.starts_with('#')) {
        let cols: Vec<&str> = line.split('\t').collect();
        if cols.len() < 3 {
            continue;
        }
        let country = cols[0].split(',').map(|c| countries.get(c).copied().unwrap_or(c)).collect::<Vec<_>>().join(", ");
        let place = match cols.get(3).map(|c| c.trim()).filter(|c| !c.is_empty()) {
            Some(comment) => format!("{country}, {comment}"),
            None => country,
        };
        places.insert(cols[2], place);
    }
    ids.iter()
        .map(|id| {
            let city = id.rsplit('/').next().unwrap_or(id).replace('_', " ");
            let place = places.get(id.as_str()).cloned().unwrap_or_else(|| id.split('/').next().unwrap_or_default().to_owned());
            let words = KOREAN.iter().find(|(z, _)| z == id).map(|(_, w)| w.to_string()).unwrap_or_default();
            Zone { id: id.clone(), city, place, words }
        })
        .collect()
}

/// The zones whose names have every word of the query, cities that begin with it first.
pub fn search(zones: &[Zone], query: &str) -> Vec<usize> {
    let words: Vec<String> = query.split_whitespace().map(str::to_lowercase).collect();
    let mut found: Vec<(bool, usize)> = zones
        .iter()
        .enumerate()
        .filter(|(_, z)| {
            let fields = [z.id.to_lowercase(), z.city.to_lowercase(), z.place.to_lowercase(), z.words.to_lowercase()];
            words.iter().all(|w| fields.iter().any(|f| f.contains(w.as_str())))
        })
        .map(|(i, z)| {
            let first = words.first().is_some_and(|w| z.city.to_lowercase().starts_with(w.as_str()) || z.words.split(' ').any(|k| k.starts_with(w.as_str())));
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
    ui: Ui,
    bus: Connection,
    clock: adw::ActionRow,
    ntp: adw::SwitchRow,
    manual: adw::ActionRow,
    zone: adw::ActionRow,
    timezone: RefCell<String>,
    filling: Cell<bool>,
    zones: RefCell<Option<Rc<Vec<Zone>>>>,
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
    let clock = adw::ActionRow::new();
    clock.add_css_class("property");
    clock.set_title("지금");
    group.add(&clock);
    let ntp = adw::SwitchRow::new();
    ntp.set_title("자동으로 맞추기");
    group.add(&ntp);
    let manual = adw::ActionRow::new();
    manual.set_title("날짜와 시간 맞추기");
    manual.add_suffix(&gtk::Image::from_icon_name("go-next-symbolic"));
    manual.set_activatable(true);
    group.add(&manual);
    let zone = adw::ActionRow::new();
    zone.set_title("시간대");
    zone.add_suffix(&gtk::Image::from_icon_name("go-next-symbolic"));
    zone.set_activatable(true);
    group.add(&zone);
    page.add(&group);

    let this = Rc::new(Page {
        ui: ui.clone(),
        bus: bus.clone(),
        clock,
        ntp,
        manual,
        zone,
        timezone: RefCell::new("UTC".into()),
        filling: Cell::new(false),
        zones: RefCell::default(),
    });
    {
        let me = this.clone();
        this.ntp.connect_active_notify(move |row| {
            if !me.filling.get() {
                me.set_ntp(row.is_active());
            }
        });
    }
    {
        let me = this.clone();
        this.zone.connect_activated(move |_| me.clone().pick_zone());
    }
    {
        let me = this.clone();
        this.manual.connect_activated(move |_| me.clone().set_clock());
    }
    {
        let (me, page) = (this.clone(), page.clone());
        glib::timeout_add_local(Duration::from_secs(1), move || {
            if page.is_mapped() {
                me.tick();
            }
            glib::ControlFlow::Continue
        });
    }
    let me = this.clone();
    bus::watch(&bus, TIMEDATE, &page, Duration::from_millis(200), move || {
        let me = me.clone();
        async move { me.refresh().await }
    });
    page
}

impl Page {
    fn tick(&self) {
        let zone = self.timezone.borrow().clone();
        if let Some(now) = zone_now(&zone) {
            let day = ["월", "화", "수", "목", "금", "토", "일"][(now.day_of_week() as usize).clamp(1, 7) - 1];
            self.clock.set_subtitle(&format!("{}년 {}월 {}일 ({day}) {}", now.year(), now.month(), now.day_of_month(), now.format("%H:%M:%S").map(|s| s.to_string()).unwrap_or_default()));
        }
    }

    async fn refresh(self: &Rc<Self>) {
        let props = match bus::props(&self.bus, TIMEDATE, TIMEDATE_PATH, TIMEDATE).await {
            Ok(p) => p,
            Err(err) => {
                eprintln!("subline-settings: timedated: {err}");
                self.clock.set_subtitle("timedated에 닿지 못했다");
                return;
            }
        };
        let zone: String = bus::get(&props, "Timezone").unwrap_or_else(|| "UTC".into());
        let ntp: bool = bus::get(&props, "NTP").unwrap_or(false);
        let can: bool = bus::get(&props, "CanNTP").unwrap_or(false);
        let synced: bool = bus::get(&props, "NTPSynchronized").unwrap_or(false);
        self.timezone.replace(zone.clone());
        self.tick();
        self.filling.set(true);
        if self.ntp.is_active() != ntp {
            self.ntp.set_active(ntp);
        }
        self.filling.set(false);
        self.ntp.set_sensitive(can);
        self.ntp.set_subtitle(match (can, ntp, synced) {
            (false, _, _) => "시간 동기화 서비스가 없다",
            (true, true, true) => "인터넷 시간에 맞춰져 있다",
            (true, true, false) => "아직 인터넷 시간에 맞추지 못했다",
            (true, false, _) => "꺼져 있다",
        });
        self.manual.set_visible(!ntp);
        let abbreviation = zone_now(&zone).map(|n| format!("{} · {}", n.format("%Z").map(|s| s.to_string()).unwrap_or_default(), offset_text(n.utc_offset().as_seconds()))).unwrap_or_default();
        self.zone.set_subtitle(&glib::markup_escape_text(&format!("{zone} ({abbreviation})")));
    }

    fn set_ntp(self: &Rc<Self>, on: bool) {
        let me = self.clone();
        glib::spawn_future_local(async move {
            let result = match bus::proxy(&me.bus, TIMEDATE, TIMEDATE_PATH, TIMEDATE).await {
                Ok(p) => p.call_method("SetNTP", &(on, true)).await.map(|_| ()),
                Err(e) => Err(e),
            };
            if let Err(err) = result {
                me.ui.toast(&format!("자동 맞추기를 바꾸지 못했다: {}", bus::error_name(&err)));
            }
            me.refresh().await;
        });
    }

    async fn all_zones(&self) -> Rc<Vec<Zone>> {
        if let Some(z) = &*self.zones.borrow() {
            return z.clone();
        }
        let ids: Vec<String> = match bus::proxy(&self.bus, TIMEDATE, TIMEDATE_PATH, TIMEDATE).await {
            Ok(p) => p.call("ListTimezones", &()).await.unwrap_or_default(),
            Err(_) => Vec::new(),
        };
        let read = |name: &str| std::fs::read_to_string(format!("/usr/share/zoneinfo/{name}")).unwrap_or_default();
        let list = Rc::new(zones(&ids, &read("zone.tab"), &read("iso3166.tab")));
        self.zones.replace(Some(list.clone()));
        list
    }

    fn pick_zone(self: Rc<Self>) {
        glib::spawn_future_local(async move {
            let zones = self.all_zones().await;
            if zones.is_empty() {
                self.ui.toast("시간대 목록을 읽지 못했다");
                return;
            }
            let dialog = adw::Dialog::new();
            dialog.set_title("시간대");
            dialog.set_content_width(520);
            dialog.set_content_height(640);
            let entry = gtk::SearchEntry::new();
            entry.set_placeholder_text(Some("도시나 나라 찾기"));
            entry.set_hexpand(true);
            let list = gtk::ListBox::new();
            list.add_css_class("boxed-list");
            list.set_selection_mode(gtk::SelectionMode::None);
            list.set_valign(gtk::Align::Start);
            let current = self.timezone.borrow().clone();
            let mut rows = Vec::new();
            for z in zones.iter() {
                let row = adw::ActionRow::new();
                row.set_use_markup(false);
                row.set_title(&z.city);
                row.set_subtitle(&z.place);
                row.set_activatable(true);
                if let Some(now) = zone_now(&z.id) {
                    let label = gtk::Label::new(Some(&format!("{} {}", now.format("%H:%M").map(|s| s.to_string()).unwrap_or_default(), offset_text(now.utc_offset().as_seconds()))));
                    label.add_css_class("dim-label");
                    label.add_css_class("numeric");
                    row.add_suffix(&label);
                }
                if z.id == current {
                    row.add_suffix(&gtk::Image::from_icon_name("object-select-symbolic"));
                }
                list.append(&row);
                rows.push(row);
            }
            let rows = Rc::new(rows);
            {
                let (zones, rows) = (zones.clone(), rows.clone());
                entry.connect_search_changed(move |entry| {
                    let query = entry.text();
                    if query.trim().is_empty() {
                        rows.iter().for_each(|r| r.set_visible(true));
                        return;
                    }
                    let hits = search(&zones, &query);
                    rows.iter().for_each(|r| r.set_visible(false));
                    for i in hits {
                        rows[i].set_visible(true);
                    }
                });
            }
            {
                let (me, zones, dialog) = (self.clone(), zones.clone(), dialog.clone());
                list.connect_row_activated(move |_, row| {
                    let Some(z) = usize::try_from(row.index()).ok().and_then(|i| zones.get(i)) else { return };
                    dialog.close();
                    me.set_zone(z.id.clone());
                });
            }
            let clamp = adw::Clamp::new();
            clamp.set_child(Some(&list));
            clamp.set_margin_top(12);
            clamp.set_margin_bottom(12);
            clamp.set_margin_start(12);
            clamp.set_margin_end(12);
            let scroll = gtk::ScrolledWindow::builder().hscrollbar_policy(gtk::PolicyType::Never).child(&clamp).vexpand(true).build();
            let view = adw::ToolbarView::new();
            view.add_top_bar(&adw::HeaderBar::new());
            let bar = gtk::Box::new(gtk::Orientation::Horizontal, 0);
            bar.set_margin_start(12);
            bar.set_margin_end(12);
            bar.set_margin_bottom(6);
            bar.append(&entry);
            view.add_top_bar(&bar);
            view.set_content(Some(&scroll));
            dialog.set_child(Some(&view));
            self.ui.present(&dialog);
            if let Some(i) = zones.iter().position(|z| z.id == current) {
                let row = rows[i].clone();
                glib::idle_add_local_once(move || {
                    row.grab_focus();
                });
            }
        });
    }

    fn set_zone(self: &Rc<Self>, zone: String) {
        let me = self.clone();
        glib::spawn_future_local(async move {
            let result = match bus::proxy(&me.bus, TIMEDATE, TIMEDATE_PATH, TIMEDATE).await {
                Ok(p) => p.call_method("SetTimezone", &(zone.as_str(), true)).await.map(|_| ()),
                Err(e) => Err(e),
            };
            if let Err(err) = result {
                me.ui.toast(&format!("시간대를 바꾸지 못했다: {}", bus::error_name(&err)));
            }
            me.refresh().await;
        });
    }

    /// Setting the clock by hand, in the zone shown; only while network time is off.
    fn set_clock(self: Rc<Self>) {
        let zone = self.timezone.borrow().clone();
        let Some(tz) = glib::TimeZone::from_identifier(Some(&zone)) else { return };
        let Ok(now) = glib::DateTime::now(&tz) else { return };
        let calendar = gtk::Calendar::new();
        calendar.select_day(&now);
        let spin = |max: f64, value: i32| {
            let s = gtk::SpinButton::with_range(0.0, max, 1.0);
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
        let dialog = self.ui.dialog("날짜와 시간", &format!("{zone} 시간으로 맞춘다."));
        dialog.set_extra_child(Some(&content));
        dialog.add_responses(&[("cancel", "취소"), ("set", "맞추기")]);
        dialog.set_response_appearance("set", adw::ResponseAppearance::Suggested);
        dialog.set_close_response("cancel");
        glib::spawn_future_local(async move {
            if dialog.choose_future(Some(&self.ui.window)).await != "set" {
                return;
            }
            let day = calendar.date();
            let Ok(chosen) = glib::DateTime::new(&tz, day.year(), day.month(), day.day_of_month(), hour.value() as i32, minute.value() as i32, 0.0) else { return };
            let usec = chosen.to_unix() * 1_000_000;
            let result = match bus::proxy(&self.bus, TIMEDATE, TIMEDATE_PATH, TIMEDATE).await {
                Ok(p) => p.call_method("SetTime", &(usec, false, true)).await.map(|_| ()),
                Err(e) => Err(e),
            };
            if let Err(err) = result {
                self.ui.toast(&format!("시간을 맞추지 못했다: {}", bus::error_name(&err)));
            }
            self.refresh().await;
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ZONE_TAB: &str = "# comment\nKR\t+3733+12658\tAsia/Seoul\nUS\t+340308-1181434\tAmerica/Los_Angeles\tPacific\nUS\t+404251-0740023\tAmerica/New_York\tEastern (most areas)\nJP\t+353916+1394441\tAsia/Tokyo\n";
    const ISO: &str = "# comment\nKR\tKorea (South)\nUS\tUnited States\nJP\tJapan\n";

    fn list() -> Vec<Zone> {
        let ids: Vec<String> = ["America/Los_Angeles", "America/New_York", "Asia/Seoul", "Asia/Tokyo", "Etc/UTC"].iter().map(|s| s.to_string()).collect();
        zones(&ids, ZONE_TAB, ISO)
    }

    fn found(query: &str) -> Vec<String> {
        let zones = list();
        search(&zones, query).into_iter().map(|i| zones[i].id.clone()).collect()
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
        assert_eq!(found("united states"), ["America/Los_Angeles", "America/New_York"]);
        assert_eq!(found("los ang"), ["America/Los_Angeles"]);
        assert_eq!(found("미국 서부"), ["America/Los_Angeles"]);
        assert_eq!(found("new"), ["America/New_York"]);
        assert!(found("atlantis").is_empty());
    }

    #[test]
    fn a_city_that_begins_with_the_word_comes_first() {
        let ids: Vec<String> = ["America/Atoka", "Asia/Tokyo"].iter().map(|s| s.to_string()).collect();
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
