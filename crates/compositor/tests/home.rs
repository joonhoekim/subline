//! Home's grid: which installed apps it shows.

mod common;

use std::fs;

use common::{Compositor, client::TestWindow, wait_for};
use subline_ipc::{Action, Request, Response, View};

fn home_ids(compositor: &Compositor) -> Vec<String> {
    match compositor.send(Request::HomeApps) {
        Response::HomeApps(apps) => apps.into_iter().map(|a| a.id).collect(),
        other => panic!("unexpected {other:?}"),
    }
}

#[test]
fn another_desktops_apps_show_until_hidden_by_hand() {
    let data = std::env::temp_dir().join(format!("subline-home-{}", std::process::id()));
    let _ = fs::remove_dir_all(&data);
    fs::create_dir_all(data.join("applications")).unwrap();
    for (id, name, extra) in [("test.gnome", "AAA Gnome", "OnlyShowIn=GNOME;\n"), ("test.plain", "AAB Plain", ""), ("test.not", "AAC Not", "NotShowIn=subline;\n")] {
        fs::write(data.join(format!("applications/{id}.desktop")), format!("[Desktop Entry]\nType=Application\nName={name}\nExec=true\n{extra}")).unwrap();
    }
    let compositor = Compositor::start_with("952x1520", 0, &[], &[("XDG_DATA_HOME", &data)]);
    wait_for("home", || (compositor.state().view == View::Home).then_some(()));
    compositor.wait_still();
    let ids = home_ids(&compositor);
    assert_eq!(&ids[..2], ["test.gnome", "test.plain"], "OnlyShowIn of another desktop is shown");
    assert!(!ids.iter().any(|id| id == "test.not"), "NotShowIn=subline is not");

    compositor.configure("[home]\nhidden = [\"test.gnome\"]\n");
    compositor.wait_still();
    assert_eq!(home_ids(&compositor)[0], "test.plain", "hidden at once");
    compositor.configure("");
    compositor.wait_still();
    assert_eq!(home_ids(&compositor)[0], "test.gnome", "and back");
    let _ = fs::remove_dir_all(&data);
}

#[test]
fn esc_ends_the_search_and_then_leaves_home() {
    const ESC: u32 = 1;
    let press = |compositor: &Compositor, code: u32| {
        compositor.send(Request::Key { code, pressed: true });
        compositor.send(Request::Key { code, pressed: false });
    };
    let compositor = Compositor::start_rotated("1520x952", 0);
    let _a = TestWindow::open(&compositor.wayland, "test.a", 0xff808080);
    wait_for("a", || (compositor.focused_app()? == "test.a").then_some(()));
    compositor.wait_still();
    if compositor.state().view != View::Home {
        compositor.action(Action::Home);
    }
    wait_for("home", || (compositor.state().view == View::Home).then_some(()));
    compositor.wait_still();
    let all = home_ids(&compositor);
    assert!(!all.is_empty());

    for code in [16, 45, 16] {
        press(&compositor, code);
    }
    wait_for("the search to leave nothing", || home_ids(&compositor).is_empty().then_some(()));
    press(&compositor, ESC);
    wait_for("the search to end", || (home_ids(&compositor) == all).then_some(()));
    assert_eq!(compositor.state().view, View::Home, "the first Esc ends only the search");

    press(&compositor, ESC);
    wait_for("the ribbon", || (compositor.state().view == View::Ribbon).then_some(()));
    assert_eq!(compositor.focused_app().as_deref(), Some("test.a"));
    press(&compositor, ESC);
    compositor.wait_still();
    assert_eq!(compositor.state().view, View::Ribbon, "Esc on the ribbon is the app's");
}

#[test]
fn apps_installed_and_removed_show_without_a_restart() {
    let compositor = Compositor::start("952x1520");
    let apps = compositor.data_home().join("applications");
    fs::create_dir_all(&apps).unwrap();
    wait_for("home", || (compositor.state().view == View::Home).then_some(()));
    compositor.wait_still();
    assert!(!home_ids(&compositor).iter().any(|id| id == "test.new"));

    let entry = apps.join("test.new.desktop");
    fs::write(apps.join("test.new.tmp"), "[Desktop Entry]\nType=Application\nName=AAA New\nExec=true\n").unwrap();
    fs::rename(apps.join("test.new.tmp"), &entry).unwrap();
    wait_for("the new app", || (home_ids(&compositor).first()? == "test.new").then_some(()));
    fs::remove_file(&entry).unwrap();
    wait_for("it to go", || (!home_ids(&compositor).iter().any(|id| id == "test.new")).then_some(()));
}

