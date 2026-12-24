//! What the system says about languages and keyboards.

use std::path::{Component, Path, PathBuf};

use crate::Xkb;

/// What the list depends on besides the setting. `read` fills it in from this machine.
#[derive(Debug, Clone)]
pub struct Env {
    /// The language the user chose for the shell, over the system's.
    pub language: Option<String>,
    /// The system's: `ko_KR.UTF-8`.
    pub locale: Option<String>,
    /// `Asia/Seoul`.
    pub zone: Option<String>,
    /// The layouts the system is set to, in order.
    pub layouts: Vec<Xkb>,
    /// Whether the machine has a layout.
    pub exists: fn(&Xkb) -> bool,
}

impl Env {
    /// `language`: `appearance.language`, unless it leaves it to the system.
    pub fn read(language: Option<&str>) -> Self {
        let file = |path: &str| std::fs::read_to_string(path).ok();
        let layouts = var("XKB_DEFAULT_LAYOUT")
            .map(|l| pair(&l, &var("XKB_DEFAULT_VARIANT").unwrap_or_default()))
            .or_else(|| keyboard(&file("/etc/default/keyboard")?))
            .or_else(|| keyboard(&file("/etc/vconsole.conf")?));
        Self {
            language: language.map(str::to_owned),
            locale: ["LC_ALL", "LC_MESSAGES", "LANG"].into_iter().find_map(var),
            zone: match var("TZ") {
                Some(zone) => Some(zone_named(&zone)),
                None => zone_of(Path::new("/etc/localtime")),
            },
            layouts: layouts.unwrap_or_default(),
            exists: |xkb| subline_desktop::xkb::exists(&xkb.layout, &xkb.variant),
        }
    }
}

fn var(name: &str) -> Option<String> {
    std::env::var(name).ok().filter(|v| !v.is_empty())
}

/// xkb's two lists, "us,ru" and ",phonetic", side by side. What is no layout is left out.
fn pair(layouts: &str, variants: &str) -> Vec<Xkb> {
    let mut variants = variants.split(',');
    layouts
        .split(',')
        .filter_map(|layout| {
            let xkb = Xkb::new(layout.trim(), variants.next().unwrap_or("").trim());
            xkb.to_string().parse().ok()
        })
        .collect()
}

/// `XKBLAYOUT` and `XKBVARIANT` of a file of shell assignments; none where it sets no layout.
fn keyboard(file: &str) -> Option<Vec<Xkb>> {
    let value = |name: &str| {
        file.lines().rev().find_map(|line| {
            let value = line.trim().strip_prefix(name)?.strip_prefix('=')?;
            Some(value.trim().trim_matches(['"', '\'']))
        })
    };
    let layouts = pair(value("XKBLAYOUT")?, value("XKBVARIANT").unwrap_or(""));
    (!layouts.is_empty()).then_some(layouts)
}

/// The zone of `TZ`'s value: a name, or a path to its file.
fn zone_named(tz: &str) -> String {
    let tz = tz.strip_prefix(':').unwrap_or(tz);
    let path = Path::new(tz);
    in_zoneinfo(path)
        .or_else(|| path.is_absolute().then(|| zone_of(path))?)
        .unwrap_or_else(|| tz.to_owned())
}

/// The zone a link names, or the link it leads to.
fn zone_of(link: &Path) -> Option<String> {
    let mut at = link.to_owned();
    // As many links as the kernel follows.
    for _ in 0..40 {
        let target = std::fs::read_link(&at).ok()?;
        at = at.parent()?.join(target);
        if let Some(zone) = in_zoneinfo(&at) {
            return Some(zone);
        }
    }
    None
}

/// What follows `zoneinfo` in a path; `posix` and `right` there are other copies of the same.
fn in_zoneinfo(path: &Path) -> Option<String> {
    let mut parts = path.components();
    parts.find(|p| *p == Component::Normal("zoneinfo".as_ref()))?;
    let zone: PathBuf = parts
        .skip_while(|p| ["posix", "right"].iter().any(|copy| p.as_os_str() == *copy))
        .collect();
    zone.to_str().filter(|z| !z.is_empty()).map(str::to_owned)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn names(layouts: &[Xkb]) -> Vec<String> {
        layouts.iter().map(Xkb::to_string).collect()
    }

    #[test]
    fn the_systems_keyboard_files() {
        let debian = "# KEYBOARD CONFIGURATION FILE\nXKBMODEL=\"pc105\"\nXKBLAYOUT=\"us,ru\"\nXKBVARIANT=\",phonetic\"\nXKBOPTIONS=\"\"\n";
        assert_eq!(names(&keyboard(debian).unwrap()), ["us", "ru(phonetic)"]);
        assert_eq!(
            names(&keyboard("KEYMAP=de\nXKBLAYOUT=de\n").unwrap()),
            ["de"]
        );
        assert_eq!(keyboard("KEYMAP=us\n"), None);
        assert_eq!(keyboard("XKBLAYOUT=\"\"\n"), None);
        assert_eq!(names(&pair("us,../x,de", "dvorak")), ["us(dvorak)", "de"]);
    }

    #[test]
    fn a_zone_from_a_name_or_a_path() {
        assert_eq!(zone_named("Asia/Seoul"), "Asia/Seoul");
        assert_eq!(zone_named(":ROK"), "ROK");
        assert_eq!(
            zone_named(":/usr/share/zoneinfo/posix/Asia/Tokyo"),
            "Asia/Tokyo"
        );
        assert_eq!(in_zoneinfo(Path::new("/etc/localtime")), None);
    }

    #[test]
    fn a_zone_through_links() {
        let dir = std::env::temp_dir().join(format!("subline-zone-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let (first, second) = (dir.join("localtime"), dir.join("other"));
        std::os::unix::fs::symlink("other", &first).unwrap();
        std::os::unix::fs::symlink("/usr/share/zoneinfo/Asia/Seoul", &second).unwrap();
        let zone = zone_of(&first);
        let named = zone_named(&format!(":{}", first.display()));
        std::fs::remove_dir_all(&dir).unwrap();
        assert_eq!(zone.as_deref(), Some("Asia/Seoul"));
        assert_eq!(named, "Asia/Seoul");
    }

    #[test]
    fn this_machine_is_read() {
        let env = Env::read(None);
        assert!(crate::sources("", &env).0.iter().any(|s| s.types_latin()));
    }
}
