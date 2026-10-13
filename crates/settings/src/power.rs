//! 전원: the battery from UPower (and the kernel's power supply where UPower knows less), the
//! power mode from power-profiles-daemon, and when the screen goes off.

use std::{cell::Cell, collections::HashMap, rc::Rc, time::Duration};

use adw::prelude::*;
use gtk::glib;
use zbus::{Connection, zvariant::OwnedObjectPath};

use crate::{
    bus::{self, Kick, Props},
    file::Shared,
    knobs,
    pages::PAGES,
    ui::Ui,
};

const UPOWER: &str = "org.freedesktop.UPower";
const UPOWER_PATH: &str = "/org/freedesktop/UPower";
const DEVICE: &str = "org.freedesktop.UPower.Device";
/// power-profiles-daemon under its new name, then its old one.
const PROFILES: [(&str, &str); 2] = [("org.freedesktop.UPower.PowerProfiles", "/org/freedesktop/UPower/PowerProfiles"), ("net.hadess.PowerProfiles", "/net/hadess/PowerProfiles")];
const PROFILE_NAMES: [(&str, &str, &str); 3] = [
    ("power-saver", "절전", "성능을 낮춰 배터리를 오래 쓴다"),
    ("balanced", "균형", "성능과 배터리 사이"),
    ("performance", "성능", "배터리를 더 써서 빠르게"),
];

/// A power supply's `uevent` as `NAME=value`, without the `POWER_SUPPLY_` prefix.
pub fn uevent(text: &str) -> HashMap<String, String> {
    text.lines()
        .filter_map(|l| l.split_once('='))
        .map(|(k, v)| (k.strip_prefix("POWER_SUPPLY_").unwrap_or(k).to_owned(), v.trim().to_owned()))
        .collect()
}

fn number(sysfs: &HashMap<String, String>, key: &str) -> Option<f64> {
    sysfs.get(key)?.parse().ok()
}

#[derive(Debug, Default, Clone, PartialEq)]
pub struct Battery {
    pub percent: f64,
    /// UPower's State: 1 charging, 2 discharging, 3 empty, 4 full, 5 waiting to charge,
    /// 6 waiting to discharge.
    pub state: u32,
    pub icon: String,
    /// Seconds until empty while discharging, or until full while charging.
    pub left: Option<i64>,
    /// Of the capacity it was built with, in percent.
    pub health: Option<f64>,
    pub cycles: Option<i64>,
    pub temperature: Option<f64>,
    pub rate: Option<f64>,
    /// Charging stops at the end and starts again below the start, in percent.
    pub limits: Option<(u32, u32)>,
    pub limit_on: Option<bool>,
}

pub fn battery(upower: &Props, sysfs: &HashMap<String, String>) -> Battery {
    let state: u32 = bus::get(upower, "State").unwrap_or(0);
    let positive = |key: &str| bus::get::<f64>(upower, key).filter(|v| *v > 0.0);
    let left = match state {
        1 => bus::get::<i64>(upower, "TimeToFull").filter(|s| *s > 0).or_else(|| number(sysfs, "TIME_TO_FULL_AVG").map(|s| s as i64)),
        2 => bus::get::<i64>(upower, "TimeToEmpty").filter(|s| *s > 0).or_else(|| number(sysfs, "TIME_TO_EMPTY_AVG").map(|s| s as i64)),
        _ => None,
    }
    .filter(|s| *s > 0 && *s < 7 * 24 * 3600);
    let health = match (positive("EnergyFull"), positive("EnergyFullDesign")) {
        (Some(full), Some(design)) => Some(full / design * 100.0),
        _ => number(sysfs, "STATE_OF_HEALTH").or_else(|| match (number(sysfs, "CHARGE_FULL"), number(sysfs, "CHARGE_FULL_DESIGN")) {
            (Some(full), Some(design)) if design > 0.0 => Some(full / design * 100.0),
            _ => None,
        }),
    }
    .filter(|h| *h > 0.0)
    .map(|h| h.min(100.0));
    let cycles = bus::get::<i32>(upower, "ChargeCycles").map(i64::from).filter(|c| *c >= 0).or_else(|| number(sysfs, "CYCLE_COUNT").map(|c| c as i64));
    let temperature = positive("Temperature").or_else(|| number(sysfs, "TEMP").map(|t| t / 10.0).filter(|t| *t > 0.0));
    let supported: bool = bus::get(upower, "ChargeThresholdSupported").unwrap_or(false);
    let limits = if supported {
        Some((bus::get(upower, "ChargeStartThreshold").unwrap_or(0), bus::get(upower, "ChargeEndThreshold").unwrap_or(100)))
    } else {
        match (number(sysfs, "CHARGE_CONTROL_START_THRESHOLD"), number(sysfs, "CHARGE_CONTROL_END_THRESHOLD")) {
            (start, Some(end)) if end < 100.0 => Some((start.unwrap_or(0.0) as u32, end as u32)),
            _ => None,
        }
    };
    Battery {
        percent: bus::get(upower, "Percentage").unwrap_or(0.0),
        state,
        icon: bus::get(upower, "IconName").unwrap_or_default(),
        left,
        health,
        cycles,
        temperature,
        rate: positive("EnergyRate"),
        limits,
        limit_on: supported.then(|| bus::get(upower, "ChargeThresholdEnabled").unwrap_or(false)),
    }
}

