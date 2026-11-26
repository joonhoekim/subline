//! The tray: the StatusNotifierItems registered with subline's watcher, kept by their signals
//! on a thread of their own, and the dbusmenu of the one whose menu is open. What goes to the
//! apps (a tap, the wheel, a menu row) goes from another thread, so a slow app holds up no
//! reading.

mod menu;
mod watcher;

use std::{
    collections::HashMap,
    sync::{Arc, mpsc},
};

use zbus::zvariant::OwnedValue;

pub use menu::{Node, Toggle};
pub use watcher::start;

use crate::picture::{Pixels, argb32_pixels};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Status {
    #[default]
    Active,
    Passive,
    NeedsAttention,
}

impl Status {
    pub fn name(self) -> &'static str {
        match self {
            Status::Active => "Active",
            Status::Passive => "Passive",
            Status::NeedsAttention => "NeedsAttention",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Default)]
pub enum TrayIcon {
    /// Found at this path, or a name left for the app icons to find.
    Named(String),
    Pixels(Arc<Pixels>),
    #[default]
    None,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct Item {
    /// Its bus name and object path run together, as RegisteredStatusNotifierItems has it.
    pub key: String,
    pub service: String,
    pub path: String,
    /// The unique name its signals come from.
    pub owner: String,
    pub id: String,
    pub title: String,
    pub tooltip: String,
    pub status: Status,
    pub icon: TrayIcon,
    pub attention: TrayIcon,
    pub item_is_menu: bool,
    pub menu: Option<String>,
}

impl Item {
    pub fn name(&self) -> &str {
        [&self.title, &self.tooltip, &self.id]
            .into_iter()
            .find(|s| !s.is_empty())
            .map_or("", |s| s.as_str())
    }

    pub fn shown(&self) -> bool {
        self.status != Status::Passive
    }

    /// The attention icon while it asks for attention and has one.
    pub fn icon_now(&self) -> &TrayIcon {
        match (&self.status, &self.attention) {
            (Status::NeedsAttention, icon) if *icon != TrayIcon::None => icon,
            _ => &self.icon,
        }
    }
}

/// An item's menu as last read.
#[derive(Debug, Clone, PartialEq)]
pub struct Menu {
    pub item: String,
    pub root: Node,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Tray {
    /// In the order they registered.
    pub items: Vec<Item>,
    /// The menu open in a tray tab, while one is.
    pub menu: Option<Menu>,
}

impl Tray {
    pub fn shown(&self) -> impl Iterator<Item = &Item> {
        self.items.iter().filter(|i| i.shown())
    }

    pub fn any_shown(&self) -> bool {
        self.shown().next().is_some()
    }

    pub fn attention(&self) -> bool {
        self.items
            .iter()
            .any(|i| i.status == Status::NeedsAttention)
    }

    pub fn item(&self, key: &str) -> Option<&Item> {
        self.items.iter().find(|i| i.key == key)
    }

