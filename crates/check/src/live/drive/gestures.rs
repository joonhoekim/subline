use std::{path::Path, time::Duration};

use subline_ipc::{Action, Request, View};

use crate::gestures::{self as g};

use crate::live::{
    Live,
    report::{Done, Step},
};

const TRACES: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../traces");

impl Live {
    fn focus(&self) -> Result<(Option<u64>, usize, usize), String> {
        let s = self.state()?;
        let column = s.cells.get(s.current_cell).map_or(0, |w| w.active_tile);
        Ok((s.focused_window, s.current_cell, column))
    }

    pub(in crate::live) fn d_swipe(&mut self) -> Step {
        let screen = self.screen()?;
        let before = self.focus()?;
        self.gesture(
            "three-left",
            g::swipe(screen, 3, (0.75, 0.5), (0.25, 0.5), 250, 0),
        )?;
        self.settle();
        let after = self.focus()?;
        self.shot("swiped");
        self.gesture(
            "three-right",
            g::swipe(screen, 3, (0.25, 0.5), (0.75, 0.5), 250, 0),
        )?;
        self.settle();
        let back = self.focus()?;
        if after == before {
            // At the last column a swipe that way has nowhere to go; the other way must.
            if back == before {
                return Err(format!(
                    "three-finger swipes both ways left focus at {before:?}"
                ));
            }
            self.gesture(
                "three-left-back",
                g::swipe(screen, 3, (0.75, 0.5), (0.25, 0.5), 250, 0),
            )?;
            self.settle();
            return Ok(Done::Pass(format!(
                "left: stayed at the end; right: {before:?} → {back:?}"
            )));
        }
        if back != before {
            return Err(format!(
                "left went {before:?} → {after:?}, right came to {back:?}"
            ));
        }
        Ok(Done::Pass(format!(
            "three fingers left: {before:?} → {after:?}, right: back"
        )))
    }

    pub(in crate::live) fn d_pinch(&mut self) -> Step {
        let screen = self.screen()?;
        if self.view()? != View::Cell {
            return Ok(Done::Skip("not in the cell view".into()));
        }
        self.gesture(
            "four-pinch-in",
            g::pinch(screen, 4, (0.5, 0.5), 40.0, 12.0, 300, 100),
        )?;
        let got = self.until("the overview", Duration::from_secs(3), |s| {
            s.view().ok().filter(|v| *v == View::Overview)
        });
        self.settle();
        self.shot("pinched");
        self.leave_overview()?;
        got.map(|_| Done::Pass("four fingers pinched in: overview".into()))
    }

    pub(in crate::live) fn d_long_press(&mut self) -> Step {
        let screen = self.screen()?;
        self.gesture("long-press", g::long_press(screen, (0.5, 0.5), 800))?;
        self.settle();
        self.shot("long-press");
        // No state tells a held finger's menu or lifted tile; the screenshot does.
        self.gesture("tap-away", g::tap(screen, (0.5, 0.93)))?;
        self.settle();
        Ok(Done::Info(
            "held 0.8 s in the middle; see the screenshot".into(),
        ))
    }

    pub(in crate::live) fn d_traces(&mut self) -> Step {
        if self.panel()?.transform != "normal" {
            return Ok(Done::Skip(
                "the traces were recorded upright; the panel is turned".into(),
            ));
        }
        // A point of a trace is a share of the panel: on one of another shape the same pull is
        // another pull in millimetres, sideways more than up at its start on a wide one.
        let panel = self.panel()?;
        if panel.logical[2] > panel.logical[3] {
            return Ok(Done::Skip(
                "the traces were recorded on a panel taller than wide; this one is wider than tall"
                    .into(),
            ));
        }
        let dir = Path::new(TRACES);
        let mut done = Vec::new();
        if self.view()? == View::Home {
            self.send(&Request::Action(Action::Home))?;
            self.settle();
        }
        self.play(&dir.join("edge-bottom-home-1.jsonl"))?;
        self.until("home from the recorded pull", Duration::from_secs(3), |s| {
            s.view().ok().filter(|v| *v == View::Home)
        })?;
        self.settle();
        done.push("edge-bottom-home-1: home");
        // The top edge's traces open what their place in the top bar opens, which moves with the
        // windows' icons; the bottom edge's do not.
        self.send(&Request::Action(Action::Home))?;
        self.settle();
        if self.view()? == View::Cell {
            self.play(&dir.join("edge-bottom-dock-1.jsonl"))?;
            self.until(
                "the dock from the recorded pull",
                Duration::from_secs(3),
                |s| s.state().ok().filter(|st| st.dock && st.view == View::Cell),
            )?;
            self.settle();
            self.shot("trace-dock");
            self.send(&Request::Action(Action::ToggleDock))?;
            self.settle();
            done.push("edge-bottom-dock-1: dock");
        }
        Ok(Done::Pass(done.join(", ")))
    }
}