pub fn state_text(state: u32) -> &'static str {
    match state {
        1 => "충전 중",
        2 | 6 => "배터리 사용 중",
        3 => "비었다",
        4 => "가득 찼다",
        5 => "충전 대기",
        _ => "상태를 모른다",
    }
}

/// "1시간 5분", "40분", "1분 안".
pub fn duration_text(seconds: i64) -> String {
    let minutes = (seconds + 30) / 60;
    match (minutes / 60, minutes % 60) {
        (0, 0) => "1분 안".to_owned(),
        (0, m) => format!("{m}분"),
        (h, 0) => format!("{h}시간"),
        (h, m) => format!("{h}시간 {m}분"),
    }
}

fn value_row(title: &str) -> (adw::ActionRow, gtk::Label) {
    let row = adw::ActionRow::new();
    row.set_title(title);
    let label = gtk::Label::new(None);
    label.add_css_class("dim-label");
    row.add_suffix(&label);
    (row, label)
}

struct Page {
    bus: Connection,
    ui: Ui,
    battery_group: adw::PreferencesGroup,
    level: adw::ActionRow,
    icon: gtk::Image,
    bar: gtk::LevelBar,
    percent: gtk::Label,
    left: (adw::ActionRow, gtk::Label),
    plugged: (adw::ActionRow, gtk::Label),
    health_group: adw::PreferencesGroup,
    health: (adw::ActionRow, gtk::Label),
    cycles: (adw::ActionRow, gtk::Label),
    temperature: (adw::ActionRow, gtk::Label),
    limits: (adw::ActionRow, gtk::Label),
    limit_switch: adw::SwitchRow,
    battery_path: std::cell::RefCell<Option<String>>,
    modes: adw::PreferencesGroup,
    mode_rows: Vec<(&'static str, adw::ActionRow, gtk::CheckButton)>,
    profiles: std::cell::RefCell<Option<(&'static str, &'static str)>>,
    filling: Cell<bool>,
    kick: std::cell::RefCell<Option<Kick>>,
}

/// What a refresh reads before it shows anything.
struct Reading {
    battery: Option<(String, Battery)>,
    plugged: Option<bool>,
    profiles: Option<(&'static str, &'static str, Props)>,
}

pub fn page(ui: &Ui, file: &Shared, rows: &mut HashMap<&'static str, adw::ActionRow>) -> adw::PreferencesPage {
    let page = adw::PreferencesPage::new();
    let Some(bus) = ui.bus.clone() else {
        let group = adw::PreferencesGroup::new();
        let row = adw::ActionRow::new();
        row.set_title("시스템 버스에 닿지 못했다");
        group.add(&row);
        page.add(&group);
        return page;
    };

    let battery_group = adw::PreferencesGroup::new();
    battery_group.set_title("배터리");
    let level = adw::ActionRow::new();
    let icon = gtk::Image::new();
    icon.set_pixel_size(32);
    level.add_prefix(&icon);
    let percent = gtk::Label::new(None);
    percent.add_css_class("title-2");
    percent.add_css_class("numeric");
    let bar = gtk::LevelBar::for_interval(0.0, 100.0);
    bar.set_valign(gtk::Align::Center);
    bar.set_size_request(160, -1);
    bar.set_hexpand(true);
    bar.add_offset_value(gtk::LEVEL_BAR_OFFSET_LOW, 20.0);
    bar.add_offset_value(gtk::LEVEL_BAR_OFFSET_HIGH, 50.0);
    bar.add_offset_value(gtk::LEVEL_BAR_OFFSET_FULL, 100.0);
    level.add_suffix(&bar);
    level.add_suffix(&percent);
    battery_group.add(&level);
    let left = value_row("남은 시간");
    battery_group.add(&left.0);
    let plugged = value_row("전원");
    battery_group.add(&plugged.0);
    page.add(&battery_group);

    let health_group = adw::PreferencesGroup::new();
    health_group.set_title("배터리 상태");
    let health = value_row("수명");
    health.0.set_subtitle("처음 용량에 견준 지금 용량");
    let cycles = value_row("충전 횟수");
    let temperature = value_row("온도");
    let limits = value_row("충전 한도");
    limits.0.set_subtitle("오래 꽂아 두어도 이 사이에서만 충전한다");
    let limit_switch = adw::SwitchRow::new();
    limit_switch.set_title("충전 한도");
    for row in [&health.0, &cycles.0, &temperature.0, &limits.0] {
        health_group.add(row);
    }
    health_group.add(&limit_switch);
    page.add(&health_group);

    let modes = adw::PreferencesGroup::new();
    modes.set_title("전원 모드");
    let mut mode_rows = Vec::new();
    let mut first: Option<gtk::CheckButton> = None;
    for (name, title, about) in PROFILE_NAMES {
        let row = adw::ActionRow::new();
        row.set_title(title);
        row.set_subtitle(about);
        let check = gtk::CheckButton::new();
        check.set_valign(gtk::Align::Center);
        if let Some(f) = &first {
            check.set_group(Some(f));
        } else {
            first = Some(check.clone());
        }
        row.add_prefix(&check);
        row.set_activatable_widget(Some(&check));
        modes.add(&row);
        mode_rows.push((name, row, check));
    }
    page.add(&modes);

    let index = crate::pages::find("power").expect("a power page");
    for group in PAGES[index].groups {
        page.add(&knobs::group(group, file, rows));
    }

    let this = Rc::new(Page {
        bus: bus.clone(),
        ui: ui.clone(),
        battery_group,
        level,
        icon,
        bar,
        percent,
        left,
        plugged,
        health_group,
        health,
        cycles,
        temperature,
        limits,
        limit_switch,
        battery_path: Default::default(),
        modes,
        mode_rows,
        profiles: Default::default(),
        filling: Cell::new(false),
        kick: Default::default(),
    });
    for (name, _, check) in &this.mode_rows {
        let (me, name) = (this.clone(), *name);
        check.connect_toggled(move |check| {
            if check.is_active() && !me.filling.get() {
                me.set_profile(name);
            }
        });
    }
    {
        let me = this.clone();
        this.limit_switch.connect_active_notify(move |row| {
            if !me.filling.get() {
                me.set_limit(row.is_active());
            }
        });
    }
    let kick = {
        let this = this.clone();
        let senders = [UPOWER, PROFILES[0].0, PROFILES[1].0];
        bus::watch(&bus, &senders, &page, Duration::from_millis(300), move || {
            let this = this.clone();
            async move { this.refresh().await }
        })
    };
    {
        let (kick, page) = (kick.clone(), page.clone());
        glib::timeout_add_local(Duration::from_secs(30), move || {
            if page.is_mapped() {
                kick.kick();
            }
            glib::ControlFlow::Continue
        });
    }
    this.kick.replace(Some(kick));
    page
}

impl Page {
    fn kick(&self) {
        if let Some(k) = &*self.kick.borrow() {
            k.kick();
        }
    }

