mod common;

use std::{
    io::{Read, Write},
    os::unix::net::{UnixListener, UnixStream},
    sync::{Arc, Mutex},
};

use common::{Compositor, wait_for};
use serde_json::{Value, json};

/// Keys on the 952x1520 portrait keyboard (see osk.rs): rows of 50 px over the bottom-edge zone.
const TOP: f64 = 1520.0 - 35.0 - 250.0;

fn at(row: usize, units: f64) -> (f64, f64) {
    (units / 15.0, (TOP + 50.0 * row as f64 + 25.0) / 1520.0)
}

fn tap(compositor: &Compositor, p: (f64, f64)) {
    compositor.replay_finger(&[(0, p.0, p.1)]);
}

fn receive(stream: &mut UnixStream) -> Option<Value> {
    let mut len = [0u8; 4];
    stream.read_exact(&mut len).ok()?;
    let mut body = vec![0u8; u32::from_ne_bytes(len) as usize];
    stream.read_exact(&mut body).ok()?;
    serde_json::from_slice(&body).ok()
}

fn reply(stream: &mut UnixStream, value: Value) {
    let body = value.to_string();
    stream.write_all(&(body.len() as u32).to_ne_bytes()).unwrap();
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
                "create_session" => json!({"type": "auth_message", "auth_message_type": "secret", "auth_message": "Password: "}),
                "post_auth_message_response" if request["response"] == "pw" => json!({"type": "success"}),
                "post_auth_message_response" => json!({"type": "error", "error_type": "auth_error", "description": "pam"}),
                // As the real greetd does: the failed session is gone already.
                "cancel_session" => json!({"type": "error", "error_type": "error", "description": "unable to send message: Connection refused (os error 111)"}),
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
    let mut compositor = Compositor::start_with("952x1520", 0, &["--greeter"], &[("GREETD_SOCK", &sock), ("HOME", &dir)]);
    wait_for("keyboard up", || compositor.state().osk.then_some(()));
    compositor.wait_still();
    let types = || log.lock().unwrap().iter().map(|r| r["type"].as_str().unwrap().to_owned()).collect::<Vec<_>>();
    let enter = at(2, 13.875);

    // A wrong password: greetd says no, the greeter cancels and starts over.
    tap(&compositor, at(1, 1.5 + 1.5)); // w
    tap(&compositor, enter);
    wait_for("cancelled", || (types() == ["create_session", "post_auth_message_response", "cancel_session"]).then_some(()));
    assert_eq!(log.lock().unwrap()[1]["response"], "w");

    // "pw" (q w e r t y u i o p: p is the tenth letter after Tab's 1.5 units).
    tap(&compositor, at(1, 1.5 + 9.5));
    tap(&compositor, at(1, 1.5 + 1.5));
    tap(&compositor, enter);
    assert!(compositor.wait_exit(), "the greeter leaves once the session is started");
    let log = log.lock().unwrap();
    assert_eq!(log[3], json!({"type": "create_session", "username": log[0]["username"]}));
    assert_eq!(log[4]["response"], "pw", "the field was cleared after the failure");
    assert_eq!(log[5]["type"], "start_session");
    assert_eq!(log[5]["cmd"][0], "/bin/sh");
    let _ = std::fs::remove_dir_all(&dir);
}
