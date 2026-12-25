use std::time::Duration;

use subline_ipc::{Action, EdgeKind, Event, Request, Response, View};

use crate::{
    gestures::{self as g, Edge},
    inject::Command as Inject,
};

use crate::live::{
    Live, Via,
    report::{Done, Step},
};

/// Apps a check may open from home, the first one installed.
const HOME_APPS: [&str; 5] = [
    "org.gnome.Calculator",
    "org.gnome.clocks",
    "org.gnome.Characters",
    "org.gnome.font-viewer",
    "test.check",
];

impl Live {
    pub(in crate::live) fn d_home(&mut self) -> Step {
        if self.view()? == View::Home {
            self.send(&Request::action(Action::Home))?;
            self.settle();
        }
        let screen = self.screen()?;
        let mark = self.mark();
        self.gesture(
            "edge-bottom-home",
            g::edge(screen, Edge::Bottom, 0.5, 70.0, 350, 150),
        )?;
        let outcome = self.edge_ended(mark, EdgeKind::Bottom);
        let view = self
            .until("home", Duration::from_secs(3), |s| {
                s.view().ok().filter(|v| *v == View::Home)
            })
            .map_err(|e| format!("{e}; the edge ended {outcome:?}"))?;
        self.settle();
        self.shot("home");
        Ok(Done::Pass(format!(
            "a 70 mm pull from the bottom: {view:?} (edge {outcome:?})"
        )))
    }

    fn home_apps(&self) -> Result<Vec<subline_ipc::HomeApp>, String> {
        match self.send(&Request::HomeApps)? {
            Response::HomeApps(apps) => Ok(apps),
            other => Err(format!("unexpected {other:?}")),
        }
    }

    pub(in crate::live) fn d_search(&mut self) -> Step {
        if self.view()? != View::Home {
            return Err("not at home".into());
        }
        let all = self.home_apps()?.len();
        let state = self.state()?;
        if state.language.split([':', '@']).next() != Some("en") {
            return Err(format!("the keys would type {}", state.language));
        }
        if state.control_center || state.notifications {
            return Err(format!(
                "control center {} and the panel {} over home",
                state.control_center, state.notifications
            ));
        }
        match (&mut self.server, self.via) {
            (Some(server), Via::Uinput) => server.send(&Inject::Text("calc".into()))?,
            _ => self.keys(&["c", "a", "l", "c"])?,
        }
        let found = self.until("home to search", Duration::from_secs(3), |s| {
            s.home_apps().ok().filter(|a| a.len() < all)
        })?;
        self.settle();
        self.shot("search");
        // A tap off the icons ends the search.
        let screen = self.screen()?;
        self.gesture("tap-end-search", g::tap(screen, (0.5, 0.85)))?;
        let back = self.until("the search to end", Duration::from_secs(3), |s| {
            s.home_apps().ok().filter(|a| a.len() == all)
        });
        let names: Vec<&str> = found.iter().map(|a| a.name.as_str()).collect();
        back.map(|_| {
            Done::Pass(format!(
                "typing c a l c left {} of {all} icons ({}); a tap below ended the search",
                found.len(),
                names.join(", ")
            ))
        })
    }

    pub(in crate::live) fn d_launch(&mut self) -> Step {
        if self.view()? != View::Home {
            return Err("not at home".into());
        }
        let apps = self.home_apps()?;
        let Some(app) = HOME_APPS
            .iter()
            .find_map(|id| apps.iter().find(|a| a.id == *id))
            .cloned()
        else {
            return Ok(Done::Skip(format!("none of {HOME_APPS:?} is installed")));
        };
        let screen = self.screen()?;
        let [x, y, w, h] = app.rect;
        let mark = self.mark();
        self.gesture(
            "tap-home-app",
            g::tap(screen, screen.at_px((x + w / 2) as f64, (y + h / 2) as f64)),
        )?;
        let Some(Event::WindowOpened { window, .. }) =
            self.event_since(mark, Duration::from_secs(20), |e| {
                matches!(e, Event::WindowOpened { .. })
            })
        else {
            return Err(format!(
                "tapped {} at {x},{y}; no window opened in 20 s",
                app.name
            ));
        };
        self.opened.push(window.id);
        self.until("the cell view", Duration::from_secs(3), |s| {
            s.view().ok().filter(|v| *v == View::Cell)
        })?;
        self.settle();
        self.shot("launched");
        Ok(Done::Pass(format!(
            "tapped {} in home: window {} ({:?}) opened in the cell view",
            app.name, window.id, window.app_id
        )))
    }

    pub(super) fn tile_of(&self, id: u64) -> Option<subline_ipc::TileState> {
        self.state()
            .ok()?
            .cells
            .into_iter()
            .flat_map(|w| w.tiles)
            .find(|c| c.window.id == id)
    }
}
