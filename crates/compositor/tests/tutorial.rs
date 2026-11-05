//! The tour, walked as a person would: every chapter, every step that applies, each action
//! done with the key the card shows (as the bindings name it), the rest by hand. A feature
//! that changes so a step is no longer done that way breaks this.

mod common;

use std::sync::atomic::Ordering;

use subline_ipc::{Request, Response, TutorialCommand, TutorialState};

use common::{Compositor, FIXED, client::TestWindow, wait_for};

fn card(c: &Compositor) -> TutorialState {
    wait_for("the card", || c.state().tutorial)
}

fn tap_button(c: &Compositor, name: &str) {
    let card = card(c);
    let [x, y, w, h] = card.buttons.iter().find(|b| b.name == name).unwrap_or_else(|| panic!("no {name} on {card:?}")).rect;
    c.tap(c.at_px(((x + w / 2) as f64, (y + h / 2) as f64)));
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
    let codes: Vec<u32> = combo.split('+').map(code).collect();
    for &k in &codes {
        c.send(Request::Key { code: k, pressed: true });
    }
    for &k in codes.iter().rev() {
        c.send(Request::Key { code: k, pressed: false });
    }
}

/// The first key bound to `action`, as the card shows it.
fn key_of(c: &Compositor, action: &str) -> Option<String> {
    match c.send(Request::Bindings) {
        Response::Bindings(list) => list.into_iter().find(|b| b.action == action).map(|b| b.combo),
        other => panic!("unexpected {other:?}"),
    }
}

/// Does what the step at hand asks, the way a person would.
fn act(c: &Compositor, chapter: &str, step: &str, card: &TutorialState, windows: &mut Vec<TestWindow>) {
    let action = subline_tutorial::chapters().iter().find(|ch| ch.id == chapter).and_then(|ch| ch.steps.iter().find(|s| s.id == step)).and_then(|s| s.action.clone());
    let read = card.buttons.iter().any(|b| b.name == "next");
    if read {
        return tap_button(c, "next");
    }
    if let Some(action) = &action {
        match key_of(c, action) {
            Some(combo) if action == "terminal" => {
                // The machine's terminal is not for a test: a window comes as one would.
                assert!(card.how.contains(&combo.replace("Mod", "Super")), "the card shows {combo}: {}", card.how);
                let app = format!("test.tour{}", windows.len());
                let w = TestWindow::open(&c.wayland, &app, 0xff3366cc);
                wait_for("its first buffer", || (w.drawn_width.load(Ordering::Relaxed) > 0).then_some(()));
                windows.push(w);
                return;
            }
            Some(combo) => {
                assert!(card.how.contains(&combo.replace("Mod", "Super")), "the card shows {combo}: {}", card.how);
                // As a person does: again while it has not come (through a cell's tiles to its edge).
                for _ in 0..4 {
                    press(c, &combo);
                    let moved = (0..30).any(|_| {
                        std::thread::sleep(std::time::Duration::from_millis(100));
                        c.state().tutorial.is_none_or(|t| t.passed || t.step != card.step || t.chapter != chapter)
                    });
                    if moved {
                        return;
                    }
                }
                return;
            }
            None => {
                assert!(!card.how.is_empty(), "{chapter}.{step}: some way of doing {action} is shown");
                return c.action(serde_json::from_value(serde_json::Value::String(action.clone())).unwrap());
            }
        }
    }
    match (chapter, step) {
        ("space", "back") => {
            for _ in 0..3 {
                if c.state().view != subline_ipc::View::Overview {
                    break;
                }
                press(c, "Escape");
                c.wait_still();
            }
        }
        ("top", "detail") => {
            let tile = c.cc().tiles.first().map(|t| format!("tile:{}", t.name)).expect("a tile");
            c.wait_still();
            c.cc_hold(&tile);
        }
        ("keyboard", "hangul") => {
            c.send(Request::KeyTap { code: 122 });
        }
        _ => panic!("the test does not know how to do {chapter}.{step}"),
    }
}

