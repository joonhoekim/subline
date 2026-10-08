//! System settings without a page of subline's own yet: GNOME's panels, for now.

use std::process::Command;

use adw::prelude::*;

const PANELS: &[(&str, &str, &str)] = &[
    ("사운드", "sound", "audio-speakers-symbolic"),
    ("전원", "power", "battery-symbolic"),
    ("날짜와 시간", "datetime", "preferences-system-time-symbolic"),
    ("사용자", "users", "system-users-symbolic"),
];

pub fn page() -> adw::PreferencesPage {
    let page = adw::PreferencesPage::new();
    let group = adw::PreferencesGroup::new();
    let have = Command::new("sh").args(["-c", "command -v gnome-control-center"]).output().is_ok_and(|o| o.status.success());
    group.set_description(Some(if have {
        "subline의 화면이 생길 때까지 GNOME 설정의 해당 화면을 연다."
    } else {
        "subline의 화면이 아직 없다. GNOME 설정(gnome-control-center)이 있으면 그 화면을 연다."
    }));
    for &(title, panel, icon) in PANELS {
        let row = adw::ActionRow::new();
        row.set_title(title);
        row.add_prefix(&gtk::Image::from_icon_name(icon));
        row.add_suffix(&gtk::Image::from_icon_name("adw-external-link-symbolic"));
        row.set_activatable(have);
        row.set_sensitive(have);
        row.connect_activated(move |_| {
            // GNOME's panels refuse to start outside a GNOME session.
            let _ = Command::new("gnome-control-center").arg(panel).env("XDG_CURRENT_DESKTOP", "GNOME").spawn();
        });
        group.add(&row);
    }
    page.add(&group);
    page
}
