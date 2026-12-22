mod common;

use std::{
    io::{BufRead, BufReader},
    path::Path,
    process::Child,
};

use common::{
    Bus, Compositor,
    client::{Ask, TestWindow},
    wait_for,
};
use subline_ipc::{Action, Request};

fn start(bus: &Bus) -> Compositor {
    let compositor = Compositor::new("952x1520")
        .args(&["--notifications"])
        .envs(&[("DBUS_SESSION_BUS_ADDRESS", Path::new(&bus.address))])
        .start();
    wait_for("notification server", || {
        bus.gdbus("GetServerInformation", &[])
    });
    compositor
}

fn signals(monitor: &mut Child, want: &[&str]) {
    let mut lines = BufReader::new(monitor.stdout.as_mut().unwrap()).lines();
    for w in want {
        loop {
            let line = lines.next().expect("monitor ended").unwrap();
            if line.contains(w) {
                break;
            }
        }
    }
}

#[test]
fn banner_tap_invokes_the_default_action() {
    let bus = Bus::start();
    let compositor = start(&bus);
    let mut monitor = bus.monitor();
    let id = bus.notify(
        0,
        "Download finished",
        "report.pdf",
        "['default', 'Open', 'show', 'Show in folder']",
    );
    wait_for("banner", || {
        (compositor.state().banner == Some(id)).then_some(())
    });
    compositor.wait_still();
    assert_eq!(
        compositor.state().notification_list[0].summary,
        "Download finished"
    );

    compositor.replay_finger(&[(0, 0.3, 0.05), (30_000, 0.3, 0.05)]);
    signals(
        &mut monitor,
        &[
            &format!("ActionInvoked (uint32 {id}, 'default')"),
            &format!("NotificationClosed (uint32 {id}, uint32 2)"),
        ],
    );
    assert!(compositor.state().notification_list.is_empty());
}

#[test]
fn replaced_closed_and_swiped_away() {
    let bus = Bus::start();
    let compositor = start(&bus);
    let mut monitor = bus.monitor();
    let id = bus.notify(0, "Copying", "1 of 3", "[]");
    assert_eq!(bus.notify(id, "Copying", "2 of 3", "[]"), id);
    wait_for("replaced", || {
        let list = compositor.state().notification_list;
        (list.len() == 1 && list[0].body == "2 of 3").then_some(())
    });
    bus.gdbus("CloseNotification", &[&id.to_string()]).unwrap();
    signals(
        &mut monitor,
        &[&format!("NotificationClosed (uint32 {id}, uint32 3)")],
    );
    assert!(compositor.state().notification_list.is_empty());

    let id = bus.notify(0, "Meeting", "in 5 minutes", "[]");
    compositor.wait_still();
    compositor.action(Action::Notifications);
    compositor.wait_still();
    assert_eq!(
        compositor.state().banner,
        None,
        "the panel takes over from the banner"
    );
    let swipe: Vec<_> = (0..12)
        .map(|i| (i * 8000, 0.35 + i as f64 * 0.05, 0.11))
        .collect();
    compositor.replay_finger(&swipe);
    signals(
        &mut monitor,
        &[&format!("NotificationClosed (uint32 {id}, uint32 2)")],
    );
    assert!(compositor.state().notifications, "the panel stays out");
}

#[test]
fn a_tap_on_the_panel_over_the_banner_is_the_panels() {
    let bus = Bus::start();
    let compositor = start(&bus);
    // Critical: it stays until tapped, however long the test takes.
    let out = bus
        .gdbus(
            "Notify",
            &[
                "Files",
                "0",
                "''",
                "Download finished",
                "report.pdf",
                "['default', 'Open']",
                "{'urgency': <byte 2>}",
                "--",
                "-1",
            ],
        )
        .expect("Notify");
    let id: u32 = out
        .trim_start_matches("(uint32 ")
        .trim_end_matches(",)")
        .parse()
        .unwrap();
    wait_for("banner", || {
        (compositor.state().banner == Some(id)).then_some(())
    });
    compositor.action(Action::ControlCenter);
    compositor.wait_still();
    let slider = compositor
        .cc()
        .hits
        .into_iter()
        .find(|h| h.name == "slider:brightness")
        .unwrap()
        .rect;
    let at = (slider[0] as f64 + 30.0, slider[1] as f64 + 12.0);
    compositor.action(Action::ControlCenter);
    compositor.wait_still();
    let bare = compositor.screenshot();
    assert_ne!(
        bare.pixel((at.0 as usize, at.1 as usize)),
        bare.pixel((100, at.1 as usize)),
        "the banner lies where the slider's end will be"
    );

    compositor.action(Action::ControlCenter);
    compositor.wait_still();
    assert_eq!(
        compositor.state().banner,
        Some(id),
        "the banner stays under control center"
    );
    let before = compositor.screenshot();
    compositor.tap(compositor.at_px(at));
    wait_for("the slider took it", || {
        (!compositor.screenshot().same(&before)).then_some(())
    });
    assert_eq!(
        compositor.state().banner,
        Some(id),
        "the banner under the panel was not tapped"
    );
    assert!(compositor.state().control_center);
}

