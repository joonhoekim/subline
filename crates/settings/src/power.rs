//! 전원: the battery from UPower (and the kernel's power supply where UPower knows less), the
//! power mode from power-profiles-daemon, and when the screen goes off.

use std::{collections::HashMap, rc::Rc, time::Duration};

use adw::prelude::*;
use gtk::glib;
use subline_i18n::tr;
use zbus::zvariant::OwnedObjectPath;

use crate::{
    bus::{self, Props},
    pages::PageCtx,
    system::{self, System, SystemPage},
    widgets::value_row,
};

mod battery;

use battery::*;

const UPOWER: &str = "org.freedesktop.UPower";
const UPOWER_PATH: &str = "/org/freedesktop/UPower";
const DEVICE: &str = "org.freedesktop.UPower.Device";
/// power-profiles-daemon under its new name, then its old one.
const PROFILES: [(&str, &str); 2] = [
    (
        "org.freedesktop.UPower.PowerProfiles",
        "/org/freedesktop/UPower/PowerProfiles",
    ),
    ("net.hadess.PowerProfiles", "/net/hadess/PowerProfiles"),
];
struct Profile {
    name: &'static str,
    title: fn() -> String,
    about: fn() -> String,
}

const PROFILE_NAMES: [Profile; 3] = [
    Profile {
        name: "power-saver",
        title: || tr!("power-saver"),
        about: || tr!("power-saver-about"),
    },
    Profile {
        name: "balanced",
        title: || tr!("power-balanced"),
        about: || tr!("power-balanced-about"),
    },
    Profile {
        name: "performance",
        title: || tr!("power-performance"),
        about: || tr!("power-performance-about"),
    },
];

struct Page {
    sys: System,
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
}

/// What a refresh reads before it shows anything.
struct Reading {
    battery: Option<(String, Battery)>,
    plugged: Option<bool>,
    profiles: Option<(&'static str, &'static str, Props)>,
}

pub fn page(ctx: &mut PageCtx) -> adw::PreferencesPage {
    system::page(ctx.ui, |sys| build(sys, ctx))
}

fn build(sys: System, ctx: &mut PageCtx) -> Rc<Page> {
    let page = sys.page.clone();

    let battery_group = adw::PreferencesGroup::new();
    battery_group.set_title(&tr!("power-battery"));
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
    let left = value_row(&tr!("power-time-left"));
    battery_group.add(&left.0);
    let plugged = value_row(&tr!("power-plugged"));
    battery_group.add(&plugged.0);
    page.add(&battery_group);

    let health_group = adw::PreferencesGroup::new();
    health_group.set_title(&tr!("power-health-group"));
    let health = value_row(&tr!("power-health"));
    health.0.set_subtitle(&tr!("power-health-about"));
    let cycles = value_row(&tr!("power-cycles"));
    let temperature = value_row(&tr!("power-temperature"));
    let limits = value_row(&tr!("power-limit"));
    limits.0.set_subtitle(&tr!("power-limit-about"));
    let limit_switch = adw::SwitchRow::new();
    limit_switch.set_title(&tr!("power-limit"));
    for row in [&health.0, &cycles.0, &temperature.0, &limits.0] {
        health_group.add(row);
    }
    health_group.add(&limit_switch);
    page.add(&health_group);

    let modes = adw::PreferencesGroup::new();
    modes.set_title(&tr!("power-mode"));
    let mut mode_rows = Vec::new();
    let mut first: Option<gtk::CheckButton> = None;
    for Profile { name, title, about } in PROFILE_NAMES {
        let row = adw::ActionRow::new();
        row.set_title(&title());
        row.set_subtitle(&about());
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

    ctx.add_groups(&page);

    let this = Rc::new(Page {
        sys,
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
    });
    for (name, _, check) in &this.mode_rows {
        let (weak, name) = (Rc::downgrade(&this), *name);
        check.connect_toggled(move |check| {
            if let Some(this) = weak.upgrade()
                && check.is_active()
                && !this.sys.filling()
            {
                this.set_profile(name);
            }
        });
    }
    {
        let weak = Rc::downgrade(&this);
        this.limit_switch.connect_active_notify(move |row| {
            if let Some(this) = weak.upgrade()
                && !this.sys.filling()
            {
                this.set_limit(row.is_active());
            }
        });
    }
    this
}

impl SystemPage for Page {
    const SENDERS: &'static [&'static str] = &[UPOWER, PROFILES[0].0, PROFILES[1].0];
    const DELAY: Duration = Duration::from_millis(300);
    const EVERY: Option<Duration> = Some(Duration::from_secs(30));

    fn system(&self) -> &System {
        &self.sys
    }

    /// Reads everything first and only then shows it, all at once while filling: a check set
    /// then must not send the password-guarded profile change back.
    async fn refresh(self: Rc<Self>) {
        let reading = self.read().await;
        self.sys.fill(|| self.render(reading));
    }
}