#[test]
fn arrow_keys_pick_what_enter_opens() {
    const RIGHT_ALT: u32 = 100;
    let (z, q, x, left, right, down, enter) = (44, 16, 45, 105, 106, 108, 28);
    let press = |compositor: &Compositor, code: u32| {
        compositor.send(Request::Key { code, pressed: true });
        compositor.send(Request::Key { code, pressed: false });
    };
    let compositor = Compositor::start("952x1520");
    let (apps, marks) = (compositor.data_home().join("applications"), compositor.dir().join("launched"));
    fs::create_dir_all(&apps).unwrap();
    fs::create_dir_all(&marks).unwrap();
    for n in 1..=3 {
        fs::write(apps.join(format!("test.zqx{n}.desktop")), format!("[Desktop Entry]\nType=Application\nName=Zqx {n}\nExec=touch {}/{n}\n", marks.display())).unwrap();
    }
    wait_for("home", || (compositor.state().view == View::Home).then_some(()));
    let chosen = || match compositor.send(Request::HomeApps) {
        Response::HomeApps(apps) => apps.into_iter().find(|a| a.chosen).map(|a| a.id),
        other => panic!("unexpected {other:?}"),
    };
    wait_for("the apps", || home_ids(&compositor).iter().any(|id| id == "test.zqx3").then_some(()));
    assert_eq!(chosen(), None, "nothing is picked before a key");
    if compositor.state().osk_hangul {
        press(&compositor, RIGHT_ALT);
        wait_for("Latin", || (!compositor.state().osk_hangul).then_some(()));
    }

    for code in [z, q, x] {
        press(&compositor, code);
    }
    wait_for("the search", || (home_ids(&compositor).len() == 3).then_some(()));
    assert_eq!(chosen().as_deref(), Some("test.zqx1"), "a search picks its first");
    for (code, id) in [(right, "test.zqx2"), (right, "test.zqx3"), (right, "test.zqx3"), (left, "test.zqx2"), (down, "test.zqx2")] {
        press(&compositor, code);
        assert_eq!(chosen().as_deref(), Some(id));
    }
    keep(&compositor, "home-chosen");
    press(&compositor, enter);
    wait_for("the second to open", || marks.join("2").exists().then_some(()));
    assert!(!marks.join("1").exists());
}

/// A picture for a person to look at, when `SUBLINE_CHECK_SHOTS` names a folder.
fn keep(c: &Compositor, name: &str) {
    if let Some(dir) = std::env::var_os("SUBLINE_CHECK_SHOTS") {
        let dir = std::path::PathBuf::from(dir);
        fs::create_dir_all(&dir).unwrap();
        c.wait_still();
        c.send(Request::Screenshot { path: dir.join(format!("{name}.png")), output: None, shown: false });
    }
}