    /// Reads everything first and only then shows it, all at once with `filling` set: a
    /// check set while filling must not send the password-guarded profile change back.
    async fn refresh(&self) {
        let reading = self.read().await;
        self.filling.set(true);
        self.render(reading);
        self.filling.set(false);
    }

    async fn read(&self) -> Reading {
        let devices: Vec<OwnedObjectPath> = match bus::proxy(&self.bus, UPOWER, UPOWER_PATH, UPOWER).await {
            Ok(p) => p.call("EnumerateDevices", &()).await.unwrap_or_default(),
            Err(_) => Vec::new(),
        };
        let mut found = None;
        let mut plugged = None;
        for path in devices {
            let Ok(props) = bus::props(&self.bus, UPOWER, &path, DEVICE).await else { continue };
            match bus::get::<u32>(&props, "Type") {
                Some(1) => plugged = Some(plugged.unwrap_or(false) || bus::get(&props, "Online").unwrap_or(false)),
                Some(2) if found.is_none() && bus::get(&props, "PowerSupply").unwrap_or(false) && bus::get(&props, "IsPresent").unwrap_or(false) => {
                    found = Some((path.to_string(), props));
                }
                _ => {}
            }
        }
        let battery = found.map(|(path, props)| {
            let native: String = bus::get(&props, "NativePath").unwrap_or_default();
            let sysfs = if native.is_empty() || native.contains('/') {
                HashMap::new()
            } else {
                std::fs::read_to_string(format!("/sys/class/power_supply/{native}/uevent")).map(|t| uevent(&t)).unwrap_or_default()
            };
            (path, battery(&props, &sysfs))
        });
        Reading { battery, plugged, profiles: self.find_profiles().await }
    }

