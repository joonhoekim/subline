use std::time::Duration;

use subline_ipc::{Action, PerfCommand, Request};

use crate::gestures::{self as g, Edge};

use crate::live::{
    Live,
    report::{Done, Step},
};

impl Live {
    pub(in crate::live) fn transform(&self) -> Result<String, String> {
        Ok(self.panel()?.transform)
    }

    pub(in crate::live) fn d_rotation(&mut self) -> Step {
        let state = self.state()?;
        if state.rotation_lock {
            return Ok(Done::Skip("rotation is locked".into()));
        }
        if !state.auto_rotate {
            return Ok(Done::Skip("the panel does not follow the sensor (display.auto_rotate: a keyboard to type on, or never)".into()));
        }
        let initial = self.transform()?;
        let back = match initial.as_str() {
            "90" => "left-up",
            "180" => "bottom-up",
            "270" => "right-up",
            _ => "normal",
        };
        let (turn, want) = if initial == "90" {
            ("normal", "normal")
        } else {
            ("left-up", "90")
        };
        self.perf(PerfCommand::Reset)?;
        self.send(&Request::Sensor(turn.into()))?;
        let turned = self.until(
            &format!("the panel to turn to {want}"),
            Duration::from_secs(5),
            |s| s.transform().ok().filter(|t| t == want),
        );
        self.settle();
        let frames = self.perf(PerfCommand::Status)?.frames;
        self.shot("turned");
        let mut touch = Ok(());
        if turned.is_ok() {
            let screen = self.screen()?;
            self.gesture(
                "turned-edge-top",
                g::edge(screen, Edge::Top, 0.5, 60.0, 120, 0),
            )?;
            touch = self
                .until(
                    "notifications from a pull at the turned top",
                    Duration::from_secs(3),
                    |s| s.state().ok().filter(|st| st.notifications),
                )
                .map(|_| ());
            self.settle();
            self.shot("turned-panel");
            if self.state()?.notifications {
                self.send(&Request::action(Action::Notifications))?;
                self.settle();
            }
        }
        self.send(&Request::Sensor(back.into()))?;
        let restored = self.until("the panel to turn back", Duration::from_secs(5), |s| {
            s.transform().ok().filter(|t| *t == initial)
        });
        self.settle();
        turned?;
        restored?;
        touch.map_err(|e| format!("turned, but touch did not follow: {e}"))?;
        Ok(Done::Pass(format!(
            "sensor {turn}: {initial} → {want} in {frames} frames, a top pull opened the panel on the turned screen; back to {initial}"
        )))
    }
}