#[test]
fn banner_pushed_up_stays_in_the_list() {
    let bus = Bus::start();
    let compositor = start(&bus);
    let id = bus.notify(0, "Update", "ready", "[]");
    wait_for("banner", || {
        (compositor.state().banner == Some(id)).then_some(())
    });
    compositor.wait_still();
    let push: Vec<_> = (0..10)
        .map(|i| (i * 16_000, 0.3, 0.06 - i as f64 * 0.005))
        .collect();
    compositor.replay_finger(&push);
    compositor.wait_still();
    let state = compositor.state();
    assert_eq!(state.banner, None);
    assert_eq!(state.notification_list.len(), 1);
}

#[test]
fn a_banner_let_go_goes_on_once_carried_a_quarter_up_or_thrown() {
    let bus = Bus::start();
    let compositor = start(&bus);
    let banner = |summary: &str| {
        let id = bus.notify(0, summary, "body", "[]");
        wait_for("banner", || {
            (compositor.state().banner == Some(id)).then_some(())
        });
        compositor.wait_still();
        id
    };
    // From 91 px down the screen, on the banner (some 138 px from the top to its end), up through
    // each of `px` in turn at 2 px a frame, then held still long enough to be let go without speed.
    let carried = |px: &[f64]| {
        let mut points = vec![(0, 0.3, 91.0 / 1520.0)];
        let (mut t, mut from) = (0, 0.0_f64);
        for &to in px {
            let steps = (to - from).abs() / 2.0;
            for i in 1..=steps as u64 {
                t += 16_000;
                let up = from + (to - from) * i as f64 / steps;
                points.push((t, 0.3, (91.0 - up) / 1520.0));
            }
            from = to;
        }
        for _ in 0..30 {
            t += 16_000;
            points.push((t, 0.3, (91.0 - from) / 1520.0));
        }
        points
    };

    let id = banner("One");
    compositor.replay_finger(&carried(&[50.0, 16.0]));
    compositor.wait_still();
    assert_eq!(
        compositor.state().banner,
        Some(id),
        "let go less than a quarter up, it comes back"
    );
    compositor.replay_finger(&carried(&[60.0]));
    compositor.wait_still();
    assert_eq!(compositor.state().banner, None, "past a quarter it goes on");

    let id = banner("Two");
    let flick: Vec<_> = (0..=15)
        .map(|i| (i * 2_000, 0.3, (91.0 - i as f64 * 2.0) / 1520.0))
        .collect();
    compositor.replay_finger(&flick);
    compositor.wait_still();
    assert_eq!(
        compositor.state().banner,
        None,
        "flicked, it goes however little it was carried"
    );
    assert!(
        compositor
            .state()
            .notification_list
            .iter()
            .any(|n| n.id == id)
    );
}

#[test]
fn a_finger_holding_a_banner_does_not_carry_the_one_that_comes_after() {
    let bus = Bus::start();
    let compositor = start(&bus);
    let first = bus.notify(0, "One", "body", "[]");
    wait_for("banner", || {
        (compositor.state().banner == Some(first)).then_some(())
    });
    compositor.wait_still();
    let at = |up: f64| (0.3, (91.0 - up) / 1520.0);
    compositor.replay_events(&[(0, 0, "down", at(0.0))]);
    let second = bus.notify(0, "Two", "body", "[]");
    wait_for("the new banner", || {
        (compositor.state().banner == Some(second)).then_some(())
    });
    compositor.wait_still();
    let up: Vec<_> = (1..=30)
        .map(|i| (i * 16_000, 0, "motion", at(i as f64 * 2.0)))
        .chain([(1_000_000, 0, "up", at(60.0))])
        .collect();
    compositor.replay_events(&up);
    compositor.wait_still();
    assert_eq!(
        compositor.state().banner,
        Some(second),
        "the finger had the first, which is gone"
    );
}

/// Up and down in the panel's (screen-normalized) list, over `ms`, ending where it lets go.
fn drag(from: f64, to: f64, ms: u64) -> Vec<(u64, f64, f64)> {
    let steps = 10;
    (0..=steps)
        .map(|i| {
            (
                i * ms * 1000 / steps,
                0.5,
                from + (to - from) * i as f64 / steps as f64,
            )
        })
        .collect()
}

