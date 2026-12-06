//! The tour, walked as a person would: every chapter, every step that applies, each action
//! done with the key the card shows (as the bindings name it), the rest by hand. A feature
//! that changes so a step is no longer done that way breaks this.

mod common;

use std::sync::atomic::Ordering;

use subline_ipc::{Request, Response, TutorialCommand, TutorialState};

use common::{Compositor, client::TestWindow, wait_for};

fn card(c: &Compositor) -> TutorialState {
    wait_for("the card", || c.state().tutorial)
}

fn tap_button(c: &Compositor, name: &str) {
    let card = card(c);
    let [x, y, w, h] = card
        .buttons
        .iter()
        .find(|b| b.name == name)
        .unwrap_or_else(|| panic!("no {name} on {card:?}"))
        .rect;
    c.tap(c.at_px(((x + w / 2) as f64, (y + h / 2) as f64)));
}

fn middle_of(c: &Compositor, name: &str) -> (f64, f64) {
    let card = card(c);
    let [x, y, w, h] = card
        .buttons
        .iter()
        .find(|b| b.name == name)
        .unwrap_or_else(|| panic!("no {name} on {card:?}"))
        .rect;
    c.at_px(((x + w / 2) as f64, (y + h / 2) as f64))
}

/// A finger that leaves a button presses it only if it comes back before it lifts.
#[test]
fn a_button_is_pressed_by_the_finger_lifted_over_it() {
    let c = Compositor::start("1280x800");
    c.send(Request::Tutorial(TutorialCommand::Start(Some(
        "tools".into(),
    ))));
    let (back, away) = (middle_of(&c, "back"), c.at_px((640.0, 100.0)));
    c.replay_finger(&[(0, back.0, back.1), (30_000, away.0, away.1)]);
    c.wait_still();
    let still = card(&c);
    assert_eq!(
        (still.chapter.as_str(), still.step.as_deref()),
        ("tools", Some("capture")),
        "lifted away: nothing"
    );
    c.replay_finger(&[
        (0, back.0, back.1),
        (30_000, away.0, away.1),
        (60_000, back.0, back.1),
    ]);
    wait_for("back over it: pressed", || {
        c.state().tutorial.filter(|t| t.chapter == "keyboard")
    });
}

fn code(name: &str) -> u32 {
    match name.to_ascii_lowercase().as_str() {
        "mod" | "super" => 125,
        "shift" => 42,
        "ctrl" => 29,
        "alt" => 56,
        "space" => 57,
        "tab" => 15,
        "up" => 103,
        "down" => 108,
        "left" => 105,
        "right" => 106,
        "escape" => 1,
        "return" => 28,
        "minus" => 12,
        "equal" => 13,
        k if k.len() == 1 && k.as_bytes()[0].is_ascii_digit() => match k.as_bytes()[0] - b'0' {
            0 => 11,
            n => 1 + n as u32,
        },
        k if k.len() == 1 => {
            let row = "qwertyuiop";
            let mid = "asdfghjkl";
            let low = "zxcvbnm";
            let c = k.chars().next().unwrap();
            if let Some(i) = row.find(c) {
                16 + i as u32
            } else if let Some(i) = mid.find(c) {
                30 + i as u32
            } else if let Some(i) = low.find(c) {
                44 + i as u32
            } else {
                panic!("no code for {k}")
            }
        }
        k => panic!("no code for {k}"),
    }
}

/// `combo` ("Mod+Shift+K") pressed and let go.
fn press(c: &Compositor, combo: &str) {
    c.keys(&combo.split('+').map(code).collect::<Vec<u32>>());
}

/// The first key bound to `action`, as the card shows it.
fn key_of(c: &Compositor, action: &str) -> Option<String> {
    match c.send(Request::Bindings) {
        Response::Bindings(list) => list
            .into_iter()
            .find(|b| b.action == action)
            .map(|b| b.combo),
        other => panic!("unexpected {other:?}"),
    }
}

