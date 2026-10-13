//! 이 기기: what the device is and runs, read from files the kernel and the OS keep.

use std::{fs::read_to_string, time::Instant};

use adw::prelude::*;
use gtk::glib;
use subline_sysinfo::{Memory, Root, Sampler};

/// PRETTY_NAME (or NAME) from os-release.
pub fn os_name(os_release: &str) -> Option<String> {
    let field = |key: &str| {
        os_release.lines().find_map(|l| l.strip_prefix(key)?.strip_prefix('=')).map(|v| v.trim().trim_matches('"').to_owned()).filter(|v| !v.is_empty())
    };
    field("PRETTY_NAME").or_else(|| field("NAME"))
}

/// The system on chip from the device tree's compatible list (its last entry), "Qualcomm
/// kaanapali".
pub fn soc(compatible: &[u8]) -> Option<String> {
    let last = compatible.split(|b| *b == 0).filter(|s| !s.is_empty()).last()?;
    let text = String::from_utf8_lossy(last);
    let (vendor, chip) = text.split_once(',').unwrap_or(("", &text));
    let vendor = match vendor {
        "qcom" => "Qualcomm",
        "mediatek" => "MediaTek",
        "rockchip" => "Rockchip",
        "allwinner" => "Allwinner",
        "samsung" => "Samsung",
        "nvidia" => "NVIDIA",
        "brcm" => "Broadcom",
        "apple" => "Apple",
        other => other,
    };
    Some(format!("{vendor} {chip}").trim().to_owned())
}

fn file(path: &str) -> Option<String> {
    read_to_string(path).ok().map(|s| s.trim_matches(|c: char| c.is_whitespace() || c == '\0').to_owned()).filter(|s| !s.is_empty())
}

fn model() -> Option<String> {
    file("/sys/firmware/devicetree/base/model").or_else(|| {
        let name = file("/sys/class/dmi/id/product_name")?;
        Some(match file("/sys/class/dmi/id/sys_vendor") {
            Some(vendor) if !name.starts_with(&vendor) => format!("{vendor} {name}"),
            _ => name,
        })
    })
}

fn processor() -> Option<String> {
    let cores = std::thread::available_parallelism().map(|n| n.get()).unwrap_or(0);
    let name = std::fs::read("/sys/firmware/devicetree/base/compatible").ok().and_then(|c| soc(&c)).or_else(|| {
        read_to_string("/proc/cpuinfo").ok()?.lines().find_map(|l| l.strip_prefix("model name")?.split_once(':').map(|(_, v)| v.trim().to_owned()))
    });
    match (name, cores) {
        (Some(n), 0) => Some(n),
        (Some(n), c) => Some(format!("{n} · 코어 {c}개")),
        (None, 0) => None,
        (None, c) => Some(format!("코어 {c}개")),
    }
}

fn row(title: &str, value: &str) -> adw::ActionRow {
    let row = adw::ActionRow::new();
    row.add_css_class("property");
    row.set_title(title);
    row.set_subtitle(&glib::markup_escape_text(value));
    row.set_subtitle_selectable(true);
    row
}

pub fn group() -> adw::PreferencesGroup {
    let group = adw::PreferencesGroup::new();
    group.set_title("이 기기");
    let mut rows: Vec<(&str, Option<String>)> = vec![
        ("모델", model()),
        ("이름", file("/proc/sys/kernel/hostname")),
        ("운영체제", read_to_string("/etc/os-release").or_else(|_| read_to_string("/usr/lib/os-release")).ok().and_then(|t| os_name(&t))),
        ("커널", file("/proc/sys/kernel/osrelease").map(|r| format!("Linux {r}"))),
        ("프로세서", processor()),
        ("메모리", Memory::sample(&Root::default(), None, Instant::now()).map(|m| glib::format_size(m.total).to_string())),
    ];
    if let Some(space) = subline_sysinfo::disk::space("/") {
        rows.push(("저장 공간", Some(format!("{} 중 {} 남음", glib::format_size(space.total), glib::format_size(space.available)))));
    }
    for (title, value) in rows {
        if let Some(value) = value {
            group.add(&row(title, &value));
        }
    }
    group
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reading() {
        assert_eq!(os_name("NAME=\"Debian GNU/Linux\"\nPRETTY_NAME=\"Debian GNU/Linux 13 (trixie)\"\n").as_deref(), Some("Debian GNU/Linux 13 (trixie)"));
        assert_eq!(os_name("NAME=Arch\n").as_deref(), Some("Arch"));
        assert_eq!(os_name("").as_deref(), None);
        assert_eq!(soc(b"lenovo,baldur\0qcom,kaanapali\0").as_deref(), Some("Qualcomm kaanapali"));
        assert_eq!(soc(b"").as_deref(), None);
    }
}
