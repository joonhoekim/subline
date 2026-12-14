//! The tray: StatusNotifierItems of the test's own on a bus of its own, registering with
//! subline's watcher; the tray tab, its menus (com.canonical.dbusmenu) and the top bar's dot. A
//! 952x1520 portrait display at scale 1: the panel is 504 wide from x 224, its top at 38, and its
//! tab header 44 tall; with the tray there are five tabs.

mod common;

use std::{
    collections::HashMap,
    path::Path,
    sync::{Arc, Mutex},
};

use common::{Bus, Compositor, drag, wait_for};
use subline_ipc::{Action, Request, TrayState};
use zbus::{
    blocking::{Connection, Proxy},
    zvariant::{OwnedObjectPath, OwnedValue, StructureBuilder, Value},
};

const W: f64 = 952.0;
const H: f64 = 1520.0;

fn at(x: f64, y: f64) -> (f64, f64) {
    (x / W, y / H)
}

fn mid(r: [i32; 4]) -> (f64, f64) {
    at(
        r[0] as f64 + r[2] as f64 / 2.0,
        r[1] as f64 + r[3] as f64 / 2.0,
    )
}

type Calls = Arc<Mutex<Vec<String>>>;

/// An icon as the tray item protocol sends it: width, height and ARGB pixels.
type Pixmap = (i32, i32, Vec<u8>);

/// A dbusmenu item: its id, properties and children.
type MenuItem = (i32, HashMap<String, OwnedValue>, Vec<OwnedValue>);

#[derive(Clone)]
struct Props {
    id: String,
    status: String,
    icon_name: String,
    theme_path: String,
    pixmap: Vec<Pixmap>,
    title: String,
    item_is_menu: bool,
    menu: bool,
}

impl Default for Props {
    fn default() -> Self {
        Self {
            id: "fake".into(),
            status: "Active".into(),
            icon_name: String::new(),
            theme_path: String::new(),
            pixmap: Vec::new(),
            title: String::new(),
            item_is_menu: false,
            menu: true,
        }
    }
}

struct FakeItem {
    props: Arc<Mutex<Props>>,
    calls: Calls,
}

#[zbus::interface(name = "org.kde.StatusNotifierItem")]
impl FakeItem {
    fn activate(&self, x: i32, y: i32) {
        self.calls.lock().unwrap().push(format!("Activate {x} {y}"));
    }

    fn secondary_activate(&self, x: i32, y: i32) {
        self.calls
            .lock()
            .unwrap()
            .push(format!("SecondaryActivate {x} {y}"));
    }

    fn context_menu(&self, x: i32, y: i32) {
        self.calls
            .lock()
            .unwrap()
            .push(format!("ContextMenu {x} {y}"));
    }

    fn scroll(&self, delta: i32, orientation: String) {
        self.calls
            .lock()
            .unwrap()
            .push(format!("Scroll {delta} {orientation}"));
    }

    #[zbus(property)]
    fn category(&self) -> String {
        "ApplicationStatus".into()
    }

    #[zbus(property)]
    fn id(&self) -> String {
        self.props.lock().unwrap().id.clone()
    }

    #[zbus(property)]
    fn title(&self) -> String {
        self.props.lock().unwrap().title.clone()
    }

    #[zbus(property)]
    fn status(&self) -> String {
        self.props.lock().unwrap().status.clone()
    }

    #[zbus(property)]
    fn icon_name(&self) -> String {
        self.props.lock().unwrap().icon_name.clone()
    }

    #[zbus(property)]
    fn icon_theme_path(&self) -> String {
        self.props.lock().unwrap().theme_path.clone()
    }

    #[zbus(property)]
    fn icon_pixmap(&self) -> Vec<Pixmap> {
        self.props.lock().unwrap().pixmap.clone()
    }

    #[zbus(property)]
    fn tool_tip(&self) -> (String, Vec<Pixmap>, String, String) {
        (String::new(), Vec::new(), "Tip".into(), String::new())
    }

    #[zbus(property)]
    fn item_is_menu(&self) -> bool {
        self.props.lock().unwrap().item_is_menu
    }