impl Page {
    async fn read(&self) -> Reading {
        let devices: Vec<OwnedObjectPath> =
            match bus::proxy(&self.sys.bus, UPOWER, UPOWER_PATH, UPOWER).await {
                Ok(p) => p.call("EnumerateDevices", &()).await.unwrap_or_default(),
                Err(_) => Vec::new(),
            };
        let mut found = None;
        let mut plugged = None;
        for path in devices {
            let Ok(props) = bus::props(&self.sys.bus, UPOWER, &path, DEVICE).await else {
                continue;
            };
            match bus::get::<u32>(&props, "Type") {
                Some(1) => {
                    plugged = Some(
                        plugged.unwrap_or(false) || bus::get(&props, "Online").unwrap_or(false),
                    )
                }
                Some(2)
                    if found.is_none()
                        && bus::get(&props, "PowerSupply").unwrap_or(false)
                        && bus::get(&props, "IsPresent").unwrap_or(false) =>
                {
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
                std::fs::read_to_string(format!("/sys/class/power_supply/{native}/uevent"))
                    .map(|t| uevent(&t))
                    .unwrap_or_default()
            };
            (path, battery(&props, &sysfs))
        });
        Reading {
            battery,
            plugged,
            profiles: self.find_profiles().await,
        }
    }

    fn render(&self, reading: Reading) {
        self.battery_group.set_visible(reading.battery.is_some());
        self.health_group.set_visible(reading.battery.is_some());
        if let Some((path, battery)) = reading.battery {
            self.battery_path.replace(Some(path));
            self.render_battery(&battery);
        }
        self.plugged.0.set_visible(reading.plugged.is_some());
        self.plugged.1.set_text(&if reading.plugged == Some(true) {
            tr!("power-plugged-in")
        } else {
            tr!("power-unplugged")
        });
        self.render_profiles(reading.profiles);
    }

    fn render_battery(&self, b: &Battery) {
        self.icon.set_icon_name(Some(if b.icon.is_empty() {
            "battery-symbolic"
        } else {
            &b.icon
        }));
        self.level.set_title(&state_text(b.state));
        self.percent.set_text(&format!("{:.0}%", b.percent));
        self.bar.set_value(b.percent);
        self.left.0.set_visible(b.left.is_some());
        if let Some(s) = b.left {
            self.left.0.set_title(&if b.state == 1 {
                tr!("power-time-to-full")
            } else {
                tr!("power-time-left")
            });
            self.left.1.set_text(&duration_text(s));
        }
        let set = |row: &(adw::ActionRow, gtk::Label), text: Option<String>| {
            row.0.set_visible(text.is_some());
            row.1.set_text(&text.unwrap_or_default());
        };
        set(&self.health, b.health.map(|h| format!("{h:.0}%")));
        set(&self.cycles, b.cycles.map(|c| tr!("power-cycles-n", n = c)));
        set(
            &self.temperature,
            b.temperature.map(|t| format!("{t:.1} °C")),
        );
        set(
            &self.limits,
            b.limits
                .filter(|_| b.limit_on.is_none())
                .map(|(s, e)| format!("{s}–{e}%")),
        );
        self.limit_switch.set_visible(b.limit_on.is_some());
        if let (Some(on), Some((s, e))) = (b.limit_on, b.limits) {
            self.limit_switch
                .set_subtitle(&tr!("power-limit-on-about", start = s, end = e));
            if self.limit_switch.is_active() != on {
                self.limit_switch.set_active(on);
            }
        }
    }

    async fn find_profiles(&self) -> Option<(&'static str, &'static str, Props)> {
        for (dest, path) in PROFILES {
            if let Ok(props) = bus::props(&self.sys.bus, dest, path, dest).await {
                return Some((dest, path, props));
            }
        }
        None
    }

    fn render_profiles(&self, found: Option<(&'static str, &'static str, Props)>) {
        let Some((dest, path, props)) = found else {
            self.modes.set_visible(false);
            self.profiles.replace(None);
            return;
        };
        self.profiles.replace(Some((dest, path)));
        self.modes.set_visible(true);
        let active: String = bus::get(&props, "ActiveProfile").unwrap_or_default();
        let available: Vec<Props> = bus::get(&props, "Profiles").unwrap_or_default();
        let names: Vec<String> = available
            .iter()
            .filter_map(|p| bus::get::<String>(p, "Profile"))
            .collect();
        let placeholder = !available.is_empty()
            && available
                .iter()
                .all(|p| bus::get::<String>(p, "Driver").as_deref() == Some("placeholder"));
        let degraded: String = bus::get(&props, "PerformanceDegraded").unwrap_or_default();
        self.modes.set_description(
            if placeholder {
                Some(tr!("power-mode-no-driver"))
            } else if !degraded.is_empty() {
                Some(tr!("power-mode-degraded"))
            } else {
                None
            }
            .as_deref(),
        );
        for (name, row, check) in &self.mode_rows {
            row.set_visible(names.iter().any(|n| n == name));
            if *name == active && !check.is_active() {
                check.set_active(true);
            }
        }
    }

    fn set_profile(self: &Rc<Self>, name: &'static str) {
        let Some((dest, path)) = *self.profiles.borrow() else {
            return;
        };
        let this = self.clone();
        glib::spawn_future_local(async move {
            if let Err(err) =
                bus::set_auth(&this.sys.bus, dest, path, dest, "ActiveProfile", name).await
            {
                this.sys
                    .ui
                    .report(&tr!("power-mode-failed"), bus::error_name(&err));
                this.sys.kick();
            }
        });
    }

    fn set_limit(self: &Rc<Self>, on: bool) {
        let Some(path) = self.battery_path.borrow().clone() else {
            return;
        };
        let this = self.clone();
        glib::spawn_future_local(async move {
            if let Err(err) = bus::call_auth(
                &this.sys.bus,
                UPOWER,
                &path,
                DEVICE,
                "EnableChargeThreshold",
                &(on,),
            )
            .await
            {
                this.sys
                    .ui
                    .report(&tr!("power-limit-failed"), bus::error_name(&err));
                this.sys.kick();
            }
        });
    }
}
