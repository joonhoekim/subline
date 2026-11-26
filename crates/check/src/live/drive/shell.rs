use std::time::Duration;

use subline_ipc::{Action, EdgeKind, Request, View};

use crate::gestures::{self as g, Edge};

use crate::live::{
    Live,
    report::{Done, Step},
};

impl Live {
    pub(super) fn leave_overview(&self) -> Result<(), String> {
        for _ in 0..3 {
            if self.view()? != View::Overview {
                return Ok(());
            }
            self.send(&Request::Action(Action::Overview))?;
            self.settle();
        }
        Ok(())
    }

    pub(in crate::live) fn d_overview(&mut self) -> Step {
        let screen = self.screen()?;
        let mark = self.mark();
        self.gesture(
            "edge-top-left-overview",
            g::edge(screen, Edge::Top, 0.03, 30.0, 300, 150),
        )?;
        let outcome = self.edge_ended(mark, EdgeKind::Top);
        let got = self
            .until("the overview", Duration::from_secs(3), |s| {
                s.view().ok().filter(|v| *v == View::Overview)
            })
            .map_err(|e| format!("{e}; the edge ended {outcome:?}"));
        self.settle();
        self.shot("overview");
        self.leave_overview()?;
        got.map(|_| {
            Done::Pass(format!(
                "a 30 mm pull down from the top left: overview (edge {outcome:?})"
            ))
        })
    }

    pub(in crate::live) fn d_dock(&mut self) -> Step {
        let screen = self.screen()?;
        let mark = self.mark();
        self.gesture(
            "edge-bottom-dock",
            g::edge(screen, Edge::Bottom, 0.5, 15.0, 250, 100),
        )?;
        let outcome = self.edge_ended(mark, EdgeKind::Bottom);
        let got = self.until("the dock", Duration::from_secs(3), |s| {
            s.state().ok().filter(|st| st.dock)
        });
        self.settle();
        self.shot("dock");
        self.leave_overview()?;
        if self.state()?.dock {
            self.send(&Request::Action(Action::ToggleDock))?;
            self.settle();
        }
        got.map(|_| {
            Done::Pass(format!(
                "a 15 mm pull from the bottom: the dock (edge {outcome:?})"
            ))
        })
        .map_err(|e| format!("{e}; the edge ended {outcome:?}"))
    }

    pub(in crate::live) fn d_panel(&mut self) -> Step {
        let screen = self.screen()?;
        self.gesture(
            "edge-top-center",
            g::edge(screen, Edge::Top, 0.5, 80.0, 120, 0),
        )?;
        self.until("the notifications panel", Duration::from_secs(3), |s| {
            s.state().ok().filter(|st| st.notifications)
        })?;
        self.settle();
        self.shot("panel");
        // The tab header runs along the panel's top, just under the top bar; the panel lies in the
        // middle of the display. Sideways swipes over it go one tab each way, a tap picks one.
        let state = self.state()?;
        let header = (state.work_area[1] as f64 + 32.0) / screen.h;
        // Four tabs share the panel's width (the notification cards' 480 and their 12 px pads),
        // centred on the display: in landscape it is much narrower than the display.
        let panel_w = (screen.w - 24.0).min(480.0) + 24.0;
        let tab_x = |i: f64| (screen.w / 2.0 + panel_w * (i - 1.5) / 4.0) / screen.w;
        let mut tabs = vec![state.panel_tab];
        if tabs[0] != "notifications" {
            self.gesture("panel-tab-first", g::tap(screen, (tab_x(0.0), header)))?;
            self.settle();
            tabs.push(self.state()?.panel_tab);
        }
        for i in 0..2 {
            self.gesture(
                &format!("panel-swipe-{i}"),
                g::swipe(
                    screen,
                    1,
                    (tab_x(2.7), header),
                    (tab_x(0.3), header),
                    200,
                    0,
                ),
            )?;
            self.settle();
            tabs.push(self.state()?.panel_tab);
            self.shot(&format!("panel-{}", tabs.last().unwrap()));
        }
        self.gesture("panel-tab-tap", g::tap(screen, (tab_x(1.0), header)))?;
        self.settle();
        tabs.push(self.state()?.panel_tab);
        self.gesture("tap-outside", g::tap(screen, (0.5, 0.93)))?;
        let closed = self.until("the panel to close", Duration::from_secs(3), |s| {
            s.state().ok().filter(|st| !st.notifications)
        });
        if closed.is_err() {
            self.send(&Request::Action(Action::Notifications))?;
        }
        self.settle();
        // From notifications: a swipe to the calendar, one to the system tab, a tap on the calendar.
        let moved = tabs[tabs.len() - 3..] == ["calendar", "monitor", "calendar"];
        match (moved, closed) {
            (true, Ok(_)) => Ok(Done::Pass(format!(
                "pulled from the top middle; tabs {tabs:?} by swipes and a tap; a tap below closed it"
            ))),
            (false, _) => Err(format!(
                "tabs went {tabs:?}, want swipes to calendar and monitor and a tap back to calendar"
            )),
            (_, Err(e)) => Err(e),
        }
    }

    pub(in crate::live) fn d_control_center(&mut self) -> Step {
        let screen = self.screen()?;
        self.gesture(
            "edge-top-right",
            g::edge(screen, Edge::Top, 0.95, 80.0, 120, 0),
        )?;
        let got = self.until("control center", Duration::from_secs(3), |s| {
            s.state().ok().filter(|st| st.control_center)
        });
        self.settle();
        self.shot("control-center");
        self.gesture("tap-outside", g::tap(screen, (0.5, 0.93)))?;
        let closed = self.until("control center to close", Duration::from_secs(3), |s| {
            s.state().ok().filter(|st| !st.control_center)
        });
        if closed.is_err() {
            self.send(&Request::Action(Action::ControlCenter))?;
        }
        self.settle();
        got?;
        closed?;
        Ok(Done::Pass(
            "pulled from the top right; a tap below closed it".into(),
        ))
    }
}
