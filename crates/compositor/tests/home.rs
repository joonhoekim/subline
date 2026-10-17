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
