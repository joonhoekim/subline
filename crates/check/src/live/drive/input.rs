use std::{path::Path, time::Duration};

use subline_gesture::Trace;
use subline_ipc::{EdgeKind, EdgeOutcome, Event, Request, Response, View};

use crate::inject::Command as Inject;

use crate::live::{
    Live, Via,
    report::{Done, Step},
    server::Server,
};

impl Live {
    /// English as the input language, so typed letters stay letters; whether it was switched.
    pub(super) fn latin(&mut self) -> Result<bool, String> {
        let state = self.state()?;
        let english = |id: &str| id.split([':', '@']).next() == Some("en");
        if english(&state.language) {
            return Ok(false);
        }
        let Some(id) = state.languages.iter().find(|id| english(id)) else {
            return Err(format!("no English among {}", state.languages.join(", ")));
        };
        self.send(&Request::Language(id.clone()))?;
        Ok(true)
    }

    pub(in crate::live) fn d_inject(&mut self) -> Step {
        if self.via == Via::Replay {
            return Ok(Done::Info(
                "touches go through IPC replay, keys through IPC key".into(),
            ));
        }
        let server = Server::start(self.isolated)?;
        let ready = server.ready.clone();
        self.server = Some(server);
        let panel = self.panel()?;
        let devices = self.until(
            "the injected devices in libinput",
            Duration::from_secs(5),
            |s| {
                let Ok(Response::Inputs(devices)) = s.send(&Request::Inputs) else {
                    return None;
                };
                let touch = devices.iter().find(|d| d.name == ready.touch)?;
                devices
                    .iter()
                    .any(|d| d.name == ready.keyboard && d.keyboard)
                    .then(|| touch.display.clone())
            },
        )?;
        match devices {
            Some(display) if display == panel.name => Ok(Done::Pass(format!(
                "{} (axes like {}) lands on {display}; {} is a keyboard",
                ready.touch,
                ready.like.as_deref().unwrap_or("the panel's pixels"),
                ready.keyboard
            ))),
            other => Err(format!(
                "{} lands on {other:?}, not {}",
                ready.touch, panel.name
            )),
        }
    }

    pub(super) fn gesture(&mut self, name: &str, trace: Trace) -> Result<(), String> {
        self.trace_n += 1;
        let path = self
            .out
            .join(format!("traces/{:03}-{name}.jsonl", self.trace_n));
        trace.write(&path).map_err(|e| e.to_string())?;
        self.play(&path)
    }

    pub(super) fn play(&mut self, path: &Path) -> Result<(), String> {
        match (&mut self.server, self.via) {
            (Some(server), Via::Uinput) => server.send(&Inject::Play(path.to_owned()))?,
            _ => {
                self.send(&Request::Replay {
                    path: path.to_owned(),
                })?;
            }
        }
        // libinput and the shell take the last frame in a few ms; the animations then run.
        std::thread::sleep(Duration::from_millis(120));
        Ok(())
    }

    pub(super) fn keys(&mut self, combos: &[&str]) -> Result<(), String> {
        match (&mut self.server, self.via) {
            (Some(server), Via::Uinput) => server.send(&Inject::Keys(
                combos.iter().map(|c| c.to_string()).collect(),
            ))?,
            _ => {
                for combo in combos {
                    let codes: Vec<u16> = combo
                        .split('+')
                        .map(|k| crate::inject::key_code(k).ok_or(format!("no key {k}")))
                        .collect::<Result<_, _>>()?;
                    for (pressed, order) in [
                        (true, codes.clone()),
                        (false, codes.iter().rev().copied().collect()),
                    ] {
                        for code in order {
                            self.send(&Request::Key {
                                code: code as u32,
                                pressed,
                            })?;
                        }
                    }
                }
            }
        }
        std::thread::sleep(Duration::from_millis(100));
        Ok(())
    }

    pub(in crate::live) fn view(&self) -> Result<View, String> {
        Ok(self.state()?.view)
    }

    pub(super) fn edge_ended(&self, mark: usize, edge: EdgeKind) -> Option<EdgeOutcome> {
        match self.event_since(
            mark,
            Duration::from_secs(2),
            |e| matches!(e, Event::EdgeEnded { edge: e2, .. } if *e2 == edge),
        ) {
            Some(Event::EdgeEnded { outcome, .. }) => Some(outcome),
            _ => None,
        }
    }
}