/// Presses `combo` until the step at hand is done (a cell's tiles before its edge), each press
/// let settle first: the card is judged and shown long enough when the shell is still.
fn press_until_done(c: &Compositor, chapter: &str, step: &str, combo: &str) {
    for n in 1..=6 {
        press(c, combo);
        c.wait_still();
        let now = c.state().tutorial;
        if now.as_ref().is_none_or(|t| {
            t.met || t.passed || t.chapter != chapter || t.step.as_deref() != Some(step)
        }) {
            return;
        }
        assert!(
            n < 6,
            "{chapter}.{step}: {combo} pressed {n} times and the step is not done: {now:?}"
        );
    }
}

fn cell_size(c: &Compositor) -> usize {
    let state = c.state();
    state.cell_at(state.cell).map_or(0, |w| w.tiles.len())
}

/// Does what the step at hand asks, the way a person would.
fn act(
    c: &Compositor,
    chapter: &str,
    step: &str,
    card: &TutorialState,
    windows: &mut Vec<TestWindow>,
) {
    let data = subline_tutorial::chapters()
        .iter()
        .find(|ch| ch.id == chapter)
        .and_then(|ch| ch.steps.iter().find(|s| s.id == step))
        .expect("the step");
    let action = data.action.clone();
    // The headless display is a touch display: the finger's way is told before the keys, in the
    // shell's language, which may not be the test's.
    if data.touch().is_some() {
        let first = card.how.split(" · ").next().unwrap_or_default();
        assert!(
            !first.is_empty() && !first.contains('+'),
            "{chapter}.{step}: the card tells the finger's way first: {}",
            card.how
        );
    }
    let read = card.buttons.iter().any(|b| b.name == "next");
    if read {
        return tap_button(c, "next");
    }
    match (chapter, step) {
        ("keyboard", "close") => {
            // The overview's button is the overview's tests'; here the window at hand goes by the key.
            let combo = key_of(c, "close-window").expect("a key to close a window");
            assert!(
                card.how.contains('✕') && card.how.contains(&combo.replace("Mod", "Super")),
                "the button and {combo}: {}",
                card.how
            );
            if c.state().focused_window.is_none() {
                let cell = c
                    .state()
                    .cells
                    .iter()
                    .position(|w| !w.tiles.is_empty())
                    .expect("a window to close");
                let size = c.state().size.unwrap_or([3, 3]);
                let at = subline_ipc::CellAt::of(cell, (size[0], size[1]));
                c.send(Request::cell(at.x, at.y));
                c.wait_still();
            }
            return press(c, &combo);
        }
        ("tiles", "arrange") => {
            // The overview's way in is told; the drag itself is the overview's tests'.
            let combo = key_of(c, "overview").expect("a key for the overview");
            assert!(
                card.how.contains(&combo.replace("Mod", "Super")),
                "the card shows {combo}: {}",
                card.how
            );
            press(c, &combo);
            c.wait_still();
            for way in [
                subline_ipc::Action::MoveTileLeft,
                subline_ipc::Action::MoveTileRight,
                subline_ipc::Action::MoveTileDown,
            ] {
                c.action(way);
                c.wait_still();
                if c.state()
                    .tutorial
                    .is_none_or(|t| t.met || t.passed || t.step.as_deref() != Some(step))
                {
                    return;
                }
            }
            panic!(
                "{chapter}.{step}: a window moved neither way: {:?}",
                c.state().tutorial
            );
        }
        ("space", "back") => {
            for _ in 0..3 {
                if c.state().view != subline_ipc::View::Overview {
                    break;
                }
                press(c, "Escape");
                c.wait_still();
            }
            return;
        }
        ("top", "detail") => {
            c.wait_still();
            return c.cc_hold("tile:keyboard");
        }
        ("keyboard", "hangul") => {
            c.send(Request::KeyTap { code: 122 });
            return;
        }
        _ => {}
    }
    let Some(action) = &action else {
        panic!("the test does not know how to do {chapter}.{step}")
    };
    match key_of(c, action) {
        Some(combo) if action == "terminal" => {
            // The machine's terminal is not for a test: a window comes as one would.
            assert!(
                card.how.contains(&combo.replace("Mod", "Super")),
                "the card shows {combo}: {}",
                card.how
            );
            let before = cell_size(c);
            let app = format!("test.tour{}", windows.len());
            let w = TestWindow::open(&c.wayland, &app, 0xff3366cc);
            wait_for("its first buffer", || {
                (w.drawn_width.load(Ordering::Relaxed) > 0).then_some(())
            });
            wait_for("the cell split for it", || {
                (cell_size(c) == before + 1).then_some(())
            });
            windows.push(w);
        }
        Some(combo) => {
            assert!(
                card.how.contains(&combo.replace("Mod", "Super")),
                "the card shows {combo}: {}",
                card.how
            );
            press_until_done(c, chapter, step, &combo);
        }
        None => {
            assert!(
                card.bound,
                "{chapter}.{step}: some way of doing {action} is shown: {}",
                card.how
            );
            c.action(serde_json::from_value(serde_json::Value::String(action.clone())).unwrap());
        }
    }
}