    #[zbus(property)]
    fn menu(&self) -> OwnedObjectPath {
        let path = if self.props.lock().unwrap().menu {
            "/MenuBar"
        } else {
            "/"
        };
        OwnedObjectPath::try_from(path).unwrap()
    }
}

/// A row of a fake menu: id, label, its other properties, and its rows if it is a submenu.
#[derive(Clone)]
struct Row {
    id: i32,
    props: Vec<(&'static str, Value<'static>)>,
    rows: Vec<Row>,
}

fn row(id: i32, label: &str) -> Row {
    Row {
        id,
        props: vec![("label", Value::from(label.to_owned()))],
        rows: Vec::new(),
    }
}

impl Row {
    fn with(mut self, key: &'static str, value: Value<'static>) -> Self {
        self.props.push((key, value));
        self
    }

    fn props(&self) -> HashMap<String, OwnedValue> {
        let mut props: HashMap<String, OwnedValue> = self
            .props
            .iter()
            .map(|(k, v)| {
                (
                    k.to_string(),
                    OwnedValue::try_from(v.try_clone().unwrap()).unwrap(),
                )
            })
            .collect();
        if !self.rows.is_empty() {
            props.insert(
                "children-display".into(),
                OwnedValue::try_from(Value::from("submenu")).unwrap(),
            );
        }
        props
    }

    fn value(&self) -> Value<'static> {
        let children: Vec<Value> = self
            .rows
            .iter()
            .map(|r| Value::Value(Box::new(r.value())))
            .collect();
        let props: HashMap<String, Value> = self
            .props()
            .into_iter()
            .map(|(k, v)| (k, Value::from(v)))
            .collect();
        Value::Structure(
            StructureBuilder::new()
                .add_field(self.id)
                .add_field(props)
                .append_field(Value::Array(zbus::zvariant::Array::from(children)))
                .build()
                .unwrap(),
        )
    }
}

struct FakeMenu {
    rows: Arc<Mutex<Vec<Row>>>,
    calls: Calls,
}

#[zbus::interface(name = "com.canonical.dbusmenu")]
impl FakeMenu {
    fn get_layout(&self, parent: i32, depth: i32, _props: Vec<String>) -> (u32, MenuItem) {
        self.calls
            .lock()
            .unwrap()
            .push(format!("GetLayout {parent} {depth}"));
        let rows = self.rows.lock().unwrap();
        let children = rows
            .iter()
            .map(|r| OwnedValue::try_from(r.value()).unwrap())
            .collect();
        (1, (0, HashMap::new(), children))
    }

    fn about_to_show(&self, id: i32) -> bool {
        self.calls.lock().unwrap().push(format!("AboutToShow {id}"));
        false
    }

    fn event(&self, id: i32, event: String, _data: OwnedValue, _timestamp: u32) {
        self.calls
            .lock()
            .unwrap()
            .push(format!("Event {id} {event}"));
    }

    #[zbus(property)]
    fn version(&self) -> u32 {
        3
    }
}

struct Fake {
    conn: Connection,
    props: Arc<Mutex<Props>>,
    rows: Arc<Mutex<Vec<Row>>>,
    calls: Calls,
    path: &'static str,
}

impl Fake {
    /// Registered by its own bus name, or (`ayatana`) by its object path.
    fn start(
        bus: &Bus,
        name: &str,
        path: &'static str,
        props: Props,
        rows: Vec<Row>,
        ayatana: bool,
    ) -> Self {
        let calls: Calls = Arc::default();
        let props = Arc::new(Mutex::new(props));
        let rows = Arc::new(Mutex::new(rows));
        let mut builder = zbus::blocking::connection::Builder::address(bus.address.as_str())
            .unwrap()
            .serve_at(
                path,
                FakeItem {
                    props: props.clone(),
                    calls: calls.clone(),
                },
            )
            .unwrap()
            .serve_at(
                "/MenuBar",
                FakeMenu {
                    rows: rows.clone(),
                    calls: calls.clone(),
                },
            )
            .unwrap();
        if !ayatana {
            builder = builder.name(name).unwrap();
        }
        let conn = builder.build().unwrap();
        let watcher = wait_for("the watcher", || {
            Proxy::new(
                &conn,
                "org.kde.StatusNotifierWatcher",
                "/StatusNotifierWatcher",
                "org.kde.StatusNotifierWatcher",
            )
            .ok()
            .filter(|p| {
                p.get_property::<bool>("IsStatusNotifierHostRegistered")
                    .is_ok()
            })
        });
        let service = if ayatana {
            path.to_owned()
        } else {
            name.to_owned()
        };
        watcher
            .call_method("RegisterStatusNotifierItem", &(service,))
            .unwrap();
        Self {
            conn,
            props,
            rows,
            calls,
            path,
        }
    }

