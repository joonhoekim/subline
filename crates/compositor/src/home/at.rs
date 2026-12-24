//! Where home is: the view of the display at hand, or an empty drawer out on it, which shows
//! home's search and apps to open something in itself. Both may be in sight; one at a time has
//! the search, what the keys picked and the scroll.

use std::time::Instant;

use smithay::utils::{Logical, Point, Rectangle};
use subline_ipc::View;

use super::{Home, HomeBaked, HomeFacts, HomeSlot, layout::Panel};
use crate::{bake::Bake, motion::Scroller, render::ShellElement, state::Subline, surfaces::Here};

/// Home is a drawer's.
pub(super) struct InDrawer {
    pub(super) drawer: usize,
    /// Where the view's home was scrolled to.
    pub(super) view_scroll: Scroller,
    /// The on-screen keyboard had been put away by hand: it is again once home leaves.
    dismissed: bool,
}

impl Home {
    /// Where home is scrolled to in drawer `drawer`, or the view.
    fn offset(&self, drawer: Option<usize>, now: Instant) -> f64 {
        match (&self.drawer, drawer) {
            (None, None) => self.scroll.value(now),
            (Some(at), Some(i)) if at.drawer == i => self.scroll.value(now),
            (Some(at), None) => at.view_scroll.value(now),
            (_, Some(_)) => 0.0,
        }
    }

    /// What scrolls home in drawer `drawer`, or on the view, unless another's search has it.
    pub(super) fn scroller(&mut self, drawer: Option<usize>) -> Option<&mut Scroller> {
        match (&mut self.drawer, drawer) {
            (None, None) => Some(&mut self.scroll),
            (Some(at), Some(i)) if at.drawer == i => Some(&mut self.scroll),
            (Some(at), None) => Some(&mut at.view_scroll),
            (_, Some(_)) => None,
        }
    }

    /// The drawer that has the search and the picks, or none while the view does.
    pub fn drawer(&self) -> Option<usize> {
        self.drawer.as_ref().map(|d| d.drawer)
    }
}

impl Subline {
    /// The drawer home's search and picks are in, out on the display at hand.
    pub(super) fn home_drawer(&self) -> Option<usize> {
        let i = self.home.drawer()?;
        (self.drawer_launcher() == Some(i)).then_some(i)
    }

    /// The drawer whose search has the keys.
    pub fn home_drawer_keys(&self) -> Option<usize> {
        self.home_search()?;
        self.home_drawer()
    }

    /// Home takes fingers and shows apps on the display at hand.
    pub(super) fn home_here(&self) -> bool {
        self.desk().shell.view == View::Home || self.home_drawer().is_some()
    }

    /// Home has the keys no window does. In a drawer it does only while its search is open: the
    /// focused window has them otherwise.
    pub(super) fn home_has_keys(&self) -> bool {
        self.modal().is_none()
            && match (self.home_drawer(), self.home_search()) {
                (Some(_), Some(_)) => true,
                _ => self.desk().shell.view == View::Home && !self.keys_over_home(),
            }
    }

    /// What an empty cell shows lies over the view's home.
    pub(super) fn home_covered(&self) -> bool {
        self.home_drawer().is_none() && self.empty_shown()
    }

    /// The search, the picks and the scroll go to `drawer`, or back to the view.
    pub fn home_to(&mut self, drawer: Option<usize>) {
        if self.home.drawer() == drawer {
            return;
        }
        if self.home_search().is_some() {
            self.compose_flush();
            self.field = None;
        }
        // A finger that held it is no longer its.
        let omega = self.recognizer.config.spring_omega;
        self.home.scroll.settle(Instant::now(), omega);
        self.home.chosen = None;
        self.home.touch = None;
        self.home_menu_close();
        let was = self.home.drawer.take();
        let dismissed = was
            .as_ref()
            .map_or_else(|| self.osk.dismissed(), |d| d.dismissed);
        let view_scroll = was.map_or(self.home.scroll, |d| d.view_scroll);
        self.home.scroll = match drawer {
            Some(_) => Scroller::default(),
            None => view_scroll,
        };
        self.home.drawer = drawer.map(|drawer| InDrawer {
            drawer,
            view_scroll,
            dismissed,
        });
        self.osk.set_dismissed(drawer.is_some() || dismissed);
        self.osk_aim();
        self.keyboard_focus_update();
        self.request_redraw();
    }

