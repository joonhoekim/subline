mod common;

use std::{
    io::{Read, Write},
    os::unix::net::{UnixListener, UnixStream},
    sync::{Arc, Mutex},
};

use common::{Compositor, keys::at, wait_for};
use serde_json::{Value, json};
use subline_ipc::{PowerHook, Request};

fn receive(stream: &mut UnixStream) -> Option<Value> {
    let mut len = [0u8; 4];
    stream.read_exact(&mut len).ok()?;
    let mut body = vec![0u8; u32::from_ne_bytes(len) as usize];
    stream.read_exact(&mut body).ok()?;
    serde_json::from_slice(&body).ok()
}

fn reply(stream: &mut UnixStream, value: Value) {
    let body = value.to_string();
    stream
        .write_all(&(body.len() as u32).to_ne_bytes())
        .unwrap();
    stream.write_all(body.as_bytes()).unwrap();
}

/// A greetd that wants the password "pw" and records every request.
fn mock_greetd(path: &std::path::Path) -> Arc<Mutex<Vec<Value>>> {
    let listener = UnixListener::bind(path).unwrap();
    let log = Arc::new(Mutex::new(Vec::new()));
    let seen = log.clone();
    std::thread::spawn(move || {
        let (mut stream, _) = listener.accept().unwrap();
        while let Some(request) = receive(&mut stream) {
            seen.lock().unwrap().push(request.clone());
            let answer = match request["type"].as_str().unwrap() {
                "create_session" => {
                    json!({"type": "auth_message", "auth_message_type": "secret", "auth_message": "Password: "})
                }
                "post_auth_message_response" if request["response"] == "pw" => {
                    json!({"type": "success"})
                }
                "post_auth_message_response" => {
                    json!({"type": "error", "error_type": "auth_error", "description": "pam"})
                }
                // As the real greetd does: the failed session is gone already.
                "cancel_session" => {
                    json!({"type": "error", "error_type": "error", "description": "unable to send message: Connection refused (os error 111)"})
                }
                _ => json!({"type": "success"}),
            };
            reply(&mut stream, answer);
        }
    });
    log
}