    fn set(&self, f: impl FnOnce(&mut Props), signal: &str, args: &str) {
        f(&mut self.props.lock().unwrap());
        if signal == "NewStatus" {
            self.conn
                .emit_signal(
                    None::<&str>,
                    self.path,
                    "org.kde.StatusNotifierItem",
                    signal,
                    &(args,),
                )
                .unwrap();
        } else {
            self.conn
                .emit_signal(
                    None::<&str>,
                    self.path,
                    "org.kde.StatusNotifierItem",
                    signal,
                    &(),
                )
                .unwrap();
        }
    }

    fn wait(&self, what: &str) -> String {
        wait_for(what, || {
            self.calls
                .lock()
                .unwrap()
                .iter()
                .find(|c| c.starts_with(what))
                .cloned()
        })
    }

    fn called(&self, what: &str) -> bool {
        self.calls
            .lock()
            .unwrap()
            .iter()
            .any(|c| c.starts_with(what))
    }
}

fn tray(c: &Compositor) -> Option<TrayState> {
    c.state().tray
}

fn wait_tray(c: &Compositor, what: &str, f: impl Fn(&TrayState) -> bool) -> TrayState {
    wait_for(what, || tray(c).filter(|t| f(t)))
}

/// The panel opened on the tray tab, its grid at rest.
fn open_tab(c: &Compositor) {
    c.action(Action::Notifications);
    c.wait_still();
    c.tap_tab("tray");
    wait_for("the tray tab", || {
        (c.state().panel_tab == "tray").then_some(())
    });
    c.wait_still();
}

fn cell(c: &Compositor, id: &str) -> (f64, f64) {
    mid(wait_for(id, || {
        tray(c)?.items.into_iter().find(|i| i.id == id)?.rect
    }))
}

fn pixmap(side: i32) -> Vec<Pixmap> {
    vec![(
        side,
        side,
        [255u8, 230, 120, 20].repeat((side * side) as usize),
    )]
}