    /// Drawer `drawer` has the search, for the physical keyboard: the on-screen one stays down
    /// until the search field is tapped. Another field open (a Wi-Fi password) keeps the keys.
    pub fn home_search_in(&mut self, drawer: usize) {
        if self.field.is_some() && self.home_search().is_none() {
            return;
        }
        self.home_to(Some(drawer));
        self.home_search_start();
        self.osk_put_away();
    }

    /// Home is no drawer's once that is away, filled or waiting for a window.
    pub fn home_drawer_check(&mut self) {
        if let Some(i) = self.home.drawer()
            && !self.drawer_launches(i)
        {
            self.home_to(None);
        }
    }

    /// Something was picked in the drawer's home: the drawer waits for its window.
    pub fn home_drawer_asked(&mut self) {
        if let Some(i) = self.home_drawer() {
            self.drawer_asked(i);
            self.home_to(None);
        }
    }

    /// What home shows in `drawer`, or on the view, now: at rest where its search is not.
    pub(super) fn home_facts_in(&mut self, drawer: Option<usize>) -> HomeFacts {
        let live = self.home.drawer() == drawer;
        let query = if live {
            self.home_query()
        } else {
            String::new()
        };
        let panel = match drawer {
            Some(i) => self.drawer_home_rect(i).map(Panel::In),
            None => self.home_panel().map(|(w, h)| Panel::Share(w, h)),
        };
        let chosen = self.home.chosen(&query).filter(|_| live);
        let found = self.home_found(&query);
        let frequent = match query.is_empty() && self.settings.flag("home.frequent") {
            true => {
                let n = self.viewport().map_or(0, |v| {
                    super::frame(v, self.insets(), self.band(), panel).columns() as usize
                });
                self.home.frequent(n, drawer.is_some())
            }
            false => Vec::new(),
        };
        let categorize = self
            .home
            .has_categories()
            .then(|| self.settings.flag("home.categorize"));
        let groups = match categorize {
            Some(true) => self.home.groups(),
            _ => Vec::new(),
        };
        HomeFacts {
            query,
            field: self.home_search().filter(|_| live).map(|f| f.selected),
            keys: self.osk_rect().map(|(_, r)| r.loc.y),
            text: self.settings.number("appearance.text_scale"),
            chosen,
            found,
            frequent,
            groups,
            categorize,
            panel,
            offset: self.home.offset(drawer, self.frame),
        }
    }

    /// Home in drawer `i`, whose body is drawn at `body`.
    pub fn home_drawer_elements<R>(
        &mut self,
        here: &Here,
        i: usize,
        body: Rectangle<i32, Logical>,
        baked: &mut HomeBaked,
        renderer: &mut R,
        scale: f64,
    ) -> Vec<ShellElement<R>>
    where
        R: Bake,
    {
        let facts = self.home_facts_in(Some(i));
        let Some(Panel::In(rest)) = facts.panel else {
            return Vec::new();
        };
        let moved: Point<i32, Logical> = body.loc - rest.loc;
        let slot = HomeSlot {
            dx: moved.x,
            dy: moved.y,
            alpha: 1.0,
            active: true,
            index: 0,
            rest: false,
        };
        self.parts(here, |p| {
            p.home.render(
                &p.cx,
                &mut crate::surfaces::draw!(p, renderer, scale),
                baked,
                &facts,
                vec![(slot, 1.0)],
                0.0,
            )
        })
    }
}