    fn render(&self, reading: Reading) {
        self.battery_group.set_visible(reading.battery.is_some());
        self.health_group.set_visible(reading.battery.is_some());
        if let Some((path, battery)) = reading.battery {
            self.battery_path.replace(Some(path));
            self.show_battery(&battery);
        }
        self.plugged.0.set_visible(reading.plugged.is_some());
        self.plugged.1.set_text(if reading.plugged == Some(true) { "연결됨" } else { "연결 안 됨" });
        self.show_profiles(reading.profiles);
    }

    fn show_battery(&self, b: &Battery) {
        self.icon.set_icon_name(Some(if b.icon.is_empty() { "battery-symbolic" } else { &b.icon }));
        self.level.set_title(state_text(b.state));
        self.percent.set_text(&format!("{:.0}%", b.percent));
        self.bar.set_value(b.percent);
        self.left.0.set_visible(b.left.is_some());
        if let Some(s) = b.left {
            self.left.0.set_title(if b.state == 1 { "가득 찰 때까지" } else { "남은 시간" });
            self.left.1.set_text(&duration_text(s));
        }
        let set = |row: &(adw::ActionRow, gtk::Label), text: Option<String>| {
            row.0.set_visible(text.is_some());
            row.1.set_text(&text.unwrap_or_default());
        };
        set(&self.health, b.health.map(|h| format!("{h:.0}%")));
        set(&self.cycles, b.cycles.map(|c| format!("{c}번")));
        set(&self.temperature, b.temperature.map(|t| format!("{t:.1} °C")));
        set(&self.limits, b.limits.filter(|_| b.limit_on.is_none()).map(|(s, e)| format!("{s}–{e}%")));
        self.limit_switch.set_visible(b.limit_on.is_some());
        if let (Some(on), Some((s, e))) = (b.limit_on, b.limits) {
            self.limit_switch.set_subtitle(&format!("{s}%에서 충전을 시작해 {e}%에서 멈춘다. 오래 꽂아 두는 기기의 배터리를 아낀다."));
            if self.limit_switch.is_active() != on {
                self.limit_switch.set_active(on);
            }
        }
    }

    async fn find_profiles(&self) -> Option<(&'static str, &'static str, Props)> {
        for (dest, path) in PROFILES {
            if let Ok(props) = bus::props(&self.bus, dest, path, dest).await {
                return Some((dest, path, props));
            }
        }
        None
    }

    fn show_profiles(&self, found: Option<(&'static str, &'static str, Props)>) {
        let Some((dest, path, props)) = found else {
            self.modes.set_visible(false);
            self.profiles.replace(None);
            return;
        };
        self.profiles.replace(Some((dest, path)));
        self.modes.set_visible(true);
        let active: String = bus::get(&props, "ActiveProfile").unwrap_or_default();
        let available: Vec<Props> = bus::get(&props, "Profiles").unwrap_or_default();
        let names: Vec<String> = available.iter().filter_map(|p| bus::get::<String>(p, "Profile")).collect();
        let placeholder = !available.is_empty() && available.iter().all(|p| bus::get::<String>(p, "Driver").as_deref() == Some("placeholder"));
        let degraded: String = bus::get(&props, "PerformanceDegraded").unwrap_or_default();
        self.modes.set_description(if placeholder {
            Some("이 기기에는 전원 모드를 맡을 드라이버가 없다. 모드를 바꾸면 그것을 따르는 앱만 달라진다.")
        } else if !degraded.is_empty() {
            Some("기기가 뜨거워 성능 모드를 제대로 쓰지 못하고 있다.")
        } else {
            None
        });
        for (name, row, check) in &self.mode_rows {
            row.set_visible(names.iter().any(|n| n == name));
            if *name == active && !check.is_active() {
                check.set_active(true);
            }
        }
    }

    fn set_profile(self: &Rc<Self>, name: &'static str) {
        let Some((dest, path)) = *self.profiles.borrow() else { return };
        let me = self.clone();
        glib::spawn_future_local(async move {
            if let Err(err) = bus::set_auth(&me.bus, dest, path, dest, "ActiveProfile", name).await {
                me.ui.toast(&format!("전원 모드를 바꾸지 못했다: {}", bus::error_name(&err)));
                me.kick();
            }
        });
    }