#[test]
fn a_long_list_scrolls_inside_the_panel() {
    let bus = Bus::start();
    let compositor = start(&bus);
    let mut monitor = bus.monitor();
    // Each from an app of its own, so none of them stack.
    let ids: Vec<u32> = (0..20)
        .map(|i| bus.notify_as(&format!("App{i}"), 0, &format!("Note {i}"), "body", "[]"))
        .collect();
    wait_for("listed", || {
        (compositor.state().notification_list.len() == 20).then_some(())
    });
    compositor.action(Action::Notifications);
    compositor.wait_still();

    // Flung up, the list glides to its end; the panel stays where it is.
    compositor.replay_finger(&drag(0.8, 0.3, 100));
    compositor.wait_still();
    assert!(
        compositor.state().notifications,
        "scrolling does not move the panel"
    );
    // The oldest is the last card, at the panel's bottom.
    compositor.replay_finger(&[(0, 0.5, 0.965), (30_000, 0.5, 0.965)]);
    signals(
        &mut monitor,
        &[&format!("NotificationClosed (uint32 {}, uint32 2)", ids[0])],
    );

    // Pushed up from the list's end, the panel itself goes.
    compositor.action(Action::Notifications);
    compositor.wait_still();
    compositor.replay_finger(&drag(0.8, 0.3, 100));
    compositor.wait_still();
    let mut push = drag(0.75, 0.15, 300);
    push.push((400_000, 0.5, 0.15));
    compositor.replay_finger(&push);
    compositor.wait_still();
    assert!(!compositor.state().notifications);
    assert_eq!(compositor.state().notification_list.len(), 19);
}

#[test]
fn the_wheel_scrolls_the_panel() {
    let bus = Bus::start();
    let compositor = start(&bus);
    let ids: Vec<u32> = (0..20)
        .map(|i| bus.notify_as(&format!("App{i}"), 0, &format!("Note {i}"), "body", "[]"))
        .collect();
    wait_for("listed", || {
        (compositor.state().notification_list.len() == 20).then_some(())
    });
    compositor.action(Action::Notifications);
    compositor.wait_still();

    // Over the middle of the list, turned well past its end: it stops there, and the oldest is
    // the last card, at the panel's bottom.
    let [x, y] = compositor.outputs().pointer;
    compositor.pointer_by(476.0 - x, 760.0 - y);
    compositor.send(Request::PointerAxis {
        dx: 0.0,
        dy: 5000.0,
    });
    compositor.wait_still();
    assert!(
        compositor.state().notifications,
        "the wheel does not move the panel"
    );
    compositor.replay_finger(&[(0, 0.5, 0.965), (30_000, 0.5, 0.965)]);
    wait_for("the oldest tapped away", || {
        (compositor.state().notification_list.len() == 19).then_some(())
    });
    assert!(
        compositor
            .state()
            .notification_list
            .iter()
            .all(|n| n.id != ids[0])
    );
}

#[test]
fn the_top_bar_counts_them_and_a_tap_on_the_count_opens_the_panel() {
    let bus = Bus::start();
    let compositor = start(&bus);
    for i in 0..3 {
        bus.notify(0, &format!("Note {i}"), "body", "[]");
    }
    wait_for("listed", || {
        (compositor.state().notification_list.len() == 3).then_some(())
    });
    // With no windows the count is alone in the top bar's center, 20 px wide.
    compositor.replay_finger(&[(0, 0.5, 16.0 / 1520.0)]);
    compositor.wait_still();
    assert!(compositor.state().notifications);
}

#[test]
fn image_data_is_the_icon() {
    let bus = Bus::start();
    let compositor = start(&bus);
    let red = "[byte 255, 0, 0, 255, 255, 0, 0, 255, 255, 0, 0, 255, 255, 0, 0, 255]";
    let hints = format!("{{'image-data': <(2, 2, 8, true, 8, 4, {red})>}}");
    let out = bus
        .gdbus(
            "Notify",
            &[
                "Chat",
                "0",
                "mail-unread",
                "Photo",
                "from a friend",
                "[]",
                &hints,
                "--",
                "-1",
            ],
        )
        .expect("Notify");
    let id: u32 = out
        .trim_start_matches("(uint32 ")
        .trim_end_matches(",)")
        .parse()
        .unwrap();
    wait_for("banner", || {
        (compositor.state().banner == Some(id)).then_some(())
    });
    compositor.wait_still();

    let path = compositor.dir().join("image.png");
    compositor.send(Request::Screenshot {
        path: path.clone(),
        output: None,
        rendition: subline_ipc::Rendition::Clean { cursor: true },
    });
    let mut reader =
        png::Decoder::new(std::io::BufReader::new(std::fs::File::open(&path).unwrap()))
            .read_info()
            .unwrap();
    let mut rgba = vec![0; reader.output_buffer_size().unwrap()];
    let info = reader.next_frame(&mut rgba).unwrap();
    // The banner's icon, 36 px at (252, 54) on a 952 px wide output.
    let at = (72 * info.width as usize + 270) * 4;
    assert_eq!(
        rgba[at..at + 3],
        [255, 0, 0],
        "the image, before the app's icon"
    );
}

