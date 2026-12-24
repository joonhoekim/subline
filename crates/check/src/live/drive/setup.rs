use std::{fs, time::Duration};

use subline_ipc::{Action, PerfCommand, Request, ShellState, View};

use crate::live::{
    Live,
    report::{Done, Step},
    state_home,
};

impl Live {
    pub(in crate::live) fn d_prepare(&mut self) -> Step {
        let session = state_home().join("subline/session.json");
        if session.exists() {
            let _ = fs::copy(&session, self.out.join("session-before.json"));
        }
        let state = self.state()?;
        let panel = self.panel()?;
        self.initial_transform = panel.transform.clone();
        self.perf_was_on = self.perf(PerfCommand::Status)?.on;
        if state.screen_off {
            self.send(&Request::ScreenPower(true))?;
        }
        // A known start: no panel, dock or overview over the view, and English keys. What was open
        // comes back at the end.
        self.calm()?;
        let latin = self.latin()?;
        self.perf(PerfCommand::On)?;
        self.perf(PerfCommand::Reset)?;
        self.settle();
        self.shot("start");
        let found = [
            (state.view == View::Overview, "the overview"),
            (state.control_center, "control center"),
            (state.notifications, "the panel"),
            (state.dock && state.view == View::Cell, "the dock"),
            (latin, "the input language"),
        ];
        let found: Vec<&str> = found
            .iter()
            .filter(|(on, _)| *on)
            .map(|(_, what)| *what)
            .collect();
        self.initial = Some(state);
        let found = if found.is_empty() {
            String::new()
        } else {
            format!("; put away {}, back at the end", found.join(", "))
        };
        Ok(Done::Pass(format!(
            "session saved; panel {} {}{found}",
            panel.name, panel.transform
        )))
    }

    /// Nothing over the view: control center, the panel, the overview and the dock put away, each
    /// until the state says so.
    fn calm(&mut self) -> Result<(), String> {
        for _ in 0..3 {
            let state = self.state()?;
            let open = [
                (state.control_center, Action::ControlCenter),
                (state.notifications, Action::Notifications),
                (state.view == View::Overview, Action::Overview),
                (state.dock, Action::ToggleDock),
            ];
            let Some((_, action)) = open.into_iter().find(|(on, _)| *on) else {
                return Ok(());
            };
            self.send(&Request::action(action))?;
            self.settle();
        }
        let s = self.state()?;
        match (s.control_center, s.notifications, s.view, s.dock) {
            (false, false, View::Home | View::Cell, false) => Ok(()),
            (cc, panel, view, dock) => Err(format!(
                "could not put away what was open: control center {cc}, panel {panel}, view {view:?}, dock {dock}"
            )),
        }
    }

    pub(in crate::live) fn d_restore(&mut self) -> Step {
        let mut notes = Vec::new();
        let mut errors = Vec::new();
        for id in std::mem::take(&mut self.opened) {
            if self.send(&Request::CloseWindow(id)).is_ok() {
                notes.push(format!("closed {id}"));
            }
        }
        std::thread::sleep(Duration::from_secs(1));
        for mut child in std::mem::take(&mut self.children) {
            if child.try_wait().ok().flatten().is_none() {
                let _ = child.kill();
            }
            let _ = child.wait();
        }
        self.server = None;
        let Some(initial) = self.initial.clone() else {
            return Ok(Done::Skip("nothing to restore".into()));
        };
        if self.state().is_ok_and(|s| s.locked) {
            errors.push("still locked".to_owned());
        }
        if let Err(e) = self.calm() {
            errors.push(e);
        }
        let _ = self.send(&Request::grid(initial.grid));
        let _ = self.send(&Request::cell(initial.cell.x, initial.cell.y));
        self.settle();
        if self.view()? != initial.view
            && matches!(
                (initial.view, self.view()?),
                (View::Home, View::Cell) | (View::Cell, View::Home)
            )
        {
            self.send(&Request::action(Action::Home))?;
            self.settle();
        }
        if initial.view == View::Overview && self.view()? != View::Overview {
            self.send(&Request::action(Action::Overview))?;
            self.until(
                "the overview it was found in",
                Duration::from_secs(3),
                |s| s.view().ok().filter(|v| *v == View::Overview),
            )
            .map_err(|e| errors.push(e))
            .ok();
            self.settle();
        }
        for (was, action, what) in [
            (initial.notifications, Action::Notifications, "the panel"),
            (
                initial.control_center,
                Action::ControlCenter,
                "control center",
            ),
        ] {
            if was {
                self.send(&Request::action(action))?;
                self.settle();
                notes.push(format!("{what} open again"));
            }
        }
        if initial.dock && initial.view == View::Cell && !self.state()?.dock {
            let _ = self.send(&Request::action(Action::ToggleDock));
            self.settle();
        }
        if self.state()?.language != initial.language {
            self.send(&Request::Language(initial.language.clone()))?;
            notes.push(format!("{} typed again", initial.language));
        }
        if self.transform()? != self.initial_transform {
            errors.push(format!(
                "the panel is at {}, was {}",
                self.transform()?,
                self.initial_transform
            ));
        }
        if !self.perf_was_on {
            let _ = self.perf(PerfCommand::Off);
        }
        if initial.screen_off {
            self.send(&Request::ScreenPower(false))?;
        }
        let now = self.state()?;
        let windows = |s: &ShellState| -> Vec<u64> {
            let mut w: Vec<u64> = s.grids.iter().flat_map(|g| g.windows.clone()).collect();
            w.sort_unstable();
            w
        };
        if windows(&now) != windows(&initial) {
            errors.push(format!(
                "windows {:?}, were {:?}",
                windows(&now),
                windows(&initial)
            ));
        }
        if now.view != initial.view {
            errors.push(format!("view {:?}, was {:?}", now.view, initial.view));
        }
        for (now, was, what) in [
            (now.control_center, initial.control_center, "control center"),
            (now.notifications, initial.notifications, "the panel"),
        ] {
            if now != was {
                errors.push(format!("{what} {now}, was {was}"));
            }
        }
        if now.language != initial.language {
            errors.push(format!(
                "the input language {}, was {}",
                now.language, initial.language
            ));
        }
        let session = state_home().join("subline/session.json");
        if let (Ok(a), Ok(b)) = (
            fs::read_to_string(self.out.join("session-before.json")),
            fs::read_to_string(&session),
        ) {
            let _ = fs::write(self.out.join("session-after.json"), &b);
            notes.push(if a == b {
                "session.json as it was".into()
            } else {
                "session.json differs (see session-before/after.json)".into()
            });
        }
        self.shot("restored");
        if errors.is_empty() {
            Ok(Done::Pass(notes.join(", ")))
        } else {
            Err(format!("{}; {}", errors.join("; "), notes.join(", ")))
        }
    }
}