#[test]
fn a_held_app_opens_its_menu() {
    let compositor = Compositor::start_rotated("952x1520", 0);
    let (apps, marks) = (compositor.data_home().join("applications"), compositor.dir().join("launched"));
    fs::create_dir_all(&apps).unwrap();
    fs::create_dir_all(&marks).unwrap();
    let entry = format!("[Desktop Entry]\nType=Application\nName=AAA Menu\nExec=true\nActions=new;\n[Desktop Action new]\nName=New Thing\nExec=touch {}/new\n", marks.display());
    fs::write(apps.join("test.menu.desktop"), entry).unwrap();
    fs::write(apps.join("test.hide.desktop"), "[Desktop Entry]\nType=Application\nName=AAB Hide\nExec=true\n").unwrap();
    wait_for("home", || (compositor.state().view == View::Home).then_some(()));
    let icon = |id: &str| {
        let r = wait_for(id, || match compositor.send(Request::HomeApps) {
            Response::HomeApps(apps) => apps.into_iter().find(|a| a.id == id).map(|a| a.rect),
            _ => None,
        });
        compositor.at_px((r[0] as f64 + r[2] as f64 / 2.0, r[1] as f64 + r[3] as f64 / 2.0))
    };
    let menu = || match compositor.send(Request::HomeMenu) {
        Response::HomeMenu(rows) => rows,
        other => panic!("unexpected {other:?}"),
    };
    let hold = |id: &str| {
        let at = icon(id);
        compositor.replay_events(&[(0, 0, "down", at)]);
        compositor.wait_held();
        compositor.replay_events(&[(700_000, 0, "up", at)]);
        wait_for("the menu", || (!menu().is_empty()).then(menu))
    };
    let choose = |rows: &[subline_ipc::ControlHit], name: &str| {
        let r = rows.iter().find(|h| h.name == name).unwrap_or_else(|| panic!("no {name} in {rows:?}")).rect;
        compositor.tap(compositor.at_px((r[0] as f64 + r[2] as f64 / 2.0, r[1] as f64 + r[3] as f64 / 2.0)));
    };
    compositor.wait_still();

    let rows = hold("test.menu");
    assert_eq!(rows.iter().map(|h| h.name.as_str()).collect::<Vec<_>>(), ["New Thing", "독에 고정", "홈에서 숨기기"]);
    assert_eq!(compositor.state().view, View::Home, "letting go keeps the menu, opening nothing");
    keep(&compositor, "home-menu");
    compositor.tap(compositor.at_px((900.0, 1300.0)));
    wait_for("the menu to close", || menu().is_empty().then_some(()));
    assert_eq!(compositor.state().view, View::Home, "a tap away only closes it");

    choose(&hold("test.menu"), "독에 고정");
    wait_for("pinned", || compositor.config_text().contains("test.menu").then_some(()));
    choose(&hold("test.hide"), "홈에서 숨기기");
    wait_for("hidden", || (!home_ids(&compositor).iter().any(|id| id == "test.hide")).then_some(()));
    assert!(compositor.config_text().contains("hidden"));
    let rows = hold("test.menu");
    assert!(rows.iter().any(|h| h.name == "독에서 고정 해제"), "pinned, it unpins");
    choose(&rows, "New Thing");
    wait_for("the action", || marks.join("new").exists().then_some(()));
}

#[test]
fn an_app_dragged_from_home_onto_the_dock_is_pinned() {
    let compositor = Compositor::start_rotated("952x1520", 0);
    let apps = compositor.data_home().join("applications");
    fs::create_dir_all(&apps).unwrap();
    for (id, name) in [("test.one", "AAA One"), ("test.two", "AAB Two")] {
        fs::write(apps.join(format!("{id}.desktop")), format!("[Desktop Entry]\nType=Application\nName={name}\nExec=true\n")).unwrap();
    }
    wait_for("home", || (compositor.state().view == View::Home).then_some(()));
    let icon = |id: &str| {
        let r = wait_for(id, || match compositor.send(Request::HomeApps) {
            Response::HomeApps(apps) => apps.into_iter().find(|a| a.id == id).map(|a| a.rect),
            _ => None,
        });
        (r[0] as f64 + r[2] as f64 / 2.0, r[1] as f64 + r[3] as f64 / 2.0)
    };
    let drag = |id: &str, to: (f64, f64)| {
        let from = icon(id);
        compositor.replay_events(&[(0, 0, "down", compositor.at_px(from))]);
        compositor.wait_held();
        let steps: Vec<_> = (1..=12)
            .map(|i| {
                let f = i as f64 / 12.0;
                (700_000 + i * 16_000, 0, "motion", compositor.at_px((from.0 + (to.0 - from.0) * f, from.1 + (to.1 - from.1) * f)))
            })
            .collect();
        compositor.replay_events(&steps);
        compositor.replay_events(&[(900_000, 0, "up", compositor.at_px(to))]);
        compositor.wait_still();
    };
    compositor.wait_still();

    drag("test.one", (476.0, 900.0));
    assert!(!compositor.config_text().contains("test.one"), "let go over home, nothing is pinned");
    assert_eq!(compositor.state().view, View::Home);
    drag("test.one", (476.0, 1466.0));
    wait_for("pinned", || compositor.config_text().contains("\"test.one\"").then_some(()));
    // The dock now holds one, centered: its left half takes the new one before it.
    drag("test.two", (430.0, 1466.0));
    wait_for("pinned first", || compositor.config_text().contains(r#"pinned = ["test.two", "test.one"]"#).then_some(()));
    drag("test.one", (476.0, 900.0));
    assert!(compositor.config_text().contains(r#"pinned = ["test.two", "test.one"]"#), "a pinned app dragged off home and let go away stays");
}
