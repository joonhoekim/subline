//! An empty drawer has home in it: the search takes the keys as the drawer comes out, and what
//! is picked opens in the drawer.

mod common;

use common::{Compositor, client::TestWindow, wait_for};
use subline_ipc::{Action, DrawerState, HomeApp, Request, Response, View};

const ESC: u32 = 1;
const ENTER: u32 = 28;
const A: u32 = 30;
const ZERO: u32 = 11;
const FIVE: u32 = 6;
const Z: u32 = 44;
const Q: u32 = 16;
const RED: u32 = 0xffcc3333;
const GREEN: u32 = 0xff33cc33;
const BLUE: u32 = 0xff3333cc;

fn start() -> Compositor {
    Compositor::new("1520x952")
        .config("version = 1\n[drawer]\nside = \"right\"\n")
        .start()
}

fn open_drawer(c: &Compositor) {
    c.send(Request::Perform("drawer".into()));
    wait_for("the drawer at rest", || {
        drawer(c).filter(|d| d.open && !d.moving)
    });
}

fn drawer(c: &Compositor) -> Option<DrawerState> {
    c.state().drawers.into_iter().find(|d| d.drawer == 1)
}

fn shown(c: &Compositor) -> Vec<HomeApp> {
    match c.send(Request::HomeApps) {
        Response::HomeApps(apps) => apps,
        other => panic!("{other:?}"),
    }
}

fn tiled(c: &Compositor) -> Vec<String> {
    let state = c.state();
    let tiles = &state.current_cell().tiles;
    tiles
        .iter()
        .map(|t| t.window.app_id.clone().unwrap_or_default())
        .collect()
}

/// `5` in the test's apps finds one of them alone, as its name has it.
fn one_found(c: &Compositor) -> HomeApp {
    c.key_once(ZERO);
    c.key_once(FIVE);
    wait_for("the one app found", || {
        let apps = shown(c);
        (apps.len() == 1).then(|| apps[0].clone())
    })
}

#[test]
fn an_empty_drawer_shows_the_apps_and_takes_the_search_and_the_app_opened() {
    let c = start();
    let a = c.open("test.a", RED);
    c.wait_still();
    assert!(shown(&c).is_empty(), "no home over the window");
    open_drawer(&c);
    let d = drawer(&c).unwrap();
    assert!(d.keys, "the search has the keys");
    let [x, y, w, h] = d.rest;
    let apps = shown(&c);
    assert!(apps.len() > 3, "{apps:?}");
    for app in &apps {
        let [ax, ay, aw, ah] = app.rect;
        assert!(
            ax >= x && ay >= y && ax + aw <= x + w && ay + ah <= y + h,
            "{} lies in the drawer: {:?} in {:?}",
            app.id,
            app.rect,
            d.rest
        );
    }

    let app = one_found(&c);
    assert_eq!(app.id, "app-05");
    assert!(app.chosen, "Enter opens it");
    c.key_once(ENTER);
    wait_for("the search over", || (!drawer(&c)?.keys).then_some(()));
    assert_eq!(tiled(&c), ["test.a"], "no tile is kept for its window");
    assert!(shown(&c).is_empty(), "nothing more to pick while it opens");

    let _g = TestWindow::open(&c.wayland, "test.g", GREEN);
    let d = wait_for("the window in the drawer", || {
        drawer(&c).filter(|d| d.window.is_some())
    });
    assert_eq!(d.window.unwrap().app_id.as_deref(), Some("test.g"));
    assert!(drawer(&c).unwrap().keys, "and it has the keys");
    a.caught_up();
    assert!(
        a.text.keys.lock().unwrap().is_empty(),
        "the window under it heard nothing"
    );
}

#[test]
fn esc_clears_the_search_then_puts_the_drawer_away() {
    let c = start();
    let a = c.open("test.a", RED);
    c.wait_still();
    open_drawer(&c);
    one_found(&c);
    c.key_once(ESC);
    wait_for("every app again", || (shown(&c).len() > 1).then_some(()));
    assert!(drawer(&c).unwrap().keys);
    c.key_once(ESC);
    wait_for("the drawer away", || drawer(&c).is_none().then_some(()));
    a.caught_up();
    let before = a.text.keys.lock().unwrap().len();
    c.key_once(A);
    a.caught_up();
    assert!(
        a.text.keys.lock().unwrap().len() > before,
        "the window has the keys back"
    );
}

