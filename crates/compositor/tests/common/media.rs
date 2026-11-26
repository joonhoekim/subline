//! An MPRIS player on a test's bus.

use std::{
    collections::HashMap,
    sync::{Arc, Mutex},
};

use zbus::zvariant::{ObjectPath, OwnedObjectPath, OwnedValue, Value};

use super::{Bus, wait_for};

/// An MPRIS player of the test's own, which notes what it is asked.
pub struct Fake {
    pub calls: Arc<Mutex<Vec<String>>>,
}

struct FakeRoot {
    name: &'static str,
    calls: Arc<Mutex<Vec<String>>>,
}

#[zbus::interface(name = "org.mpris.MediaPlayer2")]
impl FakeRoot {
    fn raise(&self) {
        self.calls.lock().unwrap().push("Raise".into());
    }

    #[zbus(property)]
    fn identity(&self) -> String {
        self.name.to_owned()
    }
}

struct FakePlayer {
    status: &'static str,
    title: &'static str,
    calls: Arc<Mutex<Vec<String>>>,
}

#[zbus::interface(name = "org.mpris.MediaPlayer2.Player")]
impl FakePlayer {
    fn play_pause(&self) {
        self.calls.lock().unwrap().push("PlayPause".into());
    }

    fn next(&self) {
        self.calls.lock().unwrap().push("Next".into());
    }

    fn play(&self) {
        self.calls.lock().unwrap().push("Play".into());
    }

    fn pause(&self) {
        self.calls.lock().unwrap().push("Pause".into());
    }

    fn stop(&self) {
        self.calls.lock().unwrap().push("Stop".into());
    }

    fn previous(&self) {
        self.calls.lock().unwrap().push("Previous".into());
    }

    fn set_position(&self, track: OwnedObjectPath, position: i64) {
        self.calls
            .lock()
            .unwrap()
            .push(format!("SetPosition {} {position}", track.as_str()));
    }

    #[zbus(property)]
    fn playback_status(&self) -> String {
        self.status.to_owned()
    }

    #[zbus(property)]
    fn metadata(&self) -> HashMap<String, OwnedValue> {
        let value = |v: Value| OwnedValue::try_from(v).unwrap();
        HashMap::from([
            (
                "mpris:trackid".to_owned(),
                value(Value::from(ObjectPath::try_from("/track/1").unwrap())),
            ),
            ("mpris:length".to_owned(), OwnedValue::from(200_000_000i64)),
            ("xesam:title".to_owned(), value(Value::from(self.title))),
            ("xesam:artist".to_owned(), value(Value::from(vec!["Band"]))),
        ])
    }

    #[zbus(property)]
    fn position(&self) -> i64 {
        10_000_000
    }

    #[zbus(property)]
    fn rate(&self) -> f64 {
        1.0
    }
}

impl Fake {
    pub fn start(
        bus: &Bus,
        name: &'static str,
        status: &'static str,
        title: &'static str,
    ) -> (Self, zbus::blocking::Connection) {
        let calls = Arc::new(Mutex::new(Vec::new()));
        let conn = zbus::blocking::connection::Builder::address(bus.address.as_str())
            .unwrap()
            .serve_at(
                "/org/mpris/MediaPlayer2",
                FakeRoot {
                    name,
                    calls: calls.clone(),
                },
            )
            .unwrap()
            .serve_at(
                "/org/mpris/MediaPlayer2",
                FakePlayer {
                    status,
                    title,
                    calls: calls.clone(),
                },
            )
            .unwrap()
            .name(format!("org.mpris.MediaPlayer2.{name}"))
            .unwrap()
            .build()
            .unwrap();
        (Self { calls }, conn)
    }

    pub fn wait(&self, what: &str) -> String {
        wait_for(what, || {
            self.calls
                .lock()
                .unwrap()
                .iter()
                .find(|c| c.starts_with(what))
                .cloned()
        })
    }
}