#[test]
fn items_register_by_name_and_by_path() {
    let bus = Bus::start();
    let theme = std::env::temp_dir().join(format!("subline-tray-theme-{}", std::process::id()));
    std::fs::create_dir_all(&theme).unwrap();
    let mut png = Vec::new();
    {
        let mut encoder = png::Encoder::new(&mut png, 2, 2);
        encoder.set_color(png::ColorType::Rgba);
        encoder.set_depth(png::BitDepth::Eight);
        encoder
            .write_header()
            .unwrap()
            .write_image_data(&[40, 200, 90, 255].repeat(4))
            .unwrap();
    }
    std::fs::write(theme.join("fake-online.png"), png).unwrap();
    let c = Compositor::on_bus(&bus);
    let named = Props {
        id: "named".into(),
        title: "Named".into(),
        icon_name: "fake-online".into(),
        theme_path: theme.to_string_lossy().into_owned(),
        ..Props::default()
    };
    let a = Fake::start(
        &bus,
        "org.kde.StatusNotifierItem-1-1",
        "/StatusNotifierItem",
        named,
        vec![],
        false,
    );
    let pixels = Props {
        id: "pixels".into(),
        pixmap: pixmap(32),
        ..Props::default()
    };
    let b = Fake::start(
        &bus,
        "",
        "/org/ayatana/NotificationItem/pixels",
        pixels,
        vec![],
        true,
    );
    let t = wait_tray(&c, "both items", |t| t.items.len() == 2);
    assert_eq!(
        t.items[0].key,
        "org.kde.StatusNotifierItem-1-1/StatusNotifierItem"
    );
    assert_eq!(
        t.items[0].icon,
        format!("name:{}", theme.join("fake-online.png").display()),
        "found under its own theme path"
    );
    assert_eq!(t.items[0].title, "Named");
    let unique = b.conn.unique_name().unwrap().to_string();
    assert_eq!(
        t.items[1].key,
        format!("{unique}/org/ayatana/NotificationItem/pixels"),
        "the path sent: on the caller's name"
    );
    assert_eq!(t.items[1].icon, "pixels:32x32");
    assert_eq!(t.items[1].title, "Tip", "no title: the tooltip's");
    let watcher = Proxy::new(
        &a.conn,
        "org.kde.StatusNotifierWatcher",
        "/StatusNotifierWatcher",
        "org.kde.StatusNotifierWatcher",
    )
    .unwrap();
    let listed: Vec<String> = watcher
        .get_property("RegisteredStatusNotifierItems")
        .unwrap();
    assert_eq!(
        listed,
        t.items.iter().map(|i| i.key.clone()).collect::<Vec<_>>()
    );
    // Registered again, it is the same item.
    watcher
        .call_method(
            "RegisterStatusNotifierItem",
            &("org.kde.StatusNotifierItem-1-1",),
        )
        .unwrap();
    open_tab(&c);
    assert_eq!(tray(&c).unwrap().items.len(), 2);
    c.keep("tray-tab");
    let _ = std::fs::remove_dir_all(theme);
}

/// In English every tab's name does not fit the panel: the header scrolls at the names' own
/// widths, the tab chosen always in sight, and only what lies within the panel is reached.
#[test]
fn names_too_long_for_the_header_scroll_it() {
    let bus = Bus::start();
    let c = Compositor::new("952x1520")
        .args(&["--notifications"])
        .envs(&[("DBUS_SESSION_BUS_ADDRESS", Path::new(&bus.address))])
        .config("[appearance]\nlanguage = \"en\"\n")
        .start();
    let _item = Fake::start(
        &bus,
        "org.kde.StatusNotifierItem-2-1",
        "/StatusNotifierItem",
        Props::default(),
        vec![],
        false,
    );
    wait_tray(&c, "the item", |t| t.items.len() == 1);
    c.action(Action::Notifications);
    c.wait_still();
    let panel = c.state().panel_rect.unwrap();
    let within = |tabs: &[subline_ipc::ButtonRect]| {
        assert!(
            tabs.iter()
                .all(|t| t.rect[0] >= panel[0] && t.rect[0] + t.rect[2] <= panel[0] + panel[2]),
            "within the panel {panel:?}: {tabs:?}"
        );
    };
    let shown = |tab: &str| {
        wait_for(tab, || (c.state().panel_tab == tab).then_some(()));
        c.wait_still();
        let tabs = c.state().panel_tabs;
        within(&tabs);
        let seen = tabs.iter().find(|t| t.name == tab).map(|t| t.rect[2]);
        assert!(seen.is_some(), "{tab} in sight: {tabs:?}");
        tabs
    };
    let first = shown("notifications");
    // The names go on past the panel: the last is cut off at its pad.
    let end = |tabs: &[subline_ipc::ButtonRect]| {
        tabs.last().map(|t| (t.name.clone(), t.rect[0] + t.rect[2]))
    };
    let pad = panel[0] + panel[2] - 8;
    assert_eq!(end(&first), Some(("tray".into(), pad)), "{first:?}");
    assert!(
        first
            .windows(2)
            .all(|w| w[0].rect[0] + w[0].rect[2] == w[1].rect[0]),
        "side by side: {first:?}"
    );
    // Ctrl+Shift+Tab goes round to the last, and the header brings it into sight.
    const CTRL: u32 = 29;
    const SHIFT: u32 = 42;
    const TAB: u32 = 15;
    c.keys(&[CTRL, SHIFT, TAB]);
    // Back along by taps, each on the tab peeking out beside the one chosen.
    let mut tabs = shown("tray");
    c.keep("tabs-scrolled");
    let tray = tabs.iter().find(|t| t.name == "tray").unwrap().rect;
    assert_eq!(tray[0] + tray[2], pad, "scrolled to the end: {tabs:?}");
    assert!(
        tray[2] > first.last().unwrap().rect[2],
        "whole now: {tabs:?}"
    );
    assert!(
        tabs[0].rect[0] == panel[0] + 8
            && tabs[0].name == "notifications"
            && tabs[0].rect[2] < first[0].rect[2],
        "the first cut off now: {tabs:?}"
    );
    let mut at = "tray".to_owned();
    while at != "notifications" {
        let i = tabs.iter().position(|t| t.name == at).unwrap();
        assert!(i > 0, "the one before {at} peeks out: {tabs:?}");
        at = tabs[i - 1].name.clone();
        c.tap_tab(&at);
        tabs = shown(&at);
    }
    c.keep("tabs-scroll");
}

