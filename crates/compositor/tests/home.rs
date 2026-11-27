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
    for (id, name, extra) in [
        ("test.gnome", "AAA Gnome", "OnlyShowIn=GNOME;\n"),
        ("test.plain", "AAB Plain", ""),
        ("test.not", "AAC Not", "NotShowIn=subline;\n"),
    ] {
        fs::write(
            data.join(format!("applications/{id}.desktop")),
            format!("[Desktop Entry]\nType=Application\nName={name}\nExec=true\n{extra}"),
        )
        .unwrap();
    }
    let compositor = Compositor::new("952x1520")
        .envs(&[("XDG_DATA_HOME", &data)])
        .start();
    wait_for("home", || {
        (compositor.state().view == View::Home).then_some(())
    });
    compositor.wait_still();
    let ids = home_ids(&compositor);
    assert_eq!(
        &ids[..2],
        ["test.gnome", "test.plain"],
        "OnlyShowIn of another desktop is shown"
    );
    assert!(
        !ids.iter().any(|id| id == "test.not"),
        "NotShowIn=subline is not"
    );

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
        compositor.send(Request::KeyTap { code });
    };
    let compositor = Compositor::start("1520x952");
    let _a = TestWindow::open(&compositor.wayland, "test.a", 0xff808080);
    wait_for("a", || {
        (compositor.focused_app()? == "test.a").then_some(())
    });
    // The first window takes the cell view once it has drawn.
    wait_for("the cell view", || {
        (compositor.state().view == View::Cell).then_some(())
    });
    compositor.wait_still();
    compositor.action(Action::Home);
    wait_for("home", || {
        (compositor.state().view == View::Home).then_some(())
    });
    compositor.wait_still();
    let all = home_ids(&compositor);
    assert!(!all.is_empty());

    for code in [16, 45, 16] {
        press(&compositor, code);
    }
    wait_for("the search to leave nothing", || {
        home_ids(&compositor).is_empty().then_some(())
    });
    press(&compositor, ESC);
    wait_for("the search to end", || {
        (home_ids(&compositor) == all).then_some(())
    });
    assert_eq!(
        compositor.state().view,
        View::Home,
        "the first Esc ends only the search"
    );

    press(&compositor, ESC);
    wait_for("the cell view", || {
        (compositor.state().view == View::Cell).then_some(())
    });
    assert_eq!(compositor.focused_app().as_deref(), Some("test.a"));
    press(&compositor, ESC);
    compositor.wait_still();
    assert_eq!(
        compositor.state().view,
        View::Cell,
        "Esc on the cell view is the app's"
    );
}

#[test]
fn apps_installed_and_removed_show_without_a_restart() {
    let compositor = Compositor::start("952x1520");
    let apps = compositor.data_home().join("applications");
    fs::create_dir_all(&apps).unwrap();
    wait_for("home", || {
        (compositor.state().view == View::Home).then_some(())
    });
    compositor.wait_still();
    assert!(!home_ids(&compositor).iter().any(|id| id == "test.new"));

    let entry = apps.join("test.new.desktop");
    fs::write(
        apps.join("test.new.tmp"),
        "[Desktop Entry]\nType=Application\nName=AAA New\nExec=true\n",
    )
    .unwrap();
    fs::rename(apps.join("test.new.tmp"), &entry).unwrap();
    wait_for("the new app", || {
        (home_ids(&compositor).first()? == "test.new").then_some(())
    });
    fs::remove_file(&entry).unwrap();
    wait_for("it to go", || {
        (!home_ids(&compositor).iter().any(|id| id == "test.new")).then_some(())
    });
}