#[test]
fn an_apps_notifications_stack_and_open_with_a_tap() {
    let bus = Bus::start();
    let compositor = start(&bus);
    let mut monitor = bus.monitor();
    let chat: Vec<u32> = (1..=3)
        .map(|i| {
            bus.notify_as(
                "Chat",
                0,
                &format!("Message {i}"),
                "hi",
                "['default', 'Open']",
            )
        })
        .collect();
    bus.notify_as("Mail", 0, "Inbox", "one new", "[]");
    wait_for("listed", || {
        (compositor.state().notification_list.len() == 4).then_some(())
    });
    compositor.action(Action::Notifications);
    compositor.wait_still();

    // Under the tab header, cards are 100 px from y 130, 8 apart: Mail's, then Chat's three stacked under its newest.
    // A tap on the stack opens it rather than acting: under a 30 px row with "접기", the
    // cards lie at 266, 374 and 482.
    compositor.replay_finger(&[(0, 0.5, 288.0 / 1520.0), (30_000, 0.5, 288.0 / 1520.0)]);
    compositor.wait_still();
    assert!(
        compositor.state().notifications,
        "opening a stack keeps the panel out"
    );
    compositor.replay_finger(&[(0, 0.5, 424.0 / 1520.0), (30_000, 0.5, 424.0 / 1520.0)]);
    signals(
        &mut monitor,
        &[&format!("ActionInvoked (uint32 {}, 'default')", chat[1])],
    );

    // Reopened, the rest of Chat's are stacked again. Opened, "접기" stacks them back: the
    // panel ends above 424 then, and a tap there is outside it.
    compositor.wait_still();
    compositor.action(Action::Notifications);
    compositor.wait_still();
    compositor.replay_finger(&[(0, 0.5, 288.0 / 1520.0), (30_000, 0.5, 288.0 / 1520.0)]);
    compositor.wait_still();
    compositor.replay_finger(&[(0, 0.5, 253.0 / 1520.0), (30_000, 0.5, 253.0 / 1520.0)]);
    compositor.wait_still();
    compositor.replay_finger(&[(0, 0.5, 424.0 / 1520.0), (30_000, 0.5, 424.0 / 1520.0)]);
    compositor.wait_still();
    let state = compositor.state();
    assert!(!state.notifications);
    assert_eq!(
        state.notification_list.len(),
        3,
        "Chat's oldest, under 424 had the stack stayed open, was not tapped"
    );

    // Swiped sideways, a stack goes together.
    compositor.action(Action::Notifications);
    compositor.wait_still();
    let swipe: Vec<_> = (0..12)
        .map(|i| (i * 8000, 0.35 + i as f64 * 0.05, 288.0 / 1520.0))
        .collect();
    compositor.replay_finger(&swipe);
    signals(
        &mut monitor,
        &[
            &format!("NotificationClosed (uint32 {}, uint32 2)", chat[2]),
            &format!("NotificationClosed (uint32 {}, uint32 2)", chat[0]),
        ],
    );
    compositor.wait_still();
    let state = compositor.state();
    assert_eq!(
        state
            .notification_list
            .iter()
            .map(|n| n.app.as_str())
            .collect::<Vec<_>>(),
        ["Mail"]
    );
    assert!(state.notifications, "the panel stays out");
}

#[test]
fn a_banner_whose_note_goes_or_another_comes_leaves() {
    let bus = Bus::start();
    let compositor = start(&bus);
    let mut monitor = bus.monitor();
    let id = bus.notify(0, "Copying", "1 of 3", "[]");
    wait_for("banner", || {
        (compositor.state().banner == Some(id)).then_some(())
    });
    compositor.wait_still();
    bus.gdbus("CloseNotification", &[&id.to_string()]).unwrap();
    signals(
        &mut monitor,
        &[&format!("NotificationClosed (uint32 {id}, uint32 3)")],
    );
    let state = compositor.state();
    assert!(state.notification_list.is_empty() && state.banner.is_none());
    compositor.wait_still();

    let first = bus.notify(0, "Meeting", "in 5 minutes", "[]");
    wait_for("banner", || {
        (compositor.state().banner == Some(first)).then_some(())
    });
    compositor.wait_still();
    let second = bus.notify(0, "Call", "from Ann", "[]");
    wait_for("the new banner", || {
        (compositor.state().banner == Some(second)).then_some(())
    });
    compositor.wait_still();
    let state = compositor.state();
    assert_eq!(state.banner, Some(second));
    assert_eq!(
        state
            .notification_list
            .iter()
            .map(|n| n.id)
            .collect::<Vec<_>>(),
        [second, first],
        "the old one went up into the list"
    );
}