#[test]
fn a_press_outside_gives_the_keys_back_and_home_calls_them_into_the_drawer() {
    let c = start();
    let a = c.open("test.a", RED);
    c.wait_still();
    open_drawer(&c);
    one_found(&c);
    c.tap((0.2, 0.5));
    wait_for("the window has the keys", || {
        (!drawer(&c)?.keys).then_some(())
    });
    assert!(drawer(&c).unwrap().open, "the drawer stays out");
    assert!(shown(&c).is_empty(), "home's search is no drawer's now");
    a.caught_up();
    let before = a.text.keys.lock().unwrap().len();
    c.key_once(A);
    a.caught_up();
    assert!(a.text.keys.lock().unwrap().len() > before);

    c.action(Action::Home);
    let d = drawer(&c).unwrap();
    assert!(d.open && d.keys, "home is the drawer's: {d:?}");
    assert_eq!(c.state().view, View::Cell);
    assert!(shown(&c).len() > 1, "the search starts anew");
}

#[test]
fn an_app_tapped_opens_in_the_drawer_and_an_empty_place_does_not_put_it_away() {
    let c = start();
    let _a = c.open("test.a", RED);
    c.wait_still();
    open_drawer(&c);
    let [x, y, w, h] = drawer(&c).unwrap().rest;
    c.tap(c.at_px(((x + w - 4) as f64, (y + h - 4) as f64)));
    assert!(drawer(&c).unwrap().open);
    let app = shown(&c).into_iter().find(|a| a.id == "app-00").unwrap();
    c.tap_rect(app.rect);
    wait_for("the search over", || (!drawer(&c)?.keys).then_some(()));
    assert_eq!(tiled(&c), ["test.a"]);
    let _g = TestWindow::open(&c.wayland, "test.g", GREEN);
    wait_for("the window in the drawer", || {
        drawer(&c).and_then(|d| d.window)
    });
}

#[test]
fn over_home_the_drawer_has_the_search_and_home_the_rest() {
    let c = start();
    // On an empty cell home is the cell, and stays.
    open_drawer(&c);
    assert_eq!(c.state().view, View::Home);
    let [x, ..] = drawer(&c).unwrap().rest;
    assert!(shown(&c).iter().all(|a| a.rect[0] >= x));
    one_found(&c);
    c.tap((0.2, 0.2));
    wait_for("home has the search again", || {
        (!drawer(&c)?.keys).then_some(())
    });
    assert!(shown(&c).len() > 1);
    assert!(
        shown(&c).iter().any(|a| a.rect[0] < x),
        "on the whole screen"
    );
    c.key_once(ZERO);
    let d = drawer(&c).unwrap();
    assert!(d.open);

    // Called over windows, home gives way to the drawer that has it.
    let c = start();
    let _a = c.open("test.a", RED);
    c.wait_still();
    c.action(Action::Home);
    wait_for("home", || (c.state().view == View::Home).then_some(()));
    open_drawer(&c);
    assert_eq!(c.state().view, View::Cell);
    assert!(drawer(&c).unwrap().keys);
}

#[test]
fn an_open_window_found_goes_into_the_drawer() {
    let c = start();
    let _a = c.open("test.a", RED);
    let _q = c.open("test.zq", BLUE);
    c.wait_still();
    open_drawer(&c);
    c.key_once(Z);
    c.key_once(Q);
    let row = wait_for("the window found", || match c.send(Request::HomeFound) {
        Response::HomeFound(rows) => rows.into_iter().next(),
        _ => None,
    });
    c.tap_rect(row.rect);
    let d = wait_for("it in the drawer", || {
        drawer(&c).filter(|d| d.window.is_some())
    });
    assert_eq!(d.window.unwrap().app_id.as_deref(), Some("test.zq"));
    assert_eq!(tiled(&c), ["test.a"]);
    assert_eq!(c.state().view, View::Cell);
}

#[test]
fn home_is_not_drawn_anew_while_the_drawer_slides() {
    let c = start();
    let _a = c.open("test.a", RED);
    c.wait_still();
    open_drawer(&c);
    c.wait_still();
    let bakes = c.state().home_bakes;
    c.key_once(ESC);
    wait_for("the drawer away", || drawer(&c).is_none().then_some(()));
    c.wait_still();
    assert!(
        c.state().home_bakes <= bakes + 1,
        "{} bakes to slide away",
        c.state().home_bakes - bakes
    );
}