#[test]
fn arrow_keys_pick_what_enter_opens() {
    const RIGHT_ALT: u32 = 100;
    let (z, q, x, left, right, down, enter) = (44, 16, 45, 105, 106, 108, 28);
    let press = |compositor: &Compositor, code: u32| {
        compositor.send(Request::KeyTap { code });
    };
    let compositor = Compositor::start("952x1520");
    let (apps, marks) = (
        compositor.data_home().join("applications"),
        compositor.dir().join("launched"),
    );
    fs::create_dir_all(&apps).unwrap();
    fs::create_dir_all(&marks).unwrap();
    for n in 1..=3 {
        fs::write(
            apps.join(format!("test.zqx{n}.desktop")),
            format!(
                "[Desktop Entry]\nType=Application\nName=Zqx {n}\nExec=touch {}/{n}\n",
                marks.display()
            ),
        )
        .unwrap();
    }
    wait_for("home", || {
        (compositor.state().view == View::Home).then_some(())
    });
    let chosen = || match compositor.send(Request::HomeApps) {
        Response::HomeApps(apps) => apps.into_iter().find(|a| a.chosen).map(|a| a.id),
        other => panic!("unexpected {other:?}"),
    };
    wait_for("the apps", || {
        home_ids(&compositor)
            .iter()
            .any(|id| id == "test.zqx3")
            .then_some(())
    });
    assert_eq!(chosen(), None, "nothing is picked before a key");
    if compositor.state().osk_hangul {
        press(&compositor, RIGHT_ALT);
        wait_for("Latin", || (!compositor.state().osk_hangul).then_some(()));
    }

    for code in [z, q, x] {
        press(&compositor, code);
    }
    wait_for("the search", || {
        (home_ids(&compositor).len() == 3).then_some(())
    });
    assert_eq!(
        chosen().as_deref(),
        Some("test.zqx1"),
        "a search picks its first"
    );
    for (code, id) in [
        (right, "test.zqx2"),
        (right, "test.zqx3"),
        (right, "test.zqx3"),
        (left, "test.zqx2"),
        (down, "test.zqx2"),
    ] {
        press(&compositor, code);
        assert_eq!(chosen().as_deref(), Some(id));
    }
    compositor.keep_still("home-chosen");
    press(&compositor, enter);
    wait_for("the second to open", || {
        marks.join("2").exists().then_some(())
    });
    assert!(!marks.join("1").exists());
}

#[test]
fn a_held_app_opens_its_menu() {
    let compositor = Compositor::start("952x1520");
    let (apps, marks) = (
        compositor.data_home().join("applications"),
        compositor.dir().join("launched"),
    );
    fs::create_dir_all(&apps).unwrap();
    fs::create_dir_all(&marks).unwrap();
    let entry = format!(
        "[Desktop Entry]\nType=Application\nName=AAA Menu\nExec=true\nActions=new;\n[Desktop Action new]\nName=New Thing\nExec=touch {}/new\n",
        marks.display()
    );
    fs::write(apps.join("test.menu.desktop"), entry).unwrap();
    fs::write(
        apps.join("test.hide.desktop"),
        "[Desktop Entry]\nType=Application\nName=AAB Hide\nExec=true\n",
    )
    .unwrap();
    wait_for("home", || {
        (compositor.state().view == View::Home).then_some(())
    });
    let icon = |id: &str| {
        let r = wait_for(id, || match compositor.send(Request::HomeApps) {
            Response::HomeApps(apps) => apps.into_iter().find(|a| a.id == id).map(|a| a.rect),
            _ => None,
        });
        compositor.at_px((
            r[0] as f64 + r[2] as f64 / 2.0,
            r[1] as f64 + r[3] as f64 / 2.0,
        ))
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
        let r = rows
            .iter()
            .find(|h| h.name == name)
            .unwrap_or_else(|| panic!("no {name} in {rows:?}"))
            .rect;
        compositor.tap(compositor.at_px((
            r[0] as f64 + r[2] as f64 / 2.0,
            r[1] as f64 + r[3] as f64 / 2.0,
        )));
    };
    compositor.wait_still();

    let rows = hold("test.menu");
    assert_eq!(
        rows.iter().map(|h| h.name.as_str()).collect::<Vec<_>>(),
        ["New Thing", "독에 고정", "홈에서 숨기기"]
    );
    assert_eq!(
        compositor.state().view,
        View::Home,
        "letting go keeps the menu, opening nothing"
    );
    compositor.keep_still("home-menu");
    compositor.tap(compositor.at_px((900.0, 1300.0)));
    wait_for("the menu to close", || menu().is_empty().then_some(()));
    assert_eq!(
        compositor.state().view,
        View::Home,
        "a tap away only closes it"
    );

    choose(&hold("test.menu"), "독에 고정");
    wait_for("pinned", || {
        compositor.config_text().contains("test.menu").then_some(())
    });
    choose(&hold("test.hide"), "홈에서 숨기기");
    wait_for("hidden", || {
        (!home_ids(&compositor).iter().any(|id| id == "test.hide")).then_some(())
    });
    assert!(compositor.config_text().contains("hidden"));
    let rows = hold("test.menu");
    assert!(
        rows.iter().any(|h| h.name == "독에서 고정 해제"),
        "pinned, it unpins"
    );
    choose(&rows, "New Thing");
    wait_for("the action", || marks.join("new").exists().then_some(()));
}