#[test]
fn logs_in_through_greetd_with_the_osk() {
    let dir = std::env::temp_dir().join(format!("subline-greeter-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let sock = dir.join("greetd.sock");
    let log = mock_greetd(&sock);
    let share = dir.join("share");
    std::fs::create_dir_all(share.join("wayland-sessions")).unwrap();
    std::fs::write(
        share.join("wayland-sessions/subline.desktop"),
        "[Desktop Entry]\nName=subline\nExec=subline-session\nDesktopNames=subline\n",
    )
    .unwrap();
    let mut compositor = Compositor::new("952x1520")
        .args(&["--greeter"])
        .envs(&[
            ("GREETD_SOCK", &sock),
            ("HOME", &dir),
            ("XDG_DATA_DIRS", &share),
        ])
        .start();
    wait_for("keyboard up", || compositor.state().osk.then_some(()));
    compositor.wait_still();
    assert!(
        !compositor.state().osk_hangul,
        "a password is Latin, and the keys show it"
    );
    let types = || {
        log.lock()
            .unwrap()
            .iter()
            .map(|r| r["type"].as_str().unwrap().to_owned())
            .collect::<Vec<_>>()
    };
    let enter = at(2, 13.875);

    // A wrong password: greetd says no, the greeter cancels and starts over.
    compositor.tap(at(1, 1.5 + 1.5)); // w
    compositor.tap(enter);
    wait_for("cancelled", || {
        (types()
            == [
                "create_session",
                "post_auth_message_response",
                "cancel_session",
            ])
        .then_some(())
    });
    assert_eq!(log.lock().unwrap()[1]["response"], "w");

    // "pw" (q w e r t y u i o p: p is the tenth letter after Tab's 1.5 units).
    compositor.tap(at(1, 1.5 + 9.5));
    compositor.tap(at(1, 1.5 + 1.5));
    compositor.tap(enter);
    assert!(
        compositor.wait_exit(),
        "the greeter leaves once the session is started"
    );
    let log = log.lock().unwrap();
    assert_eq!(
        log[3],
        json!({"type": "create_session", "username": log[0]["username"]})
    );
    assert_eq!(
        log[4]["response"], "pw",
        "the field was cleared after the failure"
    );
    assert_eq!(log[5]["type"], "start_session");
    assert_eq!(log[5]["cmd"][0], "/bin/sh");
    assert_eq!(
        log[5]["env"],
        json!([
            "XDG_SESSION_TYPE=wayland",
            "XDG_SESSION_DESKTOP=subline",
            "XDG_CURRENT_DESKTOP=subline"
        ]),
        "the session entry's environment, as GDM gives it"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

/// Every display shows the login screen, drawn in the look and accent the user picked last left; a
/// click on any display's button logs in.
#[test]
fn every_display_shows_the_screen_in_the_users_look() {
    let dir = std::env::temp_dir().join(format!("subline-greeter-look-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let (state, looks) = (dir.join(".local/state/subline"), dir.join("looks"));
    std::fs::create_dir_all(&state).unwrap();
    std::fs::create_dir_all(&looks).unwrap();
    let me = String::from_utf8(
        std::process::Command::new("id")
            .arg("-un")
            .output()
            .unwrap()
            .stdout,
    )
    .unwrap()
    .trim()
    .to_owned();
    std::fs::write(state.join("greeter"), format!("{me}\n")).unwrap();
    std::fs::write(looks.join(format!("{me}.toml")), "base = \"paper\"\n").unwrap();
    std::fs::write(looks.join(format!("{me}.accent")), "#e01b24\n").unwrap();
    let sock = dir.join("greetd.sock");
    let log = mock_greetd(&sock);
    let compositor = Compositor::new("952x1520,1280x720")
        .args(&["--greeter"])
        .envs(&[
            ("GREETD_SOCK", &sock),
            ("HOME", &dir),
            ("SUBLINE_SHARED_LOOKS", &looks),
        ])
        .start();
    wait_for("keyboard up", || compositor.state().osk.then_some(()));
    compositor.wait_still();

    const GROUND: [u8; 3] = [0xf4, 0xf1, 0xea];
    const ACCENT: [u8; 3] = [0xe0, 0x1b, 0x24];
    let outputs = compositor.outputs();
    assert_eq!(outputs.outputs.len(), 2);
    for output in &outputs.outputs {
        let shot = compositor.screenshot_of(Some(&output.name));
        assert_eq!(
            shot.pixel((2, 2)),
            GROUND,
            "{}: paper's ground",
            output.name
        );
        let accent =
            (0..shot.height).any(|y| (0..shot.width).any(|x| shot.pixel((x, y)) == ACCENT));
        assert!(
            accent,
            "{}: the password's next dot in the user's accent",
            output.name
        );
    }

    // The second display's button: the lowest band of ink left of the middle, clear of its words.
    let [x, y, w, _] = outputs.outputs[1].logical;
    let shot = compositor.screenshot_of(Some(&outputs.outputs[1].name));
    let left = shot.width / 2 - 200;
    let ink: Vec<usize> = (0..shot.height)
        .filter(|&y| shot.pixel((left, y))[0] < 120)
        .collect();
    let bottom = *ink.last().expect("ink down the middle");
    let top = ink
        .iter()
        .rev()
        .zip(0..)
        .take_while(|(y, i)| **y + i == bottom)
        .last()
        .map(|(y, _)| *y)
        .unwrap();
    assert!(
        bottom - top > 30,
        "a button, not a line of text: {top}..{bottom}"
    );
    let target = (
        x as f64 + w as f64 / 2.0,
        y as f64 + (top + bottom) as f64 / 2.0 * w as f64 / shot.width as f64,
    );
    let at = compositor.outputs().pointer;
    compositor.pointer_by(target.0 - at[0], target.1 - at[1]);
    compositor.click();
    wait_for("asked for a session", || {
        log.lock()
            .unwrap()
            .first()
            .map(|r| assert_eq!(r["type"], "create_session"))
    });
    drop(compositor);
    let _ = std::fs::remove_dir_all(&dir);
}

/// Typing on a physical keyboard puts the on-screen one away; the password is typed all the same.
#[test]
fn a_physical_key_puts_the_keyboard_away() {
    let dir = std::env::temp_dir().join(format!("subline-greeter-keys-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let sock = dir.join("greetd.sock");
    let log = mock_greetd(&sock);
    let mut compositor = Compositor::new("952x1520")
        .args(&["--greeter"])
        .envs(&[("GREETD_SOCK", &sock), ("HOME", &dir)])
        .start();
    wait_for("keyboard up", || compositor.state().osk.then_some(()));
    compositor.send(Request::KeyTap { code: 25 });
    wait_for("keyboard down", || (!compositor.state().osk).then_some(()));
    compositor.send(Request::KeyTap { code: 17 });
    compositor.send(Request::KeyTap { code: 28 });
    assert!(compositor.wait_exit(), "logged in");
    assert_eq!(log.lock().unwrap()[1]["response"], "pw");
    let _ = std::fs::remove_dir_all(&dir);
}

/// The power key blanks the login screen and lights it again, never locks, and the key that wakes
/// the machine only wakes it.
#[test]
fn the_power_key_blanks_and_the_waking_key_only_wakes() {
    let dir = std::env::temp_dir().join(format!("subline-greeter-power-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let sock = dir.join("greetd.sock");
    let _log = mock_greetd(&sock);
    let compositor = Compositor::new("952x1520")
        .args(&["--greeter"])
        .envs(&[("GREETD_SOCK", &sock), ("HOME", &dir)])
        .start();
    compositor.send(Request::DeviceKey { code: 116 });
    let s = compositor.state();
    assert!(s.screen_off && !s.locked, "{:?}", s.power);
    compositor.send(Request::DeviceKey { code: 116 });
    assert!(!compositor.state().screen_off);
    compositor.send(Request::Power(PowerHook::PrepareForSleep(true)));
    compositor.send(Request::Power(PowerHook::PrepareForSleep(false)));
    compositor.send(Request::DeviceKey { code: 116 });
    let s = compositor.state();
    assert!(
        !s.screen_off && !s.locked,
        "the key that woke it: {:?}",
        s.power
    );
    let _ = std::fs::remove_dir_all(&dir);
}