#[test]
fn a_note_coming_while_the_panel_shows_goes_on_top_without_a_banner() {
    let bus = Bus::start();
    let compositor = start(&bus);
    let first = bus.notify(0, "Meeting", "in 5 minutes", "[]");
    compositor.wait_still();
    compositor.action(Action::Notifications);
    compositor.wait_still();
    let second = bus.notify_as("Mail", 0, "Mail", "from Ann", "[]");
    wait_for("two", || {
        (compositor.state().notification_list.len() == 2).then_some(())
    });
    assert_eq!(compositor.state().banner, None, "no banner over the panel");
    compositor.wait_still();
    let state = compositor.state();
    assert!(state.notifications);
    assert_eq!(
        state
            .notification_list
            .iter()
            .map(|n| n.id)
            .collect::<Vec<_>>(),
        [second, first]
    );
}

/// With the panel out, the arrows choose a card, Enter does its default action and Delete lets
/// one go; a stack opens on Enter.
#[test]
fn the_arrows_and_enter_work_the_list() {
    let bus = Bus::start();
    let compositor = start(&bus);
    let mut monitor = bus.monitor();
    let chat: Vec<u32> = (1..=2)
        .map(|i| {
            bus.notify_as(
                "Chat",
                0,
                &format!("Message {i}"),
                "hi",
                "['default', 'Open']",
            )
        })
        .collect();
    let mail = bus.notify_as("Mail", 0, "Inbox", "one new", "['default', 'Open']");
    wait_for("listed", || {
        (compositor.state().notification_list.len() == 3).then_some(())
    });
    compositor.action(Action::Notifications);
    compositor.wait_still();
    let key = |code: u32| {
        compositor.send(Request::KeyTap { code });
    };

    // Down, Delete: Mail's, the newest, goes.
    key(108);
    key(111);
    signals(
        &mut monitor,
        &[&format!("NotificationClosed (uint32 {mail}, uint32 2)")],
    );
    compositor.wait_still();
    // Chat's stack is the first now: Enter opens it, Down and Enter act on its second card.
    key(28);
    compositor.wait_still();
    assert!(
        compositor.state().notifications,
        "opening a stack keeps the panel out"
    );
    key(108);
    key(28);
    signals(
        &mut monitor,
        &[&format!("ActionInvoked (uint32 {}, 'default')", chat[0])],
    );
}

/// On a glass look a banner is glass darkened as the panels are, not a light veil the white
/// text sits on: the window under it shows through, dimmer than around it.
#[test]
fn a_glass_banner_is_dark_glass() {
    if common::dmabuf::render_node().is_none() {
        return common::skipped("no render node");
    }
    let bus = Bus::start();
    let config = "version = 1\n[appearance]\nlook = \"glass\"\n";
    let compositor = Compositor::new("952x1520")
        .args(&["--gpu", "--notifications"])
        .envs(&[("DBUS_SESSION_BUS_ADDRESS", Path::new(&bus.address))])
        .config(config)
        .start();
    wait_for("notification server", || {
        bus.gdbus("GetServerInformation", &[])
    });
    let _window = TestWindow::open(&compositor.wayland, "test.a", 0xff3060c0);
    wait_for("a", || {
        (compositor.focused_app()? == "test.a").then_some(())
    });
    bus.notify(0, "Download finished", "report.pdf", "[]");
    wait_for("banner", || compositor.state().banner);
    compositor.wait_still();
    let shot = compositor.shown();
    let window = [0x30, 0x60, 0xc0];
    let x = shot.width / 2 + 200;
    let glass: Vec<_> = (40..400)
        .map(|y| shot.pixel((x, y)))
        .filter(|p| *p != window)
        .collect();
    assert!(
        glass.len() > 40,
        "the banner is there: {} pixels",
        glass.len()
    );
    let sum = |p: &[u8; 3]| p.iter().map(|&c| c as u32).sum::<u32>();
    let mid = glass[glass.len() / 2];
    assert!(
        mid[2] > mid[0] + 30,
        "the blue window shows through: {mid:?}"
    );
    assert!(
        sum(&mid) + 60 < sum(&window),
        "darker than the window around it: {mid:?}"
    );
}