fn walk(c: &Compositor) {
    c.send(Request::Tutorial(TutorialCommand::Start(None)));
    let mut windows = Vec::new();
    let mut seen = Vec::new();
    loop {
        let now = card(c);
        if seen
            .last()
            .is_some_and(|l: &String| !l.starts_with(&format!("{}.", now.chapter)))
        {
            // A chapter done goes on to the next by itself.
            let before = seen.last().unwrap().split('.').next().unwrap().to_owned();
            seen.push(format!("{before}.end"));
        }
        let Some(step) = now.step.clone() else {
            seen.push(format!("{}.end", now.chapter));
            assert!(
                !now.buttons.iter().any(|b| b.name == "next"),
                "the last chapter ends on its card"
            );
            tap_button(c, "done");
            wait_for("done, the card away", || {
                c.state().tutorial.is_none().then_some(())
            });
            break;
        };
        seen.push(format!("{}.{step}", now.chapter));
        assert!(!now.text.is_empty());
        act(c, &now.chapter, &step, &now, &mut windows);
        wait_for(&format!("{}.{step} done", now.chapter), || {
            let t = c.state().tutorial?;
            (t.chapter != now.chapter || t.step.as_deref() != Some(step.as_str())).then_some(())
        });
    }
    let all: Vec<&str> = subline_tutorial::chapters()
        .iter()
        .map(|ch| ch.id.as_str())
        .collect();
    for ch in all {
        assert!(
            seen.contains(&format!("{ch}.end")),
            "{ch} was walked to its end: {seen:?}"
        );
    }
}

/// Every step that applies was done, none only passed: the progress file has them all.
fn all_kept(c: &Compositor) {
    let progress = subline_tutorial::Progress::load(&c.dir().join("subline/tutorial.json"))
        .expect("the progress file");
    let (done, all) = progress.count();
    let missing: Vec<String> = subline_tutorial::chapters()
        .iter()
        .flat_map(|ch| ch.steps.iter().map(move |s| (ch, s)))
        .filter(|(ch, s)| !progress.has(&ch.id, &s.id))
        .map(|(ch, s)| format!("{}.{}", ch.id, s.id))
        .collect();
    assert_eq!(done, all, "not kept as done: {missing:?}");
}

#[test]
fn every_chapter_walks_in_the_grid() {
    let c = Compositor::start("1280x800");
    c.wait_still();
    walk(&c);
    all_kept(&c);
}