#[test]
fn a_held_apps_menu_comes_and_goes_leaving_nothing() {
    let compositor = Compositor::start("952x1520");
    let apps = compositor.data_home().join("applications");
    fs::create_dir_all(&apps).unwrap();
    fs::write(
        apps.join("test.menu.desktop"),
        "[Desktop Entry]\nType=Application\nName=AAA Menu\nExec=true\n",
    )
    .unwrap();
    wait_for("home", || {
        (compositor.state().view == View::Home).then_some(())
    });
    let rect = || match compositor.send(Request::HomeApps) {
        Response::HomeApps(apps) => apps
            .into_iter()
            .find(|a| a.id == "test.menu")
            .map(|a| a.rect),
        _ => None,
    };
    wait_for("the app", rect);
    // Where it lies once the grid has taken it in, not while it does.
    compositor.wait_still();
    let r = rect().unwrap();
    let at = compositor.at_px((
        r[0] as f64 + r[2] as f64 / 2.0,
        r[1] as f64 + r[3] as f64 / 2.0,
    ));
    let before = compositor.screenshot();

    compositor.replay_events(&[(0, 0, "down", at)]);
    compositor.wait_held();
    compositor.replay_events(&[(700_000, 0, "up", at)]);
    wait_for("the menu shows", || {
        (!compositor.screenshot().same(&before)).then_some(())
    });
    compositor.wait_still();
    compositor.tap(compositor.at_px((900.0, 1300.0)));
    wait_for("faded out all the way, nothing of it left", || {
        compositor.screenshot().same(&before).then_some(())
    });
}