/// A click on a banner over a window does what a tap does, and the window under it gets nothing.
#[test]
fn a_click_on_a_banner_is_the_banners_not_the_windows_under_it() {
    let bus = Bus::start();
    let compositor = start(&bus);
    let w = compositor.open("test.a", 0xff808080);
    compositor.wait_still();
    let mut monitor = bus.monitor();
    let id = bus.notify(0, "Download finished", "report.pdf", "['default', 'Open']");
    wait_for("banner", || {
        (compositor.state().banner == Some(id)).then_some(())
    });
    compositor.wait_still();
    compositor.pointer_to((0.3, 0.05));
    compositor.send(Request::PointerAxis { dx: 0.0, dy: 30.0 });
    compositor.click();
    signals(
        &mut monitor,
        &[&format!("ActionInvoked (uint32 {id}, 'default')")],
    );
    compositor.wait_still();
    assert_eq!(
        w.pointer.buttons.load(std::sync::atomic::Ordering::Relaxed),
        0,
        "no click on the window"
    );
    assert_eq!(
        w.pointer.scrolls.load(std::sync::atomic::Ordering::Relaxed),
        0,
        "nor the wheel"
    );
}

fn ongoing(compositor: &Compositor) -> Vec<(u32, u64)> {
    compositor
        .state()
        .ongoing
        .iter()
        .map(|o| (o.id, o.value))
        .collect()
}

/// A notification with a `value` hint is something under way: apart from the list, changed in
/// place, without a banner; told it is done, it heads the list with one.
#[test]
fn progress_is_ongoing_and_changes_in_place_until_done() {
    let bus = Bus::start();
    let compositor = start(&bus);
    let mut monitor = bus.monitor();
    let mail = bus.notify_as("Mail", 0, "Mail", "from Ann", "[]");
    let a = bus.notify_hinted("Files", 0, "a.iso", "", "[]", "{'value': <int32 10>}");
    let b = bus.notify_hinted("Files", 0, "b.iso", "", "[]", "{'value': <uint32 20>}");
    wait_for("both under way", || {
        (ongoing(&compositor) == [(a, 10), (b, 20)]).then_some(())
    });
    let state = compositor.state();
    assert_eq!(
        state
            .notification_list
            .iter()
            .map(|n| n.id)
            .collect::<Vec<_>>(),
        [mail],
        "not in the list"
    );
    assert!(
        state
            .ongoing
            .iter()
            .all(|o| o.kind == subline_ipc::OngoingKind::Progress)
    );
    assert_ne!(state.banner, Some(a));
    assert_ne!(state.banner, Some(b));

    bus.notify_hinted("Files", a, "a.iso", "", "[]", "{'value': <int32 150>}");
    wait_for("a moved on", || {
        (ongoing(&compositor) == [(a, 100), (b, 20)]).then_some(())
    });
    assert_ne!(compositor.state().banner, Some(a), "no banner for a change");

    bus.notify(b, "b.iso", "downloaded", "[]");
    wait_for("b done", || {
        let state = compositor.state();
        (state.notification_list.first().map(|n| n.id) == Some(b)).then_some(state)
    });
    assert_eq!(ongoing(&compositor), [(a, 100)]);
    wait_for("its banner", || {
        (compositor.state().banner == Some(b)).then_some(())
    });

    bus.gdbus("CloseNotification", &[&a.to_string()]).unwrap();
    signals(
        &mut monitor,
        &[&format!("NotificationClosed (uint32 {a}, uint32 3)")],
    );
    assert!(compositor.state().ongoing.is_empty());
}

/// A volume script's synchronous note is an ordinary one; a transient progress note stays
/// though it has no banner.
#[test]
fn a_synchronous_value_is_ordinary_and_transient_progress_stays() {
    let bus = Bus::start();
    let compositor = start(&bus);
    let volume = bus.notify_hinted(
        "volume",
        0,
        "Volume",
        "",
        "[]",
        "{'value': <int32 40>, 'x-canonical-private-synchronous': <'volume'>}",
    );
    let copy = bus.notify_hinted(
        "Files",
        0,
        "Copying",
        "",
        "[]",
        "{'value': <int32 5>, 'transient': <true>}",
    );
    // Sent after, so handled after.
    let after = bus.notify_as("Mail", 0, "Mail", "from Ann", "[]");
    wait_for("the last", || {
        compositor
            .state()
            .notification_list
            .iter()
            .any(|n| n.id == after)
            .then_some(())
    });
    let state = compositor.state();
    assert!(state.notification_list.iter().any(|n| n.id == volume));
    assert_eq!(ongoing(&compositor), [(copy, 5)], "still under way");
}

/// A dunst-style script's stack tag makes an ordinary note; progress notes past sixteen let
/// the oldest go.
#[test]
fn a_stack_tag_is_ordinary_and_progress_notes_are_kept_to_sixteen() {
    let bus = Bus::start();
    let compositor = start(&bus);
    let mut monitor = bus.monitor();
    let tagged = bus.notify_hinted(
        "brightness",
        0,
        "Brightness",
        "",
        "[]",
        "{'value': <int32 70>, 'x-dunst-stack-tag': <'brightness'>}",
    );
    let ids: Vec<u32> = (0..17)
        .map(|i| {
            bus.notify_hinted(
                "Files",
                0,
                &format!("{i}.iso"),
                "",
                "[]",
                "{'value': <int32 1>}",
            )
        })
        .collect();
    signals(
        &mut monitor,
        &[&format!("NotificationClosed (uint32 {}, uint32 1)", ids[0])],
    );
    wait_for("sixteen", || {
        let ongoing = ongoing(&compositor);
        (ongoing.len() == 16 && ongoing[15].0 == ids[16]).then_some(())
    });
    assert!(
        compositor
            .state()
            .notification_list
            .iter()
            .any(|n| n.id == tagged)
    );
}