#[test]
fn the_first_login_is_offered_it_once() {
    let state = std::env::temp_dir().join(format!("subline-tour-state-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&state);
    std::fs::create_dir_all(&state).unwrap();
    let offer = "version = 1\n[tutorial]\noffer = true\n";
    let offered = |c: &Compositor| {
        c.state()
            .notification_list
            .iter()
            .any(|n| n.summary == "subline 둘러보기")
    };
    {
        let c = Compositor::new("1280x800")
            .envs(&[("XDG_STATE_HOME", &state)])
            .config(offer)
            .start();
        wait_for("the offer", || offered(&c).then_some(()));
        assert!(
            state.join("subline/tutorial.json").exists(),
            "remembered at once"
        );
        c.send(Request::Tutorial(TutorialCommand::Start(None)));
        card(&c);
        wait_for("the offer put away once taken", || {
            (!offered(&c)).then_some(())
        });
    }
    let c = Compositor::new("1280x800")
        .envs(&[("XDG_STATE_HOME", &state)])
        .config(offer)
        .start();
    c.wait_still();
    assert!(!offered(&c), "once");
    let _ = std::fs::remove_dir_all(&state);
}

#[test]
fn the_action_starts_it_where_it_was_left_and_closes_it() {
    let c = Compositor::start("1280x800");
    c.action(subline_ipc::Action::Tutorial);
    assert_eq!(card(&c).chapter, "space");
    c.action(subline_ipc::Action::Tutorial);
    wait_for("away", || c.state().tutorial.is_none().then_some(()));
    c.send(Request::Tutorial(TutorialCommand::Start(Some(
        "tools".into(),
    ))));
    let first = card(&c);
    assert!(first.buttons.iter().any(|b| b.name == "back"));
    let tools = card(&c);
    assert_eq!(
        (tools.chapter.as_str(), tools.step.as_deref()),
        ("tools", Some("capture"))
    );
    assert!(tools.how.contains("Super+Shift+S"), "{}", tools.how);
    c.action(subline_ipc::Action::Screenshot);
    wait_for("capture mode", || c.state().capture);
    wait_for("the card out of capture mode's way", || {
        c.state()
            .tutorial
            .filter(|t| t.hidden && t.chapter == "tools")
    });
    c.send(Request::Key {
        code: 1,
        pressed: true,
    });
    c.send(Request::Key {
        code: 1,
        pressed: false,
    });
    wait_for("capture mode gone", || {
        c.state().capture.is_none().then_some(())
    });
    wait_for("the card back", || c.state().tutorial.filter(|t| !t.hidden));
    c.action(subline_ipc::Action::PickColor);
    wait_for("the card out of the colour picker's way", || {
        c.state().tutorial.filter(|t| t.hidden)
    });
    c.send(Request::Key {
        code: 1,
        pressed: true,
    });
    c.send(Request::Key {
        code: 1,
        pressed: false,
    });
    wait_for("the card back after the picker", || {
        c.state().tutorial.filter(|t| !t.hidden)
    });
    assert_eq!(
        tools
            .buttons
            .iter()
            .map(|b| b.name.as_str())
            .collect::<Vec<_>>(),
        ["close", "contents", "back", "next"]
    );
    tap_button(&c, "back");
    let before = wait_for("back a step, into the chapter before", || {
        c.state().tutorial.filter(|t| t.chapter != "tools")
    });
    assert_eq!(before.chapter, "keyboard");
    tap_button(&c, "next");
    wait_for("and on again", || {
        c.state()
            .tutorial
            .filter(|t| t.chapter == "tools" && t.step.as_deref() == Some("capture"))
    });
    let next = card(&c);
    assert!(next.buttons.iter().any(|b| b.name == "next") && c.state().tutorial.is_some());
    press(&c, "Alt+Return");
    wait_for("Alt+Enter, the step after", || {
        c.state()
            .tutorial
            .filter(|t| t.step.as_deref() == Some("window"))
    });
    let [_, y, _, h] = tools.rect;
    let [_, top, _, height] = c.state().work_area;
    c.send(Request::Tutorial(TutorialCommand::Start(Some(
        "tiles.left".into(),
    ))));
    wait_for("one step alone", || {
        c.state()
            .tutorial
            .filter(|t| t.chapter == "tiles" && t.step.as_deref() == Some("left"))
    });
    assert!(
        y > top + height / 2 && y + h <= top + height,
        "at the bottom of the work area: {:?}",
        tools.rect
    );
}

#[test]
fn alt_enter_is_left_to_a_field_of_the_shells() {
    let c = Compositor::start("1280x800");
    c.send(Request::Tutorial(TutorialCommand::Start(Some(
        "tools.capture".into(),
    ))));
    card(&c);
    c.action(subline_ipc::Action::Home);
    wait_for("home", || {
        (c.state().view == subline_ipc::View::Home).then_some(())
    });
    c.wait_still();
    press(&c, "a");
    c.wait_still();
    press(&c, "Alt+Return");
    c.wait_still();
    assert_eq!(
        card(&c).step.as_deref(),
        Some("capture"),
        "home's search had the keys"
    );
    // The search let go, home (the empty cell's) has no field.
    press(&c, "Escape");
    c.wait_still();
    press(&c, "Alt+Return");
    wait_for("Alt+Enter, the card's again", || {
        c.state()
            .tutorial
            .filter(|t| t.step.as_deref() == Some("window"))
    });
}