#[test]
fn a_key_that_moves_the_focus_takes_the_keys_from_the_search() {
    let c = start();
    let _a = c.open("test.a", RED);
    let _b = c.open("test.b", BLUE);
    c.wait_still();
    open_drawer(&c);
    assert!(drawer(&c).unwrap().keys);
    c.action(Action::FocusLeft);
    wait_for("the window beside has them", || {
        (!drawer(&c)?.keys && c.focused_app()? == "test.a").then_some(())
    });
    assert!(drawer(&c).unwrap().open);
}

/// `window` hears `Z` typed now.
fn hears(c: &Compositor, window: &TestWindow) -> bool {
    window.caught_up();
    let before = window.text.keys.lock().unwrap().len();
    c.key_once(Z);
    window.caught_up();
    window.text.keys.lock().unwrap().len() > before
}

#[test]
fn the_overview_ends_the_drawers_search() {
    let c = start();
    let a = c.open("test.a", RED);
    c.wait_still();
    open_drawer(&c);
    one_found(&c);
    c.action(Action::Overview);
    wait_for("the overview", || {
        (c.state().view == View::Overview).then_some(())
    });
    c.wait_still();
    c.key_once(ESC);
    wait_for("the cell", || (c.state().view == View::Cell).then_some(()));
    c.wait_still();
    assert_eq!(drawer(&c), None, "the drawer went");
    assert!(hears(&c, &a), "the window has the keys");
}

#[test]
fn close_window_puts_the_empty_drawer_away_not_the_window_under_it() {
    let c = start();
    let _a = c.open("test.a", RED);
    c.wait_still();
    open_drawer(&c);
    c.action(Action::CloseWindow);
    wait_for("the drawer away", || drawer(&c).is_none().then_some(()));
    c.wait_still();
    assert_eq!(tiled(&c), ["test.a"]);
}

#[test]
fn the_bar_gives_the_search_the_keys_back() {
    let c = start();
    let _a = c.open("test.a", RED);
    c.wait_still();
    open_drawer(&c);
    c.tap((0.2, 0.5));
    wait_for("the window has the keys", || {
        (!drawer(&c)?.keys).then_some(())
    });
    let [x, y, w, _] = drawer(&c).unwrap().rest;
    c.tap(c.at_px(((x + w / 2) as f64, (y + 12) as f64)));
    wait_for("the search has them", || drawer(&c)?.keys.then_some(()));
}

#[test]
fn a_wheel_over_home_behind_leaves_the_drawers_search_alone() {
    let c = start();
    open_drawer(&c);
    one_found(&c);
    c.pointer_to(c.at_px((200.0, 600.0)));
    c.send(Request::PointerAxis { dx: 0.0, dy: 120.0 });
    c.wait_still();
    assert_eq!(shown(&c).len(), 1);
    assert!(drawer(&c).unwrap().keys);
}

#[test]
fn an_app_that_fails_is_told_and_the_drawer_shows_home_again() {
    let c = start();
    let _a = c.open("test.a", RED);
    let apps = c.data_home().join("applications");
    std::fs::create_dir_all(&apps).unwrap();
    std::fs::write(
        apps.join("test.zqfail.desktop"),
        "[Desktop Entry]\nType=Application\nName=Zqfail\nExec=sh -c 'exit 7'\n",
    )
    .unwrap();
    c.wait_still();
    open_drawer(&c);
    wait_for("the app found alone", || {
        c.key_once(ESC);
        if drawer(&c).is_none() {
            open_drawer(&c);
        }
        c.key_once(Z);
        c.key_once(Q);
        let apps = shown(&c);
        (apps.len() == 1 && apps[0].id == "test.zqfail").then_some(())
    });
    c.key_once(ENTER);
    wait_for("told that it did not open", || {
        let notes = c.state().notification_list;
        notes.iter().any(|n| n.app == "Zqfail").then_some(())
    });
    wait_for("the search again when home is called", || {
        c.action(Action::Home);
        drawer(&c)?.keys.then_some(())
    });
    assert!(shown(&c).len() > 1);
    let _g = TestWindow::open(&c.wayland, "test.g", GREEN);
    wait_for("it still takes the next window", || {
        drawer(&c).filter(|d| d.window.is_some())
    });
}