#[test]
fn status_changes_and_an_owner_leaving() {
    let bus = Bus::start();
    let c = Compositor::on_bus(&bus);
    let item = Fake::start(
        &bus,
        "org.kde.StatusNotifierItem-2-1",
        "/StatusNotifierItem",
        Props {
            status: "Passive".into(),
            ..Props::default()
        },
        vec![],
        false,
    );
    wait_tray(&c, "the passive item", |t| t.items.len() == 1);
    c.action(Action::Notifications);
    c.wait_still();
    let tabs: Vec<String> = c.state().panel_tabs.into_iter().map(|t| t.name).collect();
    assert!(
        tabs.contains(&"tray".into()),
        "the tray tab is there with nothing to show: {tabs:?}"
    );
    c.action(Action::Notifications);
    c.wait_still();

    item.set(|p| p.status = "Active".into(), "NewStatus", "Active");
    wait_tray(&c, "active", |t| t.items[0].status == "Active");
    assert!(!tray(&c).unwrap().attention);
    item.set(
        |p| p.status = "NeedsAttention".into(),
        "NewStatus",
        "NeedsAttention",
    );
    wait_tray(&c, "attention", |t| t.attention);
    // The top bar's dot, after the middle group, opens the tray tab.
    let shot = c.screenshot();
    let dot = (444..520)
        .find(|&x| shot.pixel((x, 16)) == [229, 165, 10])
        .expect("an amber dot in the top bar");
    c.keep("tray-attention-strip");
    c.tap(at(dot as f64 + 4.0, 10.0));
    wait_for("the tray tab from the dot", || {
        (c.state().panel_tab == "tray" && c.state().notifications).then_some(())
    });
    item.set(|p| p.icon_name = "changed".into(), "NewIcon", "");
    wait_tray(&c, "the new icon", |t| t.items[0].icon == "name:changed");

    drop(item);
    wait_for("the item gone", || tray(&c).is_none().then_some(()));
    c.wait_still();
    assert_eq!(c.state().panel_tab, "tray", "the tab stays, empty");
    assert!(
        c.state().panel_tabs.iter().any(|t| t.name == "tray"),
        "{:?}",
        c.state().panel_tabs
    );
}