    fn set_limit(self: &Rc<Self>, on: bool) {
        let Some(path) = self.battery_path.borrow().clone() else { return };
        let me = self.clone();
        glib::spawn_future_local(async move {
            if let Err(err) = bus::call_auth(&me.bus, UPOWER, &path, DEVICE, "EnableChargeThreshold", &(on,)).await {
                me.ui.toast(&format!("충전 한도를 바꾸지 못했다: {}", bus::error_name(&err)));
                me.kick();
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use zbus::zvariant::{OwnedValue, Value};

    fn props(pairs: &[(&str, Value)]) -> Props {
        pairs.iter().map(|(k, v)| (k.to_string(), OwnedValue::try_from(v.try_clone().unwrap()).unwrap())).collect()
    }

    const TABLET: &str = "POWER_SUPPLY_NAME=qcom-battmgr-bat\nPOWER_SUPPLY_STATUS=Charging\nPOWER_SUPPLY_HEALTH=Good\nPOWER_SUPPLY_CYCLE_COUNT=10\n\
        POWER_SUPPLY_CHARGE_CONTROL_START_THRESHOLD=70\nPOWER_SUPPLY_CHARGE_CONTROL_END_THRESHOLD=80\nPOWER_SUPPLY_CAPACITY=38\nPOWER_SUPPLY_TEMP=367\n\
        POWER_SUPPLY_TIME_TO_EMPTY_AVG=3932100\nPOWER_SUPPLY_TIME_TO_FULL_AVG=4760\nPOWER_SUPPLY_STATE_OF_HEALTH=100\n";

    #[test]
    fn upower_knows_little_and_sysfs_fills_in() {
        let upower = props(&[
            ("State", Value::U32(1)),
            ("Percentage", Value::F64(38.0)),
            ("EnergyFull", Value::F64(0.0)),
            ("EnergyFullDesign", Value::F64(0.0)),
            ("TimeToFull", Value::I64(0)),
            ("TimeToEmpty", Value::I64(0)),
            ("ChargeCycles", Value::I32(10)),
            ("Temperature", Value::F64(36.9)),
            ("ChargeThresholdSupported", Value::Bool(false)),
            ("ChargeThresholdEnabled", Value::Bool(true)),
        ]);
        let b = battery(&upower, &uevent(TABLET));
        assert_eq!(b.left, Some(4760), "charging: time to full, not the bogus time to empty");
        assert_eq!(b.health, Some(100.0));
        assert_eq!(b.cycles, Some(10));
        assert_eq!(b.temperature, Some(36.9));
        assert_eq!(b.limits, Some((70, 80)));
        assert_eq!(b.limit_on, None, "UPower cannot change it here");
        assert_eq!(state_text(b.state), "충전 중");
    }

    #[test]
    fn upower_first() {
        let upower = props(&[
            ("State", Value::U32(2)),
            ("EnergyFull", Value::F64(40.0)),
            ("EnergyFullDesign", Value::F64(50.0)),
            ("TimeToEmpty", Value::I64(7200)),
            ("ChargeCycles", Value::I32(-1)),
            ("ChargeThresholdSupported", Value::Bool(true)),
            ("ChargeThresholdEnabled", Value::Bool(false)),
            ("ChargeStartThreshold", Value::U32(75)),
            ("ChargeEndThreshold", Value::U32(80)),
        ]);
        let b = battery(&upower, &HashMap::new());
        assert_eq!(b.left, Some(7200));
        assert_eq!(b.health, Some(80.0));
        assert_eq!(b.cycles, None, "-1 is unknown");
        assert_eq!(b.temperature, None);
        assert_eq!((b.limits, b.limit_on), (Some((75, 80)), Some(false)));
    }

    #[test]
    fn charge_full_and_no_limit() {
        let sysfs = uevent("POWER_SUPPLY_CHARGE_FULL=4000000\nPOWER_SUPPLY_CHARGE_FULL_DESIGN=5000000\nPOWER_SUPPLY_CHARGE_CONTROL_END_THRESHOLD=100\n");
        let b = battery(&props(&[("State", Value::U32(4))]), &sysfs);
        assert_eq!(b.health, Some(80.0));
        assert_eq!(b.limits, None);
        assert_eq!(b.left, None);
    }

    #[test]
    fn durations() {
        assert_eq!(duration_text(4760), "1시간 19분");
        assert_eq!(duration_text(3600), "1시간");
        assert_eq!(duration_text(600), "10분");
        assert_eq!(duration_text(20), "1분 안");
    }
}