#[test]
fn an_app_dragged_from_home_onto_the_dock_is_pinned() {
    let compositor = Compositor::start("952x1520");
    let apps = compositor.data_home().join("applications");
    fs::create_dir_all(&apps).unwrap();
    for (id, name) in [("test.one", "AAA One"), ("test.two", "AAB Two")] {
        fs::write(
            apps.join(format!("{id}.desktop")),
            format!("[Desktop Entry]\nType=Application\nName={name}\nExec=true\n"),
        )
        .unwrap();
    }
    wait_for("home", || {
        (compositor.state().view == View::Home).then_some(())
    });
    let icon = |id: &str| {
        let r = wait_for(id, || match compositor.send(Request::HomeApps) {
            Response::HomeApps(apps) => apps.into_iter().find(|a| a.id == id).map(|a| a.rect),
            _ => None,
        });
        (
            r[0] as f64 + r[2] as f64 / 2.0,
            r[1] as f64 + r[3] as f64 / 2.0,
        )
    };
    let drag = |id: &str, to: (f64, f64)| {
        let from = icon(id);
        compositor.replay_events(&[(0, 0, "down", compositor.at_px(from))]);
        compositor.wait_held();
        let steps: Vec<_> = (1..=12)
            .map(|i| {
                let f = i as f64 / 12.0;
                (
                    700_000 + i * 16_000,
                    0,
                    "motion",
                    compositor.at_px((from.0 + (to.0 - from.0) * f, from.1 + (to.1 - from.1) * f)),
                )
            })
            .collect();
        compositor.replay_events(&steps);
        compositor.replay_events(&[(900_000, 0, "up", compositor.at_px(to))]);
        compositor.wait_still();
    };
    compositor.wait_still();

    drag("test.one", (476.0, 900.0));
    assert!(
        !compositor.config_text().contains("test.one"),
        "let go over home, nothing is pinned"
    );
    assert_eq!(compositor.state().view, View::Home);
    drag("test.one", (476.0, 1466.0));
    wait_for("pinned", || {
        compositor
            .config_text()
            .contains("\"test.one\"")
            .then_some(())
    });
    // The dock now holds one, centered: its left half takes the new one before it.
    drag("test.two", (430.0, 1466.0));
    wait_for("pinned first", || {
        compositor
            .config_text()
            .contains(r#"pinned = ["test.two", "test.one"]"#)
            .then_some(())
    });
    drag("test.one", (476.0, 900.0));
    assert!(
        compositor
            .config_text()
            .contains(r#"pinned = ["test.two", "test.one"]"#),
        "a pinned app dragged off home and let go away stays"
    );
}

fn found(compositor: &Compositor) -> Vec<subline_ipc::HomeRow> {
    match compositor.send(Request::HomeFound) {
        Response::HomeFound(rows) => rows,
        other => panic!("unexpected {other:?}"),
    }
}

/// Types `codes` on home's search, Latin.
fn type_keys(compositor: &Compositor, codes: &[u32]) {
    const RIGHT_ALT: u32 = 100;
    let press = |code: u32| {
        compositor.send(Request::KeyTap { code });
    };
    if compositor.state().osk_hangul {
        press(RIGHT_ALT);
        wait_for("Latin", || (!compositor.state().osk_hangul).then_some(()));
    }
    for &code in codes {
        press(code);
    }
}

#[test]
fn the_search_answers_arithmetic_and_runs_commands() {
    let (seven, minus, two, enter, esc, shift, dot, t, r, u, e) =
        (8, 12, 3, 28, 1, 42, 52, 20, 19, 22, 18);
    let compositor = Compositor::start("952x1520");
    wait_for("home", || {
        (compositor.state().view == View::Home).then_some(())
    });
    compositor.wait_still();

    type_keys(&compositor, &[seven, minus, two]);
    let rows = wait_for("the answer", || {
        found(&compositor)
            .first()
            .filter(|r| r.title == "= 5")
            .cloned()
    });
    assert!(rows.chosen, "the answer is first, so Enter takes it");
    assert_eq!(rows.note, "계산기");
    type_keys(&compositor, &[enter]);
    wait_for("copied", || {
        (found(&compositor).first()?.note == "복사함").then_some(())
    });
    assert_eq!(compositor.state().view, View::Home, "copying stays on home");

    type_keys(&compositor, &[esc]);
    wait_for("the search to end", || {
        found(&compositor).is_empty().then_some(())
    });
    compositor.send(Request::Key {
        code: shift,
        pressed: true,
    });
    type_keys(&compositor, &[dot]);
    compositor.send(Request::Key {
        code: shift,
        pressed: false,
    });
    type_keys(&compositor, &[t, r, u, e]);
    let rows = wait_for("the command", || {
        Some(found(&compositor)).filter(|r| r.first().is_some_and(|r| r.title == "true"))
    });
    assert_eq!(rows[0].note, "명령 실행");
    assert!(home_ids(&compositor).is_empty(), "a command finds no apps");
    type_keys(&compositor, &[enter]);
    wait_for("the search to end", || {
        found(&compositor).is_empty().then_some(())
    });
}

#[test]
fn the_search_finds_open_windows() {
    let compositor = Compositor::start("952x1520");
    let _a = TestWindow::open(&compositor.wayland, "test.findme", 0xff808080);
    wait_for("a", || {
        (compositor.focused_app()? == "test.findme").then_some(())
    });
    let _b = TestWindow::open(&compositor.wayland, "test.other", 0xff606060);
    wait_for("b", || {
        (compositor.focused_app()? == "test.other").then_some(())
    });
    wait_for("the cell view", || {
        (compositor.state().view == View::Cell).then_some(())
    });
    compositor.wait_still();
    compositor.action(Action::Home);
    wait_for("home", || {
        (compositor.state().view == View::Home).then_some(())
    });
    compositor.wait_still();
    type_keys(&compositor, &[33, 23, 49, 32, 50, 18]);
    let row = wait_for("the window", || {
        found(&compositor).into_iter().find(|r| r.title == "findme")
    });
    assert_eq!(
        found(&compositor).len(),
        1,
        "only the window with every word"
    );
    compositor.tap(compositor.at_px((
        row.rect[0] as f64 + 40.0,
        row.rect[1] as f64 + row.rect[3] as f64 / 2.0,
    )));
    wait_for("its window", || {
        (compositor.focused_app()? == "test.findme").then_some(())
    });
    wait_for("the cell view", || {
        (compositor.state().view == View::Cell).then_some(())
    });
}

#[test]
fn the_search_finds_settings_and_opens_the_settings_app_there() {
    use std::os::unix::fs::PermissionsExt;
    let bin = std::env::temp_dir().join(format!("subline-home-settings-{}", std::process::id()));
    let _ = fs::remove_dir_all(&bin);
    fs::create_dir_all(&bin).unwrap();
    let app = bin.join("subline-settings");
    fs::write(
        &app,
        "#!/bin/sh\nif [ \"$1\" = --search-index ]; then cat \"$0.json\"; else echo \"$@\" > \"$0.args\"; fi\n",
    )
    .unwrap();
    fs::set_permissions(&app, fs::Permissions::from_mode(0o755)).unwrap();
    fs::write(
        bin.join("subline-settings.json"),
        r#"[{"page":"haptics","key":"haptics.enabled","title":"진동","place":"소리와 진동","icon":"","words":"진동\nzqvib"},
            {"page":"wifi","key":null,"title":"Wi-Fi","place":"연결","icon":"","words":"wi-fi\nwifi"}]"#,
    )
    .unwrap();
    let mut path = std::ffi::OsString::from(&bin);
    path.push(":");
    path.push(std::env::var_os("PATH").unwrap_or_default());
    let compositor = Compositor::new("952x1520")
        .envs(&[("PATH", std::path::Path::new(&path))])
        .start();
    wait_for("home", || {
        (compositor.state().view == View::Home).then_some(())
    });
    compositor.wait_still();

    type_keys(&compositor, &[44, 16, 47, 23, 48]);
    let row = wait_for("the setting", || {
        found(&compositor).into_iter().find(|r| r.title == "진동")
    });
    assert_eq!(row.note, "소리와 진동", "under the page it is on");
    assert_eq!(found(&compositor).len(), 1, "only what has the word");
    compositor.tap(compositor.at_px((
        row.rect[0] as f64 + 40.0,
        row.rect[1] as f64 + row.rect[3] as f64 / 2.0,
    )));
    let args = wait_for("the settings app asked for the page", || {
        fs::read_to_string(bin.join("subline-settings.args")).ok()
    });
    assert_eq!(args.trim(), "--page haptics --key haptics.enabled");
    wait_for("the search to end", || {
        found(&compositor).is_empty().then_some(())
    });
}

#[test]
fn apps_opened_come_first_in_a_row_of_their_own() {
    let compositor = Compositor::start("952x1520");
    let apps = compositor.data_home().join("applications");
    fs::create_dir_all(&apps).unwrap();
    for (id, name) in [("test.zz1", "ZZZ One"), ("test.zz2", "ZZZ Two")] {
        fs::write(
            apps.join(format!("{id}.desktop")),
            format!("[Desktop Entry]\nType=Application\nName={name}\nExec=true\n"),
        )
        .unwrap();
    }
    wait_for("home", || {
        (compositor.state().view == View::Home).then_some(())
    });
    let targets = || match compositor.send(Request::HomeApps) {
        Response::HomeApps(apps) => apps,
        other => panic!("unexpected {other:?}"),
    };
    wait_for("the apps", || {
        targets().iter().any(|a| a.id == "test.zz2").then_some(())
    });
    compositor.wait_still();
    assert!(!targets().iter().any(|a| a.frequent), "nothing opened yet");
    let open = |id: &str| {
        let r = targets()
            .into_iter()
            .find(|a| a.id == id && !a.frequent)
            .unwrap_or_else(|| panic!("no {id}"))
            .rect;
        compositor.tap(compositor.at_px((r[0] as f64 + 30.0, r[1] as f64 + 30.0)));
    };
    // Scrolled out of sight at the bottom: the search brings them up.
    type_keys(&compositor, &[44, 44]);
    wait_for("the search", || (targets().len() == 2).then_some(()));
    open("test.zz2");
    // The app has its tile on the cell view at once; the row is home's.
    wait_for("its tile", || {
        (compositor.state().view == View::Cell).then_some(())
    });
    compositor.action(Action::Home);
    let frequent = || {
        targets()
            .into_iter()
            .filter(|a| a.frequent)
            .map(|a| a.id)
            .collect::<Vec<_>>()
    };
    wait_for("a frequent row", || {
        (frequent() == ["test.zz2"]).then_some(())
    });

    compositor.configure("[home]\nfrequent = false\n");
    wait_for("no row", || frequent().is_empty().then_some(()));
    assert!(
        fs::read_to_string(compositor.dir().join("subline/launches.json"))
            .unwrap()
            .contains("test.zz2")
    );
}

#[test]
fn a_command_palette_after_the_prompt() {
    let (shift, dot, enter) = (42, 52, 28);
    let compositor = Compositor::new("952x1520")
        .config("[home]\ncommands = [{ name = \"Zap Notes\", run = \"true\" }]\n")
        .start();
    wait_for("home", || {
        (compositor.state().view == View::Home).then_some(())
    });
    compositor.wait_still();
    type_keys(&compositor, &[]);
    compositor.send(Request::Key {
        code: shift,
        pressed: true,
    });
    type_keys(&compositor, &[dot]);
    compositor.send(Request::Key {
        code: shift,
        pressed: false,
    });
    let rows = wait_for("the palette", || {
        Some(found(&compositor)).filter(|r| !r.is_empty())
    });
    assert_eq!(
        (rows[0].title.as_str(), rows[0].note.as_str()),
        ("Zap Notes", "true"),
        "one's own first"
    );
    assert_eq!(
        rows[1].title, "독 열고 닫기",
        "then the shell's actions, those of a window last: {rows:?}"
    );
    assert!(!rows.iter().any(|r| r.title == "홈"), "but not home");
    assert!(
        !rows.iter().any(|r| r.chosen),
        "the prompt alone picks nothing"
    );
    assert!(home_ids(&compositor).is_empty(), "nor shows apps");

    type_keys(&compositor, &[24, 47, 18, 19]);
    let rows = wait_for("the filter", || {
        Some(found(&compositor)).filter(|r| r.first().is_some_and(|r| r.title == "오버뷰"))
    });
    assert!(rows[0].chosen);
    assert_eq!(
        rows.last().unwrap().title,
        "over",
        "and what was typed, to run"
    );
    type_keys(&compositor, &[enter]);
    wait_for("the overview", || {
        (compositor.state().view == View::Overview).then_some(())
    });
}

#[test]
fn the_terminal_chosen_in_the_settings_opens() {
    let compositor = Compositor::start("952x1520");
    let (term, mark) = (
        compositor.dir().join("my-term"),
        compositor.dir().join("opened"),
    );
    fs::write(
        &term,
        format!("#!/bin/sh\necho \"opened $*\" > {}\n", mark.display()),
    )
    .unwrap();
    fs::set_permissions(&term, std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();
    compositor.configure(&format!("[launch]\nterminal = \"{}\"\n", term.display()));

    compositor.action(Action::Terminal);
    let opened = wait_for("the terminal", || {
        fs::read_to_string(&mark).ok().filter(|t| t.ends_with('\n'))
    });
    assert_eq!(opened.trim(), "opened");
}

/// WCAG's relative luminance of an sRGB colour.
fn luminance([r, g, b]: [u8; 3]) -> f64 {
    let lin = |c: u8| {
        let c = c as f64 / 255.0;
        if c <= 0.04045 {
            c / 12.92
        } else {
            ((c + 0.055) / 1.055).powf(2.4)
        }
    };
    0.2126 * lin(r) + 0.7152 * lin(g) + 0.0722 * lin(b)
}

/// An app's name reads on a white background picture: its letters against what is right
/// around them, by WCAG's contrast, as much as body text needs (4.5:1).
#[test]
fn app_names_read_on_a_white_background() {
    let white = std::env::temp_dir().join(format!("subline-white-{}.png", std::process::id()));
    let mut encoder = png::Encoder::new(
        std::io::BufWriter::new(fs::File::create(&white).unwrap()),
        64,
        40,
    );
    encoder.set_color(png::ColorType::Rgb);
    encoder
        .write_header()
        .unwrap()
        .write_image_data(&[255; 64 * 40 * 3])
        .unwrap();
    let config = format!(
        "version = 1\n[background]\nimage = \"{}\"\n[empty]\ncontent = \"home\"\n",
        white.display()
    );
    let compositor = Compositor::new("1520x952").config(&config).start();
    let apps = compositor.data_home().join("applications");
    fs::create_dir_all(&apps).unwrap();
    fs::write(
        apps.join("test.tmp"),
        "[Desktop Entry]\nType=Application\nName=MMMMMMM\nExec=true\n",
    )
    .unwrap();
    fs::rename(apps.join("test.tmp"), apps.join("test.mmm.desktop")).unwrap();
    wait_for("home", || {
        (compositor.state().view == View::Home).then_some(())
    });
    let app = wait_for("the app", || match compositor.send(Request::HomeApps) {
        Response::HomeApps(apps) => apps.into_iter().find(|a| a.id == "test.mmm"),
        _ => None,
    });
    compositor.wait_still();
    let shot = wait_for("the picture", || {
        let shot = compositor.screenshot();
        (luminance(shot.pixel((4, 476))) > 0.3).then_some(shot)
    });
    let [x, y, w, h] = app.rect;
    let (cx, top) = ((x + w / 2) as usize, (y + h + 6) as usize);
    let mut lum: Vec<f64> = (top..top + 16)
        .flat_map(|y| (cx - 28..cx + 28).map(move |x| (x, y)))
        .map(|p| luminance(shot.pixel(p)))
        .collect();
    lum.sort_by(f64::total_cmp);
    let (around, letters) = (lum[lum.len() / 4], lum[lum.len() * 98 / 100]);
    let contrast = (letters + 0.05) / (around + 0.05);
    assert!(
        contrast >= 4.5,
        "the name's letters against what is around them: {contrast:.2}:1"
    );
    let bare = luminance(shot.pixel((4, 476)));
    assert!(
        bare < luminance([235; 3]),
        "the picture is dimmed while home shows: {bare:.2}"
    );
    let _ = fs::remove_file(&white);
}

#[test]
fn an_app_whose_command_fails_is_told_at_once() {
    let compositor = Compositor::start("952x1520");
    let apps = compositor.data_home().join("applications");
    fs::create_dir_all(&apps).unwrap();
    fs::write(
        apps.join("test.zqfail.desktop"),
        "[Desktop Entry]\nType=Application\nName=Zqfail\nExec=sh -c 'exit 7'\n",
    )
    .unwrap();
    wait_for("home", || {
        (compositor.state().view == View::Home).then_some(())
    });
    wait_for("the app", || {
        home_ids(&compositor)
            .iter()
            .any(|id| id == "test.zqfail")
            .then_some(())
    });
    if compositor.state().osk_hangul {
        compositor.send(Request::KeyTap { code: 100 });
        wait_for("Latin", || (!compositor.state().osk_hangul).then_some(()));
    }
    for code in [44, 16, 33, 30, 23, 38] {
        compositor.send(Request::KeyTap { code });
    }
    wait_for("the search", || {
        (home_ids(&compositor).len() == 1).then_some(())
    });
    compositor.send(Request::KeyTap { code: 28 });
    let note = wait_for("told that it did not open", || {
        compositor
            .state()
            .notification_list
            .into_iter()
            .find(|n| n.app == "Zqfail")
    });
    assert_eq!(
        (note.summary.as_str(), note.body.as_str()),
        ("열지 못했어요", "종료 코드 7")
    );
}

#[test]
fn categories_group_the_grid_and_the_button_turns_them_off() {
    let compositor = Compositor::start("952x1520");
    let apps = compositor.data_home().join("applications");
    fs::create_dir_all(&apps).unwrap();
    for (id, name) in [
        ("test.ca", "AAA One"),
        ("test.cb", "AAB Two"),
        ("test.cc", "AAC Three"),
        ("test.cd", "AAD Four"),
    ] {
        fs::write(
            apps.join(format!("{id}.desktop")),
            format!("[Desktop Entry]\nType=Application\nName={name}\nExec=true\n"),
        )
        .unwrap();
    }
    wait_for("home", || {
        (compositor.state().view == View::Home).then_some(())
    });
    wait_for("the apps", || {
        home_ids(&compositor)
            .iter()
            .any(|id| id == "test.cd")
            .then_some(())
    });
    let buttons = || match compositor.send(Request::HomeButtons) {
        Response::HomeButtons(b) => b,
        other => panic!("unexpected {other:?}"),
    };
    assert!(buttons().is_empty(), "no button without categories");
    let ours = |ids: Vec<String>| {
        ids.into_iter()
            .filter(|id| id.starts_with("test.c"))
            .collect::<Vec<_>>()
    };

    // Written order, an app in two, a hidden one left out, a name in no category last.
    compositor.configure("[home]\nhidden = [\"test.cb\"]\n\n[[home.categories]]\nname = \"Mine\"\napps = [\"test.cc\", \"test.ca.desktop\", \"test.cb\", \"gone\"]\n\n[[home.categories]]\nname = \"Also\"\napps = [\"TEST.CA\"]\n\n[[home.categories]]\nname = \"Empty\"\napps = [\"test.cb\"]\n");
    compositor.wait_still();
    let ids = home_ids(&compositor);
    assert_eq!(&ids[..3], ["test.cc", "test.ca", "test.ca"], "{ids:?}");
    assert_eq!(
        ours(ids.clone()),
        ["test.cc", "test.ca", "test.ca", "test.cd"],
        "{ids:?}"
    );

    // A search is one list again.
    type_keys(&compositor, &[30, 30]);
    wait_for("the search", || {
        (ours(home_ids(&compositor)) == ["test.ca", "test.cc", "test.cd"]).then_some(())
    });
    compositor.send(Request::KeyTap { code: 1 });
    wait_for("no search", || {
        (home_ids(&compositor)[..3] == ["test.cc", "test.ca", "test.ca"]).then_some(())
    });

    let button = buttons();
    assert_eq!(button.len(), 1);
    let r = button[0].rect;
    compositor.tap(compositor.at_px((
        r[0] as f64 + r[2] as f64 / 2.0,
        r[1] as f64 + r[3] as f64 / 2.0,
    )));
    wait_for("one list by name", || {
        (ours(home_ids(&compositor)) == ["test.ca", "test.cc", "test.cd"]).then_some(())
    });
    assert!(
        compositor.config_text().contains("categorize = false"),
        "{}",
        compositor.config_text()
    );
}

#[test]
fn home_over_windows_is_a_panel_when_set_and_an_empty_cells_is_the_screen() {
    let compositor = Compositor::start("1600x1000");
    let apps = compositor.data_home().join("applications");
    fs::create_dir_all(&apps).unwrap();
    for i in 0..30 {
        fs::write(
            apps.join(format!("test.p{i:02}.desktop")),
            format!("[Desktop Entry]\nType=Application\nName=PPP {i:02}\nExec=true\n"),
        )
        .unwrap();
    }
    compositor.configure("[home]\nstyle = \"window\"\nwindow_width = 0.6\n");
    let span = || {
        let apps = match compositor.send(Request::HomeApps) {
            Response::HomeApps(apps) => apps,
            other => panic!("unexpected {other:?}"),
        };
        let left = apps.iter().map(|a| a.rect[0]).min().unwrap();
        let right = apps.iter().map(|a| a.rect[0] + a.rect[2]).max().unwrap();
        (left, right)
    };
    wait_for("home", || {
        (compositor.state().view == View::Home).then_some(())
    });
    wait_for("the apps", || match compositor.send(Request::HomeApps) {
        Response::HomeApps(apps) => apps.iter().any(|a| a.id == "test.p29").then_some(()),
        _ => None,
    });
    compositor.wait_still();
    let (left, _) = span();
    assert!(
        left < 320,
        "an empty cell's home is the whole screen: {left}"
    );

    let _a = TestWindow::open(&compositor.wayland, "test.a", 0xff808080);
    wait_for("the cell view", || {
        (compositor.state().view == View::Cell).then_some(())
    });
    compositor.wait_still();
    compositor.action(Action::Home);
    wait_for("home", || {
        (compositor.state().view == View::Home).then_some(())
    });
    compositor.wait_still();
    let (left, right) = span();
    assert!(
        left >= 320 && right <= 1280,
        "in the panel 960 wide in the middle: {left}..{right}"
    );

    compositor.configure("[home]\nstyle = \"window\"\nwindow_width = 0.3\n");
    compositor.wait_still();
    let (left, right) = span();
    assert!(
        left >= 560 && right <= 1040,
        "narrowed while it shows, to 480 in the middle: {left}..{right}"
    );
    let columns: std::collections::BTreeSet<i32> = match compositor.send(Request::HomeApps) {
        Response::HomeApps(apps) => apps.iter().map(|a| a.rect[0]).collect(),
        other => panic!("unexpected {other:?}"),
    };
    assert!(columns.len() >= 3, "three apps across still: {columns:?}");

    compositor.configure("[home]\nstyle = \"full\"\n");
    compositor.wait_still();
    assert!(span().0 < 320, "the whole screen again");
}

#[test]
fn home_opened_right_after_its_style_was_written_opens_in_that_style() {
    let compositor = Compositor::start("1600x1000");
    let _a = TestWindow::open(&compositor.wayland, "test.a", 0xff808080);
    wait_for("the cell view", || {
        (compositor.state().view == View::Cell).then_some(())
    });
    compositor.wait_still();
    // As the settings app does: the file, then word that it is written, and the key at once.
    compositor.settings_write("[home]\nstyle = \"window\"\n");
    compositor.send(Request::SettingsWritten);
    compositor.action(Action::Home);
    let mut zooms = Vec::new();
    wait_for("home", || {
        let state = compositor.state();
        zooms.push(state.displays[0].zoom);
        (state.view == View::Home && !state.animating).then_some(())
    });
    assert!(
        zooms.iter().all(|z| *z == 1000),
        "a panel from the start, the windows never drawn back: {zooms:?}"
    );
}

#[test]
fn home_turned_into_a_panel_while_it_shows_brings_the_windows_back_to_their_size() {
    let compositor = Compositor::start("1600x1000");
    let _a = TestWindow::open(&compositor.wayland, "test.a", 0xff808080);
    wait_for("the cell view", || {
        (compositor.state().view == View::Cell).then_some(())
    });
    compositor.wait_still();
    compositor.action(Action::Home);
    wait_for("home", || {
        (compositor.state().view == View::Home).then_some(())
    });
    compositor.wait_still();
    assert!(
        compositor.state().displays[0].zoom < 1000,
        "the full screen home zooms the cell view out"
    );
    // As the settings app's change lands while home is opening.
    compositor.configure("[home]\nstyle = \"window\"\n");
    wait_for("the windows at their size", || {
        (compositor.state().displays[0].zoom == 1000).then_some(())
    });
    assert_eq!(compositor.state().view, View::Home);
}

#[test]
fn the_wheel_scrolls_homes_grid() {
    let compositor = Compositor::start("1600x1000");
    let apps = compositor.data_home().join("applications");
    fs::create_dir_all(&apps).unwrap();
    for i in 0..80 {
        fs::write(
            apps.join(format!("test.w{i:02}.desktop")),
            format!("[Desktop Entry]\nType=Application\nName=WWW {i:02}\nExec=true\n"),
        )
        .unwrap();
    }
    wait_for("home", || {
        (compositor.state().view == View::Home).then_some(())
    });
    let last = || match compositor.send(Request::HomeApps) {
        Response::HomeApps(apps) => apps
            .into_iter()
            .map(|a| a.id)
            .filter(|id| id.starts_with("test.w"))
            .max(),
        other => panic!("unexpected {other:?}"),
    };
    wait_for("the apps", || last().filter(|id| id.as_str() > "test.w00"));
    compositor.wait_still();
    let before = last();
    assert_ne!(
        before.as_deref(),
        Some("test.w79"),
        "the last app is out of sight"
    );
    for _ in 0..40 {
        compositor.send(Request::PointerAxis { dx: 0.0, dy: 120.0 });
    }
    wait_for("the grid scrolled to its end", || {
        (last().as_deref() == Some("test.w79")).then_some(())
    });
    for _ in 0..40 {
        compositor.send(Request::PointerAxis {
            dx: 0.0,
            dy: -120.0,
        });
    }
    compositor.wait_still();
    assert_eq!(last(), before, "and back up");
}