#[test]
fn a_tap_activates_a_long_press_opens_the_menu_and_a_row_is_clicked() {
    let bus = Bus::start();
    let c = Compositor::on_bus(&bus);
    let rows = vec![
        row(1, "_Open"),
        Row {
            id: 2,
            props: vec![("type", Value::from("separator"))],
            rows: vec![],
        },
        row(3, "Wi-Fi")
            .with("toggle-type", Value::from("checkmark"))
            .with("toggle-state", Value::from(1)),
        row(4, "Off").with("enabled", Value::from(false)),
        row(5, "Quit"),
    ];
    let item = Fake::start(
        &bus,
        "org.kde.StatusNotifierItem-3-1",
        "/StatusNotifierItem",
        Props {
            title: "Applet".into(),
            pixmap: pixmap(64),
            ..Props::default()
        },
        rows,
        false,
    );
    let plain = Fake::start(
        &bus,
        "org.kde.StatusNotifierItem-3-2",
        "/StatusNotifierItem",
        Props {
            id: "plain".into(),
            menu: false,
            ..Props::default()
        },
        vec![],
        false,
    );
    wait_tray(&c, "the items", |t| t.items.len() == 2);
    open_tab(&c);

    let at_item = cell(&c, "fake");
    c.tap(at_item);
    let call = item.wait("Activate");
    let (x, y) = (at_item.0 * W, at_item.1 * H);
    assert_eq!(call, format!("Activate {} {}", x.round(), y.round()));
    wait_for("the panel in", || (!c.state().notifications).then_some(()));

    open_tab(&c);
    let at_item = cell(&c, "fake");
    c.replay_events(&[(0, 0, "down", at_item)]);
    c.wait_held();
    c.replay_events(&[(700_000, 0, "up", at_item)]);
    let t = wait_tray(&c, "the menu", |t| t.depth == 1 && !t.menu.is_empty());
    item.wait("AboutToShow 0");
    item.wait("GetLayout 0 -1");
    assert_eq!(t.title, "Applet");
    assert_eq!(
        t.menu.iter().map(|r| r.label.as_str()).collect::<Vec<_>>(),
        ["Open", "-", "Wi-Fi", "Off", "Quit"]
    );
    assert_eq!(t.menu[2].toggle, "check:on");
    assert!(!t.menu[3].enabled);
    assert!(
        c.state().notifications,
        "the long press keeps the panel out"
    );
    c.keep("tray-menu");
    c.tap(mid(t.menu[3].rect));
    c.wait_still();
    assert!(!item.called("Event"), "a disabled row does nothing");
    c.tap(mid(t.menu[4].rect));
    assert_eq!(item.wait("Event"), "Event 5 clicked");
    wait_for("the panel in", || (!c.state().notifications).then_some(()));

    // Without a menu a long press asks the app for its own.
    open_tab(&c);
    let at_plain = cell(&c, "plain");
    c.replay_events(&[(0, 0, "down", at_plain)]);
    c.wait_held();
    c.replay_events(&[(700_000, 0, "up", at_plain)]);
    plain.wait("ContextMenu");

    // The right button is the long press.
    c.wait_still();
    if !c.state().notifications {
        open_tab(&c);
    }
    c.pointer_to(cell(&c, "fake"));
    c.click_secondary();
    let t = wait_tray(&c, "the menu by the right button", |t| {
        t.depth == 1 && !t.menu.is_empty()
    });
    assert_eq!(t.title, "Applet");
    assert!(c.state().notifications);
}

#[test]
fn the_wheel_scrolls_an_item() {
    let bus = Bus::start();
    let c = Compositor::on_bus(&bus);
    let item = Fake::start(
        &bus,
        "org.kde.StatusNotifierItem-4-1",
        "/StatusNotifierItem",
        Props::default(),
        vec![],
        false,
    );
    wait_tray(&c, "the item", |t| t.items.len() == 1);
    open_tab(&c);
    let (x, y) = cell(&c, "fake");
    let [px, py] = c.outputs().pointer;
    c.pointer_by(x * W - px, y * H - py);
    c.send(Request::PointerAxis { dx: 0.0, dy: 30.0 });
    assert_eq!(item.wait("Scroll"), "Scroll 30 vertical");
}