const WAIT: std::time::Duration = std::time::Duration::from_secs(10);

/// A click on a note as its app hears it: the token, then the action, both for `id`.
fn clicked(bus: &zbus::blocking::Connection, id: u32) -> std::sync::mpsc::Receiver<String> {
    let rule = zbus::MatchRule::builder()
        .msg_type(zbus::message::Type::Signal)
        .interface("org.freedesktop.Notifications")
        .unwrap()
        .build();
    let signals = zbus::blocking::MessageIterator::for_match_rule(rule, bus, Some(64)).unwrap();
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let mut token = None;
        for signal in signals.map_while(Result::ok) {
            let member = signal.header().member().unwrap().to_string();
            let Ok((of, what)) = signal.body().deserialize::<(u32, String)>() else {
                continue;
            };
            match member.as_str() {
                "ActivationToken" if of == id => token = Some(what),
                "ActionInvoked" if of == id => {
                    let _ = tx.send(token.take().expect("the token comes first"));
                    return;
                }
                _ => {}
            }
        }
    });
    rx
}

/// A note of `app`'s with a default action, sent over `conn`.
fn note_of(conn: &zbus::blocking::Connection, app: &str) -> u32 {
    let hints =
        std::collections::HashMap::from([("desktop-entry", zbus::zvariant::Value::from(app))]);
    let actions: &[&str] = &["default", ""];
    conn.call_method(
        Some("org.freedesktop.Notifications"),
        "/org/freedesktop/Notifications",
        Some("org.freedesktop.Notifications"),
        "Notify",
        &(app, 0u32, "", "Done", "", actions, hints, -1i32),
    )
    .unwrap()
    .body()
    .deserialize()
    .unwrap()
}

fn connected(bus: &Bus) -> zbus::blocking::Connection {
    zbus::blocking::connection::Builder::address(bus.address.as_str())
        .unwrap()
        .build()
        .unwrap()
}

fn focused(compositor: &Compositor, app: &str) {
    wait_for(app, || (compositor.focused_app()? == app).then_some(()));
}

/// Taps the newest card in the notification list.
fn tap_first_card(compositor: &Compositor) {
    compositor.wait_still();
    compositor.action(Action::Notifications);
    compositor.wait_still();
    compositor.replay_finger(&[(0, 0.4, 0.11), (30_000, 0.4, 0.11)]);
}

#[test]
fn a_note_acted_on_brings_its_apps_window_forward_by_the_token() {
    let bus = Bus::start();
    let compositor = start(&bus);
    let app = TestWindow::open(&compositor.wayland, "test.app", 0xff404040);
    focused(&compositor, "test.app");
    let _other = TestWindow::open(&compositor.wayland, "test.other", 0xff808080);
    focused(&compositor, "test.other");
    let conn = connected(&bus);

    // On its banner.
    let id = note_of(&conn, "test.app");
    let told = clicked(&conn, id);
    wait_for("banner", || {
        (compositor.state().banner == Some(id)).then_some(())
    });
    compositor.wait_still();
    compositor.replay_finger(&[(0, 0.3, 0.05), (30_000, 0.3, 0.05)]);
    app.ask_now(Ask::Activate(told.recv_timeout(WAIT).unwrap()));
    focused(&compositor, "test.app");

    // In the list, after the session was locked and unlocked.
    let _third = TestWindow::open(&compositor.wayland, "test.third", 0xff202020);
    focused(&compositor, "test.third");
    let id = note_of(&conn, "test.app");
    let told = clicked(&conn, id);
    compositor.action(Action::Lock);
    wait_for("locked", || {
        (compositor.state().power.lock == "locked").then_some(())
    });
    compositor.send(Request::Power(subline_ipc::PowerHook::Unlock));
    wait_for("unlocked", || (!compositor.state().locked).then_some(()));
    tap_first_card(&compositor);
    app.ask_now(Ask::Activate(told.recv_timeout(WAIT).unwrap()));
    focused(&compositor, "test.app");
}