    /// The menu of `key`, if that is the one read.
    pub fn menu_of(&self, key: &str) -> Option<&Node> {
        self.menu
            .as_ref()
            .filter(|m| m.item == key)
            .map(|m| &m.root)
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum TrayCommand {
    /// At this point on the screen.
    Activate {
        key: String,
        x: i32,
        y: i32,
    },
    ContextMenu {
        key: String,
        x: i32,
        y: i32,
    },
    Scroll {
        key: String,
        delta: i32,
        horizontal: bool,
    },
    /// Its menu read, and kept read while it is open.
    OpenMenu(String),
    CloseMenu,
    /// A submenu about to be shown, which some apps fill only now.
    AboutToShow {
        key: String,
        id: i32,
    },
    Clicked {
        key: String,
        id: i32,
    },
}

/// Where the tray thread takes commands.
pub struct Commands(pub(super) mpsc::Sender<watcher::Work>);

impl Commands {
    pub fn send(&self, command: TrayCommand) {
        let _ = self.0.send(watcher::Work::Command(command));
    }
}

/// The pixmap to draw from: the smallest at least this big, else the biggest.
const PIXMAP_PX: i32 = 64;
/// Kept this big at most [px].
const KEPT_PX: u32 = 128;

/// The spec's a(iiay), picked and made premultiplied.
fn pixmap(value: &OwnedValue) -> Option<Arc<Pixels>> {
    let list = <Vec<(i32, i32, Vec<u8>)>>::try_from(value.try_clone().ok()?).ok()?;
    pick(&list)
        .and_then(|(w, h, data)| argb32_pixels(*w, *h, data))
        .map(|(px, w, h)| Arc::new(crate::picture::shrink(&px, w, h, KEPT_PX)))
}

fn pick(list: &[(i32, i32, Vec<u8>)]) -> Option<&(i32, i32, Vec<u8>)> {
    let ok = || {
        list.iter()
            .filter(|(w, h, d)| *w > 0 && *h > 0 && d.len() >= (*w as usize) * (*h as usize) * 4)
    };
    ok().filter(|(w, h, _)| (*w).max(*h) >= PIXMAP_PX)
        .min_by_key(|(w, h, _)| (*w).max(*h))
        .or_else(|| ok().max_by_key(|(w, h, _)| (*w).max(*h)))
}

fn text(props: &HashMap<String, OwnedValue>, key: &str) -> String {
    props
        .get(key)
        .and_then(|v| {
            v.downcast_ref::<&str>()
                .ok()
                .map(str::to_owned)
                .or_else(|| {
                    v.downcast_ref::<zbus::zvariant::ObjectPath>()
                        .ok()
                        .map(|p| p.to_string())
                })
        })
        .unwrap_or_default()
}

/// The name found where it is, else the pixmap, else the name for the app icons to try.
fn icon(
    props: &HashMap<String, OwnedValue>,
    name_key: &str,
    pixmap_key: &str,
    theme_path: &str,
) -> TrayIcon {
    let name = text(props, name_key);
    if let Some(path) = crate::icons::status_icon_path(&name, theme_path) {
        return TrayIcon::Named(path.to_string_lossy().into_owned());
    }
    if let Some(pixels) = props.get(pixmap_key).and_then(pixmap) {
        return TrayIcon::Pixels(pixels);
    }
    if name.is_empty() {
        TrayIcon::None
    } else {
        TrayIcon::Named(name)
    }
}

/// What GetAll of org.kde.StatusNotifierItem says, into the item.
pub fn read_props(item: &mut Item, props: &HashMap<String, OwnedValue>) {
    let theme_path = text(props, "IconThemePath");
    item.id = text(props, "Id");
    item.title = text(props, "Title");
    item.status = match text(props, "Status").as_str() {
        "Passive" => Status::Passive,
        "NeedsAttention" => Status::NeedsAttention,
        _ => Status::Active,
    };
    item.icon = icon(props, "IconName", "IconPixmap", &theme_path);
    item.attention = icon(
        props,
        "AttentionIconName",
        "AttentionIconPixmap",
        &theme_path,
    );
    item.tooltip = props
        .get("ToolTip")
        .and_then(|v| {
            <(String, Vec<(i32, i32, Vec<u8>)>, String, String)>::try_from(v.try_clone().ok()?).ok()
        })
        .map(|(_, _, title, _)| title)
        .unwrap_or_default();
    item.item_is_menu = props
        .get("ItemIsMenu")
        .and_then(|v| v.downcast_ref::<bool>().ok())
        .unwrap_or(false);
    item.menu = Some(text(props, "Menu")).filter(|m| !m.is_empty() && m != "/");
}

/// Where a registration points: a bus name means its /StatusNotifierItem; a path (as Ayatana
/// sends it) is on the bus name that called.
pub fn registered(service: &str, sender: &str) -> (String, String) {
    if service.starts_with('/') {
        (sender.to_owned(), service.to_owned())
    } else {
        (service.to_owned(), "/StatusNotifierItem".to_owned())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use zbus::zvariant::Value;

    fn props(pairs: Vec<(&str, Value)>) -> HashMap<String, OwnedValue> {
        pairs
            .into_iter()
            .map(|(k, v)| (k.to_owned(), OwnedValue::try_from(v).unwrap()))
            .collect()
    }

    #[test]
    fn a_registration_is_a_name_or_a_path() {
        assert_eq!(
            registered("org.kde.StatusNotifierItem-5-1", ":1.9"),
            (
                "org.kde.StatusNotifierItem-5-1".into(),
                "/StatusNotifierItem".into()
            )
        );
        assert_eq!(
            registered(":1.7", ":1.7"),
            (":1.7".into(), "/StatusNotifierItem".into())
        );
        assert_eq!(
            registered("/org/ayatana/NotificationItem/nm", ":1.9"),
            (":1.9".into(), "/org/ayatana/NotificationItem/nm".into())
        );
    }

    #[test]
    fn an_item_reads_its_properties() {
        let mut item = Item::default();
        let small = (16, 16, vec![255u8; 16 * 16 * 4]);
        let big = (64, 64, vec![255u8; 64 * 64 * 4]);
        read_props(
            &mut item,
            &props(vec![
                ("Id", Value::from("app")),
                ("Status", Value::from("NeedsAttention")),
                ("IconName", Value::from("subline-no-such-icon")),
                ("AttentionIconPixmap", Value::from(vec![small.clone(), big])),
                (
                    "ToolTip",
                    Value::from(("", Vec::<(i32, i32, Vec<u8>)>::new(), "Tip", "body")),
                ),
                ("ItemIsMenu", Value::from(true)),
                (
                    "Menu",
                    Value::from(zbus::zvariant::ObjectPath::try_from("/MenuBar").unwrap()),
                ),
            ]),
        );
        assert_eq!(
            (item.id.as_str(), item.name(), item.status),
            ("app", "Tip", Status::NeedsAttention)
        );
        assert_eq!(
            item.icon,
            TrayIcon::Named("subline-no-such-icon".into()),
            "not found: left for the app icons"
        );
        let TrayIcon::Pixels(p) = item.icon_now() else {
            panic!("{:?}", item.icon_now())
        };
        assert_eq!((p.1, p.2), (64, 64), "the smallest at least 64");
        assert!(item.item_is_menu);
        assert_eq!(item.menu.as_deref(), Some("/MenuBar"));
        read_props(
            &mut item,
            &props(vec![
                ("Status", Value::from("Passive")),
                ("Title", Value::from("T")),
                ("IconPixmap", Value::from(vec![small])),
            ]),
        );
        assert!(!item.shown());
        assert_eq!(item.name(), "T");
        let TrayIcon::Pixels(p) = item.icon_now() else {
            panic!()
        };
        assert_eq!(p.1, 16, "else the biggest");
        assert_eq!(item.menu, None);
    }
}