fn walk(c: &Compositor) {
    c.send(Request::Tutorial(TutorialCommand::Start(None)));
    let mut windows = Vec::new();
    let mut seen = Vec::new();
    loop {
        let now = card(c);
        if seen.last().is_some_and(|l: &String| !l.starts_with(&format!("{}.", now.chapter))) {
            // A chapter done goes on to the next by itself.
            let before = seen.last().unwrap().split('.').next().unwrap().to_owned();
            seen.push(format!("{before}.end"));
        }
        let Some(step) = now.step.clone() else {
            seen.push(format!("{}.end", now.chapter));
            assert!(!now.buttons.iter().any(|b| b.name == "next"), "the last chapter ends on its card");
            tap_button(c, "done");
            wait_for("done, the card away", || c.state().tutorial.is_none().then_some(()));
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
    let all: Vec<&str> = subline_tutorial::chapters().iter().map(|ch| ch.id.as_str()).collect();
    for ch in all {
        assert!(seen.contains(&format!("{ch}.end")), "{ch} was walked to its end: {seen:?}");
    }
}

#[test]
fn every_chapter_walks_in_the_grid() {
    let c = Compositor::start_with("1280x800", 0, &[], &[]);
    c.wait_still();
    walk(&c);
}

#[test]
fn every_chapter_walks_on_a_ribbon() {
    let c = Compositor::start_configured("1280x800", 0, FIXED);
    c.wait_still();
    walk(&c);
}

#[test]
fn the_first_login_is_offered_it_once() {
    let state = std::env::temp_dir().join(format!("subline-tour-state-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&state);
    std::fs::create_dir_all(&state).unwrap();
    let offer = "version = 1\n[tutorial]\noffer = true\n";
    let offered = |c: &Compositor| c.state().notification_list.iter().any(|n| n.summary == "subline 둘러보기");
    {
        let c = Compositor::start_custom("1280x800", 0, &[], &[("XDG_STATE_HOME", &state)], Some(offer));
        wait_for("the offer", || offered(&c).then_some(()));
        assert!(state.join("subline/tutorial.json").exists(), "remembered at once");
        c.send(Request::Tutorial(TutorialCommand::Start(None)));
        card(&c);
        wait_for("the offer put away once taken", || (!offered(&c)).then_some(()));
    }
    let c = Compositor::start_custom("1280x800", 0, &[], &[("XDG_STATE_HOME", &state)], Some(offer));
    c.wait_still();
    assert!(!offered(&c), "once");
    let _ = std::fs::remove_dir_all(&state);
}

#[test]
fn the_action_starts_it_where_it_was_left_and_closes_it() {
    let c = Compositor::start_with("1280x800", 0, &[], &[]);
    c.action(subline_ipc::Action::Tutorial);
    assert_eq!(card(&c).chapter, "space");
    c.action(subline_ipc::Action::Tutorial);
    wait_for("away", || c.state().tutorial.is_none().then_some(()));
    c.send(Request::Tutorial(TutorialCommand::Start(Some("tools".into()))));
    let first = card(&c);
    assert!(first.buttons.iter().any(|b| b.name == "back"));
    let tools = card(&c);
    assert_eq!((tools.chapter.as_str(), tools.step.as_deref()), ("tools", Some("capture")));
    assert!(tools.how.contains("Super+Shift+S"), "{}", tools.how);
    c.action(subline_ipc::Action::Screenshot);
    wait_for("capture mode", || c.state().capture);
    wait_for("the card out of capture mode's way", || c.state().tutorial.filter(|t| t.hidden && t.chapter == "tools"));
    c.send(Request::Key { code: 1, pressed: true });
    c.send(Request::Key { code: 1, pressed: false });
    wait_for("capture mode gone", || c.state().capture.is_none().then_some(()));
    wait_for("the card back", || c.state().tutorial.filter(|t| !t.hidden));
    assert_eq!(tools.buttons.iter().map(|b| b.name.as_str()).collect::<Vec<_>>(), ["close", "contents", "back", "next"]);
    tap_button(&c, "back");
    let before = wait_for("back a step, into the chapter before", || c.state().tutorial.filter(|t| t.chapter != "tools"));
    assert_eq!(before.chapter, "keyboard");
    tap_button(&c, "next");
    wait_for("and on again", || c.state().tutorial.filter(|t| t.chapter == "tools" && t.step.as_deref() == Some("capture")));
    let next = card(&c);
    assert!(next.buttons.iter().any(|b| b.name == "next") && c.state().tutorial.is_some());
    press(&c, "Alt+Return");
    wait_for("Alt+Enter, the step after", || c.state().tutorial.filter(|t| t.step.as_deref() == Some("window")));
    let [_, y, _, h] = tools.rect;
    let [_, top, _, height] = c.state().work_area;
    c.send(Request::Tutorial(TutorialCommand::Start(Some("tiles.left".into()))));
    wait_for("one step alone", || c.state().tutorial.filter(|t| t.chapter == "tiles" && t.step.as_deref() == Some("left")));
    assert!(y > top + height / 2 && y + h <= top + height, "at the bottom of the work area: {:?}", tools.rect);
}
