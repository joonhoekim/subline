//! Home's grid: which installed apps it shows.

mod common;

use std::fs;

use common::{Compositor, wait_for};
use subline_ipc::{Request, Response, View};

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