#[test]
fn submenus_go_in_and_back_and_follow_the_layout() {
    let bus = Bus::start();
    let c = Compositor::on_bus(&bus);
    let more = Row {
        id: 10,
        props: vec![("label", Value::from("More"))],
        rows: vec![
            row(11, "Deep")
                .with("toggle-type", Value::from("radio"))
                .with("toggle-state", Value::from(1)),
        ],
    };
    let item = Fake::start(
        &bus,
        "org.kde.StatusNotifierItem-5-1",
        "/StatusNotifierItem",
        Props {
            item_is_menu: true,
            title: "Menu only".into(),
            ..Props::default()
        },
        vec![row(1, "First"), more],
        false,
    );
    wait_tray(&c, "the item", |t| t.items.len() == 1);
    open_tab(&c);
    c.tap(cell(&c, "fake"));
    let t = wait_tray(&c, "the menu, from a tap", |t| {
        t.depth == 1 && t.menu.len() == 2
    });
    assert!(
        !item.called("Activate"),
        "an item that is a menu is not activated"
    );
    assert!(t.menu[1].submenu);
    c.tap(mid(t.menu[1].rect));
    let t = wait_tray(&c, "the submenu", |t| t.depth == 2 && t.menu.len() == 1);
    item.wait("AboutToShow 10");
    assert_eq!(
        (
            t.title.as_str(),
            t.menu[0].label.as_str(),
            t.menu[0].toggle.as_str()
        ),
        ("More", "Deep", "radio:on")
    );
    c.keep("tray-submenu");
    // Back by its head, then by pulling it right.
    c.tap(mid(t.back.unwrap()));
    let t = wait_tray(&c, "back to the menu", |t| {
        t.depth == 1 && t.menu.len() == 2
    });
    c.tap(mid(t.menu[1].rect));
    wait_tray(&c, "the submenu again", |t| {
        t.depth == 2 && t.menu.len() == 1
    });
    // Pulled right only a little, it springs back in.
    c.replay_finger(&drag(at(300.0, 150.0), at(340.0, 152.0), 300));
    c.wait_still();
    assert_eq!(tray(&c).unwrap().depth, 2);
    c.replay_finger(&drag(at(300.0, 150.0), at(600.0, 155.0), 300));
    wait_tray(&c, "pulled back", |t| t.depth == 1 && t.menu.len() == 2);
    assert!(
        c.state().notifications,
        "a sideways pull is the menu's, not the panel's"
    );

    // The app changes its menu: what is shown follows.
    *item.rows.lock().unwrap() = vec![row(1, "Renamed"), row(2, "Added")];
    item.conn
        .emit_signal(
            None::<&str>,
            "/MenuBar",
            "com.canonical.dbusmenu",
            "LayoutUpdated",
            &(2u32, 0i32),
        )
        .unwrap();
    let t = wait_tray(&c, "the new layout", |t| {
        t.menu.iter().map(|r| r.label.as_str()).collect::<Vec<_>>() == ["Renamed", "Added"]
    });
    assert_eq!(t.depth, 1);
    c.send(Request::KeyTap { code: 1 });
    wait_tray(&c, "Esc goes back to the grid", |t| t.depth == 0);
    assert!(c.state().notifications);
}

#[test]
fn the_tab_can_be_turned_off() {
    let bus = Bus::start();
    let c = Compositor::new("952x1520")
        .args(&["--notifications"])
        .envs(&[("DBUS_SESSION_BUS_ADDRESS", Path::new(&bus.address))])
        .config("version = 1\n[panel]\ntray_tab = false\n")
        .start();
    let _item = Fake::start(
        &bus,
        "org.kde.StatusNotifierItem-6-1",
        "/StatusNotifierItem",
        Props::default(),
        vec![],
        false,
    );
    wait_tray(&c, "the item", |t| t.items.len() == 1);
    c.action(Action::Notifications);
    c.wait_still();
    let tabs: Vec<String> = c.state().panel_tabs.into_iter().map(|t| t.name).collect();
    assert!(
        !tabs.is_empty() && !tabs.contains(&"tray".into()),
        "{tabs:?}"
    );
}

#[test]
fn another_watcher_is_left_alone() {
    let bus = Bus::start();
    let other = zbus::blocking::connection::Builder::address(bus.address.as_str())
        .unwrap()
        .name("org.kde.StatusNotifierWatcher")
        .unwrap()
        .build()
        .unwrap();
    let mut c = Compositor::on_bus(&bus);
    let item = zbus::blocking::connection::Builder::address(bus.address.as_str())
        .unwrap()
        .build()
        .unwrap();
    let dbus = zbus::blocking::fdo::DBusProxy::new(&item).unwrap();
    let owner = dbus
        .get_name_owner("org.kde.StatusNotifierWatcher".try_into().unwrap())
        .unwrap();
    assert_eq!(
        owner.as_str(),
        other.unique_name().unwrap().as_str(),
        "the name stays the other's"
    );
    assert!(tray(&c).is_none());
    assert!(c.alive());
}