#[test]
fn a_note_whose_sender_ended_brings_the_app_forward_or_opens_it() {
    let bus = Bus::start();
    let compositor = start(&bus);
    let app = TestWindow::open(&compositor.wayland, "test.app", 0xff404040);
    focused(&compositor, "test.app");
    let _other = TestWindow::open(&compositor.wayland, "test.other", 0xff808080);
    focused(&compositor, "test.other");
    let conn = connected(&bus);
    note_of(&conn, "test.app");
    drop(conn);
    tap_first_card(&compositor);
    focused(&compositor, "test.app");

    drop(app);
    focused(&compositor, "test.other");
    let apps = compositor.data_home().join("applications");
    std::fs::create_dir_all(&apps).unwrap();
    let opened = compositor.dir().join("opened");
    std::fs::write(
        apps.join("test.app.desktop"),
        format!(
            "[Desktop Entry]\nType=Application\nName=App\nExec=touch {}\n",
            opened.display()
        ),
    )
    .unwrap();
    let conn = connected(&bus);
    note_of(&conn, "test.app");
    drop(conn);
    tap_first_card(&compositor);
    wait_for("the app opened", || opened.exists().then_some(()));
}

/// An installed app that leaves a mark when it is opened; where the mark is.
fn installed(compositor: &Compositor, id: &str) -> std::path::PathBuf {
    let apps = compositor.data_home().join("applications");
    std::fs::create_dir_all(&apps).unwrap();
    let opened = compositor.dir().join(format!("opened-{id}"));
    std::fs::write(
        apps.join(format!("{id}.desktop")),
        format!(
            "[Desktop Entry]\nType=Application\nName={id}\nExec=touch {}\n",
            opened.display()
        ),
    )
    .unwrap();
    opened
}

#[test]
fn a_sender_that_leaves_once_it_heard_the_click_was_there_to_hear_it() {
    let bus = Bus::start();
    let compositor = start(&bus);
    let opened = installed(&compositor, "test.app");
    let after = installed(&compositor, "test.after");
    for _ in 0..8 {
        // As `notify-send --action` does: it says what was clicked and ends.
        let conn = connected(&bus);
        let id = note_of(&conn, "test.app");
        let told = clicked(&conn, id);
        let left = std::thread::spawn(move || {
            told.recv_timeout(WAIT).unwrap();
            conn.close().unwrap();
        });
        tap_first_card(&compositor);
        left.join().unwrap();
        wait_for("the list closes", || {
            (compositor.state().panel_rect.is_none()).then_some(())
        });
    }
    let conn = connected(&bus);
    note_of(&conn, "test.after");
    drop(conn);
    tap_first_card(&compositor);
    wait_for("one whose sender had ended", || {
        after.exists().then_some(())
    });
    assert!(!opened.exists(), "opened beside what heard the click");
}

#[test]
fn a_note_opens_only_the_app_its_desktop_entry_names() {
    let bus = Bus::start();
    let compositor = start(&bus);
    let named = installed(&compositor, "test.app");
    // The last parts of these are what the entries sent end in.
    let desktop = installed(&compositor, "org.other.desktop");
    let same_end = installed(&compositor, "org.other.thing");
    for entry in ["test.thing", "/tmp/test.thing", "test.app.desktop"] {
        let conn = connected(&bus);
        note_of(&conn, entry);
        drop(conn);
        tap_first_card(&compositor);
        compositor.wait_still();
    }
    wait_for("the app named", || named.exists().then_some(()));
    assert!(!desktop.exists() && !same_end.exists());
}

#[test]
fn a_note_whose_sender_ended_goes_to_the_window_used_last_also_in_a_drawer() {
    let bus = Bus::start();
    let compositor = start(&bus);
    let opened = installed(&compositor, "test.app");
    let ended = || {
        let conn = connected(&bus);
        note_of(&conn, "test.app");
    };
    let titled = |title: &str| {
        wait_for(title, || {
            let state = compositor.state();
            let mut windows = state.cells.iter().flat_map(|c| &c.tiles).map(|t| &t.window);
            windows
                .any(|w| Some(w.id) == state.focused_window && w.title.as_deref() == Some(title))
                .then_some(())
        });
    };
    let first = compositor.open("test.app", 0xff404040);
    first.ask_now(Ask::Title("first".into()));
    titled("first");
    let second = TestWindow::open(&compositor.wayland, "test.app", 0xff606060);
    second.ask_now(Ask::Title("second".into()));
    titled("second");
    let _other = compositor.open("test.other", 0xff808080);
    ended();
    tap_first_card(&compositor);
    titled("second");

    drop(first);
    compositor.wait_still();
    compositor.action(Action::SendToDrawer);
    let away = |open: bool| {
        wait_for("the drawer", || {
            let drawers = compositor.state().drawers;
            (drawers.iter().any(|d| d.window.is_some() && d.open == open)).then_some(())
        });
    };
    away(false);
    focused(&compositor, "test.other");
    ended();
    tap_first_card(&compositor);
    away(true);
    assert!(!opened.exists(), "a second one is not opened");
}
